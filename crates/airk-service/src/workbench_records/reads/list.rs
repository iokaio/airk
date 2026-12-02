// SPDX-License-Identifier: Apache-2.0
//! Canonical scoped record list and authenticated keyset continuation.

use super::{Scope, cursor::Codec};
use airk_core::workbench_records::{RecordBody, RecordReference, WorkbenchId, reads::*};
use airk_store::service::workbench_records::{ReadSnapshot, RecordScope};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const CURSOR: &[u8] = b"airk/read-work-list/1";

#[derive(Serialize)]
struct Binding<'a> {
    scope: CursorScope,
    project: &'a WorkListProject,
    access: WorkAccess,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Position {
    cutoff_ms: u64,
    through: WorkbenchId,
    examined: Option<WorkbenchId>,
}

pub(super) fn query(
    codec: &Codec,
    snapshot: &ReadSnapshot<'_>,
    scope: &Scope,
    access: WorkAccess,
    request: &WorkList,
    live: &impl Fn() -> Result<()>,
) -> Result<WorkListResult> {
    let bounds = request.validate()?;
    let project = scope
        .list_project
        .as_ref()
        .context("Workbench Project was not admitted")?;
    ensure!(
        project.project_id == request.project_id,
        "Workbench Project changed"
    );
    let binding = Binding {
        scope: scope.bind_cursor(request.selector_fingerprint()?),
        project,
        access,
    };
    let admitted = RecordScope::new(scope.index, scope.roots.iter().copied());
    let mut page = WorkListPage {
        project_id: request.project_id,
        index_id: scope.index,
        disclosure: access.level(),
        records: Vec::new(),
        next_cursor: None,
    };
    let mut position = match &request.cursor {
        Some(token) => match codec.open::<Position>(CURSOR, &binding, token) {
            Ok(position) if position.examined.is_some_and(|id| id < position.through) => position,
            _ => return Ok(WorkListResult::refused(ReadRefusal::CursorExpired)),
        },
        None => {
            let Some(through) = snapshot.record_list_head(&admitted)? else {
                return Ok(WorkListResult::page(page));
            };
            Position {
                cutoff_ms: snapshot.now_ms,
                through,
                examined: None,
            }
        }
    };
    let roots: Vec<_> = scope.roots.iter().copied().collect();
    let disclosure = WorkDisclosure {
        index: scope.index,
        roots: &roots,
        access: Some(access),
    };
    let cursor_after = |position: &Position| {
        position
            .examined
            .filter(|id| *id < position.through)
            .map(|_| codec.seal(CURSOR, &binding, position))
            .transpose()
    };
    let mut stopped = false;
    let mut refusal = None;
    let count =
        snapshot.scan_record_list(&admitted, position.examined, position.through, |row| {
            live()?;
            let next = Position {
                examined: Some(row.id),
                ..position
            };
            let project_record = WorkReadClass::of(row.body.class()).filter(|class| {
                request
                    .classes
                    .as_ref()
                    .is_none_or(|classes| classes.contains(class))
                    && request
                        .retention
                        .is_none_or(|mode| mode == row.retention.mode)
                    && row.saved_at_ms < position.cutoff_ms
                    && !row.retention.expired_at(snapshot.now_ms)
                    && project.includes(&row)
            });
            let Some(class) = project_record else {
                position = next;
                return Ok(true);
            };
            let reference = WorkReadRef { class, id: row.id };
            let detail = ReadWork {
                reference,
                view: None,
                limit: None,
                max_bytes: None,
                cursor: None,
            };
            let (_, record) = project_saved_work(&detail, &disclosure, Some(&row), snapshot.now_ms);
            let Some(mut record) = record else {
                position = next;
                return Ok(true);
            };
            if !project.whole_index {
                filter_references(snapshot, &admitted, project, &mut record, live)?;
            }
            let owner = match &row.body {
                RecordBody::Decision { decided_by, .. } => Some(decided_by.clone()),
                RecordBody::ReviewNote { author, .. } => Some(author.clone()),
                _ => None,
            };
            page.records.push(WorkListItem {
                reference,
                status: ListedStatus::Found,
                owner,
                record,
            });
            page.next_cursor = cursor_after(&next)?;
            let bytes = page_size(&page)?;
            if bytes > bounds.max_bytes {
                if page.records.len() == 1 {
                    refusal = Some(ReadRefusal::ByteLimit {
                        required_bytes: Some(bytes),
                    });
                }
                page.records.pop();
                stopped = true;
                return Ok(false);
            }
            position = next;
            stopped = page.records.len() == usize::from(bounds.limit);
            Ok(!stopped)
        })?;
    if let Some(reason) = refusal {
        return Ok(WorkListResult::refused(reason));
    }
    page.next_cursor = if stopped || count == ReadSnapshot::RECORD_SCAN_LIMIT {
        cursor_after(&position)?
    } else {
        None
    };
    let required_bytes = page_size(&page)?;
    if required_bytes > bounds.max_bytes {
        return Ok(WorkListResult::refused(ReadRefusal::ByteLimit {
            required_bytes: Some(required_bytes),
        }));
    }
    Ok(WorkListResult::page(page))
}

fn page_size(page: &WorkListPage) -> Result<u32> {
    #[derive(Serialize)]
    struct Envelope<'a> {
        schema: &'static str,
        result: &'a WorkListPage,
    }
    Ok(serde_json::to_vec(&Envelope {
        schema: READ_WORK_LIST_SCHEMA,
        result: page,
    })?
    .len()
    .try_into()?)
}

fn filter_references(
    snapshot: &ReadSnapshot<'_>,
    scope: &RecordScope,
    project: &WorkListProject,
    record: &mut SavedWorkRecord,
    live: &impl Fn() -> Result<()>,
) -> Result<()> {
    let mut admission = BTreeMap::new();
    for citation in &record.citations {
        live()?;
        let reference = &citation.reference;
        if reference.locator.is_none()
            && let std::collections::btree_map::Entry::Vacant(entry) =
                admission.entry((reference.class.code(), reference.id))
        {
            entry.insert(
                snapshot
                    .retained_record(scope, reference.id)?
                    .is_some_and(|target| {
                        target.body.class() == reference.class
                            && !target.retention.expired_at(snapshot.now_ms)
                            && project.includes(&target)
                    }),
            );
        }
    }
    let keep = |reference: &RecordReference| {
        reference.locator.is_some()
            || admission
                .get(&(reference.class.code(), reference.id))
                .copied()
                .unwrap_or(false)
    };
    record
        .citations
        .retain(|citation| keep(&citation.reference));
    if let Some(SavedWorkText {
        body:
            SavedWorkBody::ChangeReport {
                requested,
                decided_by,
                rationale,
                changes,
                evidence,
                remaining,
            },
        ..
    }) = record.full_text.as_mut()
    {
        for statement in [
            requested, decided_by, rationale, changes, evidence, remaining,
        ]
        .into_iter()
        .flatten()
        {
            statement.references.retain(keep);
        }
    }
    Ok(())
}
