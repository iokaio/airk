// SPDX-License-Identifier: Apache-2.0
//! Sequence-fenced Workbench trail queries.

use super::{Caller, Scope, cursor::Codec};
use airk_core::{
    index_catalog::IndexId,
    workbench_records::{
        Action, Capture, CitationRefusal, Observation, SnapshotStatus, SourceLocator, Status,
        WitnessKind, WorkbenchId, reads::*, trail_management::*,
    },
};
use airk_store::service::workbench_records::{
    DispositionPublication, ReadSnapshot, RecordScope, TRAIL_SCAN_LIMIT,
};
use anyhow::Result;
use std::collections::BTreeMap;

const CURSOR: &[u8] = b"airk/trail-query/1";

pub(super) fn check_source(
    scope: &Scope,
    source: &SourceLocator,
    mcp: bool,
    publications: &mut BTreeMap<IndexId, Option<DispositionPublication>>,
) -> Result<SnapshotStatus, CitationRefusal> {
    let member = scope
        .trail_members
        .get(&source.index_id)
        .filter(|member| {
            member.allows_path(source.source_root_id, &source.source_relative_path, mcp)
        })
        .ok_or(CitationRefusal::OutOfScope)?;
    let (root, path) =
        DispositionPublication::locate(&member.backing, member.roots.iter(), source)?;
    let publication = publications
        .entry(source.index_id)
        .or_insert_with(|| DispositionPublication::open(&member.backing).ok());
    publication
        .as_ref()
        .map_or(Ok(SnapshotStatus::CouldNotVerify), |publication| {
            publication.check(&path, root, source)
        })
}

