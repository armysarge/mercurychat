//! The least time between two broadcasts of a kind (send gaps, 7 Dec 2026:
//! "users should not be able to manually spam cq, beacon, etc. especially
//! beacon"): one CQ, broadcast message and QSY suggestion a minute, each kind
//! on its own clock, and no two beacons closer than the beacon interval,
//! whatever sends them.
//!
//! A gap starts when the modem takes the broadcast (its `Submitted`
//! outcome), the moment before it goes on air: a refused, cancelled or never
//! submitted one starts none, and a missed on-air report cannot lift the
//! limit. Only one the modem provably never keyed (a silent broadcast port)
//! gives its gap back. [`SendGaps`] is pure and told the time; the actor
//! refuses inside a gap and publishes each gap's end for the UI's countdowns.

use super::broadcast::BroadcastKind;
use super::channel::{span, utc_text};
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::time::Duration;
use tokio::time::Instant;
use ts_rs::TS;

/// How long each gap is. Tests shorten them, or switch them off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GapTiming {
    /// One CQ, broadcast message or QSY suggestion per this long.
    pub broadcast: Duration,
    /// No two beacons closer than this; `None`: the beacon interval.
    pub beacon: Option<Duration>,
}

impl GapTiming {
    /// No gaps: for tests that send one kind twice in a row.
    pub const OFF: GapTiming = GapTiming { broadcast: Duration::ZERO, beacon: Some(Duration::ZERO) };
}

impl Default for GapTiming {
    fn default() -> Self {
        GapTiming { broadcast: Duration::from_secs(60), beacon: None }
    }
}

/// When each kind of broadcast may go again, for the UI's countdowns: the
/// UTC end of its gap (in the past once it has run out), `None` before the
/// first of that kind this run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BroadcastGaps {
    pub cq: Option<String>,
    pub beacon: Option<String>,
    pub qsy: Option<String>,
    pub message: Option<String>,
}

/// When the modem last took each kind of broadcast.
#[derive(Debug)]
pub struct SendGaps {
    timing: GapTiming,
    /// By [`slot`]: the moment the modem took the last one, and that moment in UTC.
    last: [Option<(Instant, DateTime<Utc>)>; 4],
    /// What `last` held before the latest `sent`, put back by `unsent`.
    before: [Option<(Instant, DateTime<Utc>)>; 4],
}

/// The kind's clock; `None` for the station ID, which the rules require: it
/// neither waits for a gap nor starts one (station-id design).
fn slot(kind: BroadcastKind) -> Option<usize> {
    match kind {
        BroadcastKind::Cq => Some(0),
        BroadcastKind::Beacon => Some(1),
        BroadcastKind::Qsy => Some(2),
        BroadcastKind::Message => Some(3),
        BroadcastKind::Id => None,
    }
}

/// The kind, as a refusal names it.
fn noun(kind: BroadcastKind) -> &'static str {
    match kind {
        BroadcastKind::Cq => "CQ",
        BroadcastKind::Beacon => "beacon",
        BroadcastKind::Qsy => "QSY suggestion",
        BroadcastKind::Message => "broadcast message",
        BroadcastKind::Id => "station ID",
    }
}

/// "a minute", or "every 30 minutes".
fn every(d: Duration) -> String {
    if d == Duration::from_secs(60) {
        "a minute".into()
    } else {
        format!("every {}", span(d))
    }
}

/// m:ss, rounded up: never 0:00 while anything is left.
fn clock(d: Duration) -> String {
    let s = d.as_millis().div_ceil(1000);
    format!("{}:{:02}", s / 60, s % 60)
}

impl SendGaps {
    pub fn new(timing: GapTiming) -> SendGaps {
        SendGaps { timing, last: [None; 4], before: [None; 4] }
    }

    fn gap(&self, kind: BroadcastKind, beacon_every: Duration) -> Duration {
        match kind {
            BroadcastKind::Beacon => self.timing.beacon.unwrap_or(beacon_every),
            _ => self.timing.broadcast,
        }
    }

    /// The modem took a `kind` at `now`: its gap starts.
    pub fn sent(&mut self, kind: BroadcastKind, now: Instant) {
        if let Some(i) = slot(kind) {
            self.before[i] = self.last[i];
            self.last[i] = Some((now, Utc::now()));
        }
    }

