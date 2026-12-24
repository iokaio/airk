// SPDX-License-Identifier: Apache-2.0
//! Saved groups: one reviewed rule set over folders, repositories and subtrees.
//!
//! A rule names a stable position and grants no access. The native owner
//! observes every root, validates the complete set, and records why a rule
//! needs review. Only an authorized edit clears that reason.
pub use crate::group_review::{
    GroupSummary, MAX_GROUP_RULES, RuleId, RuleReview, RuleReviewReason,
};
use crate::{
    group_review::words,
    identity::{Incarnation, Sha256Digest, framed_digest},
    index_catalog::{
        CatalogRevision, IndexId, Membership, PathScope, QueryProject, QueryProjectId, ScopeAtom,
        encoded_size, relative_path, unique_bounded,
    },
    location_selection::{Location, LocationArm, LocationMode, LocationSet},
    repository_boundaries::SourceBoundaries,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

/// Encoded bound of one rule set as a caller sends it. The stored form adds a
/// rule ID, a root witness and a review reason, and still fits a catalog page.
pub const MAX_GROUP_DRAFT_BYTES: usize = 24 * 1024;

/// Digest of the native identity of one source root: its canonical path, volume,
/// file ID and creation time. Equal witnesses mean the same directory, except
/// that without a creation time a replacement which reuses the path and file ID
/// cannot be told apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RootWitness(pub Sha256Digest);

impl RootWitness {
    /// `airk/source-root-witness/1` over one field: the canonical bytes of
    /// `airk_process::root_identity::RootIdentity`, which mark a missing
    /// creation time.
    pub fn of(canonical_identity: &[u8]) -> Self {
        Self(framed_digest(
            b"airk/source-root-witness/1",
            &[canonical_identity],
        ))
    }
}

impl fmt::Display for RootWitness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for RootWitness {
    type Err = anyhow::Error;
    fn from_str(value: &str) -> Result<Self> {
        Ok(Self(value.parse()?))
    }
}

impl RuleId {
    /// The ID follows from the owner, position and mode. It is stable while
    /// those are unchanged, and no caller allocates one.
    fn derive(domain: &[u8], owner: &str, at: &Location, mode: RuleMode) -> Self {
        let digest = framed_digest(
            domain,
            &[
                owner.as_bytes(),
                at.index_id.to_string().as_bytes(),
                at.source_root_id.to_string().as_bytes(),
                at.path.as_bytes(),
                mode.as_str().as_bytes(),
            ],
        );
        let mut id = [0; 16];
        id.copy_from_slice(&digest.as_bytes()[..16]);
        Self::from_identity(Incarnation::from_bytes(id))
    }

    pub fn group(group: QueryProjectId, at: &Location, mode: RuleMode) -> Self {
        Self::derive(b"airk/group-rule/1", &group.to_string(), at, mode)
    }

    pub fn agent_exclusion(at: &Location) -> Self {
        Self::derive(
            b"airk/agent-exclusion/1",
            &at.index_id.to_string(),
            at,
            RuleMode::Exclude,
        )
    }
}

words!(RuleMode {
    Subtree = "subtree",
    Repository = "repository",
    Exclude = "exclude",
});

impl RuleMode {
    pub const fn includes(self) -> bool {
        !matches!(self, Self::Exclude)
    }
}

/// One rule as a caller sends it. The service supplies everything else.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupRuleDraft {
    pub at: Location,
    pub mode: RuleMode,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupRule {
    pub id: RuleId,
    pub at: Location,
    pub mode: RuleMode,
    /// The root as the owner reviewed it in the preview.
    pub reviewed_root: RootWitness,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<RuleReviewReason>,
}

/// The rules of one group that name one folder. `revision` is the revision of
/// the whole rule set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupMember {
    pub project_id: QueryProjectId,
    pub index_id: IndexId,
    pub revision: CatalogRevision,
    pub rules: Vec<GroupRule>,
}

/// A group with a rule in review is refused until its owner edits it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupReviewRequired {
    pub group: QueryProjectId,
    pub rules: Vec<RuleReview>,
}

impl GroupReviewRequired {
    pub const CODE: &str = "group_review_required";
}

