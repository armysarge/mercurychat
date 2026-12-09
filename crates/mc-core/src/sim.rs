//! The simulator modem: the fake Mercury pair from `mercury-adapter` running
//! in-process on ephemeral loopback ports, with no audio and no RF. Our
//! station attaches on side A. A peer station `SIM1` listens on side B,
//! answers calls, runs MCH/1 sessions and echoes every chat it receives
//! (saying "is typing" first and reacting 👍 to it, with `extras/1`), so
//! the whole chat loop can be exercised without a radio. Each side has its own
//! data directory, so their locks never meet the app's own.

use crate::session::{PeerMsg, SessionCommand, SessionEvent};
use crate::station::{Station, StationConfig, StationError};
use mch_protocol::beacon::{Beacon, CAP_CHAT};
use mch_protocol::payload::{Away, InfoResponse, InfoWhat, QsyAnswer, Reaction, SnrReport, StationShare};
use mch_protocol::ObjectId;
use mercury_adapter::fake::FakeNet;
use mercury_adapter::{Callsign, Endpoint};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

pub const PEER_CALLSIGN: &str = "SIM1";
/// The locator SIM1's beacons carry (a demo square, not anyone's station).
pub const PEER_GRID: &str = "JJ00aa";
/// How long after attach SIM1 first calls CQ and beacons, and how often after.
pub const PEER_FIRST: Duration = Duration::from_secs(3);
pub const PEER_EVERY: Duration = Duration::from_secs(60);
/// `MC_SIM_CROWD=1`: these demo stations beacon too (for the map in screenshots).
/// Made-up callsigns on squares spread over the world.
pub const CROWD: [(&str, &str); 5] =
    [("SIM2", "KG33xx"), ("SIM3", "QF56od"), ("SIM4", "GG87jb"), ("SIM5", "PM95sq"), ("SIM6", "IO91wm")];
/// The gap between SIM1's CQ and its beacon, so each is heard on its own.
const PEER_GAP: Duration = Duration::from_secs(2);
/// With `MC_SIM_BUSY=1`, how long after the attach our side hears `BUSY ON`:
/// after the app has taken the attach, whose channel starts clear.
const BUSY_AFTER: Duration = Duration::from_millis(1500);

/// What SIM1 is like. The app reads it from the environment
/// (`SimPeer::from_env`); tests set it directly.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SimPeer {
    /// `MC_SIM_PEER_MINOR0=1`: an older MercuryChat (MCH/1 minor 0, no `file/2`).
    pub minor0: bool,
    /// `MC_SIM_PEER_OFFERS=1`: SIM1 offers `notes.txt` 5 s after a session
    /// starts and, once that ends, a 640-px photo.
    pub offers: bool,
    /// `MC_SIM_RATE=<bytes a second>`: the link moves this fast each way
    /// (the fake modem's drain model), so a file takes time as on the air.
    /// `None` is instant.
    pub rate: Option<f64>,
    /// `MC_SIM_CRYPTO=1`: both fake modems hold each other's key, so a link
    /// comes up encrypted when our switch is on. `MC_SIM_CRYPTO=mute`: and the
    /// line saying so never comes (the link stays "checking").
    pub crypto: Option<SimCrypto>,
    /// `MC_SIM_BUSY=1`: the channel reads busy, for a lab check of the waits
    /// for a clear channel. Our side's fake Mercury says `BUSY ON` once, a
    /// moment after the attach ([`SimModem::hold_channel_busy`]), and never
    /// `BUSY OFF`.
    pub busy: bool,
    /// `MC_SIM_PEER_AWAY=<text>`: SIM1 is away, and says so with this text at
    /// the start of each link (chat extras).
    pub away: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimCrypto {
    Keys,
    NoLinkLine,
}

impl SimPeer {
    pub fn from_env() -> SimPeer {
        let on = |k: &str| std::env::var_os(k).is_some_and(|v| v == "1");
        let rate = std::env::var("MC_SIM_RATE").ok().and_then(|v| v.parse::<f64>().ok()).filter(|r| *r > 0.0);
        let crypto = match std::env::var("MC_SIM_CRYPTO").as_deref() {
            Ok("1") => Some(SimCrypto::Keys),
            Ok("mute") => Some(SimCrypto::NoLinkLine),
            _ => None,
        };
        SimPeer {
            minor0: on("MC_SIM_PEER_MINOR0"),
            offers: on("MC_SIM_PEER_OFFERS"),
            rate,
            crypto,
            busy: on("MC_SIM_BUSY"),
            away: std::env::var("MC_SIM_PEER_AWAY").ok().filter(|t| !t.trim().is_empty()),
        }
    }
}

pub struct SimModem {
    pub net: Arc<FakeNet>,
    pub peer_callsign: String,
    pub station: Station,
    peer: AbortHandle,
    on_air: Option<AbortHandle>,
    busy: bool,
}

