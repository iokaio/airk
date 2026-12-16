// SPDX-License-Identifier: Apache-2.0
//! Canonical scoped record list and keyset continuation.

use super::{Scope, cursor::Codec, witness_reader};
use airk_core::{
    identity::Incarnation,
    index_catalog::IndexId,
    workbench_records::{RecordBody, RecordReference, WorkRecord, WorkbenchId, reads::*},
};
use airk_store::service::workbench_records::ReadSnapshot;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

const INDEX_CURSOR: &[u8] = b"airk/read-work-list/1";
const PROJECT_CURSOR: &[u8] = b"airk/read-work-list/2";

pub(crate) type ListMembers = BTreeMap<IndexId, WorkListProject>;

#[derive(Clone, Copy)]
pub(super) enum View {
    Index,
    Project { grant_nonce: Option<Incarnation> },
}

impl View {
    fn refusal(self, reason: ReadRefusal) -> Result<Value> {
        Ok(match self {
            Self::Index => serde_json::to_value(WorkListResult::refused(reason))?,
            Self::Project { .. } => serde_json::to_value(ProjectWorkListResult::refused(reason))?,
        })
    }
}

#[derive(Serialize)]
struct Binding<'a> {
    scope: CursorScope,
    members: &'a ListMembers,
    access: WorkAccess,
}

#[derive(Serialize)]
struct ProjectBinding<'a> {
    list: &'a Binding<'a>,
    grant_nonce: Option<Incarnation>,
}

type RecordKey = (IndexId, WorkbenchId);

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Position {
    cutoff_ms: u64,
    through: RecordKey,
    examined: Option<RecordKey>,
}

pub(super) fn query(
    codec: &Codec,
    snapshot: &ReadSnapshot<'_>,
    scope: &Scope,
    access: WorkAccess,
    request: &WorkList,
    view: View,
    live: &impl Fn() -> Result<()>,
) -> Result<Value> {
    let bounds = request.validate()?;
    let members = scope
        .list_project
        .as_ref()
        .context("Workbench Project was not admitted")?;
    ensure!(
        !members.is_empty()
            && members
                .values()
                .all(|member| member.project_id == request.project_id),
        "Workbench Project changed"
    );
    ensure!(
        matches!(view, View::Project { .. }) || members.len() == 1,
        "Expected a single record index"
    );
    let binding = Binding {
        scope: scope.bind_cursor(request.selector_fingerprint()?),
        members,
        access,
    };
    let project_binding = |grant_nonce| ProjectBinding {
        list: &binding,
        grant_nonce,
    };
    let mut page = match view {
        View::Index => Page::Index(WorkListPage {
            project_id: request.project_id,
            index_id: scope.index,
            disclosure: access.level(),
            records: Vec::new(),
            next_cursor: None,
        }),
        View::Project { .. } => Page::Project(ProjectWorkListPage {
            project_id: request.project_id,
            disclosure: access.level(),
            records: Vec::new(),
            next_cursor: None,
        }),
    };
    let indexes: Vec<_> = members.keys().copied().collect();
    let mut position = match &request.cursor {
        Some(token) => {
            let opened = match view {
                View::Index => codec.open::<Position>(INDEX_CURSOR, &binding, token),
                View::Project { grant_nonce } => codec.open_private::<Position>(
                    PROJECT_CURSOR,
                    &project_binding(grant_nonce),
                    token,
                ),
            };
            match opened {
                Ok(position) if position.examined.is_some_and(|key| key < position.through) => {
                    position
                }
                _ => return view.refusal(ReadRefusal::CursorExpired),
            }
        }
        None => {
            let Some(through) = snapshot.record_list_head(&indexes)? else {
                return page.finish();
            };
            Position {
                cutoff_ms: snapshot.now_ms,
                through,
                examined: None,
            }
        }
    };
    let cursor_after = |position: &Position| {
        position
            .examined
            .filter(|key| *key < position.through)
            .map(|_| match view {
                View::Index => codec.seal(INDEX_CURSOR, &binding, position),
                View::Project { grant_nonce } => {
                    codec.seal_private(PROJECT_CURSOR, &project_binding(grant_nonce), position)
                }
            })
            .transpose()
    };
    let mut witness_is_readable = witness_reader(snapshot, scope, live);
    let mut stopped = false;
    let mut refusal = None;
    let count =
        snapshot.scan_record_list(&indexes, position.examined, position.through, |row| {
            live()?;
            let next = Position {
                examined: Some((row.index_id, row.id)),
                ..position
            };
            let Some(class) = WorkReadClass::of(row.body.class()).filter(|_| {
                row.saved_at_ms < position.cutoff_ms && !row.retention.expired_at(snapshot.now_ms)
            }) else {
                position = next;
                return Ok(true);
            };
            let qualifies = |row: &WorkRecord| match view {
                View::Index => members[&row.index_id]
                    .includes(row)
                    .then_some(())
                    .ok_or(ProjectWorkOmission::OutsideScope),
                View::Project { .. } => {
                    check_project_list_row(row, members[&row.index_id].whole_index, |locator| {
                        members
                            .get(&locator.index_id)
                            .is_some_and(|member| member.includes_locator(locator))
                    })
                }
            };
            let item = match qualifies(&row) {
                Err(reason) if matches!(view, View::Project { .. }) => Err(reason),
                Err(_) => {
                    position = next;
                    return Ok(true);
                }
                Ok(()) => {
                    if !request
                        .classes
                        .as_ref()
                        .is_none_or(|classes| classes.contains(&class))
                        || !request
                            .retention
                            .is_none_or(|mode| mode == row.retention.mode)
                    {
                        position = next;
                        return Ok(true);
                    }
                    let mut record = project_admitted_work(&row, access, |reference| {
                        witness_is_readable(row.index_id, reference)
                    })?;
                    if !members[&row.index_id].whole_index {
                        filter_references(
                            snapshot,
                            row.index_id,
                            &mut record,
                            |target| qualifies(target).is_ok(),
                            live,
                        )?;
                    }
                    let owner = match &row.body {
                        RecordBody::Decision { decided_by, .. } => Some(decided_by.clone()),
                        RecordBody::ReviewNote { author, .. } => Some(author.clone()),
                        _ => None,
                    };
                    let found = WorkListItem {
                        reference: WorkReadRef { class, id: row.id },
                        status: ListedStatus::Found,
                        owner,
                        record,
                    };
                    Ok((found, row.saved_at_ms))
                }
            };
            page.push(row.index_id, item);
            page.set_cursor(cursor_after(&next)?);
            let bytes = page.size()?;
            if bytes > bounds.max_bytes {
                if page.len() == 1 {
                    refusal = Some(ReadRefusal::ByteLimit {
                        required_bytes: Some(bytes),
                    });
                }
                page.pop();
                stopped = true;
                return Ok(false);
            }
            position = next;
            stopped = page.len() == usize::from(bounds.limit);
            Ok(!stopped)
        })?;
    if let Some(reason) = refusal {
        return view.refusal(reason);
    }
    let next_cursor = if stopped || count == ReadSnapshot::RECORD_SCAN_LIMIT {
        cursor_after(&position)?
    } else {
        None
    };
    page.set_cursor(next_cursor);
    let required_bytes = page.size()?;
    if required_bytes > bounds.max_bytes {
        return view.refusal(ReadRefusal::ByteLimit {
            required_bytes: Some(required_bytes),
        });
    }
    page.finish()
}

