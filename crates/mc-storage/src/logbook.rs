//! QSO records (drafts become final once) and history search (M3a).

use crate::{message_row, MessageRow, QsoEdit, QsoRow, Result, StorageError, Store, MESSAGE_COLUMNS};
use rusqlite::{params, OptionalExtension};

const QSO_COLUMNS: &str = "id, session_id, peer, start_utc, end_utc, grid, band, freq_hz, freq_source, freq_age_ms,
     bandwidth, tx_modes, rx_modes, rst_sent, rst_rcvd, name, qth, my_power, notes, state,
     rst_rcvd_source, name_source, qth_source";

fn qso_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<QsoRow> {
    Ok(QsoRow {
        id: r.get(0)?,
        session_id: r.get(1)?,
        peer: r.get(2)?,
        start_utc: r.get(3)?,
        end_utc: r.get(4)?,
        grid: r.get(5)?,
        band: r.get(6)?,
        freq_hz: r.get(7)?,
        freq_source: r.get(8)?,
        freq_age_ms: r.get(9)?,
        bandwidth: r.get(10)?,
        tx_modes: r.get(11)?,
        rx_modes: r.get(12)?,
        rst_sent: r.get(13)?,
        rst_rcvd: r.get(14)?,
        name: r.get(15)?,
        qth: r.get(16)?,
        my_power: r.get(17)?,
        notes: r.get(18)?,
        state: r.get(19)?,
        rst_rcvd_source: r.get(20)?,
        name_source: r.get(21)?,
        qth_source: r.get(22)?,
    })
}