impl Drop for SimModem {
    fn drop(&mut self) {
        self.peer.abort(); // drops the peer station, its sockets and its lock
        if let Some(t) = self.on_air.take() {
            t.abort();
        }
    }
}

impl SimModem {
    /// Start the pair: our station in `station_dir`, `SIM1` in `peer_dir`,
    /// SIM1 as the environment says.
    pub async fn start(station_dir: &Path, peer_dir: &Path, callsign: &str) -> Result<SimModem, StationError> {
        Self::start_with(station_dir, peer_dir, callsign, SimPeer::from_env()).await
    }

    pub async fn start_with(
        station_dir: &Path,
        peer_dir: &Path,
        callsign: &str,
        sim_peer: SimPeer,
    ) -> Result<SimModem, StationError> {
        let ours = Callsign::parse(callsign).map_err(|e| StationError::Wrong(e.to_string()))?;
        let net = FakeNet::start().await;
        if let Some(r) = sim_peer.rate {
            net.set_drain_rate(0, r);
            net.set_drain_rate(1, r);
        }
        if let Some(crypto) = sim_peer.crypto {
            for (i, other) in [(0, PEER_CALLSIGN), (1, ours.as_str())] {
                net.set_crypto(i, true);
                net.set_trusts(i, other, Some(true));
            }
            net.set_mute_link_line(0, crypto == SimCrypto::NoLinkLine);
        }
        let peer_call = Callsign::parse(PEER_CALLSIGN).expect("valid simulator callsign");
        let mut cfg = StationConfig::defaults(peer_call, Endpoint::base("127.0.0.1", net.b_base), peer_dir);
        // An older MercuryChat: MCH/1 minor 0, chat and the never-wired `file`.
        if sim_peer.minor0 {
            cfg.proto_minor = 0;
            cfg.capabilities = vec!["chat".into(), "file".into()];
        }
        let mut peer = Station::open(cfg)?;
        peer.attach().await?;
        peer.set_listen(true).await?;
        let play = PeerPlay { offers: sim_peer.offers, extras: true, away: sim_peer.away.clone() };
        let peer = tokio::spawn(serve_peer_with(peer, true, None, play)).abort_handle();
        let mut station =
            Station::open(StationConfig::defaults(ours, Endpoint::base("127.0.0.1", net.a_base), station_dir))?;
        station.attach().await?;
        Ok(SimModem { net, peer_callsign: PEER_CALLSIGN.into(), station, peer, on_air: None, busy: sim_peer.busy })
    }

    /// With [`SimPeer::busy`], our side hears `BUSY ON` [`BUSY_AFTER`] from
    /// now; else nothing. Called once the app has the attach.
    pub fn hold_channel_busy(&self) {
        if !self.busy {
            return;
        }
        let net = Arc::clone(&self.net);
        tokio::spawn(async move {
            tokio::time::sleep(BUSY_AFTER).await;
            net.send_control(0, "BUSY ON");
        });
    }

    /// Our side's broadcast (KISS) port on the fake modem.
    pub fn broadcast_port(&self) -> u16 {
        self.net.a_bcast
    }

    /// Make SIM1 call CQ and send an MCB/1 beacon with its locator,
    /// [`PEER_FIRST`] after now and then every [`PEER_EVERY`], so the heard
    /// list has stations without a radio (M3a Task 10). As on the air, none
    /// goes out while a session is up; a skipped one is not made up later.
    pub fn start_peer_broadcasts(&mut self) {
        if self.on_air.is_some() {
            return;
        }
        let net = self.net.clone();
        let crowd = std::env::var_os("MC_SIM_CROWD").is_some_and(|v| v == "1");
        let task = tokio::spawn(async move {
            let mut seq = rand::random::<u32>();
            let mut next = tokio::time::Instant::now() + PEER_FIRST;
            loop {
                tokio::time::sleep_until(next).await;
                net.air_cq(1, PEER_CALLSIGN, "2300");
                tokio::time::sleep(PEER_GAP).await;
                if let Ok(b) = Beacon::new(seq, PEER_CALLSIGN, Some(PEER_GRID), CAP_CHAT) {
                    if net.air_broadcast(1, b.encode()) {
                        seq = seq.wrapping_add(1);
                    }
                }
                if crowd {
                    for (call, grid) in CROWD {
                        tokio::time::sleep(PEER_GAP).await;
                        if let Ok(b) = Beacon::new(seq, call, Some(grid), CAP_CHAT) {
                            if net.air_broadcast(1, b.encode()) {
                                seq = seq.wrapping_add(1);
                            }
                        }
                    }
                }
                next += PEER_EVERY;
            }
        });
        self.on_air = Some(task.abort_handle());
    }
}

