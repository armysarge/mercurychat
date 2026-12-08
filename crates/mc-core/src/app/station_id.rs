//! The station's identification after a link (station-id design, 8 Dec
//! 2026). Mercury identifies only a caller, once, in its CALL: nothing later
//! in a link carries a callsign, and the station answering never sends its
//! own. So once a link is down MercuryChat broadcasts `DE <CALL>` in the
//! clear: the station that ended the link at once, the other a little later,
//! so that their IDs do not collide. [`StationId`] is pure and told the time;
//! the actor hands the ID to the broadcast path when it is due.

use super::broadcast_text;
use super::channel::utc_text;
use serde::Serialize;
use std::time::Duration;
use tokio::time::Instant;
use ts_rs::TS;

/// When the ID goes. Tests shorten these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdTiming {
    /// How much later than the station that ended the link the other one
    /// identifies.
    pub other_after: Duration,
    /// How long after the link's end the ID may wait to be handed to the
    /// modem (the modem busy, another broadcast going out).
    pub gives_up: Duration,
}

impl Default for IdTiming {
    fn default() -> Self {
        IdTiming { other_after: Duration::from_secs(10), gives_up: Duration::from_secs(120) }
    }
}

const DE: &str = "DE";

/// The ID's payload: `DE <call>`, in ASCII.
pub fn payload(call: &str) -> Vec<u8> {
    format!("{DE} {call}").into_bytes()
}

/// The callsign, if `payload` is a station ID: exactly `DE <CALL>`, DE in
/// any case, with another program's padding and line ending trimmed. Text
/// from the air: the callsign is what it claims.
pub fn parse(payload: &[u8]) -> Option<String> {
    let (de, call) = broadcast_text::trimmed(payload)?.split_once(' ')?;
    if !de.eq_ignore_ascii_case(DE) || call.contains(char::is_whitespace) || !broadcast_text::plain(call) {
        return None;
    }
    broadcast_text::callsign(call).map(|c| c.as_str().to_string())
}

/// What the UI shows the station ID from: when the link that is up came up
/// (UTC text), for the notice; `None` with no link.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StationIdView {
    pub link_since_utc: Option<String>,
}

/// An ID waiting to be handed to the modem.
#[derive(Debug, Clone, Copy)]
struct Pending {
    due: Instant,
    gives_up: Instant,
}

/// The link that is up, and the ID owed for the last one.
#[derive(Debug)]
pub struct StationId {
    timing: IdTiming,
    /// When the link that is up came up, as UTC text.
    link: Option<String>,
    pending: Option<Pending>,
}

/// `at` as UTC text, `at` being now or a moment ago.
fn utc_at(at: Instant) -> String {
    let ago = chrono::Duration::from_std(Instant::now().saturating_duration_since(at)).unwrap_or_default();
    utc_text(chrono::Utc::now() - ago)
}

impl StationId {
    pub fn new(timing: IdTiming) -> StationId {
        StationId { timing, link: None, pending: None }
    }

    /// A link came up at `now`. An ID still owed for an earlier link is
    /// dropped, since this link's end will identify: true if one was.
    pub fn link_up(&mut self, now: Instant) -> bool {
        self.link = Some(utc_at(now));
        self.pending.take().is_some()
    }

