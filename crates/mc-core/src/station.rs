//! Station driver: one Mercury attachment, one store, one session at a time.
//!
//! Safety defaults (docs/03 §2): after attach the modem is set to PUBLIC OFF
//! and LISTEN OFF (receive-only); listening and calling are explicit. On any
//! recovery the station re-attaches with bounded backoff, quarantines a
//! possibly surviving RF session with ABORT, and never re-calls or resends.

use crate::session::{LinkState, ModemSignal, Session, SessionCommand, SessionConfig, SessionEnd, SessionEvent};
use mc_storage::Store;
use mercury_adapter::{
    monitor::{parse_broadcast, parse_cq, MonitorBroadcast, MonitorCq},
    Ack, AdapterEvent, Attachment, Bandwidth, Callsign, Command, ControlEvent, Endpoint, MercuryClient, Timeouts,
};
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::mpsc;

#[derive(Debug, thiserror::Error)]
pub enum StationError {
    #[error("attach: {0}")]
    Attach(#[from] mercury_adapter::AttachError),
    #[error("command: {0}")]
    Command(#[from] mercury_adapter::CommandError),
    #[error("modem refused {0}")]
    Wrong(String),
    #[error("not attached")]
    Detached,
    #[error("control connection lost")]
    ControlLost,
    #[error("timed out waiting for {0}")]
    Timeout(&'static str),
    #[error("CONNECTED {src} {dest} does not include local callsign {local}")]
    NotOurSession { src: String, dest: String, local: String },
    #[error("call ended without connecting")]
    CallFailed,
    /// Mercury reported a peer that is not a valid callsign (untrusted input).
    #[error("peer callsign rejected: {0:?}")]
    BadPeer(String),
    #[error("storage: {0}")]
    Storage(#[from] mc_storage::StorageError),
    #[error("{0}")]
    Lock(#[from] crate::lock::LockError),
}

/// How long a session over a real Mercury waits for the peer's HELLO. M0
/// measured the exchange at 23 s on BW2300 and 48.7 s on BW500 over virtual
/// audio; a real channel adds retries. The simulator keeps the 5 s default.
pub const RADIO_HELLO_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Clone, Debug)]
pub struct StationConfig {
    pub callsign: Callsign,
    pub endpoint: Endpoint,
    pub data_dir: PathBuf,
    pub bandwidth: Bandwidth,
    /// The largest incoming file, as it lands on disk (M4: 1 KiB..=1 MiB).
    pub max_file: u64,
    pub chunk: u32,
    pub auto_accept_files: bool,
    /// Where received files land; `None` is `data_dir/files`.
    pub receive_dir: Option<PathBuf>,
    /// Where prepared and incoming wire bytes wait; `None` is `data_dir/tmp`.
    pub tmp_dir: Option<PathBuf>,
    /// An unanswered incoming offer is declined after this (03: 2 min).
    pub offer_timeout: Duration,
    pub free_space: FreeSpace,
    pub hello_timeout: Duration,
    pub timeouts: Timeouts,
    /// The MCH/1 minor and capabilities sessions announce (M3c B1).
    pub proto_minor: u8,
    pub capabilities: Vec<String>,
    /// Mercury's busy detector, sent on attach (owner, 24 Nov: on by default).
    pub busy_detect: bool,
}

impl StationConfig {
    /// The app's station defaults: BW2300, incoming files up to 64 KiB (M4)
    /// in 1 KiB chunks, never auto-accepted, a 2 min consent window, a 5 s
    /// HELLO wait.
    pub fn defaults(callsign: Callsign, endpoint: Endpoint, data_dir: &std::path::Path) -> Self {
        StationConfig {
            callsign,
            endpoint,
            data_dir: data_dir.to_path_buf(),
            bandwidth: Bandwidth::Bw2300,
            max_file: 64 * 1024,
            chunk: 1024,
            auto_accept_files: false,
            receive_dir: None,
            tmp_dir: None,
            offer_timeout: Duration::from_secs(120),
            free_space: FreeSpace::system(),
            hello_timeout: Duration::from_secs(5),
            timeouts: Timeouts::default(),
            proto_minor: mch_protocol::MINOR,
            capabilities: crate::session::default_capabilities(),
            busy_detect: true,
        }
    }
}

/// How much room a folder's drive has left. The app asks the system; tests
/// fix the answer.
type FreeSpaceFn = dyn Fn(&std::path::Path) -> std::io::Result<u64> + Send + Sync;

#[derive(Clone)]
pub struct FreeSpace(std::sync::Arc<FreeSpaceFn>);

impl FreeSpace {
    pub fn system() -> Self {
        FreeSpace(std::sync::Arc::new(|p| fs4::available_space(p)))
    }

    pub fn fixed(n: u64) -> Self {
        FreeSpace(std::sync::Arc::new(move |_| Ok(n)))
    }

    pub fn of(&self, p: &std::path::Path) -> std::io::Result<u64> {
        (self.0)(p)
    }
}

impl std::fmt::Debug for FreeSpace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FreeSpace(..)")
    }
}

/// Control-plane requests accepted while a session is running.
#[derive(Debug)]
pub enum StationRequest {
    /// DISCONNECT (graceful drain) or ABORT; the session ends on DISCONNECTED.
    Command(Command, tokio::sync::oneshot::Sender<Result<Ack, mercury_adapter::CommandError>>),
    /// Lab fault: close both sockets without telling the modem.
    DropSockets,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectInfo {
    pub source: String,
    pub dest: String,
    pub bandwidth: String,
    pub peer: String,
    pub initiator: bool,
    /// This side's call is a ping (chat extras): set by the caller before the
    /// session runs; never set on an answering station.
    pub ping: bool,
}

/// Raw control transcript entry for fixtures and run logs.
#[derive(Clone, Debug)]
pub struct TranscriptLine {
    pub t_ms: u128,
    pub generation: u64,
    pub line: String,
}

/// What the modem reports about the channel, tapped off the control stream
/// for the heard list, beacon gate and activity log. Observations are
/// advisory: the tap never blocks and never affects a session.
#[derive(Clone, Debug, PartialEq)]
pub enum Observation {
    /// `CQFRAME` as received by this modem.
    Cq {
        source: String,
        bw: String,
    },
    /// A CQ heard through MONITOR, with its SNR.
    MonitorCq(MonitorCq),
    /// A broadcast heard through MONITOR, with its S/N; it names no sender.
    MonitorBroadcast(MonitorBroadcast),
    Ptt(bool),
    Busy(bool),
    Snr(f32),
    Buffer(u64),
    Pending,
    CancelPending,
    /// A line that is observable but not understood; the full line.
    Unknown(String),
}

/// Map a modem event to an observation (`None`: not an observation).
fn observation_of(ev: &AdapterEvent) -> Option<Observation> {
    let AdapterEvent::Control(c) = ev else { return None };
    Some(match c {
        ControlEvent::CqFrame { source, bandwidth } => {
            Observation::Cq { source: source.clone(), bw: bandwidth.clone() }
        }
        ControlEvent::Monitor(rest) => match parse_cq(rest) {
            Some(cq) => Observation::MonitorCq(cq),
            None => match parse_broadcast(rest) {
                Some(report) => Observation::MonitorBroadcast(report),
                None => Observation::Unknown(format!("MONITOR {rest}")),
            },
        },
        ControlEvent::Ptt(b) => Observation::Ptt(*b),
        ControlEvent::Busy(b) => Observation::Busy(*b),
        ControlEvent::Sn(v) => match v.trim().parse::<f32>() {
            Ok(x) if x.is_finite() => Observation::Snr(x),
            _ => Observation::Unknown(format!("SN {v}")),
        },
        ControlEvent::Buffer(n) => Observation::Buffer(*n),
        ControlEvent::Pending => Observation::Pending,
        ControlEvent::CancelPending => Observation::CancelPending,
        ControlEvent::Unknown(l) => Observation::Unknown(l.clone()),
        _ => return None,
    })
}

/// Forward `ev` to the observer without ever waiting: a full or closed
/// channel counts a drop.
fn forward(observer: &Option<mpsc::Sender<Observation>>, dropped: &mut u64, ev: &AdapterEvent) {
    let Some(tx) = observer else { return };
    if let Some(o) = observation_of(ev) {
        if tx.try_send(o).is_err() {
            *dropped += 1;
        }
    }
}

pub struct Station {
    pub cfg: StationConfig,
    pub store: Store,
    att: Option<Attachment>,
    started: std::time::Instant,
    pub transcript: Vec<TranscriptLine>,
    pub ptt_events: u64,
    /// Observations lost because the observer channel was full or closed.
    pub observations_dropped: u64,
    observer: Option<mpsc::Sender<Observation>>,
    listen_mode: Option<u8>,
    /// The encryption switch last sent with `ENCRYPT` (`None`: never sent).
    encrypt: Option<bool>,
    /// With the switch on: false once Mercury said it cannot encrypt.
    can_encrypt: bool,
    /// The next session is held as clear whatever Mercury says: the switch was
    /// turned on after Mercury was last told.
    pub hold_next_link: bool,
    pub stale_bytes_discarded: u64,
    pub stale_tx_purged: u64,
    _lock: crate::lock::LockFile,
}

impl Station {
    pub fn open(cfg: StationConfig) -> Result<Self, StationError> {
        std::fs::create_dir_all(cfg.receive_dir.clone().unwrap_or_else(|| cfg.data_dir.join("files"))).ok();
        // MOD-02: the data root is ours alone before the store is opened.
        let lock = crate::lock::lock_data_root(&cfg.data_dir)?;
        let mut store = Store::open(&cfg.data_dir.join("station.db"))?;
        // A previous run may have ended mid-session (crash, kill, power):
        // anything that may have reached the modem is uncertain, never resent
        // on its own. Messages never handed to a session stay queued.
        let n = store.mark_in_flight_uncertain()?;
        if n > 0 {
            store.log_event("recovery", &format!("start-up: {n} message(s) marked uncertain"))?;
        }
        store.transfers_interrupt_unfinished()?;
        Ok(Station {
            encrypt: None,
            can_encrypt: true,
            hold_next_link: false,
            cfg,
            store,
            att: None,
            started: std::time::Instant::now(),
            transcript: Vec::new(),
            ptt_events: 0,
            observations_dropped: 0,
            observer: None,
            listen_mode: None,
            stale_bytes_discarded: 0,
            stale_tx_purged: 0,
            _lock: lock,
        })
    }

