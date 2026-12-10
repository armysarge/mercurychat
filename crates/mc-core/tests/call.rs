//! M2 Task 5: calls, sessions, disconnect, abort and recovery through the
//! service. The simulator's SIM1 answers and runs MCH/1; the FakeNet tests
//! drive a peer station of their own on side B.
#![cfg(feature = "sim")]

mod common;

use mc_core::app::{
    spawn_app, AppCommand, AppError, AppEvent, AppHandle, AppOptions, AppSnapshot, CommandOk, EventEnvelope,
    ModemState, SessionDirection, SessionInfo, WaitTiming,
};
use mc_core::profile::{ModemTarget, StationProfile};
use mc_core::station::{Station, StationConfig};
use mc_storage::{OutState, Store};
use mercury_adapter::fake::FakeNet;
use mercury_adapter::{Callsign, Endpoint};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast::Receiver;
use tokio::sync::mpsc;

/// Seconds since the first test started (the log's clock too).
fn since_start() -> f64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64()
}

/// The app's log, timed from the test's start. Shown only for a test that
/// fails, so a slow start says where its time went.
fn trace() {
    since_start();
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("debug"))
        .with_timer(tracing_subscriber::fmt::time::uptime())
        .with_test_writer()
        .with_ansi(false)
        .try_init();
}

fn opts(root: &Path) -> AppOptions {
    AppOptions {
        sim_root: Some(root.to_path_buf()),
        stations_root: Some(root.join("stations")),
        // A call right after the attach goes to the modem at once: waiting
        // for a clear channel is tests/wait.rs's subject.
        wait_timing: Some(WaitTiming { settle: Duration::ZERO, ..WaitTiming::default() }),
        ..AppOptions::default()
    }
}

fn existing(base: u16) -> StationProfile {
    let mut p = StationProfile::new_existing("ZS6ABC");
    p.modem = ModemTarget::Existing {
        host: "127.0.0.1".into(),
        control_port: base,
        data_port: base + 1,
        broadcast_port: None,
        telemetry_url: None,
    };
    p
}

async fn snapshot(h: &AppHandle) -> AppSnapshot {
    match h.call(AppCommand::Snapshot).await.unwrap() {
        CommandOk::Snapshot(s) => s,
        other => panic!("{other:?}"),
    }
}

async fn next(rx: &mut Receiver<EventEnvelope>, secs: u64) -> AppEvent {
    let ev = tokio::time::timeout(common::secs(secs), rx.recv()).await.expect("an event in time").unwrap().event;
    if let AppEvent::ModemState { .. } | AppEvent::Session { .. } | AppEvent::CallFailed { .. } = &ev {
        println!("{:>8.3}s event {ev:?}", since_start());
    }
    ev
}

/// Wait for a modem state, failing on Faulted.
async fn until(rx: &mut Receiver<EventEnvelope>, want: ModemState, secs: u64) -> Option<String> {
    loop {
        if let AppEvent::ModemState { state, detail } = next(rx, secs).await {
            if state == want {
                return detail;
            }
            assert_ne!(state, ModemState::Faulted, "faulted: {detail:?}");
        }
    }
}

/// Every modem state up to and including `last`, in order.
async fn states_until(rx: &mut Receiver<EventEnvelope>, last: ModemState, secs: u64) -> Vec<ModemState> {
    let mut seen = Vec::new();
    loop {
        if let AppEvent::ModemState { state, detail } = next(rx, secs).await {
            assert_ne!(state, ModemState::Faulted, "faulted: {detail:?}");
            seen.push(state);
            if state == last {
                return seen;
            }
        }
    }
}

/// Start an app on `profile` and wait until its modem is Ready.
async fn ready(root: &Path, profile: StationProfile) -> (AppHandle, Receiver<EventEnvelope>, String) {
    ready_with(root, profile, None).await
}

async fn ready_with(
    root: &Path,
    profile: StationProfile,
    radio_hello_timeout: Option<Duration>,
) -> (AppHandle, Receiver<EventEnvelope>, String) {
    trace();
    let h = spawn_app(Store::open_in_memory().unwrap(), AppOptions { radio_hello_timeout, ..opts(root) });
    let id = match h.call(AppCommand::SaveProfile { profile }).await.unwrap() {
        CommandOk::Profile(p) => p.id,
        other => panic!("{other:?}"),
    };
    let mut rx = h.subscribe();
    h.call(AppCommand::SelectProfile { id: Some(id.clone()) }).await.unwrap();
    until(&mut rx, ModemState::Listening, 15).await;
    (h, rx, id)
}