impl fmt::Display for GroupReviewRequired {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: review the group before using it:", Self::CODE)?;
        self.rules
            .iter()
            .try_for_each(|rule| write!(f, " {} ({})", rule.id, rule.review.as_str()))
    }
}
impl std::error::Error for GroupReviewRequired {}

/// A rule set that cannot be saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupRulesRefused {
    NoInclusion,
    Empty,
    TooLarge,
    Duplicate,
    Rule {
        at: Location,
        mode: RuleMode,
        reason: RuleReviewReason,
    },
}

impl GroupRulesRefused {
    pub const CODE: &str = "group_rules_refused";
}

impl fmt::Display for GroupRulesRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", Self::CODE)?;
        match self {
            Self::NoInclusion => {
                f.write_str("a group needs at least one folder, repository or subtree")
            }
            Self::Empty => f.write_str("the exclusions remove everything that the group includes"),
            Self::TooLarge => f.write_str("the group has too many rules or its paths are too long"),
            Self::Duplicate => f.write_str("the same rule appears twice"),
            Self::Rule { at, mode, reason } => write!(
                f,
                "the {} rule at {} in {} cannot be used ({})",
                mode.as_str(),
                if at.path.is_empty() { "." } else { &at.path },
                at.source_root_id,
                reason.as_str()
            ),
        }
    }
}
impl std::error::Error for GroupRulesRefused {}

/// The group has a rule that a reader of plain subtrees cannot apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupFormUnavailable;

impl GroupFormUnavailable {
    pub const CODE: &str = "selection_unavailable";
}

impl fmt::Display for GroupFormUnavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: this read cannot apply the repository or exclusion rules of the group",
            Self::CODE
        )
    }
}
impl std::error::Error for GroupFormUnavailable {}

/// The stable code of a refused group, when `error` is one.
pub fn refusal_code(error: &anyhow::Error) -> Option<&'static str> {
    if error.is::<GroupReviewRequired>() {
        Some(GroupReviewRequired::CODE)
    } else if error.is::<GroupFormUnavailable>() {
        Some(GroupFormUnavailable::CODE)
    } else if error.is::<GroupRulesRefused>() {
        Some(GroupRulesRefused::CODE)
    } else {
        None
    }
}

/// Whether `inner` is `outer` or lies below it, by whole path components in
/// the same folder and source root.
pub fn contains(outer: &Location, inner: &Location) -> bool {
    outer.index_id == inner.index_id
        && outer.source_root_id == inner.source_root_id
        && path_contains(&outer.path, &inner.path)
}

pub fn path_contains(outer: &str, inner: &str) -> bool {
    outer.is_empty()
        || inner
            .strip_prefix(outer)
            .is_some_and(|tail| tail.is_empty() || tail.starts_with('/'))
}

/// Check the form of a complete rule set. Native observations are separate.
pub fn validate_drafts(rules: &[GroupRuleDraft]) -> Result<()> {
    ensure!(
        rules.len() <= MAX_GROUP_RULES && encoded_size(&rules, MAX_GROUP_DRAFT_BYTES).is_ok(),
        GroupRulesRefused::TooLarge
    );
    ensure!(
        unique_bounded(rules, MAX_GROUP_RULES).is_ok(),
        GroupRulesRefused::Duplicate
    );
    for rule in rules {
        relative_path(&rule.at.path, true)?;
    }
    let (include, exclude): (Vec<_>, Vec<_>) = rules.iter().partition(|rule| rule.mode.includes());
    ensure!(!include.is_empty(), GroupRulesRefused::NoInclusion);
    ensure!(
        include
            .iter()
            .any(|rule| !exclude.iter().any(|gone| contains(&gone.at, &rule.at))),
        GroupRulesRefused::Empty
    );
    Ok(())
}

/// What the native owner observed for one source root that a rule names.
#[derive(Clone, Debug)]
pub enum RootObservation {
    /// The folder or root left the library.
    Removed,
    /// The directory could not be identified.
    Unproven,
    Present {
        witness: RootWitness,
        /// Absent when the root was never examined for repositories.
        boundaries: Option<SourceBoundaries>,
    },
}

