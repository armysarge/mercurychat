//! The CAT engine as a rigctld (M5 Task 11e): it speaks the part of rigctld's
//! protocol that Mercury and the app use, and turns each request into the
//! radio's own commands from a CAT commands file, sent over a [`Port`].
//! Mercury keys the radio through it exactly as it would through Hamlib, and
//! the app reads and sets the frequency through the same path.
//!
//! Nothing is made up: a mode is reported only once it has been set, and
//! anything the file cannot do answers with an error code.

use super::file::Radio;
use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::task::JoinHandle;
use tokio::time::Instant;

/// Hamlib's own reply to `\dump_state` for a dummy rig (4.7.2). Mercury asks
/// for it when it connects, so it has to be the real thing.
const DUMP_STATE: &str = include_str!("dump_state.txt");
/// What rigctld adds to `\dump_state` for a client that asked `\chk_vfo`
/// first, as Hamlib's own network client (Mercury's) does: `key=value` lines
/// up to `done`, which that client reads to the end. Ours says only what this
/// server does: frequency, VFO A, and PTT through the radio.
const DUMP_STATE_TAIL: &str = include_str!("dump_state_tail.txt");

/// The longest one transmission may last. Mercury's longest is about 33 s
/// (a 30 s data round with its keying delay and padding).
pub const TX_LIMIT: Duration = Duration::from_secs(60);
/// How often a stop command that failed at the limit is tried again.
pub const TX_STOP_RETRY: Duration = Duration::from_secs(1);
/// How often the server looks at the limit.
const TX_CHECK: Duration = Duration::from_millis(250);

/// What the transmit limit did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TxLimitEvent {
    /// The radio was transmitting too long and has been sent its stop command
    /// successfully.
    Stopped,
    /// The stop command failed; it is being tried again.
    StopFailed,
}

/// What to expect back after a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// Nothing to read (the radio may still acknowledge; that is discarded).
    None,
    /// At least this many bytes, and whatever else follows at once (a radio
    /// that echoes the command sends the echo first).
    Bytes(usize),
}

/// A serial line to a radio.
pub trait Port: Send {
    /// Discard anything received and not yet read, send `cmd`, read `reply`.
    fn transact(&mut self, cmd: &[u8], reply: Reply) -> io::Result<Vec<u8>>;
}

/// The engine's lock, even after a panic inside it: a poisoned lock must never
/// stop a PTT off from reaching the radio.
fn lock(e: &Mutex<Engine>) -> std::sync::MutexGuard<'_, Engine> {
    e.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What a released engine holds in place of the radio's port.
struct Closed;

impl Port for Closed {
    fn transact(&mut self, _: &[u8], _: Reply) -> io::Result<Vec<u8>> {
        Err(io::Error::other("the radio's port is closed"))
    }
}

/// The radio on a [`Port`], with what is known of it.
pub struct Engine {
    radio: Radio,
    port: Box<dyn Port>,
    mode: Option<(String, i32)>,
    ptt: bool,
    /// The connection whose request is being answered, and the one that
    /// last asked to transmit: its leaving unkeys the radio.
    asking: Option<u64>,
    keyed_by: Option<u64>,
    /// Every connection that asked to transmit since the radio was last
    /// unkeyed: it unkeys when the last of them has left (audit L21).
    keyers: std::collections::HashSet<Option<u64>>,
    /// Connections that asked `\chk_vfo`: they get the long `\dump_state`.
    vfo_checked: std::collections::HashSet<Option<u64>>,
    released: bool,
    limit: Duration,
    /// When the transmission now going on began.
    keyed_since: Option<Instant>,
    /// Set at the limit: no new transmission until a stop command, or until
    /// the program that keyed has left (it may be stuck).
    hold: bool,
    keyer_left: bool,
    /// After a failed stop: when to try again.
    retry_at: Option<Instant>,
    /// A failed stop has been reported and not yet followed by a good one.
    stop_failed: bool,
    /// A reported failure has since been ended by a stop command.
    recovered: bool,
    limit_tx: Option<UnboundedSender<TxLimitEvent>>,
}

/// rigctld's error numbers.
const EINVAL: i32 = -1;
const EIO: i32 = -6;
const ENAVAIL: i32 = -11;
const EPROTO: i32 = -8;
const EREJECTED: i32 = -9;

impl Engine {
    /// Sends the radio's start commands, then its stop command: whatever ran
    /// before (a crash, an engine that could not unkey) may have left it
    /// transmitting, and nothing can be keying through this engine yet.
    pub fn new(radio: Radio, port: Box<dyn Port>) -> Engine {
        let mut e = Engine {
            radio,
            port,
            mode: None,
            ptt: false,
            asking: None,
            keyed_by: None,
            keyers: std::collections::HashSet::new(),
            vfo_checked: Default::default(),
            released: false,
            limit: TX_LIMIT,
            keyed_since: None,
            hold: false,
            keyer_left: false,
            retry_at: None,
            stop_failed: false,
            recovered: false,
            limit_tx: None,
        };
        let start = e.radio.start.clone();
        let off = e.radio.ptt_off.clone();
        for c in start.iter().chain(&off) {
            let _ = e.port.transact(c, Reply::None);
        }
        e
    }

    pub fn radio(&self) -> &Radio {
        &self.radio
    }

    /// The engine before this one could not stop a transmission: the radio
    /// counts as transmitting, and the stop is retried, until one works.
    pub fn owe_stop(&mut self) {
        self.ptt = true;
        self.keyed_since = Some(Instant::now());
        // Already reported, and the program that keyed has gone.
        self.stop_failed = true;
        self.keyer_left = true;
    }

    pub fn set_limit(&mut self, limit: Duration) {
        self.limit = limit;
    }

    /// What the limit does, as the server applies it. Take this before
    /// [`CatServer::start`]; it ends when the engine is released.
    pub fn limit_events(&mut self) -> UnboundedReceiver<TxLimitEvent> {
        let (tx, rx) = unbounded_channel();
        self.limit_tx = Some(tx);
        rx
    }

    /// Unkey the radio if it has been transmitting for the whole limit.
    pub fn enforce_limit(&mut self, now: Instant) -> Option<TxLimitEvent> {
        if self.released {
            return None;
        }
        if std::mem::take(&mut self.recovered) {
            return Some(TxLimitEvent::Stopped);
        }
        let since = self.keyed_since?;
        if (!self.stop_failed && now < since + self.limit) || self.retry_at.is_some_and(|at| now < at) {
            return None;
        }
        self.hold = !self.keyer_left;
        let off = self.radio.ptt_off.clone();
        // With no stop command nothing was stopped, whatever send_all says.
        if !off.is_empty() && self.send_all(&off).is_ok() {
            self.ptt = false;
            self.keyers.clear();
            self.keyed_since = None;
            self.retry_at = None;
            self.stop_failed = false;
            return Some(TxLimitEvent::Stopped);
        }
        self.retry_at = Some(now + TX_STOP_RETRY);
        (!std::mem::replace(&mut self.stop_failed, true)).then_some(TxLimitEvent::StopFailed)
    }

