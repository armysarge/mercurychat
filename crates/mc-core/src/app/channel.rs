//! The channel as Mercury's busy detector reports it, for everything that
//! waits for it (wait-for-clear design, 7 Dec 2026).
//!
//! [`ChannelWatch`] is pure and clock-injected: told Mercury's `BUSY ON` and
//! `BUSY OFF`, this station's own PTT going off and the operator's switches,
//! it says when a send the operator started may go, and when a beacon may.
//! Mercury reports only changes, starts clear, and pauses the detector for the
//! whole of a link, so waiting is MercuryChat's job alone.

use super::broadcast::BroadcastKind;
use mc_storage::now_utc;
use serde::Serialize;
use std::time::Duration;
use tokio::time::Instant;
use ts_rs::TS;

/// How long sends wait for the channel. Tests shorten them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaitTiming {
    /// Clear this long before a send the operator started goes.
    pub settle: Duration,
    /// Clear this long before a beacon goes (VarAC's minute).
    pub beacon_clear: Duration,
    /// A send the operator started gives up after this long.
    pub limit: Duration,
    /// Ignore busy lasts this long (VarAC's "Ignore DCD": 2 hours).
    pub ignore_for: Duration,
}

impl Default for WaitTiming {
    fn default() -> Self {
        WaitTiming {
            settle: Duration::from_secs(3),
            beacon_clear: Duration::from_secs(60),
            limit: Duration::from_secs(120),
            ignore_for: Duration::from_secs(2 * 60 * 60),
        }
    }
}

/// What the modem has said about the channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum ChannelState {
    /// No BUSY line has been seen since the detector started.
    Unknown,
    Clear,
    Busy {
        since_utc: String,
    },
    /// "Listen before transmit" is off: Mercury's detector is not running.
    Off,
}

/// What is waiting for a clear channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum WaitKind {
    Call,
    Cq,
    Beacon,
    Message,
    Qsy,
    Tune,
    /// The station's identification after a link.
    Id,
}

impl WaitKind {
    pub fn of(kind: BroadcastKind) -> WaitKind {
        match kind {
            BroadcastKind::Cq => WaitKind::Cq,
            BroadcastKind::Beacon => WaitKind::Beacon,
            BroadcastKind::Message => WaitKind::Message,
            BroadcastKind::Qsy => WaitKind::Qsy,
            BroadcastKind::Id => WaitKind::Id,
        }
    }

    /// In plain words, for refusals and the activity log.
    pub fn text(self) -> &'static str {
        match self {
            WaitKind::Call => "a call",
            WaitKind::Cq => "a CQ",
            WaitKind::Beacon => "a beacon",
            WaitKind::Message => "a broadcast message",
            WaitKind::Qsy => "a QSY suggestion",
            WaitKind::Tune => "Tune",
            WaitKind::Id => "the station ID",
        }
    }
}

/// The transmission waiting for a clear channel, as the UI shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TxWaitView {
    pub what: WaitKind,
    /// The station called, for a call.
    pub peer: Option<String>,
    /// When it began waiting for the channel.
    pub since_utc: String,
    /// When it gives up.
    pub gives_up_utc: String,
}

