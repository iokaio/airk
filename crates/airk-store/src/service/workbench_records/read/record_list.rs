// SPDX-License-Identifier: Apache-2.0
//! A bounded ordered scan of native saved records.

use super::*;

impl ReadSnapshot<'_> {
    pub const RECORD_SCAN_LIMIT: usize = 256;

    pub fn record_list_head(&self, scope: &RecordScope) -> Result<Option<WorkbenchId>> {
        let Some(db) = self.db else { return Ok(None) };
        let key = db.query_row(
            "SELECT max(id) FROM wb_record WHERE index_id=?1",
            [scope.index.to_string()],
            |row| row.get::<_, Option<String>>(0),
        )?;
        Ok(key.map(|id| id.parse()).transpose()?)
    }

    /// Visits at most RECORD_SCAN_LIMIT rows and returns the count examined.
    /// The read owner applies live expiry and scope before exposing a row.
    pub fn scan_record_list(
        &self,
        scope: &RecordScope,
        after: Option<WorkbenchId>,
        through: WorkbenchId,
        mut visit: impl FnMut(WorkRecord) -> Result<bool>,
    ) -> Result<usize> {
        let Some(db) = self.db else { return Ok(0) };
        let mut statement = db.prepare_cached(
            "SELECT id FROM wb_record
             WHERE index_id=?1 AND id>?2 AND id<=?3
             ORDER BY id LIMIT ?4",
        )?;
        let mut selected = statement.query(params![
            scope.index.to_string(),
            after.map(|id| id.to_string()).unwrap_or_default(),
            through.to_string(),
            i64::try_from(Self::RECORD_SCAN_LIMIT)?,
        ])?;
        let mut examined = 0;
        while let Some(sql) = selected.next()? {
            let id: String = sql.get(0)?;
            let row = rows::enumerated_record(db, scope.index, id.parse()?)?
                .ok_or_else(|| anyhow::anyhow!("Workbench list snapshot row missing"))?;
            examined += 1;
            if !visit(row)? {
                break;
            }
        }
        Ok(examined)
    }
}