/// SIM1's answer to a minor-1 message (M3c): it accepts the first QSY
/// candidate, and answers information requests from made-up values.
fn peer_reply(m: &PeerMsg) -> Option<PeerMsg> {
    match m {
        PeerMsg::QsyPropose(id, _) => Some(PeerMsg::QsyAnswer(*id, QsyAnswer::Accept { index: 0 })),
        PeerMsg::InfoRequest(id, req) => {
            let answer = match req.what {
                InfoWhat::Snr => InfoResponse {
                    snr: Some(SnrReport { db: 6.0, age_s: 1, source: "telemetry".into() }),
                    station: None,
                    reason: None,
                },
                InfoWhat::Station => InfoResponse {
                    snr: None,
                    station: Some(StationShare {
                        name: Some("Sim".into()),
                        qth: Some("Simulator".into()),
                        locator: Some(PEER_GRID.into()),
                        ..StationShare::default()
                    }),
                    reason: None,
                },
            };
            Some(PeerMsg::InfoResponse(*id, Box::new(answer)))
        }
        _ => None,
    }
}

/// SIM1 answers a file offer after this, like an operator would.
pub const PEER_ACCEPT_AFTER: Duration = Duration::from_secs(2);
/// With offers on, SIM1 offers its first file this long into a session.
pub const PEER_OFFER_AFTER: Duration = Duration::from_secs(5);

/// The text SIM1 offers: about 2 KB of made-up station notes.
fn sim_notes() -> Vec<u8> {
    let mut out = String::from("SIM1 station notes (simulator, made up)\n\n");
    let lines = [
        "Antenna: a wire dipole at 10 m, fed with ladder line.",
        "Rig: 100 W HF transceiver, USB data, ALC kept at zero.",
        "Mercury: BW2300 by day, BW500 when the band is poor.",
        "Schedule: 40 m in the evening, 20 m at midday.",
        "Notes: thanks for the QSO, 73 and good DX.",
    ];
    let mut i = 0;
    while out.len() < 2000 {
        out.push_str(&format!("{:02}. {}\n", i + 1, lines[i % lines.len()]));
        i += 1;
    }
    out.into_bytes()
}

/// The photo SIM1 offers: a 640 x 480 gradient made here, as JPEG (no
/// camera, no metadata, nobody's picture).
fn sim_photo() -> Vec<u8> {
    let img = image::RgbImage::from_fn(640, 480, |x, y| {
        image::Rgb([(x * 255 / 639) as u8, (y * 255 / 479) as u8, (((x + y) * 255) / 1118) as u8])
    });
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80)
        .encode_image(&img)
        .expect("a JPEG encodes in memory");
    out
}

/// SIM1's two offers, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SimOffer {
    Notes,
    Photo,
}

/// Make SIM1's file and prepare it to send, off the async threads
/// (encoding and zstd at level 19 are slow in a debug build), then offer it.
fn sim_offer(
    what: SimOffer,
    data_dir: std::path::PathBuf,
    tmp_dir: std::path::PathBuf,
    after: Duration,
    tx: mpsc::Sender<SessionCommand>,
    id: ObjectId,
) {
    tokio::spawn(async move {
        tokio::time::sleep(after).await;
        let made = tokio::task::spawn_blocking(move || {
            let (name, bytes) = match what {
                SimOffer::Notes => ("notes.txt", sim_notes()),
                SimOffer::Photo => ("photo.jpg", sim_photo()),
            };
            let dir = data_dir.join("sim-src");
            std::fs::create_dir_all(&dir).ok()?;
            let src = dir.join(name);
            std::fs::write(&src, bytes).ok()?;
            let p = crate::files::prepare(&src, crate::files::PhotoSize::Original, &tmp_dir, 1 << 20);
            p.map_err(|e| tracing::warn!("SIM1 could not prepare {name}: {e:?}")).ok()
        })
        .await;
        if let Ok(Some(prepared)) = made {
            let _ = tx.send(SessionCommand::SendFile { id, prepared }).await;
        }
    });
}

/// A chat a peer station stored: (sender, id, text).
pub type Received = (String, ObjectId, String);

/// A headless MercuryChat peer (the simulator's SIM1, and `m0-client peer`
/// in the real-Mercury labs): answer every call and run the session. Each
/// new chat is reported on `received` once it has been stored (its receipt
/// is already on the way); with `echo`, the same text is sent back.
/// Returns when the modem's control connection is gone.
pub async fn serve_peer(peer: Station, echo: bool, received: Option<mpsc::UnboundedSender<Received>>) {
    serve_peer_with(peer, echo, received, PeerPlay::default()).await
}

