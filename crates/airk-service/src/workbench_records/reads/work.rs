// SPDX-License-Identifier: Apache-2.0
//! Saved records and a bounded direct-reference trace from one snapshot.

use super::{Scope, cursor::Codec, witness_reader};
use airk_core::workbench_records::{RecordReference, reads::*};
use airk_store::service::workbench_records::{ReadSnapshot, RecordScope};
use anyhow::Result;

const CURSOR: &[u8] = b"airk/read-work/1";
const fn refusal(reason: ReadRefusal) -> ReadWorkOutcome {
    ReadWorkOutcome::Refused(reason)
}

pub(super) fn query(
    codec: &Codec,
    snapshot: &ReadSnapshot<'_>,
    scope: &Scope,
    access: WorkAccess,
    request: &ReadWork,
    live: &impl Fn() -> Result<()>,
) -> Result<ReadWorkResult> {
    let bounds = request.validate()?;
    let context = WorkCursorContext {
        scope: scope.bind_cursor(request.selector_fingerprint()?),
        disclosure: access,
        root_record: request.reference,
    };
    let offset = match &request.cursor {
        Some(token) => {
            let position = codec.open::<u32>(CURSOR, &context, token);
            match position.and_then(|next_reference_offset| {
                WorkCursorBinding {
                    context: context.clone(),
                    next_reference_offset,
                }
                .resume(&context)
            }) {
                Ok(offset) => offset as usize,
                Err(reason) => return Ok(ReadWorkResult::new(refusal(reason))),
            }
        }
        None => 0,
    };
    let roots: Vec<_> = scope.roots.iter().copied().collect();
    let admitted = RecordScope::new(scope.index, roots.iter().copied());
    let disclosure = WorkDisclosure {
        index: scope.index,
        roots: &roots,
        access: Some(access),
    };
    let retained = snapshot.retained_record(&admitted, request.reference.id)?;
    let mut witness_is_readable = witness_reader(snapshot, scope, live);
    let (status, record) = project_saved_work(
        request,
        &disclosure,
        retained.as_ref(),
        snapshot.now_ms,
        |reference| witness_is_readable(scope.index, reference),
    )?;
    let view = request.view.unwrap_or_default();
    let citations: Vec<_> = record
        .as_ref()
        .filter(|_| view == WorkView::Trace)
        .map(|row| {
            row.citations
                .iter()
                .map(|cite| cite.reference.clone())
                .collect()
        })
        .unwrap_or_default();
    if status == WorkStatus::Found && request.cursor.is_some() && offset >= citations.len() {
        return Ok(ReadWorkResult::new(refusal(ReadRefusal::CursorExpired)));
    }
    let page = WorkPage {
        status,
        view,
        reference: request.reference,
        disclosure: access.level(),
        record,
        references: Vec::new(),
        next_cursor: None,
    };
    let mut result = ReadWorkResult::from_page(page);
    if !bounds.fits(&result) {
        return over_budget(&result);
    }
    let ReadWorkOutcome::Page(page) = &mut result.result else {
        unreachable!()
    };
    for (ordinal, reference) in citations
        .iter()
        .enumerate()
        .skip(offset)
        .take(usize::from(bounds.limit))
    {
        live()?;
        let entry = trace_entry(snapshot, &admitted, &disclosure, reference)?;
        page.references.push(entry);
        let old_cursor = page.next_cursor.take();
        page.next_cursor = if ordinal + 1 < citations.len() {
            Some(codec.seal(CURSOR, &context, &u32::try_from(ordinal + 1)?)?)
        } else {
            None
        };
        let size = size_page(page)?;
        if size > bounds.max_bytes {
            if page.references.len() == 1 {
                return Ok(ReadWorkResult::new(refusal(ReadRefusal::ByteLimit {
                    required_bytes: Some(size),
                })));
            }
            page.references.pop();
            page.next_cursor = old_cursor;
            break;
        }
    }
    Ok(result)
}

fn size_page(page: &WorkPage) -> Result<u32> {
    let wire = serde_json::json!({"schema": READ_WORK_SCHEMA, "result": page});
    Ok(u32::try_from(serde_json::to_vec(&wire)?.len())?)
}

fn over_budget(result: &ReadWorkResult) -> Result<ReadWorkResult> {
    let size = u32::try_from(serde_json::to_vec(result)?.len())?;
    Ok(ReadWorkResult::new(refusal(ReadRefusal::ByteLimit {
        required_bytes: Some(size),
    })))
}

fn trace_entry(
    snapshot: &ReadSnapshot<'_>,
    admitted: &RecordScope,
    disclosure: &WorkDisclosure<'_>,
    reference: &RecordReference,
) -> Result<WorkTraceEntry> {
    let class = WorkReadClass::of(reference.class);
    let mut entry = WorkTraceEntry {
        reference: reference.clone(),
        retained_locator: reference.locator.clone(),
        status: WorkTraceStatus::Unresolved,
    };
    if let Some(class) = class {
        let retained = snapshot.retained_record(admitted, reference.id)?;
        let request = ReadWork {
            reference: WorkReadRef {
                class,
                id: reference.id,
            },
            view: None,
            limit: None,
            max_bytes: None,
            cursor: None,
        };
        // A trace entry can carry the target locator and status only.
        let (status, projected) = project_saved_work(
            &request,
            disclosure,
            retained.as_ref(),
            snapshot.now_ms,
            |_| Ok(false),
        )?;
        entry.status = match status {
            WorkStatus::Found => {
                let locator = projected.and_then(|record| record.locator);
                if reference.locator.is_some() && locator != reference.locator {
                    WorkTraceStatus::Unresolved
                } else {
                    entry.retained_locator = locator;
                    WorkTraceStatus::Resolved
                }
            }
            WorkStatus::Expired => WorkTraceStatus::Expired,
            WorkStatus::NotFound => {
                if retained.is_some() {
                    entry.retained_locator = None;
                    entry.reference.locator = None;
                }
                WorkTraceStatus::Missing
            }
        };
    }
    Ok(entry)
}