pub(super) fn query(
    codec: &Codec,
    snapshot: &ReadSnapshot<'_>,
    scope: &Scope,
    caller: Caller,
    query: &TrailQuery,
    live: &impl Fn() -> Result<()>,
) -> Result<TrailQueryResult> {
    let bounds = query.validate()?;
    let requested = query.capture.unwrap_or(Capture::Outline);
    let capture = if caller.is_owner() {
        requested
    } else {
        Capture::Outline
    };
    let mut page = empty_page(Some(scope.index), capture);
    let session = match query.session.unwrap_or_default() {
        SessionSelector::Exact(id) => Some(id),
        SessionSelector::Current(_) => scope.current.as_ref().map(|session| session.id),
    };
    let Some(session) = session else {
        return Ok(if query.cursor.is_some() {
            TrailQueryResult::new(TrailQueryOutcome::Refused(ReadRefusal::CursorExpired))
        } else {
            TrailQueryResult::from_page(page)
        });
    };
    if query.path.as_ref().is_some_and(|path| {
        !scope.roots.contains(&path.source_root_id)
            && !scope.trail_members.values().any(|member| {
                member.allows_path(path.source_root_id, &path.source_relative_path, true)
            })
    }) {
        anyhow::bail!("Workbench path outside admitted roots");
    }
    let roots: Vec<_> = scope.roots.iter().copied().collect();
    let admitted = RecordScope::new(scope.index, roots.iter().copied());
    let current = scope.current.as_ref().filter(|live| live.id == session);
    if scope.exact_mcp_session
        && !snapshot.trail_has_mcp_scope(&admitted, session, scope.identity)?
    {
        return Ok(if query.cursor.is_some() {
            TrailQueryResult::new(TrailQueryOutcome::Refused(ReadRefusal::CursorExpired))
        } else {
            TrailQueryResult::from_page(page)
        });
    }
    let head = snapshot.sequence_head(&admitted, session)?;
    if head.is_none() && current.is_none() {
        return Ok(if query.cursor.is_some() {
            TrailQueryResult::new(TrailQueryOutcome::Refused(ReadRefusal::CursorExpired))
        } else {
            TrailQueryResult::from_page(page)
        });
    }
    let policy = snapshot.activity_policy()?;
    page.session_id = Some(session);
    page.write_folder_outside_project =
        snapshot.write_folder_outside_project(&admitted, session)?;
    page.recording = if !policy.enabled {
        Recording::Off
    } else if current.is_some() {
        Recording::On
    } else {
        Recording::Unknown
    };
    page.client_coverage = current.map_or(ClientCoverage::Unknown, |live| live.client);
    page.supported_capture = current
        .filter(|live| live.client == ClientCoverage::Supported)
        .and(policy.capture);
    let binding = TrailCursorContext {
        scope: scope.bind_cursor(query.selector_fingerprint()?),
        disclosure: capture,
        session_id: session,
    };
    let head = head.unwrap_or(0);
    let (after, fence) = match &query.cursor {
        Some(token) => {
            match codec.open::<(u64, u64)>(CURSOR, &binding, token).and_then(
                |(examined_sequence, high_water_sequence)| {
                    TrailCursorBinding {
                        context: binding.clone(),
                        examined_sequence,
                        high_water_sequence,
                    }
                    .resume(&binding)
                },
            ) {
                Ok((after, fence)) if fence <= head => (after, fence),
                _ => {
                    return Ok(TrailQueryResult::new(TrailQueryOutcome::Refused(
                        ReadRefusal::CursorExpired,
                    )));
                }
            }
        }
        None => (query.since_seq.unwrap_or(0).min(head), head),
    };
    let mut disclosure = TrailDisclosure {
        index: scope.index,
        session,
        roots: &roots,
        requested,
        admitted: capture,
        // The persisted event contract contains no path-safety proof for
        // arbitrary command or statement prose.
        full_text_safe: false,
        test_labels_safe: false,
    };
    let mut publications = BTreeMap::new();
    let mut seen = 0;
    let mut processed = after;
    let mut omitted = 0;
    let mut paused = false;
    let mut prior = None;
    let mut checkpoints = Vec::new();
    snapshot.scan_trail(&admitted, session, after, fence, |row| {
        live()?;
        seen += 1;
        if row.retention.expired_at(snapshot.now_ms) {
            processed = row.sequence;
            return Ok(true);
        }
        // Preserve unavailable positions for every filter without testing
        // a withheld path, observation kind or time against that filter.
        let mcp = if let Observation::McpRead(read) = &row.event {
            Some(read)
        } else {
            None
        };
        if scope.exact_mcp_session && mcp.is_none_or(|read| read.scope_identity != scope.identity) {
            processed = row.sequence;
            return Ok(true);
        }
        let project_row = row.has_foreign_evidence() || !scope.trail_members.is_empty();
        let status = if mcp.is_some_and(|read| {
            read.publications.members.iter().any(|member| {
                scope
                    .trail_members
                    .get(&member.index_id)
                    .is_none_or(|admitted| {
                        read.scope_identity != scope.identity && !admitted.fully_admitted()
                    })
            })
        }) {
            Err(airk_core::workbench_records::CitationRefusal::OutOfScope)
        } else if project_row {
            row.event
                .locators()
                .iter()
                .try_fold(None, |aggregate, source| {
                    let next = check_source(scope, source, mcp.is_some(), &mut publications)?;
                    Ok(Some(match (aggregate, next) {
                        (Some(SnapshotStatus::Changed), _) | (_, SnapshotStatus::Changed) => {
                            SnapshotStatus::Changed
                        }
                        (Some(SnapshotStatus::CouldNotVerify), _)
                        | (_, SnapshotStatus::CouldNotVerify) => SnapshotStatus::CouldNotVerify,
                        _ => SnapshotStatus::Current,
                    }))
                })
        } else {
            Ok(None)
        };
        // Decision 88 rows name a root-relative path without a locator. A
        // path grant discloses only rows inside the granted paths.
        let status = match (status, row.event.workspace_path()) {
            (Ok(status), Some((root, path)))
                if project_row
                    && !scope
                        .trail_members
                        .get(&row.index_id)
                        .is_some_and(|member| member.allows_path(root, path, false)) =>
            {
                let _ = status;
                Err(airk_core::workbench_records::CitationRefusal::OutOfScope)
            }
            (status, _) => status,
        };
        if status.is_ok() && !query.matches(&row) {
            processed = row.sequence;
            return Ok(true);
        }
        let before = (page.events.len(), page.unavailable.len());
        if before.0 + before.1 == usize::from(bounds.limit) {
            paused = true;
            return Ok(false);
        }
        disclosure.test_labels_safe = row.witness.kind == WitnessKind::TypedReceipt;
        if let Err(reason) = status {
            page.unavailable.push(UnavailableTrailRow {
                sequence: row.sequence,
                turn_id: row.turn_id,
                reason,
            });
        } else {
            let projected = if project_row {
                project_event_with_source(&row, &disclosure, snapshot.now_ms, |_| true)
            } else {
                project_event(&row, &disclosure, snapshot.now_ms)
            };
            let Some(mut event) = projected else {
                omitted += 1;
                processed = row.sequence;
                return Ok(true);
            };
            event.snapshot_status = status?;
            page.events.push(event);
        }
        page.next_cursor = continuation(codec, &binding, row.sequence, fence)?;
        enrich(&mut page, omitted, false);
        let size = wire_size(&page)?;
        if size > bounds.max_bytes {
            if before == (0, 0) {
                prior = Some(size);
            }
            page.events.truncate(before.0);
            page.unavailable.truncate(before.1);
            paused = true;
            return Ok(false);
        }
        checkpoints.push((processed, omitted, before));
        processed = row.sequence;
        Ok(true)
    })?;
    if let Some(required_bytes) = prior {
        return Ok(TrailQueryResult::new(TrailQueryOutcome::Refused(
            ReadRefusal::ByteLimit {
                required_bytes: Some(required_bytes),
            },
        )));
    }
    let scan_limited = !paused && seen == TRAIL_SCAN_LIMIT && processed < fence;
    if !paused && !scan_limited {
        processed = fence;
    }
    page.next_cursor = continuation(codec, &binding, processed, fence)?;
    enrich(&mut page, omitted, scan_limited);
    loop {
        let size = wire_size(&page)?;
        if size <= bounds.max_bytes {
            return Ok(TrailQueryResult::from_page(page));
        }
        if page.events.len() + page.unavailable.len() < 2 {
            return Ok(TrailQueryResult::new(TrailQueryOutcome::Refused(
                ReadRefusal::ByteLimit {
                    required_bytes: Some(size),
                },
            )));
        }
        let (processed, omitted, before) = checkpoints.pop().expect("each event has a checkpoint");
        page.events.truncate(before.0);
        page.unavailable.truncate(before.1);
        page.next_cursor = continuation(codec, &binding, processed, fence)?;
        enrich(&mut page, omitted, false);
    }
}