    pub fn files_dir(&self) -> PathBuf {
        self.cfg.receive_dir.clone().unwrap_or_else(|| self.cfg.data_dir.join("files"))
    }

    pub fn tmp_dir(&self) -> PathBuf {
        self.cfg.tmp_dir.clone().unwrap_or_else(|| self.cfg.data_dir.join("tmp"))
    }

    pub fn is_attached(&self) -> bool {
        self.att.as_ref().is_some_and(|a| !a.client.is_closed())
    }

    /// A command went unanswered: Mercury's state is unknown, and only
    /// [`Station::recover`] makes the client usable again.
    pub fn needs_reattach(&self) -> bool {
        self.att.as_ref().is_some_and(|a| a.client.needs_reconcile())
    }

    pub fn generation(&self) -> u64 {
        self.att.as_ref().map(|a| a.client.generation()).unwrap_or(0)
    }

    /// Tap the modem's control stream (CQ, PTT, BUSY, SN, ...). Observations
    /// are sent with `try_send`; a full channel drops and counts them.
    pub fn set_observer(&mut self, tx: mpsc::Sender<Observation>) {
        self.observer = Some(tx);
    }

    /// The DATAC listen mode the modem accepted at attach (`Some(1)`), or
    /// `None` when it refused MODE (or has not been attached).
    pub fn listen_mode(&self) -> Option<u8> {
        self.listen_mode
    }

