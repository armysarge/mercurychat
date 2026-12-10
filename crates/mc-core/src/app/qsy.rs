//! The QSY state machine (M3c B3), the pure part: what each station does
//! from a proposal to the re-call on the new frequency, or the fall back.
//!
//! The service computes the rig gate and carries out the actions; this
//! file only decides. Both stations run the same machine with their own
//! `Role` (the session's direction, not who proposed).
//!
//! The handshake is propose → accept → the proposer's confirming accept
//! (the same answer echoed once its own gate passes again). A station
//! commits to the move only when both checks have passed, and only the
//! session's caller disconnects.

use crate::session::PeerMsg;
use mch_protocol::payload::{QsyAnswer, QsyCandidate, QsyPropose};
use mch_protocol::ObjectId;
use serde::Serialize;
use std::time::Duration;
use tokio::time::Instant;
use ts_rs::TS;

/// The answerer's time to accept or decline.
pub const ANSWER_WINDOW: Duration = Duration::from_secs(60);
/// How long the caller calls on the new frequency.
pub const RECALL_WINDOW: Duration = Duration::from_secs(120);
/// The answerer listens this much longer than the caller calls.
pub const LISTEN_GRACE: Duration = Duration::from_secs(20);
/// Once agreed, how long the link may stay up before the QSY is abandoned (M4 B3).
pub const AGREED_DEADLINE: Duration = Duration::from_secs(30);
/// How long the retune back may wait for the rig (audit H4): then it is
/// left to the operator, so the QSY never stays "moving".
pub const FALLBACK_LIMIT: Duration = Duration::from_secs(60);
/// The widest passband a proposal may ask for (M4 B1).
pub const MAX_PASSBAND_HZ: u32 = 20_000;

/// Refusals the operator sees.
pub const ALREADY_PENDING: &str = "a QSY is already pending";
pub const NOTHING_TO_ANSWER: &str = "there is no QSY to answer";
pub const NO_SUCH_CANDIDATE: &str = "no such candidate";
/// No QSY while a file is moving: it would end the session (M4).
pub const REASON_TRANSFER: &str = "a file transfer is in progress";

/// Decline reason codes on the wire (at most 32 bytes).
pub const REASON_RIG: &str = "rig";
pub const REASON_PENDING: &str = "pending";
pub const REASON_TIMEOUT: &str = "timeout";
pub const REASON_LATE: &str = "late";
pub const REASON_INDEX: &str = "index";

/// What the operator is told (i18n keys; the service words them).
pub const NOTE_DECLINED: &str = "qsy.notify.declined";
pub const NOTE_DECLINED_RIG: &str = "qsy.notify.declinedRig";
pub const NOTE_NO_ANSWER: &str = "qsy.notify.noAnswer";
pub const NOTE_TIMED_OUT: &str = "qsy.notify.timedOut";
pub const NOTE_FELL_BACK: &str = "qsy.notify.fellBack";
pub const NOTE_OWN_RIG: &str = "qsy.notify.ownRig";
pub const NOTE_PASSBAND: &str = "qsy.notify.passband";
pub const NOTE_RETURN_BY_HAND: &str = "qsy.notify.returnByHand";
pub const NOTE_ABANDONED: &str = "qsy.notify.abandoned";
pub const NOTE_DECLINED_PENDING: &str = "qsy.notify.declinedPending";

/// The windows (B3): constants in the app; tests shorten them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QsyWindows {
    pub answer: Duration,
    pub recall: Duration,
    pub grace: Duration,
    pub agreed: Duration,
}

impl Default for QsyWindows {
    fn default() -> Self {
        QsyWindows { answer: ANSWER_WINDOW, recall: RECALL_WINDOW, grace: LISTEN_GRACE, agreed: AGREED_DEADLINE }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Caller,
    Answerer,
}

/// Displayed values; the service sets the rig to these minus its offset (B4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Tuning {
    #[ts(type = "number")]
    pub freq_hz: u64,
    pub mode: String,
    pub passband_hz: Option<i32>,
}

impl From<&QsyCandidate> for Tuning {
    /// A passband of 0 on the wire is the rig's default.
    fn from(c: &QsyCandidate) -> Tuning {
        Tuning {
            freq_hz: c.freq_hz,
            mode: c.mode.clone(),
            passband_hz: (c.passband_hz != 0).then(|| i32::try_from(c.passband_hz).unwrap_or(i32::MAX)),
        }
    }
}

/// The station's rig gate at that moment (B3). `NoRig` passes, on the manual path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Pass,
    NoRig,
    Fail(&'static str),
}

#[derive(Debug)]
pub enum QsyInput {
    ProposeAsked {
        id: ObjectId,
        candidates: Vec<QsyCandidate>,
        note: Option<String>,
        gate: Gate,
    },
    ProposalReceived {
        id: ObjectId,
        propose: QsyPropose,
    },
    /// The operator's choice: an index, or `None` to decline.
    AnswerAsked {
        accept: Option<u8>,
        gate: Gate,
    },
    AnswerReceived {
        id: ObjectId,
        answer: QsyAnswer,
        gate: Gate,
    },
    /// `original` is `None` when neither the rig nor telemetry knows the dial.
    Disconnected {
        now: Instant,
        original: Option<Tuning>,
    },
    /// The result of the retune (after its one retry).
    RigSet {
        ok: bool,
    },
    /// PENDING or CONNECTED on the new frequency.
    PeerSeen,
    Tick(Instant),
}

#[derive(Debug, Clone, PartialEq)]
pub enum QsyAction {
    Send(PeerMsg),
    Refuse(String),
    Disconnect,
    Retune(Tuning),
    ShowManual(Tuning),
    Call,
    Listen,
    Fallback(Tuning),
    Notify(String),
    Done,
}

/// The QSY card as the UI shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct QsyView {
    /// idle, proposed, offered, accepted, agreed, moving, fallingBack.
    pub stage: String,
    pub candidates: Vec<QsyCandidateView>,
    pub chosen: Option<u8>,
    pub seconds_left: Option<u32>,
    pub manual: Option<Tuning>,
}