    fn send_all(&mut self, cmds: &[Vec<u8>]) -> Result<(), i32> {
        for c in cmds {
            self.port.transact(c, Reply::None).map_err(|_| EIO)?;
        }
        Ok(())
    }

    /// The radio's frequency, asked of the radio.
    pub fn get_freq(&mut self) -> Result<u64, i32> {
        let want = if self.radio.text { self.radio.read_len } else { self.radio.read_len / 2 };
        let cmd = self.radio.read_freq.clone();
        let reply = self.port.transact(&cmd, Reply::Bytes(want)).map_err(|_| EIO)?;
        self.radio.parse_freq_reply(&reply).map_err(|_| EPROTO)
    }

    pub fn set_freq(&mut self, hz: u64) -> Result<(), i32> {
        let bytes = self.radio.set_freq_bytes(hz).map_err(|_| EINVAL)?;
        self.port.transact(&bytes, Reply::None).map_err(|_| EIO)?;
        Ok(())
    }

    pub fn set_ptt(&mut self, on: bool) -> Result<(), i32> {
        let cmds = if on { self.radio.ptt_on.clone() } else { self.radio.ptt_off.clone() };
        if cmds.is_empty() {
            return Err(ENAVAIL);
        }
        if on && self.hold {
            return Err(EREJECTED);
        }
        // Everything sent is data on upper sideband: on voice the radio sends
        // its microphone instead (owner, 30 Nov: keyed on LSB). The mode is
        // set at each key-up, as the radio may have been changed by hand.
        if on && !self.ptt {
            if let Some(data) = self.radio.modes.get("PKTUSB").cloned() {
                self.send_all(&data)?;
                let passband = match &self.mode {
                    Some((m, p)) if m == "PKTUSB" => *p,
                    _ => 0,
                };
                self.mode = Some(("PKTUSB".to_string(), passband));
            }
        }
        // Keyed from the first command on: a partial key is still unkeyed on release.
        if on {
            // Asking again does not restart the clock.
            if !self.ptt {
                self.keyed_since = Some(Instant::now());
                self.retry_at = None;
            }
            self.ptt = true;
            self.keyed_by = self.asking;
            self.keyers.insert(self.asking);
            self.keyer_left = false;
        }
        self.send_all(&cmds)?;
        self.ptt = on;
        if !on {
            self.keyers.clear();
            self.keyed_since = None;
            self.retry_at = None;
            self.hold = false;
            if std::mem::take(&mut self.stop_failed) {
                self.recovered = true;
            }
        }
        Ok(())
    }

    /// The reply to one request line from connection `client`.
    fn answer_client(&mut self, client: u64, line: &str) -> Option<String> {
        self.asking = Some(client);
        let reply = self.answer(line);
        self.asking = None;
        reply
    }

    /// Connection `client` has ended. If it was the last to key the radio and
    /// the radio is still keyed, nobody is left to unkey it.
    fn client_left(&mut self, client: u64) {
        self.vfo_checked.remove(&Some(client));
        self.keyers.remove(&Some(client));
        if self.keyed_by != Some(client) {
            return;
        }
        // Another connection that keyed is still there: the key is its now.
        if let Some(&other) = self.keyers.iter().next() {
            self.keyed_by = other;
            return;
        }
        if self.ptt {
            let _ = self.set_ptt(false);
        }
        self.hold = false;
        self.keyer_left = true;
    }

    /// Hand the radio back as it was found (unkeyed, with its exit commands)
    /// and let go of its port. Safe to call twice.
    pub fn release(&mut self) {
        if self.released {
            return;
        }
        self.released = true;
        let exit = self.radio.exit.clone();
        let off = self.radio.ptt_off.clone();
        if self.ptt {
            let _ = self.send_all(&off);
        }
        let _ = self.send_all(&exit);
        self.port = Box::new(Closed);
        self.limit_tx = None;
    }

    fn set_mode(&mut self, mode: &str, passband: i32) -> Result<(), i32> {
        let cmds = self.radio.modes.get(mode).cloned().ok_or(ENAVAIL)?;
        self.send_all(&cmds)?;
        self.mode = Some((mode.to_string(), passband));
        Ok(())
    }

    /// The reply to one request line. `None` closes the connection.
    pub fn answer(&mut self, line: &str) -> Option<String> {
        let line = line.trim();
        let (ext, body) = match line.strip_prefix('+') {
            Some(r) => (true, r),
            None => (false, line),
        };
        let mut it = body.split_whitespace();
        let cmd = it.next().unwrap_or("");
        let args: Vec<&str> = it.collect();
        // A command's reply: the name line and the fields, or the bare values.
        let ok = |name: &str, fields: &[(&str, String)]| -> String {
            if ext {
                let mut s = format!("{name}:\n");
                for (k, v) in fields {
                    s.push_str(&format!("{k}: {v}\n"));
                }
                s.push_str("RPRT 0\n");
                s
            } else if fields.is_empty() {
                "RPRT 0\n".into()
            } else {
                fields.iter().map(|(_, v)| format!("{v}\n")).collect()
            }
        };
        let err =
            |name: &str, code: i32| if ext { format!("{name}:\nRPRT {code}\n") } else { format!("RPRT {code}\n") };
        Some(match cmd {
            "q" | "Q" | "\\quit" => return None,
            "f" | "\\get_freq" => match self.get_freq() {
                Ok(hz) => ok("get_freq", &[("Frequency", hz.to_string())]),
                Err(c) => err("get_freq", c),
            },
            "F" | "\\set_freq" => match args.first().and_then(|a| a.parse::<f64>().ok()).filter(|h| *h >= 0.0) {
                Some(hz) => match self.set_freq(hz.round() as u64) {
                    Ok(()) => ok("set_freq", &[]),
                    Err(c) => err("set_freq", c),
                },
                None => err("set_freq", EINVAL),
            },
            "m" | "\\get_mode" => match &self.mode {
                Some((m, pb)) => ok("get_mode", &[("Mode", m.clone()), ("Passband", pb.to_string())]),
                None => err("get_mode", ENAVAIL),
            },
            "M" | "\\set_mode" => match (args.first(), args.get(1).and_then(|p| p.parse::<i32>().ok())) {
                (Some(m), Some(pb)) => match self.set_mode(m, pb) {
                    Ok(()) => ok("set_mode", &[]),
                    Err(c) => err("set_mode", c),
                },
                _ => err("set_mode", EINVAL),
            },
            "t" | "\\get_ptt" => ok("get_ptt", &[("PTT", u8::from(self.ptt).to_string())]),
            "T" | "\\set_ptt" => match args.first() {
                Some(&v @ ("0" | "1" | "2" | "3")) => match self.set_ptt(v != "0") {
                    Ok(()) => ok("set_ptt", &[]),
                    Err(c) => err("set_ptt", c),
                },
                _ => err("set_ptt", EINVAL),
            },
            "v" | "\\get_vfo" => ok("get_vfo", &[("VFO", "VFOA".into())]),
            "V" | "\\set_vfo" => match args.first() {
                Some(&"VFOA") => ok("set_vfo", &[]),
                _ => err("set_vfo", ENAVAIL),
            },
            "s" | "\\get_split_vfo" => ok("get_split_vfo", &[("Split", "0".into()), ("TX VFO", "VFOA".into())]),
            "S" | "\\set_split_vfo" => match args.first() {
                Some(&"0") => ok("set_split_vfo", &[]),
                _ => err("set_split_vfo", ENAVAIL),
            },
            "l" | "\\get_level" => err("get_level", ENAVAIL),
            "L" | "\\set_level" => err("set_level", ENAVAIL),
            "\\chk_vfo" | "chk_vfo" => {
                self.vfo_checked.insert(self.asking);
                ok("chk_vfo", &[("ChkVFO", "0".into())])
            }
            "\\dump_state" => {
                let mut s = DUMP_STATE.replace("\r\n", "\n");
                if self.vfo_checked.contains(&self.asking) {
                    s.push_str(&DUMP_STATE_TAIL.replace("\r\n", "\n"));
                }
                s
            }
            // Under its header when extended, as rigctld does: the app's rig
            // poller drops a reply without one and the link never comes up.
            "\\dump_caps" if ext => format!("dump_caps:\n{}", self.dump_caps()),
            "\\dump_caps" => self.dump_caps(),
            other => err(other.trim_start_matches('\\'), -4),
        })
    }