    fn note(&mut self, ev: &AdapterEvent) {
        forward(&self.observer, &mut self.observations_dropped, ev);
        if let AdapterEvent::RawLine(l) = ev {
            let generation = self.generation();
            self.transcript.push(TranscriptLine {
                t_ms: self.started.elapsed().as_millis(),
                generation,
                line: l.clone(),
            });
            if self.transcript.len() > 20_000 {
                self.transcript.drain(..5_000);
            }
            if l == "PTT ON" {
                self.ptt_events += 1;
            }
        }
    }

    async fn cmd(&mut self, c: Command) -> Result<(), StationError> {
        let att = self.att.as_ref().ok_or(StationError::Detached)?;
        let wire = c.wire();
        self.transcript.push(TranscriptLine {
            t_ms: self.started.elapsed().as_millis(),
            generation: att.client.generation(),
            line: format!("> {}", wire.trim_end()),
        });
        match att.client.command(&c).await? {
            Ack::Ok => Ok(()),
            Ack::Wrong => Err(StationError::Wrong(wire.trim_end().into())),
            Ack::Busy => Err(StationError::Wrong(format!("{} (a session is up)", wire.trim_end()))),
        }
    }

    /// Wait for a control event matching `f`, recording everything seen.
    async fn wait_for<F>(
        &mut self,
        what: &'static str,
        timeout: Duration,
        mut f: F,
    ) -> Result<ControlEvent, StationError>
    where
        F: FnMut(&ControlEvent) -> bool,
    {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            let att = self.att.as_mut().ok_or(StationError::Detached)?;
            let ev = match tokio::time::timeout_at(deadline, att.events.recv()).await {
                Err(_) => return Err(StationError::Timeout(what)),
                Ok(None) => return Err(StationError::ControlLost),
                Ok(Some(ev)) => ev,
            };
            self.note(&ev);
            match ev {
                AdapterEvent::Control(c) if f(&c) => return Ok(c),
                AdapterEvent::ControlClosed | AdapterEvent::ControlFault(_) => return Err(StationError::ControlLost),
                _ => {}
            }
        }
    }

