// SPDX-License-Identifier: Apache-2.0
//! Inert native Workbench observations. Admission and lifecycle belong to their owners.
use crate::{
    identity::{Incarnation, Sha256Digest},
    index_catalog::{IndexId, ScopeAtom, relative_path},
    scope_records::{SelectionOwnerKind, SelectionScopeRef},
    workbench_records::{Observation, Status, TrailEvent, WorkbenchId},
};
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::workbench_lifecycle::{
    WorkbenchOwnerEvent, WorkbenchTurnSnapshot, nullable, nullable_schema, sha256_schema,
};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkbenchEventScope {
    Turn {
        #[schemars(with = "String")]
        conversation_id: Incarnation,
        #[schemars(with = "String")]
        click_id: Incarnation,
    },
    Trail {
        #[schemars(with = "String")]
        index_id: IndexId,
        #[schemars(with = "String")]
        session_id: WorkbenchId,
    },
}

/// Native paging position. Transport cursors keep this address server-side.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchEventPosition {
    pub source_generation: Incarnation,
    pub scope: WorkbenchEventScope,
    pub after: u64,
    pub through: Option<u64>,
}

#[derive(Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkbenchNativeEvent {
    /// A validated 1C owner event, including the original turn cursor.
    Owner {
        event: Box<WorkbenchOwnerEvent>,
    },
    Trail {
        notice: WorkbenchTrailNotice,
    },
}

#[derive(Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkbenchEventSnapshot {
    /// The latest complete 1C turn snapshot observed under the original owner.
    Turn {
        turn: Box<WorkbenchTurnSnapshot>,
    },
    Trail {
        through_sequence: u64,
    },
}

pub const WORKBENCH_EVENT_PAGE_LIMIT: usize = 32;

/// A bounded observation supplied by the original host or the admitted record owner.
pub struct WorkbenchEventPage {
    pub events: Vec<WorkbenchNativeEvent>,
    pub snapshot: Option<WorkbenchEventSnapshot>,
    pub next: Option<WorkbenchEventPosition>,
    pub tail: WorkbenchEventPosition,
    pub gap: bool,
}

impl WorkbenchEventPage {
    /// Check a provider's page before either transport projects it.
    pub fn validate(
        &self,
        scope: &WorkbenchEventScope,
        source_generation: Incarnation,
        previous: Option<&WorkbenchEventPosition>,
        current: bool,
    ) -> Result<()> {
        let tail = &self.tail;
        let bounds = |position: &WorkbenchEventPosition| {
            position.scope == *scope && position.source_generation == source_generation
        };
        let max_sequence = match scope {
            WorkbenchEventScope::Turn { .. } => u64::from(u32::MAX),
            WorkbenchEventScope::Trail { .. } => crate::workbench_records::MAX_JSON_INTEGER,
        };
        ensure!(
            bounds(tail)
                && tail.through.is_none()
                && tail.after <= max_sequence
                && self.events.len() <= WORKBENCH_EVENT_PAGE_LIMIT,
            "invalid Workbench event page"
        );
        if let Some(position) = previous {
            ensure!(
                bounds(position) && position.after <= tail.after,
                "Workbench continuation changed scope or moved backwards"
            );
            ensure!(
                position
                    .through
                    .is_none_or(|through| { position.after <= through && through <= tail.after }),
                "invalid Workbench continuation bound"
            );
        }
        if let Some(snapshot) = &self.snapshot {
            match (scope, snapshot) {
                (
                    WorkbenchEventScope::Turn {
                        conversation_id,
                        click_id,
                    },
                    WorkbenchEventSnapshot::Turn { turn },
                ) => {
                    let receipt = &turn.receipt;
                    ensure!(
                        receipt.owner_id == source_generation
                            && receipt.conversation_id == *conversation_id
                            && receipt.click_id == *click_id,
                        "foreign turn snapshot"
                    );
                }
                (
                    WorkbenchEventScope::Trail { .. },
                    WorkbenchEventSnapshot::Trail { through_sequence },
                ) => {
                    ensure!(*through_sequence <= tail.after, "foreign trail snapshot");
                }
                _ => anyhow::bail!("foreign Workbench snapshot kind"),
            }
        }
        if current {
            ensure!(
                self.snapshot.is_some() && self.events.is_empty() && self.next.is_none(),
                "current observation must be a checkpoint"
            );
        }
        let mut after = previous.map_or(0, |position| position.after);
        let through = previous
            .and_then(|position| position.through)
            .or_else(|| self.next.as_ref().and_then(|next| next.through))
            .unwrap_or(tail.after);
        ensure!(through <= tail.after, "invalid Workbench page bound");
        for event in &self.events {
            let sequence = event.scoped_sequence(scope, source_generation)?;
            ensure!(
                after < sequence && sequence <= through,
                "invalid Workbench event order"
            );
            if matches!(scope, WorkbenchEventScope::Turn { .. }) && !self.gap {
                ensure!(
                    after.checked_add(1) == Some(sequence),
                    "undisclosed turn event gap"
                );
            }
            after = sequence;
        }
        if let Some(next) = &self.next {
            ensure!(
                bounds(next)
                    && !self.events.is_empty()
                    && next.after == after
                    && next.through == Some(through)
                    && after < through,
                "invalid Workbench next page"
            );
        } else if matches!(scope, WorkbenchEventScope::Turn { .. }) && !self.gap && !current {
            ensure!(after == through, "undisclosed tail gap");
        }
        Ok(())
    }
}

