// SPDX-License-Identifier: Apache-2.0
//! The one shared limit on what local MCP clients may read.
//!
//! No record means off. A denial follows the physical directory: a file is
//! available only when every folder that covers it is on, reviewed and does not
//! exclude it. This is separate from the source policy, which keeps files out
//! of the index.
use crate::{
    group_rules::{RootWitness, RuleId},
    identity::{Sha256Digest, framed_digest},
    index_catalog::{
        CatalogRevision, ContextId, IndexId, MAX_SOURCE_ROOTS, SourceRootId, encoded_size,
        relative_path, unique_bounded,
    },
    location_selection::Location,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    str::FromStr,
};

pub const MAX_AGENT_EXCLUSIONS: usize = 128;
/// Encoded bound of one exclusion list as a caller sends it.
pub const MAX_EXCLUSION_BYTES: usize = 24 * 1024;
/// A preview lists at most this many entries of each kind and says when it
/// stopped.
pub const MAX_IMPACT_ROWS: usize = 64;
const MAX_IMPACT_BYTES: usize = 16 * 1024;

/// Why a folder that is on is withheld until its owner reviews it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AvailabilityReview {
    /// A root is another directory, or its witness cannot be checked.
    RootReplaced,
    /// The folder has other roots than the reviewed ones.
    RootsChanged,
    /// An excluded directory is gone, so it may have moved.
    ExclusionMissing,
}

impl AvailabilityReview {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RootReplaced => "root_replaced",
            Self::RootsChanged => "roots_changed",
            Self::ExclusionMissing => "exclusion_missing",
        }
    }
}

impl FromStr for AvailabilityReview {
    type Err = anyhow::Error;
    fn from_str(value: &str) -> Result<Self> {
        Ok(match value {
            "root_replaced" => Self::RootReplaced,
            "roots_changed" => Self::RootsChanged,
            "exclusion_missing" => Self::ExclusionMissing,
            _ => anyhow::bail!("unknown availability review reason"),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewedRoot {
    pub source_root_id: SourceRootId,
    pub witness: RootWitness,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentExclusion {
    pub id: RuleId,
    /// The directory in the spelling the system gave it when it was reviewed.
    pub at: Location,
    /// The directory as reviewed. Null only while the folder is off, for an
    /// exclusion that could not be found when the record was saved.
    #[serde(deserialize_with = "Option::deserialize")]
    pub witness: Option<RootWitness>,
}

/// The stored choice for one folder. One revision covers the whole record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentAvailability {
    pub index_id: IndexId,
    pub enabled: bool,
    pub revision: CatalogRevision,
    /// The roots as reviewed when the folder was turned on. Empty while off.
    pub roots: Vec<ReviewedRoot>,
    /// Kept while the folder is off.
    pub exclusions: Vec<AgentExclusion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<AvailabilityReview>,
}

impl AgentAvailability {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.roots.len() <= MAX_SOURCE_ROOTS
                && self.enabled != self.roots.is_empty()
                && (self.enabled || self.review.is_none()),
            "invalid agent availability record"
        );
        let at: Vec<_> = self.exclusions.iter().map(|row| &row.at).collect();
        unique_bounded(&at, MAX_AGENT_EXCLUSIONS)?;
        ensure!(
            self.exclusions.iter().all(|row| {
                row.at.index_id == self.index_id
                    && row.id == RuleId::agent_exclusion(&row.at)
                    && (!self.enabled || row.witness.is_some())
            }),
            "agent exclusion identity conflict"
        );
        Ok(())
    }
}

pub fn validate_exclusions(index_id: IndexId, exclusions: &[Location]) -> Result<()> {
    ensure!(
        unique_bounded(exclusions, MAX_AGENT_EXCLUSIONS).is_ok()
            && encoded_size(&exclusions, MAX_EXCLUSION_BYTES).is_ok(),
        AvailabilityRefused::Exclusions
    );
    for at in exclusions {
        relative_path(&at.path, true)?;
        ensure!(
            at.index_id == index_id,
            "an exclusion belongs to its own folder"
        );
    }
    Ok(())
}

/// Why a choice cannot be saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AvailabilityRefused {
    /// Too many exclusions, or the same one twice.
    Exclusions,
    /// A root cannot be identified, so it cannot be reviewed.
    Root(SourceRootId),
    /// The directory to exclude does not exist.
    Missing(Location),
}

impl AvailabilityRefused {
    pub const CODE: &str = "agent_availability_refused";
}

impl fmt::Display for AvailabilityRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", Self::CODE)?;
        match self {
            Self::Exclusions => {
                f.write_str("the list has too many exclusions or repeats one of them")
            }
            Self::Root(root) => write!(f, "the directory of {root} cannot be identified"),
            Self::Missing(at) => write!(f, "{} does not exist in {}", at.path, at.source_root_id),
        }
    }
}
impl std::error::Error for AvailabilityRefused {}

