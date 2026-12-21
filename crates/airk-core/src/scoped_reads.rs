// SPDX-License-Identifier: Apache-2.0
//! Inert, publication-compiled read selectors. These values are not IPC credentials.
pub use crate::scope_records::{ScopeSelectionObservation, SelectionOwnerKind, SelectionScopeRef};
use crate::{
    agent_availability::{path_withholds, withholds},
    evidence_report::{CoverageGap, MAX_COVERAGE_GAPS},
    group_rules::{contains, path_contains},
    identity::Sha256Digest,
    index_catalog::{IndexId, PathScope, SourceRootId, relative_path},
    location_selection::{Location, LocationSet, MAX_SET_LOCATIONS},
    read_scope::EffectiveArm,
    repository_boundaries::SourceBoundaries,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Stops of one arm: the nested repositories and uncertain branches of one
/// root's roster (4,096 and 256).
pub const MAX_COMPILED_STOPS: usize = 4_096 + 256;
/// Exclusions of one member: requested, saved and shared.
pub const MAX_COMPILED_EXCLUSIONS: usize = MAX_SET_LOCATIONS;

fn canonical_virtual_path(path: &str, empty: bool) -> bool {
    path.len() <= 8192
        && (empty || !path.is_empty())
        && !path.contains(['\\', ':', '\0'])
        && (path.is_empty()
            || path
                .split('/')
                .all(|part| !part.is_empty() && part != "." && part != ".."))
}

/// Stable source identity and its original native root, supplied by the catalog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceDescriptor {
    pub source_root_id: SourceRootId,
    pub original_root: String,
}

/// Exact retained source-name projection supplied only through protected native
/// reads. Current catalog aliases cannot substitute for published aliases.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberSourceProjection {
    pub source_root_id: SourceRootId,
    pub original_root: String,
    pub primary: bool,
    pub aliases: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopedSourceProjection {
    pub publication: crate::evidence::RevisionEnvelope,
    pub scope_fingerprint: Sha256Digest,
    pub sources: Vec<MemberSourceProjection>,
}

impl ScopedSourceProjection {
    pub fn validate(&self) -> Result<()> {
        use crate::index_catalog::{MAX_SOURCE_ROOTS, unique_bounded};
        use std::collections::BTreeSet;
        ensure!(
            !self.publication.collection.is_empty()
                && self.publication.collection.len() <= 128
                && self.publication.incarnation == self.publication.token.incarnation
                && self.publication.generation == self.publication.token.generation
                && self.publication.revision == self.publication.token.revision,
            ScopeReadRefused
        );
        unique_bounded(
            &self
                .sources
                .iter()
                .map(|source| source.source_root_id)
                .collect::<Vec<_>>(),
            MAX_SOURCE_ROOTS,
        )?;
        let mut roots = BTreeSet::new();
        let mut aliases = BTreeSet::new();
        ensure!(
            self.sources.iter().filter(|source| source.primary).count() <= 1,
            ScopeReadRefused
        );
        for source in &self.sources {
            ensure!(
                roots.insert(&source.original_root)
                    && source.original_root.len() <= 4096
                    && std::path::Path::new(&source.original_root).is_absolute()
                    && source.aliases.len() <= 16
                    && (!source.primary || source.aliases.is_empty())
                    && (source.primary || !source.aliases.is_empty()),
                ScopeReadRefused
            );
            for alias in &source.aliases {
                ensure!(
                    !alias.is_empty()
                        && alias.len() <= 32
                        && alias.bytes().all(|byte| byte.is_ascii_lowercase()
                            || byte.is_ascii_digit()
                            || b"_-".contains(&byte))
                        && aliases.insert(alias),
                    ScopeReadRefused
                );
            }
        }
        ensure!(aliases.len() <= 16, ScopeReadRefused);
        crate::index_catalog::encoded_size(self, crate::MAX_RESPONSE_BYTES)?;
        Ok(())
    }
}

