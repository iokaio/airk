// SPDX-License-Identifier: Apache-2.0
//! Inert combined-read contracts. Selection and publication identities confer no authority.
use crate::{
    evidence::RevisionEnvelope,
    identity::{Sha256Digest, framed_digest},
    index_catalog::{
        CatalogRevision, IndexId, MAX_SELECTION, QueryProjectId, SourceRootId, encoded_size,
        relative_path, unique_bounded,
    },
    location_selection::Location,
    scoped_reads::{MemberSelection, ReadArm},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Locate the existing publication token in a canonical combined member body.
pub fn member_publication_token(body: &serde_json::Value) -> Option<&str> {
    body.pointer("/publication/token")
        .or_else(|| body.pointer("/read/publication/token"))
        .or_else(|| body.pointer("/evidence/publication/token"))
        .and_then(serde_json::Value::as_str)
}

pub fn member_requires_source_projection(body: &serde_json::Value, origin_requested: bool) -> bool {
    origin_requested
        || !crate::verification::ReferenceInventory::collect(body)
            .references
            .is_empty()
}

pub const RANK_FUSION_POLICY: &str = "airk.rank-fusion.rrf-equal/1";
pub const COMBINED_READ_SCHEMA: &str = "airk.combined-read/1";
pub mod agent_evidence;
pub mod header_templates;
pub mod origins;
pub mod query_scope;
pub mod read_retry;
pub mod recommendations;
pub mod shared_values;
pub use origins::{PublicationMemberRef, QualifiedOrigin, RankedOrigin, materialize_ranked_origin};

/// Logical metadata view only. Retain and validate the original wire body and
/// delivery receipt separately; this expanded copy is never a replacement for
/// the bytes authenticated by that receipt.
pub fn materialize_combined_read(combined: &serde_json::Value) -> Result<serde_json::Value> {
    use serde_json::Value;
    ensure!(
        combined.get("schema").and_then(Value::as_str) == Some(COMBINED_READ_SCHEMA),
        "invalid combined read namespace"
    );
    encoded_size(combined, crate::MAX_RESPONSE_BYTES * (MAX_SELECTION + 4))?;
    let members = combined
        .get("members")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("combined members are missing"))?;
    ensure!(
        !members.is_empty() && members.len() <= MAX_SELECTION,
        "invalid combined member count"
    );
    let ranking = combined
        .get("ranking")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("combined ranking is missing"))?;
    ensure!(ranking.len() <= 100, "combined ranking exceeds bound");
    let mut logical = combined.clone();
    if let Some(fields) = logical.as_object_mut() {
        fields.remove("delivery_observation");
    }
    logical["derived_view"] = serde_json::json!("materialized_native_members");
    for (offset, member) in members.iter().enumerate() {
        let index: IndexId = serde_json::from_value(member["index_id"].clone())?;
        logical["members"][offset]["result"] =
            shared_values::materialize_combined_member_result(combined, index)?;
    }
    for (offset, rank) in ranking.iter().enumerate() {
        logical["ranking"][offset]["origin"] =
            serde_json::to_value(materialize_ranked_origin(combined, rank)?)?;
    }
    Ok(logical)
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum MemberAvailability {
    #[default]
    Report,
    Require,
}

/// New Project selectors only. Legacy `project`, including mixed selectors,
/// is rejected by this closed shape and retains its separate one-index route.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuerySelection {
    pub project_ids: Vec<QueryProjectId>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub index_ids: Option<Vec<IndexId>>,
    #[serde(default)]
    pub member_availability: MemberAvailability,
}

fn present<'de, D, T>(deserializer: D) -> std::result::Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