    /// Attach and put the modem in the safe idle state.
    pub async fn attach(&mut self) -> Result<(), StationError> {
        self.att = None;
        let att = MercuryClient::attach(&self.cfg.endpoint, self.cfg.timeouts).await?;
        tracing::debug!("attach: connected to both ports");
        self.att = Some(att);
        self.init_modem().await
    }

    /// Safe idle configuration on a fresh attachment.
    async fn init_modem(&mut self) -> Result<(), StationError> {
        let call = self.cfg.callsign.clone();
        self.cmd(Command::MyCall(call.clone())).await?;
        let want = call.as_str().to_string();
        self.wait_for("REGISTERED", Duration::from_secs(5), |e| matches!(e, ControlEvent::Registered(c) if *c == want))
            .await?;
        tracing::debug!("attach: registered");
        self.cmd(Command::Public(false)).await?;
        self.cmd(Command::Listen(false)).await?;
        self.cmd(Command::Bw(self.cfg.bandwidth)).await?;
        // The broadcast listen mode (MFSK) and CQ monitoring are best effort:
        // a modem that refuses either still attaches.
        let mode = mercury_adapter::kiss::BROADCAST_MODE;
        self.listen_mode = match self.cmd(Command::Mode(mode)).await {
            Ok(()) => Some(mode),
            Err(StationError::Wrong(_)) => None,
            Err(e) => return Err(e),
        };
        match self.cmd(Command::Monitor(true)).await {
            Ok(()) | Err(StationError::Wrong(_)) => {}
            Err(e) => return Err(e),
        }
        // The busy detector is best effort too: an older Mercury may not have it.
        match self.cmd(Command::BusyDetect(self.cfg.busy_detect)).await {
            Ok(()) | Err(StationError::Wrong(_)) => {}
            Err(e) => return Err(e),
        }
        tracing::debug!("attach: modem set up");
        self.purge_stale_tx().await?;
        tracing::debug!("attach: buffer checked");
        self.store.log_event("modem", &format!("attached gen {}", self.generation()))?;
        Ok(())
    }

    /// Mercury keeps bytes written to its data port while no session is up
    /// and sends them as the first payload of the next session (observed in
    /// the M0 lab). If the idle modem reports queued TX bytes, ABORT discards
    /// them before any session can start. Returns the bytes found queued.
    pub async fn purge_stale_tx(&mut self) -> Result<u64, StationError> {
        self.att.as_ref().ok_or(StationError::Detached)?.client.query("BUFFER").await?;
        let queued =
            match self.wait_for("BUFFER", Duration::from_secs(3), |e| matches!(e, ControlEvent::Buffer(_))).await {
                Ok(ControlEvent::Buffer(n)) => n,
                _ => return Ok(0),
            };
        if queued > 0 {
            self.cmd(Command::Abort).await?;
            let _ = self
                .wait_for("DISCONNECTED after purge", Duration::from_secs(3), |e| *e == ControlEvent::Disconnected)
                .await;
            self.stale_tx_purged += queued;
            self.store.log_event("modem", &format!("idle modem had {queued} queued TX byte(s); purged with ABORT"))?;
        }
        Ok(queued)
    }

