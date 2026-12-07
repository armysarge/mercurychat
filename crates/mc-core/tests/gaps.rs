//! Gaps between broadcasts (send gaps, 7 Dec 2026): one CQ, broadcast
//! message and QSY suggestion a minute, each kind on its own clock, and no
//! two beacons closer than the beacon interval. The core refuses inside a gap
//! and publishes each gap's end. Through the service against the fake Mercury
//! pair, side A being the app's station.
#![cfg(feature = "sim")]

mod common;

use mc_core::app::{
    spawn_app, AppCommand, AppError, AppEvent, AppHandle, AppOptions, AppSnapshot, BroadcastKind, BroadcastOutcome,
    ChannelState, CommandOk, EventEnvelope, GapTiming, ModemState, WaitTiming,
};
use mc_core::profile::{ModemTarget, StationProfile};
use mc_storage::Store;
use mercury_adapter::fake::FakeNet;
use std::path::Path;
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::broadcast::Receiver;
use tokio::time::Instant;

/// Short waits for the channel, so the tests run in real time.
fn timing() -> WaitTiming {
    WaitTiming {
        settle: Duration::from_millis(300),
        beacon_clear: Duration::from_secs(60),
        limit: Duration::from_secs(20),
        ignore_for: Duration::from_secs(2),
    }
}