/// Installed authorization identity only. This is not a freshness observation,
/// a publication selector, a live grant check, or permission to widen a read.
/// Its one source is the in-memory selection (`selection`) the read was
/// admitted under; it serializes exactly as the former optional field did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopeObservation {
    pub schema: u32,
    pub qualifier: ScopeQualifier,
    pub fingerprint: Sha256Digest,
    pub selection: ScopeSelectionObservation,
    /// P6f contains one member; the same contract admits up to 32 in P7.
    pub members: Vec<ScopeMemberObservation>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScopeQualifier {
    SelectedSubset,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopeMemberObservation {
    pub index_id: crate::index_catalog::IndexId,
    pub memberships: Vec<ScopeMembershipObservation>,
    pub source_root_ids: Vec<SourceRootId>,
    pub source_revision: crate::index_catalog::CatalogRevision,
    pub policy_epoch: u64,
    pub policy_digest: Option<Sha256Digest>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopeMembershipObservation {
    pub project_id: crate::index_catalog::QueryProjectId,
    pub membership_revision: crate::index_catalog::CatalogRevision,
}
impl ScopeObservation {
    pub fn validate(&self) -> Result<()> {
        use crate::index_catalog::{MAX_SELECTION, MAX_SOURCE_ROOTS, unique_bounded};
        ensure!(
            self.schema == 1 && !self.members.is_empty(),
            ScopeReadRefused
        );
        unique_bounded(
            &self
                .members
                .iter()
                .map(|member| member.index_id)
                .collect::<Vec<_>>(),
            MAX_SELECTION,
        )?;
        // U106(d): only an open agent read has no project memberships.
        let agent = self.selection.owner == SelectionOwnerKind::Agent;
        for member in &self.members {
            ensure!(
                (agent || !member.memberships.is_empty())
                    && member.policy_epoch <= i64::MAX as u64
                    && (member.policy_epoch == 0) == member.policy_digest.is_none(),
                ScopeReadRefused
            );
            unique_bounded(
                &member
                    .memberships
                    .iter()
                    .map(|membership| membership.project_id)
                    .collect::<Vec<_>>(),
                MAX_SELECTION,
            )?;
            unique_bounded(&member.source_root_ids, MAX_SOURCE_ROOTS)?;
        }
        crate::index_catalog::encoded_size(self, 16 * 1024)?;
        Ok(())
    }
}

#[derive(Debug)]
pub struct ScopeErrorObservation {
    pub observation: ScopeObservation,
    pub message: String,
}
impl std::fmt::Display for ScopeErrorObservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for ScopeErrorObservation {}

#[derive(Clone, Copy, Debug)]
pub struct ScopeReplyBudget {
    pub required_bytes: usize,
    pub maximum_bytes: usize,
}
impl ScopeReplyBudget {
    pub fn receipt(self) -> serde_json::Value {
        serde_json::json!({"error":{"code":"scope_reply_budget","retryable":false,"required_bytes":self.required_bytes,"maximum_bytes":self.maximum_bytes}})
    }
}
impl std::fmt::Display for ScopeReplyBudget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Scoped authorization metadata cannot fit this response frame; narrow the requested result or increase its output budget.")
    }
}
impl std::error::Error for ScopeReplyBudget {}

/// One inclusion of the compiled predicate in the published spelling. `stops`
/// are the branches where this arm ends: nested repositories and uncertain
/// branches below a repository arm. They belong to this arm alone, so another
/// arm can still include what they leave out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompiledPathAtom {
    pub kind: PathScope,
    pub path: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stops: Vec<String>,
}

/// The one predicate that every filtered read of one member applies. The
/// virtual form (`atoms`, `exclude`) uses the published spelling, the source
/// form (`source_atoms`, `source_exclude`) the original roots. Both are
/// compiled from the same selection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompiledReadScope {
    pub fingerprint: Sha256Digest,
    pub atoms: Vec<CompiledPathAtom>,
    pub source_atoms: Vec<CompiledSourceAtom>,
    pub external_aliases: Vec<String>,
    /// Subtrees removed from the whole union: requested, saved and shared.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_exclude: Vec<CompiledSourceExclusion>,
    /// Shared agent denials, which cover every spelling that may name the
    /// same directory (`agent_availability::withholds`). They are never mixed
    /// with the exclusions above, which compare exactly.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub withheld: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_withheld: Vec<CompiledSourceExclusion>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompiledSourceAtom {
    pub original_root: String,
    pub kind: PathScope,
    pub path: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stops: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompiledSourceExclusion {
    pub original_root: String,
    pub path: String,
}

/// Whether `path` is `outer` or lies below it, by whole components.
fn below(outer: &str, path: &str) -> bool {
    outer.is_empty()
        || path
            .strip_prefix(outer)
            .is_some_and(|tail| tail.is_empty() || tail.starts_with('/'))
}

impl CompiledReadScope {
    /// Whether the predicate has a stop, an exclusion or a denial. The
    /// whole-scope shortcut is never taken then.
    pub fn narrows(&self) -> bool {
        !self.exclude.is_empty()
            || !self.source_exclude.is_empty()
            || !self.withheld.is_empty()
            || !self.source_withheld.is_empty()
            || self.atoms.iter().any(|atom| !atom.stops.is_empty())
            || self.source_atoms.iter().any(|atom| !atom.stops.is_empty())
    }

