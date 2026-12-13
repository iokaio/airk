// SPDX-License-Identifier: Apache-2.0
//! JSON Schema for the I3 contract (split plan U47 generation pilot).
//!
//! `document()` renders the schema of the types the browser adapter reads and
//! sends. The checked-in copy, `packages/contracts-gen/i3.schema.json`, is
//! pinned by the `admin_contract_schema` test; `scripts/dev/contract_types.py
//! i3` renders the TypeScript types from it. Formats of identities and
//! secrets, and constant fields, are written here by hand. The Workbench
//! route roster is exported for browser navigation. Transport admission
//! inputs and outcomes stay server-side.
use super::{
    AcknowledgedMutationCall, AdminCode, Envelope, EventStreamRequest, MutationPreparation,
    OperationRow, PreparedMutationCall, RecoverMutationCall, ReviewedCall, StreamLine,
};
use schemars::{JsonSchema, Schema, SchemaGenerator, generate::SchemaSettings, json_schema};

/// A canonical 16-byte identity: 32 lowercase hexadecimal characters.
pub(super) fn incarnation(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type": "string", "pattern": "^[0-9a-f]{32}$"})
}

/// An optional canonical 16-byte identity.
pub(super) fn incarnation_option(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type": ["string", "null"], "pattern": "^[0-9a-f]{32}$"})
}

pub(super) fn envelope_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type": "string", "const": "airk-admin/1"})
}

pub(super) fn constant_true(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"const": true})
}

pub(super) fn constant_false(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"const": false})
}

fn root<T: JsonSchema>(generator: &mut SchemaGenerator, roots: &mut Vec<String>) {
    generator.subschema_for::<T>();
    roots.push(T::schema_name().into_owned());
}

/// The I3 schema document, with the root types listed in a fixed order.
pub fn document() -> serde_json::Value {
    let mut generator = SchemaSettings::draft2020_12().into_generator();
    let mut roots = Vec::new();
    root::<Envelope>(&mut generator, &mut roots);
    root::<AdminCode>(&mut generator, &mut roots);
    root::<StreamLine>(&mut generator, &mut roots);
    root::<EventStreamRequest>(&mut generator, &mut roots);
    root::<super::local::RecordDetailsRequest>(&mut generator, &mut roots);
    root::<airk_core::workbench_export::ExportRequest>(&mut generator, &mut roots);
    root::<super::local::ScoringStatusRequest>(&mut generator, &mut roots);
    root::<super::local::IndexStatusRequest>(&mut generator, &mut roots);
    root::<airk_core::workbench_owner::inventory::WorkbenchClientInventory>(
        &mut generator,
        &mut roots,
    );
    use airk_core::agent_assist::settings::workbench_permissions::{
        PermissionQuery, PermissionReview, PermissionUpdate,
    };
    root::<super::local::workbench::SkillQuery>(&mut generator, &mut roots);
    root::<airk_core::workbench_skills::AgentSkillInventory>(&mut generator, &mut roots);
    root::<airk_core::workbench_skills::SkillMutationResult>(&mut generator, &mut roots);
    root::<airk_core::workbench_skills::SkillFailure>(&mut generator, &mut roots);
    root::<airk_core::workbench_skills::SkillChange>(&mut generator, &mut roots);
    root::<PermissionQuery>(&mut generator, &mut roots);
    root::<PermissionReview>(&mut generator, &mut roots);
    root::<PermissionUpdate>(&mut generator, &mut roots);
    root::<airk_core::workbench_scoring::Status>(&mut generator, &mut roots);
    root::<airk_core::workbench_scoring::SearchScoring>(&mut generator, &mut roots);
    root::<super::local::workbench::BrowserPrepareTurn>(&mut generator, &mut roots);
    root::<airk_core::workbench_records::ProjectDispositionOutcome>(&mut generator, &mut roots);
    root::<airk_core::workbench_records::ProjectDispositionRequest>(&mut generator, &mut roots);
    root::<super::local::workbench::BrowserRecipeRequest>(&mut generator, &mut roots);
    root::<super::local::workbench::BrowserConfirmTurn>(&mut generator, &mut roots);
    root::<super::local::workbench::BrowserTurnAddress>(&mut generator, &mut roots);
    root::<super::local::workbench::feedback::BrowserFeedbackRequest>(&mut generator, &mut roots);
    root::<super::local::workbench::feedback::BrowserFeedbackResult>(&mut generator, &mut roots);
    root::<super::local::workbench::BrowserPermissionDecision>(&mut generator, &mut roots);
    root::<super::local::workbench::BrowserPermissionOutcome>(&mut generator, &mut roots);
    root::<super::local::workbench::BrowserPreview>(&mut generator, &mut roots);
    root::<super::local::workbench::BrowserTurnConfirmation>(&mut generator, &mut roots);
    root::<super::workbench_events::AdminEventStreamRequest>(&mut generator, &mut roots);
    root::<super::workbench_events::WorkbenchEventStreamRequest>(&mut generator, &mut roots);
    root::<super::workbench_events::WorkbenchStreamLine>(&mut generator, &mut roots);
    root::<OperationRow>(&mut generator, &mut roots);
    root::<airk_core::service_logs::ScopedLogRequest>(&mut generator, &mut roots);
    root::<airk_core::service_logs::ScopedLogPage>(&mut generator, &mut roots);
    root::<airk_core::service::ManagementRetry>(&mut generator, &mut roots);
    root::<airk_core::service_resources::ResourceConfiguration>(&mut generator, &mut roots);
    root::<ReviewedCall>(&mut generator, &mut roots);
    root::<MutationPreparation>(&mut generator, &mut roots);
    root::<PreparedMutationCall>(&mut generator, &mut roots);
    root::<RecoverMutationCall>(&mut generator, &mut roots);
    root::<AcknowledgedMutationCall>(&mut generator, &mut roots);
    root::<airk_core::agent_manual::AgentManualEntry>(&mut generator, &mut roots);
    root::<airk_core::agent_manual::AgentConfigRefusal>(&mut generator, &mut roots);
    root::<airk_core::agent_assist::settings::SettingsDocument>(&mut generator, &mut roots);
    root::<airk_core::agent_assist::settings::SettingsApply>(&mut generator, &mut roots);
    root::<airk_core::agent_workspace::WorkspaceScopeDefaultRequest>(&mut generator, &mut roots);
    root::<airk_core::agent_workspace::WorkspaceScopeDefaultsResult>(&mut generator, &mut roots);
    root::<airk_core::combined_reads::agent_evidence::AgentEvidence>(&mut generator, &mut roots);
    root::<airk_core::combined_reads::query_scope::IndexWatchState>(&mut generator, &mut roots);
    root::<airk_core::service_progress::VectorFileCounts>(&mut generator, &mut roots);
    let definitions: std::collections::BTreeMap<String, serde_json::Value> = generator
        .definitions()
        .iter()
        .map(|(name, schema)| (name.clone(), schema.clone()))
        .collect();
    serde_json::json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "airk admin I3 contract",
        "i3_contract": super::I3_CONTRACT,
        "roots": roots,
        "$defs": definitions,
        "workbench_routes": super::local::WORKBENCH_ROUTES,
        "agent_catalog": airk_core::workbench_owner::agent_catalog::static_catalog(),
    })
}