fn station_db(root: &Path, id: &str) -> PathBuf {
    root.join("stations").join(id).join("station.db")
}

/// An outgoing message the modem has taken but not yet confirmed.
fn in_flight(root: &Path, id: &str, peer: &str) -> [u8; 16] {
    let mut store = Store::open(&station_db(root, id)).unwrap();
    let wire = mch_protocol::ObjectId::random().0;
    store.insert_outgoing(peer, &wire, "in flight").unwrap();
    store.set_out_state(peer, &wire, OutState::AwaitingReceipt, Some(1)).unwrap();
    wire
}

fn out_state(root: &Path, id: &str, peer: &str, wire: &[u8; 16]) -> Option<OutState> {
    Store::open(&station_db(root, id)).unwrap().out_state(peer, wire).unwrap()
}

async fn call(h: &AppHandle, peer: &str) -> Result<CommandOk, AppError> {
    h.call(AppCommand::Call { peer: peer.into() }).await
}

/// SIM1 on side B of `net`, run by the test.
async fn peer_station(net: &FakeNet, dir: &Path) -> Station {
    let call = Callsign::parse("SIM1").unwrap();
    let mut st = Station::open(StationConfig::defaults(call, Endpoint::base("127.0.0.1", net.b_base), dir)).unwrap();
    st.attach().await.unwrap();
    st
}

/// Audit M1: leaving the station mid-session (another station, a saved
/// profile, quit) still closes the session's record and its in-flight state.
#[tokio::test(flavor = "multi_thread")]
async fn leaving_the_station_mid_session_closes_its_record() {
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx, id) = ready(dir.path(), StationProfile::new_simulator("ZS6ABC")).await;
    call(&h, "sim1").await.unwrap();
    let session = loop {
        if let AppEvent::Session { session: Some(s) } = next(&mut rx, 15).await {
            break s;
        }
    };
    let wire = in_flight(dir.path(), &id, "SIM1");
    h.call(AppCommand::SelectProfile { id: None }).await.unwrap();
    let db = station_db(dir.path(), &id);
    let end = tokio::time::Instant::now() + Duration::from_secs(10);
    let row = loop {
        let row = Store::open(&db).unwrap().session(&session.session_id).unwrap().expect("the session row");
        if row.ended_utc.is_some() || tokio::time::Instant::now() > end {
            break row;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert!(row.ended_utc.is_some(), "the session is still open: {row:?}");
    assert_eq!(row.outcome.as_deref(), Some("commands_closed"));
    assert_eq!(out_state(dir.path(), &id, "SIM1", &wire), Some(OutState::Uncertain), "in flight is uncertain");
}

#[tokio::test(flavor = "multi_thread")]
async fn call_sim1_reaches_connected() {
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx, _) = ready(dir.path(), StationProfile::new_simulator("ZS6ABC")).await;
    assert_eq!(call(&h, "sim1").await.unwrap(), CommandOk::Done);
    let mut states = Vec::new();
    let mut session: Option<SessionInfo> = None;
    while !(states.last() == Some(&ModemState::Connected) && session.is_some()) {
        match next(&mut rx, 15).await {
            AppEvent::ModemState { state, detail } => {
                assert_ne!(state, ModemState::Faulted, "faulted: {detail:?}");
                states.push(state);
            }
            AppEvent::Session { session: s } => session = s,
            AppEvent::CallFailed { peer, reason } => panic!("call to {peer} failed: {reason}"),
            _ => {}
        }
    }
    assert_eq!(states, [ModemState::Calling, ModemState::Negotiating, ModemState::Connected]);
    let s = session.unwrap();
    assert_eq!(s.peer, "SIM1");
    assert_eq!(s.direction, SessionDirection::Outgoing);
    assert_eq!(s.peer_app.as_deref(), Some("MercuryChat"));
    let snap = snapshot(&h).await;
    assert_eq!(snap.modem, ModemState::Connected);
    assert_eq!(snap.session.as_ref().map(|s| s.peer.as_str()), Some("SIM1"));
}

