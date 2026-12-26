// SPDX-License-Identifier: Apache-2.0
//! Pure reviewed policy transitions. Native admission must separately establish
//! root identity, persist the successor and fence readers before reporting a block.
use super::{DenyReason, DenyRule, POLICY_SCHEMA, SourcePolicy, SourceRoot, conflicts};
use crate::{
    generated_files::GeneratedFilesChoices,
    identity::Sha256Digest,
    index_catalog::{
        CatalogRevision, DenyId, IndexDefinition, PathScope, ScopeAtom, SourceImportState,
        SourceRootId,
    },
    size_exclusions::SizeExclusion,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

/// One exclusion of the user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrimRule {
    pub rule_id: DenyId,
    pub selector: ScopeAtom,
}

/// One folder that AIRK leaves out for its size.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SizeRule {
    pub rule_id: DenyId,
    pub source_root_id: SourceRootId,
    pub path: String,
    pub size: SizeExclusion,
}

/// A trim cannot change includes, source bindings or another trim. An exclusion
/// of a folder takes the place of the size exclusions below it. Unblocking always names the
/// exact reviewed rule; it never means clearing all exclusions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum PolicyChange {
    Trim {
        rule_id: DenyId,
        selector: ScopeAtom,
    },
    Unblock {
        rule_id: DenyId,
    },
    /// Leave folders out because the index is over a size limit.
    /// Only the service makes this change, after a scan that failed for size.
    LeaveOutForSize {
        /// Can be empty only if `generated_files` turns that rule on.
        rules: Vec<SizeRule>,
        /// Leaves out generated files from now on, which can be enough by itself.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        generated_files: Option<GeneratedFilesChoices>,
    },
    /// Take back size exclusions and leave out what the user chose instead.
    ReplaceSizeExclusions {
        removed: Vec<DenyId>,
        added: Vec<TrimRule>,
    },
    /// The user's choices for generated files, which replace the earlier ones.
    /// Size exclusions that meet a kept folder are taken back with it.
    ChooseGeneratedFiles {
        choices: GeneratedFilesChoices,
    },
}

