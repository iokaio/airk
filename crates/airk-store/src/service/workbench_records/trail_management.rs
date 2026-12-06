// SPDX-License-Identifier: Apache-2.0
//! Reviewed removal and bounded discovery of retained Activity trail rows.

use super::{RecordRepository, RecordScope, RepositoryAdmission, rows};
use crate::service::workbench_records::ReadSnapshot;
use airk_core::{
    identity::framed_digest,
    workbench_records::{TrailEvent, WorkbenchId, trail_management::*},
};
use anyhow::{Result, ensure};
use rusqlite::{Connection, TransactionBehavior, params};

const SESSION_SCAN_LIMIT: usize = 256;
const REMOVAL_EVENT_LIMIT: u32 = 4_096;

impl ReadSnapshot<'_> {
    /// Inspect a bounded, ordered portion of the index. The service applies the
    /// same expiry and locator disclosure rules as an exact trail query.
    pub fn scan_sessions(
        &self,
        scope: &RecordScope,
        after: Option<WorkbenchId>,
        mut visit: impl FnMut(TrailEvent) -> Result<()>,
    ) -> Result<bool> {
        let Some(db) = self.db else {
            return Ok(false);
        };
        let mut stmt = db.prepare(
            "SELECT id, session_id, sequence, payload_json, payload_sha256 FROM wb_trail_event
             WHERE index_id=?1 AND session_id>?2 ORDER BY session_id, sequence LIMIT ?3",
        )?;
        let mut selected = stmt.query(params![
            scope.index.to_string(),
            after.map(|id| id.to_string()).unwrap_or_default(),
            (SESSION_SCAN_LIMIT + 1) as i64,
        ])?;
        for _ in 0..SESSION_SCAN_LIMIT {
            let Some(sql) = selected.next()? else {
                return Ok(false);
            };
            let row = decode_scoped_row(sql, scope)?;
            visit(row)?;
        }
        Ok(selected.next()?.is_some())
    }
}

impl<A: RepositoryAdmission> RecordRepository<A> {
    pub fn preview_trail_removal(
        &self,
        scope: &RecordScope,
        session: WorkbenchId,
    ) -> Result<TrailRemovalPlan> {
        self.read_snapshot(|snapshot| {
            removal_plan(
                snapshot.db.ok_or(TrailRemovalRefusal::Missing)?,
                scope,
                session,
            )
        })
    }

    pub fn apply_trail_removal(
        &self,
        scope: &RecordScope,
        reviewed: &TrailRemovalPlan,
        admit: impl FnOnce(&mut dyn FnMut() -> Result<()>) -> Result<()>,
    ) -> Result<u32> {
        let mut removed = None;
        admit(&mut || {
            ensure!(removed.is_none(), TrailRemovalRefusal::PreviewChanged);
            removed = Some(self.remove_reviewed_trail(scope, reviewed)?);
            Ok(())
        })?;
        removed.ok_or_else(|| TrailRemovalRefusal::PreviewChanged.into())
    }

    // The caller holds its catalog permit before opening SQLite and until commit.
    fn remove_reviewed_trail(
        &self,
        scope: &RecordScope,
        reviewed: &TrailRemovalPlan,
    ) -> Result<u32> {
        // A missing database is not a reason for a mutation to initialize it.
        let Some((mut db, _pin)) = self.connect(false)? else {
            return Err(TrailRemovalRefusal::PreviewChanged.into());
        };
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current = match removal_plan(&tx, scope, reviewed.session_id) {
            Err(error)
                if error.downcast_ref::<TrailRemovalRefusal>()
                    == Some(&TrailRemovalRefusal::Missing) =>
            {
                return Err(TrailRemovalRefusal::PreviewChanged.into());
            }
            result => result?,
        };
        ensure!(current == *reviewed, TrailRemovalRefusal::PreviewChanged);
        let removed = tx.execute(
            "DELETE FROM wb_trail_event WHERE index_id=?1 AND session_id=?2",
            params![scope.index.to_string(), reviewed.session_id.to_string()],
        )?;
        ensure!(
            removed == reviewed.event_count as usize,
            TrailRemovalRefusal::PreviewChanged
        );
        tx.commit()?;
        Ok(reviewed.event_count)
    }
}

fn removal_plan(
    db: &Connection,
    scope: &RecordScope,
    session: WorkbenchId,
) -> Result<TrailRemovalPlan> {
    let mut stmt = db.prepare(
        "SELECT id, session_id, sequence, payload_json, payload_sha256 FROM wb_trail_event
         WHERE index_id=?1 AND session_id=?2 ORDER BY sequence LIMIT ?3",
    )?;
    let mut selected = stmt.query(params![
        scope.index.to_string(),
        session.to_string(),
        i64::from(REMOVAL_EVENT_LIMIT) + 1,
    ])?;
    let mut event_count = 0;
    let mut digests = Vec::new();
    while let Some(sql) = selected.next()? {
        ensure!(
            event_count < REMOVAL_EVENT_LIMIT,
            TrailRemovalRefusal::TooManyEvents
        );
        let row = decode_scoped_row(sql, scope)?;
        ensure!(
            !row.has_foreign_evidence(),
            TrailRemovalRefusal::OutsideScope
        );
        for locator in row.event.locators() {
            scope
                .locator(locator)
                .map_err(|_| TrailRemovalRefusal::OutsideScope)?;
        }
        digests.extend(sql.get::<_, Vec<u8>>(4)?);
        event_count += 1;
    }
    ensure!(event_count > 0, TrailRemovalRefusal::Missing);
    let last_sequence = db.query_row(
        "SELECT last_sequence FROM wb_sequence_head WHERE index_id=?1 AND session_id=?2",
        params![scope.index.to_string(), session.to_string()],
        |sql| sql.get::<_, i64>(0),
    )?;
    Ok(TrailRemovalPlan {
        session_id: session,
        last_sequence: u64::try_from(last_sequence)?,
        event_count,
        snapshot_sha256: framed_digest(
            b"airk.workbench.trail-removal-preview/1",
            &[&last_sequence.to_be_bytes(), &digests],
        ),
    })
}

fn decode_scoped_row(sql: &rusqlite::Row<'_>, scope: &RecordScope) -> Result<TrailEvent> {
    let id: String = sql.get(0)?;
    let session: String = sql.get(1)?;
    let sequence: i64 = sql.get(2)?;
    let bytes: Vec<u8> = sql.get(3)?;
    let digest: Vec<u8> = sql.get(4)?;
    let row = rows::decode_project_event(&bytes, &digest)?;
    ensure!(
        row.index_id == scope.index
            && row.session_id == session.parse()?
            && row.id == id.parse()?
            && row.sequence == u64::try_from(sequence)?,
        "Workbench trail storage key mismatch",
    );
    Ok(row)
}