#[tokio::test(flavor = "multi_thread")]
async fn second_call_is_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx, _) = ready(dir.path(), StationProfile::new_simulator("ZS6ABC")).await;
    call(&h, "SIM1").await.unwrap();
    match call(&h, "SIM1").await {
        Err(AppError::Conflict { message }) => assert_eq!(message, "a call or session is already in progress"),
        other => panic!("expected Conflict while calling, got {other:?}"),
    }
    until(&mut rx, ModemState::Connected, 15).await;
    match call(&h, "SIM1").await {
        Err(AppError::Conflict { message }) => assert_eq!(message, "a call or session is already in progress"),
        other => panic!("expected Conflict while connected, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_call_returns_to_ready() {
    let dir = tempfile::tempdir().unwrap();
    let net = FakeNet::start().await;
    net.set_unanswered_calls(true); // nobody answers, and Mercury keeps trying
    let (h, mut rx, _) = ready(dir.path(), existing(net.a_base)).await;
    call(&h, "SIM1").await.unwrap();
    until(&mut rx, ModemState::Calling, 5).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(snapshot(&h).await.modem, ModemState::Calling, "still calling while nobody answers");
    assert_eq!(h.call(AppCommand::CancelCall).await.unwrap(), CommandOk::Done);
    assert_eq!(states_until(&mut rx, ModemState::Listening, 10).await, [ModemState::Listening]);
    assert!(net.log().iter().any(|l| l == "A> ABORT"), "the call attempt was stopped at the modem");
    assert_eq!(snapshot(&h).await.session, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn disconnect_drains_then_ready() {
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx, _) = ready(dir.path(), StationProfile::new_simulator("ZS6ABC")).await;
    call(&h, "SIM1").await.unwrap();
    until(&mut rx, ModemState::Connected, 15).await;
    assert_eq!(h.call(AppCommand::Disconnect).await.unwrap(), CommandOk::Done);
    let mut ended = false;
    let mut states = Vec::new();
    while states.last() != Some(&ModemState::Listening) || !ended {
        match next(&mut rx, 15).await {
            AppEvent::ModemState { state, .. } => states.push(state),
            AppEvent::Session { session: None } => ended = true,
            _ => {}
        }
    }
    assert_eq!(states, [ModemState::Draining, ModemState::Listening]);
    assert_eq!(snapshot(&h).await.session, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn abort_marks_in_flight_uncertain() {
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx, id) = ready(dir.path(), StationProfile::new_simulator("ZS6ABC")).await;
    call(&h, "SIM1").await.unwrap();
    until(&mut rx, ModemState::Connected, 15).await;
    let wire = in_flight(dir.path(), &id, "SIM1");
    assert_eq!(h.call(AppCommand::Abort).await.unwrap(), CommandOk::Done);
    let detail = until(&mut rx, ModemState::Listening, 30).await.unwrap_or_default();
    assert!(detail.contains("uncertain"), "{detail}");
    assert!(!detail.to_lowercase().contains("ptt"), "no label may claim the transmitter state: {detail}");
    assert_eq!(out_state(dir.path(), &id, "SIM1", &wire), Some(OutState::Uncertain));
}

#[tokio::test(flavor = "multi_thread")]
async fn control_loss_recovers_and_resumes_listening() {
    let dir = tempfile::tempdir().unwrap();
    let net: Arc<FakeNet> = FakeNet::start().await;
    let mut peer = peer_station(&net, &dir.path().join("peer")).await;
    let (h, mut rx, id) = ready(dir.path(), existing(net.a_base)).await;

    // SIM1 calls us; we answer because we are listening.
    let peer_task = tokio::spawn(async move {
        let info = peer.call(&Callsign::parse("ZS6ABC").unwrap(), Duration::from_secs(10)).await.unwrap();
        let (_cmd_tx, mut cmd_rx) = mpsc::channel(8);
        let (_req_tx, mut req_rx) = mpsc::channel(1);
        let (ev_tx, _ev_rx) = mpsc::unbounded_channel();
        peer.run_session(&info, &mut cmd_rx, &mut req_rx, ev_tx).await
    });
    let states = states_until(&mut rx, ModemState::Connected, 15).await;
    assert_eq!(states, [ModemState::Negotiating, ModemState::Connected]);
    // The session is reported just after the Connected state (as in listen.rs).
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let s = loop {
        if let Some(s) = snapshot(&h).await.session {
            break s;
        }
        assert!(tokio::time::Instant::now() < deadline, "no session after Connected");
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert_eq!((s.peer.as_str(), s.direction), ("SIM1", SessionDirection::Incoming));

    let wire = in_flight(dir.path(), &id, "SIM1");
    let listen_ons = net.log().iter().filter(|l| *l == "A> LISTEN ON").count();
    net.kill_client(0); // Mercury closes our sockets mid-session
    until(&mut rx, ModemState::Recovering, 10).await;
    until(&mut rx, ModemState::Listening, 60).await;
    assert_eq!(snapshot(&h).await.modem, ModemState::Listening, "recovery resumes listening (D18)");
    assert_eq!(
        net.log().iter().filter(|l| *l == "A> LISTEN ON").count(),
        listen_ons + 1,
        "one LISTEN ON after recovery"
    );
    assert_eq!(out_state(dir.path(), &id, "SIM1", &wire), Some(OutState::Uncertain));
    assert_eq!(snapshot(&h).await.session, None);
    peer_task.abort();
}

/// Over a real modem HELLO takes tens of seconds (M0: 23 s at BW2300, 48.7 s
/// at BW500), so a real Mercury's session must not give up after a few.
/// A task stopped mid-recovery still holds the endpoint lock and sockets; the
/// station selected again must wait for it to let go, not fault with
/// "another MercuryChat instance" naming our own pid (final review I1).
#[tokio::test(flavor = "multi_thread")]
async fn reselect_while_recovering_hands_over() {
    let dir = tempfile::tempdir().unwrap();
    let net = FakeNet::start().await;
    let h = spawn_app(
        Store::open_in_memory().unwrap(),
        AppOptions { locks_dir: Some(dir.path().join("locks")), ..opts(dir.path()) },
    );
    let id = match h.call(AppCommand::SaveProfile { profile: existing(net.a_base) }).await.unwrap() {
        CommandOk::Profile(p) => p.id,
        other => panic!("{other:?}"),
    };
    let mut rx = h.subscribe();
    h.call(AppCommand::SelectProfile { id: Some(id.clone()) }).await.unwrap();
    until(&mut rx, ModemState::Listening, 15).await;

    net.kill_client(0); // idle: recovery waits ~20 s for a teardown frame that never keys
    until(&mut rx, ModemState::Recovering, 10).await;
    h.call(AppCommand::SelectProfile { id: None }).await.unwrap();
    h.call(AppCommand::SelectProfile { id: Some(id) }).await.unwrap();
    until(&mut rx, ModemState::Listening, 15).await;
    assert_eq!(snapshot(&h).await.modem, ModemState::Listening);
}

/// Deterministic form of the above: a task stopped while calling ends the call
/// at the modem first (about 2 s) and holds the endpoint lock meanwhile. "No
/// station" then the same station again must still wait for it (CI found the
/// hand-over lost across the "no station" selection).
#[tokio::test(flavor = "multi_thread")]
async fn reselect_while_a_call_is_cancelled_hands_over() {
    let dir = tempfile::tempdir().unwrap();
    let net = FakeNet::start().await;
    net.set_unanswered_calls(true); // nobody answers, and Mercury keeps trying
    let h = spawn_app(
        Store::open_in_memory().unwrap(),
        AppOptions { locks_dir: Some(dir.path().join("locks")), ..opts(dir.path()) },
    );
    let id = match h.call(AppCommand::SaveProfile { profile: existing(net.a_base) }).await.unwrap() {
        CommandOk::Profile(p) => p.id,
        other => panic!("{other:?}"),
    };
    let mut rx = h.subscribe();
    h.call(AppCommand::SelectProfile { id: Some(id.clone()) }).await.unwrap();
    until(&mut rx, ModemState::Listening, 15).await;
    call(&h, "SIM1").await.unwrap();
    until(&mut rx, ModemState::Calling, 5).await;

    h.call(AppCommand::SelectProfile { id: None }).await.unwrap();
    h.call(AppCommand::SelectProfile { id: Some(id) }).await.unwrap();
    until(&mut rx, ModemState::Listening, 15).await;
    assert!(net.log().iter().any(|l| l == "A> ABORT"), "the stopped task ended the call at the modem");
}

#[tokio::test(flavor = "multi_thread")]
async fn existing_modem_waits_for_a_slow_hello() {
    let dir = tempfile::tempdir().unwrap();
    let net = FakeNet::start().await;
    let mut peer = peer_station(&net, &dir.path().join("peer")).await;
    peer.set_listen(true).await.unwrap();
    let peer_task = tokio::spawn(async move {
        let info = peer.wait_incoming(Duration::from_secs(30)).await.unwrap();
        tokio::time::sleep(Duration::from_secs(8)).await; // a slow link: HELLO comes late
        let (_cmd_tx, mut cmd_rx) = mpsc::channel(8);
        let (_req_tx, mut req_rx) = mpsc::channel(1);
        let (ev_tx, _ev_rx) = mpsc::unbounded_channel();
        peer.run_session(&info, &mut cmd_rx, &mut req_rx, ev_tx).await
    });
    let (h, mut rx, _) = ready(dir.path(), existing(net.a_base)).await;
    call(&h, "SIM1").await.unwrap();
    loop {
        match next(&mut rx, 20).await {
            AppEvent::ModemState { state: ModemState::Connected, .. } => break,
            AppEvent::CallFailed { reason, .. } => panic!("gave up on a slow HELLO: {reason}"),
            _ => {}
        }
    }
    peer_task.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn invalid_peer_is_validation() {
    let dir = tempfile::tempdir().unwrap();
    let (h, _rx, _) = ready(dir.path(), StationProfile::new_simulator("ZS6ABC")).await;
    for bad in ["", "A B", "SIM1\rLISTEN ON", "ABCDEFGHIJKLMNOP"] {
        match call(&h, bad).await {
            Err(AppError::Validation { errors }) => assert_eq!(errors[0].field, "peer", "{bad:?}"),
            other => panic!("{bad:?}: expected Validation, got {other:?}"),
        }
    }
    assert_eq!(snapshot(&h).await.modem, ModemState::Listening);
}

#[tokio::test(flavor = "multi_thread")]
async fn non_mercurychat_peer_is_explained() {
    let dir = tempfile::tempdir().unwrap();
    let net = FakeNet::start().await;
    // SIM1 accepts the link but runs no MCH/1 session: no HELLO ever comes.
    let mut peer = peer_station(&net, &dir.path().join("peer")).await;
    peer.set_listen(true).await.unwrap();
    let peer_task = tokio::spawn(async move {
        let _info = peer.wait_incoming(Duration::from_secs(30)).await;
        tokio::time::sleep(Duration::from_secs(60)).await;
    });
    let (h, mut rx, id) = ready_with(dir.path(), existing(net.a_base), Some(Duration::from_secs(5))).await;
    call(&h, "SIM1").await.unwrap();
    let (peer, reason) = loop {
        match next(&mut rx, 20).await {
            AppEvent::CallFailed { peer, reason } => break (peer, reason),
            AppEvent::Session { session: Some(s) } => panic!("a session was announced: {s:?}"),
            AppEvent::ModemState { state: ModemState::Connected, .. } => panic!("Connected without HELLO"),
            _ => {}
        }
    };
    assert_eq!(peer, "SIM1");
    assert_eq!(reason, "the station answered but is not running MercuryChat (no HELLO)");
    until(&mut rx, ModemState::Listening, 15).await;
    assert_eq!(snapshot(&h).await.session, None);
    assert!(Store::open(&station_db(dir.path(), &id)).unwrap().conversations().unwrap().is_empty());
    assert!(!net.session_up(), "the link was taken down");
    peer_task.abort();
}

#[test]
fn wait_scale_takes_only_a_sane_whole_number() {
    assert_eq!(common::scale(None), 1);
    assert_eq!(common::scale(Some("4")), 4);
    assert_eq!(common::scale(Some(" 2 ")), 2);
    assert_eq!(common::scale(Some("0")), 1);
    assert_eq!(common::scale(Some("99")), 1);
    assert_eq!(common::scale(Some("fast")), 1);
}