pub(super) fn sessions(
    snapshot: &ReadSnapshot<'_>,
    scope: &Scope,
    query: TrailSessionsQuery,
    live: &impl Fn() -> Result<()>,
) -> Result<TrailSessionsPage> {
    let roots: Vec<_> = scope.roots.iter().copied().collect();
    let admitted = RecordScope::new(scope.index, roots.iter().copied());
    let mut sessions = Vec::new();
    let scan_limited = snapshot.scan_sessions(&admitted, query.after, |row| {
        live()?;
        if sessions.last() != Some(&row.session_id)
            && trail_event_visible(&row, scope.index, &roots, snapshot.now_ms)
        {
            sessions.push(row.session_id);
        }
        Ok(())
    })?;
    // A continuation only names a session whose identity was already visible.
    // A page blocked entirely by unavailable events discloses the scan limit.
    let next_after = scan_limited.then(|| sessions.last().copied()).flatten();
    Ok(TrailSessionsPage {
        schema: TRAIL_SESSIONS_SCHEMA,
        index_id: scope.index,
        sessions,
        next_after,
        scan_limited,
    })
}

pub(super) fn empty_page(
    index: Option<airk_core::index_catalog::IndexId>,
    capture: Capture,
) -> TrailPage {
    TrailPage {
        status: if index.is_some() {
            TrailStatus::NoSession
        } else {
            TrailStatus::NotIndexed
        },
        index_id: index,
        session_id: None,
        recording: Recording::Unknown,
        client_coverage: ClientCoverage::Unknown,
        supported_capture: None,
        disclosed_capture: capture,
        events: Vec::new(),
        unavailable: Vec::new(),
        write_folder_outside_project: false,
        gaps: Vec::new(),
        summary: TrailSummary::default(),
        comparisons: Vec::new(),
        related_leads: Vec::new(),
        lead_coverage: LeadCoverage::Unavailable,
        next_cursor: None,
    }
}

