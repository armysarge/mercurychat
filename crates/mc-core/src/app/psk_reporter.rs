//! The PSK Reporter task (docs: `crate::psk`): it keeps the stations this
//! station hears and sends them to PSK Reporter over UDP, on the service's
//! schedule. It is off in every test (no endpoint is given), and for a
//! station that is switched off, has no valid locator, or is the simulator.

use crate::psk::{self, Outbox, Receiver, Spot};
use serde::Serialize;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, watch};
use ts_rs::TS;

/// The app-wide switch (default on): `"0"` is off.
pub const SETTING: &str = "psk.enabled";

/// What the UI is told.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PskView {
    pub enabled: bool,
    /// Reports can go now: switched on, a station in use with a valid locator.
    pub reporting: bool,
    /// Why not, when switched on but not reporting: `noStation`, `noLocator`, `simulator`.
    pub why_not: Option<String>,
    #[ts(type = "number")]
    pub spots_sent: u32,
    pub last_sent_utc: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Default)]
struct Status {
    spots_sent: u32,
    last_sent_utc: Option<String>,
    last_error: Option<String>,
}

/// The running reporter.
pub struct PskHandle {
    spots: mpsc::UnboundedSender<Spot>,
    who: watch::Sender<Option<Receiver>>,
    status: Arc<Mutex<Status>>,
}

impl PskHandle {
    /// A sender of spots, for the heard-station code.
    pub fn spot_sender(&self) -> mpsc::UnboundedSender<Spot> {
        self.spots.clone()
    }

    /// Who is listening now; `None` stops reporting and forgets what waits.
    pub fn set_receiver(&self, r: Option<Receiver>) {
        self.who.send_if_modified(|cur| {
            if *cur == r {
                return false;
            }
            *cur = r;
            true
        });
    }

    pub fn fill(&self, view: &mut PskView) {
        if let Ok(s) = self.status.lock() {
            view.spots_sent = s.spots_sent;
            view.last_sent_utc.clone_from(&s.last_sent_utc);
            view.last_error.clone_from(&s.last_error);
        }
    }
}

/// Start the task. `endpoint` is `host:port`.
pub fn spawn(endpoint: String) -> PskHandle {
    spawn_with(endpoint, Duration::from_secs(10))
}

/// As [`spawn`], looking at the outbox every `tick` (tests use a short one).
pub fn spawn_with(endpoint: String, tick: Duration) -> PskHandle {
    let (spots, mut rx) = mpsc::unbounded_channel::<Spot>();
    let (who, mut who_rx) = watch::channel::<Option<Receiver>>(None);
    let status = Arc::new(Mutex::new(Status::default()));
    let shared = status.clone();
    tokio::spawn(async move {
        let mut outbox = Outbox::default();
        // The same source port for every datagram, as the service asks.
        let mut socket: Option<UdpSocket> = None;
        let domain = rand_u32();
        let jitter = Duration::from_secs(u64::from(rand_u32() % 60));
        let mut tick = tokio::time::interval(tick);
        // Whom the waiting spots were heard by: they are only ever sent as that station.
        let mut heard_by: Option<Receiver> = None;
        loop {
            tokio::select! {
                spot = rx.recv() => {
                    let Some(spot) = spot else { return };
                    if who_rx.borrow().is_some() {
                        outbox.add(spot, Instant::now());
                    }
                }
                changed = who_rx.changed() => {
                    if changed.is_err() { return; }
                    let now = who_rx.borrow().clone();
                    if now.is_none() || now != heard_by { outbox.clear(); }
                    heard_by = now;
                }
                _ = tick.tick() => {
                    let Some(receiver) = who_rx.borrow().clone() else { continue };
                    if !outbox.due(Instant::now(), jitter) { continue; }
                    let (spots, templates, sequence) = outbox.take(Instant::now());
                    if spots.is_empty() { continue; }
                    let now = u32::try_from(chrono::Utc::now().timestamp()).unwrap_or(0);
                    let bytes = psk::datagram(&receiver, &spots, templates, now, sequence, domain);
                    let result = send(&endpoint, &mut socket, &bytes).await;
                    if let Ok(mut s) = shared.lock() {
                        match result {
                            Ok(()) => {
                                s.spots_sent = s.spots_sent.saturating_add(spots.len() as u32);
                                s.last_sent_utc = Some(mc_storage::now_utc());
                                s.last_error = None;
                            }
                            Err(e) => s.last_error = Some(e),
                        }
                    }
                }
            }
        }
    });
    PskHandle { spots, who, status }
}

