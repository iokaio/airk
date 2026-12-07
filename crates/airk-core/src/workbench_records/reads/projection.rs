// SPDX-License-Identifier: Apache-2.0
//! Read projections over native observations, with no additional authority.

use super::super::{
    Action, Capture, GapKind, Observation, RecordBody, RecordReference, SourceLocator, Status,
    TrailEvent, WitnessReference, WorkRecord, WorkbenchId,
};
use super::{
    CitationRelation, ReadWork, SavedWorkBody, SavedWorkRecord, SavedWorkText, WorkAccess,
    WorkCitation, WorkDisclosureLevel,
};
use crate::index_catalog::{IndexId, SourceRootId};
use anyhow::Result;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Recording {
    On,
    Off,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ClientCoverage {
    Supported,
    Unsupported,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TrailBinding {
    NotIndexed,
    NoSession,
    Session {
        recording: Recording,
        client: ClientCoverage,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TrailStatus {
    Found,
    Empty,
    RecordingOff,
    UnsupportedClient,
    NotIndexed,
    NoSession,
}

pub fn trail_status(binding: TrailBinding, has_rows: bool) -> TrailStatus {
    match binding {
        TrailBinding::NotIndexed => TrailStatus::NotIndexed,
        TrailBinding::NoSession => TrailStatus::NoSession,
        TrailBinding::Session { .. } if has_rows => TrailStatus::Found,
        TrailBinding::Session {
            recording: Recording::Off,
            ..
        } => TrailStatus::RecordingOff,
        TrailBinding::Session {
            client: ClientCoverage::Unsupported,
            ..
        } => TrailStatus::UnsupportedClient,
        TrailBinding::Session { .. } => TrailStatus::Empty,
    }
}

/// Trusted observations supplied by the native read owner, outside tool input.
pub struct TrailDisclosure<'a> {
    pub index: IndexId,
    pub session: WorkbenchId,
    pub roots: &'a [SourceRootId],
    pub requested: Capture,
    pub admitted: Capture,
    pub full_text_safe: bool,
    pub test_labels_safe: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectedEvent {
    pub row: TrailEvent,
    pub disclosed_capture: Capture,
    pub withheld_text: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot_status: Option<super::super::SnapshotStatus>,
}

/// Visibility shared by the retained session roster and each exact trail read.
pub fn trail_event_visible(
    row: &TrailEvent,
    index: IndexId,
    roots: &[SourceRootId],
    now_ms: u64,
) -> bool {
    !matches!(row.event, Observation::CaseWitness(_))
        && !row.retention.expired_at(now_ms)
        && row.index_id == index
        && !row.has_foreign_evidence()
        && row
            .event
            .locators()
            .iter()
            .all(|locator| locator_in_scope(locator, index, roots))
        && row
            .event
            .workspace_path()
            .is_none_or(|(root, _)| roots.contains(&root))
}

/// Scope checks precede release. Preserve accepted metadata and redact
/// free text without pretending the projected row is the stored byte image.
pub fn project_event(
    row: &TrailEvent,
    disclosure: &TrailDisclosure<'_>,
    now_ms: u64,
) -> Option<ProjectedEvent> {
    project_event_with_source(row, disclosure, now_ms, |source| {
        locator_in_scope(source, disclosure.index, disclosure.roots)
    })
}

/// The caller verifies each located event against the live evidence index and scope.
pub fn project_event_with_source(
    row: &TrailEvent,
    disclosure: &TrailDisclosure<'_>,
    now_ms: u64,
    source_in_scope: impl FnMut(&SourceLocator) -> bool,
) -> Option<ProjectedEvent> {
    if row.session_id != disclosure.session
        || row.index_id != disclosure.index
        || row.retention.expired_at(now_ms)
        || !row.event.locators().iter().all(source_in_scope)
        || row
            .event
            .workspace_path()
            .is_some_and(|(root, _)| !disclosure.roots.contains(&root))
    {
        return None;
    }
    let scoped = row
        .capture
        .narrower(disclosure.requested)
        .narrower(disclosure.admitted);
    let path_safe = !row.gaps.iter().any(|gap| gap.kind == GapKind::OutOfRoot);
    let capture = if disclosure.full_text_safe && path_safe {
        scoped
    } else {
        Capture::Outline
    };
    let mut projected = row.clone();
    let withheld_text = match &mut projected.event {
        Observation::AgentStatement { statement_text } if capture == Capture::Outline => {
            statement_text.take().is_some()
        }
        Observation::AgentDecision(row) if capture == Capture::Outline => row.decision.clear_text(),
        Observation::CommandLaunch { command_text, .. } if capture == Capture::Outline => {
            command_text.take().is_some()
        }
        Observation::TestReceipt { failing_names, .. }
            if !disclosure.test_labels_safe
                || !path_safe
                || !failing_names.iter().all(|label| safe_test_label(label)) =>
        {
            let withheld = !failing_names.is_empty();
            failing_names.clear();
            withheld
        }
        _ => false,
    };
    Some(ProjectedEvent {
        row: projected,
        disclosed_capture: capture,
        withheld_text,
        snapshot_status: None,
    })
}

/// A structured test identifier is safe for local trail storage and disclosure.
pub fn safe_test_label(label: &str) -> bool {
    label.len() <= 256
        && label.split("::").all(|component| {
            !component.is_empty()
                && component
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct TurnWitnesses {
    pub asserted_event_ids: Vec<WorkbenchId>,
    pub observed_event_ids: Vec<WorkbenchId>,
}

pub fn turn_witnesses(
    rows: &[TrailEvent],
    index: IndexId,
    session: WorkbenchId,
    turn: WorkbenchId,
) -> TurnWitnesses {
    let mut result = TurnWitnesses::default();
    for row in rows.iter().filter(|row| {
        row.index_id == index && row.session_id == session && row.turn_id == Some(turn)
    }) {
        match row.status {
            Status::Observed => result.observed_event_ids.push(row.id),
            Status::Asserted => result.asserted_event_ids.push(row.id),
        }
    }
    result
}

/// The caller supplies one admitted bounded comparison slice. A lead without
/// an open witness says nothing about unrecorded reads.
pub fn has_witnessed_open(locator: &SourceLocator, rows: &[TrailEvent]) -> bool {
    rows.iter().any(|row| {
        matches!(&row.event,
            Observation::FileAction { action: Action::Read, source }
                if row.status == Status::Observed
                    && source.index_id == locator.index_id
                    && source.source_root_id == locator.source_root_id
                    && source.publication == locator.publication
                    && source.source_relative_path == locator.source_relative_path
        )
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkStatus {
    Found,
    Expired,
    NotFound,
}

/// Native admission selects the effective mode. Missing admission is
/// indistinguishable from a missing record.
pub struct WorkDisclosure<'a> {
    pub index: IndexId,
    pub roots: &'a [SourceRootId],
    pub access: Option<WorkAccess>,
}

pub fn project_saved_work(
    request: &ReadWork,
    disclosure: &WorkDisclosure<'_>,
    retained: Option<&WorkRecord>,
    now_ms: u64,
    witness_is_readable: impl FnMut(&WitnessReference) -> Result<bool>,
) -> Result<(WorkStatus, Option<SavedWorkRecord>)> {
    let Some(access) = disclosure.access else {
        return Ok((WorkStatus::NotFound, None));
    };
    if let WorkAccess::BrowserDetail { reference } = access
        && (request.reference != reference
            || request.view != Some(crate::workbench_records::reads::WorkView::Detail)
            || request.cursor.is_some())
    {
        return Ok((WorkStatus::NotFound, None));
    }
    let Some(row) = retained.filter(|row| {
        row.index_id == disclosure.index
            && row.id == request.reference.id
            && row.body.class() == request.reference.class.into()
            && record_in_scope(row, disclosure)
    }) else {
        return Ok((WorkStatus::NotFound, None));
    };
    if row.retention.expired_at(now_ms) {
        return Ok((WorkStatus::Expired, None));
    }
    let record = project_admitted_work(row, access, witness_is_readable)?;
    Ok((WorkStatus::Found, Some(record)))
}

/// Projects an admitted snapshot. The read owner establishes which retained
/// trail targets are independently readable before their IDs reach full text.
pub fn project_admitted_work(
    row: &WorkRecord,
    access: WorkAccess,
    mut witness_is_readable: impl FnMut(&WitnessReference) -> Result<bool>,
) -> Result<SavedWorkRecord> {
    let full = access.level() == WorkDisclosureLevel::FullText;
    let mut disclosed_witnesses = Vec::new();
    if full {
        for witness in row.body.witnesses() {
            if witness_is_readable(witness)? {
                disclosed_witnesses.push(*witness);
            }
        }
    }
    let (title, decision_owner, locator, body) = match &row.body {
        RecordBody::Decision {
            text,
            decided_by,
            authority,
            scope,
            ..
        } => (
            "Decision".into(),
            Some(decided_by.clone()),
            None,
            full.then(|| SavedWorkBody::Decision {
                text: text.clone(),
                authority: *authority,
                scope: scope.clone(),
            }),
        ),
        RecordBody::Brief {
            version,
            purpose,
            recipient,
            text,
            ..
        } => (
            format!("Brief v{version}"),
            None,
            None,
            full.then(|| SavedWorkBody::Brief {
                version: *version,
                purpose: purpose.clone(),
                recipient: recipient.clone(),
                text: text.clone(),
            }),
        ),
        RecordBody::ReviewNote {
            text,
            author,
            disposition,
            ..
        } => (
            "Review note".into(),
            None,
            None,
            full.then(|| SavedWorkBody::ReviewNote {
                text: text.clone(),
                author: author.clone(),
                disposition: *disposition,
            }),
        ),
        RecordBody::SelectedEvidence {
            source,
            excerpt,
            excerpt_state,
            ..
        } => (
            "Selected evidence".into(),
            None,
            Some(source.clone()),
            full.then(|| SavedWorkBody::SelectedEvidence {
                excerpt: excerpt.clone(),
                excerpt_state: *excerpt_state,
                witnesses: disclosed_witnesses,
            }),
        ),
        RecordBody::ChangeReport {
            requested,
            decided_by,
            rationale,
            changes,
            evidence,
            remaining,
        } => (
            "Change report".into(),
            None,
            None,
            full.then(|| SavedWorkBody::ChangeReport {
                requested: requested.clone(),
                decided_by: decided_by.clone(),
                rationale: rationale.clone(),
                changes: changes.clone(),
                evidence: evidence.clone(),
                remaining: remaining.clone(),
            }),
        ),
        RecordBody::Activity {
            session_id,
            through_sequence,
            state,
            ..
        } => (
            "Activity".into(),
            None,
            None,
            full.then_some(SavedWorkBody::Activity {
                session_id: *session_id,
                through_sequence: *through_sequence,
                state: *state,
                witnesses: disclosed_witnesses,
            }),
        ),
        RecordBody::SavedQuery { recipe } => (
            recipe.title.clone(),
            None,
            None,
            full.then(|| SavedWorkBody::SavedQuery {
                recipe: recipe.clone(),
            }),
        ),
        RecordBody::ReusableReadPlan { recipe } => (
            recipe.title.clone(),
            None,
            None,
            full.then(|| SavedWorkBody::ReusableReadPlan {
                recipe: recipe.clone(),
            }),
        ),
        RecordBody::Conversation { .. } => {
            unreachable!("conversation is never admitted by read_work")
        }
    };
    let citations = record_citations(&row.body)
        .into_iter()
        .map(|(relation, reference)| WorkCitation {
            relation,
            reference: reference.clone(),
        })
        .collect();
    let full_text = body.map(|body| SavedWorkText {
        saved_at_ms: row.saved_at_ms,
        retention: row.retention,
        body,
    });
    Ok(SavedWorkRecord {
        title,
        decision_owner,
        citations,
        locator,
        full_text,
    })
}

fn record_citations(body: &RecordBody) -> Vec<(CitationRelation, &RecordReference)> {
    let simple = |reference| (CitationRelation::Reference, reference);
    match body {
        RecordBody::Decision {
            corrects,
            references,
            ..
        } => corrects
            .iter()
            .map(|reference| (CitationRelation::Correction, reference))
            .chain(references.iter().map(simple))
            .collect(),
        RecordBody::Brief { references, .. } | RecordBody::ReviewNote { references, .. } => {
            references.iter().map(simple).collect()
        }
        RecordBody::ChangeReport {
            requested,
            decided_by,
            rationale,
            changes,
            evidence,
            remaining,
        } => [
            requested, decided_by, rationale, changes, evidence, remaining,
        ]
        .into_iter()
        .flatten()
        .flat_map(|statement| statement.references.iter().map(simple))
        .collect(),
        _ => Vec::new(),
    }
}

pub(super) fn record_locators(body: &RecordBody) -> impl Iterator<Item = &SourceLocator> {
    let direct = match body {
        RecordBody::SelectedEvidence { source, .. } => Some(source),
        _ => None,
    };
    direct.into_iter().chain(
        record_citations(body)
            .into_iter()
            .filter_map(|(_, reference)| reference.locator.as_ref()),
    )
}

fn locator_in_scope(locator: &SourceLocator, index: IndexId, roots: &[SourceRootId]) -> bool {
    locator.validate(index).is_ok() && roots.contains(&locator.source_root_id)
}

fn record_in_scope(row: &WorkRecord, disclosure: &WorkDisclosure<'_>) -> bool {
    record_locators(&row.body)
        .all(|locator| locator_in_scope(locator, disclosure.index, disclosure.roots))
}
