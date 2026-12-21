// SPDX-License-Identifier: Apache-2.0
//! Recipe records share the record repository's admission, policy and receipts.

use crate::workbench_records::{RecordRepository, RecordScope, WriteResult};
use airk_core::{
    index_catalog::IndexId,
    workbench_records::{RecipeMutation, RecordBody, RecordDraft, WorkbenchId},
};
use anyhow::Result;
use serde_json::{Value, json};

pub(super) fn run(
    repo: &RecordRepository,
    scope: &RecordScope,
    index_id: IndexId,
    request: RecipeMutation,
) -> Result<Value> {
    let save = |id: WorkbenchId, body: RecordBody| -> Result<Value> {
        Ok(
            match repo.save_record(scope, RecordDraft { id, index_id, body })? {
                WriteResult::RecordingOff => json!({"status":"recording_off"}),
                WriteResult::Accepted(receipt) => json!({"status":"saved","id":receipt.id,
                "saved_at_ms":receipt.saved_at_ms,"retention":receipt.retention,"capture":receipt.capture}),
            },
        )
    };
    match request {
        RecipeMutation::ExportRecord { .. }
        | RecipeMutation::ExportClasses { .. }
        | RecipeMutation::PreviewBundle { .. }
        | RecipeMutation::ApplyBundle { .. } => Err(super::Refusal::BundleMalformed.into()),
        RecipeMutation::SaveQuery { id, recipe } => save(id, RecordBody::SavedQuery { recipe }),
        RecipeMutation::SaveReadPlan { id, recipe } => {
            save(id, RecordBody::ReusableReadPlan { recipe })
        }
        RecipeMutation::PreviewRemoval { id, class } => {
            Ok(match repo.preview_recipe_removal(scope, id, class)? {
                Some(preview) => json!({"status":"previewed","preview":preview}),
                None => json!({"status":"missing"}),
            })
        }
        RecipeMutation::Remove {
            id,
            class,
            expected_snapshot,
        } => Ok(json!({
            "status": if repo.remove_recipe(scope, id, class, expected_snapshot)? { "removed" } else { "missing" }
        })),
    }
}
