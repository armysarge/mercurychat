//! One transmission waiting for a clear channel (wait-for-clear design,
//! 7 Dec 2026). What the operator starts while Mercury says BUSY goes once
//! the channel has been clear for the settle time, or at once by Send now.
//! Cancel, a change of modem state or of station, or the limit drops it.
//! Only one waits at a time: anything else started meanwhile is refused.

use super::{conflict, App};
use crate::app::broadcast::{BroadcastKind, GateRefusal};
use crate::app::channel::{span, utc_in, TxWaitView, WaitKind};
use crate::app::contract::{AppError, CommandOk};
use crate::app::events::{AppEvent, ModemState};
use crate::app::modem::ModemCmd;
use mc_storage::now_utc;
use mercury_adapter::Callsign;
use tokio::time::Instant;

/// What waits for the channel.
pub(super) enum Waiting {
    /// A call, shown as Calling meanwhile; `before` is the idle state it
    /// returns to if it is not made.
    Call {
        peer: Callsign,
        before: ModemState,
    },
    Broadcast {
        kind: BroadcastKind,
        payload: Vec<u8>,
    },
    /// Mercury's tuning carrier.
    Tune,
}

impl Waiting {
    fn kind(&self) -> WaitKind {
        match self {
            Waiting::Call { .. } => WaitKind::Call,
            Waiting::Broadcast { kind, .. } => WaitKind::of(*kind),
            Waiting::Tune => WaitKind::Tune,
        }
    }

    fn peer(&self) -> Option<String> {
        match self {
            Waiting::Call { peer, .. } => Some(peer.as_str().to_string()),
            Waiting::Broadcast { .. } | Waiting::Tune => None,
        }
    }
}

pub(super) struct TxWait {
    pub(super) what: Waiting,
    gives_up: Instant,
    view: TxWaitView,
}

/// How a wait ends with nothing sent.
enum Unsent {
    /// Cancel, CancelCall or Abort.
    Cancelled,
    /// The channel stayed busy past the limit.
    GaveUp,
    /// The station or the modem moved on: why, in plain words.
    Dropped(String),
}

fn nothing_waits() -> AppError {
    conflict("nothing is waiting for a clear channel".into())
}

impl App {
    /// Send `what` as soon as the channel allows: at once if it does now,
    /// else it waits (one at a time).
    pub(super) fn send_when_clear(&mut self, what: Waiting) -> Result<(), AppError> {
        if let Some(why) = self.waiting_refusal() {
            return Err(match what {
                Waiting::Broadcast { kind, .. } => self.refuse_broadcast(kind, why),
                Waiting::Call { .. } | Waiting::Tune => conflict(why),
            });
        }
        let now = Instant::now();
        if self.channel.send_at(now).is_some_and(|at| at <= now) {
            return self.send_waiting(what);
        }
        let limit = self.channel.timing().limit;
        let kind = what.kind();
        let view = TxWaitView { what: kind, peer: what.peer(), since_utc: now_utc(), gives_up_utc: utc_in(limit) };
        self.wait = Some(TxWait { what, gives_up: now + limit, view });
        self.emit_wait();
        let line = self.discovery.note("busy", format!("{} is waiting for a clear channel", kind.text()));
        self.emit(line);
        Ok(())
    }

    /// Ignore busy has run out; the channel allows what waits, or it has
    /// waited too long.
    pub(super) fn sync_wait(&mut self) {
        let now = Instant::now();
        if self.channel.expire_ignore(now) {
            self.ignore_ended();
        }
        let Some(w) = &self.wait else { return };
        let gives_up = w.gives_up;
        if self.channel.send_at(now).is_some_and(|at| at <= now) {
            if let Some(w) = self.take_wait() {
                let _ = self.release_wait(w.what, false); // a refusal is already published and logged
            }
        } else if now >= gives_up {
            if let Some(w) = self.take_wait() {
                self.end_unsent(w.what, Unsent::GaveUp);
            }
        }
    }

    /// When the actor must look again: the channel may allow what waits, it
    /// gives up, or Ignore busy runs out.
    pub(super) fn wait_wake(&self) -> Option<Instant> {
        let waiting = self
            .wait
            .as_ref()
            .map(|w| self.channel.send_at(Instant::now()).map_or(w.gives_up, |at| at.min(w.gives_up)));
        [waiting, self.channel.wake()].into_iter().flatten().min()
    }