impl QuerySelection {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.project_ids.is_empty(),
            "Project selection is required"
        );
        unique_bounded(&self.project_ids, MAX_SELECTION)?;
        if let Some(indexes) = &self.index_ids {
            ensure!(!indexes.is_empty(), "index subset must not be empty");
            unique_bounded(indexes, MAX_SELECTION)?;
        }
        encoded_size(self, 4096)?;
        Ok(())
    }

    /// Resolve against an in-memory window/admin selection grant (selection
    /// authority spec §3.6): `memberships` are the current non-empty
    /// memberships of the selection's projects and indexes, read by the native
    /// owner at exactly the selection's catalog revision. The same rules as
    /// membership rules apply to every selected Project; no identity is created.
    /// U105/U106(d): an open agent read names indexes only and reads each
    /// whole. It has no Project, so it never passes [`Self::validate`].
    pub fn validate_open(&self) -> Result<()> {
        ensure!(self.project_ids.is_empty(), "an open read names no Project");
        let indexes = self
            .index_ids
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("an open read names its indexes"))?;
        ensure!(!indexes.is_empty(), "index subset must not be empty");
        unique_bounded(indexes, MAX_SELECTION)?;
        encoded_size(self, 4096)?;
        Ok(())
    }

    /// Resolve an open agent read (U106(d)): every named index is a member
    /// with no Project membership, reading every enabled root less the agent
    /// denials. `members` are what the native owner admitted at exactly the
    /// agent selection's catalog revision, one per named index.
    pub fn resolve_open(
        &self,
        members: &[MemberSelection],
        selection: crate::scoped_reads::ScopeSelectionObservation,
    ) -> Result<ResolvedSelection> {
        self.validate_open()?;
        ensure!(
            selection.owner == crate::scoped_reads::SelectionOwnerKind::Agent,
            "an open read requires an agent selection"
        );
        let named = self
            .index_ids
            .iter()
            .flatten()
            .copied()
            .collect::<BTreeSet<_>>();
        let observed = members
            .iter()
            .map(|member| member.index_id)
            .collect::<BTreeSet<_>>();
        ensure!(
            members.len() == observed.len() && named == observed,
            "open members differ from the named indexes"
        );
        let mut resolved = members
            .iter()
            .map(|member| {
                ensure!(
                    member.roots().len() <= crate::index_catalog::MAX_SOURCE_ROOTS,
                    "an open member reads 1 to 17 sources"
                );
                member.validate()?;
                Ok(ResolvedMember {
                    index_id: member.index_id,
                    memberships: Vec::new(),
                    scope: member.clone(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        resolved.sort_by_key(|member| member.index_id);
        let resolved = ResolvedSelection {
            project_ids: Vec::new(),
            members: resolved,
            selection,
            member_availability: self.member_availability,
        };
        resolved.validate()?;
        Ok(resolved)
    }

    /// Resolve the admitted Open roster. Direct indexes have whole-source scope, while
    /// membership-backed indexes retain the precise Project rows used for attribution.
    pub fn resolve_open_members(
        &self,
        direct: &[MemberSelection],
        memberships: &[GrantedArms],
        selection: crate::scoped_reads::ScopeSelectionObservation,
    ) -> Result<ResolvedSelection> {
        use crate::scoped_reads::SelectionOwnerKind;
        ensure!(
            selection.owner == SelectionOwnerKind::Agent,
            "expected an agent selection"
        );
        if self.project_ids.is_empty() {
            ensure!(
                memberships.is_empty(),
                "unexpected membership in direct selection"
            );
            return self.resolve_open(direct, selection);
        }
        self.validate()?;
        let direct_ids: Vec<_> = direct.iter().map(|member| member.index_id).collect();
        let mut members = if direct.is_empty() {
            Vec::new()
        } else {
            Self {
                project_ids: Vec::new(),
                index_ids: Some(direct_ids),
                member_availability: self.member_availability,
            }
            .resolve_open(direct, selection)?
            .members
        };
        let mut projects = Vec::new();
        if !memberships.is_empty() {
            let query = Self {
                index_ids: None,
                ..self.clone()
            };
            let scoped = query.resolve_observed_memberships(memberships, selection)?;
            projects = scoped.project_ids;
            members.extend(scoped.members);
        }
        members.sort_by_key(|member| member.index_id);
        let resolved = ResolvedSelection {
            project_ids: projects,
            members,
            selection,
            member_availability: self.member_availability,
        };
        resolved.validate()?;
        if let Some(requested) = &self.index_ids {
            ensure!(
                requested.len() == resolved.members.len()
                    && requested.iter().all(|id| resolved.member(*id).is_some()),
                "open members differ from the named indexes"
            );
        }
        Ok(resolved)
    }

    /// A granted Project with no nonempty membership in the observed roster contributes nothing.
    pub fn resolve_observed_memberships(
        &self,
        memberships: &[GrantedArms],
        selection: crate::scoped_reads::ScopeSelectionObservation,
    ) -> Result<ResolvedSelection> {
        self.validate()?;
        ensure!(
            memberships.len() <= MAX_SELECTION * MAX_SELECTION,
            "selection membership capacity exceeded"
        );
        let mut query = self.clone();
        query
            .project_ids
            .retain(|id| memberships.iter().any(|row| row.project_id == *id));
        query.resolve_selection(memberships, selection)
    }

    pub fn resolve_selection(
        &self,
        memberships: &[GrantedArms],
        selection: crate::scoped_reads::ScopeSelectionObservation,
    ) -> Result<ResolvedSelection> {
        self.validate()?;
        ensure!(
            memberships.len() <= MAX_SELECTION * MAX_SELECTION,
            "selection membership capacity exceeded"
        );
        let (project_ids, members) = self.resolve_memberships(memberships)?;
        let resolved = ResolvedSelection {
            project_ids,
            members,
            selection,
            member_availability: self.member_availability,
        };
        resolved.validate()?;
        Ok(resolved)
    }

    fn resolve_memberships(
        &self,
        memberships: &[GrantedArms],
    ) -> Result<(Vec<QueryProjectId>, Vec<ResolvedMember>)> {
        let projects = self.project_ids.iter().copied().collect::<BTreeSet<_>>();
        let mut permitted = BTreeMap::<IndexId, Vec<GrantedArms>>::new();
        let mut seen_projects = BTreeSet::new();
        for membership in memberships {
            if projects.contains(&membership.project_id) {
                seen_projects.insert(membership.project_id);
                permitted
                    .entry(membership.index_id)
                    .or_default()
                    .push(membership.clone());
            }
        }
        ensure!(projects == seen_projects, "unknown or ungranted Project");
        if let Some(indexes) = &self.index_ids {
            ensure!(
                indexes.iter().all(|id| permitted.contains_key(id)),
                "index is outside the selected Project union"
            );
            permitted.retain(|id, _| indexes.contains(id));
        }
        ensure!(
            !permitted.is_empty() && permitted.len() <= MAX_SELECTION,
            "selected Project union is empty or exceeds capacity"
        );
        let mut members = Vec::with_capacity(permitted.len());
        for (index_id, mut memberships) in permitted {
            memberships.sort_by_key(|member| member.project_id);
            let first = &memberships[0];
            ensure!(
                memberships.iter().all(|member| {
                    member.source_revision == first.source_revision
                        && member.policy_epoch == first.policy_epoch
                        && member.policy_digest == first.policy_digest
                        && member.exclude == first.exclude
                        && member.withheld == first.withheld
                }),
                "inconsistent shared-index authority"
            );
            let scope = GrantedArms::union(index_id, &memberships)?;
            members.push(ResolvedMember {
                index_id,
                memberships,
                scope,
            });
        }
        Ok((projects.into_iter().collect(), members))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedSelection {
    pub project_ids: Vec<QueryProjectId>,
    /// Sorted by unique index ID, independently of caller or Project order.
    pub members: Vec<ResolvedMember>,
    /// The one authority source: the in-memory selection this read was
    /// admitted under. It serializes as the former optional field did.
    pub selection: crate::scoped_reads::ScopeSelectionObservation,
    pub member_availability: MemberAvailability,
}

/// Canonical public selection observation. The native owner retains the full
/// frozen memberships and union predicates; their digest binds every scope and
/// revision without serializing those predicates repeatedly in each read.
/// Its one source is the in-memory selection the read was admitted under.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SelectedScopeObservation {
    #[schemars(with = "Vec<String>")]
    pub project_ids: Vec<QueryProjectId>,
    pub index_ids: Vec<IndexId>,
    pub selection: crate::scoped_reads::ScopeSelectionObservation,
    pub member_availability: MemberAvailability,
    pub identity: Sha256Digest,
}
impl ResolvedSelection {
    pub fn observation(&self) -> Result<SelectedScopeObservation> {
        Ok(SelectedScopeObservation {
            project_ids: self.project_ids.clone(),
            index_ids: self.members.iter().map(|member| member.index_id).collect(),
            selection: self.selection,
            member_availability: self.member_availability,
            identity: self.identity()?,
        })
    }
    pub fn validate(&self) -> Result<()> {
        unique_bounded(&self.project_ids, MAX_SELECTION)?;
        let agent = self.selection.owner == crate::scoped_reads::SelectionOwnerKind::Agent;
        ensure!(
            (agent || !self.project_ids.is_empty())
                && self.project_ids.windows(2).all(|pair| pair[0] < pair[1]),
            "noncanonical selected Projects"
        );
        let ids = self
            .members
            .iter()
            .map(|member| member.index_id)
            .collect::<Vec<_>>();
        unique_bounded(&ids, MAX_SELECTION)?;
        ensure!(
            !ids.is_empty() && ids.windows(2).all(|pair| pair[0] < pair[1]),
            "noncanonical selected indexes"
        );
        for member in &self.members {
            if agent && member.memberships.is_empty() {
                // A directly selected index reads its enabled roots, less the
                // agent denials, without a membership.
                member.scope.validate()?;
                ensure!(
                    member.scope.index_id == member.index_id
                        && member.scope.roots().len() <= crate::index_catalog::MAX_SOURCE_ROOTS
                        && member.scope.arms.iter().all(|arm| {
                            arm.include.at.path.is_empty() && arm.include.repository.is_none()
                        }),
                    "an open member is not read whole"
                );
                continue;
            }
            ensure!(
                !member.memberships.is_empty(),
                "selected member has no authorization"
            );
            let projects = member.project_ids();
            unique_bounded(&projects, MAX_SELECTION)?;
            ensure!(
                projects.windows(2).all(|pair| pair[0] < pair[1])
                    && projects.iter().all(|id| self.project_ids.contains(id)),
                "foreign or noncanonical membership"
            );
            let first = &member.memberships[0];
            for membership in &member.memberships {
                membership.validate()?;
                ensure!(
                    membership.index_id == member.index_id
                        && membership.source_revision == first.source_revision
                        && membership.policy_epoch == first.policy_epoch
                        && membership.policy_digest == first.policy_digest
                        && membership.exclude == first.exclude
                        && membership.withheld == first.withheld
                        && membership.policy_epoch <= i64::MAX as u64
                        && (membership.policy_epoch == 0) == membership.policy_digest.is_none(),
                    "inconsistent selected member identity"
                );
            }
            ensure!(
                member.scope == GrantedArms::union(member.index_id, &member.memberships)?,
                "selected scope differs from membership union"
            );
        }
        Ok(())
    }
    pub fn identity(&self) -> Result<Sha256Digest> {
        self.validate()?;
        Ok(framed_digest(
            b"airk/combined-selection/2",
            &[&serde_json::to_vec(self)?],
        ))
    }
    pub fn member(&self, id: IndexId) -> Option<&ResolvedMember> {
        self.members.iter().find(|member| member.index_id == id)
    }
}

/// One selected group's arms of one folder at its group revision, with the
/// folder's publication identity, the saved exclusions of the whole folder
/// and, for an agent, the shared denials, as the native owner admitted them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrantedArms {
    pub project_id: QueryProjectId,
    pub index_id: IndexId,
    pub revision: CatalogRevision,
    pub arms: Vec<ReadArm>,
    pub exclude: Vec<Location>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub withheld: Vec<Location>,
    pub source_revision: CatalogRevision,
    pub policy_epoch: u64,
    pub policy_digest: Option<Sha256Digest>,
}

impl GrantedArms {
    pub fn validate(&self) -> Result<()> {
        self.selection().validate()
    }

    /// What this grant alone reaches.
    fn selection(&self) -> MemberSelection {
        MemberSelection {
            index_id: self.index_id,
            arms: self.arms.clone(),
            exclude: self.exclude.clone(),
            withheld: self.withheld.clone(),
        }
    }

    /// The member every grant of one folder reaches together.
    pub fn union(index_id: IndexId, grants: &[Self]) -> Result<MemberSelection> {
        let mut arms: Vec<ReadArm> = grants
            .iter()
            .flat_map(|grant| grant.arms.iter().cloned())
            .collect();
        arms.sort();
        arms.dedup();
        // Every grant's exclusions end the whole union (read contract,
        // section 2, step 6), so one group can never reopen another's.
        let every = |held: fn(&Self) -> &Vec<Location>| {
            let mut every: Vec<Location> = grants.iter().flat_map(held).cloned().collect();
            every.sort();
            every.dedup();
            every
        };
        let member = MemberSelection {
            index_id,
            arms,
            exclude: every(|grant| &grant.exclude),
            withheld: every(|grant| &grant.withheld),
        };
        member.validate()?;
        Ok(member)
    }

    /// Whether this grant reaches `at` by position. Repository stops need the
    /// published roster, which the worker applies.
    pub fn covers(&self, at: &Location) -> bool {
        self.selection().covers(at)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedMember {
    pub index_id: IndexId,
    pub memberships: Vec<GrantedArms>,
    /// The union of the memberships' arms less the folder's exclusions.
    pub scope: MemberSelection,
}

impl ResolvedMember {
    pub fn project_ids(&self) -> Vec<QueryProjectId> {
        self.memberships
            .iter()
            .map(|member| member.project_id)
            .collect()
    }
    /// The supplied path is canonical source-relative text, never a virtual
    /// alias path. Source identity must come from the native retained reader.
    pub fn projects_for(&self, root: SourceRootId, path: &str) -> Result<Vec<QueryProjectId>> {
        relative_path(path, false)?;
        let at = Location {
            index_id: self.index_id,
            source_root_id: root,
            path: path.into(),
        };
        Ok(self
            .memberships
            .iter()
            .filter(|member| member.covers(&at))
            .map(|member| member.project_id)
            .collect())
    }
}
/// One total budget, allocated without multiplying allowances by member count.
/// Zero allocations are explicit unqueried members, never successful zero hits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SharedBudgets {
    pub limit: usize,
    pub max_bytes: usize,
    pub deadline_ms: u64,
    pub verification_max_sources: usize,
    pub verification_max_bytes: u64,
    pub verification_deadline_ms: u64,
    /// U107: every member's count allocation, exactly (1..=100); `limit` is
    /// then the overall cap. Absent, the encoding is the pre-U107 one and the
    /// count budget is split evenly. Byte, deadline and verification budgets
    /// stay shared either way.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_per_index"
    )]
    #[schemars(with = "Option<usize>")]
    pub limit_per_index: Option<usize>,
}

/// `limit_per_index` is a number when present; `null` is refused.
fn present_per_index<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<usize>, D::Error> {
    usize::deserialize(deserializer).map(Some)
}

/// U107: the per-index count times the member count exceeds the call's
/// overall count cap (its `limit`, or the per-call maximum of 100).
pub const LIMIT_PER_INDEX_TOO_LARGE: &str = "combined_limit_per_index_too_large";

/// U107: `limit_per_index` times the member count exceeds the overall cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitPerIndexTooLarge;
impl std::fmt::Display for LimitPerIndexTooLarge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(LIMIT_PER_INDEX_TOO_LARGE)
    }
}
impl std::error::Error for LimitPerIndexTooLarge {}

/// U107: the overall count cap of a read with `limit_per_index` over
/// `members` indexes: the caller's `limit`, else members x per-index. The
/// per-index total may not exceed that cap nor the per-call maximum of 100.
pub fn per_index_cap(members: usize, limit: Option<usize>, per_index: usize) -> Result<usize> {
    ensure!(
        (1..=MAX_SELECTION).contains(&members) && (1..=100).contains(&per_index),
        "invalid limit_per_index request"
    );
    let total = members * per_index;
    let cap = limit.unwrap_or(total);
    ensure!(total <= cap && cap <= 100, LimitPerIndexTooLarge);
    Ok(cap)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberAllocation {
    pub index_id: IndexId,
    pub limit: usize,
    pub max_bytes: usize,
    pub deadline_ms: u64,
    pub verification_max_sources: usize,
    pub verification_max_bytes: u64,
    pub verification_deadline_ms: u64,
}

impl MemberAllocation {
    pub fn admits_read(&self) -> bool {
        self.limit > 0 && self.max_bytes > 0 && self.deadline_ms > 0
    }
}

impl SharedBudgets {
    pub fn validate(&self) -> Result<()> {
        crate::validate_budget(self.limit, self.max_bytes)?;
        ensure!(
            self.limit_per_index
                .is_none_or(|per_index| (1..=100).contains(&per_index)),
            "limit_per_index must be 1..100"
        );
        ensure!(
            (1..=120_000).contains(&self.deadline_ms),
            "combined deadline must be 1..120000 ms"
        );
        ensure!(
            self.verification_max_sources <= crate::read_limits::MAX_SOURCES
                && self.verification_max_bytes <= crate::read_limits::MAX_BYTES
                && self.verification_deadline_ms <= crate::read_limits::MAX_DEADLINE_MS,
            "combined verification budget exceeds bounds"
        );
        Ok(())
    }
    /// Ordinary combined evidence reads give each verifier the request ceiling.
    /// Source and byte allocations still partition the original totals.
    pub fn allocate_member_reads(
        &self,
        selection: &ResolvedSelection,
    ) -> Result<Vec<MemberAllocation>> {
        let mut allocations = self.allocate(selection)?;
        if self.verification_deadline_ms > 0 {
            for allocation in &mut allocations {
                allocation.verification_deadline_ms =
                    crate::read_attempt::READ_OPERATION_BUDGET.as_millis() as u64;
            }
        }
        Ok(allocations)
    }

    pub fn allocate(&self, selection: &ResolvedSelection) -> Result<Vec<MemberAllocation>> {
        self.validate()?;
        selection.validate()?;
        let members = selection
            .members
            .iter()
            .map(|member| member.index_id)
            .collect::<Vec<_>>();
        unique_bounded(&members, MAX_SELECTION)?;
        ensure!(
            !members.is_empty() && members.windows(2).all(|pair| pair[0] < pair[1]),
            "noncanonical combined members"
        );
        let n = members.len() as u64;
        // U107: exactly the per-index count, under the overall cap.
        if let Some(per_index) = self.limit_per_index {
            ensure!(
                members.len() * per_index <= self.limit,
                LimitPerIndexTooLarge
            );
        }
        // Both ordinary counts and bytes go to the first canonical members
        // when scarce. An explicit per-index count has already fit every member.
        let runnable = members.len().min(self.limit).min(self.max_bytes) as u64;
        let share = |total: u64, count: u64, offset: usize| {
            total / count + u64::from((offset as u64) < total % count)
        };
        let part = |total, offset| share(total, n, offset);
        Ok(members
            .into_iter()
            .enumerate()
            .map(|(offset, index_id)| MemberAllocation {
                index_id,
                limit: self
                    .limit_per_index
                    .unwrap_or_else(|| part(self.limit as u64, offset) as usize),
                max_bytes: part(self.max_bytes as u64, offset) as usize,
                deadline_ms: if (offset as u64) < runnable {
                    share(self.deadline_ms, runnable, offset)
                } else {
                    0
                },
                verification_max_sources: part(self.verification_max_sources as u64, offset)
                    as usize,
                verification_max_bytes: part(self.verification_max_bytes, offset),
                verification_deadline_ms: part(self.verification_deadline_ms, offset),
            })
            .collect())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PublicationObservation {
    Published,
    Unpublished,
    Unobserved,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MemberPublication {
    pub index_id: IndexId,
    pub state: PublicationObservation,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publication: Option<RevisionEnvelope>,
}

impl MemberPublication {
    pub fn current(&self) -> Option<&RevisionEnvelope> {
        self.publication
            .as_ref()
            .filter(|_| self.state == PublicationObservation::Published)
    }

    pub fn observed(index_id: IndexId, publication: Option<RevisionEnvelope>) -> Self {
        let state = if publication.is_some() {
            PublicationObservation::Published
        } else {
            PublicationObservation::Unpublished
        };
        Self {
            index_id,
            state,
            publication,
        }
    }

    /// An unsuccessful read can carry an earlier authenticated envelope. Keep it
    /// for lossless result reconstruction without treating it as current.
    pub fn unobserved(index_id: IndexId, publication: Option<RevisionEnvelope>) -> Self {
        Self {
            index_id,
            state: PublicationObservation::Unobserved,
            publication,
        }
    }
}

impl<'de> Deserialize<'de> for MemberPublication {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            index_id: IndexId,
            #[serde(default, deserialize_with = "present")]
            state: Option<PublicationObservation>,
            publication: Option<RevisionEnvelope>,
        }
        let wire = Wire::deserialize(deserializer)?;
        // Old cursors with positive envelopes are unambiguous. Legacy null was also
        // emitted for failed reads and therefore cannot establish an unpublished index.
        let state = wire.state.unwrap_or(if wire.publication.is_some() {
            PublicationObservation::Published
        } else {
            PublicationObservation::Unobserved
        });
        if matches!(
            (state, wire.publication.is_some()),
            (PublicationObservation::Published, false)
                | (PublicationObservation::Unpublished, true)
        ) {
            return Err(serde::de::Error::custom(
                "inconsistent publication observation",
            ));
        }
        Ok(Self {
            index_id: wire.index_id,
            state,
            publication: wire.publication,
        })
    }
}

/// An interval of independent member observations, never an atomic global head.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PublicationVector {
    pub authority: Sha256Digest,
    pub observed_from_unix_ms: u64,
    pub observed_to_unix_ms: u64,
    pub members: Vec<MemberPublication>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PublicationRelation {
    Equal,
    Older,
    Newer,
    Incomparable,
    Inconsistent,
    Unknown,
}

impl PublicationVector {
    pub fn first_unobserved(&self) -> Option<IndexId> {
        self.members
            .iter()
            .find(|member| member.state == PublicationObservation::Unobserved)
            .map(|member| member.index_id)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.observed_to_unix_ms >= self.observed_from_unix_ms,
            "invalid publication observation interval"
        );
        let ids = self
            .members
            .iter()
            .map(|member| member.index_id)
            .collect::<Vec<_>>();
        unique_bounded(&ids, MAX_SELECTION)?;
        ensure!(
            !ids.is_empty() && ids.windows(2).all(|pair| pair[0] < pair[1]),
            "noncanonical publication vector"
        );
        for member in &self.members {
            ensure!(
                !matches!(
                    (member.state, member.publication.is_some()),
                    (PublicationObservation::Published, false)
                        | (PublicationObservation::Unpublished, true)
                ),
                "inconsistent publication observation"
            );
            if let Some(publication) = &member.publication {
                ensure!(
                    !publication.collection.is_empty()
                        && publication.collection.len() <= 128
                        && publication.incarnation == publication.token.incarnation
                        && publication.generation == publication.token.generation
                        && publication.revision == publication.token.revision,
                    "inconsistent member publication"
                );
            }
        }
        Ok(())
    }
    /// Causal display comparison only. This is not an ancestry proof or a
    /// historical read selector; generation comparisons require same authority,
    /// index set, collection and backing incarnation.
    pub fn compare(&self, other: &Self) -> PublicationRelation {
        use PublicationRelation::*;
        if self.validate().is_err() || other.validate().is_err() {
            return Unknown;
        }
        if self.authority != other.authority
            || self
                .members
                .iter()
                .map(|m| m.index_id)
                .ne(other.members.iter().map(|m| m.index_id))
        {
            return Incomparable;
        }
        let (mut older, mut newer) = (false, false);
        for (left, right) in self.members.iter().zip(&other.members) {
            let (Some(left), Some(right)) = (left.current(), right.current()) else {
                return Unknown;
            };
            if left.collection != right.collection || left.incarnation != right.incarnation {
                return Incomparable;
            }
            match left.generation.cmp(&right.generation) {
                std::cmp::Ordering::Less => older = true,
                std::cmp::Ordering::Greater => newer = true,
                std::cmp::Ordering::Equal if left.revision != right.revision => {
                    return Inconsistent;
                }
                std::cmp::Ordering::Equal => {}
            }
        }
        match (older, newer) {
            (true, true) => Incomparable,
            (true, false) => Older,
            (false, true) => Newer,
            (false, false) => Equal,
        }
    }
}

/// Identity for a future paged union. Search itself has no continuation.
/// A transport must validate the encoded cursor and live native authority;
/// this consistency digest is not a capability.
pub fn continuation_identity(
    vector: &PublicationVector,
    selection: &ResolvedSelection,
    filters_projection_budgets: &serde_json::Value,
    merge_positions: &BTreeMap<IndexId, usize>,
) -> Result<Sha256Digest> {
    vector.validate()?;
    selection.validate()?;
    ensure!(
        vector
            .members
            .iter()
            .map(|member| member.index_id)
            .eq(selection.members.iter().map(|member| member.index_id)),
        "cursor publication set differs from selection"
    );
    ensure!(
        merge_positions
            .keys()
            .copied()
            .eq(selection.members.iter().map(|member| member.index_id)),
        "cursor must bind every selected member position"
    );
    encoded_size(filters_projection_budgets, crate::MAX_RESPONSE_BYTES)?;
    ensure!(
        vector
            .members
            .iter()
            .all(|member| member.current().is_some()),
        "continuation requires confirmed published members"
    );
    // A continuation is issued only for confirmed, published members. Keep
    // its v1 consistency digest compatible with existing positive cursors.
    #[derive(Serialize)]
    struct CursorMember<'a> {
        index_id: IndexId,
        publication: &'a Option<RevisionEnvelope>,
    }
    let cursor_members: Vec<_> = vector
        .members
        .iter()
        .map(|m| CursorMember {
            index_id: m.index_id,
            publication: &m.publication,
        })
        .collect();
    Ok(framed_digest(
        b"airk/combined-continuation/1",
        &[
            &serde_json::to_vec(&(vector.authority, cursor_members))?,
            &serde_json::to_vec(selection)?,
            &serde_json::to_vec(filters_projection_budgets)?,
            &serde_json::to_vec(merge_positions)?,
        ],
    ))
}

/// Rank contributions deliberately ignore raw backend/model scores.
pub fn rank_contribution(zero_based_local_rank: usize) -> f64 {
    1.0 / (61.0 + zero_based_local_rank as f64)
}

#[cfg(test)]
mod tests;