/// A candidate as the UI shows it (mch-protocol has no ts-rs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct QsyCandidateView {
    #[ts(type = "number")]
    pub freq_hz: u64,
    pub mode: String,
    pub passband_hz: u32,
    pub name: String,
}

impl From<&QsyCandidate> for QsyCandidateView {
    fn from(c: &QsyCandidate) -> Self {
        QsyCandidateView { freq_hz: c.freq_hz, mode: c.mode.clone(), passband_hz: c.passband_hz, name: c.name.clone() }
    }
}

#[derive(Debug, Clone)]
enum Stage {
    Idle,
    /// We proposed; awaiting the answer.
    Proposed {
        id: ObjectId,
        candidates: Vec<QsyCandidate>,
        deadline: Instant,
    },
    /// The peer proposed; awaiting our operator.
    Offered {
        id: ObjectId,
        candidates: Vec<QsyCandidate>,
        deadline: Instant,
    },
    /// We accepted; awaiting the proposer's confirmation. No timer: it ends
    /// with the confirmation, a decline, or the session (final review: a
    /// confirm on a slow link may arrive after any fixed window, and the
    /// caller has already disconnected by then).
    Accepted {
        id: ObjectId,
        candidates: Vec<QsyCandidate>,
        chosen: u8,
        no_rig: bool,
    },
    /// Both checks passed; awaiting DISCONNECTED, until `deadline` (M4 B3).
    Agreed {
        id: ObjectId,
        candidates: Vec<QsyCandidate>,
        chosen: u8,
        no_rig: bool,
        deadline: Instant,
    },
    /// Apart, on the new frequency, until the window ends or the peer is seen.
    Moving {
        candidates: Vec<QsyCandidate>,
        chosen: u8,
        target: Tuning,
        /// `None`: the dial was unknown, so the fall back is by hand (M4 B2).
        original: Option<Tuning>,
        deadline: Instant,
        no_rig: bool,
        retuning: bool,
        manual: Option<Tuning>,
    },
    /// The window ended; the retune to the original is under way.
    FallingBack {
        original: Tuning,
        deadline: Instant,
    },
}

#[derive(Debug)]
pub struct Qsy {
    role: Role,
    stage: Stage,
    windows: QsyWindows,
    /// The tuning to come back to, from the last DISCONNECTED that moved us.
    original: Option<Tuning>,
}

fn answer(id: ObjectId, a: QsyAnswer) -> QsyAction {
    QsyAction::Send(PeerMsg::QsyAnswer(id, a))
}

fn decline(id: ObjectId, reason: Option<&str>) -> QsyAction {
    answer(id, QsyAnswer::Decline { reason: reason.map(String::from) })
}

fn note(key: &str) -> QsyAction {
    QsyAction::Notify(key.into())
}

impl Qsy {
    pub fn new(role: Role) -> Qsy {
        Qsy::with_windows(role, QsyWindows::default())
    }

    pub fn with_windows(role: Role, windows: QsyWindows) -> Qsy {
        Qsy { role, stage: Stage::Idle, windows, original: None }
    }

    /// When the next `Tick` is due, if a window is running.
    pub fn deadline(&self) -> Option<Instant> {
        match &self.stage {
            Stage::Proposed { deadline, .. }
            | Stage::Offered { deadline, .. }
            | Stage::Agreed { deadline, .. }
            | Stage::Moving { deadline, .. }
            | Stage::FallingBack { deadline, .. } => Some(*deadline),
            _ => None,
        }
    }

    /// The tuning the station falls back to (once it has moved).
    pub fn original(&self) -> Option<&Tuning> {
        self.original.as_ref()
    }

    /// The candidates on the card (empty when idle).
    pub fn candidates(&self) -> &[QsyCandidate] {
        match &self.stage {
            Stage::Proposed { candidates, .. }
            | Stage::Offered { candidates, .. }
            | Stage::Accepted { candidates, .. }
            | Stage::Agreed { candidates, .. }
            | Stage::Moving { candidates, .. } => candidates,
            _ => &[],
        }
    }

    pub fn role(&self) -> Role {
        self.role
    }

    /// A QSY is under way (proposed, offered, agreed or moving).
    pub fn pending(&self) -> bool {
        !matches!(self.stage, Stage::Idle)
    }

    /// Agreed, moving or falling back: the rig is the QSY's (M4 B4).
    pub fn moving(&self) -> bool {
        matches!(self.stage, Stage::Agreed { .. } | Stage::Moving { .. } | Stage::FallingBack { .. })
    }

    fn idle(&mut self) {
        self.stage = Stage::Idle;
    }

    /// The station's own move: the caller calls, the answerer listens.
    fn go(&self) -> QsyAction {
        match self.role {
            Role::Caller => QsyAction::Call,
            Role::Answerer => QsyAction::Listen,
        }
    }

    fn window(&self) -> Duration {
        match self.role {
            Role::Caller => self.windows.recall,
            Role::Answerer => self.windows.recall + self.windows.grace,
        }
    }

    /// Both checks passed: commit. Only the caller disconnects.
    fn agree(
        &mut self,
        id: ObjectId,
        candidates: Vec<QsyCandidate>,
        chosen: u8,
        no_rig: bool,
        now: Instant,
    ) -> Vec<QsyAction> {
        self.stage = Stage::Agreed { id, candidates, chosen, no_rig, deadline: now + self.windows.agreed };
        match self.role {
            Role::Caller => vec![QsyAction::Disconnect],
            Role::Answerer => vec![],
        }
    }