/// One live folder as the policy projection sees it.
#[derive(Clone, Debug)]
pub struct FolderPolicy {
    pub index_id: IndexId,
    pub roots: BTreeSet<SourceRootId>,
    /// The folder is on, reviewed, and every root is the reviewed one.
    pub available: bool,
    /// Applied also while the folder is off or in review.
    pub exclusions: Vec<Location>,
}

/// `inner` is the same directory as `outer/path`.
#[derive(Clone, Debug)]
pub struct RootOverlap {
    pub outer: SourceRootId,
    pub inner: SourceRootId,
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DenialCause {
    /// An exclusion of `folder`.
    Excluded,
    /// `folder` is off or needs review.
    FolderWithheld,
    /// It cannot be proved which folders cover this root.
    ContainmentUnproven,
}

/// A subtree that agents never reach, projected onto one registration.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentDenial {
    pub at: Location,
    pub cause: DenialCause,
    pub folder: IndexId,
}

/// The effective shared policy, observed together with its service-wide fence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvailabilitySnapshot {
    /// Changes whenever a rule or a registered root can change the result,
    /// including a withheld registration that no result names.
    pub revision: u64,
    denials: BTreeMap<IndexId, (BTreeSet<SourceRootId>, Vec<AgentDenial>)>,
}

impl AvailabilitySnapshot {
    /// `unproven` holds the roots whose containment could not be established.
    pub fn project(
        revision: u64,
        folders: &[FolderPolicy],
        overlaps: &[RootOverlap],
        unproven: &BTreeSet<SourceRootId>,
    ) -> Self {
        let owner: BTreeMap<_, _> = folders
            .iter()
            .flat_map(|folder| folder.roots.iter().map(move |root| (*root, folder)))
            .collect();
        let mut denials: BTreeMap<_, _> = folders
            .iter()
            .map(|folder| (folder.index_id, (folder.roots.clone(), Vec::new())))
            .collect();
        let mut deny = |root: SourceRootId, path: String, cause, folder: IndexId| {
            let index_id = owner[&root].index_id;
            if let Some((_, rows)) = denials.get_mut(&index_id) {
                rows.push(AgentDenial {
                    at: Location {
                        index_id,
                        source_root_id: root,
                        path,
                    },
                    cause,
                    folder,
                });
            }
        };
        for folder in folders {
            for root in &folder.roots {
                if !folder.available {
                    deny(
                        *root,
                        String::new(),
                        DenialCause::FolderWithheld,
                        folder.index_id,
                    );
                }
                if unproven.contains(root) {
                    deny(
                        *root,
                        String::new(),
                        DenialCause::ContainmentUnproven,
                        folder.index_id,
                    );
                }
            }
            for at in &folder.exclusions {
                if folder.roots.contains(&at.source_root_id) {
                    deny(
                        at.source_root_id,
                        at.path.clone(),
                        DenialCause::Excluded,
                        folder.index_id,
                    );
                }
            }
        }
        for overlap in overlaps {
            let (Some(outer), Some(inner)) = (owner.get(&overlap.outer), owner.get(&overlap.inner))
            else {
                continue;
            };
            // The inner directory is withheld through the outer registration.
            if !inner.available {
                deny(
                    overlap.outer,
                    overlap.path.clone(),
                    DenialCause::FolderWithheld,
                    inner.index_id,
                );
            }
            for at in &inner.exclusions {
                if at.source_root_id == overlap.inner {
                    deny(
                        overlap.outer,
                        join(&overlap.path, &at.path),
                        DenialCause::Excluded,
                        inner.index_id,
                    );
                }
            }
            // The outer folder also covers everything in the inner one.
            if !outer.available {
                deny(
                    overlap.inner,
                    String::new(),
                    DenialCause::FolderWithheld,
                    outer.index_id,
                );
            }
            for at in &outer.exclusions {
                if at.source_root_id != overlap.outer {
                    continue;
                }
                let below = if below(&at.path, &overlap.path).is_some() {
                    Some(String::new())
                } else {
                    below(&overlap.path, &at.path)
                };
                if let Some(path) = below {
                    deny(overlap.inner, path, DenialCause::Excluded, outer.index_id);
                }
            }
        }
        for (_, rows) in denials.values_mut() {
            rows.sort();
            rows.dedup();
        }
        Self { revision, denials }
    }