/// Escape `\`, `%` and `_` so user text matches literally under `LIKE ... ESCAPE '\'`.
fn like_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        if matches!(c, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

impl Store {
    fn qso(&self, id: &str) -> Result<QsoRow> {
        self.conn
            .query_row(&format!("SELECT {QSO_COLUMNS} FROM qso_records WHERE id = ?1"), params![id], qso_row)
            .optional()?
            .ok_or_else(|| StorageError::QsoNotFound(id.to_string()))
    }

    pub fn create_qso(&mut self, q: &QsoRow) -> Result<()> {
        self.conn.execute(
            &format!(
                "INSERT INTO qso_records ({QSO_COLUMNS})
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20,
                         ?21, ?22, ?23)"
            ),
            params![
                q.id,
                q.session_id,
                q.peer,
                q.start_utc,
                q.end_utc,
                q.grid,
                q.band,
                q.freq_hz,
                q.freq_source,
                q.freq_age_ms,
                q.bandwidth,
                q.tx_modes,
                q.rx_modes,
                q.rst_sent,
                q.rst_rcvd,
                q.name,
                q.qth,
                q.my_power,
                q.notes,
                q.state,
                q.rst_rcvd_source,
                q.name_source,
                q.qth_source
            ],
        )?;
        Ok(())
    }

    /// Apply the `Some` fields of `edit` to a draft. A final record is refused.
    /// A new `freq_hz` replaces the whole frequency reading (band, source and
    /// age too, `None` clearing them): a stale age never outlives its value.
    pub fn update_qso(&mut self, id: &str, edit: &QsoEdit) -> Result<QsoRow> {
        let n = self.conn.execute(
            "UPDATE qso_records SET
               grid = COALESCE(?2, grid),
               band = CASE WHEN ?4 IS NOT NULL THEN ?3 ELSE COALESCE(?3, band) END,
               freq_hz = COALESCE(?4, freq_hz),
               freq_source = CASE WHEN ?4 IS NOT NULL THEN ?5 ELSE COALESCE(?5, freq_source) END,
               freq_age_ms = CASE WHEN ?4 IS NOT NULL THEN ?6 ELSE COALESCE(?6, freq_age_ms) END,
               bandwidth = COALESCE(?7, bandwidth), tx_modes = COALESCE(?8, tx_modes),
               rx_modes = COALESCE(?9, rx_modes),
               rst_sent = CASE WHEN ?10 IS NULL THEN rst_sent ELSE NULLIF(?10, '') END,
               rst_rcvd = CASE WHEN ?11 IS NULL THEN rst_rcvd ELSE NULLIF(?11, '') END,
               name = CASE WHEN ?12 IS NULL THEN name ELSE NULLIF(?12, '') END,
               qth = CASE WHEN ?13 IS NULL THEN qth ELSE NULLIF(?13, '') END,
               rst_rcvd_source = CASE WHEN ?11 IS NOT NULL THEN NULL ELSE rst_rcvd_source END,
               name_source = CASE WHEN ?12 IS NOT NULL THEN NULL ELSE name_source END,
               qth_source = CASE WHEN ?13 IS NOT NULL THEN NULL ELSE qth_source END,
               my_power = CASE WHEN ?14 IS NULL THEN my_power ELSE NULLIF(?14, '') END,
               notes = CASE WHEN ?15 IS NULL THEN notes ELSE NULLIF(?15, '') END
             WHERE id = ?1 AND state = 'draft'",
            params![
                id,
                edit.grid,
                edit.band,
                edit.freq_hz,
                edit.freq_source,
                edit.freq_age_ms,
                edit.bandwidth,
                edit.tx_modes,
                edit.rx_modes,
                edit.rst_sent,
                edit.rst_rcvd,
                edit.name,
                edit.qth,
                edit.my_power,
                edit.notes
            ],
        )?;
        let row = self.qso(id)?;
        if n == 0 {
            return Err(StorageError::QsoFinal(id.to_string()));
        }
        Ok(row)
    }

    /// Fill a draft's empty RST received, name and QTH from a peer's report,
    /// each marked `source` (M3c B6). A field that has a value, typed or
    /// not, is left as it is.
    pub fn fill_qso_from_peer(
        &mut self,
        id: &str,
        rst_rcvd: Option<&str>,
        name: Option<&str>,
        qth: Option<&str>,
        source: &str,
    ) -> Result<QsoRow> {
        self.conn.execute(
            "UPDATE qso_records SET
               rst_rcvd_source = CASE WHEN COALESCE(rst_rcvd, '') = '' AND ?2 IS NOT NULL THEN ?5 ELSE rst_rcvd_source END,
               rst_rcvd = CASE WHEN COALESCE(rst_rcvd, '') = '' AND ?2 IS NOT NULL THEN ?2 ELSE rst_rcvd END,
               name_source = CASE WHEN COALESCE(name, '') = '' AND ?3 IS NOT NULL THEN ?5 ELSE name_source END,
               name = CASE WHEN COALESCE(name, '') = '' AND ?3 IS NOT NULL THEN ?3 ELSE name END,
               qth_source = CASE WHEN COALESCE(qth, '') = '' AND ?4 IS NOT NULL THEN ?5 ELSE qth_source END,
               qth = CASE WHEN COALESCE(qth, '') = '' AND ?4 IS NOT NULL THEN ?4 ELSE qth END
             WHERE id = ?1 AND state = 'draft'",
            params![id, rst_rcvd, name, qth, source],
        )?;
        self.qso(id)
    }

    /// Lock a record against further edits (idempotent).
    pub fn finalise_qso(&mut self, id: &str) -> Result<QsoRow> {
        self.conn.execute("UPDATE qso_records SET state = 'final' WHERE id = ?1", params![id])?;
        self.qso(id)
    }

    /// Stamp the end time on the session's record, once. `None` when there is no
    /// such record or it already has an end time.
    pub fn end_qso_for_session(&mut self, session_id: &str, end_utc: &str) -> Result<Option<QsoRow>> {
        let id: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM qso_records WHERE session_id = ?1 AND end_utc IS NULL
                 ORDER BY start_utc DESC, rowid DESC LIMIT 1",
                params![session_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(id) = id else { return Ok(None) };
        self.conn
            .execute("UPDATE qso_records SET end_utc = ?1 WHERE id = ?2 AND end_utc IS NULL", params![end_utc, id])?;
        Ok(Some(self.qso(&id)?))
    }

    /// Newest first.
    pub fn qsos(&self, limit: u32) -> Result<Vec<QsoRow>> {
        let mut st = self
            .conn
            .prepare(&format!("SELECT {QSO_COLUMNS} FROM qso_records ORDER BY start_utc DESC, rowid DESC LIMIT ?1"))?;
        let rows = st.query_map(params![limit], qso_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The QSO records that began from `from_utc` up to (not including) `to_utc`, oldest first.
    pub fn qsos_between(&self, from_utc: &str, to_utc: &str) -> Result<Vec<QsoRow>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {QSO_COLUMNS} FROM qso_records WHERE start_utc >= ?1 AND start_utc < ?2 ORDER BY start_utc, rowid"
        ))?;
        let rows = st.query_map(params![from_utc, to_utc], qso_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Literal substring search over message bodies and peer callsigns
    /// (ASCII case-insensitive), newest first.
    pub fn search_messages(&self, query: &str, limit: u32) -> Result<Vec<MessageRow>> {
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let pattern = format!("%{}%", like_escape(query));
        let mut st = self.conn.prepare(&format!(
            "SELECT {MESSAGE_COLUMNS} FROM messages
             WHERE body LIKE ?1 ESCAPE '\\' OR peer LIKE ?1 ESCAPE '\\'
             ORDER BY rowid_pk DESC LIMIT ?2"
        ))?;
        let rows = st.query_map(params![pattern, limit], message_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