impl WorkbenchNativeEvent {
    pub fn scoped_sequence(
        &self,
        scope: &WorkbenchEventScope,
        generation: Incarnation,
    ) -> Result<u64> {
        match (scope, self) {
            (
                WorkbenchEventScope::Turn {
                    conversation_id,
                    click_id,
                },
                Self::Owner { event },
            ) => {
                let cursor = event.cursor();
                ensure!(
                    cursor.owner_id == generation
                        && cursor.conversation_id == *conversation_id
                        && cursor.click_id == *click_id
                        && cursor.sequence > 0,
                    "foreign turn event"
                );
                match event.as_ref() {
                    WorkbenchOwnerEvent::Turn { turn, .. } => {
                        ensure!(
                            turn.receipt.owner_id == generation
                                && turn.receipt.conversation_id == *conversation_id
                                && turn.receipt.click_id == *click_id,
                            "foreign turn event receipt"
                        );
                    }
                    WorkbenchOwnerEvent::Child { child, .. } => {
                        ensure!(
                            child.parent_click_id == *click_id,
                            "foreign child parent click"
                        );
                    }
                    _ => {}
                }
                Ok(u64::from(cursor.sequence))
            }
            (
                WorkbenchEventScope::Trail {
                    index_id,
                    session_id,
                },
                Self::Trail { notice },
            ) => {
                ensure!(
                    notice.index_id == *index_id && notice.session_id == *session_id,
                    "foreign trail notice"
                );
                Ok(notice.sequence)
            }
            _ => anyhow::bail!("foreign Workbench event kind"),
        }
    }
}

/// I2-specific read parameters for the authenticated Workbench owner channel.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchTrailReadRequest {
    #[schemars(with = "String")]
    pub index_id: IndexId,
    #[schemars(with = "String")]
    pub session_id: WorkbenchId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<WorkbenchTrailCursor>,
}

impl WorkbenchTrailReadRequest {
    pub fn scope(&self) -> WorkbenchEventScope {
        WorkbenchEventScope::Trail {
            index_id: self.index_id,
            session_id: self.session_id,
        }
    }

    /// Match a position against the independently authorized W4 owner and grant.
    pub fn position(
        &self,
        owner_id: Incarnation,
        grant: SelectionScopeRef,
    ) -> Result<Option<WorkbenchEventPosition>> {
        ensure!(
            grant.owner == SelectionOwnerKind::Window,
            "workbench trail requires a W4 grant"
        );
        self.cursor
            .as_ref()
            .map(|cursor| {
                ensure!(
                    cursor.owner_id == owner_id
                        && cursor.index_id == self.index_id
                        && cursor.session_id == self.session_id
                        && cursor.scope_identity == grant.scope_identity
                        && (1..=crate::workbench_records::MAX_JSON_INTEGER)
                            .contains(&cursor.sequence),
                    "workbench trail cursor scope mismatch"
                );
                Ok(WorkbenchEventPosition {
                    source_generation: grant.service_instance,
                    scope: self.scope(),
                    after: cursor.sequence,
                    through: None,
                })
            })
            .transpose()
    }

    /// Preserve the native notices and gap in the I2 owner outcome.
    pub fn project(
        &self,
        owner_id: Incarnation,
        grant: SelectionScopeRef,
        page: WorkbenchEventPage,
    ) -> Result<WorkbenchTrailReadOutcome> {
        let position = self.position(owner_id, grant)?;
        page.validate(
            &self.scope(),
            grant.service_instance,
            position.as_ref(),
            false,
        )?;
        let events = page
            .events
            .into_iter()
            .map(|event| match event {
                WorkbenchNativeEvent::Trail { notice } => Ok(WorkbenchTrailReadEvent {
                    cursor: WorkbenchTrailCursor {
                        owner_id,
                        index_id: self.index_id,
                        session_id: self.session_id,
                        scope_identity: grant.scope_identity,
                        sequence: notice.sequence,
                    },
                    notice,
                }),
                WorkbenchNativeEvent::Owner { .. } => anyhow::bail!("invalid trail notice"),
            })
            .collect::<Result<Vec<_>>>()?;
        let next_cursor = events.last().map(|event| event.cursor.clone());
        Ok(WorkbenchTrailReadOutcome::TrailRead {
            events,
            next_cursor,
            gap: page.gap,
        })
    }
}

