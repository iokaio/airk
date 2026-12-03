// SPDX-License-Identifier: Apache-2.0
//! Native I2 handoff. These frames are separate from the renderer's SessionMethod.
use crate::{
    combined_reads::{QualifiedOrigin, SelectedScopeObservation},
    identity::Incarnation,
    workbench_packet::TurnRequest,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_CLAIM_TTL_MS: u64 = 5_000;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TurnKind {
    Work,
    ReadOnly,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EditMode {
    FullAccess,
    Automatic,
    AskBeforeEditing,
    ReadOnly,
}

impl From<crate::agent_assist::settings::workbench_permissions::PermissionLevel> for EditMode {
    fn from(level: crate::agent_assist::settings::workbench_permissions::PermissionLevel) -> Self {
        use crate::agent_assist::settings::workbench_permissions::PermissionLevel;
        match level {
            PermissionLevel::FullAccess => Self::FullAccess,
            PermissionLevel::Automatic => Self::Automatic,
            PermissionLevel::AskBeforeEditing => Self::AskBeforeEditing,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum History {
    Fresh,
    Resume { vendor_session_id: String },
}

#[derive(Clone, Copy, Deserialize, Serialize, JsonSchema)]
pub enum AdmissionClaimSchema {
    #[serde(rename = "airk.workbench.admission-claim/1")]
    V1,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchAdmissionClaim {
    pub schema: AdmissionClaimSchema,
    pub claim_id: Incarnation,
    pub conversation_id: Incarnation,
    pub click_id: Incarnation,
    pub owner_generation: Incarnation,
    pub packet: TurnRequest,
    pub captured_scope: SelectedScopeObservation,
    pub current_scope: SelectedScopeObservation,
    pub qualified_origins: Vec<QualifiedOrigin>,
    pub binding: WorkbenchAdmissionBinding,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchAdmissionBinding {
    pub adapter_id: String,
    pub adapter_version: String,
    pub executable: String,
    pub destination: String,
    pub working_directory: String,
    #[serde(deserialize_with = "required_nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub intended_write_folder: Option<String>,
    pub history: History,
    pub turn_kind: TurnKind,
    pub effective_edit_mode: EditMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_revision: Option<String>,
}

fn nullable_schema<T: JsonSchema>(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    generator.subschema_for::<Option<T>>()
}

fn required_nullable<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<String>, D::Error> {
    Option::deserialize(input)
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkbenchAdmissionControl {
    Transfer {
        claim: Box<WorkbenchAdmissionClaim>,
        expires_at_ms: u64,
    },
    Prepared {
        conversation_id: Incarnation,
        click_id: Incarnation,
        packet_id: Incarnation,
        current_scope: Box<SelectedScopeObservation>,
    },
    ScopeChanged {
        owner_generation: Incarnation,
        conversation_id: Incarnation,
    },
}

/// The private request variant carried within the Workbench owner frame.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchAdmissionRequest {
    pub workbench_admission_claim: WorkbenchAdmissionControl,
}
