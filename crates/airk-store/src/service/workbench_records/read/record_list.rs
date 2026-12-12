// SPDX-License-Identifier: Apache-2.0
//! Bounded ordered enumeration of saved records in admitted storage indexes.

use super::*;
use airk_core::index_catalog::IndexId;

impl ReadSnapshot<'_> {
    pub const RECORD_SCAN_LIMIT: usize = 256;

    pub fn record_list_head(&self, indexes: &[IndexId]) -> Result<Option<(IndexId, WorkbenchId)>> {
        let Some(db) = self.db else { return Ok(None) };
        let mut statement = db.prepare_cached("SELECT max(id) FROM wb_record WHERE index_id=?1")?;
        for &index in indexes.iter().rev() {
            let key =
                statement.query_row([index.to_string()], |row| row.get::<_, Option<String>>(0))?;
            if let Some(id) = key {
                return Ok(Some((index, id.parse()?)));
            }
        }
        Ok(None)
    }

    pub fn retained_list_record(
        &self,
        index: IndexId,
        id: WorkbenchId,
    ) -> Result<Option<WorkRecord>> {
        self.db
            .map_or(Ok(None), |db| rows::enumerated_record(db, index, id))
    }

    /// Visits at most RECORD_SCAN_LIMIT rows across the ordered index set.
    /// The read owner applies live expiry and scope before exposing a row.
    pub fn scan_record_list(
        &self,
        indexes: &[IndexId],
        after: Option<(IndexId, WorkbenchId)>,
        through: (IndexId, WorkbenchId),
        mut visit: impl FnMut(WorkRecord) -> Result<bool>,
    ) -> Result<usize> {
        let Some(db) = self.db else { return Ok(0) };
        let mut statement = db.prepare_cached(
            "SELECT id FROM wb_record
             WHERE index_id=?1 AND id>?2 AND id<=?3
             ORDER BY id LIMIT ?4",
        )?;
        let mut examined = 0;
        for &index in indexes {
            if after.is_some_and(|(previous, _)| index < previous) || index > through.0 {
                continue;
            }
            let lower = after
                .filter(|(previous, _)| index == *previous)
                .map(|(_, id)| id.to_string())
                .unwrap_or_default();
            // Stored IDs contain only lowercase hex digits.
            let upper = if index == through.0 {
                through.1.to_string()
            } else {
                "g".into()
            };
            let remaining = i64::try_from(Self::RECORD_SCAN_LIMIT - examined)?;
            let mut selected =
                statement.query(params![index.to_string(), lower, upper, remaining])?;
            while let Some(sql) = selected.next()? {
                let id: String = sql.get(0)?;
                let row = rows::enumerated_record(db, index, id.parse()?)?
                    .ok_or_else(|| anyhow::anyhow!("Workbench list snapshot row missing"))?;
                examined += 1;
                if !visit(row)? || examined == Self::RECORD_SCAN_LIMIT {
                    return Ok(examined);
                }
            }
        }
        Ok(examined)
    }
}