/// What an observation means for one rule. `reviewed` is absent while the owner
/// reviews the rule for the first time. `exists` is the directory at `path`.
pub fn review(
    mode: RuleMode,
    path: &str,
    reviewed: Option<RootWitness>,
    root: &RootObservation,
    exists: bool,
) -> Option<RuleReviewReason> {
    let (witness, boundaries) = match root {
        RootObservation::Removed => return Some(RuleReviewReason::FolderRemoved),
        RootObservation::Unproven => return Some(RuleReviewReason::RootReplaced),
        RootObservation::Present {
            witness,
            boundaries,
        } => (witness, boundaries),
    };
    if reviewed.is_some_and(|reviewed| reviewed != *witness) {
        return Some(RuleReviewReason::RootReplaced);
    }
    match mode {
        // A missing exclusion is kept, and applies again when it returns.
        RuleMode::Exclude => None,
        _ if !exists => Some(RuleReviewReason::LocationMissing),
        RuleMode::Subtree => None,
        RuleMode::Repository => repository(path, boundaries.as_ref()),
    }
}

/// A live check confirms the directory. A repository boundary is checked
/// separately against the publication a read uses.
pub fn review_live_place(
    rule: &GroupRule,
    root: &RootObservation,
    exists: bool,
) -> Option<RuleReviewReason> {
    let mode = match rule.mode {
        RuleMode::Repository => RuleMode::Subtree,
        mode => mode,
    };
    review(mode, &rule.at.path, Some(rule.reviewed_root), root, exists)
}

fn repository(path: &str, boundaries: Option<&SourceBoundaries>) -> Option<RuleReviewReason> {
    let Some(boundaries) = boundaries else {
        return Some(RuleReviewReason::BoundaryUncertain);
    };
    // A gap at or above the repository leaves its own boundary unsettled. A gap
    // below it only stops the arm at that branch.
    if boundaries.unlocalized.is_some()
        || boundaries
            .gaps
            .iter()
            .any(|gap| path_contains(&gap.path, path))
    {
        return Some(RuleReviewReason::BoundaryUncertain);
    }
    (!boundaries.repositories.iter().any(|row| row.path == path))
        .then_some(RuleReviewReason::BoundaryLost)
}

/// The stored rules of a reviewed edit. Every rule must pass now: an edit
/// cannot keep a rule that would need review.
pub fn reviewed_rules(
    group: QueryProjectId,
    drafts: &[GroupRuleDraft],
    mut observe: impl FnMut(&GroupRuleDraft) -> Result<(RootObservation, bool)>,
) -> Result<Vec<GroupRule>> {
    validate_drafts(drafts)?;
    drafts
        .iter()
        .map(|draft| {
            let (root, exists) = observe(draft)?;
            match (
                review(draft.mode, &draft.at.path, None, &root, exists),
                root,
            ) {
                (None, RootObservation::Present { witness, .. }) => Ok(GroupRule {
                    id: RuleId::group(group, &draft.at, draft.mode),
                    at: draft.at.clone(),
                    mode: draft.mode,
                    reviewed_root: witness,
                    review: None,
                }),
                (reason, _) => Err(GroupRulesRefused::Rule {
                    at: draft.at.clone(),
                    mode: draft.mode,
                    reason: reason.unwrap_or(RuleReviewReason::RootReplaced),
                }
                .into()),
            }
        })
        .collect()
}

impl GroupMember {
    /// Whether the group takes anything from this folder.
    pub fn includes(&self) -> bool {
        self.rules.iter().any(|rule| rule.mode.includes())
    }

    /// Whether a rule includes `at` and none excludes it. A repository rule
    /// counts by position only, because its stops need the published roster.
    pub fn covers(&self, at: &Location) -> bool {
        let rule = |included: bool| {
            self.rules
                .iter()
                .any(|rule| rule.mode.includes() == included && contains(&rule.at, at))
        };
        rule(true) && !rule(false)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            (1..=MAX_GROUP_RULES).contains(&self.rules.len()),
            "invalid group member rule count"
        );
        for rule in &self.rules {
            relative_path(&rule.at.path, true)?;
            ensure!(
                rule.at.index_id == self.index_id
                    && rule.id == RuleId::group(self.project_id, &rule.at, rule.mode),
                "group rule identity conflict"
            );
        }
        Ok(())
    }
}