    /// Ignore busy on, for [`WaitTiming::ignore_for`] (again from now if it
    /// was on), or off. What waits goes in this turn's [`App::sync_wait`].
    ///
    /// [`WaitTiming::ignore_for`]: crate::app::WaitTiming::ignore_for
    pub(super) fn set_ignore_busy(&mut self, on: bool) -> Result<CommandOk, AppError> {
        if !on {
            self.end_ignore();
            return Ok(CommandOk::Done);
        }
        if !self.modem_opts.busy_detect {
            return Err(conflict("Listen before transmit is off: nothing waits for the channel".into()));
        }
        if !self.attached() {
            return Err(conflict("no modem is attached".into()));
        }
        self.channel.set_ignore(true, Instant::now());
        self.emit(AppEvent::IgnoreBusy { until_utc: self.channel.ignore_until_utc() });
        let line = self.discovery.note("busy", format!("busy ignored for {}", span(self.channel.timing().ignore_for)));
        self.emit(line);
        Ok(CommandOk::Done)
    }

    /// Ignore busy off, if it was on (a profile switch, the detector off).
    pub(super) fn end_ignore(&mut self) {
        if self.channel.ignore_until_utc().is_some() {
            self.channel.set_ignore(false, Instant::now());
            self.ignore_ended();
        }
    }

    fn ignore_ended(&mut self) {
        self.emit(AppEvent::IgnoreBusy { until_utc: None });
        let line = self.discovery.note("busy", "busy no longer ignored");
        self.emit(line);
    }

    /// Send now: what waits goes at once, with the channel busy.
    pub(super) fn send_now(&mut self) -> Result<CommandOk, AppError> {
        let w = self.take_wait().ok_or_else(nothing_waits)?;
        self.release_wait(w.what, true).map(|_| CommandOk::Done)
    }

    /// Cancel: what waits is not sent, now or later.
    pub(super) fn cancel_wait(&mut self) -> Result<CommandOk, AppError> {
        let w = self.take_wait().ok_or_else(nothing_waits)?;
        self.end_unsent(w.what, Unsent::Cancelled);
        Ok(CommandOk::Done)
    }

    /// CancelCall or Abort on a call waiting for the channel; false if no
    /// call waits.
    pub(super) fn cancel_waiting_call(&mut self) -> bool {
        self.cancel_waiting(WaitKind::Call)
    }

    /// Tune off on a Tune waiting for the channel; false if none waits.
    pub(super) fn cancel_waiting_tune(&mut self) -> bool {
        self.cancel_waiting(WaitKind::Tune)
    }

    fn cancel_waiting(&mut self, what: WaitKind) -> bool {
        if self.wait.as_ref().is_none_or(|w| w.view.what != what) {
            return false;
        }
        self.cancel_wait().is_ok()
    }

    /// The idle state a waiting call goes back to if it is not made.
    pub(super) fn waiting_call_returns_to(&mut self, state: ModemState) {
        if let Some(TxWait { what: Waiting::Call { before, .. }, .. }) = &mut self.wait {
            *before = state;
        }
    }

    /// Why another transmission cannot start: one is waiting.
    pub(super) fn waiting_refusal(&self) -> Option<String> {
        self.wait.as_ref().map(|w| format!("not sent: {} is waiting for a clear channel", w.view.what.text()))
    }

    /// The modem moved on: what waits no longer can. A waiting call shows as
    /// Calling; a waiting broadcast or Tune needs the modem idle.
    pub(super) fn wait_state_changed(&mut self, state: ModemState) {
        let Some(w) = &self.wait else { return };
        let broadcast = matches!(w.what, Waiting::Broadcast { .. });
        let keeps = match w.what {
            Waiting::Call { .. } => state == ModemState::Calling,
            Waiting::Broadcast { .. } | Waiting::Tune => matches!(state, ModemState::Ready | ModemState::Listening),
        };
        if keeps {
            return;
        }
        let why = match state {
            ModemState::Negotiating | ModemState::Connected => "a call came in".to_string(),
            other if broadcast => GateRefusal::NotIdle(other).message().trim_start_matches("not sent: ").to_string(),
            other => format!("the modem is {}", format!("{other:?}").to_lowercase()),
        };
        self.drop_wait(&why);
    }

    /// Drop what waits, saying why in plain words ("the station changed").
    pub(super) fn drop_wait(&mut self, why: &str) {
        if let Some(w) = self.take_wait() {
            self.end_unsent(w.what, Unsent::Dropped(why.to_string()));
        }
    }

