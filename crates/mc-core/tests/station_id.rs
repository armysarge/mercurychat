//! The station ID (station-id design, 8 Dec 2026): after every link each
//! station broadcasts `DE <CALL>`, the one that ended the link at once and
//! the other a little later. Two apps over the fake Mercury pair.
#![cfg(feature = "sim")]

mod common;

use mc_core::app::{
    spawn_app, ActivityEntry, AppCommand, AppEvent, AppHandle, AppOptions, AppSnapshot, BroadcastKind,
    BroadcastOutcome, ChannelState, CommandOk, HeardSource, HeardStation, IdTiming, ModemState, WaitTiming,
};
use mc_core::profile::{ModemTarget, StationProfile};
use mc_storage::Store;
use mercury_adapter::fake::FakeNet;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::Instant;

const A: &str = "ZS6ABC";
const B: &str = "ZS1XYZ";
/// Two apps' clocks read a few milliseconds apart: what a test allows
/// between "1 s later" and 1 s.
const JITTER: Duration = Duration::from_millis(100);

fn timing(other_after_ms: u64, gives_up_secs: u64) -> IdTiming {
    IdTiming { other_after: Duration::from_millis(other_after_ms), gives_up: Duration::from_secs(gives_up_secs) }
}

/// 1 s for the other station, 20 s to give up, unless a test says otherwise.
fn usual() -> IdTiming {
    timing(1_000, 20)
}

/// Every event one app published, with when the test saw it.
#[derive(Clone, Default)]
struct Seen(Arc<Mutex<Vec<(Instant, AppEvent)>>>);

struct Station {
    h: AppHandle,
    seen: Seen,
}

impl Station {
    async fn snap(&self) -> AppSnapshot {
        match self.h.call(AppCommand::Snapshot).await.unwrap() {
            CommandOk::Snapshot(s) => s,
            other => panic!("{other:?}"),
        }
    }

    async fn wait(&self, secs: u64, what: &str, pred: impl Fn(&AppSnapshot) -> bool) -> AppSnapshot {
        let end = Instant::now() + common::secs(secs);
        loop {
            let s = self.snap().await;
            if pred(&s) {
                return s;
            }
            assert!(Instant::now() < end, "timed out waiting for {what}: modem {:?}", s.modem);
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    /// When the first event since `since` matching `pred` was seen, waiting
    /// up to `secs` for it.
    async fn seen(&self, since: Instant, secs: u64, what: &str, pred: impl Fn(&AppEvent) -> bool) -> Instant {
        let end = Instant::now() + common::secs(secs);
        loop {
            if let Some(at) = self.first(since, &pred) {
                return at;
            }
            assert!(Instant::now() < end, "timed out waiting for {what}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    fn first(&self, since: Instant, pred: impl Fn(&AppEvent) -> bool) -> Option<Instant> {
        self.seen.0.lock().unwrap().iter().find(|(at, e)| *at >= since && pred(e)).map(|(at, _)| *at)
    }

    fn count(&self, pred: impl Fn(&AppEvent) -> bool) -> usize {
        self.seen.0.lock().unwrap().iter().filter(|(_, e)| pred(e)).count()
    }

    async fn activity(&self) -> Vec<ActivityEntry> {
        match self.h.call(AppCommand::Activity).await.unwrap() {
            CommandOk::Activity { entries } => entries,
            other => panic!("{other:?}"),
        }
    }

    async fn heard(&self) -> Vec<HeardStation> {
        match self.h.call(AppCommand::Heard).await.unwrap() {
            CommandOk::Heard { stations } => stations,
            other => panic!("{other:?}"),
        }
    }

    /// Mercury says `BUSY ON` or `BUSY OFF` to station `side`; back once
    /// the app has seen it.
    async fn busy(&self, net: &FakeNet, side: usize, on: bool) {
        net.send_control(side, if on { "BUSY ON" } else { "BUSY OFF" });
        self.wait(5, "the BUSY line", |s| matches!(s.beacon.channel, ChannelState::Busy { .. }) == on).await;
    }
}

/// Station `call` on side `i` of `net`, attached and listening, with a
/// broadcast port.
async fn station(root: &Path, net: &FakeNet, i: usize, call: &str, id: IdTiming) -> Station {
    let (base, bcast) = if i == 0 { (net.a_base, net.a_bcast) } else { (net.b_base, net.b_bcast) };
    let mut p = StationProfile::new_existing(call);
    p.modem = ModemTarget::Existing {
        host: "127.0.0.1".into(),
        control_port: base,
        data_port: base + 1,
        broadcast_port: Some(bcast),
        telemetry_url: None,
    };
    let opts = AppOptions {
        sim_root: Some(root.join(call)),
        stations_root: Some(root.join(call).join("stations")),
        // Waiting for a clear channel is tests/wait.rs's subject.
        wait_timing: Some(WaitTiming { settle: Duration::ZERO, ..WaitTiming::default() }),
        id_timing: Some(id),
        ..AppOptions::default()
    };
    let h = spawn_app(Store::open_in_memory().unwrap(), opts);
    let profile = match h.call(AppCommand::SaveProfile { profile: p }).await.unwrap() {
        CommandOk::Profile(p) => p.id,
        other => panic!("{other:?}"),
    };
    let seen = Seen::default();
    let mut rx = h.subscribe();
    let log = seen.clone();
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(e) => log.0.lock().unwrap().push((Instant::now(), e.event)),
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            }
        }
    });
    let start = Instant::now();
    h.call(AppCommand::SelectProfile { id: Some(profile) }).await.unwrap();
    let s = Station { h, seen };
    s.seen(start, 15, "listening", |e| matches!(e, AppEvent::ModemState { state: ModemState::Listening, .. })).await;
    s
}