    /// Bounded metadata proof; never enumerates the indexed path roster. It is
    /// false whenever a stop or an exclusion exists.
    pub fn covers_sources(
        &self,
        primary: &str,
        aliases: &std::collections::BTreeMap<String, String>,
    ) -> bool {
        if self.narrows() {
            return false;
        }
        let native = |root: &str| {
            self.source_atoms.iter().any(|atom| {
                atom.original_root == root
                    && atom.kind == PathScope::Subtree
                    && atom.path.is_empty()
            })
        };
        let virtual_root = |prefix: &str| {
            self.atoms
                .iter()
                .any(|atom| atom.kind == PathScope::Subtree && atom.path == prefix)
        };
        aliases.len() <= 16
            && self.external_aliases.len() == aliases.len()
            && aliases
                .keys()
                .all(|alias| self.external_aliases.contains(alias))
            && native(primary)
            && virtual_root("")
            && aliases
                .iter()
                .all(|(alias, root)| native(root) && virtual_root(&format!("@{alias}")))
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.external_aliases.len() <= 16
                && self.external_aliases.iter().all(|alias| !alias.is_empty()
                    && alias.len() <= 32
                    && alias.bytes().all(|b| b.is_ascii_lowercase()
                        || b.is_ascii_digit()
                        || b == b'-'
                        || b == b'_')),
            "invalid compiled aliases"
        );
        ensure!(
            self.atoms.len() <= 32 * 128,
            "compiled scope capacity exceeded"
        );
        for atom in &self.atoms {
            ensure!(
                canonical_virtual_path(&atom.path, atom.kind == PathScope::Subtree)
                    && atom.stops.len() <= MAX_COMPILED_STOPS
                    && (atom.stops.is_empty() || atom.kind == PathScope::Subtree)
                    && atom.stops.iter().all(|stop| {
                        canonical_virtual_path(stop, false)
                            && stop != &atom.path
                            && below(&atom.path, stop)
                    }),
                "invalid compiled path"
            );
        }
        ensure!(
            [&self.exclude, &self.withheld].iter().all(|gone| {
                gone.len() <= MAX_COMPILED_EXCLUSIONS
                    && gone.iter().all(|path| canonical_virtual_path(path, true))
            }) && self.source_exclude.len() <= MAX_COMPILED_EXCLUSIONS
                && self.source_withheld.len() <= MAX_COMPILED_EXCLUSIONS,
            "invalid compiled exclusion"
        );
        for exclusion in self.source_exclude.iter().chain(&self.source_withheld) {
            ensure!(
                !exclusion.original_root.is_empty() && exclusion.original_root.len() <= 4096,
                "invalid original source root"
            );
            relative_path(&exclusion.path, true)?;
        }
        ensure!(
            self.source_atoms.len() <= 32 * 128,
            "compiled source scope capacity exceeded"
        );
        for atom in &self.source_atoms {
            ensure!(
                !atom.original_root.is_empty() && atom.original_root.len() <= 4096,
                "invalid original source root"
            );
            relative_path(&atom.path, atom.kind == PathScope::Subtree)?;
            ensure!(
                atom.stops.len() <= MAX_COMPILED_STOPS
                    && (atom.stops.is_empty() || atom.kind == PathScope::Subtree)
                    && atom
                        .stops
                        .iter()
                        .all(|stop| stop != &atom.path && below(&atom.path, stop)),
                "invalid compiled source stop"
            );
            for stop in &atom.stops {
                relative_path(stop, false)?;
            }
        }
        Ok(())
    }
    pub fn allows_source(&self, root: &str, path: &str) -> bool {
        canonical_virtual_path(path, false)
            && !self
                .source_exclude
                .iter()
                .any(|exclusion| exclusion.original_root == root && below(&exclusion.path, path))
            && !self
                .source_withheld
                .iter()
                .any(|denied| denied.original_root == root && path_withholds(&denied.path, path))
            && self.source_atoms.iter().any(|atom| {
                atom.original_root == root
                    && (atom.path == path
                        || atom.kind == PathScope::Subtree && below(&atom.path, path))
                    && !atom.stops.iter().any(|stop| below(stop, path))
            })
    }
    pub fn allows_path(&self, path: &str) -> bool {
        let namespace = self.namespace(path);
        canonical_virtual_path(path, false)
            && !self
                .exclude
                .iter()
                .any(|exclusion| self.namespace(exclusion) == namespace && below(exclusion, path))
            && !self
                .withheld
                .iter()
                .any(|denied| self.namespace(denied) == namespace && path_withholds(denied, path))
            && self.atoms.iter().any(|atom| {
                namespace == self.namespace(&atom.path)
                    && (atom.path == path
                        || atom.kind == PathScope::Subtree && below(&atom.path, path))
                    && !atom.stops.iter().any(|stop| below(stop, path))
            })
    }
    fn namespace<'a>(&'a self, path: &str) -> Option<&'a str> {
        let path = path.strip_prefix('@')?;
        self.external_aliases
            .iter()
            .find(|alias| {
                path == alias.as_str()
                    || path
                        .strip_prefix(alias.as_str())
                        .is_some_and(|tail| tail.starts_with('/'))
            })
            .map(String::as_str)
    }
}