async fn send(endpoint: &str, socket: &mut Option<UdpSocket>, bytes: &[u8]) -> Result<(), String> {
    let addr = tokio::net::lookup_host(endpoint)
        .await
        .map_err(|e| format!("could not look up {endpoint}: {e}"))?
        .find(std::net::SocketAddr::is_ipv4)
        .ok_or_else(|| format!("{endpoint} has no IPv4 address"))?;
    if socket.is_none() {
        *socket = Some(UdpSocket::bind("0.0.0.0:0").await.map_err(|e| format!("could not open a UDP port: {e}"))?);
    }
    let Some(s) = socket.as_ref() else { return Err("no socket".into()) };
    s.send_to(bytes, addr).await.map(|_| ()).map_err(|e| format!("could not send to {endpoint}: {e}"))
}

/// A random number without a new dependency: the clock's nanoseconds and the address of a local, hashed.
fn rand_u32() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    h.finish() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receiver() -> Receiver {
        Receiver { callsign: "ZS6ABC".into(), locator: "KG33xx".into(), software: "MercuryChat test".into() }
    }

    fn spot(call: &str) -> Spot {
        Spot {
            callsign: call.into(),
            locator: Some("KG44".into()),
            freq_hz: 14_105_000,
            snr_db: Some(2),
            heard_unix: 1_700_000_000,
        }
    }

    async fn listener() -> (UdpSocket, String) {
        let l = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap().to_string();
        (l, addr)
    }

    async fn datagram(l: &UdpSocket, secs: u64) -> Option<Vec<u8>> {
        let mut buf = vec![0u8; 2048];
        let n = tokio::time::timeout(Duration::from_secs(secs), l.recv(&mut buf)).await.ok()?.ok()?;
        buf.truncate(n);
        Some(buf)
    }

    /// The first report goes at once (no earlier one to wait for), with the templates,
    /// the receiver and the spot; a second callsign then waits five minutes.
    #[tokio::test]
    async fn a_heard_station_is_sent_to_the_endpoint_with_the_templates() {
        let (l, addr) = listener().await;
        let psk = spawn_with(addr, Duration::from_millis(50));
        psk.set_receiver(Some(receiver()));
        tokio::time::sleep(Duration::from_millis(100)).await;
        psk.spot_sender().send(spot("N1DQ")).unwrap();
        let d = datagram(&l, 5).await.expect("a datagram");
        assert_eq!(&d[..2], &[0x00, 0x0A]);
        assert_eq!(u16::from_be_bytes([d[2], d[3]]) as usize, d.len());
        let text = String::from_utf8_lossy(&d);
        assert!(
            text.contains("ZS6ABC")
                && text.contains("KG33xx")
                && text.contains("N1DQ")
                && text.contains("MercuryChat test"),
            "{text:?}"
        );
        let mut view = PskView::default();
        for _ in 0..40 {
            psk.fill(&mut view);
            if view.spots_sent == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(view.spots_sent, 1);
        assert!(view.last_sent_utc.is_some() && view.last_error.is_none());
        psk.spot_sender().send(spot("KB1MBX")).unwrap();
        assert!(datagram(&l, 1).await.is_none(), "the next one waits for the five minutes");
    }

    /// Without a receiver (switched off, or no locator) nothing is kept or sent.
    #[tokio::test]
    async fn nothing_is_sent_while_nobody_is_listening() {
        let (l, addr) = listener().await;
        let psk = spawn_with(addr, Duration::from_millis(50));
        psk.spot_sender().send(spot("N1DQ")).unwrap();
        assert!(datagram(&l, 1).await.is_none());
        // Switching on later does not send what was heard while it was off.
        psk.set_receiver(Some(receiver()));
        assert!(datagram(&l, 1).await.is_none());
    }

    /// A spot heard as one station is never sent naming another as the
    /// receiver: a station switch drops what was waiting.
    #[tokio::test]
    async fn a_station_switch_drops_the_old_stations_spots() {
        let (l, addr) = listener().await;
        let psk = spawn_with(addr, Duration::from_millis(500));
        psk.set_receiver(Some(receiver()));
        tokio::time::sleep(Duration::from_millis(50)).await;
        psk.spot_sender().send(spot("N1DQ")).unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        let other = Receiver { callsign: "ZS1XYZ".into(), locator: "JF96".into(), ..receiver() };
        psk.set_receiver(Some(other));
        tokio::time::sleep(Duration::from_millis(50)).await;
        psk.spot_sender().send(spot("KB1MBX")).unwrap();
        let d = datagram(&l, 5).await.expect("the new station's spot");
        let text = String::from_utf8_lossy(&d);
        assert!(text.contains("ZS1XYZ") && text.contains("KB1MBX"), "{text:?}");
        assert!(!text.contains("N1DQ"), "the old station's spot went under the new one: {text:?}");
    }
}