    /// Re-attach with bounded exponential backoff (1, 2, 4, 8, 15 s cap,
    /// +/-20% jitter), then quarantine any surviving RF session. Leaves the
    /// station receive-only: no automatic re-call, listen or resend.
    pub async fn recover(&mut self, max_attempts: u32) -> Result<(), StationError> {
        self.att = None;
        let n = self.store.mark_in_flight_uncertain()?;
        self.store.transfers_interrupt_unfinished()?;
        self.store.log_event("recovery", &format!("{n} message(s) marked uncertain"))?;
        let mut delay = 1.0f64;
        let mut last = None;
        for attempt in 0..max_attempts {
            // Sockets only: ABORT must be the first command. Mercury treats a
            // vanished host as a DISCONNECT and starts draining; a LISTEN OFF
            // during that drain releases the radio WITHOUT telling the peer
            // (observed in the M0 lab: peer waited ~235 s for its timeout).
            // ABORT sends one DISCONNECT frame, so the peer ends at once.
            let attached = match MercuryClient::attach(&self.cfg.endpoint, self.cfg.timeouts).await {
                Ok(att) => {
                    self.att = Some(att);
                    Ok(())
                }
                Err(e) => Err(StationError::from(e)),
            };
            let attached = match attached {
                Ok(()) => {
                    self.cmd(Command::Abort).await?;
                    let _ = self
                        .wait_for("post-recovery DISCONNECTED", Duration::from_secs(5), |e| {
                            *e == ControlEvent::Disconnected
                        })
                        .await;
                    let keyed = self.wait_teardown_keyed(Duration::from_secs(20)).await;
                    self.store.log_event("recovery", &format!("ABORT teardown frame keyed: {keyed}"))?;
                    self.init_modem().await
                }
                Err(e) => Err(e),
            };
            match attached {
                Ok(()) => {
                    let stale = self.discard_stale_data(Duration::from_millis(1500)).await;
                    self.stale_bytes_discarded += stale;
                    self.store.log_event(
                        "recovery",
                        &format!("discarded {stale} stale data byte(s) from the previous session"),
                    )?;
                    self.store.log_event("recovery", &format!("re-attached after {} attempt(s)", attempt + 1))?;
                    return Ok(());
                }
                Err(e) => last = Some(e),
            }
            let jitter = 0.8 + rand::random::<f64>() * 0.4;
            tokio::time::sleep(Duration::from_secs_f64(delay * jitter)).await;
            delay = (delay * 2.0).min(15.0);
        }
        Err(last.unwrap_or(StationError::Detached))
    }

    /// Send one CQ frame and return on the modem's OK. Does not wait for
    /// PENDING or the end of the transmission, so an incoming CONNECTED is
    /// never consumed here.
    pub async fn cq(&mut self) -> Result<(), StationError> {
        self.cmd(Command::CqFrame { source: self.cfg.callsign.clone(), bw: self.cfg.bandwidth }).await
    }

    /// Mercury's tuning carrier (M3b): a level, the query, or off. A WRONG
    /// is `StationError::Wrong` (no TUNE, out of range, or a link is up).
    pub async fn tune(&mut self, arg: mercury_adapter::TuneArg) -> Result<(), StationError> {
        self.cmd(Command::Tune(arg)).await
    }

    /// Turn Mercury's busy detector on or off now, and on later attaches.
    pub async fn set_busy_detect(&mut self, on: bool) -> Result<(), StationError> {
        self.cfg.busy_detect = on;
        self.cmd(Command::BusyDetect(on)).await
    }

    pub async fn set_listen(&mut self, on: bool) -> Result<(), StationError> {
        self.cmd(Command::Listen(on)).await
    }