    fn dump_caps(&self) -> String {
        let modes: Vec<&str> = self.radio.modes.keys().map(String::as_str).collect();
        format!(
            "Caps dump for model: 1\nModel name:\t{}\nMfg name:\tMercuryChat\nMode list: {}\nCan set Frequency:\tY\nCan get Frequency:\tY\nCan set Mode:\t{}\nCan get Mode:\tN\nCan set VFO:\tN\nCan get VFO:\tY\nCan set PTT:\tY\nCan get PTT:\tY\nCan set Split VFO:\tN\nCan get Split VFO:\tY\nRPRT 0\n",
            self.radio.name,
            modes.join(" "),
            if modes.is_empty() { "N" } else { "Y" },
        )
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.release();
    }
}

/// The engine listening for rigctld clients.
pub struct CatServer {
    pub addr: SocketAddr,
    engine: Arc<Mutex<Engine>>,
    /// The accept loop and every client: all end with the server, so the
    /// radio's port is free again once it is dropped.
    tasks: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

impl CatServer {
    /// Listen at `addr` (port 0 picks one). Must run inside a tokio runtime.
    pub async fn start(addr: SocketAddr, engine: Engine) -> io::Result<CatServer> {
        let listener = TcpListener::bind(addr).await?;
        let addr = listener.local_addr()?;
        let engine = Arc::new(Mutex::new(engine));
        let e = engine.clone();
        let tasks: Arc<Mutex<Vec<JoinHandle<()>>>> = Arc::default();
        let t = tasks.clone();
        let accept = tokio::spawn(async move {
            let mut ids = 0u64..;
            loop {
                // One failed accept (a client that reset in the backlog, no
                // handles left) must not close the server for good (audit M5).
                let sock = match listener.accept().await {
                    Ok((sock, _)) => sock,
                    Err(_) => {
                        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                        continue;
                    }
                };
                let id = ids.next().unwrap_or_default();
                let conn = tokio::spawn(client(sock, e.clone(), id));
                let mut t = t.lock().unwrap();
                t.retain(|h| !h.is_finished());
                t.push(conn);
            }
        });
        let watched = engine.clone();
        let watchdog = tokio::spawn(async move {
            loop {
                tokio::time::sleep(TX_CHECK).await;
                let e = watched.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    let mut e = lock(&e);
                    if let Some(event) = e.enforce_limit(Instant::now()) {
                        if let Some(tx) = &e.limit_tx {
                            let _ = tx.send(event);
                        }
                    }
                })
                .await;
            }
        });
        tasks.lock().unwrap().extend([accept, watchdog]);
        Ok(CatServer { addr, engine, tasks })
    }

    /// Stop serving and wait until it is done: every client ends, the radio is
    /// unkeyed and given its exit commands, and its port is closed. Only then
    /// is it safe to open the port again.
    pub async fn shutdown(self) {
        let tasks: Vec<JoinHandle<()>> = self.tasks.lock().unwrap().drain(..).collect();
        for t in &tasks {
            t.abort();
        }
        for t in tasks {
            let _ = t.await;
        }
        let e = self.engine.clone();
        // Waits for a transaction still in flight, then releases the port.
        let _ = tokio::task::spawn_blocking(move || lock(&e).release()).await;
    }

    /// The radio's frequency, read through the engine (the app's own reads
    /// share the line with Mercury's).
    pub async fn freq(&self) -> Result<u64, i32> {
        let e = self.engine.clone();
        tokio::task::spawn_blocking(move || lock(&e).get_freq()).await.map_err(|_| EIO)?
    }

    pub async fn set_freq(&self, hz: u64) -> Result<(), i32> {
        let e = self.engine.clone();
        tokio::task::spawn_blocking(move || lock(&e).set_freq(hz)).await.map_err(|_| EIO)?
    }
}

impl Drop for CatServer {
    fn drop(&mut self) {
        for t in self.tasks.lock().unwrap().drain(..) {
            t.abort();
        }
    }
}

/// The longest request line: a rigctld command is a few dozen characters.
const MAX_LINE: u64 = 4096;
const NL: char = '\n';

/// What a web page's connection starts with: the methods a browser sends
/// without asking first (GET, HEAD, POST), the OPTIONS of its preflight, or a
/// TLS handshake record (an https:// URL). No rigctld command starts so. A web
/// page can send a request to this port with a body of its choosing, and its
/// lines would be rigctld commands.
fn is_web_client_opening(line: &str) -> bool {
    ["GET ", "HEAD ", "POST ", "OPTIONS "].iter().any(|s| line.starts_with(s))
        || line.as_bytes().starts_with(&[0x16, 0x03])
}

async fn client(sock: tokio::net::TcpStream, engine: Arc<Mutex<Engine>>, id: u64) {
    serve(sock, engine.clone(), id).await;
    // (A server shutting down aborts this task; releasing the engine unkeys.)
    let _ = tokio::task::spawn_blocking(move || lock(&engine).client_left(id)).await;
}

