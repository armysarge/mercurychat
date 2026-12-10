//! Whether the station is idle enough to install an update (U1, 9 Dec 2026).
//! The shell asks before "Install now" and at quit: installing restarts the
//! app, which would cut a link, drop a waiting send or a transmission, or
//! miss a beacon about to go. The answer is an i18n key the window shows.

use super::App;
use crate::app::rig::Activity;
use crate::app::ModemState;
use std::time::Duration;
use tokio::time::Instant;

/// A beacon due within this long blocks an install.
const BEACON_SOON: Duration = Duration::from_secs(5 * 60);

impl App {
    /// Why an update may not be installed now, checked in this order; `None`
    /// when the station is idle enough.
    pub(super) fn update_blocker(&self) -> Option<&'static str> {
        let linked = matches!(
            self.modem,
            ModemState::Calling
                | ModemState::Negotiating
                | ModemState::Connected
                | ModemState::Draining
                | ModemState::Recovering
        );
        // A call held for a clear channel is Calling too.
        let activity = self.activity();
        if linked || self.session.is_some() || activity == Activity::Calling {
            return Some("updates.blocked.link");
        }
        if self.wait.is_some() {
            return Some("updates.blocked.waiting");
        }
        if activity == Activity::Tuning {
            return Some("updates.blocked.tuning");
        }
        // A CQ, beacon or message held or in flight, or Mercury keyed.
        if self.rig.policy.mercury_keyed() || activity == Activity::Broadcasting {
            return Some("updates.blocked.transmitting");
        }
        let soon = Instant::now() + BEACON_SOON;
        if self.beacon.sched.deadline().is_some_and(|at| at <= soon) {
            return Some("updates.blocked.beaconSoon");
        }
        None
    }
}
