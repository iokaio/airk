// SPDX-License-Identifier: Apache-2.0
//! Exact-snapshot removal for the two reusable record classes.

use super::{
    Lookup, RecordClass, RecordRepository, RecordScope, RepositoryAdmission, WorkRecord,
    WorkbenchId, rows,
};
use airk_core::{
    identity::Sha256Digest,
    workbench_records::{RECORD_SCHEMA, payload_digest, transfer::Refusal},
};
use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

#[derive(Serialize)]
pub struct RecipeRemoval {
    id: WorkbenchId,
    class: RecordClass,
    title: String,
    snapshot: Sha256Digest,
}

pub(super) fn require_available(
    db: &Connection,
    scope: &RecordScope,
    id: WorkbenchId,
) -> Result<()> {
    let removed = db
        .query_row(
            "SELECT 1 FROM wb_recipe_removed WHERE index_id = ?1 AND id = ?2",
            params![scope.index.to_string(), id.to_string()],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    ensure!(!removed, "record_removed");
    Ok(())
}

fn removal(row: WorkRecord, class: RecordClass) -> Result<Option<RecipeRemoval>> {
    if row.body.class() != class {
        return Ok(None);
    }
    let snapshot = payload_digest(RECORD_SCHEMA, &serde_json::to_vec(&row)?);
    let title = match row.body {
        airk_core::workbench_records::RecordBody::SavedQuery { recipe } => recipe.title,
        airk_core::workbench_records::RecordBody::ReusableReadPlan { recipe } => recipe.title,
        _ => return Ok(None),
    };
    Ok(Some(RecipeRemoval {
        id: row.id,
        class,
        title,
        snapshot,
    }))
}

impl<A: RepositoryAdmission> RecordRepository<A> {
    pub fn preview_recipe_removal(
        &self,
        scope: &RecordScope,
        id: WorkbenchId,
        class: RecordClass,
    ) -> Result<Option<RecipeRemoval>> {
        ensure!(class.is_recipe(), Refusal::BundleMalformed);
        match self.read_record(scope, id)? {
            Lookup::Found(row) => removal(row, class),
            Lookup::Expired | Lookup::Missing => Ok(None),
        }
    }

    pub fn remove_recipe(
        &self,
        scope: &RecordScope,
        id: WorkbenchId,
        class: RecordClass,
        expected: Sha256Digest,
    ) -> Result<bool> {
        ensure!(class.is_recipe(), Refusal::BundleMalformed);
        self.write(|db, now| {
            let Some(row) = rows::record(db, scope.index, id)? else {
                return Ok(false);
            };
            let active = !row.retention.expired_at(now);
            let preview = removal(row, class)?
                .filter(|_| active)
                .ok_or(Refusal::PreviewChanged)?;
            ensure!(preview.snapshot == expected, Refusal::PreviewChanged);
            let index = scope.index.to_string();
            let id = id.to_string();
            db.execute(
                "INSERT INTO wb_recipe_removed (index_id, id) VALUES (?1, ?2)",
                params![index, id],
            )?;
            db.execute(
                "DELETE FROM wb_record WHERE index_id = ?1 AND id = ?2",
                params![index, id],
            )?;
            Ok(true)
        })
    }
}
