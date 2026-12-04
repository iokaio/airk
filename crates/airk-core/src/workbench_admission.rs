// SPDX-License-Identifier: Apache-2.0
//! Native I2 handoff. These frames are separate from the renderer's SessionMethod.
use crate::{
    combined_reads::{PublicationVector, QualifiedOrigin, SelectedScopeObservation},
    identity::Incarnation,
    workbench_packet::TurnRequest,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_CLAIM_TTL_MS: u64 = 5_000;
pub const PUBLICATION_UNVERIFIED: &str = "workbench_publication_unverified";
pub const PUBLICATION_CHANGED: &str = "workbench_publication_changed";

/// The whole selection and member publications observed for a Workbench preview.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchPublicationBinding {
    pub scope: SelectedScopeObservation,
    pub publication_vector: PublicationVector,
}

impl PublicationVector {
    pub fn require_observed(&self) -> Result<(), &'static str> {
        if self.first_unobserved().is_some() {
            Err(PUBLICATION_UNVERIFIED)
        } else {
            Ok(())
        }
    }
}

impl WorkbenchPublicationBinding {
    pub fn observation_arguments(
        scope: &SelectedScopeObservation,
    ) -> serde_json::Map<String, serde_json::Value> {
        use serde_json::json;

        serde_json::Map::from_iter([
            ("project_ids".into(), json!(scope.project_ids)),
            ("index_ids".into(), json!(scope.index_ids)),
            (
                "member_availability".into(),
                json!(scope.member_availability),
            ),
            ("limit_per_index".into(), json!(1)),
        ])
    }

    /// Decode a complete combined read observation, including text-mode delivery.
    pub fn from_read(result: &serde_json::Value) -> Result<Self, &'static str> {
        let text_body;
        let body = if let Some(body) = result
            .get("structuredContent")
            .filter(|body| body.is_object())
        {
            body
        } else {
            text_body = serde_json::from_str(
                result
                    .pointer("/content/0/text")
                    .and_then(|v| v.as_str())
                    .ok_or(PUBLICATION_UNVERIFIED)?,
            )
            .map_err(|_| PUBLICATION_UNVERIFIED)?;
            &text_body
        };
        let required_member_failure = body["partial"] == true
            && body.pointer("/error/code").and_then(|code| code.as_str())
                == Some("member_unavailable");
        if !required_member_failure && (result["isError"] == true || !body["error"].is_null()) {
            return Err(match body.pointer("/error/code").and_then(|v| v.as_str()) {
                Some(
                    "scoped_read_unavailable"
                    | "scope_refused"
                    | "catalog_revision_changed"
                    | "combined_scope_expired",
                ) => PUBLICATION_CHANGED,
                _ => PUBLICATION_UNVERIFIED,
            });
        }
        let binding = Self {
            scope: serde_json::from_value(body["selection"].clone())
                .map_err(|_| PUBLICATION_UNVERIFIED)?,
            publication_vector: serde_json::from_value(body["publication_vector"].clone())
                .map_err(|_| PUBLICATION_UNVERIFIED)?,
        };
        if !binding.is_complete() {
            return Err(PUBLICATION_CHANGED);
        }
        binding.publication_vector.require_observed()?;
        if body["partial"] == true {
            // A list-files read can positively observe an unindexed collection.
            // Only that explicit absence is admissible in a partial read.
            let rows = body["members"].as_array().ok_or(PUBLICATION_UNVERIFIED)?;
            if rows.len() != binding.publication_vector.members.len() {
                return Err(PUBLICATION_UNVERIFIED);
            }
            let mut absent = Vec::new();
            for (row, member) in rows.iter().zip(&binding.publication_vector.members) {
                if row["index_id"] != serde_json::json!(member.index_id) {
                    return Err(PUBLICATION_UNVERIFIED);
                }
                match row["outcome"].as_str() {
                    Some("complete") if row["is_error"] != true => {}
                    Some("failed")
                        if row["is_error"] == true
                            && member.state
                                == crate::combined_reads::PublicationObservation::Unpublished =>
                    {
                        absent.push(member.index_id)
                    }
                    _ => return Err(PUBLICATION_UNVERIFIED),
                }
            }
            if required_member_failure {
                if absent.is_empty() || body["error"]["failed_members"] != serde_json::json!(absent)
                {
                    return Err(PUBLICATION_UNVERIFIED);
                }
                return Err(PUBLICATION_CHANGED);
            }
        }
        Ok(binding)
    }

    pub fn is_complete(&self) -> bool {
        self.publication_vector.validate().is_ok()
            && self
                .publication_vector
                .members
                .iter()
                .map(|member| member.index_id)
                .eq(self.scope.index_ids.iter().copied())
    }

    /// Observation timestamps describe the status read interval, not publication identity.
    pub fn require_current(&self, current: &Self) -> Result<(), &'static str> {
        if self.scope != current.scope
            || !self.is_complete()
            || !current.is_complete()
            || self.publication_vector.authority != current.publication_vector.authority
        {
            return Err(PUBLICATION_CHANGED);
        }
        self.publication_vector.require_observed()?;
        current.publication_vector.require_observed()?;
        if self.publication_vector.members != current.publication_vector.members {
            return Err(PUBLICATION_CHANGED);
        }
        Ok(())
    }

    pub fn contains_origin(&self, origin: &QualifiedOrigin) -> bool {
        self.publication_vector.members.iter().any(|member| {
            member.index_id == origin.index_id && member.current() == Some(&origin.publication)
        })
    }
}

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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preview_binding: Option<Box<WorkbenchPublicationBinding>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        current_binding: Option<Box<WorkbenchPublicationBinding>>,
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
