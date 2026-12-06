// SPDX-License-Identifier: Apache-2.0
//! Bounded Workbench reads in one pinned database snapshot.

use super::{
    ClassPolicy, RecordRepository, RecordScope, RecordSettings, RepositoryAdmission, rows,
};
use airk_core::{
    identity::Sha256Digest,
    workbench_records::{Observation, RecordClass, TrailEvent, WorkRecord, WorkbenchId},
};
use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};

mod record_list;

pub const TRAIL_SCAN_LIMIT: usize = 256;

pub struct ReadSnapshot<'a> {
    pub(super) db: Option<&'a Connection>,
    settings: Option<RecordSettings>,
    pub now_ms: u64,
}

impl<A: RepositoryAdmission> RecordRepository<A> {
    pub fn read_snapshot<T>(&self, read: impl FnOnce(ReadSnapshot<'_>) -> Result<T>) -> Result<T> {
        let Some((mut db, _pin)) = self.connect(false)? else {
            return read(ReadSnapshot {
                db: None,
                settings: self.admission.record_settings(),
                now_ms: (self.clock)()?,
            });
        };
        let tx = db.transaction()?;
        let result = read(ReadSnapshot {
            db: Some(&tx),
            settings: self.admission.record_settings(),
            now_ms: (self.clock)()?,
        })?;
        tx.commit()?;
        Ok(result)
    }
}

impl ReadSnapshot<'_> {
    pub fn activity_policy(&self) -> Result<ClassPolicy> {
        self.class_policy(RecordClass::Activity)
    }

    pub(super) fn class_policy(&self, class: RecordClass) -> Result<ClassPolicy> {
        let row = self.db.map_or_else(
            || Ok(ClassPolicy::default_for(class)),
            |db| rows::policy(db, class),
        )?;
        Ok(self
            .settings
            .map_or(row, |settings| settings.apply(class, row)))
    }

    pub fn write_folder_outside_project(
        &self,
        scope: &RecordScope,
        session: WorkbenchId,
    ) -> Result<bool> {
        let Some(db) = self.db else {
            return Ok(false);
        };
        let id = airk_core::workbench_records::outside_folder_observation_id(session)?;
        Ok(rows::event(db, scope.index, id)?.is_some_and(|row| {
            row.session_id == session
                && !row.retention.expired_at(self.now_ms)
                && row.is_outside_folder_observation()
        }))
    }

    pub fn sequence_head(&self, scope: &RecordScope, session: WorkbenchId) -> Result<Option<u64>> {
        let Some(db) = self.db else {
            return Ok(None);
        };
        let seq = db
            .query_row(
                "SELECT last_sequence FROM wb_sequence_head WHERE index_id=?1 AND session_id=?2",
                params![scope.index.to_string(), session.to_string()],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        Ok(seq.map(u64::try_from).transpose()?)
    }

    /// Prove the exact retained turn scope before disclosing a partial-scope page.
    pub fn trail_has_mcp_scope(
        &self,
        scope: &RecordScope,
        session: WorkbenchId,
        identity: Sha256Digest,
    ) -> Result<bool> {
        let Some(db) = self.db else {
            return Ok(false);
        };
        let mut statement = db.prepare(
            "SELECT id, sequence, payload_json, payload_sha256 FROM wb_trail_event
             WHERE index_id=?1 AND session_id=?2
               AND json_extract(CAST(payload_json AS TEXT), '$.event.kind')='mcp_read'
               AND json_extract(CAST(payload_json AS TEXT), '$.event.scope_identity')=?3
             ORDER BY sequence DESC LIMIT ?4",
        )?;
        let mut selected = statement.query(params![
            scope.index.to_string(),
            session.to_string(),
            identity.to_string(),
            TRAIL_SCAN_LIMIT as i64,
        ])?;
        while let Some(sql) = selected.next()? {
            let id: String = sql.get(0)?;
            let sequence: i64 = sql.get(1)?;
            let row =
                rows::decode_project_event(&sql.get::<_, Vec<u8>>(2)?, &sql.get::<_, Vec<u8>>(3)?)?;
            ensure!(
                row.id == id.parse()?
                    && row.index_id == scope.index
                    && row.session_id == session
                    && row.sequence == u64::try_from(sequence)?
                    && matches!(&row.event, Observation::McpRead(read) if read.scope_identity == identity),
                "Workbench MCP scope witness storage mismatch"
            );
            if !row.retention.expired_at(self.now_ms) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Visits rows in storage order, including expired rows so an examined
    /// position may progress past them. The read owner rechecks expiry before
    /// collecting any payload or metadata.
    pub fn scan_trail(
        &self,
        scope: &RecordScope,
        session: WorkbenchId,
        after: u64,
        through: u64,
        mut visit: impl FnMut(TrailEvent) -> Result<bool>,
    ) -> Result<()> {
        let Some(db) = self.db else {
            return Ok(());
        };
        let mut statement = db.prepare(
            "SELECT id, sequence, payload_json, payload_sha256 FROM wb_trail_event
             WHERE index_id=?1 AND session_id=?2 AND sequence>?3 AND sequence<=?4
             ORDER BY sequence LIMIT ?5",
        )?;
        let mut selected = statement.query(params![
            scope.index.to_string(),
            session.to_string(),
            i64::try_from(after)?,
            i64::try_from(through)?,
            i64::try_from(TRAIL_SCAN_LIMIT)?
        ])?;
        while let Some(sql) = selected.next()? {
            let id: String = sql.get(0)?;
            let sequence: i64 = sql.get(1)?;
            let bytes: Vec<u8> = sql.get(2)?;
            let digest: Vec<u8> = sql.get(3)?;
            let row = rows::decode_project_event(&bytes, &digest)?;
            ensure!(
                row.index_id == scope.index
                    && row.session_id == session
                    && row.id == id.parse()?
                    && row.sequence == u64::try_from(sequence)?,
                "Workbench trail storage key mismatch",
            );
            if !visit(row)? {
                break;
            }
        }
        Ok(())
    }

    /// Load a retained witness from its owning index in this snapshot.
    /// The read owner decides whether its target can be disclosed.
    pub fn retained_event(
        &self,
        index: airk_core::index_catalog::IndexId,
        id: WorkbenchId,
    ) -> Result<Option<TrailEvent>> {
        self.db
            .map_or(Ok(None), |db| rows::project_event(db, index, id))
    }

    /// Retained rows include expiry metadata for distinguishing expired from
    /// missing. Callers must apply admission and expiry before projection.
    pub fn retained_record(
        &self,
        scope: &RecordScope,
        id: WorkbenchId,
    ) -> Result<Option<WorkRecord>> {
        self.db
            .map_or(Ok(None), |db| rows::record(db, scope.index, id))
    }
}
