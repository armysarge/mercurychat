//! Deterministic fake Mercury pair (L0 harness, docs/07 §4).
//!
//! Two fake TNCs on ephemeral loopback ports. CONNECT on one side reaches the
//! other when its MYCALL matches and LISTEN is ON; data written to one data
//! socket is delivered to the other in small random pieces, so every reader
//! sees split TCP reads. Fault injection: hold bytes "in flight", drop the RF
//! link, or kill a station's client sockets. This is NOT a waveform test.

use crate::Callsign;
use rand::Rng;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Notify};

/// Called with each `PTT ON` (true) / `PTT OFF` (false) a station is sent.
type PttHook = std::sync::Arc<dyn Fn(bool) + Send + Sync>;

#[derive(Default)]
struct Station {
    /// The simulator's rig follows this station's PTT.
    ptt_hook: Option<PttHook>,
    mycall: Option<String>,
    listen: bool,
    ctrl_tx: Option<mpsc::UnboundedSender<String>>,
    data_tx: Option<mpsc::UnboundedSender<Vec<u8>>>,
    bcast_tx: Option<mpsc::UnboundedSender<Vec<u8>>>,
    /// Listen mode set by `MODE n` (None: Mercury's default, 1).
    mode: Option<u8>,
    monitor: bool,
    /// Report no monitored broadcast (fault injection).
    mute_reports: bool,
    mode_wrong: bool,
    /// Answer `LISTEN ON` with WRONG (fault injection).
    listen_wrong: bool,
    /// Answer `LISTEN OFF` with WRONG (fault injection); the setting stays.
    listen_off_wrong: bool,
    /// Hears no call, whatever LISTEN says (fault injection).
    deaf: bool,
    /// An older Mercury: no TUNE at all (every TUNE is WRONG).
    no_tune: bool,
    /// Answer every TUNE level with WRONG (fault injection).
    tune_wrong: bool,
    /// The tuning carrier's level while it is on.
    tune: Option<String>,
    busy_detect: bool,
    /// `[crypto] mode = optional` (off by default, as Mercury's).
    crypto: bool,
    /// The client sent `ENCRYPT OFF`; forgotten when it leaves.
    encrypt_off: bool,
    /// Answer every `ENCRYPT` with WRONG (fault injection).
    encrypt_wrong: bool,
    /// Send no `ENCRYPTED LINK` / `UNENCRYPTED LINK` line (fault injection).
    mute_link_line: bool,
    /// Read commands with this first word and never answer them (fault injection).
    unanswered: Option<String>,
    /// `peers_dir`: per peer callsign, whether the key held for it is its own.
    trusts: std::collections::HashMap<String, bool>,
}

impl Station {
    fn listen_mode(&self) -> u8 {
        self.mode.unwrap_or(1)
    }

    /// Whether the sessions this station's client makes and answers can be
    /// encrypted.
    fn encryption_ready(&self) -> bool {
        self.crypto && !self.encrypt_off
    }

    fn encryption_status(&self) -> &'static str {
        if self.encryption_ready() {
            "ENCRYPTION READY"
        } else {
            "ENCRYPTION DISABLED"
        }
    }
}

#[derive(Default)]
struct Shared {
    st: [Station; 2],
    session: Option<(String, String)>,
    hold: bool,
    /// Hold only what station `i` sends.
    hold_from: [bool; 2],
    /// A CONNECT nobody answers stays pending (Mercury keeps retrying).
    unanswered_calls: bool,
    /// How long `LISTEN ON` takes to be answered.
    listen_delay: Duration,
    /// DISCONNECT is acknowledged but the link stays up until `drop_link`.
    hold_disconnect: bool,
    held: Vec<(usize, Vec<u8>)>,
    /// Drain model: what station `i` sent waits here and leaves at `drain[i]`
    /// bytes a second, with `BUFFER` reporting what remains.
    drain: [Option<f64>; 2],
    txq: [Vec<u8>; 2],
    /// Like Mercury (1.9.28, `ARQ_TD_DRAINING`): a DISCONNECT from station
    /// `i` sends what it still holds first, then ends the link.
    disconnect_after_drain: [bool; 2],
    /// Bytes delivered to the far data socket, per direction (0: A->B, 1: B->A).
    delivered: [u64; 2],
    log: Vec<String>,
    /// Broadcasts put on the air, as (sender, payload after truncation).
    bcast_log: Vec<(usize, Vec<u8>)>,
}

pub struct FakeNet {
    pub a_base: u16,
    pub b_base: u16,
    /// Broadcast (KISS) ports, one client each, as Mercury.
    pub a_bcast: u16,
    pub b_bcast: u16,
    shared: Arc<Mutex<Shared>>,
    kick: [Arc<Notify>; 2],
    connect_delay: Duration,
}