    /// `ENCRYPT ON|OFF`: for the sessions made and answered until the next
    /// attach. Mercury follows its `OK` with the status; with the switch on, a
    /// modem that can only say `ENCRYPTION DISABLED` has `[crypto]` off and its
    /// links are in the clear. Send it only while not listening: the wait for
    /// the status would otherwise take an incoming CONNECTED.
    pub async fn set_encryption(&mut self, on: bool) -> Result<(), StationError> {
        self.encrypt = Some(on);
        self.can_encrypt = true;
        self.cmd(Command::Encrypt(on)).await?;
        if !on {
            return Ok(());
        }
        // An earlier status can still be on its way: one READY settles it. A
        // modem that says nothing is left unknown, which holds the link.
        let mut wait = Duration::from_secs(5);
        let status = |e: &ControlEvent| matches!(e, ControlEvent::Encryption { .. });
        loop {
            match self.wait_for("the encryption status", wait, status).await {
                Ok(ControlEvent::Encryption { ready: true }) => {
                    self.can_encrypt = true;
                    return Ok(());
                }
                Ok(_) => {
                    self.can_encrypt = false;
                    wait = Duration::from_secs(1);
                }
                Err(StationError::Timeout(_)) => return Ok(()),
                Err(e) => return Err(e),
            }
        }
    }

    /// The switch as Mercury was last told it (`None`: never).
    pub fn encryption(&self) -> Option<bool> {
        self.encrypt
    }

    /// Where a link starts, before Mercury says what it is.
    fn link_state(&self) -> LinkState {
        if self.hold_next_link {
            return LinkState::HeldClear;
        }
        match self.encrypt {
            Some(true) if self.can_encrypt => LinkState::Unknown,
            Some(true) => LinkState::HeldClear,
            _ => LinkState::Plain,
        }
    }

    fn connect_info(&self, ev: ControlEvent) -> Result<ConnectInfo, StationError> {
        let ControlEvent::Connected { source, dest, bandwidth } = ev else { unreachable!() };
        let local = self.cfg.callsign.as_str();
        let (peer, initiator) = if source.eq_ignore_ascii_case(local) {
            (dest.clone(), true)
        } else if dest.eq_ignore_ascii_case(local) {
            (source.clone(), false)
        } else {
            return Err(StationError::NotOurSession { src: source, dest, local: local.into() });
        };
        // The normalised callsign is the peer's identity: upper case, any
        // suffix (/P, -1) kept. Anything else is refused before a session,
        // message or dedup key can exist.
        let peer = match Callsign::parse(&peer) {
            Ok(c) => c.as_str().to_string(),
            Err(_) => return Err(StationError::BadPeer(peer.chars().take(64).collect())),
        };
        Ok(ConnectInfo { source, dest, bandwidth, peer, initiator, ping: false })
    }

    /// Place a call and wait for CONNECTED (or DISCONNECTED = failed).
    pub async fn call(&mut self, peer: &Callsign, timeout: Duration) -> Result<ConnectInfo, StationError> {
        // Anything still on the data port is from a link that has ended: it would
        // be read as the start of this one.
        self.discard_stale_data(Duration::from_millis(30)).await;
        self.cmd(Command::Connect { mycall: self.cfg.callsign.clone(), theircall: peer.clone() }).await?;
        let ev = match self
            .wait_for("CONNECTED", timeout, |e| {
                matches!(e, ControlEvent::Connected { .. } | ControlEvent::Disconnected)
            })
            .await
        {
            Ok(ev) => ev,
            Err(StationError::Timeout(w)) => {
                // Cancel the call; do not leave it running.
                let _ = self.cmd(Command::Disconnect).await;
                return Err(StationError::Timeout(w));
            }
            Err(e) => return Err(e),
        };
        if ev == ControlEvent::Disconnected {
            return Err(StationError::CallFailed);
        }
        self.connect_info(ev)
    }

    /// Stop a call that has not been answered: ABORT, then DISCONNECTED. If
    /// the link came up meanwhile, give its teardown frame a moment to key.
    pub async fn cancel_call(&mut self) -> Result<(), StationError> {
        self.cmd(Command::Abort).await?;
        let _ = self.wait_for("DISCONNECTED", Duration::from_secs(5), |e| *e == ControlEvent::Disconnected).await;
        self.wait_teardown_keyed(Duration::from_secs(2)).await;
        Ok(())
    }

