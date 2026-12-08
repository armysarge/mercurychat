//! The station ID after every link (station-id design, 8 Dec 2026): the
//! actor's side of [`StationId`]. A link comes up at Mercury's CONNECTED and
//! ends when the modem leaves it for any other state, whatever the session
//! did, since both stations transmitted. The ID owed then goes through the
//! broadcast path once nothing else holds the modem, or gives up.
//!
//! [`StationId`]: crate::app::StationId

use super::App;
use crate::app::broadcast::BroadcastKind;
use crate::app::channel::span;
use crate::app::events::{AppEvent, ModemState};
use crate::app::station_id::payload;
use tokio::time::Instant;

/// Mercury has a link up: connected, negotiating our session, or ending it.
fn in_link(state: ModemState) -> bool {
    matches!(state, ModemState::Negotiating | ModemState::Connected | ModemState::Draining)
}

impl App {
    /// The modem went from `before` to `state`: a link may have come up or
    /// ended. Only our own hang-up or abort drains a link.
    pub(super) fn station_id_link(&mut self, before: ModemState, state: ModemState) {
        let now = Instant::now();
        if !in_link(before) && matches!(state, ModemState::Negotiating | ModemState::Connected) {
            if self.station_id.link_up(now) {
                let why = "station ID dropped: a new link came up, and its end will identify";
                let line = self.discovery.note("broadcast", why);
                self.emit(line);
            }
        } else if in_link(before) && !in_link(state) {
            self.station_id.link_down(before == ModemState::Draining, now);
        }
    }

    /// The station changed: its link and the ID owed are forgotten.
    pub(super) fn station_id_reset(&mut self) {
        if self.station_id.reset() {
            let line = self.discovery.note("broadcast", "station ID dropped: the station changed");
            self.emit(line);
        }
    }

    /// After every turn: the ID owed gives up, or goes once nothing else
    /// holds the modem; then the view, if it changed.
    pub(super) fn sync_station_id(&mut self) {
        let now = Instant::now();
        if self.station_id.expire(now) {
            let within = span(self.station_id.timing().gives_up);
            let why = format!("not sent: the modem was not free to send it within {within}");
            let _ = self.refuse_broadcast(BroadcastKind::Id, why); // published and logged
        } else if self.station_id.due(now) && !self.id_held() {
            if let Some(p) = self.active_profile() {
                self.station_id.taken();
                // A refusal that still comes is published and logged.
                let _ = self.send_broadcast(BroadcastKind::Id, payload(&p.callsign));
            }
        }
        let view = self.station_id.view();
        if view != self.station_id_shown {
            self.station_id_shown = view.clone();
            self.emit(AppEvent::StationId { view });
        }
    }

    /// Something else has the modem now: a call or a link, a broadcast
    /// awaiting its outcome, a transmission waiting for a clear channel,
    /// Tune, a switch to data mode, or a QSY. The ID waits its turn.
    fn id_held(&self) -> bool {
        !matches!(self.modem, ModemState::Ready | ModemState::Listening)
            || self.broadcasts.busy()
            || self.wait.is_some()
            || self.rig.tune.active
            || self.tx_held()
            || self.qsy_owns_rig().is_err()
    }
}