async fn two(root: &Path, a: IdTiming, b: IdTiming) -> (Arc<FakeNet>, Station, Station) {
    let net = FakeNet::start().await;
    let sa = station(root, &net, 0, A, a).await;
    let sb = station(root, &net, 1, B, b).await;
    (net, sa, sb)
}

/// A calls B; both see the session.
async fn connect(a: &Station, b: &Station) {
    a.h.call(AppCommand::Call { peer: B.into() }).await.unwrap();
    a.wait(15, "A's session", |s| s.session.is_some()).await;
    b.wait(15, "B's session", |s| s.session.is_some()).await;
}

fn is_modem(e: &AppEvent, want: ModemState) -> bool {
    matches!(e, AppEvent::ModemState { state, .. } if *state == want)
}

fn is_id(e: &AppEvent, want: &BroadcastOutcome) -> bool {
    matches!(e, AppEvent::Broadcast { kind: BroadcastKind::Id, outcome } if outcome == want)
}

fn id_refused(e: &AppEvent) -> bool {
    matches!(e, AppEvent::Broadcast { kind: BroadcastKind::Id, outcome: BroadcastOutcome::Refused { .. } })
}

/// The station IDs on the air, in order: (side, text).
fn ids_on_air(net: &FakeNet) -> Vec<(usize, String)> {
    net.broadcast_log()
        .into_iter()
        .filter(|(_, p)| p.starts_with(b"DE "))
        .map(|(side, p)| (side, String::from_utf8_lossy(&p).into_owned()))
        .collect()
}

fn id_of(side: usize, call: &str) -> (usize, String) {
    (side, format!("DE {call}"))
}

/// A hangs up; the IDs that follow are on the air, A's then B's, one each,
/// and B's comes about `other_after` after A's.
#[tokio::test(flavor = "multi_thread")]
async fn the_station_that_hangs_up_identifies_first() {
    let dir = tempfile::tempdir().unwrap();
    let (net, a, b) = two(dir.path(), usual(), usual()).await;
    connect(&a, &b).await;
    let t0 = Instant::now();
    a.h.call(AppCommand::Disconnect).await.unwrap();
    let at_a = a.seen(t0, 15, "A's ID", |e| is_id(e, &BroadcastOutcome::Submitted)).await;
    let at_b = b.seen(t0, 15, "B's ID", |e| is_id(e, &BroadcastOutcome::Submitted)).await;
    assert!(at_b >= at_a + Duration::from_secs(1) - JITTER, "B's ID came {:?} after A's", at_b - at_a);
    b.seen(t0, 15, "B's ID on the air", |e| is_id(e, &BroadcastOutcome::Transmitted)).await;
    tokio::time::sleep(Duration::from_secs(2)).await; // nothing more follows
    assert_eq!(ids_on_air(&net), [id_of(0, A), id_of(1, B)]);
}