async fn serve(sock: tokio::net::TcpStream, engine: Arc<Mutex<Engine>>, id: u64) {
    let (r, mut w) = sock.into_split();
    let mut reader = BufReader::new(r);
    let mut line = String::new();
    let mut first = true;
    loop {
        line.clear();
        // A line that does not end within the limit is not a rigctld client.
        match (&mut reader).take(MAX_LINE).read_line(&mut line).await {
            Ok(0) | Err(_) => return,
            Ok(_) if !line.ends_with(NL) => return,
            Ok(_) => {}
        }
        // Closed before anything in the request is answered.
        if std::mem::take(&mut first) && is_web_client_opening(&line) {
            return;
        }
        let (e, l) = (engine.clone(), line.clone());
        match tokio::task::spawn_blocking(move || lock(&e).answer_client(id, &l)).await {
            Ok(Some(text)) => {
                if w.write_all(text.as_bytes()).await.is_err() {
                    return;
                }
            }
            _ => return,
        }
    }
}

/// A radio that answers like the real one, for tests (no serial port needed).
#[cfg(any(test, feature = "fake"))]
pub mod fake {
    use super::*;
    use crate::cat::codec::{bytes_to_hex, decode_freq, encode_freq, hex_to_bytes};

    /// What the radio did, shared with the test.
    #[derive(Default, Debug)]
    pub struct Log {
        pub sent: Vec<Vec<u8>>,
        pub freq: u64,
        pub keyed: bool,
    }

    /// A radio defined by a [`Radio`], answering frequency reads with
    /// `echo` (if the radio echoes) then `prefix`, the digits and `suffix`.
    pub struct FakeRadio {
        radio: Radio,
        prefix: String,
        suffix: String,
        echo: bool,
        pub log: Arc<Mutex<Log>>,
    }

    impl FakeRadio {
        pub fn new(radio: Radio, prefix: &str, suffix: &str, echo: bool) -> (FakeRadio, Arc<Mutex<Log>>) {
            let log = Arc::new(Mutex::new(Log { freq: 14_074_000, ..Log::default() }));
            (FakeRadio { radio, prefix: prefix.into(), suffix: suffix.into(), echo, log: log.clone() }, log)
        }

        fn chars(&self, b: &[u8]) -> String {
            if self.radio.text {
                String::from_utf8_lossy(b).into_owned()
            } else {
                bytes_to_hex(b)
            }
        }
    }