/// One granted arm of a member. Exclusions never belong to an arm: section 2
/// subtracts saved, requested and policy exclusions from the whole union, so
/// no sibling group or directly selected folder can reopen them. Repository
/// stops stay local to the arm; the worker derives them from `repository`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadArm {
    pub include: EffectiveArm,
}

/// Everything one member of a read may reach: its arms, less the exclusions
/// that hold for the whole member, less what the shared policy withholds.
/// `exclude` holds the saved exclusions of every selected group and compares
/// exactly. `withheld` holds the availability denials of an agent's read and
/// covers every spelling that may name the same directory, so the two are
/// never one list. A request's own exclusions are not authority: the executor
/// proves them against this member and the worker applies them as part of
/// eligibility.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberSelection {
    pub index_id: IndexId,
    /// Sorted and unique.
    pub arms: Vec<ReadArm>,
    /// Sorted and unique.
    pub exclude: Vec<Location>,
    /// Sorted and unique; empty for an owner's read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub withheld: Vec<Location>,
}

impl ReadArm {
    /// Everything at and below `at`, with no repository condition.
    pub fn below(at: Location) -> Self {
        Self {
            include: EffectiveArm {
                at,
                repository: None,
            },
        }
    }

    /// The arms a location set gives one folder. An arm that one of the set's
    /// exclusions covers reaches nothing and is left out; the exclusions
    /// themselves are the member's (`saved_exclusions`).
    pub fn of_set(set: &LocationSet, index_id: IndexId) -> Vec<Self> {
        let mut arms: Vec<Self> = set
            .include
            .iter()
            .filter(|arm| arm.at.index_id == index_id)
            .filter(|arm| !set.exclude.iter().any(|gone| contains(gone, &arm.at)))
            .map(|arm| Self {
                include: EffectiveArm::from(arm),
            })
            .collect();
        arms.sort();
        arms.dedup();
        arms
    }

    /// The saved exclusions a location set holds in one folder, sorted. They
    /// end every arm of the member, whichever group granted it.
    pub fn saved_exclusions(set: &LocationSet, index_id: IndexId) -> Vec<Location> {
        let mut exclude: Vec<Location> = set
            .exclude
            .iter()
            .filter(|gone| gone.index_id == index_id)
            .cloned()
            .collect();
        exclude.sort();
        exclude.dedup();
        exclude
    }
}

impl MemberSelection {
    /// The effective arms of this member, for its scope digest.
    pub fn include(&self) -> Vec<EffectiveArm> {
        let mut include: Vec<_> = self.arms.iter().map(|arm| arm.include.clone()).collect();
        include.sort();
        include.dedup();
        include
    }

    /// Each root of a folder, read whole.
    pub fn whole(index_id: IndexId, roots: impl IntoIterator<Item = SourceRootId>) -> Self {
        let mut arms: Vec<_> = roots
            .into_iter()
            .map(|source_root_id| {
                ReadArm::below(Location {
                    index_id,
                    source_root_id,
                    path: String::new(),
                })
            })
            .collect();
        arms.sort();
        arms.dedup();
        Self {
            index_id,
            arms,
            exclude: Vec::new(),
            withheld: Vec::new(),
        }
    }

    pub fn validate(&self) -> Result<()> {
        let own = |at: &Location| -> Result<()> {
            ensure!(at.index_id == self.index_id, ScopeReadRefused);
            relative_path(&at.path, true)?;
            Ok(())
        };
        ensure!(
            !self.arms.is_empty()
                && self.arms.len() <= MAX_SET_LOCATIONS
                && self.arms.windows(2).all(|pair| pair[0] < pair[1])
                && [&self.exclude, &self.withheld].iter().all(|gone| {
                    gone.len() <= MAX_SET_LOCATIONS && gone.windows(2).all(|pair| pair[0] < pair[1])
                }),
            ScopeReadRefused
        );
        for arm in &self.arms {
            own(&arm.include.at)?;
            if let Some(repository) = &arm.include.repository {
                own(repository)?;
                ensure!(contains(repository, &arm.include.at), ScopeReadRefused);
            }
        }
        for at in self.exclude.iter().chain(&self.withheld) {
            own(at)?;
        }
        Ok(())
    }