    pub fn on(&mut self, input: QsyInput, now: Instant) -> Vec<QsyAction> {
        match input {
            QsyInput::ProposeAsked { id, candidates, note, gate } => {
                if self.pending() {
                    return vec![QsyAction::Refuse(ALREADY_PENDING.into())];
                }
                if let Gate::Fail(reason) = gate {
                    return vec![QsyAction::Refuse(reason.into())];
                }
                self.stage =
                    Stage::Proposed { id, candidates: candidates.clone(), deadline: now + self.windows.answer };
                vec![QsyAction::Send(PeerMsg::QsyPropose(id, QsyPropose { candidates, note }))]
            }
            QsyInput::ProposalReceived { id, propose } => {
                // Crossed proposals: the caller's wins (final review). The
                // answerer withdraws its own, which the caller declines.
                let crossed = matches!(self.stage, Stage::Proposed { .. }) && self.role == Role::Answerer;
                if self.pending() && !crossed {
                    return vec![decline(id, Some(REASON_PENDING))];
                }
                if propose.candidates.iter().any(|c| c.passband_hz > MAX_PASSBAND_HZ) {
                    // Declined before the operator sees it (M4 B1): no rig takes it.
                    if crossed {
                        self.idle();
                    }
                    return vec![decline(id, Some(REASON_RIG)), note(NOTE_PASSBAND)];
                }
                self.stage = Stage::Offered { id, candidates: propose.candidates, deadline: now + self.windows.answer };
                vec![]
            }
            QsyInput::AnswerAsked { accept, gate } => self.on_answer_asked(accept, gate),
            QsyInput::AnswerReceived { id, answer, gate } => self.on_answer_received(id, answer, gate, now),
            QsyInput::Disconnected { now, original } => self.on_disconnected(now, original),
            QsyInput::RigSet { ok } => self.on_rig_set(ok),
            // A connection in progress always beats a timer (B3), the fall back's too.
            QsyInput::PeerSeen => match self.stage {
                Stage::Moving { .. } | Stage::FallingBack { .. } => {
                    self.idle();
                    vec![QsyAction::Done]
                }
                _ => vec![],
            },
            QsyInput::Tick(t) => self.on_tick(t),
        }
    }

    fn on_answer_asked(&mut self, accept: Option<u8>, gate: Gate) -> Vec<QsyAction> {
        let Stage::Offered { id, candidates, .. } = &self.stage else {
            return vec![QsyAction::Refuse(NOTHING_TO_ANSWER.into())];
        };
        let (id, candidates) = (*id, candidates.clone());
        let Some(index) = accept else {
            self.idle();
            return vec![decline(id, None), QsyAction::Done];
        };
        if usize::from(index) >= candidates.len() {
            return vec![QsyAction::Refuse(NO_SUCH_CANDIDATE.into())];
        }
        if let Gate::Fail(reason) = gate {
            self.idle();
            return vec![decline(id, Some(REASON_RIG)), QsyAction::Refuse(reason.into())];
        }
        self.stage = Stage::Accepted { id, candidates, chosen: index, no_rig: gate == Gate::NoRig };
        vec![answer(id, QsyAnswer::Accept { index })]
    }

    fn on_answer_received(&mut self, id: ObjectId, a: QsyAnswer, gate: Gate, now: Instant) -> Vec<QsyAction> {
        match (&self.stage, a) {
            // Our proposal accepted: check our own gate again, then confirm.
            (Stage::Proposed { id: p, candidates, .. }, QsyAnswer::Accept { index }) if *p == id => {
                let candidates = candidates.clone();
                if usize::from(index) >= candidates.len() {
                    self.idle();
                    return vec![decline(id, Some(REASON_INDEX)), note(NOTE_DECLINED)];
                }
                if let Gate::Fail(reason) = gate {
                    self.idle();
                    tracing::info!("our own rig refused the accepted QSY: {reason}");
                    return vec![decline(id, Some(REASON_RIG)), note(NOTE_OWN_RIG)];
                }
                let mut actions = vec![answer(id, QsyAnswer::Accept { index })];
                actions.extend(self.agree(id, candidates, index, gate == Gate::NoRig, now));
                actions
            }
            // The proposer's confirmation of our accept.
            (Stage::Accepted { id: p, candidates, chosen, no_rig, .. }, QsyAnswer::Accept { index })
                if *p == id && index == *chosen =>
            {
                let (candidates, chosen, no_rig) = (candidates.clone(), *chosen, *no_rig);
                self.agree(id, candidates, chosen, no_rig, now)
            }
            (Stage::Agreed { id: p, .. }, QsyAnswer::Accept { .. }) if *p == id => vec![],
            // An accept for nothing pending (late, or after we withdrew): decline, stay.
            (_, QsyAnswer::Accept { .. }) => vec![decline(id, Some(REASON_LATE))],
            // A decline of what is pending, before anyone has moved.
            (
                Stage::Proposed { id: p, .. }
                | Stage::Offered { id: p, .. }
                | Stage::Accepted { id: p, .. }
                | Stage::Agreed { id: p, .. },
                QsyAnswer::Decline { reason },
            ) if *p == id => {
                let agreed = matches!(self.stage, Stage::Agreed { .. });
                self.idle();
                let key = match reason.as_deref() {
                    Some(REASON_RIG) => NOTE_DECLINED_RIG,
                    Some(REASON_PENDING) => NOTE_DECLINED_PENDING,
                    // The peer's agreed deadline passed first (M4 B3).
                    Some(REASON_TIMEOUT) if agreed => NOTE_ABANDONED,
                    _ => NOTE_DECLINED,
                };
                vec![note(key), QsyAction::Done]
            }
            (_, QsyAnswer::Decline { .. }) => vec![],
        }
    }

    fn on_disconnected(&mut self, now: Instant, original: Option<Tuning>) -> Vec<QsyAction> {
        let (candidates, chosen, no_rig) = match &self.stage {
            // Accepted covers the link dropping before the confirmation
            // arrived: we agreed, so we go (the window brings us back).
            Stage::Agreed { candidates, chosen, no_rig, .. } | Stage::Accepted { candidates, chosen, no_rig, .. } => {
                (candidates.clone(), *chosen, *no_rig)
            }
            Stage::Proposed { .. } | Stage::Offered { .. } => {
                self.idle();
                return vec![QsyAction::Done];
            }
            _ => return vec![],
        };
        self.original = original.clone();
        let target = Tuning::from(&candidates[usize::from(chosen)]);
        let deadline = now + self.window();
        let actions = if no_rig {
            vec![QsyAction::ShowManual(target.clone()), self.go()]
        } else {
            vec![QsyAction::Retune(target.clone())]
        };
        self.stage = Stage::Moving {
            candidates,
            chosen,
            manual: no_rig.then(|| target.clone()),
            target,
            original,
            deadline,
            no_rig,
            retuning: !no_rig,
        };
        actions
    }

