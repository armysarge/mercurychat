//! The actor's side of the chat extras (9 Dec 2026): ping (get report), "is
//! typing", reactions and "I'm away". Every frame goes out only to a peer that
//! negotiated `extras/1`; ping uses `info/1`'s SNR request on a short call.

use super::{storage, App};
use crate::app::chat;
use crate::app::contract::{AppError, CommandOk};
use crate::app::events::{AppEvent, SessionDirection, SessionInfo};
use crate::app::extras::{
    AwayView, Decibels, PingWindows, Reactions, AWAY_MINUTES_SETTING, AWAY_TEXT_SETTING, DEFAULT_AWAY_TEXT,
    MAX_AUTO_MINUTES, WEAK_SNR_DB,
};
use crate::app::modem::ModemCmd;
use crate::app::ChatMessage;
use crate::session::PeerMsg;
use mch_protocol::payload::{Away, InfoResponse, InfoWhat, Reaction, REACTIONS};
use mch_protocol::{ObjectId, CAP_EXTRAS, CAP_INFO};
use tokio::time::Instant;

/// Our ping in progress, from the command to its result.
#[derive(Debug)]
pub(in crate::app) struct PingRun {
    peer: String,
    started: Instant,
    /// When the link came up (the answer window runs from here).
    linked: Option<Instant>,
    /// The SNR request we sent, awaiting its answer.
    asked: Option<ObjectId>,
    away: Option<String>,
}

/// Per-app state of the extras.
#[derive(Debug, Default)]
pub(in crate::app) struct ExtrasSide {
    pub(super) windows: PingWindows,
    ping: Option<PingRun>,
    /// "Is typing" went out since our last message on this link.
    typing_sent: bool,
    away: AwayView,
    /// Our reactions on this link that Mercury has not yet reported sent
    /// (its buffer has not been empty since), with our reaction before them
    /// (the one the peer has): put back if the link ends.
    unsent: Vec<(String, ObjectId, Option<String>)>,
}

impl ExtrasSide {
    pub(super) fn new(windows: PingWindows) -> Self {
        ExtrasSide { windows, ..ExtrasSide::default() }
    }
}

fn refused(reason: &'static str, message: &str) -> AppError {
    AppError::Refused { reason, message: message.into() }
}

/// "+6 dB", "−3 dB" (a true minus), as the window shows them.
fn db_text(d: Decibels) -> String {
    let n = d.0.round() as i32;
    if n < 0 {
        format!("−{} dB", -n)
    } else {
        format!("+{n} dB")
    }
}

/// The ping's line in the activity log.
fn ping_note(peer: &str, outcome: &str, they: Option<Decibels>, we: Option<Decibels>, away: Option<&str>) -> String {
    let mut text = match (outcome, they, we) {
        ("report", Some(t), Some(w)) => {
            format!("Ping {peer}: they hear you at {} · you hear them at {}", db_text(t), db_text(w))
        }
        ("report", Some(t), None) => format!("Ping {peer}: they hear you at {}", db_text(t)),
        ("noAnswer", ..) => format!("Ping {peer}: no answer"),
        ("cancelled", ..) => format!("Ping {peer}: cancelled"),
        _ => format!("Ping {peer}: no report"),
    };
    if let Some(a) = away {
        text.push_str(&format!(" · away: {a}"));
    }
    text
}

fn has_extras(s: &SessionInfo) -> bool {
    s.caps.iter().any(|c| c == CAP_EXTRAS)
}

impl App {
    // ---- ping

    /// The call command for `peer`: a ping when our ping is for it.
    pub(super) fn modem_call(&self, peer: mercury_adapter::Callsign) -> Result<(), AppError> {
        let ping = self.extras.ping.as_ref().is_some_and(|p| p.peer.eq_ignore_ascii_case(peer.as_str()));
        self.command_modem(ModemCmd::Call(peer, ping))
    }

    pub(super) fn ping(&mut self, peer: String) -> Result<CommandOk, AppError> {
        // Marked first, so the call command that goes out (now or after the
        // wait for a clear channel) is a ping; taken back if the call is refused.
        self.extras.ping = Some(PingRun {
            peer: peer.to_ascii_uppercase(),
            started: Instant::now(),
            linked: None,
            asked: None,
            away: None,
        });
        match self.place_call(peer) {
            Ok(ok) => Ok(ok),
            Err(e) => {
                self.extras.ping = None;
                Err(e)
            }
        }
    }