    pub async fn wait_incoming(&mut self, timeout: Duration) -> Result<ConnectInfo, StationError> {
        let ev = self.wait_for("incoming CONNECTED", timeout, |e| matches!(e, ControlEvent::Connected { .. })).await?;
        self.connect_info(ev)
    }

    /// Graceful disconnect: Mercury drains queued data first (may take minutes).
    pub async fn disconnect(&mut self, timeout: Duration) -> Result<(), StationError> {
        self.cmd(Command::Disconnect).await?;
        self.wait_for("DISCONNECTED", timeout, |e| *e == ControlEvent::Disconnected).await?;
        Ok(())
    }

    /// After `run_session` returns: when the application session ended but the
    /// link may still be up (no HELLO, a protocol or storage error, commands
    /// closed), end the link too: a graceful DISCONNECT, then ABORT if it does
    /// not finish within `timeout`. Otherwise the peer would sit on a live link
    /// that no session serves. Any other end means the link is already gone.
    pub async fn end_link_after(&mut self, end: &SessionEnd, timeout: Duration) -> Result<(), StationError> {
        match end {
            SessionEnd::HelloTimeout | SessionEnd::Protocol(_) | SessionEnd::CommandsClosed => {
                match self.disconnect(timeout).await {
                    Err(StationError::Timeout(_)) => self.abort().await,
                    other => other,
                }
            }
            _ => Ok(()),
        }
    }

    /// Abort discards queued modem data; RF may continue briefly.
    pub async fn abort(&mut self) -> Result<(), StationError> {
        self.cmd(Command::Abort).await?;
        let _ = self.wait_for("DISCONNECTED", Duration::from_secs(5), |e| *e == ControlEvent::Disconnected).await;
        self.wait_teardown_keyed(Duration::from_secs(20)).await;
        Ok(())
    }

    /// After ABORT, Mercury reports DISCONNECTED at once but keys its single
    /// DISCONNECT frame later, in its next slot. A LISTEN OFF (or other
    /// radio-releasing command) before that frame is on the air cancels it and
    /// strands the peer until its ~240 s timeout (observed in the M0 lab).
    /// Wait for that PTT ON → PTT OFF cycle, bounded by `max`. Returns whether
    /// it was seen; on timeout the caller proceeds (conservative fallback).
    pub async fn wait_teardown_keyed(&mut self, max: Duration) -> bool {
        if self.wait_for("teardown PTT ON", max, |e| *e == ControlEvent::Ptt(true)).await.is_err() {
            return false;
        }
        self.wait_for("teardown PTT OFF", Duration::from_secs(35), |e| *e == ControlEvent::Ptt(false)).await.is_ok()
    }

    /// Read and discard data-socket bytes until `quiet` passes with none.
    /// Bytes outside an application session never reach a decoder.
    pub async fn discard_stale_data(&mut self, quiet: Duration) -> u64 {
        use tokio::io::AsyncReadExt;
        let Some(att) = self.att.as_mut() else { return 0 };
        let mut buf = [0u8; 4096];
        let mut n_total = 0u64;
        while let Ok(Ok(n)) = tokio::time::timeout(quiet, att.data.read(&mut buf)).await {
            if n == 0 {
                break;
            }
            n_total += n as u64;
        }
        n_total
    }

    /// Drop the sockets without telling the modem (simulates a host crash).
    pub fn drop_sockets(&mut self) {
        self.att = None;
    }