    /// The denied subtrees of one folder, or nothing when no part of it is
    /// available. An unknown folder is withheld.
    pub fn folder(&self, index_id: IndexId) -> Option<&[AgentDenial]> {
        let (roots, rows) = self.denials.get(&index_id)?;
        let whole: BTreeSet<_> = rows
            .iter()
            .filter(|row| row.at.path.is_empty())
            .map(|row| row.at.source_root_id)
            .collect();
        (!roots.is_subset(&whole)).then_some(rows)
    }

    /// Every denial of one folder, also when all of it is withheld.
    pub fn denials(&self, index_id: IndexId) -> &[AgentDenial] {
        self.denials.get(&index_id).map_or(&[], |(_, rows)| rows)
    }

    /// The digest of the complete effective limit of `folders` before and
    /// after a change, with the saved window choices that start in them. It is
    /// `airk/availability-effect/1` framed over one JSON value:
    ///
    /// `{"folders":[{"index_id":…,"before":E,"after":E},…],"defaults":[…]}`
    ///
    /// with the folders in identifier order, each `E` either `null` for a
    /// folder unknown to that snapshot or `{"roots":[…],"denials":[…]}` with
    /// every registered root and every denial in their stored order, withheld
    /// and unproven roots included, and the defaults in identifier order.
    pub fn effect(
        before: &Self,
        after: &Self,
        folders: &BTreeSet<IndexId>,
        defaults: &BTreeSet<ContextId>,
    ) -> Result<Sha256Digest> {
        #[derive(Serialize)]
        struct Effective<'a> {
            roots: &'a BTreeSet<SourceRootId>,
            denials: &'a [AgentDenial],
        }
        #[derive(Serialize)]
        struct Folder<'a> {
            index_id: IndexId,
            before: Option<Effective<'a>>,
            after: Option<Effective<'a>>,
        }
        #[derive(Serialize)]
        struct Effect<'a> {
            folders: Vec<Folder<'a>>,
            defaults: &'a BTreeSet<ContextId>,
        }
        fn effective<'a>(
            snapshot: &'a AvailabilitySnapshot,
            index: &IndexId,
        ) -> Option<Effective<'a>> {
            snapshot
                .denials
                .get(index)
                .map(|(roots, denials)| Effective { roots, denials })
        }
        let value = Effect {
            folders: folders
                .iter()
                .map(|index| Folder {
                    index_id: *index,
                    before: effective(before, index),
                    after: effective(after, index),
                })
                .collect(),
            defaults,
        };
        Ok(framed_digest(
            b"airk/availability-effect/1",
            &[&serde_json::to_vec(&value)?],
        ))
    }

    /// Whether agents may read `at`. A denial covers every path whose
    /// components may name the directories of its own (`may_be_one_name`),
    /// so it holds for every spelling that a publication may carry.
    pub fn permits(&self, at: &Location) -> bool {
        self.denials.get(&at.index_id).is_some_and(|(roots, rows)| {
            roots.contains(&at.source_root_id) && !rows.iter().any(|row| withholds(&row.at, at))
        })
    }
}

/// Whether the shared denial `denied` covers `at`, in every spelling that may
/// name the same directory. The one matcher of [`AvailabilitySnapshot`], for
/// a selection or a compiled scope that carries the denials along.
pub fn withholds(denied: &Location, at: &Location) -> bool {
    denied.index_id == at.index_id
        && denied.source_root_id == at.source_root_id
        && path_withholds(&denied.path, &at.path)
}

/// [`withholds`] for two paths of the same root.
pub fn path_withholds(denied: &str, path: &str) -> bool {
    below(denied, path).is_some()
}

fn join(parent: &str, child: &str) -> String {
    match (parent.is_empty(), child.is_empty()) {
        (true, _) => child.into(),
        (_, true) => parent.into(),
        _ => format!("{parent}/{child}"),
    }
}