    /// The roots any arm names.
    pub fn roots(&self) -> BTreeSet<SourceRootId> {
        self.arms
            .iter()
            .map(|arm| arm.include.at.source_root_id)
            .collect()
    }

    /// Whether an exclusion or a denial holds all of `at`.
    pub fn holds_out(&self, at: &Location) -> bool {
        self.exclude.iter().any(|gone| contains(gone, at))
            || self.withheld.iter().any(|denied| withholds(denied, at))
    }

    /// Whether `at` is inside the selection by position. A repository arm
    /// counts by position only here; its stops need the published roster.
    pub fn covers(&self, at: &Location) -> bool {
        !self.holds_out(at) && self.arms.iter().any(|arm| contains(&arm.include.at, at))
    }

    /// Whether a typed location can be held by this member by position: it
    /// lies in an arm, or an arm lies below it, and no member exclusion or
    /// denial holds it. Repository stops need the published roster, which the worker
    /// applies, so this never decides that a location is published.
    pub fn reaches(&self, at: &Location) -> bool {
        !self.holds_out(at)
            && self.arms.iter().any(|arm| {
                (contains(&arm.include.at, at) || contains(at, &arm.include.at))
                    && !self.holds_out(&arm.include.at)
            })
    }

    /// Every listed root read whole, with no exclusion of any kind. Anything
    /// less is a narrowed read, whose freshness may describe only the
    /// selection.
    pub fn whole_folder(&self, roots: &[SourceRootId]) -> bool {
        self.exclude.is_empty()
            && self.withheld.is_empty()
            && roots.iter().all(|root| {
                self.arms.iter().any(|arm| {
                    arm.include.at.source_root_id == *root
                        && arm.include.at.path.is_empty()
                        && arm.include.repository.is_none()
                })
            })
    }

    /// Compile this member against the repository roster of the publication
    /// being read. A repository arm reaches only the files whose nearest
    /// detected repository is its own: nested repositories below it become
    /// stops, and so do uncertain branches, which are reported. An arm whose
    /// repository is uncertain or no longer detected reaches nothing and is
    /// reported the same way.
    pub fn compile(
        &self,
        fingerprint: Sha256Digest,
        sources: &[SourceDescriptor],
        boundaries: &BTreeMap<SourceRootId, SourceBoundaries>,
        primary: &str,
        aliases: &BTreeMap<String, String>,
    ) -> Result<(CompiledReadScope, Vec<CoverageGap>)> {
        self.validate()?;
        let mut prefixes = BTreeMap::new();
        for source in sources {
            let prefix = if source.original_root == primary {
                String::new()
            } else {
                let mut matching = aliases
                    .iter()
                    .filter(|(_, root)| **root == source.original_root);
                let (alias, _) = matching.next().ok_or(ScopeReadRefused)?;
                ensure!(matching.next().is_none(), ScopeReadRefused);
                format!("@{alias}")
            };
            prefixes.insert(source.source_root_id, (prefix, &source.original_root));
        }
        let spell = |at: &Location| -> Result<String> {
            let (prefix, _) = prefixes.get(&at.source_root_id).ok_or(ScopeReadRefused)?;
            if prefix.is_empty() {
                // A primary-root path cannot acquire an external source
                // because its spelling matches a published alias.
                ensure!(
                    !aliases.keys().any(|alias| {
                        at.path
                            .strip_prefix('@')
                            .is_some_and(|path| below(alias, path))
                    }),
                    ScopeReadRefused
                );
            }
            Ok(match (prefix.is_empty(), at.path.is_empty()) {
                (true, _) => at.path.clone(),
                (false, true) => prefix.clone(),
                (false, false) => format!("{prefix}/{}", at.path),
            })
        };
        let mut gaps = BTreeSet::new();
        let mut atoms = BTreeMap::<String, BTreeSet<String>>::new();
        let mut source_atoms = BTreeMap::<(String, String), BTreeSet<String>>::new();
        for arm in &self.arms {
            let at = &arm.include.at;
            let Some(stops) = arm_stops(arm, boundaries.get(&at.source_root_id), &mut gaps) else {
                continue;
            };
            let virtual_path = spell(at)?;
            let (_, original) = &prefixes[&at.source_root_id];
            let mut spelled = BTreeSet::new();
            for stop in &stops {
                spelled.insert(spell(&Location {
                    path: stop.clone(),
                    ..at.clone()
                })?);
            }
            // The same position from two arms reaches the union of both, so
            // only the branches every arm stops at stay stopped.
            merge(atoms.entry(virtual_path), spelled);
            merge(
                source_atoms.entry(((*original).clone(), at.path.clone())),
                stops,
            );
        }
        let mut exclude = BTreeSet::new();
        let mut source_exclude = BTreeSet::new();
        for gone in &self.exclude {
            let Some((_, original)) = prefixes.get(&gone.source_root_id) else {
                continue;
            };
            exclude.insert(spell(gone)?);
            source_exclude.insert(CompiledSourceExclusion {
                original_root: (*original).clone(),
                path: gone.path.clone(),
            });
        }
        let mut withheld = BTreeSet::new();
        let mut source_withheld = BTreeSet::new();
        for denied in &self.withheld {
            let Some((_, original)) = prefixes.get(&denied.source_root_id) else {
                continue;
            };
            // A denial whose spelling belongs to an alias names no published
            // path of this root; the source form below still holds.
            if let Ok(path) = spell(denied) {
                withheld.insert(path);
            }
            source_withheld.insert(CompiledSourceExclusion {
                original_root: (*original).clone(),
                path: denied.path.clone(),
            });
        }
        let scope = CompiledReadScope {
            fingerprint,
            atoms: atoms
                .into_iter()
                .map(|(path, stops)| CompiledPathAtom {
                    kind: PathScope::Subtree,
                    path,
                    stops: stops.into_iter().collect(),
                })
                .collect(),
            source_atoms: source_atoms
                .into_iter()
                .map(|((original_root, path), stops)| CompiledSourceAtom {
                    original_root,
                    kind: PathScope::Subtree,
                    path,
                    stops: stops.into_iter().collect(),
                })
                .collect(),
            external_aliases: aliases.keys().cloned().collect(),
            exclude: exclude.into_iter().collect(),
            source_exclude: source_exclude.into_iter().collect(),
            withheld: withheld.into_iter().collect(),
            source_withheld: source_withheld.into_iter().collect(),
        };
        scope.validate()?;
        // A gap is projected after the selection: one inside a saved
        // exclusion or an agent denial describes nothing this read could
        // reach, so it is never reported.
        let mut gaps: Vec<_> = gaps
            .into_iter()
            .filter(|gap| match gap {
                CoverageGap::RepositoryUncertain { at } => !self.holds_out(at),
                _ => true,
            })
            .collect();
        if gaps.len() > MAX_COVERAGE_GAPS - 2 {
            gaps.truncate(MAX_COVERAGE_GAPS - 2);
            gaps.push(CoverageGap::SizeBudget {});
        }
        Ok((scope, gaps))
    }
}