    /// Run one MCH/1 session on the established link. Returns when the link
    /// or the application session ends.
    pub async fn run_session(
        &mut self,
        info: &ConnectInfo,
        cmds: &mut mpsc::Receiver<SessionCommand>,
        reqs: &mut mpsc::Receiver<StationRequest>,
        events: mpsc::UnboundedSender<SessionEvent>,
    ) -> SessionEnd {
        let generation = self.generation();
        let scfg = SessionConfig {
            link: self.link_state(),
            local_call: self.cfg.callsign.as_str().into(),
            peer_call: info.peer.clone(),
            generation,
            files_dir: self.files_dir(),
            tmp_dir: self.tmp_dir(),
            max_file: self.cfg.max_file,
            chunk: self.cfg.chunk,
            auto_accept_files: self.cfg.auto_accept_files,
            offer_timeout: self.cfg.offer_timeout,
            free_space: self.cfg.free_space.clone(),
            hello_timeout: self.cfg.hello_timeout,
            nominal_bps: crate::files::pace::nominal_rate(self.cfg.bandwidth),
            proto_minor: self.cfg.proto_minor,
            capabilities: self.cfg.capabilities.clone(),
            outgoing: info.initiator,
            ping: info.ping && info.initiator,
            link_line_wait: crate::session::LINK_LINE_WAIT,
        };
        let Some(att) = self.att.as_mut() else { return SessionEnd::ControlLost };
        let (sig_tx, mut sig_rx) = mpsc::channel(256);
        let started = self.started;
        let transcript = &mut self.transcript;
        let ptt = &mut self.ptt_events;
        let observer = &self.observer;
        let dropped = &mut self.observations_dropped;
        let events_rx = &mut att.events;
        let data = &mut att.data;
        let client = &att.client;
        let session = Session::new(scfg, &mut self.store, events);
        let halt = session.halt_flag();

        // Forward control events into modem signals while the session runs.
        let pump = async {
            let mut poll = tokio::time::interval(Duration::from_secs(2));
            loop {
                tokio::select! {
                    ev = events_rx.recv() => {
                        let Some(ev) = ev else { let _ = sig_tx.send(ModemSignal::ControlLost).await; break };
                        forward(observer, dropped, &ev);
                        match &ev {
                            AdapterEvent::RawLine(l) => {
                                transcript.push(TranscriptLine { t_ms: started.elapsed().as_millis(), generation, line: l.clone() });
                                if l == "PTT ON" { *ptt += 1; }
                            }
                            AdapterEvent::Control(ControlEvent::Buffer(n)) => { let _ = sig_tx.send(ModemSignal::Buffer(*n)).await; }
                            AdapterEvent::Control(ControlEvent::Disconnected) => { let _ = sig_tx.send(ModemSignal::Disconnected).await; break }
                            AdapterEvent::Control(ControlEvent::LinkSecurity { encrypted }) => { let _ = sig_tx.send(ModemSignal::LinkSecurity(*encrypted)).await; }
                            AdapterEvent::ControlClosed | AdapterEvent::ControlFault(_) => { let _ = sig_tx.send(ModemSignal::ControlLost).await; break }
                            _ => {}
                        }
                    }
                    _ = poll.tick() => { let _ = client.query("BUFFER").await; }
                    r = reqs.recv() => match r {
                        Some(StationRequest::Command(c, reply)) => {
                            if matches!(c, Command::Abort) {
                                // Ahead of ABORT, so nothing queued follows it (M12).
                                halt.store(true, std::sync::atomic::Ordering::SeqCst);
                            }
                            transcript.push(TranscriptLine { t_ms: started.elapsed().as_millis(), generation, line: format!("> {}", c.wire().trim_end()) });
                            let res = client.command(&c).await;
                            // A hang-up this client cannot get through (this or an
                            // earlier command went unanswered) would leave the link
                            // up: drop the sockets, and the recovery's ABORT ends it.
                            let lost = matches!(res, Err(mercury_adapter::CommandError::Timeout | mercury_adapter::CommandError::NeedsReconcile));
                            let hang_up = matches!(c, Command::Disconnect | Command::Abort);
                            let _ = reply.send(res);
                            if lost && hang_up {
                                return true;
                            }
                        }
                        Some(StationRequest::DropSockets) => return true,
                        None => std::future::pending::<()>().await,
                    }
                }
            }
            std::future::pending::<bool>().await
        };
        let end = tokio::select! {
            end = session.run(data, cmds, &mut sig_rx) => end,
            _drop = pump => SessionEnd::LocalDrop,
        };
        if end == SessionEnd::LocalDrop {
            // The session future is dropped here; record truthful states.
            self.session_dropped();
            self.att = None;
        }
        end
    }

    /// A session's future was dropped before its own cleanup ran (the
    /// sockets were dropped, or the station is stopping mid-session): what
    /// was in flight is uncertain and unfinished transfers are interrupted.
    pub fn session_dropped(&mut self) {
        let _ = self.store.mark_in_flight_uncertain();
        let _ = self.store.transfers_interrupt_unfinished();
    }
}