impl PolicyChange {
    /// What can be checked without the policy that it changes.
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Trim { selector, .. } => selector.validate(),
            Self::Unblock { .. } => Ok(()),
            Self::LeaveOutForSize {
                rules,
                generated_files,
            } => {
                ensure!(
                    !rules.is_empty() || generated_files.is_some(),
                    "a size exclusion names a folder"
                );
                if let Some(choices) = generated_files {
                    choices.validate()?;
                    ensure!(choices.on, "only the user turns this rule off");
                }
                rules.iter().try_for_each(|rule| rule.size.validate())
            }
            Self::ReplaceSizeExclusions { removed, added } => {
                ensure!(
                    !removed.is_empty() && !added.is_empty(),
                    "a replacement names what it takes back and what it leaves out"
                );
                crate::index_catalog::unique_bounded(removed, crate::index_catalog::MAX_ATOMS)?;
                added.iter().try_for_each(|rule| rule.selector.validate())
            }
            Self::ChooseGeneratedFiles { choices } => choices.validate(),
        }
    }

    /// Whether the change brings its own refresh of the index.
    pub fn refreshes(&self) -> bool {
        matches!(
            self,
            Self::LeaveOutForSize { .. }
                | Self::ReplaceSizeExclusions { .. }
                | Self::ChooseGeneratedFiles { .. }
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyChangePreview {
    pub before_digest: Sha256Digest,
    pub after_digest: Sha256Digest,
    pub before_epoch: CatalogRevision,
    pub after: SourcePolicy,
    pub change: PolicyChange,
}

impl SourcePolicy {
    /// Build the first trim at epoch 1 from a native-observed empty-policy index.
    /// These metadata checks do not establish filesystem identity or authority;
    /// native admission must recheck the index/source revisions transactionally.
    pub fn initial_trim(
        index: &IndexDefinition,
        roots: Vec<SourceRoot>,
        rule_id: DenyId,
        selector: ScopeAtom,
    ) -> Result<Self> {
        Self::initial(index, roots, &PolicyChange::Trim { rule_id, selector })
    }

    /// The first policy of an index. Only a change that excludes something, or
    /// that chooses what happens with generated files, can make one.
    pub fn initial(
        index: &IndexDefinition,
        roots: Vec<SourceRoot>,
        change: &PolicyChange,
    ) -> Result<Self> {
        index.validate()?;
        change.validate()?;
        ensure!(
            index.policy.is_none()
                && !index.tombstone
                && index.source_import == SourceImportState::Complete,
            "initial trim requires an available empty-policy index"
        );
        ensure!(
            roots.iter().filter(|root| root.owner).count() == 1
                && roots.iter().any(|root| root.owner
                    && root.canonical_path == index.backing.root
                    && root.aliases.is_empty()),
            "initial trim primary source binding changed"
        );
        let first = CatalogRevision::INITIAL;
        let (denies, generated_files) = match change {
            PolicyChange::Trim { rule_id, selector } => {
                (vec![trim(*rule_id, selector.clone(), first)], None)
            }
            PolicyChange::LeaveOutForSize {
                rules,
                generated_files,
            } => (
                rules.iter().map(|rule| left_out(rule, first)).collect(),
                generated_files.clone(),
            ),
            PolicyChange::ChooseGeneratedFiles { choices } => (vec![], Some(choices.clone())),
            PolicyChange::Unblock { .. } | PolicyChange::ReplaceSizeExclusions { .. } => {
                anyhow::bail!("this change requires an existing policy")
            }
        };
        let policy = Self {
            schema: POLICY_SCHEMA.into(),
            index_id: index.id,
            owner_binding: index.backing.binding,
            namespace: "collections-1.4".into(),
            collection: index.backing.collection.clone(),
            epoch: first,
            roots,
            positive_includes: None,
            denies,
            generated_files,
        };
        policy.validate()?;
        Ok(policy)
    }

    /// Constructs no authority and performs no I/O. The native owner must compare
    /// the digest again in its admission transaction; replay uses its exact saved
    /// receipt rather than applying the same change to another policy revision.
    pub fn preview_change(
        &self,
        expected_digest: Sha256Digest,
        change: PolicyChange,
    ) -> Result<PolicyChangePreview> {
        let before_digest = self.identity()?;
        ensure!(
            before_digest == expected_digest,
            "source policy review is stale"
        );
        change.validate()?;
        let mut after = self.clone();
        after.epoch = self.epoch.next()?;
        match &change {
            PolicyChange::Trim { rule_id, selector } => {
                after.add(trim(*rule_id, selector.clone(), after.epoch))?;
            }
            PolicyChange::Unblock { rule_id } => {
                let position = self
                    .denies
                    .iter()
                    .position(|rule| rule.rule_id == *rule_id)
                    .ok_or_else(|| anyhow::anyhow!("unblock rule is unavailable"))?;
                after.denies.remove(position);
            }
            PolicyChange::LeaveOutForSize {
                rules,
                generated_files,
            } => {
                if let Some(choices) = generated_files {
                    ensure!(
                        after.generated_files.is_none(),
                        "the user already chose what happens with generated files"
                    );
                    after.generated_files = Some(choices.clone());
                }
                for rule in rules {
                    after.add(left_out(rule, after.epoch))?;
                }
                ensure!(
                    rules
                        .iter()
                        .all(|rule| after.denies.iter().any(|deny| deny.rule_id == rule.rule_id)),
                    "folders to leave out lie in each other"
                );
            }
            PolicyChange::ReplaceSizeExclusions { removed, added } => {
                for rule_id in removed {
                    let position = after
                        .denies
                        .iter()
                        .position(|rule| rule.rule_id == *rule_id)
                        .ok_or_else(|| anyhow::anyhow!("replaced rule is unavailable"))?;
                    ensure!(
                        after.denies[position].reason == DenyReason::Size,
                        "a replacement takes back only size exclusions"
                    );
                    after.denies.remove(position);
                }
                for rule in added {
                    after.add(trim(rule.rule_id, rule.selector.clone(), after.epoch))?;
                }
            }
            PolicyChange::ChooseGeneratedFiles { choices } => {
                ensure!(
                    self.generated_files.as_ref() != Some(choices),
                    "nothing changes for generated files"
                );
                after
                    .denies
                    .retain(|deny| !choices.kept.iter().any(|kept| conflicts(deny, kept)));
                after.generated_files = Some(choices.clone());
            }
        }
        let after_digest = after.identity()?;
        Ok(PolicyChangePreview {
            before_digest,
            after_digest,
            before_epoch: self.epoch,
            after,
            change,
        })
    }

    /// Add one rule. It takes the place of the size exclusions that it covers.
    /// It never takes the place of a rule of the user. A size exclusion below a
    /// folder that is already left out is refused, because nothing in there was
    /// measured.
    fn add(&mut self, rule: DenyRule) -> Result<()> {
        ensure!(
            self.roots.iter().any(|root| root.id == rule.source_root_id),
            "trim refers to an unknown source root"
        );
        let atom = rule.atom();
        ensure!(
            rule.reason != DenyReason::Size
                || !self.denies.iter().any(|other| other
                    .atom()
                    .matches_canonical(atom.source_root_id, &atom.path)),
            "the folder is already left out"
        );
        self.denies.retain(|other| {
            other.reason != DenyReason::Size
                || atom.kind != PathScope::Subtree
                || !atom.matches_canonical(other.source_root_id, &other.path)
        });
        ensure!(
            !self
                .denies
                .iter()
                .any(|other| other.rule_id == rule.rule_id || other.atom() == atom),
            "trim rule already exists"
        );
        self.denies.push(rule);
        Ok(())
    }

    /// The automatic exclusion that already leaves `selector` out, if any.
    pub fn size_exclusion_over(&self, selector: &ScopeAtom) -> Option<&DenyRule> {
        self.denies.iter().find(|rule| {
            rule.reason == DenyReason::Size
                && rule
                    .atom()
                    .matches_canonical(selector.source_root_id, &selector.path)
        })
    }
}

fn trim(rule_id: DenyId, selector: ScopeAtom, created_epoch: CatalogRevision) -> DenyRule {
    DenyRule {
        source_root_id: selector.source_root_id,
        kind: selector.kind,
        path: selector.path,
        rule_id,
        reason: DenyReason::Trim,
        created_epoch,
        size: None,
    }
}

fn left_out(rule: &SizeRule, created_epoch: CatalogRevision) -> DenyRule {
    DenyRule {
        source_root_id: rule.source_root_id,
        kind: PathScope::Subtree,
        path: rule.path.clone(),
        rule_id: rule.rule_id,
        reason: DenyReason::Size,
        created_epoch,
        size: Some(rule.size),
    }
}

impl PolicyChangePreview {
    /// Recompute rather than trusting serialized successor fields. This is pure
    /// validation only and cannot substitute for the native live revision fence.
    pub fn validate_against(&self, current: &SourcePolicy) -> Result<()> {
        ensure!(
            *self == current.preview_change(self.before_digest, self.change.clone())?,
            "source policy preview changed"
        );
        Ok(())
    }
}
