// SPDX-License-Identifier: Apache-2.0
//! The effective scope of one read and its digest. The service derives a scope
//! from current authority. A decoded value grants nothing.
use crate::{
    group_rules::contains,
    identity::{RevisionToken, Sha256Digest, framed_digest},
    index_catalog::{CatalogRevision, IndexId, QueryProjectId, label},
    location_selection::{Location, LocationArm, LocationMode},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use std::collections::BTreeMap;

/// What a caller may name as the base of a read. The tree and the evidence
/// request share it. It never holds a resolved identity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EvidenceBase {
    /// One folder or group, by ID, name, `folder:<name>` or `group:<name>`.
    Named {
        #[serde(deserialize_with = "base_name")]
        name: String,
    },
    /// An absolute path: its stored default, then the only folder covering it.
    Workspace {
        #[serde(deserialize_with = "absolute")]
        path: String,
    },
}

fn base_name<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let name = String::deserialize(deserializer)?;
    let bare = name
        .strip_prefix("folder:")
        .or_else(|| name.strip_prefix("group:"))
        .unwrap_or(&name);
    label(bare).map_err(D::Error::custom)?;
    Ok(name)
}

fn absolute<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let path = String::deserialize(deserializer)?;
    let drive = matches!(path.as_bytes(), [letter, b':', b'\\' | b'/', ..]
        if letter.is_ascii_alphabetic());
    if path.len() > 32_768
        || path.contains('\0')
        || !(drive || path.starts_with('/') || path.starts_with(r"\\"))
    {
        return Err(D::Error::custom("a workspace is an absolute path"));
    }
    Ok(path)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadAudience {
    Owner,
    Agent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupRevision {
    pub group_id: QueryProjectId,
    pub revision: CatalogRevision,
}

/// The identity a base resolved to. The service derives it. It is a separate
/// type from [`EvidenceBase`], so a caller can never supply one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ResolvedBase {
    Folder {
        index_id: IndexId,
    },
    Group {
        group_id: QueryProjectId,
        revision: CatalogRevision,
    },
    Selection {
        folders: Vec<IndexId>,
        groups: Vec<GroupRevision>,
    },
}

/// The files below `at` and, when `repository` is present, only those whose
/// nearest detected repository is exactly that directory.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectiveArm {
    pub at: Location,
    #[serde(deserialize_with = "Option::deserialize")]
    pub repository: Option<Location>,
}

impl From<&LocationArm> for EffectiveArm {
    fn from(arm: &LocationArm) -> Self {
        Self {
            at: arm.at.clone(),
            repository: (arm.mode == LocationMode::Repository).then(|| arm.at.clone()),
        }
    }
}

impl EffectiveArm {
    /// The deeper position and the repository that either arm names. Nothing
    /// when neither position contains the other in the same folder and root, or
    /// when the arms name two different repositories.
    pub fn intersect(&self, other: &Self) -> Option<Self> {
        let at = if contains(&self.at, &other.at) {
            &other.at
        } else if contains(&other.at, &self.at) {
            &self.at
        } else {
            return None;
        };
        let repository = match (&self.repository, &other.repository) {
            (Some(one), Some(two)) if one != two => return None,
            (one, two) => one.as_ref().or(two.as_ref()),
        };
        Some(Self {
            at: at.clone(),
            repository: repository.cloned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectiveMember {
    pub index_id: IndexId,
    pub source_revision: CatalogRevision,
    pub policy_epoch: u64,
    #[serde(deserialize_with = "Option::deserialize")]
    pub policy_digest: Option<Sha256Digest>,
    pub include: Vec<EffectiveArm>,
    /// The exclusions the caller requested. The group and availability
    /// revisions bind saved and shared exclusions instead.
    pub exclude: Vec<Location>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectiveScope {
    pub audience: ReadAudience,
    pub base: ResolvedBase,
    /// The service-wide availability fence for an agent. Null for the owner.
    #[serde(deserialize_with = "Option::deserialize")]
    pub availability_revision: Option<u64>,
    pub members: Vec<EffectiveMember>,
}

impl EffectiveScope {
    /// Put every list into the order that the digest fixes. Refuse a scope that
    /// repeats a value or names a position in another folder.
    pub fn canonical(mut self) -> Result<Self> {
        ensure!(
            (self.audience == ReadAudience::Agent) == self.availability_revision.is_some(),
            "only an agent scope carries the availability fence"
        );
        if let ResolvedBase::Selection { folders, groups } = &mut self.base {
            ordered(folders)?;
            ordered(groups)?;
            ensure!(
                groups
                    .windows(2)
                    .all(|pair| pair[0].group_id != pair[1].group_id),
                "a selection names each group once"
            );
        }
        self.members.sort_by_key(|member| member.index_id);
        ensure!(
            !self.members.is_empty()
                && self
                    .members
                    .windows(2)
                    .all(|pair| pair[0].index_id != pair[1].index_id),
            "an effective scope names each member once"
        );
        if let ResolvedBase::Folder { index_id } = &self.base {
            ensure!(
                matches!(self.members.as_slice(), [member] if member.index_id == *index_id),
                "a folder scope has exactly that folder as its member"
            );
        }
        for member in &mut self.members {
            ordered(&mut member.include)?;
            ordered(&mut member.exclude)?;
            let own = |at: &Location| at.index_id == member.index_id;
            ensure!(
                !member.include.is_empty()
                    && member.include.iter().all(|arm| {
                        own(&arm.at)
                            && arm
                                .repository
                                .as_ref()
                                .is_none_or(|repository| contains(repository, &arm.at))
                    })
                    && member.exclude.iter().all(own),
                "an effective member names its own locations"
            );
        }
        Ok(self)
    }

    /// `airk/read-scope/1` over the JSON of the canonical scope.
    pub fn digest(&self) -> Result<Sha256Digest> {
        ensure!(
            self.clone().canonical()? == *self,
            "an effective scope is digested in canonical order"
        );
        Ok(framed_digest(
            b"airk/read-scope/1",
            &[&serde_json::to_vec(self)?],
        ))
    }
}

fn ordered<T: Ord>(values: &mut [T]) -> Result<()> {
    values.sort();
    ensure!(
        values.windows(2).all(|pair| pair[0] != pair[1]),
        "an effective scope repeats a value"
    );
    Ok(())
}

/// The publications of a whole read, in folder order: those its members were
/// `read` at, and those that only `proved` its selection, such as a folder
/// that had to say whether it publishes a typed path. A page token binds them
/// all and the delivery holds them all. Nothing when one folder answered from
/// two publications.
pub fn read_publications(
    proved: &[MemberPublication],
    read: Vec<MemberPublication>,
) -> Option<Vec<MemberPublication>> {
    let mut all: BTreeMap<IndexId, Option<RevisionToken>> = read
        .into_iter()
        .map(|one| (one.index_id, one.revision))
        .collect();
    for MemberPublication { index_id, revision } in proved {
        match all.get(index_id) {
            Some(Some(read)) if Some(*read) != *revision => return None,
            // The folder answered the proof and not the read; the selection
            // still rests on what it published then.
            _ => {
                all.insert(*index_id, *revision);
            }
        }
    }
    Some(
        all.into_iter()
            .map(|(index_id, revision)| MemberPublication { index_id, revision })
            .collect(),
    )
}

/// The publication one member was read at, or null when it was unreadable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MemberPublication {
    pub index_id: IndexId,
    #[serde(deserialize_with = "Option::deserialize")]
    pub revision: Option<RevisionToken>,
}