    /// How we hear the linked station now, if Mercury says.
    fn we_hear(&self) -> Option<Decibels> {
        self.telemetry.view(Instant::now()).snr_db.map(|r| Decibels(r.value))
    }

    /// End our ping with `outcome`, say so, and hang up if linked.
    fn finish_ping(&mut self, outcome: &str, they: Option<Decibels>) {
        self.end_ping(outcome, they, true);
    }

    /// As `finish_ping`; `stop` false when the link or call has already ended
    /// (nothing more is sent to the modem).
    fn end_ping(&mut self, outcome: &str, they: Option<Decibels>, stop: bool) {
        let Some(run) = self.extras.ping.take() else { return };
        let linked = run.linked.is_some();
        let we = if linked { self.we_hear() } else { None };
        let note = self.discovery.note("ping", ping_note(&run.peer, outcome, they, we, run.away.as_deref()));
        self.emit(AppEvent::PingResult {
            peer: run.peer,
            they_hear_db: they,
            we_hear_db: we,
            away: run.away,
            outcome: outcome.into(),
        });
        self.emit(note);
        if !stop {
            return;
        }
        if linked {
            if let Err(e) = self.command_modem(ModemCmd::Disconnect) {
                tracing::warn!("could not hang up after the ping: {e}");
            }
        } else {
            // Not answered in time: stop the call, or what waits for the channel.
            let _ = self.cancel_waiting_call();
            let _ = self.cancel_held_call();
            if self.in_call() {
                let _ = self.command_modem(ModemCmd::CancelCall);
            }
        }
    }

    /// The next moment a ping window ends.
    pub(super) fn extras_wake(&self) -> Option<Instant> {
        let run = self.extras.ping.as_ref()?;
        let whole = run.started + self.extras.windows.whole;
        Some(match run.linked {
            Some(at) => whole.min(at + self.extras.windows.answer),
            None => whole,
        })
    }

    /// A ping window ended: no answer to the call, or no report on the link.
    pub(super) fn sync_extras(&mut self) {
        let Some(due) = self.extras_wake() else { return };
        if Instant::now() < due {
            return;
        }
        let linked = self.extras.ping.as_ref().is_some_and(|p| p.linked.is_some());
        self.finish_ping(if linked { "noReport" } else { "noAnswer" }, None);
    }

    /// The operator stopped the call (Cancel call, Abort, or the wait for a
    /// clear channel cancelled): an unanswered ping ends here, so its cap can
    /// never stop a later call.
    pub(super) fn extras_call_stopped(&mut self) {
        if self.extras.ping.as_ref().is_some_and(|p| p.linked.is_none()) {
            self.end_ping("cancelled", None, false);
        }
    }

    /// The call failed: a ping in progress got no answer.
    pub(super) fn extras_call_failed(&mut self, peer: &str) {
        if self.extras.ping.as_ref().is_some_and(|p| p.peer.eq_ignore_ascii_case(peer) && p.linked.is_none()) {
            self.finish_ping("noAnswer", None);
        }
    }

    /// A new link. Our ping asks for the report; a station pinging us is told
    /// what we hear; an incoming link hears our away message.
    pub(super) fn extras_session_started(&mut self, s: &SessionInfo) {
        self.extras.typing_sent = false;
        let outgoing = matches!(s.direction, SessionDirection::Outgoing);
        if s.ping && outgoing {
            if let Some(run) = self.extras.ping.as_mut() {
                run.linked = Some(Instant::now());
            }
            if s.caps.iter().any(|c| c == CAP_INFO) {
                match self.ask_info(InfoWhat::Snr) {
                    Ok(id) => {
                        if let Some(run) = self.extras.ping.as_mut() {
                            run.asked = Some(id);
                        }
                    }
                    Err(e) => tracing::warn!("the ping could not ask for a report: {e}"),
                }
            } else {
                self.finish_ping("noReport", None);
            }
        } else if s.ping {
            let we = self.we_hear();
            let text = match we {
                Some(w) => format!("{} pinged you (you hear them at {})", s.peer, db_text(w)),
                None => format!("{} pinged you", s.peer),
            };
            let note = self.discovery.note("ping", text);
            self.emit(AppEvent::PingedBy { peer: s.peer.clone(), we_hear_db: we });
            self.emit(note);
        }
        if !outgoing && self.extras.away.on && has_extras(s) {
            let text = self.away_text();
            if let Err(e) = self.command_modem(ModemCmd::Peer(PeerMsg::Away(Away { text }))) {
                tracing::warn!("could not send the away message: {e}");
            }
        }
    }