/// Two arms at the same position reach the union of what each reaches, so a
/// branch stays stopped only where both arms stop it.
fn merge<K: Ord>(
    entry: std::collections::btree_map::Entry<'_, K, BTreeSet<String>>,
    stops: BTreeSet<String>,
) {
    use std::collections::btree_map::Entry;
    match entry {
        Entry::Vacant(slot) => {
            slot.insert(stops);
        }
        Entry::Occupied(mut slot) => {
            let mut kept = BTreeSet::new();
            for one in slot.get() {
                for two in &stops {
                    if path_contains(one, two) {
                        kept.insert(two.clone());
                    } else if path_contains(two, one) {
                        kept.insert(one.clone());
                    }
                }
            }
            slot.insert(outermost(kept));
        }
    }
}

/// Drop each stop that lies below another stop.
fn outermost(stops: BTreeSet<String>) -> BTreeSet<String> {
    // Only a stop's own ancestors can contain it, so a large roster costs no
    // comparison of every pair.
    let below_another = |stop: &str| {
        !stop.is_empty()
            && (stops.contains("")
                || stop
                    .match_indices('/')
                    .any(|(end, _)| stops.contains(&stop[..end])))
    };
    stops
        .iter()
        .filter(|stop| !below_another(stop))
        .cloned()
        .collect()
}
/// The root-relative stops of one arm, or nothing when the arm reaches no file.
fn arm_stops(
    arm: &ReadArm,
    boundaries: Option<&SourceBoundaries>,
    gaps: &mut BTreeSet<CoverageGap>,
) -> Option<BTreeSet<String>> {
    let at = &arm.include.at;
    let mut stops: BTreeSet<String> = BTreeSet::new();
    let Some(repository) = &arm.include.repository else {
        return Some(outermost(stops));
    };
    let uncertain = |gaps: &mut BTreeSet<CoverageGap>, path: &str| {
        gaps.insert(CoverageGap::RepositoryUncertain {
            at: Location {
                path: path.into(),
                ..at.clone()
            },
        });
    };
    let Some(boundaries) = boundaries.filter(|known| {
        known.unlocalized.is_none()
            && !known
                .gaps
                .iter()
                .any(|gap| path_contains(&gap.path, &at.path))
    }) else {
        uncertain(gaps, &at.path);
        return None;
    };
    if boundaries
        .repositories
        .binary_search_by(|row| row.path.as_str().cmp(&repository.path))
        .is_err()
    {
        // The saved or requested repository is no longer detected.
        uncertain(gaps, &at.path);
        return None;
    }
    for nested in &boundaries.repositories {
        if nested.path == repository.path || !path_contains(&repository.path, &nested.path) {
            continue;
        }
        if path_contains(&nested.path, &at.path) {
            // A nested repository holds the whole arm.
            return None;
        }
        if path_contains(&at.path, &nested.path) {
            stops.insert(nested.path.clone());
        }
    }
    for gap in &boundaries.gaps {
        // A branch already stopped by a nested repository is outside this
        // arm, so its uncertainty is not this arm's gap.
        if path_contains(&at.path, &gap.path)
            && !stops.iter().any(|stop| path_contains(stop, &gap.path))
        {
            stops.insert(gap.path.clone());
            uncertain(gaps, &gap.path);
        }
    }
    Some(outermost(stops))
}