    impl Port for FakeRadio {
        fn transact(&mut self, cmd: &[u8], reply: Reply) -> io::Result<Vec<u8>> {
            let mut log = self.log.lock().unwrap();
            log.sent.push(cmd.to_vec());
            let sent = self.chars(cmd);
            if self.radio.ptt_on.iter().any(|c| c == cmd) {
                log.keyed = true;
            }
            if self.radio.ptt_off.iter().any(|c| c == cmd) {
                log.keyed = false;
            }
            // A set-frequency command: the template around {}.
            if let Some((pre, post)) = self.radio.set_freq.split_once("{}") {
                if sent.starts_with(pre) && sent.ends_with(post) && sent.len() > pre.len() + post.len() {
                    let digits = &sent[pre.len()..sent.len() - post.len()];
                    if let Ok(hz) = decode_freq(self.radio.freq_coding, digits, self.radio.freq_step_hz) {
                        log.freq = hz;
                    }
                }
            }
            if let Reply::Bytes(_) = reply {
                let digits =
                    encode_freq(self.radio.read_coding, log.freq, self.radio.read_step_hz, self.radio.read_digits)
                        .unwrap();
                let body = format!("{}{digits}{}", self.prefix, self.suffix);
                let mut out = Vec::new();
                if self.echo {
                    out.extend_from_slice(cmd);
                }
                if self.radio.text {
                    out.extend_from_slice(body.as_bytes());
                } else {
                    out.extend(hex_to_bytes(&body).unwrap());
                }
                return Ok(out);
            }
            Ok(vec![])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::FakeRadio;
    use super::*;
    use crate::cat::file::builtin;
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpStream;

    fn radio(name: &str) -> Radio {
        builtin().into_iter().find(|r| r.name == name).unwrap()
    }

    fn icom() -> (Engine, Arc<Mutex<super::fake::Log>>) {
        let (fake, log) = FakeRadio::new(radio("Icom IC-7300"), "FEFEE09403", "FD", true);
        (Engine::new(radio("Icom IC-7300"), Box::new(fake)), log)
    }

    fn yaesu() -> (Engine, Arc<Mutex<super::fake::Log>>) {
        let (fake, log) = FakeRadio::new(radio("Yaesu FT-991A"), "FA", ";", false);
        (Engine::new(radio("Yaesu FT-991A"), Box::new(fake)), log)
    }

    /// A client may send any number: one the radio cannot hold is refused, and
    /// nothing reaches the radio.
    #[test]
    fn a_frequency_no_radio_can_hold_is_refused_and_sends_nothing() {
        let (mut e, log) = icom();
        let sent = log.lock().unwrap().sent.len();
        for f in ["inf", "-inf", "nan", "1e30", "99999999999999999999", "-5", "1e9999"] {
            assert_eq!(
                e.answer(&format!("F {f}")).unwrap(),
                "RPRT -1
",
                "F {f}"
            );
        }
        assert_eq!(log.lock().unwrap().sent.len(), sent, "nothing was sent to the radio");
    }

    #[test]
    fn the_frequency_is_set_and_read_through_the_radios_own_commands() {
        let (mut e, log) = icom();
        assert_eq!(e.answer("F 7105000").unwrap(), "RPRT 0\n");
        assert_eq!(log.lock().unwrap().freq, 7_105_000);
        assert_eq!(log.lock().unwrap().sent.last().unwrap(), &hex_bytes("FEFE94E0050050100700FD"));
        assert_eq!(e.answer("f").unwrap(), "7105000\n", "read back through the echo");
        assert_eq!(e.answer("+f").unwrap(), "get_freq:\nFrequency: 7105000\nRPRT 0\n");
    }

    fn hex_bytes(s: &str) -> Vec<u8> {
        crate::cat::codec::hex_to_bytes(s).unwrap()
    }

    #[test]
    fn a_text_radio_works_the_same_way() {
        let (mut e, log) = yaesu();
        e.answer("F 14074000");
        assert_eq!(log.lock().unwrap().sent.last().unwrap(), &b"FA014074000;".to_vec());
        assert_eq!(e.answer("f").unwrap(), "14074000\n");
    }

    #[test]
    fn ptt_keys_and_unkeys_the_radio() {
        let (mut e, log) = icom();
        assert_eq!(e.answer("T 1").unwrap(), "RPRT 0\n");
        assert!(log.lock().unwrap().keyed);
        assert_eq!(e.answer("t").unwrap(), "1\n");
        assert_eq!(e.answer("T 0").unwrap(), "RPRT 0\n");
        assert!(!log.lock().unwrap().keyed);
        assert_eq!(e.answer("T x").unwrap(), "RPRT -1\n");
    }

    /// Owner, 30 Nov: the radio was on LSB and sent its microphone. Every
    /// transmission is data on upper sideband, so keying sets USB data first.
    #[test]
    fn keying_puts_the_radio_in_usb_data_first() {
        let (mut e, log) = icom();
        assert_eq!(e.answer("T 1").unwrap(), "RPRT 0\n");
        let sent = log.lock().unwrap().sent.clone();
        let n = sent.len();
        assert_eq!(sent[n - 2..], [hex_bytes("FEFE94E02600010101FD"), hex_bytes("FEFE94E01C0001FD")]);
        assert_eq!(e.answer("m").unwrap(), "PKTUSB\n0\n");
        // Keyed already: asking again does not send the mode again.
        assert_eq!(e.answer("T 1").unwrap(), "RPRT 0\n");
        assert_eq!(log.lock().unwrap().sent.len(), n + 1);
    }

    #[test]
    fn dropping_the_engine_unkeys_a_radio_left_transmitting() {
        let (mut e, log) = icom();
        e.answer("T 1");
        drop(e);
        assert!(!log.lock().unwrap().keyed);
    }

    #[test]
    fn the_mode_is_reported_only_once_it_has_been_set() {
        let (mut e, log) = icom();
        assert_eq!(e.answer("m").unwrap(), "RPRT -11\n", "nothing is made up");
        assert_eq!(e.answer("M PKTUSB 3000").unwrap(), "RPRT 0\n");
        assert_eq!(log.lock().unwrap().sent.last().unwrap(), &hex_bytes("FEFE94E02600010101FD"));
        assert_eq!(e.answer("m").unwrap(), "PKTUSB\n3000\n");
        assert_eq!(e.answer("M RTTY 500").unwrap(), "RPRT -11\n", "a mode the file lacks");
    }

    #[test]
    fn what_the_radio_cannot_do_is_an_error_code() {
        let (mut e, _) = icom();
        assert_eq!(e.answer("l RFPOWER").unwrap(), "RPRT -11\n");
        assert_eq!(e.answer("+l RFPOWER").unwrap(), "get_level:\nRPRT -11\n");
        assert_eq!(e.answer("S 1 VFOB").unwrap(), "RPRT -11\n");
        assert_eq!(e.answer("zz").unwrap(), "RPRT -4\n");
        assert_eq!(e.answer("q"), None);
    }

    #[test]
    fn dump_state_is_hamlibs_own() {
        let (mut e, _) = icom();
        let s = e.answer("\\dump_state").unwrap();
        assert!(s.starts_with("1\n1\n0\n"), "{s:?}");
        assert!(!s.contains('\r'));
        assert!(!s.contains("done"), "a client that never asked \\chk_vfo gets the short form, as from rigctld");
        assert_eq!(e.answer("\\chk_vfo").unwrap(), "0\n");
    }

    /// Hamlib's network client (Mercury's) asks `\chk_vfo` first and then
    /// reads `\dump_state` up to `done`; rigctld only adds that part for such
    /// clients. Without it Hamlib waits 20 s and gives up.
    #[test]
    fn dump_state_after_chk_vfo_ends_with_done() {
        let (mut e, _) = icom();
        e.asking = Some(7);
        assert_eq!(e.answer("\\chk_vfo").unwrap(), "0\n");
        let s = e.answer("\\dump_state").unwrap();
        assert!(s.starts_with(&DUMP_STATE.replace("\r\n", "\n")), "{s:?}");
        assert!(s.ends_with("\ndone\n"), "{s:?}");
        assert!(s.contains("\nptt_type=0x1\n"), "keyed through CAT: {s:?}");
        assert!(!s.contains('\r'));
        // Another connection that did not ask gets the short form.
        e.asking = Some(8);
        assert!(!e.answer("\\dump_state").unwrap().contains("done"));
        // Once the first has gone, a new one with its number starts again.
        e.client_left(7);
        e.asking = Some(7);
        assert!(!e.answer("\\dump_state").unwrap().contains("done"));
    }

    #[test]
    fn a_dead_radio_is_an_io_error() {
        struct Dead;
        impl Port for Dead {
            fn transact(&mut self, _: &[u8], _: Reply) -> io::Result<Vec<u8>> {
                Err(io::Error::other("unplugged"))
            }
        }
        let mut e = Engine::new(radio("Icom IC-7300"), Box::new(Dead));
        assert_eq!(e.answer("f").unwrap(), "RPRT -6\n");
        assert_eq!(e.answer("T 1").unwrap(), "RPRT -6\n");
    }

    #[tokio::test]
    async fn dropping_the_server_ends_its_clients_and_frees_the_radio() {
        let (e, log) = icom();
        let server = CatServer::start("127.0.0.1:0".parse().unwrap(), e).await.unwrap();
        let mut c = TcpStream::connect(server.addr).await.unwrap();
        c.write_all(
            b"T 1
",
        )
        .await
        .unwrap();
        let mut buf = [0u8; 16];
        let _ = c.read(&mut buf).await.unwrap();
        assert!(log.lock().unwrap().keyed);
        drop(server);
        // The client is dropped with it: the read ends, and the radio is unkeyed.
        let n = tokio::time::timeout(std::time::Duration::from_secs(2), c.read(&mut buf))
            .await
            .expect("closed")
            .unwrap_or(0);
        assert_eq!(n, 0);
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!log.lock().unwrap().keyed, "the engine went with the server and unkeyed the radio");
    }

    /// A panic in the radio's code must not leave it keyed for good: the next
    /// PTT off still goes out.
    #[tokio::test]
    async fn a_panic_in_the_engine_does_not_stop_ptt_off() {
        struct Flaky(bool);
        impl Port for Flaky {
            fn transact(&mut self, cmd: &[u8], _: Reply) -> io::Result<Vec<u8>> {
                // The engine's own start-up stop command goes through.
                let stop = radio("Icom IC-7300").ptt_off.iter().any(|c| c == cmd);
                if !stop && !self.0 {
                    self.0 = true;
                    panic!("a bug in a reply parser");
                }
                Ok(vec![])
            }
        }
        let e = Engine::new(radio("Icom IC-7300"), Box::new(Flaky(false)));
        let server = CatServer::start("127.0.0.1:0".parse().unwrap(), e).await.unwrap();
        let mut c = TcpStream::connect(server.addr).await.unwrap();
        c.write_all(b"F 7105000\n").await.unwrap();
        let mut buf = [0u8; 64];
        let _ = c.read(&mut buf).await; // the connection ends with the panic
        let mut d = TcpStream::connect(server.addr).await.unwrap();
        d.write_all(b"T 0\n").await.unwrap();
        let n =
            tokio::time::timeout(std::time::Duration::from_secs(2), d.read(&mut buf)).await.expect("answered").unwrap();
        assert_eq!(&buf[..n], b"RPRT 0\n");
    }