/// A duration in words: "2 minutes", "1 hour", "30 seconds".
pub fn span(d: Duration) -> String {
    let s = d.as_secs();
    let (n, unit) = match s {
        _ if s >= 3600 && s.is_multiple_of(3600) => (s / 3600, "hour"),
        _ if s >= 60 && s.is_multiple_of(60) => (s / 60, "minute"),
        _ => (s, "second"),
    };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

/// A moment as the UTC text the snapshot carries.
pub(crate) fn utc_text(t: chrono::DateTime<chrono::Utc>) -> String {
    t.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// `d` from now, as the UTC text the snapshot carries.
pub(crate) fn utc_in(d: Duration) -> String {
    let ahead = chrono::Duration::from_std(d).unwrap_or_default();
    utc_text(chrono::Utc::now() + ahead)
}

/// The channel, and when what waits for it may go.
pub struct ChannelWatch {
    timing: WaitTiming,
    /// Mercury's detector runs ("Listen before transmit").
    detector: bool,
    /// A `BUSY ON` stands: since when, and that time in UTC (taken once).
    busy: Option<(Instant, String)>,
    /// Clear from here: the last `BUSY OFF`, or the detector's start.
    clear_since: Instant,
    /// A BUSY line has arrived since the detector started.
    known: bool,
    /// This station's own last transmission ended here.
    own_tx_end: Option<Instant>,
    /// Ignore busy until then, and that time in UTC.
    ignore: Option<(Instant, String)>,
}

impl ChannelWatch {
    pub fn new(timing: WaitTiming, detector: bool, now: Instant) -> ChannelWatch {
        ChannelWatch { timing, detector, busy: None, clear_since: now, known: false, own_tx_end: None, ignore: None }
    }

    pub fn timing(&self) -> WaitTiming {
        self.timing
    }

    /// The detector (re)started, or was switched: nothing is known of the
    /// channel, which Mercury starts clear. Ignore busy is kept.
    pub fn restart(&mut self, detector: bool, now: Instant) {
        self.detector = detector;
        self.busy = None;
        self.known = false;
        self.clear_since = now;
    }

    /// Mercury's `BUSY ON` (true) or `BUSY OFF`.
    pub fn on_busy(&mut self, busy: bool, now: Instant) {
        if !self.detector {
            return;
        }
        self.known = true;
        if busy {
            if self.busy.is_none() {
                self.busy = Some((now, now_utc()));
            }
        } else {
            self.busy = None;
            self.clear_since = now;
        }
    }

    /// This station's PTT went off.
    pub fn on_own_tx_end(&mut self, now: Instant) {
        self.own_tx_end = Some(now);
    }

    /// Ignore busy for [`WaitTiming::ignore_for`] from `now`, or stop.
    pub fn set_ignore(&mut self, on: bool, now: Instant) {
        self.ignore = on.then(|| (now + self.timing.ignore_for, utc_in(self.timing.ignore_for)));
    }

    /// True once, when Ignore busy has run out at `now`.
    pub fn expire_ignore(&mut self, now: Instant) -> bool {
        if self.ignore.as_ref().is_some_and(|(until, _)| now >= *until) {
            self.ignore = None;
            return true;
        }
        false
    }

    pub fn ignoring(&self, now: Instant) -> bool {
        self.ignore.as_ref().is_some_and(|(until, _)| now < *until)
    }

    pub fn ignore_until_utc(&self) -> Option<String> {
        self.ignore.as_ref().map(|(_, utc)| utc.clone())
    }

    /// Nothing waits: the detector is off, or busy is ignored.
    fn open(&self, now: Instant) -> bool {
        !self.detector || self.ignoring(now)
    }

    /// When a send the operator started may go (now or later); `None` while busy.
    pub fn send_at(&self, now: Instant) -> Option<Instant> {
        match () {
            _ if self.open(now) => Some(now),
            _ if self.busy.is_some() => None,
            _ => Some(self.clear_since + self.timing.settle),
        }
    }

    /// When a beacon may go: a minute of clear channel, counted from our own
    /// last transmission too; `None` while busy.
    pub fn beacon_at(&self, now: Instant) -> Option<Instant> {
        match () {
            _ if self.open(now) => Some(now),
            _ if self.busy.is_some() => None,
            _ => Some(self.clear_since.max(self.own_tx_end.unwrap_or(self.clear_since)) + self.timing.beacon_clear),
        }
    }

    pub fn view(&self) -> ChannelState {
        match &self.busy {
            _ if !self.detector => ChannelState::Off,
            Some((_, since)) => ChannelState::Busy { since_utc: since.clone() },
            None if !self.known => ChannelState::Unknown,
            None => ChannelState::Clear,
        }
    }

    /// When the actor must next look: the end of Ignore busy.
    pub fn wake(&self) -> Option<Instant> {
        self.ignore.as_ref().map(|(until, _)| *until)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn clear_from_the_start_and_after_busy_off() {
        let t0 = Instant::now();
        let mut w = ChannelWatch::new(WaitTiming::default(), true, t0);
        assert_eq!(w.send_at(t0), Some(t0 + secs(3)));
        w.on_busy(true, t0 + secs(10));
        assert_eq!((w.send_at(t0 + secs(11)), w.beacon_at(t0 + secs(11))), (None, None));
        assert!(matches!(w.view(), ChannelState::Busy { .. }));
        w.on_busy(false, t0 + secs(20));
        assert_eq!(w.send_at(t0 + secs(21)), Some(t0 + secs(23)));
        assert_eq!(w.beacon_at(t0 + secs(21)), Some(t0 + secs(80)));
        assert_eq!(w.view(), ChannelState::Clear);
    }

    #[test]
    fn unknown_until_a_busy_line() {
        let t0 = Instant::now();
        let mut w = ChannelWatch::new(WaitTiming::default(), true, t0);
        assert_eq!(w.view(), ChannelState::Unknown);
        w.on_busy(false, t0 + secs(1));
        assert_eq!(w.view(), ChannelState::Clear);
    }

    #[test]
    fn detector_off_never_waits() {
        let t0 = Instant::now();
        let mut w = ChannelWatch::new(WaitTiming::default(), false, t0);
        assert_eq!(w.view(), ChannelState::Off);
        assert_eq!(w.send_at(t0), Some(t0));
        assert_eq!(w.beacon_at(t0), Some(t0));
        w.on_busy(true, t0 + secs(1));
        assert_eq!(w.view(), ChannelState::Off, "a stray BUSY ON changes nothing");
        assert_eq!(w.send_at(t0 + secs(2)), Some(t0 + secs(2)));
    }

    #[test]
    fn own_transmission_restarts_the_beacon_minute_only() {
        let t0 = Instant::now();
        let mut w = ChannelWatch::new(WaitTiming::default(), true, t0);
        w.on_own_tx_end(t0 + secs(100));
        assert_eq!(w.beacon_at(t0 + secs(101)), Some(t0 + secs(160)));
        assert_eq!(w.send_at(t0 + secs(101)), Some(t0 + secs(3)), "a send the operator starts does not wait for it");
    }

    #[test]
    fn ignore_opens_both_and_ends() {
        let t0 = Instant::now();
        let two_hours = secs(7200);
        let mut w = ChannelWatch::new(WaitTiming::default(), true, t0);
        w.on_busy(true, t0);
        w.set_ignore(true, t0);
        assert!(w.ignoring(t0));
        assert_eq!(w.send_at(t0), Some(t0));
        assert_eq!(w.beacon_at(t0), Some(t0));
        assert!(w.ignore_until_utc().is_some());
        assert_eq!(w.wake(), Some(t0 + two_hours));
        assert!(!w.expire_ignore(t0 + two_hours - Duration::from_millis(1)));
        assert!(w.expire_ignore(t0 + two_hours));
        assert!(!w.expire_ignore(t0 + two_hours), "it lapses once");
        assert_eq!((w.ignore_until_utc(), w.wake()), (None, None));
        assert_eq!(w.send_at(t0 + two_hours), None, "busy again");
        w.set_ignore(true, t0 + two_hours);
        w.set_ignore(false, t0 + two_hours + secs(1));
        assert!(!w.ignoring(t0 + two_hours + secs(1)));
        assert_eq!(w.ignore_until_utc(), None);
    }

    #[test]
    fn restart_forgets_busy_keeps_ignore() {
        let t0 = Instant::now();
        let mut w = ChannelWatch::new(WaitTiming::default(), true, t0);
        w.on_busy(true, t0 + secs(1));
        w.restart(true, t0 + secs(5));
        assert_eq!(w.view(), ChannelState::Unknown);
        assert_eq!(w.send_at(t0 + secs(5)), Some(t0 + secs(8)));
        w.set_ignore(true, t0 + secs(6));
        w.restart(true, t0 + secs(7));
        assert!(w.ignore_until_utc().is_some());
        assert!(w.ignoring(t0 + secs(7)));
    }

    #[test]
    fn wait_kind_texts_and_spans() {
        use WaitKind::*;
        let texts = [Call, Cq, Beacon, Message, Qsy, Tune].map(WaitKind::text);
        assert_eq!(texts, ["a call", "a CQ", "a beacon", "a broadcast message", "a QSY suggestion", "Tune"]);
        assert_eq!(WaitKind::of(BroadcastKind::Cq), Cq);
        assert_eq!(WaitKind::of(BroadcastKind::Beacon), Beacon);
        assert_eq!(WaitKind::of(BroadcastKind::Message), Message);
        assert_eq!(WaitKind::of(BroadcastKind::Qsy), Qsy);
        assert_eq!(span(secs(120)), "2 minutes");
        assert_eq!(span(secs(60)), "1 minute");
        assert_eq!(span(secs(7200)), "2 hours");
        assert_eq!(span(secs(2)), "2 seconds");
        assert_eq!(span(secs(1)), "1 second");
    }

    #[test]
    fn the_id_waits_as_the_station_id() {
        assert_eq!(WaitKind::of(BroadcastKind::Id), WaitKind::Id);
        assert_eq!(WaitKind::Id.text(), "the station ID");
    }
}
