//! The application event stream (docs/02 §3). Every event has a sequence
//! number, rising by one from 1, and the modem-session generation it belongs
//! to. A bounded ring keeps the recent ones; a client asking for events older
//! than the ring holds is told to take a snapshot, never handed a gap.

use super::beacon::BeaconStatus;
use super::broadcast::{BroadcastKind, BroadcastOutcome};
use super::channel::TxWaitView;
use super::chat::ChatMessage;
use super::discovery::{ActivityEntry, HeardBroadcast, HeardStation};
use super::gaps::BroadcastGaps;
use super::info::{PeerSnr, PeerStation};
use super::logbook::Qso;
use super::qsy::QsyView;
use super::rig::{RigView, TuneView};
use super::schedule::ScheduleNext;
use super::station_id::StationIdView;
use super::telemetry::TelemetryView;
pub use crate::session::LinkState;
use serde::Serialize;
use std::collections::VecDeque;
use ts_rs::TS;

/// MOD-01, in order. A connected TCP socket alone is never `Connected`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum ModemState {
    Unavailable,
    Attaching,
    Ready,
    Listening,
    Calling,
    Negotiating,
    Connected,
    Draining,
    Recovering,
    Faulted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SessionDirection {
    Outgoing,
    Incoming,
}

/// The negotiated MCH/1 session in progress.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SessionInfo {
    pub peer: String,
    pub direction: SessionDirection,
    pub since_utc: String,
    pub peer_app: Option<String>,
    /// One id per session; a new id is a new session (and a new QSO draft).
    pub session_id: String,
    /// The negotiated bandwidth token the modem reported.
    pub bandwidth: String,
    /// The MCH/1 capabilities both stations listed (M3c B1): a control for
    /// one the peer lacks shows "not supported by this station".
    pub caps: Vec<String>,
    /// `file/2` was negotiated (M4): files may be sent and received.
    pub files: bool,
    /// The largest file the peer takes (its HELLO `max_file`).
    #[ts(type = "number")]
    pub peer_max_file: u64,
    /// Encryption of this link; operator content waits while it is held.
    pub security: LinkState,
    /// The link is a ping (chat extras): a report only, no QSO record.
    pub ping: bool,
}

