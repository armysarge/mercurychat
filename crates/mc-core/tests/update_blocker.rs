//! Whether the station is idle enough to install an update (U1, 9 Dec 2026):
//! the shell asks before installing, on "Install now" or at quit. A link, a
//! send waiting for the channel, Tune, a transmission or a beacon due within
//! five minutes each say why not; an idle station says nothing. Through the
//! service against the fake Mercury pair, side A being the app's station.
#![cfg(feature = "sim")]

use mc_core::app::{
    spawn_app, AppCommand, AppEvent, AppHandle, AppOptions, ChannelState, CommandOk, EventEnvelope, ModemState,
    WaitTiming,
};
use mc_core::profile::{ModemTarget, StationProfile};
use mc_storage::Store;
use mercury_adapter::fake::FakeNet;
use std::path::Path;
use std::time::Duration;
use tokio::sync::broadcast::Receiver;
use tokio::time::Instant;

fn profile(net: &FakeNet) -> StationProfile {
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

async fn state(rx: &mut Receiver<EventEnvelope>, want: ModemState) {
    let deadline = Instant::now() + Duration::from_secs(300);
    loop {
        let ev = tokio::time::timeout_at(deadline, rx.recv()).await.expect("a modem state").unwrap();
        if let AppEvent::ModemState { state, detail } = ev.event {
            if state == want {
                return;
            }
            assert_ne!(state, ModemState::Faulted, "faulted: {detail:?}");
        }
    }
}

/// An app on side A of `net`, Listening; a send goes at once while clear.
async fn ready(root: &Path, net: &FakeNet) -> (AppHandle, Receiver<EventEnvelope>) {
    let opts = AppOptions {
        sim_root: Some(root.to_path_buf()),
        stations_root: Some(root.join("stations")),
        wait_timing: Some(WaitTiming { settle: Duration::ZERO, ..WaitTiming::default() }),
        ..AppOptions::default()
    };
    let h = spawn_app(Store::open_in_memory().unwrap(), opts);
    let id = match h.call(AppCommand::SaveProfile { profile: profile(net) }).await.unwrap() {
        CommandOk::Profile(p) => p.id,
        other => panic!("{other:?}"),
    };
    let mut rx = h.subscribe();
    h.call(AppCommand::SelectProfile { id: Some(id) }).await.unwrap();
    state(&mut rx, ModemState::Listening).await;
    (h, rx)
}

async fn blocker(h: &AppHandle) -> Option<String> {
    match h.call(AppCommand::UpdateBlocker).await.unwrap() {
        CommandOk::UpdateBlocker { reason } => reason,
        other => panic!("{other:?}"),
    }
}

/// Let the actor and the fake modem's sockets catch up, without moving the clock.
async fn settle() {
    for _ in 0..40 {
        tokio::task::yield_now().await;
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Move the paused clock by `by`, in steps, letting the real I/O settle.
async fn advance(by: Duration) {
    let step = Duration::from_secs(30);
    let mut left = by;
    while !left.is_zero() {
        let d = left.min(step);
        tokio::time::advance(d).await;
        settle().await;
        left -= d;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn idle_station_may_update() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, _rx) = ready(dir.path(), &net).await;
    assert_eq!(blocker(&h).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_station_may_update() {
    // Before any profile is chosen there is no radio to disturb.
    let dir = tempfile::tempdir().unwrap();
    let h = spawn_app(
        Store::open_in_memory().unwrap(),
        AppOptions {
            sim_root: Some(dir.path().to_path_buf()),
            stations_root: Some(dir.path().join("stations")),
            ..AppOptions::default()
        },
    );
    assert_eq!(blocker(&h).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_blocks() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = ready(dir.path(), &net).await;
    h.call(AppCommand::Call { peer: "ZS1XYZ".into() }).await.unwrap();
    state(&mut rx, ModemState::Calling).await;
    assert_eq!(blocker(&h).await.as_deref(), Some("updates.blocked.link"));
}

#[tokio::test(flavor = "multi_thread")]
async fn waiting_send_blocks() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, _rx) = ready(dir.path(), &net).await;
    net.send_control(0, "BUSY ON");
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let s = match h.call(AppCommand::Snapshot).await.unwrap() {
            CommandOk::Snapshot(s) => s,
            other => panic!("{other:?}"),
        };
        if matches!(s.beacon.channel, ChannelState::Busy { .. }) {
            break;
        }
        assert!(Instant::now() < end, "Mercury's BUSY ON never arrived");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(h.call(AppCommand::SendCq).await.unwrap(), CommandOk::Done);
    assert_eq!(blocker(&h).await.as_deref(), Some("updates.blocked.waiting"));
}

#[tokio::test(flavor = "current_thread")]
async fn beacon_far_off_does_not_block() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, _rx) = ready(dir.path(), &net).await;
    tokio::time::pause();
    assert_eq!(h.call(AppCommand::SetBeacon { on: true }).await.unwrap(), CommandOk::Done);
    // The first beacon is one jittered interval (about 30 minutes) away.
    assert_eq!(blocker(&h).await, None);
}

#[tokio::test(flavor = "current_thread")]
async fn beacon_due_soon_blocks() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, _rx) = ready(dir.path(), &net).await;
    tokio::time::pause();
    assert_eq!(h.call(AppCommand::SetBeacon { on: true }).await.unwrap(), CommandOk::Done);
    // Due 29.9 to 34.6 minutes after arming: 29.9 minutes on, it is due within 5.
    advance(Duration::from_secs(29 * 60 + 54)).await;
    assert_eq!(blocker(&h).await.as_deref(), Some("updates.blocked.beaconSoon"));
}

async fn hold(h: &AppHandle, on: bool) -> Option<String> {
    match h.call(AppCommand::HoldForUpdate { on }).await.unwrap() {
        CommandOk::UpdateBlocker { reason } => reason,
        other => panic!("{other:?}"),
    }
}

fn refusal(e: &mc_core::app::AppError) -> &str {
    match e {
        mc_core::app::AppError::Refused { reason, .. } => reason,
        other => panic!("{other:?}"),
    }
}

/// Audit L30: the check and the hold are one step, so no call starts between
/// "idle" and the installer; released, the station transmits again.
#[tokio::test(flavor = "multi_thread")]
async fn held_for_an_update_nothing_new_transmits_until_released() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = ready(dir.path(), &net).await;
    assert_eq!(hold(&h, true).await, None);
    let e = h.call(AppCommand::Call { peer: "ZS1XYZ".into() }).await.unwrap_err();
    assert_eq!(refusal(&e), "updates.installing");
    let e = h.call(AppCommand::SendCq).await.unwrap_err();
    assert_eq!(refusal(&e), "updates.installing");
    assert_eq!(hold(&h, false).await, None);
    h.call(AppCommand::Call { peer: "ZS1XYZ".into() }).await.unwrap();
    state(&mut rx, ModemState::Calling).await;
}

/// A busy station is not held: it answers why, and calls still go.
#[tokio::test(flavor = "multi_thread")]
async fn a_busy_station_is_not_held() {
    let net = FakeNet::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rx) = ready(dir.path(), &net).await;
    h.call(AppCommand::Call { peer: "ZS1XYZ".into() }).await.unwrap();
    state(&mut rx, ModemState::Calling).await;
    assert_eq!(hold(&h, true).await.as_deref(), Some("updates.blocked.link"));
    h.call(AppCommand::CancelCall).await.unwrap();
    state(&mut rx, ModemState::Listening).await;
    h.call(AppCommand::Call { peer: "ZS1XYZ".into() }).await.unwrap();
}