/// A listener on a free ephemeral loopback port. Windows sometimes refuses a bind for a moment
/// (the port was just released, or is held by another test's socket), so a refusal is retried.
async fn bind_any() -> TcpListener {
    let mut last = None;
    for _ in 0..100 {
        match TcpListener::bind(("127.0.0.1", 0)).await {
            Ok(l) => return l,
            Err(e) => last = Some(e),
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("no free loopback port after 100 tries: {:?}", last);
}

/// Reserve a free even/odd port pair base..base+1 on loopback.
async fn bind_pair() -> (TcpListener, TcpListener, u16) {
    loop {
        let l = bind_any().await;
        let p = l.local_addr().unwrap().port();
        if p == u16::MAX {
            continue;
        }
        if let Ok(l2) = TcpListener::bind(("127.0.0.1", p + 1)).await {
            return (l, l2, p);
        }
    }
}

impl FakeNet {
    pub async fn start() -> Arc<FakeNet> {
        let (ac, ad, a_base) = bind_pair().await;
        let a_bl = bind_any().await;
        FakeNet::start_with(ac, ad, a_base, a_bl).await
    }

    /// Station A on the given control (and control + 1 data) and broadcast
    /// ports, as a real Mercury started with `-p`/`-b`; B on ephemeral ports.
    pub async fn start_at(a_base: u16, a_bcast: u16) -> std::io::Result<Arc<FakeNet>> {
        let ac = TcpListener::bind(("127.0.0.1", a_base)).await?;
        let ad = TcpListener::bind(("127.0.0.1", a_base.checked_add(1).unwrap_or(0))).await?;
        let a_bl = TcpListener::bind(("127.0.0.1", a_bcast)).await?;
        Ok(FakeNet::start_with(ac, ad, a_base, a_bl).await)
    }

    async fn start_with(ac: TcpListener, ad: TcpListener, a_base: u16, a_bl: TcpListener) -> Arc<FakeNet> {
        let (bc, bd, b_base) = bind_pair().await;
        let b_bl = bind_any().await;
        let net = Arc::new(FakeNet {
            a_base,
            b_base,
            a_bcast: a_bl.local_addr().unwrap().port(),
            b_bcast: b_bl.local_addr().unwrap().port(),
            shared: Arc::default(),
            kick: [Arc::new(Notify::new()), Arc::new(Notify::new())],
            connect_delay: Duration::from_millis(50),
        });
        for (i, (c, d)) in [(ac, ad), (bc, bd)].into_iter().enumerate() {
            tokio::spawn(control_accept(net.clone(), i, c));
            tokio::spawn(data_accept(net.clone(), i, d));
        }
        tokio::spawn(bcast_accept(net.clone(), 0, a_bl));
        tokio::spawn(bcast_accept(net.clone(), 1, b_bl));
        net
    }

    /// Stop forwarding data; bytes accumulate as "in flight".
    pub fn set_hold(&self, hold: bool) {
        self.shared.lock().unwrap().hold = hold;
    }

    /// Hold only what station `from` sends (its modem keeps it).
    pub fn set_hold_from(&self, from: usize, hold: bool) {
        self.shared.lock().unwrap().hold_from[from] = hold;
    }

    /// How many writes are held.
    pub fn held_len(&self) -> usize {
        self.shared.lock().unwrap().held.len()
    }

    /// Remove and return the held writes, as (sender, bytes).
    pub fn take_held(&self) -> Vec<(usize, Vec<u8>)> {
        std::mem::take(&mut self.shared.lock().unwrap().held)
    }

    /// Deliver `bytes` as if station `from` had just sent them.
    pub fn inject(&self, from: usize, bytes: Vec<u8>) {
        deliver(&mut self.shared.lock().unwrap(), from, bytes);
    }

    /// Send a raw control line to station `to` (fault injection).
    pub fn send_control(&self, to: usize, line: &str) {
        send_line(&self.shared.lock().unwrap(), to, line);
    }

    /// Bring a link up as Mercury would, but with a CONNECTED line of the
    /// test's choosing, sent to station `to` only.
    pub fn raw_connected(&self, to: usize, line: &str) {
        let mut s = self.shared.lock().unwrap();
        s.session = Some(("?".into(), "?".into()));
        send_line(&s, to, line);
    }

    /// Run station `i` with `[crypto] mode = optional` (true) or `off`.
    pub fn set_crypto(&self, i: usize, on: bool) {
        self.shared.lock().unwrap().st[i].crypto = on;
    }

    /// What station `i` holds in `peers_dir` for `peer`: its real key
    /// (`Some(true)`), another key (`Some(false)`), or none (`None`).
    pub fn set_trusts(&self, i: usize, peer: &str, ok: Option<bool>) {
        let mut s = self.shared.lock().unwrap();
        match ok {
            Some(ok) => s.st[i].trusts.insert(peer.to_string(), ok),
            None => s.st[i].trusts.remove(peer),
        };
    }

    /// Make station `i` answer every `ENCRYPT` with WRONG.
    pub fn set_encrypt_wrong(&self, i: usize, on: bool) {
        self.shared.lock().unwrap().st[i].encrypt_wrong = on;
    }

    /// Station `i` gets no link line after CONNECTED.
    pub fn set_mute_link_line(&self, i: usize, on: bool) {
        self.shared.lock().unwrap().st[i].mute_link_line = on;
    }

    /// Calls to an unreachable station stay pending instead of failing.
    pub fn set_unanswered_calls(&self, on: bool) {
        self.shared.lock().unwrap().unanswered_calls = on;
    }

    /// `LISTEN ON` is answered only after `delay`.
    pub fn set_listen_delay(&self, delay: Duration) {
        self.shared.lock().unwrap().listen_delay = delay;
    }

    /// A DISCONNECT is answered OK but does not end the link (until `drop_link`).
    pub fn set_hold_disconnect(&self, on: bool) {
        self.shared.lock().unwrap().hold_disconnect = on;
    }

    /// Deliver held bytes (to whichever far data socket is attached now).
    pub fn release_held(&self) {
        let mut s = self.shared.lock().unwrap();
        s.hold = false;
        let held = std::mem::take(&mut s.held);
        for (from, bytes) in held {
            deliver(&mut s, from, bytes);
        }
    }

    /// RF link lost: both hosts hear DISCONNECTED, held bytes vanish.
    /// Model a slow link from station `i`: its bytes leave the modem queue at
    /// `bytes_per_sec` (reported by `BUFFER` every 100 ms), as on the air.
    pub fn set_drain_rate(&self, i: usize, bytes_per_sec: f64) {
        let first = {
            let mut s = self.shared.lock().unwrap();
            let first = s.drain[i].is_none();
            s.drain[i] = Some(bytes_per_sec);
            first
        };
        if first {
            tokio::spawn(drain_queue(self.shared.clone(), i));
        }
    }

    pub fn drop_link(&self) {
        let mut s = self.shared.lock().unwrap();
        s.held.clear();
        s.txq = Default::default();
        if s.session.take().is_some() {
            for i in 0..2 {
                send_line(&s, i, "DISCONNECTED");
            }
        }
    }

    /// Close station `i`'s client sockets from the modem side. The RF session
    /// is kept, as Mercury keeps it when its host program vanishes.
    pub fn kill_client(&self, i: usize) {
        {
            let mut s = self.shared.lock().unwrap();
            s.st[i].ctrl_tx = None;
            s.st[i].data_tx = None;
            s.st[i].bcast_tx = None;
        }
        self.kick[i].notify_waiters();
    }

    /// Make station `i` answer `MODE n` with WRONG (an unsupported mode).
    /// Call `hook` with every PTT change station `i` is told of, as a radio
    /// keyed by that station's Mercury would follow it (the simulator's rig).
    pub fn on_ptt(&self, i: usize, hook: impl Fn(bool) + Send + Sync + 'static) {
        self.shared.lock().unwrap().st[i].ptt_hook = Some(std::sync::Arc::new(hook));
    }

    /// Set station `i`'s listen mode as `MODE n` would: for a side the test
    /// drives by hand, standing in for another MercuryChat (which sets
    /// `kiss::BROADCAST_MODE` at attach). Broadcasts reach only a station
    /// listening on the sender's mode.
    pub fn set_listen_mode(&self, i: usize, mode: u8) {
        self.shared.lock().unwrap().st[i].mode = Some(mode);
    }

    /// Make station `i` an older Mercury without TUNE.
    pub fn set_no_tune(&self, i: usize, on: bool) {
        self.shared.lock().unwrap().st[i].no_tune = on;
    }

    /// Make station `i` answer every TUNE level with WRONG.
    pub fn set_tune_wrong(&self, i: usize, on: bool) {
        self.shared.lock().unwrap().st[i].tune_wrong = on;
    }

    /// Station `i`'s tuning carrier level while it is on.
    pub fn tuning(&self, i: usize) -> Option<String> {
        self.shared.lock().unwrap().st[i].tune.clone()
    }

    pub fn set_mode_wrong(&self, i: usize, wrong: bool) {
        self.shared.lock().unwrap().st[i].mode_wrong = wrong;
    }

    /// Make station `i` take every command whose first word is `word` and
    /// never answer it, as a Mercury that has stopped answering; `None` ends it.
    pub fn set_unanswered(&self, i: usize, word: Option<&str>) {
        self.shared.lock().unwrap().st[i].unanswered = word.map(str::to_string);
    }

    /// Make station `i` answer `LISTEN ON` with WRONG.
    pub fn set_listen_wrong(&self, i: usize, wrong: bool) {
        self.shared.lock().unwrap().st[i].listen_wrong = wrong;
    }

    /// Make station `i` answer `LISTEN OFF` with WRONG (and stay listening).
    pub fn set_listen_off_wrong(&self, i: usize, wrong: bool) {
        self.shared.lock().unwrap().st[i].listen_off_wrong = wrong;
    }

    /// A client of station `i` is still connected on some port. A newcomer is
    /// refused until the fake has noticed the last one leaving.
    pub fn has_client(&self, i: usize) -> bool {
        let s = self.shared.lock().unwrap();
        s.st[i].ctrl_tx.is_some() || s.st[i].data_tx.is_some() || s.st[i].bcast_tx.is_some()
    }

    /// Station `i` gets broadcasts with no monitor report of them.
    pub fn set_mute_reports(&self, i: usize, on: bool) {
        self.shared.lock().unwrap().st[i].mute_reports = on;
    }

    /// Station `i` hears no call from the next CONNECT on, as when the other
    /// station is out of range. `LISTEN OFF` from an app is not this: the app
    /// sends it some time after a link ends, and a call can get there first.
    pub fn set_deaf(&self, i: usize, on: bool) {
        self.shared.lock().unwrap().st[i].deaf = on;
    }

    /// Whether station `i` is listening now, as the fake modem sees it.
    pub fn listening(&self, i: usize) -> bool {
        self.shared.lock().unwrap().st[i].listen
    }

    /// Station `from` calls CQ with no host of its own driving it (the
    /// simulator's peer): station `to` hears it as a real Mercury reports it,
    /// CQFRAME then (with MONITOR on) the MONITOR line. Nothing goes out while
    /// a session is up, as on the air.
    pub fn air_cq(&self, from: usize, call: &str, bw: &str) {
        let s = self.shared.lock().unwrap();
        if s.session.is_some() {
            return;
        }
        let to = 1 - from;
        send_line(&s, to, &format!("CQFRAME {call} {bw}"));
        if s.st[to].monitor {
            send_line(&s, to, &format!("MONITOR DATAC16 CQ FROM={call} BW={bw} SNR=7.5"));
        }
    }

    /// Station `from` broadcasts `payload` on its listen mode with no host of
    /// its own (the simulator's peer). Same rules as a KISS frame from a host:
    /// dropped while a session is up, cut to the wrapped capacity, heard only
    /// on the same listen mode. Returns whether it went on the air.
    pub fn air_broadcast(&self, from: usize, mut payload: Vec<u8>) -> bool {
        let mut s = self.shared.lock().unwrap();
        if s.session.is_some() {
            return false;
        }
        let mode = s.st[from].listen_mode();
        if let Some(cap) = crate::kiss::wrapped_capacity(mode) {
            payload.truncate(cap);
        }
        s.bcast_log.push((from, payload.clone()));
        let to = 1 - from;
        if s.st[to].listen_mode() == mode {
            if let Some(tx) = &s.st[to].bcast_tx {
                let _ = tx.send(crate::kiss::encode(crate::kiss::CMD_DATA_STD, &payload));
            }
            report_broadcast(&s, to, mode);
        }
        true
    }

    /// Broadcasts put on the air, as (sender, payload as transmitted). Dropped
    /// ones (session up) are not listed; over-capacity ones are truncated.
    pub fn broadcast_log(&self) -> Vec<(usize, Vec<u8>)> {
        self.shared.lock().unwrap().bcast_log.clone()
    }

    pub fn session_up(&self) -> bool {
        self.shared.lock().unwrap().session.is_some()
    }

    pub fn delivered(&self) -> [u64; 2] {
        self.shared.lock().unwrap().delivered
    }

    pub fn log(&self) -> Vec<String> {
        self.shared.lock().unwrap().log.clone()
    }
}

fn send_line(s: &Shared, i: usize, line: &str) {
    if let Some(tx) = &s.st[i].ctrl_tx {
        let _ = tx.send(format!("{line}\r"));
    }
    if let Some(hook) = &s.st[i].ptt_hook {
        match line {
            "PTT ON" => hook(true),
            "PTT OFF" => hook(false),
            _ => {}
        }
    }
}

/// What a station with MONITOR on is told of a wrapped broadcast it decoded
/// on `mode`: Mercury names the frame's size (less its CRC), not the sender.
fn report_broadcast(s: &Shared, to: usize, mode: u8) {
    if !s.st[to].monitor || s.st[to].mute_reports {
        return;
    }
    if let Some((name, frame)) = crate::kiss::listen_mode_frame(mode) {
        send_line(s, to, &format!("MONITOR {name} BCAST_DATA LEN={} SNR=7.5", frame - 2));
    }
}

fn deliver(s: &mut Shared, from: usize, bytes: Vec<u8>) {
    let to = 1 - from;
    s.delivered[from] += bytes.len() as u64;
    if let Some(tx) = &s.st[to].data_tx {
        // Split into random small pieces to exercise reassembly.
        let mut rng = rand::rng();
        let mut i = 0;
        while i < bytes.len() {
            let n = rng.random_range(1..=37).min(bytes.len() - i);
            let _ = tx.send(bytes[i..i + n].to_vec());
            i += n;
        }
    }
}

async fn control_accept(net: Arc<FakeNet>, i: usize, l: TcpListener) {
    loop {
        let Ok((sock, _)) = l.accept().await else { return };
        let occupied = net.shared.lock().unwrap().st[i].ctrl_tx.is_some();
        if occupied {
            drop(sock); // one-client rule: newcomer closed at once
            continue;
        }
        let (tx, rx) = mpsc::unbounded_channel();
        {
            let mut s = net.shared.lock().unwrap();
            s.st[i].ctrl_tx = Some(tx);
            if let Some(c) = s.st[i].mycall.clone() {
                send_line(&s, i, &format!("REGISTERED {c}"));
            }
        }
        tokio::spawn(control_conn(net.clone(), i, sock, rx));
    }
}

async fn control_conn(net: Arc<FakeNet>, i: usize, sock: TcpStream, mut rx: mpsc::UnboundedReceiver<String>) {
    let (mut r, mut w) = sock.into_split();
    let kick = net.kick[i].clone();
    let writer = tokio::spawn(async move {
        while let Some(line) = rx.recv().await {
            if w.write_all(line.as_bytes()).await.is_err() {
                break;
            }
        }
    });
    let mut parser = crate::control::LineParser::new();
    let mut buf = [0u8; 512];
    loop {
        let n = tokio::select! {
            r = r.read(&mut buf) => match r { Ok(0) | Err(_) => break, Ok(n) => n },
            _ = kick.notified() => break,
        };
        let Ok(lines) = parser.push(&buf[..n]) else { break };
        for line in lines {
            handle_command(&net, i, &line).await;
        }
    }
    writer.abort();
    let mut s = net.shared.lock().unwrap();
    s.st[i].ctrl_tx = None;
    s.st[i].encrypt_off = false;
}

/// What a call from station `i` (callsign `a`) to the other (`b`) can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionKeys {
    /// Both are ready and hold each other's key: an encrypted link.
    Both,
    /// A clear link.
    Clear,
    /// Both hold a key for the other, and one is not the other's: no link.
    Wrong,
}

fn session_keys(st: &[Station; 2], i: usize, a: &str, b: &str) -> SessionKeys {
    let (caller, callee) = (&st[i], &st[1 - i]);
    if !caller.encryption_ready() || !callee.encryption_ready() {
        return SessionKeys::Clear;
    }
    match (caller.trusts.get(b), callee.trusts.get(a)) {
        (Some(true), Some(true)) => SessionKeys::Both,
        (Some(_), Some(_)) => SessionKeys::Wrong,
        _ => SessionKeys::Clear,
    }
}

async fn handle_command(net: &Arc<FakeNet>, i: usize, line: &str) {
    let words: Vec<&str> = line.split_whitespace().collect();
    if words.as_slice() == ["LISTEN", "ON"] {
        let delay = net.shared.lock().unwrap().listen_delay;
        // Not even a zero sleep: tests with a paused clock would wait on it.
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
    }
    let mut s = net.shared.lock().unwrap();
    s.log.push(format!("{}> {line}", ["A", "B"][i]));
    if s.st[i].unanswered.is_some() && s.st[i].unanswered.as_deref() == words.first().copied() {
        return;
    }
    match words.as_slice() {
        ["MYCALL", c, ..] => {
            s.st[i].mycall = Some((*c).to_string());
            send_line(&s, i, "OK");
            send_line(&s, i, &format!("REGISTERED {c}"));
            if s.st[i].crypto {
                send_line(&s, i, s.st[i].encryption_status());
            }
        }
        // TNC.md ENCRYPT: OK, then what is now in effect, also with crypto off.
        ["ENCRYPT", _] if s.st[i].encrypt_wrong => send_line(&s, i, "WRONG"),
        ["ENCRYPT", v @ ("ON" | "OFF")] => {
            s.st[i].encrypt_off = *v == "OFF";
            send_line(&s, i, "OK");
            send_line(&s, i, s.st[i].encryption_status());
        }
        ["LISTEN", v] => {
            if (*v != "OFF" && s.st[i].listen_wrong) || (*v == "OFF" && s.st[i].listen_off_wrong) {
                send_line(&s, i, "WRONG");
            } else {
                s.st[i].listen = *v != "OFF";
                send_line(&s, i, "OK");
            }
        }
        ["MODE", n] => {
            let n = n.parse::<u8>();
            if s.session.is_some() {
                send_line(&s, i, "BUSY");
            } else if s.st[i].mode_wrong || n.is_err() {
                send_line(&s, i, "WRONG");
            } else {
                s.st[i].mode = n.ok();
                send_line(&s, i, "OK");
            }
        }
        ["MONITOR", v @ ("ON" | "OFF")] => {
            s.st[i].monitor = *v == "ON";
            send_line(&s, i, "OK");
        }
        // As 1.9.27: a CQ carries its source coded, A-Z, 0-9 and '-', at most 15.
        ["CQFRAME", c, _] if !Callsign::parse(c).is_ok_and(|c| c.can_cq()) => send_line(&s, i, "WRONG"),
        ["CQFRAME", c, bw] => {
            send_line(&s, i, "OK");
            let (c, bw) = ((*c).to_string(), (*bw).to_string());
            tokio::spawn(transmit_cq(net.clone(), i, c, bw));
        }
        // TNC.md BUSYDETECT: ON/OFF acknowledged, the bare query answers the state.
        ["BUSYDETECT", v @ ("ON" | "OFF")] => {
            s.st[i].busy_detect = *v == "ON";
            send_line(&s, i, "OK");
        }
        ["BUSYDETECT"] => {
            let on = if s.st[i].busy_detect { "ON" } else { "OFF" };
            send_line(&s, i, &format!("BUSYDETECT {on}"));
        }
        // TNC.md SN: the last frame's SNR, one decimal (0.0 before any).
        ["SN"] => send_line(&s, i, "SN 0.0"),
        ["PUBLIC", _] | ["CHAT", _] | ["COMPRESSION", _] => send_line(&s, i, "OK"),
        [bw] if bw.starts_with("BW") => send_line(&s, i, "OK"),
        // As 1.9.27: a CALL carries MYCALL's primary coded, at most 14 (it
        // can still answer: an ACCEPT carries only CRC16s).
        ["CONNECT", _, _]
            if s.st[i].mycall.as_deref().is_some_and(|c| !Callsign::parse(c).is_ok_and(|c| c.can_call())) =>
        {
            send_line(&s, i, "WRONG")
        }
        ["CONNECT", a, b] => {
            send_line(&s, i, "OK");
            let (a, b) = ((*a).to_string(), (*b).to_string());
            let j = 1 - i;
            let callee = &s.st[j];
            let reachable =
                s.session.is_none() && callee.listen && !callee.deaf && callee.mycall.as_deref() == Some(&b);
            let net2 = net.clone();
            let delay = net.connect_delay;
            drop(s);
            tokio::spawn(async move {
                tokio::time::sleep(delay).await;
                let mut s = net2.shared.lock().unwrap();
                let keys = session_keys(&s.st, i, &a, &b);
                if reachable && s.session.is_none() && keys == SessionKeys::Wrong {
                    // The handshake fails: the call ends without a link.
                    send_line(&s, j, "PENDING");
                    send_line(&s, j, "CANCELPENDING");
                    send_line(&s, i, "DISCONNECTED");
                } else if reachable && s.session.is_none() {
                    s.session = Some((a.clone(), b.clone()));
                    // Like Mercury: the callee hears the CALL (PENDING) before the link is up.
                    send_line(&s, j, "PENDING");
                    for k in 0..2 {
                        send_line(&s, k, &format!("CONNECTED {a} {b} 2300"));
                        if s.st[k].crypto && !s.st[k].mute_link_line {
                            let secure = keys == SessionKeys::Both;
                            send_line(&s, k, if secure { "ENCRYPTED LINK" } else { "UNENCRYPTED LINK" });
                        }
                    }
                } else if !s.unanswered_calls {
                    send_line(&s, i, "DISCONNECTED");
                }
            });
        }
        ["DISCONNECT"] | ["ABORT"] => {
            send_line(&s, i, "OK");
            if words[0] == "ABORT" {
                s.held.clear();
                s.txq[i].clear();
                s.disconnect_after_drain[i] = false;
            }
            if words[0] == "DISCONNECT" && s.hold_disconnect {
                // Fault injection: the link stays up until `drop_link`.
            } else if words[0] == "DISCONNECT" && s.session.is_some() && !s.txq[i].is_empty() {
                // What is still queued goes out first (drain_queue ends it).
                s.disconnect_after_drain[i] = true;
            } else if s.session.is_some() {
                end_session(&mut s, i);
            } else {
                send_line(&s, i, "DISCONNECTED");
            }
        }
        ["TUNE", _] if s.st[i].no_tune => send_line(&s, i, "WRONG"),
        ["TUNE", "?"] => {
            let level = s.st[i].tune.clone().unwrap_or_else(|| "-20".into());
            send_line(&s, i, &format!("TUNE {level}"));
        }
        ["TUNE", "OFF"] => {
            send_line(&s, i, "OK");
            if s.st[i].tune.take().is_some() {
                send_line(&s, i, "PTT OFF");
            }
        }
        ["TUNE", level] => {
            // Like Mercury: refused while a link is up or out of range.
            let ok = s.session.is_none()
                && !s.st[i].tune_wrong
                && level.parse::<f32>().is_ok_and(|v| (-60.0..=0.0).contains(&v));
            if !ok {
                send_line(&s, i, "WRONG");
            } else {
                send_line(&s, i, "OK");
                if s.st[i].tune.replace((*level).to_string()).is_none() {
                    send_line(&s, i, "PTT ON");
                }
            }
        }
        ["VERSION"] => {
            send_line(&s, i, "VARA version 4.9.0 registered");
            send_line(&s, i, "VERSION VARA HF v4.9.0");
        }
        ["BUFFER"] => send_line(&s, i, &format!("BUFFER {}", s.txq[i].len())),
        _ => send_line(&s, i, "WRONG"),
    }
}

async fn data_accept(net: Arc<FakeNet>, i: usize, l: TcpListener) {
    loop {
        let Ok((sock, _)) = l.accept().await else { return };
        let occupied = net.shared.lock().unwrap().st[i].data_tx.is_some();
        if occupied {
            drop(sock);
            continue;
        }
        let (tx, rx) = mpsc::unbounded_channel();
        net.shared.lock().unwrap().st[i].data_tx = Some(tx);
        tokio::spawn(data_conn(net.clone(), i, sock, rx));
    }
}

async fn data_conn(net: Arc<FakeNet>, i: usize, sock: TcpStream, mut rx: mpsc::UnboundedReceiver<Vec<u8>>) {
    let (mut r, mut w) = sock.into_split();
    let kick = net.kick[i].clone();
    let writer = tokio::spawn(async move {
        while let Some(b) = rx.recv().await {
            if w.write_all(&b).await.is_err() {
                break;
            }
        }
    });
    let mut buf = [0u8; 4096];
    loop {
        let n = tokio::select! {
            r = r.read(&mut buf) => match r { Ok(0) | Err(_) => break, Ok(n) => n },
            _ = kick.notified() => break,
        };
        let mut s = net.shared.lock().unwrap();
        if s.session.is_none() {
            continue; // data port carries payload only while CONNECTED
        }
        let bytes = buf[..n].to_vec();
        if s.drain[i].is_some() && !(s.hold || s.hold_from[i]) {
            s.txq[i].extend_from_slice(&bytes);
            send_line(&s, i, &format!("BUFFER {}", s.txq[i].len()));
            continue;
        }
        send_line(&s, i, &format!("BUFFER {n}"));
        if s.hold || s.hold_from[i] {
            s.held.push((i, bytes));
        } else {
            deliver(&mut s, i, bytes);
            send_line(&s, i, "BUFFER 0");
        }
    }
    writer.abort();
    net.shared.lock().unwrap().st[i].data_tx = None;
}

/// The drain model's clock: every 100 ms, `rate` x 0.1 s of station `i`'s
/// queue goes to the far side and `BUFFER` reports the rest.
async fn drain_queue(shared: Arc<Mutex<Shared>>, i: usize) {
    let tick = Duration::from_millis(100);
    let mut credit = 0.0f64;
    loop {
        tokio::time::sleep(tick).await;
        let mut s = shared.lock().unwrap();
        let Some(rate) = s.drain[i] else { return };
        if s.session.is_none() || s.txq[i].is_empty() {
            s.txq[i].clear();
            credit = 0.0;
            continue;
        }
        credit += rate * tick.as_secs_f64();
        let n = (credit as usize).min(s.txq[i].len());
        if n == 0 {
            continue;
        }
        credit -= n as f64;
        let bytes: Vec<u8> = s.txq[i].drain(..n).collect();
        deliver(&mut s, i, bytes);
        send_line(&s, i, &format!("BUFFER {}", s.txq[i].len()));
        if s.txq[i].is_empty() && std::mem::take(&mut s.disconnect_after_drain[i]) {
            end_session(&mut s, i);
        }
    }
}

/// Station `i` ended the link: both hear DISCONNECTED.
fn end_session(s: &mut Shared, i: usize) {
    if s.session.take().is_none() {
        return;
    }
    s.disconnect_after_drain = [false; 2];
    for k in 0..2 {
        send_line(s, k, "DISCONNECTED");
    }
    // Like Mercury: the teardown frame is keyed after DISCONNECTED.
    send_line(s, i, "PTT ON");
    send_line(s, i, "PTT OFF");
}

/// One CQ on the air: PENDING, PTT window, delivery to the other side.
async fn transmit_cq(net: Arc<FakeNet>, i: usize, call: String, bw: String) {
    let gap = || tokio::time::sleep(Duration::from_millis(50));
    gap().await;
    send_line(&net.shared.lock().unwrap(), i, "PENDING");
    gap().await;
    send_line(&net.shared.lock().unwrap(), i, "PTT ON");
    gap().await;
    gap().await;
    {
        let s = net.shared.lock().unwrap();
        let j = 1 - i;
        send_line(&s, j, &format!("CQFRAME {call} {bw}"));
        if s.st[j].monitor {
            send_line(&s, j, &format!("MONITOR DATAC16 CQ FROM={call} BW={bw} SNR=7.5"));
        }
        send_line(&s, i, "PTT OFF");
    }
    gap().await;
    send_line(&net.shared.lock().unwrap(), i, "CANCELPENDING");
}

/// A KISS frame from station `i`'s host. Mercury's measured behaviour: dropped
/// while a session is up; silently cut to the mode's wrapped capacity;
/// heard only by a station on the same listen mode.
async fn transmit_broadcast(net: Arc<FakeNet>, i: usize, mut payload: Vec<u8>) {
    let mode = {
        let mut s = net.shared.lock().unwrap();
        if s.session.is_some() {
            return;
        }
        let mode = s.st[i].listen_mode();
        if let Some(cap) = crate::kiss::wrapped_capacity(mode) {
            payload.truncate(cap);
        }
        s.bcast_log.push((i, payload.clone()));
        send_line(&s, i, "PTT ON");
        mode
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    let s = net.shared.lock().unwrap();
    let j = 1 - i;
    if s.st[j].listen_mode() == mode {
        if let Some(tx) = &s.st[j].bcast_tx {
            let _ = tx.send(crate::kiss::encode(crate::kiss::CMD_DATA_STD, &payload));
        }
        report_broadcast(&s, j, mode);
    }
    send_line(&s, i, "PTT OFF");
}

async fn bcast_accept(net: Arc<FakeNet>, i: usize, l: TcpListener) {
    loop {
        let Ok((sock, _)) = l.accept().await else { return };
        if net.shared.lock().unwrap().st[i].bcast_tx.is_some() {
            drop(sock); // one-client rule: newcomer closed at once
            continue;
        }
        let (tx, rx) = mpsc::unbounded_channel();
        net.shared.lock().unwrap().st[i].bcast_tx = Some(tx);
        tokio::spawn(bcast_conn(net.clone(), i, sock, rx));
    }
}

async fn bcast_conn(net: Arc<FakeNet>, i: usize, sock: TcpStream, mut rx: mpsc::UnboundedReceiver<Vec<u8>>) {
    let (mut r, mut w) = sock.into_split();
    let kick = net.kick[i].clone();
    let writer = tokio::spawn(async move {
        while let Some(b) = rx.recv().await {
            if w.write_all(&b).await.is_err() {
                break;
            }
        }
    });
    let mut dec = crate::kiss::Decoder::new();
    let mut buf = [0u8; 2048];
    loop {
        let n = tokio::select! {
            r = r.read(&mut buf) => match r { Ok(0) | Err(_) => break, Ok(n) => n },
            _ = kick.notified() => break,
        };
        for f in dec.push(&buf[..n]) {
            if f.cmd == crate::kiss::CMD_DATA_STD {
                tokio::spawn(transmit_broadcast(net.clone(), i, f.payload));
            }
        }
    }
    writer.abort();
    net.shared.lock().unwrap().st[i].bcast_tx = None;
}
