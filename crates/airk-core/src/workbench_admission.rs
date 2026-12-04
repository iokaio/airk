// SPDX-License-Identifier: Apache-2.0
//! Native I2 handoff. These frames are separate from the renderer's SessionMethod.
use crate::{
    combined_reads::{PublicationVector, QualifiedOrigin, SelectedScopeObservation},
    identity::Incarnation,
    index_catalog::IndexId,
    workbench_packet::TurnRequest,
    workbench_records::SnapshotStatus,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_CLAIM_TTL_MS: u64 = 5_000;
pub const SEND_CLAIM_EXPIRED: &str = "workbench_send_claim_expired";
pub const PUBLICATION_UNVERIFIED: &str = "workbench_publication_unverified";
pub const WORKBENCH_SCOPE_CHANGED: &str = "workbench_scope_changed";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchSnapshotWarning {
    pub index_id: IndexId,
    pub status: SnapshotStatus,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchEvidenceWarning {
    pub item_id: Incarnation,
    pub status: SnapshotStatus,
}

/// The whole selection and member publications observed for a Workbench preview.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchPublicationBinding {
    pub scope: SelectedScopeObservation,
    pub publication_vector: PublicationVector,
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

    /// Decode the scope and publication observation, including explicit failed members.
    pub fn from_snapshot_read(result: &serde_json::Value) -> Result<Self, &'static str> {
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
                ) => WORKBENCH_SCOPE_CHANGED,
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
            return Err(WORKBENCH_SCOPE_CHANGED);
        }
        if body["partial"] == true {
            let rows = body["members"].as_array().ok_or(PUBLICATION_UNVERIFIED)?;
            if rows.len() != binding.publication_vector.members.len() {
                return Err(PUBLICATION_UNVERIFIED);
            }
            let mut failed = Vec::new();
            for (row, member) in rows.iter().zip(&binding.publication_vector.members) {
                if row["index_id"] != serde_json::json!(member.index_id) {
                    return Err(PUBLICATION_UNVERIFIED);
                }
                match row["outcome"].as_str() {
                    Some("complete") if row["is_error"] != true => {}
                    Some("failed") if row["is_error"] == true && member.current().is_none() => {
                        failed.push(member.index_id)
                    }
                    _ => return Err(PUBLICATION_UNVERIFIED),
                }
            }
            if required_member_failure
                && (failed.is_empty()
                    || body["error"]["failed_members"] != serde_json::json!(failed))
            {
                return Err(PUBLICATION_UNVERIFIED);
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

    pub fn unobserved(&self) -> Self {
        use crate::combined_reads::PublicationObservation;
        let mut binding = self.clone();
        for member in &mut binding.publication_vector.members {
            member.state = PublicationObservation::Unobserved;
            member.publication = None;
        }
        binding
    }

    pub fn snapshot_warnings(
        &self,
        current: &Self,
    ) -> Result<Vec<WorkbenchSnapshotWarning>, &'static str> {
        use crate::combined_reads::PublicationObservation;

        if self.scope != current.scope
            || !self.is_complete()
            || !current.is_complete()
            || self.publication_vector.authority != current.publication_vector.authority
        {
            return Err(WORKBENCH_SCOPE_CHANGED);
        }
        Ok(self
            .publication_vector
            .members
            .iter()
            .zip(&current.publication_vector.members)
            .filter_map(|(previous, live)| {
                let status = if previous.state == PublicationObservation::Unobserved
                    || live.state == PublicationObservation::Unobserved
                {
                    SnapshotStatus::CouldNotVerify
                } else if previous != live {
                    SnapshotStatus::Changed
                } else {
                    return None;
                };
                Some(WorkbenchSnapshotWarning {
                    index_id: live.index_id,
                    status,
                })
            })
            .collect())
    }

    pub fn origin_status(&self, origin: &QualifiedOrigin) -> SnapshotStatus {
        use crate::combined_reads::PublicationObservation;

        match self
            .publication_vector
            .members
            .iter()
            .find(|member| member.index_id == origin.index_id)
        {
            Some(member) if member.current() == Some(&origin.publication) => {
                SnapshotStatus::Current
            }
            Some(member) if member.state != PublicationObservation::Unobserved => {
                SnapshotStatus::Changed
            }
            _ => SnapshotStatus::CouldNotVerify,
        }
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
        #[serde(default)]
        send_anyway: bool,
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
