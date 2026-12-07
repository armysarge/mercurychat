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
use mc_storage::now_utc;
use tokio::time::Instant;

/// What waits for the channel.
pub(super) enum Waiting {
    Broadcast { kind: BroadcastKind, payload: Vec<u8> },
}

impl Waiting {
    fn kind(&self) -> WaitKind {
        match self {
            Waiting::Broadcast { kind, .. } => WaitKind::of(*kind),
        }
    }
}

pub(super) struct TxWait {
    pub(super) what: Waiting,
    gives_up: Instant,
    view: TxWaitView,
}

fn nothing_waits() -> AppError {
    conflict("nothing is waiting for a clear channel".into())
}

impl App {
    /// Send `what` as soon as the channel allows: at once if it does now,
    /// else it waits (one at a time).
    pub(super) fn send_when_clear(&mut self, what: Waiting) -> Result<(), AppError> {
        if let Some(why) = self.waiting_refusal() {
            return Err(self.refuse_waiting(what, why));
        }
        let now = Instant::now();
        if self.channel.send_at(now).is_some_and(|at| at <= now) {
            return self.send_waiting(what);
        }
        let limit = self.channel.timing().limit;
        let kind = what.kind();
        let view = TxWaitView { what: kind, peer: None, since_utc: now_utc(), gives_up_utc: utc_in(limit) };
        self.wait = Some(TxWait { what, gives_up: now + limit, view });
        self.emit_wait();
        let line = self.discovery.note("busy", format!("{} is waiting for a clear channel", kind.text()));
        self.emit(line);
        Ok(())
    }

    /// The channel allows what waits, or it has waited too long.
    pub(super) fn sync_wait(&mut self) {
        let Some(w) = &self.wait else { return };
        let now = Instant::now();
        let gives_up = w.gives_up;
        if self.channel.send_at(now).is_some_and(|at| at <= now) {
            if let Some(w) = self.take_wait() {
                let _ = self.release_wait(w.what, false); // a refusal is already published and logged
            }
        } else if now >= gives_up {
            let why = format!("not sent: the channel stayed busy for {}", span(self.channel.timing().limit));
            self.drop_wait(&why);
        }
    }

    /// When the actor must look again: the channel may allow it, or it gives up.
    pub(super) fn wait_wake(&self) -> Option<Instant> {
        let w = self.wait.as_ref()?;
        Some(self.channel.send_at(Instant::now()).map_or(w.gives_up, |at| at.min(w.gives_up)))
    }

    /// Send now: what waits goes at once, with the channel busy.
    pub(super) fn send_now(&mut self) -> Result<CommandOk, AppError> {
        let w = self.take_wait().ok_or_else(nothing_waits)?;
        self.release_wait(w.what, true).map(|_| CommandOk::Done)
    }

    /// Cancel: what waits is not sent, now or later.
    pub(super) fn cancel_wait(&mut self) -> Result<CommandOk, AppError> {
        if self.wait.is_none() {
            return Err(nothing_waits());
        }
        self.drop_wait("not sent: cancelled");
        Ok(CommandOk::Done)
    }

    /// Why another transmission cannot start: one is waiting.
    pub(super) fn waiting_refusal(&self) -> Option<String> {
        self.wait.as_ref().map(|w| format!("not sent: {} is waiting for a clear channel", w.view.what.text()))
    }

    /// The modem moved on: what waits no longer can.
    pub(super) fn wait_state_changed(&mut self, state: ModemState) {
        if self.wait.is_none() || matches!(state, ModemState::Ready | ModemState::Listening) {
            return;
        }
        let why = match state {
            ModemState::Negotiating | ModemState::Connected => "not sent: a call came in".to_string(),
            other => GateRefusal::NotIdle(other).message(),
        };
        self.drop_wait(&why);
    }

    /// Drop what waits, saying why.
    pub(super) fn drop_wait(&mut self, why: &str) {
        if let Some(w) = self.take_wait() {
            let _ = self.refuse_waiting(w.what, why.to_string());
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
        };
        if sent.is_ok() && busy {
            let line = self.discovery.note("busy", format!("{} sent with the channel busy (Send now)", kind.text()));
            self.emit(line);
        }
        sent
    }

    /// Send what passed every check.
    fn send_waiting(&mut self, what: Waiting) -> Result<(), AppError> {
        match what {
            Waiting::Broadcast { kind, payload } => self.dispatch_broadcast(kind, payload),
        }
    }

    /// Refuse `what`, published and logged.
    fn refuse_waiting(&mut self, what: Waiting, why: String) -> AppError {
        match what {
            Waiting::Broadcast { kind, .. } => {
                self.forget_message(kind);
                self.refuse_broadcast(kind, why)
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