/// An address in one admitted trail. Native authorization is checked independently.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchTrailCursor {
    #[schemars(with = "String")]
    pub owner_id: Incarnation,
    #[schemars(with = "String")]
    pub index_id: IndexId,
    #[schemars(with = "String")]
    pub session_id: WorkbenchId,
    #[schemars(schema_with = "sha256_schema")]
    pub scope_identity: Sha256Digest,
    pub sequence: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchTrailReadEvent {
    pub cursor: WorkbenchTrailCursor,
    pub notice: WorkbenchTrailNotice,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkbenchTrailReadOutcome {
    TrailRead {
        events: Vec<WorkbenchTrailReadEvent>,
        #[serde(deserialize_with = "nullable")]
        #[schemars(required, schema_with = "nullable_schema::<WorkbenchTrailCursor>")]
        next_cursor: Option<WorkbenchTrailCursor>,
        gap: bool,
    },
}

/// Content-free projection of a committed, admitted 1D trail row.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchTrailNotice {
    #[schemars(with = "String")]
    pub event_id: WorkbenchId,
    #[schemars(with = "String")]
    pub index_id: IndexId,
    #[schemars(with = "String")]
    pub session_id: WorkbenchId,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub turn_id: Option<WorkbenchId>,
    pub sequence: u64,
    pub status: WorkbenchTrailStatus,
    pub observation_kind: WorkbenchTrailObservationKind,
}

impl WorkbenchTrailNotice {
    /// Project a committed row after the record owner has checked retention and privacy.
    /// A located row must also match one of the currently admitted canonical roots.
    pub fn from_admitted_row(
        row: &TrailEvent,
        index_id: IndexId,
        session_id: WorkbenchId,
        roots: &[ScopeAtom],
    ) -> Option<Self> {
        if row.index_id != index_id
            || row.session_id != session_id
            || !(1..=crate::workbench_records::MAX_JSON_INTEGER).contains(&row.sequence)
        {
            return None;
        }
        if row.event.locators().iter().any(|locator| {
            locator.index_id != index_id
                || relative_path(&locator.source_relative_path, false).is_err()
                || locator.source_relative_path.chars().any(char::is_control)
                || !roots.iter().any(|root| {
                    root.matches_canonical(locator.source_root_id, &locator.source_relative_path)
                })
        }) || row.has_foreign_evidence()
            || row.event.workspace_path().is_some_and(|(root, path)| {
                !roots.iter().any(|atom| atom.matches_canonical(root, path))
            })
        {
            return None;
        }
        let observation_kind = match row.event {
            Observation::CommandLaunch { .. } => WorkbenchTrailObservationKind::CommandLaunch,
            Observation::CommandExit { .. } => WorkbenchTrailObservationKind::CommandExit,
            Observation::AgentStatement { .. } => WorkbenchTrailObservationKind::AgentStatement,
            Observation::AgentDecision(_) => WorkbenchTrailObservationKind::AgentDecision,
            Observation::OutputAssertion { .. } => WorkbenchTrailObservationKind::OutputAssertion,
            Observation::FileAction { .. } => WorkbenchTrailObservationKind::FileAction,
            Observation::TestReceipt { .. } => WorkbenchTrailObservationKind::TestReceipt,
            Observation::Gap => WorkbenchTrailObservationKind::Gap,
            Observation::McpRead(_) => WorkbenchTrailObservationKind::McpRead,
            Observation::CaseWitness(_) => return None,
            Observation::WorkspaceChange(_) => WorkbenchTrailObservationKind::WorkspaceChange,
            Observation::WorkspaceCoverage(_) => WorkbenchTrailObservationKind::WorkspaceCoverage,
        };
        Some(Self {
            event_id: row.id,
            index_id,
            session_id,
            turn_id: row.turn_id,
            sequence: row.sequence,
            observation_kind,
            status: match row.status {
                Status::Observed => WorkbenchTrailStatus::Observed,
                Status::Asserted => WorkbenchTrailStatus::Asserted,
            },
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchTrailStatus {
    Observed,
    Asserted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkbenchTrailObservationKind {
    McpRead,
    CommandLaunch,
    CommandExit,
    AgentStatement,
    AgentDecision,
    OutputAssertion,
    FileAction,
    TestReceipt,
    Gap,
    WorkspaceChange,
    #[serde(rename = "workspace_change_coverage")]
    WorkspaceCoverage,
}