    pub(super) fn wait_view(&self) -> Option<TxWaitView> {
        self.wait.as_ref().map(|w| w.view.clone())
    }

    fn take_wait(&mut self) -> Option<TxWait> {
        let w = self.wait.take()?;
        self.emit_wait();
        Some(w)
    }

    fn emit_wait(&mut self) {
        self.emit(AppEvent::TxWait { wait: self.wait_view() });
    }

    /// What waited may go: what can have changed meanwhile is checked again.
    /// `busy`: by Send now, with the channel busy.
    fn release_wait(&mut self, what: Waiting, busy: bool) -> Result<(), AppError> {
        let kind = what.kind();
        let sent = match what {
            Waiting::Broadcast { kind, payload } => {
                let len = (kind != BroadcastKind::Cq).then_some(payload.len());
                match self.broadcast_checks(len) {
                    Err(why) => Err(self.refuse_broadcast(kind, why)),
                    Ok(()) => self.refuse_if_port_silent(kind).and_then(|_| self.dispatch_broadcast(kind, payload)),
                }
                .inspect_err(|_| self.forget_message(kind))
            }
            Waiting::Call { peer, before } => {
                if self.command_modem(ModemCmd::Call(peer.clone())).is_err() {
                    let reason = "the modem is not accepting commands".to_string();
                    self.call_unseen = false;
                    self.set_modem(before, None);
                    self.emit(AppEvent::CallFailed { peer: peer.as_str().to_string(), reason: reason.clone() });
                    Err(conflict(reason))
                } else {
                    Ok(())
                }
            }
            // Taken from the slot already, so the rig gate sees the station idle.
            Waiting::Tune => {
                let started = self.tune_checks().and_then(|_| self.start_tune().map(|_| ()));
                if let Err(e) = &started {
                    let line = self.discovery.note("rig", format!("Tune not started: {e}"));
                    self.emit(line);
                }
                started
            }
        };
        if sent.is_ok() && busy {
            let did = if kind == WaitKind::Tune { "started" } else { "sent" };
            let line = self.discovery.note("busy", format!("{} {did} with the channel busy (Send now)", kind.text()));
            self.emit(line);
        }
        sent
    }

    /// Send what passed every check, the channel allowing it at once.
    fn send_waiting(&mut self, what: Waiting) -> Result<(), AppError> {
        match what {
            Waiting::Broadcast { kind, payload } => self.dispatch_broadcast(kind, payload),
            Waiting::Call { peer, .. } => self.command_modem(ModemCmd::Call(peer)),
            Waiting::Tune => self.start_tune().map(|_| ()),
        }
    }

    /// What waited is not sent: published and logged.
    fn end_unsent(&mut self, what: Waiting, how: Unsent) {
        let stayed_busy = format!("the channel stayed busy for {}", span(self.channel.timing().limit));
        match what {
            Waiting::Broadcast { kind, .. } => {
                let why = match how {
                    Unsent::Cancelled => "cancelled".to_string(),
                    Unsent::GaveUp => stayed_busy,
                    Unsent::Dropped(why) => why,
                };
                self.forget_message(kind);
                let _ = self.refuse_broadcast(kind, format!("not sent: {why}"));
            }
            Waiting::Call { peer, before } => {
                self.call_unseen = false;
                let why = match how {
                    // Back to idle, as a call cancelled before it went out.
                    Unsent::Cancelled => return self.set_modem(before, None),
                    Unsent::GaveUp => stayed_busy,
                    // The modem has moved on already.
                    Unsent::Dropped(why) => {
                        let line = self.discovery.note("busy", format!("call to {} not made: {why}", peer.as_str()));
                        return self.emit(line);
                    }
                };
                self.set_modem(before, None);
                let line = self.discovery.note("busy", format!("call to {} not made: {why}", peer.as_str()));
                self.emit(line);
                self.emit(AppEvent::CallFailed { peer: peer.as_str().to_string(), reason: why });
                self.qsy_call_failed();
            }
            Waiting::Tune => {
                let why = match how {
                    Unsent::Cancelled => "cancelled".to_string(),
                    Unsent::GaveUp => stayed_busy,
                    Unsent::Dropped(why) => why,
                };
                let line = self.discovery.note("rig", format!("Tune not started: {why}"));
                self.emit(line);
            }
        }
    }

    /// A broadcast message that will not go is never reported as sent.
    fn forget_message(&mut self, kind: BroadcastKind) {
        if kind == BroadcastKind::Message {
            self.pending_message = None;
        }
    }
}