    /// The link ended: a ping that was linked and got no report ends here.
    pub(super) fn extras_session_ended(&mut self) {
        self.extras.typing_sent = false;
        for (peer, id, before) in std::mem::take(&mut self.extras.unsent) {
            if let Some(store) = self.chat.as_mut() {
                if let Err(e) = store.set_reaction(&peer, &id.0, true, before.as_deref()) {
                    tracing::warn!("could not take back an unsent reaction: {e}");
                    continue;
                }
            }
            self.emit(AppEvent::Reaction { peer, message_id: id.to_hex(), by_me: true, emoji: before });
        }
        if self.extras.ping.as_ref().is_some_and(|p| p.linked.is_some()) {
            self.end_ping("noReport", None, false);
        }
    }

    /// An information answer: the report our ping asked for ends it.
    pub(super) fn extras_info(&mut self, id: ObjectId, r: &InfoResponse) {
        if self.extras.ping.as_ref().and_then(|p| p.asked) == Some(id) {
            let they = r.snr.as_ref().map(|s| Decibels(s.db));
            self.finish_ping(if they.is_some() { "report" } else { "noReport" }, they);
        }
    }

    // ---- is typing

    /// Send "is typing" once per message, when the link can afford it.
    pub(super) fn typing(&mut self, peer: &str) -> Result<CommandOk, AppError> {
        let Some(s) = self.session.as_ref() else { return Ok(CommandOk::Done) };
        if !s.peer.eq_ignore_ascii_case(peer) || !has_extras(s) || s.ping || self.extras.typing_sent {
            return Ok(CommandOk::Done);
        }
        let now = Instant::now();
        let view = self.telemetry.view(now);
        if view.snr_db.as_ref().is_some_and(|r| r.value < WEAK_SNR_DB) {
            tracing::debug!("is typing not sent: the link is weak");
            return Ok(CommandOk::Done);
        }
        let queued_unsettled =
            self.chat.as_ref().and_then(|c| c.peer_queue_usage(&s.peer).ok()).is_some_and(|(n, _)| n > 0);
        if view.queued_bytes.is_some_and(|b| b > 0) || queued_unsettled {
            tracing::debug!("is typing not sent: something is already on its way");
            return Ok(CommandOk::Done);
        }
        if self.command_modem(ModemCmd::Peer(PeerMsg::Typing)).is_ok() {
            self.extras.typing_sent = true;
        }
        Ok(CommandOk::Done)
    }

    /// Mercury's buffer is empty: what we sent so far has gone out.
    pub(super) fn extras_buffer_empty(&mut self) {
        self.extras.unsent.clear();
    }

    /// Our message to `peer` went into the outbox: the next reply may say "is typing" again.
    pub(super) fn extras_message_sent(&mut self) {
        self.extras.typing_sent = false;
    }

    // ---- reactions

    pub(super) fn react(&mut self, message_id: &str, emoji: Option<String>) -> Result<CommandOk, AppError> {
        // The argument first: a reaction outside the set is refused in any state.
        if emoji.as_deref().is_some_and(|e| !REACTIONS.contains(&e)) {
            return Err(refused("extras.refused.unknownEmoji", "not one of the reactions"));
        }
        let s =
            self.session.as_ref().ok_or_else(|| refused("extras.refused.noLink", "reactions go out during a link"))?;
        if !has_extras(s) {
            return Err(refused("extras.refused.unsupported", "not supported by this station"));
        }
        let peer = s.peer.clone();
        let id = ObjectId::from_hex(message_id)
            .ok_or_else(|| AppError::Validation { errors: chat::field("messageId", "not a message id") })?;
        let store = self.chat_store()?;
        if !store.has_message(&peer, &id.0).map_err(storage)? {
            return Err(AppError::Validation {
                errors: chat::field("messageId", "no such message in this conversation"),
            });
        }
        // What the peer has now, should this one never reach it (audit L14).
        let before = store
            .reactions_for(&peer, &[id.0])
            .map_err(storage)?
            .into_iter()
            .find(|row| row.by_me)
            .map(|row| row.emoji);
        self.command_modem(ModemCmd::Peer(PeerMsg::Reaction(id, Reaction { emoji: emoji.clone() })))?;
        self.chat_store()?.set_reaction(&peer, &id.0, true, emoji.as_deref()).map_err(storage)?;
        if !self.extras.unsent.iter().any(|(p, i, _)| *p == peer && *i == id) {
            self.extras.unsent.push((peer.clone(), id, before));
        }
        self.emit(AppEvent::Reaction { peer, message_id: id.to_hex(), by_me: true, emoji });
        Ok(CommandOk::Done)
    }