/// The built-in modem's own state, beside the modem state (M5 §5.4–5.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum ModemDetail {
    /// "Starting Mercury…"
    StartingMercury,
    /// "Mercury stopped: <reason>"; the reason may be its log's last lines.
    MercuryStopped { reason: String },
    /// No sound card chosen yet: Mercury runs with no audio (LAB-01).
    ChooseSoundCard,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum AppEvent {
    ModemState {
        state: ModemState,
        detail: Option<String>,
    },
    /// The built-in modem's own state changed (M5).
    BuiltIn {
        detail: Option<ModemDetail>,
    },
    /// A session began (Some) or ended (None).
    Session {
        session: Option<SessionInfo>,
    },
    /// A call did not lead to a session; `reason` says why, in plain words.
    CallFailed {
        peer: String,
        reason: String,
    },
    /// A message was queued, changed state, or arrived.
    MessageChanged {
        message: ChatMessage,
    },
    ProfilesChanged,
    /// Receive only (D18) as the snapshot shows it changed: the active
    /// profile's choice, and whether it waits for a call or a session to
    /// end before the modem stops answering calls (lab F2).
    ReceiveOnly {
        on: bool,
        pending: bool,
    },
    ActiveProfileChanged {
        id: Option<String>,
    },
    Fault {
        code: String,
        message: String,
    },
    /// A station was heard, or its favourite mark changed (DSC-01).
    Heard {
        station: HeardStation,
    },
    /// New details for an observation that was already reported.
    HeardUpdated {
        station: HeardStation,
    },
    /// A general broadcast arrived; sent again, with the same `id`, once its
    /// S/N is known.
    BroadcastHeard {
        broadcast: HeardBroadcast,
    },
    /// Heard observations or broadcasts from before `before_utc` were removed
    /// (the 30-day retention): the lists shown drop what is from before then.
    HeardPurged {
        before_utc: String,
    },
    /// A line was added to the activity log.
    Activity {
        entry: ActivityEntry,
    },
    /// What became of a CQ or beacon: submitted, transmitted, not confirmed
    /// or refused. Never delivered (DSC-02).
    Broadcast {
        kind: BroadcastKind,
        outcome: BroadcastOutcome,
    },
    /// The beacon schedule, its suppression or the channel state changed.
    Beacon {
        status: BeaconStatus,
    },
    /// What waits for a clear channel changed (`null`: nothing waits).
    TxWait {
        wait: Option<TxWaitView>,
    },
    /// Ignore busy started (until then, UTC) or ended (`null`).
    IgnoreBusy {
        until_utc: Option<String>,
    },
    /// When a kind of broadcast may go again changed: a send, the beacon
    /// interval, a profile switch (send gaps, 7 Dec 2026).
    BroadcastGaps {
        gaps: BroadcastGaps,
    },
    /// A link came up or ended: when the link that is up came up, for the
    /// station ID notice (station-id design, 8 Dec 2026).
    StationId {
        view: StationIdView,
    },
    /// The telemetry view changed (OBS-01); at most 2 a second, and the
    /// snapshot always has the latest.
    Telemetry {
        telemetry: TelemetryView,
    },
    /// A QSO record was drafted, edited, ended or finalised.
    Qso {
        qso: Qso,
    },
    /// Our ping ended (chat extras). `outcome`: `report`, `noReport` or `noAnswer`.
    PingResult {
        peer: String,
        #[ts(type = "number | null")]
        they_hear_db: Option<super::extras::Decibels>,
        #[ts(type = "number | null")]
        we_hear_db: Option<super::extras::Decibels>,
        away: Option<String>,
        outcome: String,
    },
    /// A station pinged us; we hear it at `we_hear_db`.
    PingedBy {
        peer: String,
        #[ts(type = "number | null")]
        we_hear_db: Option<super::extras::Decibels>,
    },
    /// The linked station started writing a reply.
    PeerTyping {
        peer: String,
    },
    /// A reaction was set or taken back (`emoji` null), ours or the peer's.
    Reaction {
        peer: String,
        message_id: String,
        by_me: bool,
        emoji: Option<String>,
    },
    /// The linked station is away.
    PeerAway {
        peer: String,
        text: String,
    },
    /// "I'm away" changed.
    Away {
        away: super::extras::AwayView,
    },
    /// The session's peer answered an information request, or shared its
    /// email (M3c B6). `reason` is `no-reading` or `rate` for an empty answer.
    PeerInfo {
        peer: String,
        snr: Option<PeerSnr>,
        station: Option<PeerStation>,
        reason: Option<String>,
    },
    /// The QSY card changed (M3c B3); `None` when no QSY is under way.
    Qsy {
        qsy: Option<QsyView>,
    },
    /// Something the operator is told about a QSY: `key` is the i18n key
    /// (its parameters `peer` and `original`), `text` the English line (also
    /// in the activity log).
    QsyNotice {
        key: String,
        text: String,
        peer: String,
        original: Option<String>,
    },
    /// A heard station suggests a QSY to us (MCB/1 kind 3; M3c B5). Shown
    /// only when we are the addressee; nothing is negotiated.
    QsySuggested {
        from: String,
        candidates: Vec<super::qsy::Tuning>,
    },
    /// The rig changed (M3b): a reading, its link, a fault or a banner. At
    /// most 2 a second; the snapshot always has the latest.
    Rig {
        rig: RigView,
    },
    /// Mercury's tuning carrier: whether it has TUNE, on or off, its level.
    Tune {
        tune: TuneView,
    },
    /// The frequency list changed: read it again.
    FrequenciesChanged,
    /// The next scheduled QSY changed (or the schedule was turned off).
    ScheduleNext {
        next: Option<ScheduleNext>,
    },
    /// A file transfer changed state or made progress (M4); progress at most
    /// twice a second per transfer.
    Transfer {
        transfer: super::files::TransferView,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EventEnvelope {
    #[ts(type = "number")]
    pub seq: u64,
    #[ts(type = "number")]
    pub generation: u64,
    pub event: AppEvent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum Since {
    Events { events: Vec<EventEnvelope> },
    SnapshotNeeded,
}

pub struct EventLog {
    ring: VecDeque<EventEnvelope>,
    capacity: usize,
    last_seq: u64,
    generation: u64,
}

impl EventLog {
    pub fn new(capacity: usize) -> EventLog {
        EventLog { ring: VecDeque::with_capacity(capacity), capacity: capacity.max(1), last_seq: 0, generation: 0 }
    }

    pub fn push(&mut self, event: AppEvent) -> EventEnvelope {
        self.last_seq += 1;
        let env = EventEnvelope { seq: self.last_seq, generation: self.generation, event };
        if self.ring.len() == self.capacity {
            self.ring.pop_front();
        }
        self.ring.push_back(env.clone());
        env
    }

    /// Start a new modem-session generation; events from older ones are stale.
    pub fn bump_generation(&mut self) -> u64 {
        self.generation += 1;
        self.generation
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn last_seq(&self) -> u64 {
        self.last_seq
    }

    /// Events after `seq`, or `SnapshotNeeded` if some of them have left the ring.
    pub fn since(&self, seq: u64) -> Since {
        let oldest = self.ring.front().map_or(self.last_seq + 1, |e| e.seq);
        if seq + 1 < oldest {
            return Since::SnapshotNeeded;
        }
        Since::Events { events: self.ring.iter().filter(|e| e.seq > seq).cloned().collect() }
    }
}

/// Whether an event belongs to the current generation (docs/02 §3: ignore
/// stale events from previous socket generations).
pub fn is_current(env: &EventEnvelope, generation: u64) -> bool {
    env.generation == generation
}