    fn on_rig_set(&mut self, ok: bool) -> Vec<QsyAction> {
        let go = self.go();
        match &mut self.stage {
            Stage::Moving { retuning: retuning @ true, target, manual, .. } => {
                *retuning = false;
                if ok {
                    vec![go]
                } else {
                    // The manual path; the window keeps running.
                    *manual = Some(target.clone());
                    vec![QsyAction::ShowManual(target.clone()), go]
                }
            }
            Stage::FallingBack { original, .. } => {
                let original = original.clone();
                self.idle();
                if ok {
                    vec![QsyAction::Done]
                } else {
                    vec![QsyAction::ShowManual(original), QsyAction::Done]
                }
            }
            _ => vec![],
        }
    }

    fn on_tick(&mut self, now: Instant) -> Vec<QsyAction> {
        match &self.stage {
            Stage::Proposed { id, deadline, .. } if now >= *deadline => {
                // Withdrawn: the answerer is told, and a late accept is declined.
                let id = *id;
                self.idle();
                vec![decline(id, Some(REASON_TIMEOUT)), note(NOTE_NO_ANSWER), QsyAction::Done]
            }
            Stage::Offered { id, deadline, .. } if now >= *deadline => {
                let id = *id;
                self.idle();
                vec![decline(id, Some(REASON_TIMEOUT)), note(NOTE_TIMED_OUT), QsyAction::Done]
            }
            Stage::Agreed { id, deadline, .. } if now >= *deadline => {
                // The link never dropped (M4 B3): stand down on both sides, the session goes on.
                let id = *id;
                self.idle();
                vec![decline(id, Some(REASON_TIMEOUT)), note(NOTE_ABANDONED), QsyAction::Done]
            }
            Stage::Moving { deadline, original, no_rig, .. } if now >= *deadline => {
                let (original, no_rig) = (original.clone(), *no_rig);
                let Some(original) = original else {
                    // No reading to come back to (M4 B2): never retune to a guess.
                    self.idle();
                    return vec![note(NOTE_RETURN_BY_HAND), QsyAction::Done];
                };
                if no_rig {
                    self.idle();
                    vec![QsyAction::ShowManual(original), note(NOTE_FELL_BACK), QsyAction::Done]
                } else {
                    self.stage = Stage::FallingBack { original: original.clone(), deadline: now + FALLBACK_LIMIT };
                    vec![QsyAction::Fallback(original), note(NOTE_FELL_BACK)]
                }
            }
            Stage::FallingBack { original, deadline } if now >= *deadline => {
                // The rig never became free for the retune: by hand.
                let original = original.clone();
                self.idle();
                vec![QsyAction::ShowManual(original), QsyAction::Done]
            }
            _ => vec![],
        }
    }