fn wire_size(page: &TrailPage) -> Result<u32> {
    let envelope = serde_json::json!({"schema": TRAIL_QUERY_SCHEMA, "result": page});
    Ok(u32::try_from(serde_json::to_vec(&envelope)?.len())?)
}

fn continuation(
    codec: &Codec,
    binding: &TrailCursorContext,
    after: u64,
    fence: u64,
) -> Result<Option<String>> {
    if after < fence {
        return Ok(Some(codec.seal(CURSOR, binding, &(after, fence))?));
    }
    Ok(None)
}

fn enrich(page: &mut TrailPage, omitted: u32, scan_limited: bool) {
    page.status = trail_status(
        TrailBinding::Session {
            recording: page.recording,
            client: page.client_coverage,
        },
        !page.events.is_empty() || !page.unavailable.is_empty(),
    );
    page.summary = TrailSummary::default();
    page.comparisons.clear();
    let mut turns = BTreeMap::new();
    let mut gaps = Vec::new();
    for projected in &page.events {
        let row = &projected.row;
        for gap in &row.gaps {
            add_gap(&mut gaps, TrailReadGapKind::Recorded(gap.kind), gap.count);
        }
        if projected.withheld_text {
            add_gap(
                &mut gaps,
                TrailReadGapKind::Projected(ReadGapKind::UndisclosedText),
                Some(1),
            );
        }
        match &row.event {
            Observation::FileAction {
                action: Action::Edit,
                source,
            } if !page.summary.edited_locations.contains(source) => {
                page.summary.edited_locations.push(source.clone());
            }
            Observation::TestReceipt { .. } => page.summary.test_receipt_event_ids.push(row.id),
            _ => {}
        }
        let Some(turn_id) = row.turn_id else {
            continue;
        };
        let ordinal = *turns.entry(turn_id).or_insert_with(|| {
            let ordinal = page.comparisons.len();
            page.comparisons.push(TurnComparison {
                turn_id,
                asserted_event_ids: Vec::new(),
                observed_event_ids: Vec::new(),
                executions: Vec::new(),
            });
            ordinal
        });
        let turn = &mut page.comparisons[ordinal];
        match row.status {
            Status::Asserted => turn.asserted_event_ids.push(row.id),
            Status::Observed => turn.observed_event_ids.push(row.id),
        }
        match row.event {
            Observation::CommandLaunch { execution_id, .. } => {
                execution(turn, execution_id);
            }
            Observation::CommandExit {
                execution_id,
                termination,
            } if termination != airk_core::agent_assist::receipt::Termination::Unknown => {
                execution(turn, execution_id).termination = Some(termination);
            }
            Observation::OutputAssertion { execution_id, .. } => {
                execution(turn, execution_id)
                    .output_check_event_ids
                    .push(row.id);
            }
            _ => {}
        }
    }
    if omitted > 0 {
        add_gap(
            &mut gaps,
            TrailReadGapKind::Projected(ReadGapKind::SourceScopeOmitted),
            Some(omitted),
        );
    }
    if scan_limited {
        add_gap(
            &mut gaps,
            TrailReadGapKind::Projected(ReadGapKind::ScanLimited),
            None,
        );
    }
    page.gaps = gaps;
}

fn execution(turn: &mut TurnComparison, id: WorkbenchId) -> &mut ExecutionComparison {
    let ordinal = turn
        .executions
        .iter()
        .position(|entry| entry.execution_id == id)
        .unwrap_or_else(|| {
            turn.executions.push(ExecutionComparison {
                execution_id: id,
                termination: None,
                output_check_event_ids: Vec::new(),
            });
            turn.executions.len() - 1
        });
    &mut turn.executions[ordinal]
}

fn add_gap(gaps: &mut Vec<TrailReadGap>, kind: TrailReadGapKind, count: Option<u32>) {
    if let Some(existing) = gaps.iter_mut().find(|gap| gap.kind == kind) {
        existing.count = existing.count.zip(count).map(|(a, b)| a.saturating_add(b));
    } else {
        gaps.push(TrailReadGap { kind, count });
    }
}