/// Each station's ID updates the other's Heard list.
#[tokio::test(flavor = "multi_thread")]
async fn each_station_hears_the_others_id() {
    let dir = tempfile::tempdir().unwrap();
    let (_net, a, b) = two(dir.path(), usual(), usual()).await;
    connect(&a, &b).await;
    a.h.call(AppCommand::Disconnect).await.unwrap();
    let end = Instant::now() + common::secs(15);
    loop {
        let (ha, hb) = (a.heard().await, b.heard().await);
        let source =
            |list: &[HeardStation], call: &str| list.iter().find(|s| s.callsign == call).and_then(|s| s.source);
        if source(&hb, A) == Some(HeardSource::Id) && source(&ha, B) == Some(HeardSource::Id) {
            break;
        }
        assert!(Instant::now() < end, "A heard {ha:?}\nB heard {hb:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// A link Mercury dropped was ended by neither station: both identify,
/// each `other_after` after its own link end.
#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_link_identifies_both() {
    let dir = tempfile::tempdir().unwrap();
    let (net, a, b) = two(dir.path(), usual(), usual()).await;
    connect(&a, &b).await;
    let t0 = Instant::now();
    net.drop_link();
    for (s, side, call) in [(&a, 0, A), (&b, 1, B)] {
        let end = s.seen(t0, 15, "the link's end", |e| is_modem(e, ModemState::Listening)).await;
        let id = s.seen(t0, 15, "the ID", |e| is_id(e, &BroadcastOutcome::Submitted)).await;
        assert!(id >= end + Duration::from_secs(1) - JITTER, "{call}'s ID came {:?} after its link end", id - end);
        s.seen(t0, 15, "the ID on the air", |e| is_id(e, &BroadcastOutcome::Transmitted)).await;
        assert_eq!(ids_on_air(&net).iter().filter(|i| **i == id_of(side, call)).count(), 1);
    }
}

/// A call that never linked owes no ID.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_that_never_connects_sends_no_id() {
    let dir = tempfile::tempdir().unwrap();
    let (net, a, _b) = two(dir.path(), usual(), usual()).await;
    net.set_unanswered_calls(true); // nobody answers, and Mercury keeps trying
    let t0 = Instant::now();
    a.h.call(AppCommand::Call { peer: B.into() }).await.unwrap();
    a.seen(t0, 5, "calling", |e| is_modem(e, ModemState::Calling)).await;
    assert_eq!(a.h.call(AppCommand::CancelCall).await.unwrap(), CommandOk::Done);
    a.wait(10, "A listening", |s| s.modem == ModemState::Listening).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(ids_on_air(&net), []);
    assert_eq!(a.count(|e| matches!(e, AppEvent::Broadcast { kind: BroadcastKind::Id, .. })), 0);
}

/// Two links in a row, well under a minute apart: the ID has no send gap.
#[tokio::test(flavor = "multi_thread")]
async fn ids_have_no_gap() {
    let dir = tempfile::tempdir().unwrap();
    let (net, a, b) = two(dir.path(), usual(), usual()).await;
    for _ in 0..2 {
        connect(&a, &b).await;
        let t0 = Instant::now();
        a.h.call(AppCommand::Disconnect).await.unwrap();
        a.seen(t0, 15, "A's ID on the air", |e| is_id(e, &BroadcastOutcome::Transmitted)).await;
        b.seen(t0, 15, "B's ID on the air", |e| is_id(e, &BroadcastOutcome::Transmitted)).await;
    }
    assert_eq!(ids_on_air(&net), [id_of(0, A), id_of(1, B), id_of(0, A), id_of(1, B)]);
    assert_eq!(a.count(id_refused) + b.count(id_refused), 0);
}

/// The ID still owed for a link is dropped when the next link comes up: that
/// link's end identifies, once.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_link_drops_the_pending_id() {
    let dir = tempfile::tempdir().unwrap();
    let (net, a, b) = two(dir.path(), usual(), timing(5_000, 20)).await;
    connect(&a, &b).await;
    let t0 = Instant::now();
    a.h.call(AppCommand::Disconnect).await.unwrap();
    a.seen(t0, 15, "A's ID on the air", |e| is_id(e, &BroadcastOutcome::Transmitted)).await;
    b.wait(10, "B listening", |s| s.modem == ModemState::Listening).await;
    connect(&a, &b).await; // well within B's 5 s
    let lines = b.activity().await;
    assert!(
        lines.iter().any(|l| l.text == "station ID dropped: a new link came up, and its end will identify"),
        "{lines:?}"
    );
    let t1 = Instant::now();
    a.h.call(AppCommand::Disconnect).await.unwrap();
    b.seen(t1, 15, "B's ID on the air", |e| is_id(e, &BroadcastOutcome::Transmitted)).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(ids_on_air(&net), [id_of(0, A), id_of(0, A), id_of(1, B)]);
}

