//! Sends wait for a clear channel (wait-for-clear design, 7 Dec 2026): a CQ,
//! Beacon now, a broadcast message and a QSY suggestion started while Mercury
//! says BUSY go once the channel has been clear a moment, or by Send now;
//! Cancel, a state change or the limit drops them. Through the service
//! against the fake Mercury pair, side A being the app's station.
#![cfg(feature = "sim")]

mod common;

use mc_core::app::{
    spawn_app, AppCommand, AppError, AppEvent, AppHandle, AppOptions, AppSnapshot, BroadcastKind, BroadcastOutcome,
    ChannelState, CommandOk, EventEnvelope, FrequencyEntry, ModemState, WaitKind, WaitTiming,
};
use mc_core::profile::{ModemTarget, StationProfile};
use mc_storage::Store;
use mercury_adapter::fake::FakeNet;
use std::path::Path;
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::broadcast::Receiver;
use tokio::time::Instant;

const ME: &str = "ZS6ABC";
const PEER: &str = "ZS1XYZ";

/// Short waits, so the tests run in real time. The limit is long enough that
/// a slow runner never gives up a send a test waits to see go.
fn timing() -> WaitTiming {
    WaitTiming {
        settle: Duration::from_millis(300),
        beacon_clear: Duration::from_secs(60),
        limit: Duration::from_secs(20),
        ignore_for: Duration::from_secs(2),
    }
}

/// [`timing`], giving up after 2 seconds.
fn gives_up_soon() -> WaitTiming {
    WaitTiming { limit: Duration::from_secs(2), ..timing() }
}

fn existing(net: &FakeNet) -> StationProfile {
    let mut p = StationProfile::new_existing(ME);
    p.modem = ModemTarget::Existing {
        host: "127.0.0.1".into(),
        control_port: net.a_base,
        data_port: net.a_base + 1,
        broadcast_port: Some(net.a_bcast),
        telemetry_url: None,
    };
    p
}

/// The next event that `want` accepts, within `secs`.
async fn wait_for<T>(rx: &mut Receiver<EventEnvelope>, secs: u64, mut want: impl FnMut(&AppEvent) -> Option<T>) -> T {
    let deadline = Instant::now() + common::secs(secs);
    loop {
        let ev = match tokio::time::timeout_at(deadline, rx.recv()).await {
            Err(_) => panic!("no matching event within {secs} s"),
            Ok(Err(RecvError::Lagged(_))) => continue,
            Ok(Err(RecvError::Closed)) => panic!("the event stream closed"),
            Ok(Ok(env)) => env.event,
        };
        if let Some(t) = want(&ev) {
            return t;
        }
    }
}

async fn until_state(rx: &mut Receiver<EventEnvelope>, want: ModemState) {
    wait_for(rx, 15, |e| matches!(e, AppEvent::ModemState { state, .. } if *state == want).then_some(())).await
}

/// An app on side A of `net`, Listening, the channel clear for longer than
/// `timing.settle` (a send goes at once).
async fn ready_with(root: &Path, net: &FakeNet, timing: WaitTiming) -> (AppHandle, Receiver<EventEnvelope>) {
    let opts = AppOptions {
        sim_root: Some(root.to_path_buf()),
        stations_root: Some(root.join("stations")),
        wait_timing: Some(timing),
        ..AppOptions::default()
    };
    let h = spawn_app(Store::open_in_memory().unwrap(), opts);
    let id = match h.call(AppCommand::SaveProfile { profile: existing(net) }).await.unwrap() {
        CommandOk::Profile(p) => p.id,
        other => panic!("{other:?}"),
    };
    let mut rx = h.subscribe();
    h.call(AppCommand::SelectProfile { id: Some(id) }).await.unwrap();
    until_state(&mut rx, ModemState::Listening).await;
    tokio::time::sleep(timing.settle + Duration::from_millis(100)).await;
    (h, rx)
}

async fn ready(root: &Path, net: &FakeNet) -> (AppHandle, Receiver<EventEnvelope>) {
    ready_with(root, net, timing()).await
}