enum Page {
    Index(WorkListPage),
    Project(ProjectWorkListPage),
}

impl Page {
    /// The save time travels beside the item, because only the project list may show it.
    fn push(&mut self, index_id: IndexId, item: Result<(WorkListItem, u64), ProjectWorkOmission>) {
        match self {
            Self::Index(page) => page.records.extend(item.map(|(found, _)| found)),
            Self::Project(page) => page.records.push(match item {
                Ok((found, saved_at_ms)) => ProjectWorkListItem::Found {
                    index_id,
                    reference: found.reference,
                    owner: found.owner,
                    saved_at_ms,
                    record: Box::new(found.record),
                },
                Err(reason) => ProjectWorkListItem::Omitted { reason },
            }),
        }
    }

    fn pop(&mut self) {
        match self {
            Self::Index(page) => {
                page.records.pop();
            }
            Self::Project(page) => {
                page.records.pop();
            }
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::Index(page) => page.records.len(),
            Self::Project(page) => page.records.len(),
        }
    }

    fn set_cursor(&mut self, next_cursor: Option<String>) {
        match self {
            Self::Index(page) => page.next_cursor = next_cursor,
            Self::Project(page) => page.next_cursor = next_cursor,
        }
    }

    fn finish(self) -> Result<Value> {
        Ok(match self {
            Self::Index(page) => serde_json::to_value(WorkListResult::page(page))?,
            Self::Project(page) => serde_json::to_value(ProjectWorkListResult::page(page))?,
        })
    }

    fn size(&self) -> Result<u32> {
        #[derive(Serialize)]
        struct Envelope<'a, T> {
            schema: &'static str,
            result: &'a T,
        }
        let bytes = match self {
            Self::Index(page) => serde_json::to_vec(&Envelope {
                schema: READ_WORK_LIST_SCHEMA,
                result: page,
            })?,
            Self::Project(page) => serde_json::to_vec(&Envelope {
                schema: PROJECT_WORK_LIST_SCHEMA,
                result: page,
            })?,
        };
        Ok(bytes.len().try_into()?)
    }
}

fn filter_references(
    snapshot: &ReadSnapshot<'_>,
    index: IndexId,
    record: &mut SavedWorkRecord,
    qualifies: impl Fn(&WorkRecord) -> bool,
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
                    .retained_list_record(index, reference.id)?
                    .is_some_and(|target| {
                        target.body.class() == reference.class
                            && !target.retention.expired_at(snapshot.now_ms)
                            && qualifies(&target)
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