impl GroupSummary {
    pub fn of<'a>(rules: impl IntoIterator<Item = &'a GroupRule>) -> Self {
        let mut summary = Self::default();
        for rule in rules {
            summary.rules += 1;
            summary.repositories += usize::from(rule.mode == RuleMode::Repository);
            summary.exclusions += usize::from(rule.mode == RuleMode::Exclude);
            if let Some(review) = rule.review {
                summary.review.push(RuleReview {
                    id: rule.id,
                    review,
                });
            }
        }
        summary
    }
}

impl QueryProject {
    pub fn require_ready(&self) -> Result<()> {
        ensure!(
            self.group.review.is_empty(),
            GroupReviewRequired {
                group: self.id,
                rules: self.group.review.clone(),
            }
        );
        Ok(())
    }

    fn own<'a>(&self, member: &'a GroupMember) -> Result<&'a [GroupRule]> {
        member.validate()?;
        ensure!(
            member.project_id == self.id && member.revision == self.scope_revision,
            "group member belongs to another group revision"
        );
        Ok(&member.rules)
    }

    /// The complete rule set of a ready group as a location set. The caller
    /// supplies every member at the group's revision.
    pub fn location_set(&self, members: &[GroupMember]) -> Result<LocationSet> {
        self.location_set_within(members, |_| true)
    }

    /// The rules of this group that lie `inside` what a reader holds, as a
    /// location set. A rule outside is left out and never refuses, whatever
    /// its review says; a rule inside that needs review refuses with only the
    /// rules inside. The caller supplies every member at the group's
    /// revision, so a missing rule is never read as an absent one.
    pub fn location_set_within(
        &self,
        members: &[GroupMember],
        inside: impl Fn(&GroupRule) -> bool,
    ) -> Result<LocationSet> {
        let mut rules = Vec::new();
        for member in members {
            rules.extend(self.own(member)?);
        }
        ensure!(
            rules.len() == self.group.rules,
            "group rules are incomplete"
        );
        let pending: Vec<_> = self
            .group
            .review
            .iter()
            // A review that names none of the rules cannot be placed outside.
            .filter(|review| {
                rules
                    .iter()
                    .find(|rule| rule.id == review.id)
                    .is_none_or(|rule| inside(rule))
            })
            .cloned()
            .collect();
        ensure!(
            pending.is_empty(),
            GroupReviewRequired {
                group: self.id,
                rules: pending,
            }
        );
        let mut set = LocationSet {
            include: Vec::new(),
            exclude: Vec::new(),
        };
        for rule in rules {
            if inside(rule) {
                let mode = match rule.mode {
                    RuleMode::Subtree => LocationMode::Subtree,
                    RuleMode::Repository => LocationMode::Repository,
                    RuleMode::Exclude => {
                        set.exclude.push(rule.at.clone());
                        continue;
                    }
                };
                set.include.push(LocationArm {
                    mode,
                    at: rule.at.clone(),
                });
            }
        }
        set.include.sort();
        set.exclude.sort();
        unique_bounded(&set.include, MAX_GROUP_RULES)?;
        unique_bounded(&set.exclude, MAX_GROUP_RULES)?;
        Ok(set)
    }

    /// Workbench recording, record transfer and chat scope only: one member
    /// as positive subtrees, for the stored Workbench shapes that hold scope
    /// atoms. Every native read uses effective arms instead. A repository or
    /// exclusion rule anywhere refuses the whole group, not only the member
    /// that holds it.
    pub fn subtree_atoms(&self, member: &GroupMember) -> Result<Membership> {
        self.require_ready()?;
        ensure!(
            self.group.repositories == 0 && self.group.exclusions == 0,
            GroupFormUnavailable
        );
        let mut scope: Vec<_> = self
            .own(member)?
            .iter()
            .map(|rule| ScopeAtom {
                source_root_id: rule.at.source_root_id,
                kind: PathScope::Subtree,
                path: rule.at.path.clone(),
            })
            .collect();
        scope.sort();
        Ok(Membership {
            project_id: member.project_id,
            index_id: member.index_id,
            revision: member.revision,
            scope,
        })
    }
}