/// What a reviewed change does to the effective limit. The lists are cut for
/// display; `effect` binds the whole change, so a preview identity covers what
/// the lists leave out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AvailabilityImpact {
    /// Whether an agent can read any part of the folder before and after.
    pub visible_before: bool,
    pub visible_after: bool,
    /// The denied subtrees of the folder after the change.
    pub denied: Vec<AgentDenial>,
    /// Other folders whose effective limit changes with this one.
    pub folders: Vec<IndexId>,
    /// Saved window choices that start in an affected folder.
    pub defaults: Vec<ContextId>,
    /// Any list above was cut at its bound.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
    /// [`AvailabilitySnapshot::effect`] of the folder, every folder whose limit
    /// changes, and every saved window choice that starts in one of them.
    pub effect: Sha256Digest,
}

impl AvailabilityImpact {
    /// Cut the lists to their row bound, then the denials to the byte bound.
    pub fn bounded(mut self) -> Self {
        fn cut<T>(rows: &mut Vec<T>) -> bool {
            let more = rows.len() > MAX_IMPACT_ROWS;
            rows.truncate(MAX_IMPACT_ROWS);
            more
        }
        self.truncated |= cut(&mut self.denied) | cut(&mut self.folders) | cut(&mut self.defaults);
        while encoded_size(&self.denied, MAX_IMPACT_BYTES).is_err() {
            self.denied.pop();
            self.truncated = true;
        }
        self
    }
}

/// Where `inner` lies below `outer`, when each component of `outer` may name
/// the same directory as the component of `inner` at its position.
fn below(outer: &str, inner: &str) -> Option<String> {
    fn names(path: &str) -> Vec<&str> {
        path.split('/').filter(|name| !name.is_empty()).collect()
    }
    let (outer, inner) = (names(outer), names(inner));
    (outer.len() <= inner.len()
        && outer
            .iter()
            .zip(&inner)
            .all(|(outer, inner)| may_be_one_name(outer, inner)))
    .then(|| inner[outer.len()..].join("/"))
}

/// Whether two names may name one directory on some file system: they match
/// ignoring ASCII case; both have a character outside ASCII, which a file
/// system may fold or normalize; or one is ASCII and the other can become it
/// (`ascii_names`). A character that the table cannot classify makes any
/// two names possibly one. Availability compares names this way on every
/// platform; owner reads and group rules compare them exactly.
fn may_be_one_name(a: &str, b: &str) -> bool {
    if a.eq_ignore_ascii_case(b) {
        return true;
    }
    match (a.is_ascii(), b.is_ascii()) {
        (true, true) => false,
        (false, false) => true,
        (true, false) => becomes(b, a),
        (false, true) => becomes(a, b),
    }
}

/// Whether `name` can become the ASCII name `ascii`, ignoring ASCII case,
/// when each of its characters becomes one of its ASCII texts.
fn becomes(name: &str, ascii: &str) -> bool {
    if name
        .chars()
        .any(|character| !character.is_ascii() && ascii_texts(character).is_none())
    {
        return true;
    }
    let target = ascii.as_bytes();
    // Which lengths of `ascii` the characters read so far can become.
    let mut reached = vec![false; target.len() + 1];
    reached[0] = true;
    for character in name.chars() {
        let mut own = [0; 4];
        let texts: &[&str] = if character.is_ascii() {
            &[&*character.encode_utf8(&mut own)]
        } else {
            ascii_texts(character).unwrap_or_default()
        };
        let mut next = vec![false; target.len() + 1];
        for (start, _) in reached.iter().enumerate().filter(|(_, reached)| **reached) {
            for text in texts {
                let end = start + text.len();
                if target
                    .get(start..end)
                    .is_some_and(|part| part.eq_ignore_ascii_case(text.as_bytes()))
                {
                    next[end] = true;
                }
            }
        }
        if !next.contains(&true) {
            return false;
        }
        reached = next;
    }
    reached[target.len()]
}

/// The ASCII texts that `character`, outside ASCII, can become: none when it
/// is assigned and cannot, and `None` when it cannot be classified.
fn ascii_texts(character: char) -> Option<&'static [&'static str]> {
    if let Ok(found) = ascii_names::TO_ASCII.binary_search_by_key(&character, |(at, _)| *at) {
        return Some(ascii_names::TO_ASCII[found].1);
    }
    let code = u32::from(character);
    ascii_names::ASSIGNED
        .binary_search_by(|(start, end)| {
            if *end < code {
                std::cmp::Ordering::Less
            } else if *start > code {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .ok()
        .map(|_| &[][..])
}

mod ascii_names;