/// A handler cannot safely represent this read under the installed authority.
/// Never convert this refusal into an unrestricted metadata fallback.
#[derive(Clone, Copy, Debug)]
pub struct ScopeReadRefused;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScopeReadFailureCode {
    ScopedReadUnavailable,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopeReadFailure {
    pub schema: u32,
    pub code: ScopeReadFailureCode,
    pub retryable: bool,
}
impl ScopeReadRefused {
    pub const fn receipt(self) -> ScopeReadFailure {
        ScopeReadFailure {
            schema: 1,
            code: ScopeReadFailureCode::ScopedReadUnavailable,
            retryable: false,
        }
    }
}
impl std::fmt::Display for ScopeReadRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("scoped_read_unavailable: read is outside the installed authority or cannot be safely scoped")
    }
}
impl std::error::Error for ScopeReadRefused {}

/// A newer publication landed under the same authority after this read's
/// native model work (change-log entry 67). Not a refusal: the authority is
/// unchanged. The work that already spent model tokens is never replayed, so
/// the result is not delivered and the caller decides whether to ask again.
#[derive(Clone, Copy, Debug)]
pub struct PublicationAdvanced;
impl PublicationAdvanced {
    pub const CODE: &'static str = "publication_advanced";
    pub fn receipt(self) -> serde_json::Value {
        serde_json::json!({"error":{"code":Self::CODE,"retryable":false,
            "query_replay_safe":false,"message":self.to_string()}})
    }
}
impl std::fmt::Display for PublicationAdvanced {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The index published a newer revision after this read's model work; the result is not delivered and the read is not replayed automatically.")
    }
}
impl std::error::Error for PublicationAdvanced {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn full_source_proof_requires_coherent_native_and_virtual_atoms() {
        use std::collections::BTreeMap;
        let aliases = BTreeMap::from([("docs".into(), "external".into())]);
        let mut scope = CompiledReadScope {
            exclude: Vec::new(),
            source_exclude: Vec::new(),
            withheld: Vec::new(),
            source_withheld: Vec::new(),
            fingerprint: Sha256Digest::from_bytes([1; 32]),
            atoms: vec![],
            external_aliases: vec!["docs".into()],
            source_atoms: vec!["primary", "external"]
                .into_iter()
                .map(|root| CompiledSourceAtom {
                    stops: Vec::new(),
                    original_root: root.into(),
                    kind: PathScope::Subtree,
                    path: String::new(),
                })
                .collect(),
        };
        assert!(!scope.covers_sources("primary", &aliases));
        scope.atoms = vec!["", "@docs"]
            .into_iter()
            .map(|path| CompiledPathAtom {
                stops: Vec::new(),
                kind: PathScope::Subtree,
                path: path.into(),
            })
            .collect();
        assert!(scope.covers_sources("primary", &aliases));
        assert!(scope.allows_path("primary.rs"));
        assert!(scope.allows_path("@docs/external.rs"));
        scope.external_aliases.clear();
        assert!(!scope.covers_sources("primary", &aliases));
        scope.external_aliases.push("docs".into());
        scope.atoms[1].kind = PathScope::Exact;
        assert!(!scope.covers_sources("primary", &aliases));
        scope.atoms[1].kind = PathScope::Subtree;
        scope.source_atoms[1].path = "public".into();
        assert!(!scope.covers_sources("primary", &aliases));
    }
    #[test]
    fn exact_and_subtree_are_component_bounded_and_empty_is_deny() {
        let mut scope = CompiledReadScope {
            exclude: Vec::new(),
            source_exclude: Vec::new(),
            withheld: Vec::new(),
            source_withheld: Vec::new(),
            fingerprint: Sha256Digest::from_bytes([1; 32]),
            atoms: vec![],
            source_atoms: vec![],
            external_aliases: vec!["docs".into()],
        };
        assert!(!scope.allows_path("anything"));
        scope.atoms.push(CompiledPathAtom {
            stops: Vec::new(),
            kind: PathScope::Exact,
            path: "one".into(),
        });
        scope.atoms.push(CompiledPathAtom {
            stops: Vec::new(),
            kind: PathScope::Subtree,
            path: "@docs/public".into(),
        });
        assert!(scope.allows_path("one"));
        assert!(!scope.allows_path("one/child"));
        assert!(scope.allows_path("@docs/public/a"));
        assert!(!scope.allows_path("@docs/publicity/a"));
        assert!(!scope.allows_path("@docs/public/../private"));
        assert!(!scope.allows_path("@docs\\public\\a"));
        scope.atoms.push(CompiledPathAtom {
            stops: Vec::new(),
            kind: PathScope::Subtree,
            path: String::new(),
        });
        assert!(scope.allows_path("@notes.md"));
        assert!(scope.allows_path("@types/file.ts"));
        assert!(!scope.allows_path("@docs/private/a"));
        assert!(scope.allows_path(&"a".repeat(8192)));
        let long = format!("@docs/{}", "x".repeat(4096));
        scope.atoms.push(CompiledPathAtom {
            stops: Vec::new(),
            kind: PathScope::Exact,
            path: long.clone(),
        });
        assert!(scope.validate().is_ok());
        assert!(scope.allows_path(&long));
    }

