// SPDX-License-Identifier: Apache-2.0
//! Inert, bounded administrative catalog contracts. Preferences confer no authority.
use crate::{
    agent_availability::{AgentAvailability, AvailabilityImpact, validate_exclusions},
    group_rules::{GroupMember, GroupRuleDraft, validate_drafts},
    identity::{Incarnation, Sha256Digest, framed_digest},
    index_catalog::*,
    location_selection::Location,
    service_records::RequestKey,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub const MAX_PAGE_BYTES: usize = 48 * 1024;
pub const MAX_RECEIPT_BYTES: usize = 16 * 1024;
/// A preview carries the operation and both sides of one complete rule set.
pub const MAX_PREVIEW_BYTES: usize = 160 * 1024;

/// Read guidance for a verified catalog fence before query submission.
pub const CATALOG_SAVE_READ_CODE: &str = "catalog_admission_pending";
pub const CATALOG_SAVE_READ_MESSAGE: &str =
    "AIRK is saving a change to your folders or access. Try again in a few seconds.";
pub const POLICY_APPLYING_READ_CODE: &str = "policy_applying";
pub const POLICY_APPLYING_READ_MESSAGE: &str =
    "AIRK is applying a change to this folder. Try again when its job has finished.";
pub const READ_INTERRUPTED_CODE: &str = "read_interrupted";
pub const READ_INTERRUPTED_MESSAGE: &str = "The read was interrupted. Run a new read.";

pub fn catalog_read_retry_message(code: &str) -> Option<&'static str> {
    match code {
        CATALOG_SAVE_READ_CODE => Some(CATALOG_SAVE_READ_MESSAGE),
        POLICY_APPLYING_READ_CODE => Some(POLICY_APPLYING_READ_MESSAGE),
        CatalogRevisionChanged::CODE => Some(CatalogRevisionChanged::REFRESH_MESSAGE),
        READ_INTERRUPTED_CODE => Some(READ_INTERRUPTED_MESSAGE),
        _ => None,
    }
}

/// A read of a folder whose saving state was verified for its owner.
#[derive(Debug)]
pub struct FolderSaveReadPending;

impl std::fmt::Display for FolderSaveReadPending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(POLICY_APPLYING_READ_CODE)
    }
}
impl std::error::Error for FolderSaveReadPending {}

/// The catalog no longer matches the revision the caller reviewed.
#[derive(Debug)]
pub struct CatalogRevisionChanged;

impl CatalogRevisionChanged {
    pub const CODE: &str = "catalog_revision_changed";
    pub const REFRESH_MESSAGE: &str = "The folder list changed. Try again.";
}

impl std::fmt::Display for CatalogRevisionChanged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(Self::CODE)
    }
}

impl std::error::Error for CatalogRevisionChanged {}

/// Canonical operation identity only; this neither admits work nor authenticates
/// a caller. Native owners validate the bound request key before a new mutation.
pub fn catalog_operation_id(caller: Incarnation, key: &RequestKey) -> Result<Incarnation> {
    let digest = framed_digest(
        b"airk/catalog-operation-key/1",
        &[&serde_json::to_vec(&(caller, key))?],
    )
    .to_string();
    digest[..32].parse()
}

#[cfg(test)]
mod confirmation_tests {
    use super::*;