    /// The app's own rig poller reads the radio through this server (owner,
    /// 1 Dec: "the rig link is down" on the IC-7300 while CAT worked). It
    /// takes the link as up once `+\dump_caps` answers under its header.
    #[tokio::test]
    async fn the_apps_rig_poller_brings_the_link_up() {
        use crate::rigctl::{RigClient, RigLink, RigMsg};
        let (e, _log) = icom();
        let server = CatServer::start("127.0.0.1:0".parse().unwrap(), e).await.unwrap();
        let (_cmd_tx, cmd_rx) = tokio::sync::mpsc::channel(8);
        let (out_tx, mut out_rx) = tokio::sync::mpsc::channel(64);
        let task = RigClient::spawn(server.addr.to_string(), cmd_rx, out_tx);
        let up = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            let mut caps = false;
            while let Some(m) = out_rx.recv().await {
                match m {
                    RigMsg::Caps(c) => caps = c.model.contains("IC-7300"),
                    RigMsg::Link(RigLink::Up) => return Ok(caps),
                    RigMsg::Link(RigLink::Lost { reason }) => return Err(reason),
                    _ => {}
                }
            }
            Err("the poller stopped".to_string())
        })
        .await;
        task.abort();
        server.shutdown().await;
        assert_eq!(up, Ok(Ok(true)), "link up, with the radio's caps");
    }

    #[test]
    fn dump_caps_answers_under_its_header_when_extended() {
        let (mut e, _log) = icom();
        assert!(e.answer("+\\dump_caps").unwrap().starts_with("dump_caps:\nCaps dump for model: 1\n"));
        assert!(e.answer("\\dump_caps").unwrap().starts_with("Caps dump for model: 1\n"));
    }

    /// Stopping the server is awaited: when it returns, the radio is unkeyed and
    /// its port is closed, so a new engine can open it at once.
    #[tokio::test]
    async fn shutdown_returns_with_the_radio_unkeyed_and_its_port_released() {
        let (e, log) = icom();
        let server = CatServer::start("127.0.0.1:0".parse().unwrap(), e).await.unwrap();
        let addr = server.addr;
        let mut c = TcpStream::connect(addr).await.unwrap();
        c.write_all(b"T 1\n").await.unwrap();
        let mut buf = [0u8; 16];
        let _ = c.read(&mut buf).await.unwrap();
        assert!(log.lock().unwrap().keyed);
        server.shutdown().await;
        assert!(!log.lock().unwrap().keyed, "unkeyed before shutdown returned");
        assert!(TcpStream::connect(addr).await.is_err(), "no longer listening");
    }

    #[tokio::test]
    async fn a_line_that_never_ends_closes_the_connection() {
        let (e, _) = icom();
        let server = CatServer::start("127.0.0.1:0".parse().unwrap(), e).await.unwrap();
        let mut c = TcpStream::connect(server.addr).await.unwrap();
        c.write_all(&vec![b'x'; 64 * 1024]).await.unwrap();
        let mut buf = [0u8; 16];
        let n = tokio::time::timeout(std::time::Duration::from_secs(2), c.read(&mut buf))
            .await
            .expect("closed, not waiting for more")
            .unwrap_or(0);
        assert_eq!(n, 0);
        // A new client is still served.
        let mut d = TcpStream::connect(server.addr).await.unwrap();
        d.write_all(
            b"f
",
        )
        .await
        .unwrap();
        let n = d.read(&mut buf).await.unwrap();
        assert!(String::from_utf8_lossy(&buf[..n]).starts_with("14074000"));
    }

    #[tokio::test]
    async fn a_client_over_tcp_gets_the_same_answers() {
        let (e, log) = icom();
        let server = CatServer::start("127.0.0.1:0".parse().unwrap(), e).await.unwrap();
        let mut c = TcpStream::connect(server.addr).await.unwrap();
        c.write_all(b"+F 10136000\n+f\n").await.unwrap();
        let mut got = String::new();
        let mut buf = [0u8; 256];
        while !got.contains("Frequency") {
            let n = c.read(&mut buf).await.unwrap();
            got.push_str(&String::from_utf8_lossy(&buf[..n]));
        }
        assert!(got.contains("set_freq:\nRPRT 0\n") && got.contains("Frequency: 10136000"), "{got:?}");
        assert_eq!(log.lock().unwrap().freq, 10_136_000);
        assert_eq!(server.freq().await.unwrap(), 10_136_000, "the app reads through the same line");
    }

    /// The radio's own log once everything sent to the server has been dealt
    /// with: the connection is closed from the server's side.
    async fn send_and_wait_for_close(server: &CatServer, bytes: &[u8]) {
        let mut c = TcpStream::connect(server.addr).await.unwrap();
        c.write_all(bytes).await.unwrap();
        let mut buf = [0u8; 256];
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while c.read(&mut buf).await.is_ok_and(|n| n > 0) {}
        })
        .await
        .expect("the server closed the connection");
    }

    /// A web page can send a request to any port on this machine, with a body
    /// and a URL of its choosing: none of it may reach the radio.
    #[tokio::test]
    async fn a_web_request_reaches_nothing_on_the_radio() {
        let (e, log) = icom();
        let server = CatServer::start("127.0.0.1:0".parse().unwrap(), e).await.unwrap();
        let sent_before = log.lock().unwrap().sent.len();
        let body = "\nT 1\nF 7105000\n";
        let long = "a".repeat(8000);
        for request in [
            format!("POST / HTTP/1.1\r\nHost: x\r\nContent-Type: text/plain\r\n\r\n{body}"),
            format!("POST /{long} HTTP/1.1\r\n\r\n{body}"),
            format!("GET / HTTP/1.1\r\n\r\n{body}"),
            format!("HEAD / HTTP/1.1\r\n\r\n{body}"),
            format!("OPTIONS / HTTP/1.1\r\n\r\n{body}"),
            // The start of an https:// request (a TLS handshake record).
            format!("\u{16}\u{3}\u{1}\u{0}@{body}"),
        ] {
            send_and_wait_for_close(&server, request.as_bytes()).await;
            let log = log.lock().unwrap();
            assert_eq!(
                log.sent.len(),
                sent_before,
                "nothing was sent to the radio for {:?}",
                &request[..12.min(request.len())]
            );
        }
        assert!(!log.lock().unwrap().keyed);
    }

    /// Waits up to two seconds for the radio to be unkeyed.
    async fn unkeyed_soon(log: &Arc<Mutex<super::fake::Log>>) -> bool {
        for _ in 0..200 {
            if !log.lock().unwrap().keyed {
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        false
    }

    async fn ask(c: &mut TcpStream, line: &str) -> String {
        c.write_all(line.as_bytes()).await.unwrap();
        let mut buf = [0u8; 64];
        let n = c.read(&mut buf).await.unwrap();
        String::from_utf8_lossy(&buf[..n]).into_owned()
    }

    #[tokio::test]
    async fn a_client_that_keyed_the_radio_and_left_is_unkeyed() {
        let (e, log) = icom();
        let server = CatServer::start("127.0.0.1:0".parse().unwrap(), e).await.unwrap();
        let mut c = TcpStream::connect(server.addr).await.unwrap();
        assert_eq!(ask(&mut c, "T 1\n").await, "RPRT 0\n");
        assert!(log.lock().unwrap().keyed);
        drop(c);
        assert!(unkeyed_soon(&log).await, "still transmitting after its client left");
        let mut d = TcpStream::connect(server.addr).await.unwrap();
        assert_eq!(ask(&mut d, "t\n").await, "0\n");
    }

    #[tokio::test]
    async fn only_the_client_that_last_keyed_unkeys_by_leaving() {
        let (e, log) = icom();
        let server = CatServer::start("127.0.0.1:0".parse().unwrap(), e).await.unwrap();
        let mut modem = TcpStream::connect(server.addr).await.unwrap();
        let mut other = TcpStream::connect(server.addr).await.unwrap();
        ask(&mut modem, "T 1\n").await;
        // A client that only reads comes and goes mid-transmission.
        ask(&mut other, "f\n").await;
        send_and_wait_for_close(&server, b"q\n").await;
        drop(other);
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert!(log.lock().unwrap().keyed, "another client's leaving cut the transmission");
        // The key passes to whoever asked last.
        let mut second = TcpStream::connect(server.addr).await.unwrap();
        ask(&mut second, "T 1\n").await;
        drop(modem);
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert!(log.lock().unwrap().keyed);
        drop(second);
        assert!(unkeyed_soon(&log).await);
    }

    /// Audit L21: two connections keyed; the last one leaving does not cut
    /// the other's transmission. The radio unkeys when both have gone.
    #[tokio::test]
    async fn a_keyer_leaving_keeps_the_others_transmission() {
        let (e, log) = icom();
        let server = CatServer::start("127.0.0.1:0".parse().unwrap(), e).await.unwrap();
        let mut modem = TcpStream::connect(server.addr).await.unwrap();
        let mut second = TcpStream::connect(server.addr).await.unwrap();
        ask(&mut modem, "T 1\n").await;
        ask(&mut second, "T 1\n").await;
        drop(second);
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert!(log.lock().unwrap().keyed, "the modem's transmission was cut");
        drop(modem);
        assert!(unkeyed_soon(&log).await);
    }

    // The transmit time limit.

    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;
    use tokio::time::Instant;

    /// An IC-7300 whose stop command fails while `stuck` is set.
    struct Stuck {
        fake: FakeRadio,
        stuck: Arc<AtomicBool>,
        stops: Arc<AtomicUsize>,
    }

    impl Port for Stuck {
        fn transact(&mut self, cmd: &[u8], reply: Reply) -> io::Result<Vec<u8>> {
            if radio("Icom IC-7300").ptt_off.iter().any(|c| c == cmd) {
                self.stops.fetch_add(1, Ordering::SeqCst);
                if self.stuck.load(Ordering::SeqCst) {
                    return Err(io::Error::other("the radio does not answer"));
                }
            }
            self.fake.transact(cmd, reply)
        }
    }

    fn stuck_icom() -> (Engine, Arc<AtomicBool>, Arc<AtomicUsize>) {
        let (fake, _) = FakeRadio::new(radio("Icom IC-7300"), "FEFEE09403", "FD", true);
        let (stuck, stops) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
        let port = Stuck { fake, stuck: stuck.clone(), stops: stops.clone() };
        let e = Engine::new(radio("Icom IC-7300"), Box::new(port));
        stuck.store(true, Ordering::SeqCst);
        stops.store(0, Ordering::SeqCst);
        (e, stuck, stops)
    }

    fn secs(t0: Instant, s: u64) -> Instant {
        t0 + Duration::from_secs(s)
    }

    #[test]
    fn the_limit_stops_a_transmission_at_60_seconds_and_not_before() {
        assert_eq!(TX_LIMIT, Duration::from_secs(60));
        assert_eq!(TX_STOP_RETRY, Duration::from_secs(1));
        let (mut e, log) = icom();
        let t0 = Instant::now();
        e.answer("T 1");
        assert_eq!(e.enforce_limit(secs(t0, 59)), None);
        assert!(log.lock().unwrap().keyed);
        assert_eq!(e.enforce_limit(secs(t0, 61)), Some(TxLimitEvent::Stopped));
        assert!(!log.lock().unwrap().keyed);
        assert_eq!(e.answer("t").unwrap(), "0\n");
        assert_eq!(e.enforce_limit(secs(t0, 62)), None);
    }

    #[test]
    fn repeating_the_transmit_command_does_not_extend_it() {
        let (mut e, _) = icom();
        e.answer("T 1");
        let t0 = Instant::now();
        std::thread::sleep(Duration::from_millis(50));
        e.answer("T 1");
        assert_eq!(e.enforce_limit(t0 + TX_LIMIT), Some(TxLimitEvent::Stopped));
    }

    #[test]
    fn a_new_transmission_gets_a_full_limit() {
        let (mut e, _) = icom();
        e.answer("T 1");
        e.answer("T 0");
        std::thread::sleep(Duration::from_millis(50));
        let t1 = Instant::now();
        e.answer("T 1");
        assert_eq!(e.enforce_limit(t1 + TX_LIMIT - Duration::from_millis(10)), None);
    }

    #[test]
    fn after_the_limit_transmit_is_refused_until_a_stop_command() {
        let (mut e, log) = icom();
        let t0 = Instant::now();
        e.answer("T 1");
        e.enforce_limit(secs(t0, 61));
        let sent = log.lock().unwrap().sent.len();
        assert_eq!(e.answer("T 1").unwrap(), "RPRT -9\n");
        assert!(!log.lock().unwrap().keyed);
        assert_eq!(log.lock().unwrap().sent.len(), sent, "nothing reaches the radio");
        assert_eq!(e.answer("T 0").unwrap(), "RPRT 0\n");
        assert_eq!(e.answer("T 1").unwrap(), "RPRT 0\n");
        assert!(log.lock().unwrap().keyed);
    }

    #[test]
    fn the_hold_ends_when_the_program_that_keyed_leaves() {
        let (mut e, _) = icom();
        let t0 = Instant::now();
        e.answer_client(1, "T 1");
        e.enforce_limit(secs(t0, 61));
        assert_eq!(e.answer_client(2, "T 1").unwrap(), "RPRT -9\n");
        e.client_left(2);
        assert_eq!(e.answer_client(3, "T 1").unwrap(), "RPRT -9\n", "a refused request is not the keyer");
        e.client_left(1);
        assert_eq!(e.answer_client(3, "T 1").unwrap(), "RPRT 0\n");
    }

    #[test]
    fn a_failing_stop_is_reported_once_and_retried_every_second() {
        let (mut e, stuck, stops) = stuck_icom();
        let t0 = Instant::now();
        e.answer("T 1");
        assert_eq!(e.enforce_limit(secs(t0, 61)), Some(TxLimitEvent::StopFailed));
        assert_eq!(e.answer("t").unwrap(), "1\n", "still reported as transmitting");
        assert_eq!(stops.load(Ordering::SeqCst), 1);
        assert_eq!(e.enforce_limit(secs(t0, 61) + Duration::from_millis(500)), None);
        assert_eq!(stops.load(Ordering::SeqCst), 1, "not before a second has passed");
        assert_eq!(e.enforce_limit(secs(t0, 62)), None, "reported once");
        assert_eq!(stops.load(Ordering::SeqCst), 2);
        stuck.store(false, Ordering::SeqCst);
        assert_eq!(e.enforce_limit(secs(t0, 63)), Some(TxLimitEvent::Stopped));
        assert_eq!(e.answer("t").unwrap(), "0\n");
    }

    #[test]
    fn a_stop_command_from_a_client_ends_a_reported_failure() {
        let (mut e, stuck, _) = stuck_icom();
        let t0 = Instant::now();
        e.answer("T 1");
        assert_eq!(e.enforce_limit(secs(t0, 61)), Some(TxLimitEvent::StopFailed));
        stuck.store(false, Ordering::SeqCst);
        assert_eq!(e.answer("T 0").unwrap(), "RPRT 0\n");
        let soon = secs(t0, 61) + Duration::from_millis(100);
        assert_eq!(e.enforce_limit(soon), Some(TxLimitEvent::Stopped));
        assert_eq!(e.enforce_limit(soon), None);
    }

    #[test]
    fn a_new_transmission_before_the_next_check_still_reports_the_recovery() {
        let (mut e, stuck, _) = stuck_icom();
        let t0 = Instant::now();
        e.answer("T 1");
        assert_eq!(e.enforce_limit(secs(t0, 61)), Some(TxLimitEvent::StopFailed));
        stuck.store(false, Ordering::SeqCst);
        e.answer("T 0");
        assert_eq!(e.answer("T 1").unwrap(), "RPRT 0\n");
        assert_eq!(e.enforce_limit(Instant::now()), Some(TxLimitEvent::Stopped));
        assert_eq!(e.answer("t").unwrap(), "1\n", "the new transmission has its own limit");
        stuck.store(true, Ordering::SeqCst);
        assert_eq!(e.enforce_limit(secs(Instant::now(), 61)), Some(TxLimitEvent::StopFailed), "reported again");
    }

    #[test]
    fn a_partly_sent_transmit_command_is_still_limited() {
        struct KeyThenFail(FakeRadio);
        impl Port for KeyThenFail {
            fn transact(&mut self, cmd: &[u8], reply: Reply) -> io::Result<Vec<u8>> {
                let sent = self.0.transact(cmd, reply);
                if radio("Icom IC-7300").ptt_on.iter().any(|c| c == cmd) {
                    return Err(io::Error::other("sent, then the line failed"));
                }
                sent
            }
        }
        let (fake, log) = FakeRadio::new(radio("Icom IC-7300"), "FEFEE09403", "FD", true);
        let mut e = Engine::new(radio("Icom IC-7300"), Box::new(KeyThenFail(fake)));
        let t0 = Instant::now();
        assert_eq!(e.answer("T 1").unwrap(), "RPRT -6\n");
        assert_eq!(e.enforce_limit(secs(t0, 61)), Some(TxLimitEvent::Stopped));
        assert!(!log.lock().unwrap().keyed);
    }

    #[test]
    fn a_failed_ordinary_stop_does_not_escape_the_limit() {
        let (mut e, stuck, _) = stuck_icom();
        let t0 = Instant::now();
        e.answer("T 1");
        assert_eq!(e.answer("T 0").unwrap(), "RPRT -6\n");
        stuck.store(false, Ordering::SeqCst);
        assert_eq!(e.enforce_limit(secs(t0, 59)), None);
        assert_eq!(e.enforce_limit(secs(t0, 61)), Some(TxLimitEvent::Stopped));
    }

    #[test]
    fn a_disconnect_during_a_failing_stop_keeps_retrying() {
        let (mut e, stuck, _) = stuck_icom();
        let t0 = Instant::now();
        e.answer_client(1, "T 1");
        assert_eq!(e.enforce_limit(secs(t0, 61)), Some(TxLimitEvent::StopFailed));
        e.client_left(1);
        stuck.store(false, Ordering::SeqCst);
        assert_eq!(e.enforce_limit(secs(t0, 63)), Some(TxLimitEvent::Stopped));
        assert_eq!(e.answer("t").unwrap(), "0\n");
        assert_eq!(e.answer_client(2, "T 1").unwrap(), "RPRT 0\n", "the keyer has left: nothing to hold against");
    }

    /// An engine before this one may have left the radio keyed (a crash, or a
    /// stop that never got through).
    #[test]
    fn a_new_engine_sends_the_stop_command() {
        let (_, log) = icom();
        assert_eq!(log.lock().unwrap().sent.last(), radio("Icom IC-7300").ptt_off.last());
    }

    #[test]
    fn a_stop_still_owed_is_retried_until_it_works() {
        let (mut e, stuck, stops) = stuck_icom();
        e.owe_stop();
        assert_eq!(e.answer("t").unwrap(), "1\n", "not known to have stopped");
        let t0 = Instant::now();
        assert_eq!(e.enforce_limit(t0), None, "the failure was reported by the engine before");
        assert_eq!(stops.load(Ordering::SeqCst), 1, "tried at once, with no new limit to wait for");
        stuck.store(false, Ordering::SeqCst);
        assert_eq!(e.enforce_limit(secs(t0, 1)), Some(TxLimitEvent::Stopped));
        assert_eq!(e.answer("t").unwrap(), "0\n");
        assert_eq!(e.answer_client(1, "T 1").unwrap(), "RPRT 0\n", "nobody here to hold against");
    }

    #[test]
    fn a_released_engine_reports_nothing() {
        let (mut e, _, _) = stuck_icom();
        let t0 = Instant::now();
        e.answer("T 1");
        assert_eq!(e.enforce_limit(secs(t0, 61)), Some(TxLimitEvent::StopFailed));
        e.release();
        assert_eq!(e.enforce_limit(secs(t0, 120)), None);
    }

    /// Real time: the server's own watchdog applies the limit, and shutting
    /// down ends the reports.
    #[tokio::test]
    async fn the_server_enforces_the_limit_and_reports_it() {
        let (mut e, log) = icom();
        e.set_limit(Duration::from_millis(300));
        let mut events = e.limit_events();
        let server = CatServer::start("127.0.0.1:0".parse().unwrap(), e).await.unwrap();
        let mut c = TcpStream::connect(server.addr).await.unwrap();
        assert_eq!(ask(&mut c, "T 1\n").await, "RPRT 0\n");
        let first = tokio::time::timeout(Duration::from_secs(3), events.recv()).await.expect("reported");
        assert_eq!(first, Some(TxLimitEvent::Stopped));
        assert!(!log.lock().unwrap().keyed);
        assert_eq!(ask(&mut c, "t\n").await, "0\n", "the connection stays open");
        tokio::time::timeout(Duration::from_secs(3), server.shutdown()).await.expect("shut down");
        let after = tokio::time::timeout(Duration::from_secs(3), events.recv()).await.expect("the channel ends");
        assert_eq!(after, None);
    }
}
