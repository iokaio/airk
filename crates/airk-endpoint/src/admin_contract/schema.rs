// SPDX-License-Identifier: Apache-2.0
//! JSON Schema for the I3 contract (split plan U47 generation pilot).
//!
//! `document()` renders the schema of the types the browser adapter reads and
//! sends. The checked-in copy, `packages/contracts-gen/i3.schema.json`, is
//! pinned by the `admin_contract_schema` test; `scripts/dev/contract_types.py
//! i3` renders the TypeScript types from it. Formats of identities and
//! secrets, and constant fields, are written here by hand. The page
//! addresses are exported for browser navigation. Transport admission
//! inputs and outcomes stay server-side.
use super::{
    AcknowledgedMutationCall, AdminCode, Envelope, MutationPreparation, OperationRow,
    PreparedMutationCall, RecoverMutationCall, ReviewedCall,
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
    root::<super::local::OpeningRequest>(&mut generator, &mut roots);
    root::<super::local::IndexStatusRequest>(&mut generator, &mut roots);
    root::<airk_core::missing_exclusions::MissingExclusionsRequest>(&mut generator, &mut roots);
    root::<airk_core::missing_exclusions::MissingExclusions>(&mut generator, &mut roots);
    root::<airk_core::missing_exclusions::RenamedExclusions>(&mut generator, &mut roots);
    root::<airk_core::catalog_source_draft::FolderTracking>(&mut generator, &mut roots);
    root::<airk_core::catalog_setup::UntrackedSetupFolder>(&mut generator, &mut roots);
    root::<OperationRow>(&mut generator, &mut roots);
    root::<airk_core::service_logs::LogKind>(&mut generator, &mut roots);
    root::<airk_core::service_logs::PreviousServiceExit>(&mut generator, &mut roots);
    // The row of the `agent_catalog` values below.
    root::<airk_core::workbench_owner::agent_catalog::AgentCatalogRow>(&mut generator, &mut roots);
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
    root::<airk_core::combined_reads::query_scope::IndexWatchState>(&mut generator, &mut roots);
    // After the 1.9 skill types above, which leave with their screens. Until then
    // the parts of these that share a name with them get a number.
    use airk_core::personal_skills as skills;
    root::<skills::SkillFolder>(&mut generator, &mut roots);
    root::<skills::SkillOperation>(&mut generator, &mut roots);
    root::<skills::SkillApply>(&mut generator, &mut roots);
    root::<skills::SkillCompare>(&mut generator, &mut roots);
    root::<skills::SkillInventory>(&mut generator, &mut roots);
    root::<skills::SkillReview>(&mut generator, &mut roots);
    root::<skills::SkillResult>(&mut generator, &mut roots);
    root::<skills::SkillComparison>(&mut generator, &mut roots);
    root::<skills::SkillRefusal>(&mut generator, &mut roots);
    use super::agent_setup as agents;
    use airk_core::agent_clients::{check::ConnectionReport, setup};
    root::<agents::AgentSetupStatus>(&mut generator, &mut roots);
    root::<agents::AgentSetupConfig>(&mut generator, &mut roots);
    root::<agents::AgentSetupTest>(&mut generator, &mut roots);
    root::<agents::AgentSetupPreview>(&mut generator, &mut roots);
    root::<agents::AgentSetupApply>(&mut generator, &mut roots);
    root::<agents::StartupRead>(&mut generator, &mut roots);
    root::<agents::StartupSave>(&mut generator, &mut roots);
    root::<agents::StartupStatus>(&mut generator, &mut roots);
    root::<ConnectionReport>(&mut generator, &mut roots);
    root::<setup::ClientConfig>(&mut generator, &mut roots);
    root::<setup::ClientReview>(&mut generator, &mut roots);
    root::<setup::ClientResult>(&mut generator, &mut roots);
    root::<airk_core::agent_usage::AgentUsageRequest>(&mut generator, &mut roots);
    root::<airk_core::agent_usage::AgentUsage>(&mut generator, &mut roots);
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
        "browser_pages": super::local::BROWSER_PAGES,
        "agent_catalog": airk_core::workbench_owner::agent_catalog::static_catalog(),
        "skill_name_pattern": airk_core::skill_catalog::SKILL_NAME_PATTERN,
    })
}