    pub fn view(&self, now: Instant) -> QsyView {
        let left = |d: &Instant| Some(d.saturating_duration_since(now).as_secs_f64().ceil() as u32);
        let cands = |c: &[QsyCandidate]| c.iter().map(QsyCandidateView::from).collect();
        let (stage, candidates, chosen, seconds_left, manual) = match &self.stage {
            Stage::Idle => ("idle", vec![], None, None, None),
            Stage::Proposed { candidates, deadline, .. } => ("proposed", cands(candidates), None, left(deadline), None),
            Stage::Offered { candidates, deadline, .. } => ("offered", cands(candidates), None, left(deadline), None),
            Stage::Accepted { candidates, chosen, .. } => ("accepted", cands(candidates), Some(*chosen), None, None),
            Stage::Agreed { candidates, chosen, .. } => ("agreed", cands(candidates), Some(*chosen), None, None),
            Stage::Moving { candidates, chosen, deadline, manual, .. } => {
                ("moving", cands(candidates), Some(*chosen), left(deadline), manual.clone())
            }
            Stage::FallingBack { .. } => ("fallingBack", vec![], None, None, None),
        };
        QsyView { stage: stage.into(), candidates, chosen, seconds_left, manual }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Duration = Duration::from_secs(1);

    fn cands() -> Vec<QsyCandidate> {
        vec![
            QsyCandidate { freq_hz: 7_105_000, mode: "USB".into(), passband_hz: 2400, name: "40m".into() },
            QsyCandidate { freq_hz: 14_105_000, mode: "USB".into(), passband_hz: 0, name: "20m".into() },
        ]
    }

    fn original() -> Tuning {
        Tuning { freq_hz: 7_074_000, mode: "PKTUSB".into(), passband_hz: None }
    }

    fn target(i: usize) -> Tuning {
        Tuning::from(&cands()[i])
    }

    fn sent(actions: &[QsyAction]) -> Vec<&PeerMsg> {
        actions.iter().filter_map(|a| if let QsyAction::Send(m) = a { Some(m) } else { None }).collect()
    }

    fn disconnects(actions: &[QsyAction]) -> bool {
        actions.contains(&QsyAction::Disconnect)
    }

    fn declined_with(actions: &[QsyAction], reason: &str) -> bool {
        sent(actions)
            .iter()
            .any(|m| matches!(m, PeerMsg::QsyAnswer(_, QsyAnswer::Decline { reason: Some(r) }) if r == reason))
    }

    /// Deliver `actions`' messages to `to`, with `gate` as `to`'s gate.
    fn relay(actions: &[QsyAction], to: &mut Qsy, gate: Gate, now: Instant) -> Vec<QsyAction> {
        let mut out = vec![];
        for m in sent(actions) {
            let input = match m.clone() {
                PeerMsg::QsyPropose(id, propose) => QsyInput::ProposalReceived { id, propose },
                PeerMsg::QsyAnswer(id, answer) => QsyInput::AnswerReceived { id, answer, gate },
                other => panic!("not a QSY message: {other:?}"),
            };
            out.extend(to.on(input, now));
        }
        out
    }

    fn propose(q: &mut Qsy, gate: Gate, now: Instant) -> Vec<QsyAction> {
        q.on(QsyInput::ProposeAsked { id: ObjectId::random(), candidates: cands(), note: None, gate }, now)
    }

    /// Drive both machines to agreement on candidate 0; returns the caller's
    /// and the answerer's actions at their last step.
    fn agree(proposer_is_caller: bool, a: &mut Qsy, b: &mut Qsy, ga: Gate, gb: Gate, t: Instant) -> Vec<QsyAction> {
        let (p, o, gp, go) = if proposer_is_caller { (a, b, ga, gb) } else { (b, a, gb, ga) };
        let prop = propose(p, gp, t);
        relay(&prop, o, go, t);
        let acc = o.on(QsyInput::AnswerAsked { accept: Some(0), gate: go }, t);
        let conf = relay(&acc, p, gp, t);
        let mut last = relay(&conf, o, go, t);
        last.extend(conf);
        last
    }

    fn pair() -> (Qsy, Qsy) {
        (Qsy::new(Role::Caller), Qsy::new(Role::Answerer))
    }

    #[test]
    fn answerer_gate_fail_declines_rig() {
        let (mut a, mut b) = pair();
        let t = Instant::now();
        relay(&propose(&mut a, Gate::Pass, t), &mut b, Gate::Pass, t);
        let acts = b.on(QsyInput::AnswerAsked { accept: Some(0), gate: Gate::Fail("the rig link is down") }, t);
        assert!(declined_with(&acts, REASON_RIG), "{acts:?}");
        assert!(!disconnects(&acts) && !b.pending());
        let back = relay(&acts, &mut a, Gate::Pass, t);
        assert!(!disconnects(&back) && !a.pending(), "{back:?}");
    }

    #[test]
    fn proposer_gate_fail_sends_nothing() {
        let (mut a, _) = pair();
        let acts = propose(&mut a, Gate::Fail("the station is keyed"), Instant::now());
        assert_eq!(acts, vec![QsyAction::Refuse("the station is keyed".into())]);
        assert!(!a.pending());
    }

    #[test]
    fn proposer_regate_fail_declines_and_stays() {
        let (mut a, mut b) = pair();
        let t = Instant::now();
        relay(&propose(&mut a, Gate::Pass, t), &mut b, Gate::Pass, t);
        let acc = b.on(QsyInput::AnswerAsked { accept: Some(0), gate: Gate::Pass }, t);
        let back = relay(&acc, &mut a, Gate::Fail("the station is busy"), t);
        assert!(declined_with(&back, REASON_RIG), "{back:?}");
        assert!(!disconnects(&back) && !a.pending());
        let fin = relay(&back, &mut b, Gate::Pass, t);
        assert!(!disconnects(&fin) && !b.pending(), "{fin:?}");
        assert!(fin.contains(&QsyAction::Notify(NOTE_DECLINED_RIG.into())));
    }

    #[test]
    fn answer_window_expiry_declines_both() {
        let (mut a, mut b) = pair();
        let t = Instant::now();
        relay(&propose(&mut a, Gate::Pass, t), &mut b, Gate::Pass, t);
        assert!(a.on(QsyInput::Tick(t + 59 * S), t + 59 * S).is_empty());
        assert!(b.on(QsyInput::Tick(t + 59 * S), t + 59 * S).is_empty());
        let ea = a.on(QsyInput::Tick(t + 60 * S), t + 60 * S);
        let eb = b.on(QsyInput::Tick(t + 60 * S), t + 60 * S);
        assert!(declined_with(&ea, REASON_TIMEOUT) && ea.contains(&QsyAction::Notify(NOTE_NO_ANSWER.into())));
        assert!(declined_with(&eb, REASON_TIMEOUT) && eb.contains(&QsyAction::Notify(NOTE_TIMED_OUT.into())));
        assert!(!a.pending() && !b.pending());
        assert!(relay(&ea, &mut b, Gate::Pass, t + 61 * S).is_empty());
        assert!(relay(&eb, &mut a, Gate::Pass, t + 61 * S).is_empty());
    }

    #[test]
    fn late_accept_is_declined() {
        let (mut a, mut b) = pair();
        let t = Instant::now();
        relay(&propose(&mut a, Gate::Pass, t), &mut b, Gate::Pass, t);
        a.on(QsyInput::Tick(t + 60 * S), t + 60 * S);
        // b's operator accepts just before its own window closed; it reaches a late.
        let acc = b.on(QsyInput::AnswerAsked { accept: Some(0), gate: Gate::Pass }, t + 59 * S);
        let back = relay(&acc, &mut a, Gate::Pass, t + 61 * S);
        assert!(declined_with(&back, REASON_LATE), "{back:?}");
        assert!(!disconnects(&back) && !a.pending());
        let fin = relay(&back, &mut b, Gate::Pass, t + 62 * S);
        assert!(!disconnects(&fin) && !b.pending());
    }

    #[test]
    fn accept_then_caller_disconnects_answerer_waits() {
        // The answerer (callee) proposes; the caller accepts.
        let (mut a, mut b) = pair();
        let t = Instant::now();
        let prop = propose(&mut b, Gate::Pass, t);
        relay(&prop, &mut a, Gate::Pass, t);
        let acc = a.on(QsyInput::AnswerAsked { accept: Some(0), gate: Gate::Pass }, t);
        assert!(!disconnects(&acc), "the caller waits for the proposer's own check");
        let conf = relay(&acc, &mut b, Gate::Pass, t);
        assert!(!disconnects(&conf), "only the caller disconnects");
        assert!(b.pending());
        let go = relay(&conf, &mut a, Gate::Pass, t);
        assert_eq!(go, vec![QsyAction::Disconnect]);
        assert_eq!(b.view(t).stage, "agreed");
        let moved = b.on(QsyInput::Disconnected { now: t + S, original: Some(original()) }, t + S);
        assert_eq!(moved, vec![QsyAction::Retune(target(0))]);
    }

    #[test]
    fn link_loss_after_accept_still_qsys() {
        let (mut a, mut b) = pair();
        let t = Instant::now();
        relay(&propose(&mut a, Gate::Pass, t), &mut b, Gate::Pass, t);
        let acc = b.on(QsyInput::AnswerAsked { accept: Some(0), gate: Gate::Pass }, t);
        let conf = relay(&acc, &mut a, Gate::Pass, t);
        assert!(disconnects(&conf));
        // The confirmation never reaches b: the link drops first.
        let da = a.on(QsyInput::Disconnected { now: t + S, original: Some(original()) }, t + S);
        let db = b.on(QsyInput::Disconnected { now: t + 2 * S, original: Some(original()) }, t + 2 * S);
        assert_eq!(da, vec![QsyAction::Retune(target(0))]);
        assert_eq!(db, vec![QsyAction::Retune(target(0))]);
        assert_eq!(b.on(QsyInput::RigSet { ok: true }, t + 3 * S), vec![QsyAction::Listen]);
        let end = t + 2 * S + RECALL_WINDOW + LISTEN_GRACE;
        assert!(b.on(QsyInput::Tick(end), end).contains(&QsyAction::Fallback(original())), "not stranded");
    }

    #[test]
    fn one_qsy_at_a_time() {
        let (mut a, mut b) = pair();
        let t = Instant::now();
        let first = propose(&mut a, Gate::Pass, t);
        let PeerMsg::QsyPropose(first_id, _) = sent(&first)[0].clone() else { panic!() };
        assert_eq!(propose(&mut a, Gate::Pass, t), vec![QsyAction::Refuse(ALREADY_PENDING.into())]);
        // b proposes at the same moment: a declines it, and its own stands.
        let theirs = propose(&mut b, Gate::Pass, t);
        let back = relay(&theirs, &mut a, Gate::Pass, t);
        assert!(declined_with(&back, REASON_PENDING), "{back:?}");
        assert_eq!(a.view(t).stage, "proposed");
        assert_eq!(a.view(t).candidates.len(), 2);
        assert!(matches!(&a.stage, Stage::Proposed { id, .. } if *id == first_id));
        // An offered station refuses its own operator's proposal too.
        let (mut c, mut d) = pair();
        relay(&propose(&mut c, Gate::Pass, t), &mut d, Gate::Pass, t);
        assert_eq!(propose(&mut d, Gate::Pass, t), vec![QsyAction::Refuse(ALREADY_PENDING.into())]);
    }

    #[test]
    fn unsettable_candidate_fails_the_gate() {
        let cant = Gate::Fail("With the frequency offset, that is below 0 Hz on the radio's dial");
        let (mut a, mut b) = pair();
        let t = Instant::now();
        let acts = propose(&mut a, cant, t);
        assert!(sent(&acts).is_empty() && matches!(acts[..], [QsyAction::Refuse(_)]));
        relay(&propose(&mut a, Gate::Pass, t), &mut b, Gate::Pass, t);
        let ans = b.on(QsyInput::AnswerAsked { accept: Some(0), gate: cant }, t);
        assert!(declined_with(&ans, REASON_RIG) && !disconnects(&ans));
        let back = relay(&ans, &mut a, Gate::Pass, t);
        assert!(!disconnects(&back));
    }

    fn moving(caller: bool, ga: Gate, gb: Gate) -> (Qsy, Instant) {
        let (mut a, mut b) = pair();
        let t = Instant::now();
        agree(true, &mut a, &mut b, ga, gb, t);
        let mut q = if caller { a } else { b };
        assert_eq!(q.view(t).stage, "agreed");
        let gate = if caller { ga } else { gb };
        let acts = q.on(QsyInput::Disconnected { now: t, original: Some(original()) }, t);
        if gate == Gate::NoRig {
            assert_eq!(acts[0], QsyAction::ShowManual(target(0)));
        } else {
            assert_eq!(acts, vec![QsyAction::Retune(target(0))]);
        }
        (q, t)
    }

    #[test]
    fn caller_calls_until_120s_then_falls_back() {
        let (mut q, t) = moving(true, Gate::Pass, Gate::Pass);
        assert_eq!(q.on(QsyInput::RigSet { ok: true }, t + S), vec![QsyAction::Call]);
        assert!(q.on(QsyInput::Tick(t + 119 * S), t + 119 * S).is_empty());
        let fb = q.on(QsyInput::Tick(t + 120 * S), t + 120 * S);
        assert_eq!(fb, vec![QsyAction::Fallback(original()), QsyAction::Notify(NOTE_FELL_BACK.into())]);
        assert_eq!(q.on(QsyInput::RigSet { ok: true }, t + 121 * S), vec![QsyAction::Done]);
        assert!(!q.pending());
    }

    /// Audit H4: a fall-back retune that never goes out (the rig stays busy)
    /// ends after FALLBACK_LIMIT with the manual note, never "moving" for ever.
    #[test]
    fn a_fall_back_that_never_retunes_gives_up() {
        let (mut q, t) = moving(true, Gate::Pass, Gate::Pass);
        q.on(QsyInput::RigSet { ok: true }, t + S);
        let fb = t + 120 * S;
        assert!(q.on(QsyInput::Tick(fb), fb).contains(&QsyAction::Fallback(original())));
        assert!(q.moving());
        assert_eq!(q.deadline(), Some(fb + FALLBACK_LIMIT), "the fall back has a deadline");
        assert!(q.on(QsyInput::Tick(fb + FALLBACK_LIMIT - S), fb + FALLBACK_LIMIT - S).is_empty());
        let end = q.on(QsyInput::Tick(fb + FALLBACK_LIMIT), fb + FALLBACK_LIMIT);
        assert_eq!(end, vec![QsyAction::ShowManual(original()), QsyAction::Done]);
        assert!(!q.moving() && !q.pending());
    }

    #[test]
    fn answerer_listens_140s_then_falls_back() {
        let (mut q, t) = moving(false, Gate::Pass, Gate::Pass);
        assert_eq!(q.on(QsyInput::RigSet { ok: true }, t + S), vec![QsyAction::Listen]);
        assert!(q.on(QsyInput::Tick(t + 139 * S), t + 139 * S).is_empty());
        assert!(q.on(QsyInput::Tick(t + 140 * S), t + 140 * S).contains(&QsyAction::Fallback(original())));
    }

    #[test]
    fn peer_seen_cancels_fallback() {
        let (mut q, t) = moving(true, Gate::Pass, Gate::Pass);
        q.on(QsyInput::RigSet { ok: true }, t + S);
        assert_eq!(q.on(QsyInput::PeerSeen, t + 30 * S), vec![QsyAction::Done]);
        assert!(!q.pending());
        assert!(q.on(QsyInput::Tick(t + 200 * S), t + 200 * S).is_empty());
    }

    #[test]
    fn rig_fail_shows_manual_and_keeps_timers() {
        let (mut q, t) = moving(true, Gate::Pass, Gate::Pass);
        let acts = q.on(QsyInput::RigSet { ok: false }, t + 2 * S);
        assert_eq!(acts, vec![QsyAction::ShowManual(target(0)), QsyAction::Call]);
        let v = q.view(t + 2 * S);
        assert_eq!((v.manual, v.seconds_left), (Some(target(0)), Some(118)));
        assert!(q.on(QsyInput::Tick(t + 120 * S), t + 120 * S).contains(&QsyAction::Fallback(original())));
    }

    #[test]
    fn no_rig_accepts_with_manual_path() {
        let (mut a, mut b) = pair();
        let t = Instant::now();
        relay(&propose(&mut a, Gate::Pass, t), &mut b, Gate::Pass, t);
        let acc = b.on(QsyInput::AnswerAsked { accept: Some(0), gate: Gate::NoRig }, t);
        assert!(matches!(sent(&acc)[..], [PeerMsg::QsyAnswer(_, QsyAnswer::Accept { index: 0 })]));
        relay(&relay(&acc, &mut a, Gate::Pass, t), &mut b, Gate::NoRig, t);
        let acts = b.on(QsyInput::Disconnected { now: t, original: Some(original()) }, t);
        assert_eq!(acts, vec![QsyAction::ShowManual(target(0)), QsyAction::Listen]);
        assert_eq!(b.view(t).manual, Some(target(0)));
        let end = t + RECALL_WINDOW + LISTEN_GRACE;
        let fb = b.on(QsyInput::Tick(end), end);
        assert!(fb.contains(&QsyAction::ShowManual(original())), "Tune back to the original: {fb:?}");
        assert!(!fb.iter().any(|a| matches!(a, QsyAction::Fallback(_) | QsyAction::Retune(_))));
        assert!(!b.pending());
    }

    #[test]
    fn never_back_to_session_freq_inside_window() {
        let (mut q, t) = moving(false, Gate::Pass, Gate::Pass);
        let mut all = q.on(QsyInput::RigSet { ok: false }, t + S);
        for s in (10..140).step_by(10) {
            all.extend(q.on(QsyInput::Tick(t + s * S), t + s * S));
        }
        assert!(
            !all.iter().any(|a| matches!(a, QsyAction::Fallback(_) | QsyAction::Retune(_) | QsyAction::Done)),
            "{all:?}"
        );
        assert_eq!(q.view(t + 139 * S).stage, "moving");
    }

    #[test]
    fn passband_zero_is_rig_default() {
        assert_eq!(target(1).passband_hz, None);
        assert_eq!(target(0).passband_hz, Some(2400));
    }

    // ---- Final review fixes ----

    #[test]
    fn accept_confirm_after_60s_still_agrees() {
        // A slow link: the proposer's confirmation reaches the answerer more than 60 s after its accept.
        let (mut a, mut b) = pair();
        let t = Instant::now();
        relay(&propose(&mut a, Gate::Pass, t), &mut b, Gate::Pass, t);
        let acc = b.on(QsyInput::AnswerAsked { accept: Some(0), gate: Gate::Pass }, t);
        let conf = relay(&acc, &mut a, Gate::Pass, t + 5 * S);
        assert!(disconnects(&conf));
        let late = t + 90 * S;
        assert!(b.on(QsyInput::Tick(late), late).is_empty(), "an accept waits for the confirm or the session's end");
        assert!(b.pending());
        relay(&conf, &mut b, Gate::Pass, late);
        assert_eq!(b.view(late).stage, "agreed");
        let db = b.on(QsyInput::Disconnected { now: late + S, original: Some(original()) }, late + S);
        assert_eq!(db, vec![QsyAction::Retune(target(0))], "the answerer moves with the caller");
    }

    #[test]
    fn crossed_proposals_the_callers_wins() {
        let (mut a, mut b) = pair();
        let t = Instant::now();
        let pa = propose(&mut a, Gate::Pass, t);
        let PeerMsg::QsyPropose(a_id, _) = sent(&pa)[0].clone() else { panic!() };
        let pb = propose(&mut b, Gate::Pass, t);
        // Each reaches the other while its own is pending.
        let from_a = relay(&pb, &mut a, Gate::Pass, t);
        let from_b = relay(&pa, &mut b, Gate::Pass, t);
        assert!(declined_with(&from_a, REASON_PENDING), "the caller keeps its own: {from_a:?}");
        assert!(sent(&from_b).is_empty(), "the answerer withdraws its own and takes the offer: {from_b:?}");
        // The caller's decline of the withdrawn proposal changes nothing.
        relay(&from_a, &mut b, Gate::Pass, t);
        assert!(matches!(&a.stage, Stage::Proposed { id, .. } if *id == a_id));
        assert!(matches!(&b.stage, Stage::Offered { id, .. } if *id == a_id), "{:?}", b.stage);
        let acc = b.on(QsyInput::AnswerAsked { accept: Some(0), gate: Gate::Pass }, t + S);
        assert!(disconnects(&relay(&acc, &mut a, Gate::Pass, t + S)));
    }

    #[test]
    fn peer_seen_cancels_the_fallback() {
        let (mut a, mut b) = pair();
        let t = Instant::now();
        relay(&propose(&mut a, Gate::Pass, t), &mut b, Gate::Pass, t);
        let acc = b.on(QsyInput::AnswerAsked { accept: Some(0), gate: Gate::Pass }, t);
        relay(&acc, &mut a, Gate::Pass, t);
        a.on(QsyInput::Disconnected { now: t, original: Some(original()) }, t);
        a.on(QsyInput::RigSet { ok: true }, t + S);
        let end = t + RECALL_WINDOW;
        assert!(a.on(QsyInput::Tick(end), end).contains(&QsyAction::Fallback(original())));
        // A re-call already negotiating when the window closed connects.
        assert_eq!(a.on(QsyInput::PeerSeen, end + S), vec![QsyAction::Done]);
        assert!(!a.pending(), "a connection beats the timer");
        assert!(a.on(QsyInput::RigSet { ok: true }, end + 2 * S).is_empty());
    }
    // --- M4: the deferred M3c minors (B1, B2, B3, B8) ---

    #[test]
    fn oversize_passband_declined_with_rig() {
        let (mut a, mut b) = pair();
        let t = Instant::now();
        let mut c = cands();
        c[1].passband_hz = MAX_PASSBAND_HZ + 1;
        let prop =
            a.on(QsyInput::ProposeAsked { id: ObjectId::random(), candidates: c, note: None, gate: Gate::Pass }, t);
        let acts = relay(&prop, &mut b, Gate::Pass, t);
        assert!(declined_with(&acts, REASON_RIG), "{acts:?}");
        assert!(acts.contains(&QsyAction::Notify(NOTE_PASSBAND.into())), "{acts:?}");
        assert!(!b.pending());
        // A passband at the limit is fine.
        let (mut a, mut b) = pair();
        let mut c = cands();
        c[1].passband_hz = MAX_PASSBAND_HZ;
        let prop =
            a.on(QsyInput::ProposeAsked { id: ObjectId::random(), candidates: c, note: None, gate: Gate::Pass }, t);
        assert!(relay(&prop, &mut b, Gate::Pass, t).is_empty());
        assert!(b.pending());
    }

    #[test]
    fn fallback_without_reading_does_not_retune() {
        let (mut a, mut b) = pair();
        let t = Instant::now();
        agree(true, &mut a, &mut b, Gate::Pass, Gate::Pass, t);
        a.on(QsyInput::Disconnected { now: t, original: None }, t);
        a.on(QsyInput::RigSet { ok: true }, t + S);
        let end = t + RECALL_WINDOW;
        let acts = a.on(QsyInput::Tick(end), end);
        assert!(!acts.iter().any(|x| matches!(x, QsyAction::Fallback(_) | QsyAction::Retune(_))), "{acts:?}");
        assert!(acts.contains(&QsyAction::Notify(NOTE_RETURN_BY_HAND.into())), "{acts:?}");
        assert!(acts.contains(&QsyAction::Done));
        assert!(!a.pending());
    }

    #[test]
    fn agreed_deadline_abandons() {
        let (mut a, mut b) = pair();
        let t = Instant::now();
        let last = agree(true, &mut a, &mut b, Gate::Pass, Gate::Pass, t);
        assert!(disconnects(&last));
        assert_eq!(a.deadline(), Some(t + AGREED_DEADLINE));
        let before = t + AGREED_DEADLINE - S;
        assert!(a.on(QsyInput::Tick(before), before).is_empty());
        let end = t + AGREED_DEADLINE;
        let acts = a.on(QsyInput::Tick(end), end);
        assert!(declined_with(&acts, REASON_TIMEOUT), "{acts:?}");
        assert!(acts.contains(&QsyAction::Notify(NOTE_ABANDONED.into())) && acts.contains(&QsyAction::Done));
        assert!(!a.pending() && !disconnects(&acts));
        // The peer, still agreed, is told and stands down too.
        let back = relay(&acts, &mut b, Gate::Pass, end);
        assert!(back.contains(&QsyAction::Notify(NOTE_ABANDONED.into())), "{back:?}");
        assert!(!b.pending());
    }

    #[test]
    fn accepted_then_agreed_also_has_deadline() {
        let (mut a, mut b) = pair();
        let t = Instant::now();
        agree(true, &mut a, &mut b, Gate::Pass, Gate::Pass, t);
        assert_eq!(b.view(t).stage, "agreed");
        assert_eq!(b.deadline(), Some(t + AGREED_DEADLINE));
        let end = t + AGREED_DEADLINE;
        let acts = b.on(QsyInput::Tick(end), end);
        assert!(acts.contains(&QsyAction::Notify(NOTE_ABANDONED.into())), "{acts:?}");
        assert!(!b.pending());
    }

    #[test]
    fn pending_decline_has_its_own_note() {
        let (mut a, _) = pair();
        let t = Instant::now();
        let prop = propose(&mut a, Gate::Pass, t);
        let PeerMsg::QsyPropose(id, _) = sent(&prop)[0].clone() else { panic!() };
        let acts = a.on(
            QsyInput::AnswerReceived {
                id,
                answer: QsyAnswer::Decline { reason: Some(REASON_PENDING.into()) },
                gate: Gate::Pass,
            },
            t,
        );
        assert!(acts.contains(&QsyAction::Notify(NOTE_DECLINED_PENDING.into())), "{acts:?}");
    }

    #[test]
    fn moving_covers_agreed_to_fallback() {
        let (mut a, mut b) = pair();
        let t = Instant::now();
        assert!(!a.moving());
        relay(&propose(&mut a, Gate::Pass, t), &mut b, Gate::Pass, t);
        assert!(!a.moving(), "a proposal alone does not block tuning");
        let acc = b.on(QsyInput::AnswerAsked { accept: Some(0), gate: Gate::Pass }, t);
        relay(&acc, &mut a, Gate::Pass, t);
        assert!(a.moving(), "agreed");
        a.on(QsyInput::Disconnected { now: t, original: Some(original()) }, t);
        assert!(a.moving(), "moving");
        a.on(QsyInput::RigSet { ok: true }, t + S);
        a.on(QsyInput::Tick(t + RECALL_WINDOW), t + RECALL_WINDOW);
        assert!(a.moving(), "falling back");
    }
}