/// A CQ sent as the link ends: the ID comes due while the CQ waits for a
/// clear channel, waits its turn, and follows the CQ. Neither is refused.
#[tokio::test(flavor = "multi_thread")]
async fn a_cq_right_after_the_link_lets_the_id_follow() {
    let dir = tempfile::tempdir().unwrap();
    let (net, a, b) = two(dir.path(), usual(), timing(3_000, 20)).await;
    connect(&a, &b).await;
    let t0 = Instant::now();
    a.h.call(AppCommand::Disconnect).await.unwrap();
    let end = b.seen(t0, 15, "B's link end", |e| is_modem(e, ModemState::Listening)).await;
    b.busy(&net, 1, true).await;
    assert_eq!(b.h.call(AppCommand::SendCq).await.unwrap(), CommandOk::Done);
    b.wait(5, "the CQ waiting", |s| s.tx_wait.is_some()).await;
    // The ID's turn comes and goes while the CQ waits.
    tokio::time::sleep_until(end + Duration::from_secs(4)).await;
    assert!(!ids_on_air(&net).contains(&id_of(1, B)), "the ID went ahead of the CQ");
    b.busy(&net, 1, false).await;
    let cq = b
        .seen(t0, 15, "the CQ on the air", |e| {
            matches!(e, AppEvent::Broadcast { kind: BroadcastKind::Cq, outcome: BroadcastOutcome::Transmitted })
        })
        .await;
    let id = b.seen(t0, 15, "B's ID", |e| is_id(e, &BroadcastOutcome::Submitted)).await;
    assert!(id >= cq, "the ID went before the CQ's outcome was in");
    b.seen(t0, 15, "B's ID on the air", |e| is_id(e, &BroadcastOutcome::Transmitted)).await;
    let refused = |e: &AppEvent| matches!(e, AppEvent::Broadcast { outcome: BroadcastOutcome::Refused { .. }, .. });
    assert_eq!(b.count(refused), 0);
    assert_eq!(ids_on_air(&net).iter().filter(|i| **i == id_of(1, B)).count(), 1);
}

/// B's Mercury drops its control connection as the link ends: the ID waits
/// out the recovery and goes once B listens again, once.
#[tokio::test(flavor = "multi_thread")]
async fn the_id_waits_out_a_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let (net, a, b) = two(dir.path(), usual(), timing(1_000, 90)).await;
    connect(&a, &b).await;
    let t0 = Instant::now();
    net.drop_link();
    net.kill_client(1); // Mercury closes B's sockets as the link ends
    let down = b.seen(t0, 10, "B recovering", |e| is_modem(e, ModemState::Recovering)).await;
    let back = b.seen(down, 60, "B listening again", |e| is_modem(e, ModemState::Listening)).await;
    let id = b.seen(t0, 90, "B's ID", |e| is_id(e, &BroadcastOutcome::Submitted)).await;
    assert!(id >= back, "the ID went before B was listening again");
    b.seen(t0, 15, "B's ID on the air", |e| is_id(e, &BroadcastOutcome::Transmitted)).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(ids_on_air(&net).iter().filter(|i| **i == id_of(1, B)).count(), 1);
    assert_eq!(b.count(id_refused), 0);
}