/// What SIM1 does beyond answering, echoing and accepting files.
#[derive(Debug, Clone, Default)]
pub struct PeerPlay {
    /// SIM1 offers its own two files in each session (M4).
    pub offers: bool,
    /// With `extras/1` negotiated: "is typing" before each echo, and a 👍
    /// for each chat received.
    pub extras: bool,
    /// With `extras/1` negotiated: AWAY with this text at each link start.
    pub away: Option<String>,
}

/// As `serve_peer`; every file offered is accepted after
/// `PEER_ACCEPT_AFTER`, and SIM1 does what `play` says.
pub async fn serve_peer_with(
    mut peer: Station,
    echo: bool,
    received: Option<mpsc::UnboundedSender<Received>>,
    play: PeerPlay,
) {
    let offers = play.offers;
    loop {
        let info = match peer.wait_incoming(Duration::from_secs(3600)).await {
            Ok(info) => info,
            Err(StationError::Timeout(_)) => continue,
            Err(StationError::BadPeer(p)) => {
                tracing::warn!("refusing a link from an invalid callsign {p:?}");
                if peer.abort().await.is_err() {
                    return;
                }
                continue;
            }
            Err(_) => return,
        };
        let (cmd_tx, mut cmd_rx) = mpsc::channel(64);
        let (_req_tx, mut req_rx) = mpsc::channel(1);
        let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
        let from = info.peer.clone();
        let (data_dir, tmp_dir) = (peer.cfg.data_dir.clone(), peer.tmp_dir());
        let watch = async {
            // SIM1's own offers: the notes first, the photo once they end.
            let mut next = offers.then_some(SimOffer::Notes);
            let mut offered: Option<ObjectId> = None;
            let mut extras = false;
            while let Some(ev) = ev_rx.recv().await {
                if let SessionEvent::Negotiated { caps, .. } = &ev {
                    extras = caps.iter().any(|c| c == mch_protocol::CAP_EXTRAS);
                    if let (true, Some(text)) = (extras, play.away.clone()) {
                        let _ = cmd_tx.send(SessionCommand::Peer(PeerMsg::Away(Away { text }))).await;
                    }
                }
                match &ev {
                    SessionEvent::Negotiated { caps, .. } if caps.iter().any(|c| c == mch_protocol::CAP_FILE) => {
                        if next == Some(SimOffer::Notes) {
                            next = Some(SimOffer::Photo);
                            let id = ObjectId::random();
                            offered = Some(id);
                            let (d, t) = (data_dir.clone(), tmp_dir.clone());
                            sim_offer(SimOffer::Notes, d, t, PEER_OFFER_AFTER, cmd_tx.clone(), id);
                        }
                    }
                    SessionEvent::FileOffered { id, .. } => {
                        let (tx, id) = (cmd_tx.clone(), *id);
                        tokio::spawn(async move {
                            tokio::time::sleep(PEER_ACCEPT_AFTER).await;
                            let _ = tx.send(SessionCommand::AcceptFile { id }).await;
                        });
                    }
                    SessionEvent::FileDelivered { id }
                    | SessionEvent::FileRejected { id, .. }
                    | SessionEvent::FileFailed { id, .. }
                    | SessionEvent::FileCancelled { id, .. }
                        if offered == Some(*id) =>
                    {
                        offered = None;
                        if next.take() == Some(SimOffer::Photo) {
                            let id = ObjectId::random();
                            offered = Some(id);
                            let (d, t) = (data_dir.clone(), tmp_dir.clone());
                            sim_offer(SimOffer::Photo, d, t, Duration::ZERO, cmd_tx.clone(), id);
                        }
                    }
                    _ => {}
                }
                if let SessionEvent::Peer(m) = &ev {
                    if let Some(reply) = peer_reply(m) {
                        let _ = cmd_tx.send(SessionCommand::Peer(reply)).await;
                    }
                    continue;
                }
                if let SessionEvent::ChatReceived { id, text, duplicate: false } = ev {
                    if let Some(tx) = &received {
                        let _ = tx.send((from.clone(), id, text.clone()));
                    }
                    let play_extras = extras && play.extras;
                    if play_extras {
                        let like = Reaction { emoji: Some("👍".into()) };
                        let _ = cmd_tx.send(SessionCommand::Peer(PeerMsg::Reaction(id, like))).await;
                    }
                    if echo {
                        if play_extras {
                            let _ = cmd_tx.send(SessionCommand::Peer(PeerMsg::Typing)).await;
                        }
                        let _ = cmd_tx.send(SessionCommand::SendChat { id: ObjectId::random(), text }).await;
                    }
                }
            }
            std::future::pending::<()>().await
        };
        let end = tokio::select! {
            end = peer.run_session(&info, &mut cmd_rx, &mut req_rx, ev_tx) => end,
            _ = watch => continue,
        };
        if let Err(e) = peer.end_link_after(&end, Duration::from_secs(60)).await {
            tracing::warn!("could not end the link after {end:?}: {e}");
            return;
        }
    }
}