    /// The link ended at `now`; `we_ended`: this station hung up or aborted.
    /// The ID is owed once per link, and only for a link that came up.
    pub fn link_down(&mut self, we_ended: bool, now: Instant) {
        if self.link.take().is_none() {
            return;
        }
        let due = if we_ended { now } else { now + self.timing.other_after };
        self.pending = Some(Pending { due, gives_up: now + self.timing.gives_up });
    }

    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }

    /// The ID may be handed over at `now`: its turn has come, and it has not
    /// given up.
    pub fn due(&self, now: Instant) -> bool {
        self.pending.is_some_and(|p| now >= p.due && now < p.gives_up)
    }

    /// True once, at or after the give-up: the ID is no longer owed.
    pub fn expire(&mut self, now: Instant) -> bool {
        if self.pending.is_some_and(|p| now >= p.gives_up) {
            self.pending = None;
            return true;
        }
        false
    }

    /// The ID was handed to the broadcast path.
    pub fn taken(&mut self) {
        self.pending = None;
    }

    /// The station changed: its link and any ID owed are forgotten. True if
    /// an ID was owed.
    pub fn reset(&mut self) -> bool {
        self.link = None;
        self.pending.take().is_some()
    }

    /// When the actor must look again: the ID's turn, then its give-up, and
    /// never past the give-up.
    pub fn wake(&self, now: Instant) -> Option<Instant> {
        self.pending.map(|p| if now < p.due { p.due.min(p.gives_up) } else { p.gives_up })
    }

    pub fn timing(&self) -> IdTiming {
        self.timing
    }

    pub fn view(&self) -> StationIdView {
        StationIdView { link_since_utc: self.link.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEC: Duration = Duration::from_secs(1);

    fn fresh() -> StationId {
        StationId::new(IdTiming::default())
    }

    #[test]
    fn payload_is_de_and_the_callsign() {
        assert_eq!(payload("ZS6ABC/P"), b"DE ZS6ABC/P");
    }

    #[test]
    fn parses_what_it_composes() {
        assert_eq!(parse(&payload("ZS6ABC/P")).as_deref(), Some("ZS6ABC/P"));
    }

    #[test]
    fn parse_trims_padding_and_takes_de_in_any_case() {
        assert_eq!(parse(b"DE ZS1XYZ\r\n\0\0").as_deref(), Some("ZS1XYZ"));
        assert_eq!(parse(b"de zs1xyz").as_deref(), Some("ZS1XYZ"));
    }

    #[test]
    fn parse_rejects_lookalikes() {
        for bad in [
            "DE",
            "DE ",
            "DE NOTE",
            "DE ZS1XYZ 73",
            "DE  ZS1XYZ",
            " DE ZS1XYZ",
            "XDE ZS1XYZ",
            "ZS1XYZ: DE ZS1XYZ",
            "DE ZS1XYZ\nX",
            "DE ZS1\u{202e}XYZ",
        ] {
            assert_eq!(parse(bad.as_bytes()), None, "{bad:?}");
        }
        assert_eq!(parse(b"DE \xff\xfe"), None);
    }

    #[test]
    fn the_station_that_ended_is_due_at_once() {
        let t0 = Instant::now();
        let mut s = fresh();
        s.link_up(t0);
        s.link_down(true, t0 + SEC);
        assert!(s.pending());
        assert!(s.due(t0 + SEC));
    }

    #[test]
    fn the_other_station_is_due_ten_seconds_later() {
        let t1 = Instant::now() + SEC;
        let mut s = fresh();
        s.link_up(Instant::now());
        s.link_down(false, t1);
        assert!(!s.due(t1 + Duration::from_millis(9_900)));
        assert!(s.due(t1 + 10 * SEC));
    }

    #[test]
    fn a_pending_id_gives_up_after_two_minutes() {
        let t1 = Instant::now();
        let mut s = fresh();
        s.link_up(t1);
        s.link_down(false, t1);
        assert!(!s.expire(t1 + 119 * SEC));
        assert!(s.pending() && s.due(t1 + 119 * SEC));
        assert!(!s.due(t1 + 120 * SEC), "not due once it has given up");
        assert!(s.expire(t1 + 120 * SEC));
        assert!(!s.pending());
        assert!(!s.expire(t1 + 121 * SEC), "it gives up once");
    }

    #[test]
    fn no_link_no_id() {
        let mut s = fresh();
        s.link_down(true, Instant::now());
        assert!(!s.pending(), "a call that never connected");
    }

    #[test]
    fn one_id_per_link() {
        let t0 = Instant::now();
        let mut s = fresh();
        s.link_up(t0);
        s.link_down(true, t0 + SEC);
        s.taken();
        assert!(!s.pending());
        s.link_down(true, t0 + 2 * SEC);
        assert!(!s.pending());
    }

    #[test]
    fn a_new_link_drops_the_pending_id() {
        let t0 = Instant::now();
        let mut s = fresh();
        s.link_up(t0);
        s.link_down(false, t0 + SEC);
        assert!(s.link_up(t0 + 2 * SEC), "the pending ID was dropped");
        assert!(!s.pending());
        s.link_down(true, t0 + 3 * SEC);
        s.taken();
        assert!(!s.link_up(t0 + 4 * SEC), "nothing was pending");
    }

    #[test]
    fn the_view_holds_the_link_start() {
        let t0 = Instant::now();
        let mut s = fresh();
        assert_eq!(s.view().link_since_utc, None);
        s.link_up(t0);
        let since = s.view().link_since_utc.expect("the link's start");
        let at = chrono::DateTime::parse_from_rfc3339(&since).unwrap().with_timezone(&chrono::Utc);
        assert!((chrono::Utc::now() - at).num_seconds().abs() < 5, "{since}");
        s.link_down(true, t0 + SEC);
        assert_eq!(s.view().link_since_utc, None);
    }

    #[test]
    fn reset_drops_the_link_and_the_pending_id() {
        let t0 = Instant::now();
        let mut s = fresh();
        s.link_up(t0);
        s.link_down(false, t0 + SEC);
        assert!(s.reset());
        assert!(!s.pending());
        s.link_up(t0 + 2 * SEC);
        assert!(!s.reset(), "a link but nothing pending");
        assert_eq!(s.view(), StationIdView::default());
        s.link_down(true, t0 + 3 * SEC);
        assert!(!s.pending(), "the link was forgotten");
    }

    #[test]
    fn wake_is_the_turn_then_the_give_up() {
        let t1 = Instant::now();
        let mut s = fresh();
        assert_eq!(s.wake(t1), None);
        s.link_up(t1);
        s.link_down(false, t1);
        assert_eq!(s.wake(t1), Some(t1 + 10 * SEC));
        assert_eq!(s.wake(t1 + 10 * SEC), Some(t1 + 120 * SEC));
        s.taken();
        assert_eq!(s.wake(t1 + 10 * SEC), None);
    }

    #[test]
    fn wake_never_sleeps_past_the_give_up() {
        let t1 = Instant::now();
        let mut s = StationId::new(IdTiming { other_after: 5 * SEC, gives_up: SEC });
        s.link_up(t1);
        s.link_down(false, t1);
        assert_eq!(s.wake(t1), Some(t1 + SEC), "its turn would come after it gave up");
        assert!(s.expire(t1 + SEC));
    }
}