/// An ID the modem was not free to send in time is given up, with a line
/// that says so, and never goes.
#[tokio::test(flavor = "multi_thread")]
async fn a_pending_id_gives_up_with_a_line() {
    let dir = tempfile::tempdir().unwrap();
    let (net, a, b) = two(dir.path(), usual(), timing(5_000, 1)).await;
    connect(&a, &b).await;
    let t0 = Instant::now();
    a.h.call(AppCommand::Disconnect).await.unwrap();
    let gave_up = b.seen(t0, 10, "B's ID given up", id_refused).await;
    assert!(gave_up < t0 + Duration::from_secs(4), "it gave up {:?} after the hang-up", gave_up - t0);
    let reason = "not sent: the modem was not free to send it within 1 second";
    let expected =
        AppEvent::Broadcast { kind: BroadcastKind::Id, outcome: BroadcastOutcome::Refused { reason: reason.into() } };
    assert_eq!(b.count(|e| *e == expected), 1);
    let lines = b.activity().await;
    assert!(lines.iter().any(|l| l.text == format!("station ID {reason}")), "{lines:?}");
    tokio::time::sleep_until(t0 + Duration::from_secs(7)).await;
    assert!(!ids_on_air(&net).contains(&id_of(1, B)));
}

/// A station change forgets the ID owed, and says so.
#[tokio::test(flavor = "multi_thread")]
async fn a_station_change_drops_the_pending_id_with_a_line() {
    let dir = tempfile::tempdir().unwrap();
    let (net, a, b) = two(dir.path(), usual(), timing(30_000, 60)).await;
    connect(&a, &b).await;
    a.h.call(AppCommand::Disconnect).await.unwrap();
    b.wait(10, "B listening", |s| s.modem == ModemState::Listening).await;
    b.h.call(AppCommand::SelectProfile { id: None }).await.unwrap();
    b.wait(10, "B detached", |s| s.modem == ModemState::Unavailable).await;
    let lines = b.activity().await;
    assert!(lines.iter().any(|l| l.text == "station ID dropped: the station changed"), "{lines:?}");
    assert!(!ids_on_air(&net).contains(&id_of(1, B)));
}

/// The snapshot holds when the link that is up came up, for the 9-minute
/// notice; a `StationId` event announces each change.
#[tokio::test(flavor = "multi_thread")]
async fn the_snapshot_holds_the_link_start() {
    let dir = tempfile::tempdir().unwrap();
    let (_net, a, b) = two(dir.path(), usual(), usual()).await;
    assert_eq!(a.snap().await.station_id.link_since_utc, None);
    let t0 = Instant::now();
    connect(&a, &b).await;
    for s in [&a, &b] {
        let since = s.snap().await.station_id.link_since_utc.expect("the link's start");
        let at = chrono::DateTime::parse_from_rfc3339(&since).unwrap().with_timezone(&chrono::Utc);
        assert!((chrono::Utc::now() - at).num_seconds().abs() < 15, "{since}");
        s.seen(
            t0,
            5,
            "the link's start announced",
            |e| matches!(e, AppEvent::StationId { view } if view.link_since_utc.is_some()),
        )
        .await;
    }
    let t1 = Instant::now();
    a.h.call(AppCommand::Disconnect).await.unwrap();
    for s in [&a, &b] {
        s.wait(10, "no link", |s| s.station_id.link_since_utc.is_none()).await;
        s.seen(
            t1,
            5,
            "the link's end announced",
            |e| matches!(e, AppEvent::StationId { view } if view.link_since_utc.is_none()),
        )
        .await;
    }
}