async fn snap(h: &AppHandle) -> AppSnapshot {
    match h.call(AppCommand::Snapshot).await.unwrap() {
        CommandOk::Snapshot(s) => s,
        other => panic!("{other:?}"),
    }
}

/// The snapshot once `pred` holds of it, polling every 25 ms.
async fn wait_snap(h: &AppHandle, secs: u64, what: &str, pred: impl Fn(&AppSnapshot) -> bool) -> AppSnapshot {
    let end = Instant::now() + common::secs(secs);
    loop {
        let s = snap(h).await;
        if pred(&s) {
            return s;
        }
        assert!(Instant::now() < end, "timed out waiting for {what}: channel {:?}", s.beacon.channel);
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// Mercury says `BUSY ON` (true) or `BUSY OFF`; back once the app has seen
/// it, so a command sent next never overtakes it.
async fn busy(h: &AppHandle, net: &FakeNet, on: bool) {
    net.send_control(0, if on { "BUSY ON" } else { "BUSY OFF" });
    wait_snap(h, 5, "the BUSY line", |s| matches!(s.beacon.channel, ChannelState::Busy { .. }) == on).await;
}

/// CQs this station has sent.
fn cqs(net: &FakeNet) -> usize {
    net.log().iter().filter(|l| l.starts_with("A> CQFRAME")).count()
}

/// Waits until `pred` holds, within `secs`.
async fn eventually(secs: u64, what: &str, pred: impl Fn() -> bool) {
    let end = Instant::now() + common::secs(secs);
    while !pred() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// The next outcome of a broadcast of `kind` that is not `Submitted`.
async fn outcome(rx: &mut Receiver<EventEnvelope>, kind: BroadcastKind, secs: u64) -> BroadcastOutcome {
    wait_for(rx, secs, |e| match e {
        AppEvent::Broadcast { kind: k, outcome } if *k == kind && *outcome != BroadcastOutcome::Submitted => {
            Some(outcome.clone())
        }
        _ => None,
    })
    .await
}

fn conflict(res: Result<CommandOk, AppError>) -> String {
    match res {
        Err(AppError::Conflict { message }) => message,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

async fn activity(h: &AppHandle) -> Vec<String> {
    match h.call(AppCommand::Activity).await.unwrap() {
        CommandOk::Activity { entries } => entries.into_iter().map(|e| e.text).collect(),
        other => panic!("{other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cq_while_clear_goes_at_once() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, _rx) = ready(dir.path(), &net).await;
    assert_eq!(h.call(AppCommand::SendCq).await.unwrap(), CommandOk::Done);
    assert_eq!(snap(&h).await.tx_wait, None, "nothing waited");
    eventually(1, "the CQ", || cqs(&net) == 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cq_right_after_the_attach_waits_for_the_detector() {
    // Clear from the attach, when Mercury's detector starts: a CQ sent at once
    // waits until the channel has been clear for the settle time.
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let opts = AppOptions {
        sim_root: Some(dir.path().to_path_buf()),
        stations_root: Some(dir.path().join("stations")),
        wait_timing: Some(WaitTiming { settle: Duration::from_secs(3), ..timing() }),
        ..AppOptions::default()
    };
    let h = spawn_app(Store::open_in_memory().unwrap(), opts);
    let id = match h.call(AppCommand::SaveProfile { profile: existing(&net) }).await.unwrap() {
        CommandOk::Profile(p) => p.id,
        other => panic!("{other:?}"),
    };
    let mut rx = h.subscribe();
    h.call(AppCommand::SelectProfile { id: Some(id) }).await.unwrap();
    until_state(&mut rx, ModemState::Listening).await;
    assert_eq!(h.call(AppCommand::SendCq).await.unwrap(), CommandOk::Done);
    assert_eq!(snap(&h).await.tx_wait.map(|w| w.what), Some(WaitKind::Cq));
    eventually(6, "the CQ once the channel has been clear 3 s", || cqs(&net) == 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cq_while_busy_waits_then_goes_after_settle() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    // A settle long enough to see.
    let slow = WaitTiming { settle: Duration::from_secs(1), ..timing() };
    let (h, _rx) = ready_with(dir.path(), &net, slow).await;
    busy(&h, &net, true).await;
    assert_eq!(h.call(AppCommand::SendCq).await.unwrap(), CommandOk::Done);
    let w = snap(&h).await.tx_wait.expect("the CQ waits");
    assert_eq!((w.what, w.peer), (WaitKind::Cq, None));
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(cqs(&net), 0, "not while busy");
    busy(&h, &net, false).await;
    assert_eq!(cqs(&net), 0, "not before the channel has been clear a moment");
    assert!(snap(&h).await.tx_wait.is_some());
    eventually(3, "the CQ once clear", || cqs(&net) == 1).await;
    assert_eq!(snap(&h).await.tx_wait, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_cq_gives_up_after_the_limit() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = ready_with(dir.path(), &net, gives_up_soon()).await;
    busy(&h, &net, true).await;
    assert_eq!(h.call(AppCommand::SendCq).await.unwrap(), CommandOk::Done);
    match outcome(&mut rx, BroadcastKind::Cq, 5).await {
        BroadcastOutcome::Refused { reason } => {
            assert!(reason.contains("the channel stayed busy for 2 seconds"), "{reason}")
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(snap(&h).await.tx_wait, None);
    busy(&h, &net, false).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(cqs(&net), 0, "a CQ that gave up never goes");
}

#[tokio::test(flavor = "multi_thread")]
async fn send_now_sends_while_busy_and_says_so() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, _rx) = ready(dir.path(), &net).await;
    busy(&h, &net, true).await;
    assert_eq!(h.call(AppCommand::SendCq).await.unwrap(), CommandOk::Done);
    assert_eq!(h.call(AppCommand::SendNow).await.unwrap(), CommandOk::Done);
    eventually(1, "the CQ", || cqs(&net) == 1).await;
    assert_eq!(snap(&h).await.tx_wait, None);
    let lines = activity(&h).await;
    assert!(lines.iter().any(|l| l.contains("a CQ sent with the channel busy")), "{lines:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_sends_nothing_now_or_later() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = ready(dir.path(), &net).await;
    busy(&h, &net, true).await;
    assert_eq!(h.call(AppCommand::SendCq).await.unwrap(), CommandOk::Done);
    assert_eq!(h.call(AppCommand::CancelWait).await.unwrap(), CommandOk::Done);
    assert_eq!(
        outcome(&mut rx, BroadcastKind::Cq, 5).await,
        BroadcastOutcome::Refused { reason: "not sent: cancelled".into() }
    );
    assert_eq!(snap(&h).await.tx_wait, None);
    busy(&h, &net, false).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(cqs(&net), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_send_while_one_waits_is_refused() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, _rx) = ready(dir.path(), &net).await;
    busy(&h, &net, true).await;
    assert_eq!(h.call(AppCommand::SendCq).await.unwrap(), CommandOk::Done);
    let why = conflict(h.call(AppCommand::SendBroadcastMessage { text: "hi".into() }).await);
    assert!(why.contains("a CQ is waiting for a clear channel"), "{why}");
    assert_eq!(snap(&h).await.tx_wait.map(|w| w.what), Some(WaitKind::Cq), "the CQ still waits");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_beacon_now_and_qsy_suggestion_wait_too() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = ready(dir.path(), &net).await;
    let entry = FrequencyEntry {
        name: "40m chat".into(),
        freq_hz: 7_105_000,
        mode: "USB".into(),
        passband_hz: Some(2400),
        purpose: vec!["chat".into()],
        ..FrequencyEntry::default()
    };
    let id = match h.call(AppCommand::SaveFrequency { entry }).await.unwrap() {
        CommandOk::Frequencies { entries } => entries.into_iter().find(|e| e.name == "40m chat").unwrap().id,
        other => panic!("{other:?}"),
    };
    let sends = [
        (AppCommand::SendBroadcastMessage { text: "hi".into() }, WaitKind::Message, BroadcastKind::Message),
        (AppCommand::SendBeaconNow, WaitKind::Beacon, BroadcastKind::Beacon),
        (AppCommand::SuggestQsy { to: "ZS1XYZ".into(), entry_ids: vec![id] }, WaitKind::Qsy, BroadcastKind::Qsy),
    ];
    for (cmd, what, kind) in sends {
        busy(&h, &net, true).await;
        let before = net.broadcast_log().len();
        assert_eq!(h.call(cmd).await.unwrap(), CommandOk::Done, "{what:?}");
        assert_eq!(snap(&h).await.tx_wait.map(|w| w.what), Some(what));
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(net.broadcast_log().len(), before, "{what:?} waits while busy");
        busy(&h, &net, false).await;
        eventually(3, "the broadcast once clear", || net.broadcast_log().len() > before).await;
        // In flight until its outcome: only then can the next one start.
        let _ = outcome(&mut rx, kind, 20).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_message_is_not_reported_later() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = ready(dir.path(), &net).await;
    busy(&h, &net, true).await;
    let first = AppCommand::SendBroadcastMessage { text: "first".into() };
    assert_eq!(h.call(first).await.unwrap(), CommandOk::Done);
    assert_eq!(h.call(AppCommand::CancelWait).await.unwrap(), CommandOk::Done);
    busy(&h, &net, false).await;
    let second = AppCommand::SendBroadcastMessage { text: "second".into() };
    assert_eq!(h.call(second).await.unwrap(), CommandOk::Done);
    assert_eq!(
        outcome(&mut rx, BroadcastKind::Message, 5).await,
        BroadcastOutcome::Refused { reason: "not sent: cancelled".into() }
    );
    assert_eq!(outcome(&mut rx, BroadcastKind::Message, 20).await, BroadcastOutcome::Transmitted);
    let lines = activity(&h).await;
    assert!(lines.iter().any(|l| l == "Message sent: second"), "{lines:?}");
    assert!(!lines.iter().any(|l| l.contains("first")), "{lines:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn send_now_and_cancel_with_nothing_waiting_are_refused() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, _rx) = ready(dir.path(), &net).await;
    for cmd in [AppCommand::SendNow, AppCommand::CancelWait] {
        assert_eq!(conflict(h.call(cmd).await), "nothing is waiting for a clear channel");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_recovery_drops_a_waiting_cq() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = ready(dir.path(), &net).await;
    busy(&h, &net, true).await;
    assert_eq!(h.call(AppCommand::SendCq).await.unwrap(), CommandOk::Done);
    net.kill_client(0);
    until_state(&mut rx, ModemState::Recovering).await;
    assert!(matches!(outcome(&mut rx, BroadcastKind::Cq, 5).await, BroadcastOutcome::Refused { .. }));
    // Recovery from idle waits ~20 s for a teardown frame that never keys.
    wait_for(&mut rx, 60, |e| matches!(e, AppEvent::ModemState { state: ModemState::Listening, .. }).then_some(()))
        .await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(cqs(&net), 0, "the dropped CQ never goes");
    assert_eq!(snap(&h).await.tx_wait, None);
}

// ---- calls ----------------------------------------------------------------

/// CONNECTs this station has sent to `peer`.
fn connects(net: &FakeNet, peer: &str) -> usize {
    net.log().iter().filter(|l| l.starts_with("A> CONNECT") && l.split_whitespace().any(|w| w == peer)).count()
}

fn call() -> AppCommand {
    AppCommand::Call { peer: PEER.into() }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_while_busy_sends_no_connect_until_clear() {
    let net = FakeNet::start().await;
    net.set_unanswered_calls(true);
    let dir = tempfile::tempdir().unwrap();
    let (h, _rx) = ready(dir.path(), &net).await;
    busy(&h, &net, true).await;
    assert_eq!(h.call(call()).await.unwrap(), CommandOk::Done);
    let s = snap(&h).await;
    assert_eq!(s.modem, ModemState::Calling, "a waiting call shows as Calling");
    let w = s.tx_wait.expect("the call waits");
    assert_eq!((w.what, w.peer.as_deref()), (WaitKind::Call, Some(PEER)));
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(connects(&net, PEER), 0, "no CONNECT while busy");
    busy(&h, &net, false).await;
    eventually(2, "the CONNECT once clear", || connects(&net, PEER) == 1).await;
    assert_eq!(h.call(AppCommand::CancelCall).await.unwrap(), CommandOk::Done);
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_and_abort_send_no_connect() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, _rx) = ready(dir.path(), &net).await;
    busy(&h, &net, true).await;
    for stop in [AppCommand::CancelCall, AppCommand::Abort] {
        assert_eq!(h.call(call()).await.unwrap(), CommandOk::Done);
        assert_eq!(h.call(stop).await.unwrap(), CommandOk::Done);
        let s = snap(&h).await;
        assert_eq!((s.modem, s.tx_wait), (ModemState::Listening, None));
    }
    busy(&h, &net, false).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(connects(&net, PEER), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_incoming_link_drops_a_waiting_call() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = ready(dir.path(), &net).await;
    busy(&h, &net, true).await;
    assert_eq!(h.call(call()).await.unwrap(), CommandOk::Done);
    net.raw_connected(0, "CONNECTED ZS9ZZZ ZS6ABC 2300");
    wait_for(&mut rx, 10, |e| match e {
        AppEvent::Activity { entry } if entry.text.contains("call to ZS1XYZ not made: a call came in") => Some(()),
        _ => None,
    })
    .await;
    assert_eq!(snap(&h).await.tx_wait, None);
    busy(&h, &net, false).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(connects(&net, PEER), 0, "the dropped call never goes");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_call_gives_up_and_says_why() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = ready_with(dir.path(), &net, gives_up_soon()).await;
    busy(&h, &net, true).await;
    assert_eq!(h.call(call()).await.unwrap(), CommandOk::Done);
    let reason = wait_for(&mut rx, 10, |e| match e {
        AppEvent::CallFailed { peer, reason } if peer == PEER => Some(reason.clone()),
        _ => None,
    })
    .await;
    assert!(reason.contains("the channel stayed busy for 2 seconds"), "{reason}");
    wait_snap(&h, 5, "back to Listening", |s| s.modem == ModemState::Listening && s.tx_wait.is_none()).await;
    let lines = activity(&h).await;
    assert!(lines.iter().any(|l| l == "call to ZS1XYZ not made: the channel stayed busy for 2 seconds"), "{lines:?}");
    assert_eq!(connects(&net, PEER), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn send_now_places_a_waiting_call() {
    let net = FakeNet::start().await;
    net.set_unanswered_calls(true);
    let dir = tempfile::tempdir().unwrap();
    let (h, _rx) = ready(dir.path(), &net).await;
    busy(&h, &net, true).await;
    assert_eq!(h.call(call()).await.unwrap(), CommandOk::Done);
    assert_eq!(h.call(AppCommand::SendNow).await.unwrap(), CommandOk::Done);
    eventually(1, "the CONNECT", || connects(&net, PEER) == 1).await;
    assert_eq!(snap(&h).await.tx_wait, None);
    assert_eq!(h.call(AppCommand::CancelCall).await.unwrap(), CommandOk::Done);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_while_a_cq_waits_is_refused() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, _rx) = ready(dir.path(), &net).await;
    busy(&h, &net, true).await;
    assert_eq!(h.call(AppCommand::SendCq).await.unwrap(), CommandOk::Done);
    let why = conflict(h.call(call()).await);
    assert!(why.contains("a CQ is waiting for a clear channel"), "{why}");
}

#[tokio::test(flavor = "multi_thread")]
async fn busy_after_the_call_went_out_changes_nothing() {
    let net = FakeNet::start().await;
    net.set_unanswered_calls(true);
    let dir = tempfile::tempdir().unwrap();
    let (h, _rx) = ready(dir.path(), &net).await;
    assert_eq!(h.call(call()).await.unwrap(), CommandOk::Done);
    eventually(1, "the CONNECT, at once", || connects(&net, PEER) == 1).await;
    busy(&h, &net, true).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let s = snap(&h).await;
    assert_eq!((s.modem, s.tx_wait), (ModemState::Calling, None));
    assert_eq!(connects(&net, PEER), 1);
    assert_eq!(h.call(AppCommand::CancelCall).await.unwrap(), CommandOk::Done);
}

// ---- Ignore busy (VarAC's Ignore DCD) -----------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn ignore_busy_sends_what_waits_and_ends_by_itself() {
    let net = FakeNet::start().await;
    net.set_unanswered_calls(true);
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = ready(dir.path(), &net).await; // Ignore busy lasts 2 s here
    busy(&h, &net, true).await;
    assert_eq!(h.call(AppCommand::SendCq).await.unwrap(), CommandOk::Done);
    assert!(snap(&h).await.tx_wait.is_some(), "the CQ waits");
    assert_eq!(h.call(AppCommand::SetIgnoreBusy { on: true }).await.unwrap(), CommandOk::Done);
    assert!(snap(&h).await.ignore_busy_until_utc.is_some());
    eventually(1, "the CQ, busy ignored", || cqs(&net) == 1).await;
    wait_for(&mut rx, 5, |e| matches!(e, AppEvent::IgnoreBusy { until_utc: None }).then_some(())).await;
    assert_eq!(snap(&h).await.ignore_busy_until_utc, None);
    let lines = activity(&h).await;
    assert!(lines.iter().any(|l| l == "busy ignored for 2 seconds"), "{lines:?}");
    assert!(lines.iter().any(|l| l == "busy no longer ignored"), "{lines:?}");
    // Busy counts again: a call waits.
    assert_eq!(h.call(call()).await.unwrap(), CommandOk::Done);
    assert_eq!(snap(&h).await.tx_wait.map(|w| w.what), Some(WaitKind::Call));
    assert_eq!(h.call(AppCommand::CancelCall).await.unwrap(), CommandOk::Done);
}

#[tokio::test(flavor = "multi_thread")]
async fn ignore_busy_is_refused_with_listen_before_transmit_off() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, _rx) = ready(dir.path(), &net).await;
    assert_eq!(h.call(AppCommand::SetBusyDetect { on: false }).await.unwrap(), CommandOk::Done);
    let why = conflict(h.call(AppCommand::SetIgnoreBusy { on: true }).await);
    assert!(why.contains("Listen before transmit is off"), "{why}");
}

#[tokio::test(flavor = "multi_thread")]
async fn ignore_busy_survives_a_recovery_not_a_profile_switch() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let long = WaitTiming { ignore_for: Duration::from_secs(60), ..timing() };
    let (h, mut rx) = ready_with(dir.path(), &net, long).await;
    assert_eq!(h.call(AppCommand::SetIgnoreBusy { on: true }).await.unwrap(), CommandOk::Done);
    net.kill_client(0);
    until_state(&mut rx, ModemState::Recovering).await;
    // Recovery from idle waits ~20 s for a teardown frame that never keys.
    wait_for(&mut rx, 60, |e| matches!(e, AppEvent::ModemState { state: ModemState::Listening, .. }).then_some(()))
        .await;
    assert!(snap(&h).await.ignore_busy_until_utc.is_some(), "a recovery keeps it");
    assert_eq!(h.call(AppCommand::SelectProfile { id: None }).await.unwrap(), CommandOk::Done);
    wait_snap(&h, 5, "Ignore busy ended by the switch", |s| s.ignore_busy_until_utc.is_none()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn switching_the_detector_off_sends_what_waits() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, _rx) = ready(dir.path(), &net).await;
    busy(&h, &net, true).await;
    assert_eq!(h.call(AppCommand::SendCq).await.unwrap(), CommandOk::Done);
    assert_eq!(h.call(AppCommand::SetBusyDetect { on: false }).await.unwrap(), CommandOk::Done);
    eventually(1, "the CQ, nothing to wait for", || cqs(&net) == 1).await;
    assert_eq!(snap(&h).await.beacon.channel, ChannelState::Off);
}