    /// U98 targets, written by hand from the contract (contracts §4.3b).
    #[test]
    fn destructive_catalog_operations_name_their_confirmation_target() {
        let set: QueryProjectId = "prj_02020202020202020202020202020202".parse().unwrap();
        let index: IndexId = "idx_03030303030303030303030303030303".parse().unwrap();
        let revision = CatalogRevision::INITIAL;
        let delete: CatalogOperation = serde_json::from_value(serde_json::json!({
            "operation": "delete_project", "id": set.to_string(),
            "expected_definition_revision": 1, "expected_scope_revision": 1,
            "expected_defaults_revision": 1}))
        .unwrap();
        assert_eq!(
            delete.confirmation_target(),
            Some(ConfirmationTarget::ProjectName(set))
        );
        let rules = CatalogOperation::SetGroupRules {
            id: set,
            expected_scope_revision: revision,
            rules: vec![],
        };
        assert_eq!(rules.confirmation_target(), None);
        let available = CatalogOperation::SetAgentAvailability {
            id: index,
            expected_revision: None,
            enabled: true,
            exclusions: vec![],
        };
        assert_eq!(available.confirmation_target(), None);
        let rename = CatalogOperation::RenameIndex {
            id: index,
            expected_definition_revision: revision,
            name: "Docs".into(),
        };
        assert_eq!(rename.confirmation_target(), None);
        let purge: CatalogOperation = serde_json::from_value(serde_json::json!({
            "operation": "purge_index", "id": index.to_string(),
            "expected_definition_revision": 4}))
        .unwrap();
        assert_eq!(
            purge.confirmation_target(),
            Some(ConfirmationTarget::IndexName(index))
        );
        assert!(purge.changes_derived_files());
        assert!(!purge.requires_authority_fence() && !purge.requires_worker_drain());
        // A removal that the user asked for deletes nothing any more.
        for (reason, deletes) in [
            (serde_json::json!({"reason": "explicit"}), false),
            (
                serde_json::json!({"reason": "confirmed_missing_source",
                    "registration_epoch": 1, "configuration_epoch": 1}),
                true,
            ),
        ] {
            let retire: CatalogOperation = serde_json::from_value(serde_json::json!({
                "operation": "retire_index", "id": index.to_string(),
                "expected_definition_revision": 1, "expected_source_revision": 1,
                "reason": reason}))
            .unwrap();
            assert_eq!(retire.changes_derived_files(), deletes);
        }
        let create = CatalogOperation::CreateGroup {
            id: set,
            name: "Docs".into(),
            rules: vec![],
        };
        assert_eq!(create.confirmation_target(), None);
        assert_eq!(
            plan_confirmation_text(&Sha256Digest::from_bytes([0x3b; 32])),
            "3b3b3b3b3b3b"
        );
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum CatalogOperation {
    /// Save a new group with its complete rule set.
    CreateGroup {
        id: QueryProjectId,
        name: String,
        rules: Vec<GroupRuleDraft>,
    },
    /// Replace the complete rule set of a group. Every rule must pass its
    /// checks now, so this is also how the owner settles a rule in review.
    SetGroupRules {
        id: QueryProjectId,
        expected_scope_revision: CatalogRevision,
        rules: Vec<GroupRuleDraft>,
    },
    /// Replace the complete record of what agents may read in one folder.
    SetAgentAvailability {
        id: IndexId,
        /// Required; `null` states that the folder has no record.
        #[serde(deserialize_with = "Option::deserialize")]
        expected_revision: Option<CatalogRevision>,
        enabled: bool,
        exclusions: Vec<Location>,
    },
    RenameProject {
        id: QueryProjectId,
        expected_definition_revision: CatalogRevision,
        name: String,
    },
    DeleteProject {
        id: QueryProjectId,
        expected_definition_revision: CatalogRevision,
        expected_scope_revision: CatalogRevision,
        expected_defaults_revision: CatalogRevision,
    },
    RenameIndex {
        id: IndexId,
        expected_definition_revision: CatalogRevision,
        name: String,
    },
    ChangeIndexPolicy {
        id: IndexId,
        expected_source_revision: CatalogRevision,
        expected_policy_epoch: u64,
        expected_policy_digest: Option<Sha256Digest>,
        change: crate::source_policy::PolicyChange,
        configuration: Box<crate::service_configuration::ConfigurationRequest>,
        engine_identity: Sha256Digest,
    },
    BeginIndexSourceChange {
        id: IndexId,
        expected_source_revision: CatalogRevision,
        plan: Box<crate::catalog_source_change::SourceChangePlan>,
    },
    CompleteIndexSourceChange {
        id: IndexId,
        begin_operation: Incarnation,
        expected_source_revision: CatalogRevision,
        effect_digest: Sha256Digest,
    },
    RetireIndex {
        id: IndexId,
        expected_definition_revision: CatalogRevision,
        expected_source_revision: CatalogRevision,
        reason: crate::catalog_source_change::IndexRetirementReason,
    },
    /// Delete the index files that a removed folder left behind. Source files
    /// are never touched.
    PurgeIndex {
        id: IndexId,
        expected_definition_revision: CatalogRevision,
    },
    SetProjectDefaults {
        project_id: QueryProjectId,
        expected_defaults_revision: CatalogRevision,
        index_ids: Vec<IndexId>,
    },
    SetContext {
        context: ContextChoices,
        expected_revision: Option<CatalogRevision>,
    },
    DeleteContext {
        id: ContextId,
        expected_revision: CatalogRevision,
    },
    /// U105: set (`Some`) or clear (`None`) an index's description. The
    /// field is always encoded (`null` clears).
    SetIndexDescription {
        id: IndexId,
        expected_definition_revision: CatalogRevision,
        /// Required; `null` clears (no implicit missing-field default).
        #[serde(deserialize_with = "Option::deserialize")]
        description: Option<String>,
    },
    /// U105: set or clear an index set's (Project's) description.
    SetProjectDescription {
        id: QueryProjectId,
        expected_definition_revision: CatalogRevision,
        /// Required; `null` clears (no implicit missing-field default).
        #[serde(deserialize_with = "Option::deserialize")]
        description: Option<String>,
    },
}
impl CatalogOperation {
    /// The exclusions that this change adds and that follow their folder, with all
    /// exclusions as they are after it. `None` if it adds none.
    pub fn followed_folders(
        &self,
    ) -> Option<(
        &crate::source_policy::SourcePolicy,
        Vec<&crate::source_policy::DenyRule>,
    )> {
        let Self::ChangeIndexPolicy {
            change,
            configuration,
            ..
        } = self
        else {
            return None;
        };
        let crate::service_configuration::ProjectConfiguration::ApplySourcePolicy {
            policy, ..
        } = &configuration.configuration
        else {
            return None;
        };
        let ids: Vec<DenyId> = match change {
            crate::source_policy::PolicyChange::Trim { rule_id, .. } => vec![*rule_id],
            crate::source_policy::PolicyChange::ReplaceSizeExclusions { added, .. } => {
                added.iter().map(|rule| rule.rule_id).collect()
            }
            _ => return None,
        };
        let rules: Vec<_> = policy
            .denies
            .iter()
            .filter(|rule| crate::remembered_folders::follows(rule) && ids.contains(&rule.rule_id))
            .collect();
        (!rules.is_empty()).then_some((policy, rules))
    }

    /// Whether this operation schedules changes to derived index files.
    pub fn changes_derived_files(&self) -> bool {
        use crate::catalog_source_change::IndexRetirementReason;
        matches!(
            self,
            // Removing a folder keeps its index until the user purges it.
            Self::RetireIndex {
                reason: IndexRetirementReason::ConfirmedMissingSource { .. },
                ..
            } | Self::PurgeIndex { .. }
                | Self::ChangeIndexPolicy { .. }
        )
    }

    pub fn requires_worker_drain(&self) -> bool {
        matches!(
            self,
            Self::RetireIndex { .. } | Self::ChangeIndexPolicy { .. }
        )
    }
    pub fn requires_authority_fence(&self) -> bool {
        matches!(
            self,
            Self::DeleteProject { .. }
                | Self::SetGroupRules { .. }
                | Self::SetAgentAvailability { .. }
                | Self::BeginIndexSourceChange { .. }
                | Self::RetireIndex { .. }
                | Self::ChangeIndexPolicy { .. }
        )
    }

    /// The folder that this operation makes readable for agents, with the places
    /// that stay excluded. Only this depends on the registered directories: a
    /// change that withholds a folder is reviewed and applied without them.
    pub fn enables_agents(&self) -> Option<(IndexId, &[Location])> {
        match self {
            Self::SetAgentAvailability {
                id,
                enabled: true,
                exclusions,
                ..
            } => Some((*id, exclusions)),
            _ => None,
        }
    }

    /// U98: what a typed confirmation of this operation must equal, or `None`
    /// when the operation creates, renames, adds or completes a reviewed
    /// change and needs no text. The admin pages and `airk` share this
    /// one rule.
    pub fn confirmation_target(&self) -> Option<ConfirmationTarget> {
        match self {
            Self::DeleteProject { id, .. } => Some(ConfirmationTarget::ProjectName(*id)),
            Self::RetireIndex { id, .. }
            | Self::PurgeIndex { id, .. }
            | Self::ChangeIndexPolicy { id, .. }
            | Self::BeginIndexSourceChange { id, .. } => Some(ConfirmationTarget::IndexName(*id)),
            Self::DeleteContext { id, .. } => Some(ConfirmationTarget::Id(id.to_string())),
            Self::CreateGroup { .. }
            | Self::SetGroupRules { .. }
            | Self::SetAgentAvailability { .. }
            | Self::RenameProject { .. }
            | Self::RenameIndex { .. }
            | Self::CompleteIndexSourceChange { .. }
            | Self::SetProjectDefaults { .. }
            | Self::SetContext { .. }
            | Self::SetIndexDescription { .. }
            | Self::SetProjectDescription { .. } => None,
        }
    }
}

/// The text a typed confirmation must equal (U98): an entity's current
/// display name, read at the request's expected revision, or an id itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmationTarget {
    ProjectName(QueryProjectId),
    IndexName(IndexId),
    Id(String),
}

/// The first 12 hexadecimal characters of a plan id: `PlanExecute`'s typed
/// confirmation (U98).
pub fn plan_confirmation_text(id: &Sha256Digest) -> String {
    id.to_string().chars().take(12).collect()
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogRequest {
    pub caller: Incarnation,
    pub key: RequestKey,
    pub expected_catalog_revision: CatalogRevision,
    pub operation: CatalogOperation,
}
impl CatalogRequest {
    pub fn validate(&self) -> Result<()> {
        ensure!(self.key.epoch <= i64::MAX as u64, "invalid request epoch");
        match &self.operation {
            CatalogOperation::ChangeIndexPolicy {
                expected_policy_epoch,
                expected_policy_digest,
                change,
                configuration,
                ..
            } => {
                ensure!(
                    *expected_policy_epoch <= i64::MAX as u64
                        && (*expected_policy_epoch == 0) == expected_policy_digest.is_none(),
                    "invalid reviewed source policy identity"
                );
                change.validate()?;
                configuration.validate()?;
                ensure!(
                    !configuration.prepare,
                    "source policy work requires pinned native preparation"
                );
                let crate::service_configuration::ProjectConfiguration::ApplySourcePolicy {
                    policy,
                    operation_id,
                } = &configuration.configuration
                else {
                    anyhow::bail!("source policy change requires its exact configuration job");
                };
                ensure!(
                    *operation_id == catalog_operation_id(self.caller, &self.key)?,
                    "source policy operation identity differs from job"
                );
                policy.validate()?;
            }
            CatalogOperation::CreateGroup { name, rules, .. } => {
                label(name)?;
                validate_drafts(rules)?;
            }
            CatalogOperation::SetGroupRules { rules, .. } => validate_drafts(rules)?,
            CatalogOperation::SetAgentAvailability { id, exclusions, .. } => {
                validate_exclusions(*id, exclusions)?
            }
            CatalogOperation::RenameProject { name, .. }
            | CatalogOperation::RenameIndex { name, .. } => label(name)?,
            CatalogOperation::SetIndexDescription {
                description: text, ..
            }
            | CatalogOperation::SetProjectDescription {
                description: text, ..
            } => description(text.as_deref())?,
            CatalogOperation::SetProjectDefaults { index_ids, .. } => {
                unique_bounded(index_ids, MAX_SELECTION)?
            }
            CatalogOperation::SetContext {
                context,
                expected_revision,
            } => {
                context.validate()?;
                ensure!(
                    context.revision
                        == expected_revision
                            .map(|r| r.next())
                            .transpose()?
                            .unwrap_or(CatalogRevision::INITIAL),
                    "invalid next context revision"
                );
            }
            CatalogOperation::BeginIndexSourceChange { plan, .. } => {
                plan.validate()?;
                ensure!(
                    plan.job
                        == crate::catalog_source_change::source_job_id(
                            plan.registration.binding,
                            self.caller,
                            &self.key
                        )?,
                    "source change job identity differs from native request"
                );
            }
            CatalogOperation::RetireIndex {
                reason:
                    crate::catalog_source_change::IndexRetirementReason::ConfirmedMissingSource {
                        registration_epoch,
                        configuration_epoch,
                    },
                ..
            } => {
                ensure!(
                    *registration_epoch <= i64::MAX as u64
                        && *configuration_epoch <= i64::MAX as u64,
                    "invalid missing-source retirement observation epoch"
                );
            }
            _ => {}
        }
        encoded_size(self, MAX_PAGE_BYTES)?;
        Ok(())
    }
    pub fn identity(&self) -> Result<Sha256Digest> {
        self.validate()?;
        Ok(framed_digest(
            b"airk/catalog-management/1",
            &[&serde_json::to_vec(self)?],
        ))
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogPreview {
    pub request_digest: Sha256Digest,
    pub catalog_revision: CatalogRevision,
    pub next_revision: CatalogRevision,
    pub operation: CatalogOperation,
    pub before: Vec<CatalogItem>,
    pub after: Vec<CatalogItem>,
    /// Native delivery must acknowledge its own fence before reporting completion.
    pub authority_fence_required: bool,
    /// The admitted operation changes derived index file data (possibly through
    /// its queued native job). This never authorizes writes to source files.
    pub file_data_changes: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_policy_impact: Option<crate::catalog_policy::PolicyImpact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub availability_impact: Option<AvailabilityImpact>,
    /// What a purge deletes, one entry for each storage folder. A folder that
    /// was removed before its moved index was complete still has the index it
    /// left as well. Left out for every other operation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retained_index: Vec<RetainedIndex>,
}

/// One stored index of a removed folder, as it was when it was counted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetainedIndex {
    pub data_root: String,
    pub collection: String,
    pub files: u64,
    pub bytes: u64,
    /// `false` when counting stopped early, so both numbers are lower bounds.
    pub complete: bool,
}
impl CatalogPreview {
    pub fn identity(&self) -> Result<Sha256Digest> {
        encoded_size(self, MAX_PREVIEW_BYTES)?;
        Ok(framed_digest(
            b"airk/catalog-preview/1",
            &[&serde_json::to_vec(self)?],
        ))
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogReceipt {
    pub schema: u32,
    pub operation_id: Incarnation,
    pub caller: Incarnation,
    pub key: RequestKey,
    pub request_digest: Sha256Digest,
    pub catalog_revision: CatalogRevision,
    pub authority_fence_required: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogKind {
    Projects,
    Indexes,
    Memberships,
    Contexts,
    Sources,
    Availability,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogSource {
    pub id: SourceRootId,
    pub index_id: IndexId,
    pub canonical_path: String,
    pub owner: bool,
    pub enabled: bool,
    pub aliases: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogCursor {
    pub kind: CatalogKind,
    pub namespace: Incarnation,
    pub revision: CatalogRevision,
    pub after: String,
    pub index_id: Option<IndexId>,
    pub project_id: Option<QueryProjectId>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CatalogEntity {
    Project {
        id: QueryProjectId,
    },
    Index {
        id: IndexId,
    },
    Membership {
        project_id: QueryProjectId,
        index_id: IndexId,
    },
    Context {
        id: ContextId,
    },
    ContextKey {
        host: Sha256Digest,
        key: Sha256Digest,
    },
    Source {
        id: SourceRootId,
    },
    Availability {
        index_id: IndexId,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogDetail {
    pub namespace: Incarnation,
    pub revision: CatalogRevision,
    pub item: Option<CatalogItem>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum CatalogItem {
    Project(QueryProject),
    Index(IndexDefinition),
    Membership(GroupMember),
    Context(ContextChoices),
    Source(CatalogSource),
    Availability(AgentAvailability),
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogPageRequest {
    pub kind: CatalogKind,
    pub index_id: Option<IndexId>,
    pub project_id: Option<QueryProjectId>,
    pub after: Option<CatalogCursor>,
    pub expected_catalog_revision: Option<CatalogRevision>,
    pub limit: usize,
    pub max_bytes: usize,
}
impl CatalogPageRequest {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (1..=MAX_SELECTION).contains(&self.limit)
                && (1024..=MAX_PAGE_BYTES).contains(&self.max_bytes),
            "invalid catalog page budget"
        );
        ensure!(
            match self.kind {
                CatalogKind::Sources => self.index_id.is_some() && self.project_id.is_none(),
                CatalogKind::Memberships => true,
                _ => self.index_id.is_none() && self.project_id.is_none(),
            },
            "invalid catalog exact filters"
        );
        if let Some(c) = &self.after {
            ensure!(
                c.kind == self.kind
                    && c.index_id == self.index_id
                    && c.project_id == self.project_id
                    && Some(c.revision) == self.expected_catalog_revision,
                "invalid catalog continuation binding"
            );
            match self.kind {
                CatalogKind::Projects => {
                    c.after.parse::<QueryProjectId>()?;
                }
                CatalogKind::Indexes | CatalogKind::Availability => {
                    c.after.parse::<IndexId>()?;
                }
                CatalogKind::Contexts => {
                    c.after.parse::<ContextId>()?;
                }
                CatalogKind::Sources => {
                    c.after.parse::<SourceRootId>()?;
                }
                CatalogKind::Memberships => {
                    let (p, i) = c
                        .after
                        .split_once('/')
                        .ok_or_else(|| anyhow::anyhow!("invalid membership cursor"))?;
                    p.parse::<QueryProjectId>()?;
                    i.parse::<IndexId>()?;
                }
            }
        }
        ensure!(
            self.after.is_none() || self.expected_catalog_revision.is_some(),
            "continuation requires revision"
        );
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogPage {
    pub namespace: Incarnation,
    pub revision: CatalogRevision,
    pub items: Vec<CatalogItem>,
    pub continuation: Option<CatalogCursor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_exclusions: Option<crate::missing_exclusions::MissingExclusions>,
}
