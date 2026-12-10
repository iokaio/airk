// SPDX-License-Identifier: Apache-2.0
//! Titles-first record selection followed by one explicit, exact-snapshot export.

use super::{export::private_witness, *};
use crate::service::workbench_records::{RecordScope, rows as native};
use airk_core::workbench_records::{RecordBody, RecordReference, SourceLocator, WorkbenchId};
use rusqlite::params;

#[derive(Debug, Serialize)]
pub struct RecordSummary {
    pub id: WorkbenchId,
    pub class: RecordClass,
    pub title: String,
    pub status: &'static str,
    pub decision_owner: Option<String>,
    pub citations: Vec<RecordReference>,
    pub source: Option<SourceLocator>,
    pub snapshot: Sha256Digest,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index_id: Option<airk_core::index_catalog::IndexId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub citation_omission: Option<transfer::OmittedItem>,
}

pub(super) fn summary_fields(body: &RecordBody) -> (&str, Option<String>, Option<SourceLocator>) {
    match body {
        RecordBody::Brief { .. } => ("Brief", None, None),
        RecordBody::Decision { decided_by, .. } => ("Decision", Some(decided_by.clone()), None),
        RecordBody::ReviewNote { .. } => ("Review note", None, None),
        RecordBody::SavedQuery { recipe } => (recipe.title.as_str(), None, None),
        RecordBody::ReusableReadPlan { recipe } => (recipe.title.as_str(), None, None),
        RecordBody::ChangeReport { .. } => ("Change report", None, None),
        RecordBody::SelectedEvidence { source, .. } => {
            ("Selected evidence", None, Some(source.clone()))
        }
        RecordBody::Activity { .. } => ("Activity", None, None),
        RecordBody::Conversation { .. } => ("Conversation", None, None),
    }
}

fn detail_available(class: RecordClass) -> bool {
    matches!(
        class,
        RecordClass::Brief
            | RecordClass::Decision
            | RecordClass::SelectedEvidence
            | RecordClass::ChangeReport
            | RecordClass::ReviewNote
            | RecordClass::SavedQuery
            | RecordClass::ReusableReadPlan
    )
}

impl<A: RepositoryAdmission> RecordRepository<A> {
    pub fn browser_transfer_preview(
        &self,
        scope: &RecordScope,
        class: RecordClass,
    ) -> Result<Vec<RecordSummary>> {
        ensure!(detail_available(class), "browser_record_class_unavailable");
        self.read_snapshot(|snapshot| {
            let mut result = Vec::new();
            let Some(db) = snapshot.db else {
                return Ok(result);
            };
            let mut rows = db.prepare_cached(
                "SELECT id,payload_json,payload_sha256 FROM wb_record
                 WHERE index_id=?1 AND class=?2 ORDER BY id",
            )?;
            let mut selected = rows.query(params![scope.index.to_string(), class.code()])?;
            while let Some(candidate) = selected.next()? {
                let id: String = candidate.get(0)?;
                let bytes: Vec<u8> = candidate.get(1)?;
                let digest: Vec<u8> = candidate.get(2)?;
                let mut row = native::decode_enumerated_record(&bytes, &digest)?;
                ensure!(
                    row.id == id.parse()? && row.body.class() == class,
                    "Workbench export storage key mismatch"
                );
                if row.retention.expired_at(snapshot.now_ms)
                    || scope.record_body(row.index_id, &row.body).is_err()
                {
                    continue;
                }
                export::retain_portable_witnesses(db, &mut row)?;
                ensure!(result.len() < transfer::MAX_ITEMS, Refusal::BundleLimit);
                let (title, owner, source) = summary_fields(&row.body);
                result.push(RecordSummary {
                    id: row.id,
                    class,
                    title: title.into(),
                    status: "retained",
                    decision_owner: owner,
                    citations: row.body.references().into_iter().cloned().collect(),
                    source,
                    index_id: None,
                    kind: None,
                    citation_omission: None,
                    snapshot: airk_core::workbench_records::payload_digest(
                        airk_core::workbench_records::RECORD_SCHEMA,
                        &serde_json::to_vec(&row)?,
                    ),
                });
            }
            Ok(result)
        })
    }

    pub fn browser_transfer_detail(
        &self,
        scope: &RecordScope,
        origin: Origin,
        class: RecordClass,
        id: WorkbenchId,
        expected: Sha256Digest,
    ) -> Result<Bundle> {
        self.read_snapshot(|snapshot| {
            let db = snapshot.db.ok_or(Refusal::PreviewChanged)?;
            if class == RecordClass::Activity {
                let row =
                    native::project_event(db, scope.index, id)?.ok_or(Refusal::PreviewChanged)?;
                ensure!(!private_witness(&row.event), Refusal::PreviewChanged);
                let digest = airk_core::workbench_records::payload_digest(
                    row.schema(),
                    &serde_json::to_vec(&row)?,
                );
                ensure!(
                    !row.retention.expired_at(snapshot.now_ms) && digest == expected,
                    Refusal::PreviewChanged
                );
                ensure!(
                    !row.has_foreign_evidence(),
                    Refusal::MultiIndexExportUnavailable
                );
            }
            ensure!(detail_available(class), "browser_record_class_unavailable");
            let mut row =
                native::enumerated_record(db, scope.index, id)?.ok_or(Refusal::PreviewChanged)?;
            export::retain_portable_witnesses(db, &mut row)?;
            ensure!(
                row.body.class() == class && !row.retention.expired_at(snapshot.now_ms),
                Refusal::PreviewChanged
            );
            ensure!(
                airk_core::workbench_records::payload_digest(
                    airk_core::workbench_records::RECORD_SCHEMA,
                    &serde_json::to_vec(&row)?
                ) == expected,
                Refusal::PreviewChanged
            );
            ensure!(
                !row.is_multi_index_disposition(),
                Refusal::MultiIndexExportUnavailable
            );
            ensure!(
                scope.record_body(row.index_id, &row.body).is_ok(),
                Refusal::PreviewChanged
            );
            if class.is_recipe() {
                ensure!(
                    Policies::read(&snapshot)?.admits(class, row.body.capture()),
                    Refusal::PreviewChanged
                );
            }
            let item = Item::from_record(origin.origin_scope, &row)?;
            Ok(Bundle::build(
                snapshot.now_ms,
                vec![class],
                vec![origin],
                vec![item],
            )?)
        })
    }
}