    /// The modem took a `kind` but provably never keyed it (a silent
    /// broadcast port): it was not on the air, so it holds nothing back.
    /// The gap of the one before it, which did go out, still runs.
    pub fn unsent(&mut self, kind: BroadcastKind) {
        if let Some(i) = slot(kind) {
            self.last[i] = self.before[i].take();
        }
    }

    /// Why a `kind` may not go at `now`, while its gap runs. `beacon_every`
    /// is the beacon interval.
    pub fn refusal(&self, kind: BroadcastKind, now: Instant, beacon_every: Duration) -> Option<String> {
        let (at, _) = self.last[slot(kind)?]?;
        let gap = self.gap(kind, beacon_every);
        let left = (at + gap).checked_duration_since(now).filter(|d| !d.is_zero())?;
        Some(format!("not sent: one {} {}; the next can go in {}", noun(kind), every(gap), clock(left)))
    }

    /// The end of each kind's gap, for the snapshot and the UI.
    pub fn view(&self, beacon_every: Duration) -> BroadcastGaps {
        let end = |kind| {
            let (_, wall) = self.last[slot(kind)?]?;
            let gap = chrono::Duration::from_std(self.gap(kind, beacon_every)).unwrap_or_default();
            Some(utc_text(wall + gap))
        };
        BroadcastGaps {
            cq: end(BroadcastKind::Cq),
            beacon: end(BroadcastKind::Beacon),
            qsy: end(BroadcastKind::Qsy),
            message: end(BroadcastKind::Message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEC: Duration = Duration::from_secs(1);
    const MIN: Duration = Duration::from_secs(60);
    const BEACON_EVERY: Duration = Duration::from_secs(30 * 60);

    fn gaps() -> SendGaps {
        SendGaps::new(GapTiming::default())
    }

    #[test]
    fn a_cq_waits_a_minute_from_the_send() {
        let t0 = Instant::now();
        let mut g = gaps();
        assert_eq!(g.refusal(BroadcastKind::Cq, t0, BEACON_EVERY), None, "nothing sent yet");
        g.sent(BroadcastKind::Cq, t0);
        assert_eq!(
            g.refusal(BroadcastKind::Cq, t0 + 59 * SEC, BEACON_EVERY).as_deref(),
            Some("not sent: one CQ a minute; the next can go in 0:01")
        );
        // Review Focus 1: at the end exactly, it goes.
        assert_eq!(g.refusal(BroadcastKind::Cq, t0 + MIN, BEACON_EVERY), None);
    }

    #[test]
    fn the_time_left_rounds_up() {
        let t0 = Instant::now();
        let mut g = gaps();
        g.sent(BroadcastKind::Cq, t0);
        let why = g.refusal(BroadcastKind::Cq, t0 + Duration::from_millis(1), BEACON_EVERY).unwrap();
        assert!(why.ends_with("in 1:00"), "{why}");
    }

    #[test]
    fn each_kind_has_its_own_gap() {
        let t0 = Instant::now();
        let mut g = gaps();
        g.sent(BroadcastKind::Cq, t0);
        for kind in [BroadcastKind::Message, BroadcastKind::Qsy, BroadcastKind::Beacon] {
            assert_eq!(g.refusal(kind, t0 + SEC, BEACON_EVERY), None, "{kind:?}");
        }
    }

    #[test]
    fn messages_and_qsy_suggestions_wait_a_minute() {
        let t0 = Instant::now();
        let mut g = gaps();
        g.sent(BroadcastKind::Message, t0);
        g.sent(BroadcastKind::Qsy, t0);
        let at = t0 + 18 * SEC;
        assert_eq!(
            g.refusal(BroadcastKind::Message, at, BEACON_EVERY).as_deref(),
            Some("not sent: one broadcast message a minute; the next can go in 0:42")
        );
        assert_eq!(
            g.refusal(BroadcastKind::Qsy, at, BEACON_EVERY).as_deref(),
            Some("not sent: one QSY suggestion a minute; the next can go in 0:42")
        );
    }

    #[test]
    fn the_beacon_gap_is_the_interval() {
        let t0 = Instant::now();
        let mut g = gaps();
        g.sent(BroadcastKind::Beacon, t0);
        assert_eq!(
            g.refusal(BroadcastKind::Beacon, t0 + 20 * MIN, BEACON_EVERY).as_deref(),
            Some("not sent: one beacon every 30 minutes; the next can go in 10:00")
        );
        assert_eq!(g.refusal(BroadcastKind::Beacon, t0 + 20 * MIN, 15 * MIN), None, "a shorter interval");
        assert_eq!(g.refusal(BroadcastKind::Beacon, t0 + 30 * MIN, BEACON_EVERY), None);
    }

    /// Seconds from now to the UTC text `utc`.
    fn ahead(utc: &str) -> f64 {
        let t = chrono::DateTime::parse_from_rfc3339(utc).unwrap().with_timezone(&chrono::Utc);
        (t - chrono::Utc::now()).num_milliseconds() as f64 / 1000.0
    }

    #[test]
    fn the_view_holds_the_end_of_each_gap() {
        let t0 = Instant::now();
        let mut g = gaps();
        assert_eq!(g.view(BEACON_EVERY), BroadcastGaps::default(), "nothing sent yet");
        g.sent(BroadcastKind::Cq, t0);
        let v = g.view(BEACON_EVERY);
        let cq = ahead(v.cq.as_deref().unwrap());
        assert!((58.0..=61.0).contains(&cq), "the CQ gap ends a minute after the send: {cq}");
        assert_eq!((v.beacon, v.qsy, v.message), (None, None, None));
        g.sent(BroadcastKind::Beacon, t0);
        let beacon = ahead(g.view(BEACON_EVERY).beacon.as_deref().unwrap());
        assert!((1798.0..=1801.0).contains(&beacon), "{beacon}");
        let shorter = ahead(g.view(15 * MIN).beacon.as_deref().unwrap());
        assert!((898.0..=901.0).contains(&shorter), "the end follows the interval: {shorter}");
    }

    #[test]
    fn the_station_id_has_no_gap() {
        let t0 = Instant::now();
        let mut g = gaps();
        g.sent(BroadcastKind::Id, t0);
        assert_eq!(g.refusal(BroadcastKind::Id, t0, BEACON_EVERY), None, "an ID is never held back");
        assert_eq!(g.view(BEACON_EVERY), BroadcastGaps::default(), "and starts no gap");
        g.unsent(BroadcastKind::Id);
        for kind in [BroadcastKind::Cq, BroadcastKind::Beacon, BroadcastKind::Qsy, BroadcastKind::Message] {
            assert_eq!(g.refusal(kind, t0, BEACON_EVERY), None, "{kind:?} is not held back by an ID");
        }
    }

    #[test]
    fn off_never_refuses() {
        let t0 = Instant::now();
        let mut g = SendGaps::new(GapTiming::OFF);
        for kind in
            [BroadcastKind::Cq, BroadcastKind::Beacon, BroadcastKind::Qsy, BroadcastKind::Message, BroadcastKind::Id]
        {
            g.sent(kind, t0);
            assert_eq!(g.refusal(kind, t0, BEACON_EVERY), None, "{kind:?}");
        }
    }

    #[test]
    fn one_the_modem_never_keyed_starts_no_gap() {
        let t0 = Instant::now();
        let mut g = gaps();
        g.sent(BroadcastKind::Beacon, t0);
        g.unsent(BroadcastKind::Beacon);
        assert_eq!(g.refusal(BroadcastKind::Beacon, t0 + SEC, BEACON_EVERY), None);
        assert_eq!(g.view(BEACON_EVERY).beacon, None, "nothing to count down");
    }

    #[test]
    fn a_silent_one_leaves_the_last_keyed_ones_gap() {
        let t0 = Instant::now();
        let mut g = gaps();
        g.sent(BroadcastKind::Beacon, t0);
        g.sent(BroadcastKind::Beacon, t0 + SEC);
        g.unsent(BroadcastKind::Beacon);
        assert!(g.refusal(BroadcastKind::Beacon, t0 + 2 * SEC, BEACON_EVERY).is_some(), "the keyed beacon's gap runs");
    }

    #[test]
    fn another_length_reads_every_span() {
        let t0 = Instant::now();
        let mut g = SendGaps::new(GapTiming { broadcast: 2 * SEC, beacon: None });
        g.sent(BroadcastKind::Cq, t0);
        assert_eq!(
            g.refusal(BroadcastKind::Cq, t0, BEACON_EVERY).as_deref(),
            Some("not sent: one CQ every 2 seconds; the next can go in 0:02")
        );
    }
}
