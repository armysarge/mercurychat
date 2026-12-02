//! The stations for the Map page: callsigns heard and contacted in a time
//! window, each with the locator it gave, so the page can place a pin from the
//! locator's centre. A station with no locator is counted but not placed.

use mc_storage::{HeardRow, QsoRow};
use serde::Serialize;
use std::collections::BTreeMap;
use ts_rs::TS;

/// One callsign in the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MapStation {
    pub callsign: String,
    /// The Maidenhead locator it gave, from the most recent time it gave one.
    pub grid: Option<String>,
    /// `heard`, or `qso` when it was contacted in the window.
    pub source: String,
    /// The latest time in the window (UTC).
    pub last_utc: String,
    /// Times heard or contacted in the window.
    #[ts(type = "number")]
    pub count: u32,
}

/// A locator worth placing: 4, 6 or 8 characters, as Maidenhead writes them.
fn locator(g: Option<&str>) -> Option<String> {
    let g = g?.trim();
    crate::psk::valid_locator(g).then(|| format!("{}{}", g[..2].to_uppercase(), g[2..].to_lowercase()))
}

/// Heard observations and QSO records merged by callsign, newest first.
pub fn merge(heard: &[HeardRow], qsos: &[QsoRow]) -> Vec<MapStation> {
    let mut by: BTreeMap<String, MapStation> = BTreeMap::new();
    let mut note = |call: &str, grid: Option<String>, source: &str, at: &str| {
        let e = by.entry(call.to_string()).or_insert_with(|| MapStation {
            callsign: call.to_string(),
            grid: None,
            source: "heard".into(),
            last_utc: String::new(),
            count: 0,
        });
        e.count = e.count.saturating_add(1);
        // The grid of the latest time one was given.
        if grid.is_some() && (e.grid.is_none() || at >= e.last_utc.as_str()) {
            e.grid = grid;
        }
        if at > e.last_utc.as_str() {
            e.last_utc = at.to_string();
        }
        if source == "qso" {
            e.source = "qso".into();
        }
    };
    for h in heard {
        note(&h.callsign, locator(h.grid.as_deref()), "heard", &h.observed_utc);
    }
    for q in qsos {
        note(&q.peer, locator(q.grid.as_deref()), "qso", &q.start_utc);
    }
    let mut out: Vec<MapStation> = by.into_values().collect();
    out.sort_by(|a, b| b.last_utc.cmp(&a.last_utc).then_with(|| a.callsign.cmp(&b.callsign)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(call: &str, at: &str, grid: Option<&str>) -> HeardRow {
        HeardRow {
            id: 0,
            callsign: call.into(),
            observed_utc: at.into(),
            kind: "beacon".into(),
            bandwidth: None,
            grid: grid.map(Into::into),
            caps: None,
            snr_db: None,
            snr_source: None,
            freq_hz: None,
            freq_source: None,
            freq_age_ms: None,
        }
    }

    fn qso(peer: &str, at: &str, grid: Option<&str>) -> QsoRow {
        QsoRow {
            id: "q".into(),
            session_id: None,
            peer: peer.into(),
            start_utc: at.into(),
            end_utc: None,
            grid: grid.map(Into::into),
            band: None,
            freq_hz: None,
            freq_source: None,
            freq_age_ms: None,
            bandwidth: None,
            tx_modes: None,
            rx_modes: None,
            rst_sent: None,
            rst_rcvd: None,
            name: None,
            qth: None,
            my_power: None,
            notes: None,
            state: "draft".into(),
            rst_rcvd_source: None,
            name_source: None,
            qth_source: None,
        }
    }

    #[test]
    fn heard_and_contacted_stations_are_merged_by_callsign_newest_first() {
        let heard_rows = [
            heard("ZS6PEER", "2026-12-02T08:00:00.000Z", Some("KG33")),
            heard("ZS6PEER", "2026-12-02T09:00:00.000Z", None),
            heard("DL1ABC", "2026-12-02T10:00:00.000Z", Some("jo62kn")),
        ];
        let qso_rows = [qso("ZS6PEER", "2026-12-02T11:00:00.000Z", Some("KG44"))];
        let m = merge(&heard_rows, &qso_rows);
        assert_eq!(m.iter().map(|s| s.callsign.as_str()).collect::<Vec<_>>(), ["ZS6PEER", "DL1ABC"]);
        let zs = &m[0];
        assert_eq!(
            (zs.source.as_str(), zs.count, zs.grid.as_deref()),
            ("qso", 3, Some("KG44")),
            "the latest locator given wins"
        );
        assert_eq!(m[1].grid.as_deref(), Some("JO62kn"), "written the Maidenhead way");
        assert_eq!(m[1].source, "heard");
    }

    #[test]
    fn a_locator_that_is_not_one_is_not_placed() {
        let m = merge(&[heard("ZS6PEER", "2026-12-02T08:00:00.000Z", Some("hello"))], &[]);
        assert_eq!(m[0].grid, None);
        assert_eq!(m[0].count, 1);
    }
}