    #[test]
    fn an_uncertain_branch_inside_a_denied_subtree_is_never_a_gap() -> Result<()> {
        use crate::identity::Incarnation;
        let index_id = IndexId::from_identity(Incarnation::from_bytes([2; 16]));
        let source = SourceRootId::from_identity(Incarnation::from_bytes([3; 16]));
        let at = |path: &str| Location {
            index_id,
            source_root_id: source,
            path: path.into(),
        };
        let boundaries: crate::repository_boundaries::SourceBoundaries =
            serde_json::from_value(serde_json::json!({
                "repositories": [{"path": "", "evidence": "git_directory"}],
                "gaps": [
                    {"path": "src/odd", "reason": "marker_invalid"},
                    {"path": "vendor/broken", "reason": "marker_invalid"},
                ],
            }))?;
        let member = |exclude: Vec<Location>, withheld: Vec<Location>| MemberSelection {
            index_id,
            arms: vec![ReadArm {
                include: EffectiveArm {
                    at: at(""),
                    repository: Some(at("")),
                },
            }],
            exclude,
            withheld,
        };
        let compile = |selection: &MemberSelection| {
            selection.compile(
                Sha256Digest::from_bytes([1; 32]),
                &[SourceDescriptor {
                    source_root_id: source,
                    original_root: "primary".into(),
                }],
                &BTreeMap::from([(source, boundaries.clone())]),
                "primary",
                &BTreeMap::new(),
            )
        };
        let uncertain = |path: &str| CoverageGap::RepositoryUncertain { at: at(path) };
        // Both branches are uncertain while the whole repository is selected.
        let (_, gaps) = compile(&member(Vec::new(), Vec::new()))?;
        assert_eq!(gaps, vec![uncertain("src/odd"), uncertain("vendor/broken")]);
        // An excluded or denied `vendor` hides its branch, which this read
        // cannot reach, and the stop still holds the branch out of the scope.
        for (exclude, withheld) in [
            (vec![at("vendor")], Vec::new()),
            (Vec::new(), vec![at("vendor")]),
            // A denial covers every spelling of the same directory.
            (Vec::new(), vec![at("Vendor")]),
        ] {
            let (scope, gaps) = compile(&member(exclude, withheld))?;
            assert_eq!(gaps, vec![uncertain("src/odd")]);
            assert!(!scope.allows_path("vendor/broken/lib.rs"));
            assert!(!scope.allows_path("src/odd/lib.rs"));
            assert!(scope.allows_path("src/lib.rs"));
        }
        // An exclusion compares exactly, so it hides only its own spelling.
        let (_, gaps) = compile(&member(vec![at("Vendor")], Vec::new()))?;
        assert_eq!(gaps, vec![uncertain("src/odd"), uncertain("vendor/broken")]);
        Ok(())
    }
}