    /// Fill the reactions of a page of messages.
    pub(super) fn with_reactions(&self, peer: &str, mut messages: Vec<ChatMessage>) -> Vec<ChatMessage> {
        let Some(store) = self.chat.as_ref() else { return messages };
        let ids: Vec<[u8; 16]> = messages.iter().filter_map(|m| ObjectId::from_hex(&m.id)).map(|i| i.0).collect();
        let Ok(rows) = store.reactions_for(peer, &ids) else { return messages };
        for m in &mut messages {
            let Some(id) = ObjectId::from_hex(&m.id) else { continue };
            let mut r = Reactions::default();
            for row in rows.iter().filter(|row| row.message_id == id.0) {
                if row.by_me {
                    r.mine = Some(row.emoji.clone());
                } else {
                    r.theirs = Some(row.emoji.clone());
                }
            }
            m.reactions = r;
        }
        messages
    }

    // ---- I'm away

    fn away_text(&self) -> String {
        self.store.setting(AWAY_TEXT_SETTING).ok().flatten().unwrap_or_else(|| DEFAULT_AWAY_TEXT.into())
    }

    fn away_minutes(&self) -> u32 {
        self.store.setting(AWAY_MINUTES_SETTING).ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(0)
    }

    pub(super) fn away_settings(&self) -> CommandOk {
        CommandOk::Away { text: self.away_text(), auto_minutes: self.away_minutes() }
    }

    pub(super) fn set_away_settings(&mut self, text: String, auto_minutes: u32) -> Result<CommandOk, AppError> {
        Away { text: text.clone() }
            .validate()
            .map_err(|e| AppError::Validation { errors: chat::field("text", e.to_string()) })?;
        if auto_minutes > MAX_AUTO_MINUTES {
            return Err(AppError::Validation {
                errors: chat::field("autoMinutes", format!("at most {MAX_AUTO_MINUTES} minutes")),
            });
        }
        self.store.set_setting(AWAY_TEXT_SETTING, &text).map_err(storage)?;
        self.store.set_setting(AWAY_MINUTES_SETTING, &auto_minutes.to_string()).map_err(storage)?;
        Ok(self.away_settings())
    }

    pub(super) fn set_away(&mut self, on: bool, auto: bool) -> Result<CommandOk, AppError> {
        self.extras.away = AwayView { on, auto: on && auto };
        self.emit(AppEvent::Away { away: self.extras.away });
        Ok(CommandOk::Done)
    }

    pub(super) fn away_view(&self) -> AwayView {
        self.extras.away
    }

    // ---- from the peer

    pub(super) fn on_peer_extras(&mut self, m: PeerMsg) {
        let Some(peer) = self.session.as_ref().map(|s| s.peer.clone()) else { return };
        match m {
            PeerMsg::Typing => self.emit(AppEvent::PeerTyping { peer }),
            PeerMsg::Reaction(id, r) => {
                let known = self.chat.as_ref().and_then(|c| c.has_message(&peer, &id.0).ok()).unwrap_or(false);
                if !known {
                    tracing::debug!("ignoring a reaction to a message we do not have ({id})");
                    return;
                }
                if let Some(store) = self.chat.as_mut() {
                    if let Err(e) = store.set_reaction(&peer, &id.0, false, r.emoji.as_deref()) {
                        tracing::warn!("could not store the peer's reaction: {e}");
                        return;
                    }
                }
                self.emit(AppEvent::Reaction { peer, message_id: id.to_hex(), by_me: false, emoji: r.emoji });
            }
            PeerMsg::Away(a) => {
                if let Some(run) = self.extras.ping.as_mut() {
                    run.away = Some(a.text.clone());
                }
                self.emit(AppEvent::PeerAway { peer, text: a.text });
            }
            _ => {}
        }
    }
}