fn existing(net: &FakeNet) -> StationProfile {
    let mut p = StationProfile::new_existing("ZS6ABC");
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

/// An app on side A of `net` with these gaps, Listening, the channel clear
/// long enough that a send goes at once.
async fn ready(root: &Path, net: &FakeNet, gaps: GapTiming) -> (AppHandle, Receiver<EventEnvelope>) {
    let opts = AppOptions {
        sim_root: Some(root.to_path_buf()),
        stations_root: Some(root.join("stations")),
        wait_timing: Some(timing()),
        gap_timing: Some(gaps),
        ..AppOptions::default()
    };
    let h = spawn_app(Store::open_in_memory().unwrap(), opts);
    let id = match h.call(AppCommand::SaveProfile { profile: existing(net) }).await.unwrap() {
        CommandOk::Profile(p) => p.id,
        other => panic!("{other:?}"),
    };
    let mut rx = h.subscribe();
    h.call(AppCommand::SelectProfile { id: Some(id) }).await.unwrap();
    wait_for(&mut rx, 15, |e| matches!(e, AppEvent::ModemState { state: ModemState::Listening, .. }).then_some(()))
        .await;
    tokio::time::sleep(timing().settle + Duration::from_millis(100)).await;
    (h, rx)
}

async fn snap(h: &AppHandle) -> AppSnapshot {
    match h.call(AppCommand::Snapshot).await.unwrap() {
        CommandOk::Snapshot(s) => s,
        other => panic!("{other:?}"),
    }
}

/// Mercury says `BUSY ON` (true) or `BUSY OFF`; back once the app has seen it.
async fn busy(h: &AppHandle, net: &FakeNet, on: bool) {
    net.send_control(0, if on { "BUSY ON" } else { "BUSY OFF" });
    let end = Instant::now() + common::secs(5);
    while matches!(snap(h).await.beacon.channel, ChannelState::Busy { .. }) != on {
        assert!(Instant::now() < end, "the BUSY line was not seen");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// CQs this station has sent.
fn cqs(net: &FakeNet) -> usize {
    net.log().iter().filter(|l| l.starts_with("A> CQFRAME")).count()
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

/// Seconds from now to the UTC text `utc`.
fn ahead(utc: &str) -> f64 {
    let t = chrono::DateTime::parse_from_rfc3339(utc).unwrap().with_timezone(&chrono::Utc);
    (t - chrono::Utc::now()).num_milliseconds() as f64 / 1000.0
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_cq_inside_its_gap_is_refused_and_goes_after() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let gaps = GapTiming { broadcast: Duration::from_secs(3), beacon: None };
    let (h, mut rx) = ready(dir.path(), &net, gaps).await;
    assert_eq!(h.call(AppCommand::SendCq).await.unwrap(), CommandOk::Done);
    assert_eq!(outcome(&mut rx, BroadcastKind::Cq, 15).await, BroadcastOutcome::Transmitted);
    let why = conflict(h.call(AppCommand::SendCq).await);
    assert!(why.starts_with("not sent: one CQ every 3 seconds; the next can go in 0:0"), "{why}");
    assert_eq!(outcome(&mut rx, BroadcastKind::Cq, 5).await, BroadcastOutcome::Refused { reason: why });
    assert_eq!(cqs(&net), 1);
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(h.call(AppCommand::SendCq).await.unwrap(), CommandOk::Done, "after the gap");
    assert_eq!(outcome(&mut rx, BroadcastKind::Cq, 15).await, BroadcastOutcome::Transmitted);
    assert_eq!(cqs(&net), 2);
}

/// Review Focus 4: only what the modem took starts a gap.
#[tokio::test(flavor = "multi_thread")]
async fn a_cq_cancelled_while_it_waits_starts_no_gap() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = ready(dir.path(), &net, GapTiming::default()).await;
    busy(&h, &net, true).await;
    assert_eq!(h.call(AppCommand::SendCq).await.unwrap(), CommandOk::Done);
    assert_eq!(h.call(AppCommand::CancelWait).await.unwrap(), CommandOk::Done);
    assert_eq!(
        outcome(&mut rx, BroadcastKind::Cq, 5).await,
        BroadcastOutcome::Refused { reason: "not sent: cancelled".into() }
    );
    busy(&h, &net, false).await;
    tokio::time::sleep(timing().settle + Duration::from_millis(100)).await;
    assert_eq!(h.call(AppCommand::SendCq).await.unwrap(), CommandOk::Done);
    assert_eq!(outcome(&mut rx, BroadcastKind::Cq, 15).await, BroadcastOutcome::Transmitted);
    assert_eq!(cqs(&net), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cq_does_not_hold_a_message_back() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = ready(dir.path(), &net, GapTiming::default()).await;
    assert_eq!(h.call(AppCommand::SendCq).await.unwrap(), CommandOk::Done);
    assert_eq!(outcome(&mut rx, BroadcastKind::Cq, 15).await, BroadcastOutcome::Transmitted);
    let message = AppCommand::SendBroadcastMessage { text: "hi".into() };
    assert_eq!(h.call(message).await.unwrap(), CommandOk::Done, "its own gap, not the CQ's");
    assert_eq!(outcome(&mut rx, BroadcastKind::Message, 20).await, BroadcastOutcome::Transmitted);
}

/// Review Focus 3: with beacons off, Beacon now still keeps to the interval.
#[tokio::test(flavor = "multi_thread")]
async fn beacon_now_twice_is_refused_with_the_interval() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = ready(dir.path(), &net, GapTiming::default()).await;
    assert!(!snap(&h).await.beacon.active, "beacons are off");
    assert_eq!(h.call(AppCommand::SendBeaconNow).await.unwrap(), CommandOk::Done);
    assert_eq!(outcome(&mut rx, BroadcastKind::Beacon, 20).await, BroadcastOutcome::Transmitted);
    let why = conflict(h.call(AppCommand::SendBeaconNow).await);
    assert!(why.starts_with("not sent: one beacon every 30 minutes; the next can go in "), "{why}");
    let end = ahead(snap(&h).await.broadcast_gaps.beacon.as_deref().expect("the beacon's gap"));
    assert!((1780.0..=1801.0).contains(&end), "the gap ends 30 minutes after the beacon: {end} s");
    assert_eq!(net.broadcast_log().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_gaps_are_published() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = ready(dir.path(), &net, GapTiming::default()).await;
    assert_eq!(snap(&h).await.broadcast_gaps.cq, None, "no CQ yet");
    assert_eq!(h.call(AppCommand::SendCq).await.unwrap(), CommandOk::Done);
    let gaps = wait_for(&mut rx, 15, |e| match e {
        AppEvent::BroadcastGaps { gaps } if gaps.cq.is_some() => Some(gaps.clone()),
        _ => None,
    })
    .await;
    let end = ahead(gaps.cq.as_deref().unwrap());
    assert!((55.0..=61.0).contains(&end), "a minute after the CQ: {end} s");
    assert_eq!(*snap(&h).await.broadcast_gaps, gaps, "the snapshot agrees");
}

/// Review Focus 2: a new interval moves the beacon's countdown at once.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_interval_moves_the_beacon_gap() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = ready(dir.path(), &net, GapTiming::default()).await;
    assert_eq!(h.call(AppCommand::SendBeaconNow).await.unwrap(), CommandOk::Done);
    assert_eq!(outcome(&mut rx, BroadcastKind::Beacon, 20).await, BroadcastOutcome::Transmitted);
    assert_eq!(h.call(AppCommand::SetBeaconInterval { minutes: 15 }).await.unwrap(), CommandOk::Done);
    let end = wait_for(&mut rx, 5, |e| match e {
        AppEvent::BroadcastGaps { gaps } => gaps.beacon.as_deref().map(ahead).filter(|s| *s < 1000.0),
        _ => None,
    })
    .await;
    assert!((880.0..=901.0).contains(&end), "15 minutes after the beacon: {end} s");
}
