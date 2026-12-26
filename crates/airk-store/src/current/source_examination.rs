// SPDX-License-Identifier: Apache-2.0
//! What the last full scan observed in each source root: repository boundaries,
//! files that indexing omits by format, files that another program held in use,
//! skipped links, and generated files.
//!
//! Each root has one resource per kind, stored as canonical JSON in the same
//! transaction as the publication it describes. For `repository-boundaries/`
//! and `omitted-files/`, a missing resource means the root was never examined
//! (never an empty result). For the other kinds, a missing resource means that
//! there is nothing to report, also from a scan before that kind existed. A body
//! that does not decode is an error.
//!
//! Only a publication that records a complete reconciliation writes or deletes
//! these resources. They describe the sources of that reconciliation. After the
//! roots or the source policy changed, every root counts as never examined until
//! the next complete scan, because a stored path may be excluded by now.
use super::{CurrentRead, plain_writer::PlainRead};
use airk_core::{
    generated_files::JudgedFiles,
    in_use_files::InUseFiles,
    index_catalog::{MAX_SOURCE_ROOTS, SourceRootId},
    omitted_files::OmittedFiles,
    repository_boundaries::SourceBoundaries,
    skipped_links::SkippedLinks,
};
use anyhow::{Context, Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;

const BOUNDARIES: &str = "repository-boundaries/";
const OMITTED: &str = "omitted-files/";
const IN_USE: &str = "in-use-files/";
const SKIPPED_LINKS: &str = "skipped-links/";
const GENERATED: &str = "generated-files/";
const FAMILIES: [&str; 5] = [BOUNDARIES, OMITTED, IN_USE, SKIPPED_LINKS, GENERATED];

pub fn boundaries_key(root: SourceRootId) -> String {
    format!("{BOUNDARIES}{root}")
}

pub fn omitted_key(root: SourceRootId) -> String {
    format!("{OMITTED}{root}")
}

pub fn in_use_key(root: SourceRootId) -> String {
    format!("{IN_USE}{root}")
}

pub fn skipped_links_key(root: SourceRootId) -> String {
    format!("{SKIPPED_LINKS}{root}")
}

pub fn generated_files_key(root: SourceRootId) -> String {
    format!("{GENERATED}{root}")
}

/// Any family's key, with the one spelling that a root ID has.
pub(super) fn is_key(key: &str) -> bool {
    FAMILIES.into_iter().any(|prefix| {
        key.strip_prefix(prefix).is_some_and(|id| {
            id.parse::<SourceRootId>()
                .is_ok_and(|root| root.to_string() == id)
        })
    })
}

/// Refuse a body that its own family could not read back. A deletion has none.
pub(super) fn validate(key: &str, body: Option<&[u8]>) -> Result<()> {
    ensure!(is_key(key), "invalid source examination key");
    match body {
        None => Ok(()),
        Some(body) if key.starts_with(BOUNDARIES) => decode::<SourceBoundaries>(body).map(|_| ()),
        Some(body) if key.starts_with(IN_USE) => decode::<InUseFiles>(body).map(|_| ()),
        Some(body) if key.starts_with(SKIPPED_LINKS) => decode::<SkippedLinks>(body).map(|_| ()),
        Some(body) if key.starts_with(GENERATED) => decode::<JudgedFiles>(body).map(|_| ()),
        Some(body) => decode::<OmittedFiles>(body).map(|_| ()),
    }
    .with_context(|| format!("source examination {key} is invalid"))
}

/// One root, as a complete scan observed it.
#[derive(Clone, Copy, Debug)]
pub struct Examined<'a> {
    pub boundaries: &'a SourceBoundaries,
    pub omitted: &'a OmittedFiles,
    pub in_use: Option<&'a InUseFiles>,
    pub skipped_links: Option<&'a SkippedLinks>,
    pub generated_files: Option<&'a JudgedFiles>,
}

/// What a publication has to write (a body) or delete (no body), so that
/// `stored` then holds exactly the `examined` roots. Nothing if it already does.
pub fn changes(
    stored: &BTreeMap<String, Vec<u8>>,
    examined: &BTreeMap<SourceRootId, Examined<'_>>,
) -> Result<BTreeMap<String, Option<Vec<u8>>>> {
    ensure!(
        examined.len() <= MAX_SOURCE_ROOTS,
        "too many examined source roots"
    );
    let mut wanted = BTreeMap::new();
    for (root, value) in examined {
        wanted.insert(boundaries_key(*root), encode_boundaries(value.boundaries)?);
        wanted.insert(omitted_key(*root), encode_omitted(value.omitted)?);
        if let Some(in_use) = value.in_use.filter(|in_use| !in_use.is_empty()) {
            wanted.insert(in_use_key(*root), encode_in_use(in_use)?);
        }
        if let Some(skipped) = value.skipped_links.filter(|skipped| !skipped.is_empty()) {
            wanted.insert(skipped_links_key(*root), encode_skipped_links(skipped)?);
        }
        if let Some(judged) = value.generated_files {
            wanted.insert(generated_files_key(*root), encode_generated_files(judged)?);
        }
    }
    let gone = stored
        .keys()
        .filter(|key| !wanted.contains_key(*key))
        .map(|key| (key.clone(), None))
        .collect::<Vec<_>>();
    Ok(wanted
        .into_iter()
        .filter(|(key, body)| stored.get(key) != Some(body))
        .map(|(key, body)| (key, Some(body)))
        .chain(gone)
        .collect())
}

impl PlainRead {
    /// The stored bodies of all examination families, not decoded: the next
    /// complete scan replaces one that is damaged.
    pub fn stored_examinations(&self) -> Result<BTreeMap<String, Vec<u8>>> {
        let mut stored = BTreeMap::new();
        for prefix in FAMILIES {
            stored.extend(self.reader().resources_below(prefix, MAX_SOURCE_ROOTS)?);
        }
        Ok(stored)
    }
}

pub fn encode_boundaries(value: &SourceBoundaries) -> Result<Vec<u8>> {
    encode(value)
}

pub fn encode_omitted(value: &OmittedFiles) -> Result<Vec<u8>> {
    encode(value)
}

pub fn encode_in_use(value: &InUseFiles) -> Result<Vec<u8>> {
    encode(value)
}

pub fn encode_skipped_links(value: &SkippedLinks) -> Result<Vec<u8>> {
    encode(value)
}

pub fn encode_generated_files(value: &JudgedFiles) -> Result<Vec<u8>> {
    encode(value)
}

/// A value outside its own stated form is refused here, before it is stored.
fn encode<T: Serialize + DeserializeOwned>(value: &T) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(value)?;
    decode::<T>(&bytes)?;
    Ok(bytes)
}

fn decode<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    let value: T = serde_json::from_slice(bytes)?;
    ensure!(
        serde_json::to_vec(&value)? == bytes,
        "noncanonical source examination"
    );
    Ok(value)
}

impl CurrentRead {
    /// Whether the stored examinations describe the sources of this publication.
    /// The check that wrote them names its sources, and a publication without a
    /// scan keeps both. A record that cannot be read vouches for nothing, and
    /// gives `None`.
    fn examinations_match(&self) -> Result<Option<bool>> {
        let covered = match self.reconciliation() {
            Ok(Some(record)) => record.sources,
            Ok(None) => return Ok(Some(true)),
            Err(_) => return Ok(None),
        };
        Ok(self
            .collection_state()?
            .map(|state| state.configuration.source_identity() == covered))
    }
    fn examines_current_sources(&self) -> Result<bool> {
        Ok(self.examinations_match()? == Some(true))
    }

    /// Whether the last complete scan ran with other sources or exclusions than
    /// this publication has. [`Self::in_use_files_in`] and
    /// [`Self::skipped_links_in`] then return what that scan found. A caller
    /// checks each path against the present exclusions and states no number.
    pub fn examinations_are_older(&self) -> Result<bool> {
        Ok(self.examinations_match()? == Some(false))
    }

    /// Repository boundaries of every examined source root, from the
    /// publication this reader pins.
    pub fn source_boundaries(&self) -> Result<BTreeMap<SourceRootId, SourceBoundaries>> {
        self.examined(BOUNDARIES)
    }

    /// Files omitted by format in every examined source root, from the
    /// publication this reader pins.
    pub fn omitted_files(&self) -> Result<BTreeMap<SourceRootId, OmittedFiles>> {
        self.examined(OMITTED)
    }

    /// [`Self::omitted_files`] of one root, without opening those of the others.
    pub fn omitted_files_in(&self, root: SourceRootId) -> Result<Option<OmittedFiles>> {
        if !self.examines_current_sources()? {
            return Ok(None);
        }
        let key = omitted_key(root);
        self.with_index(|index| index.resource(&key))?
            .map(|body| {
                decode(&body).with_context(|| format!("stored source examination {key} is invalid"))
            })
            .transpose()
    }

    /// Files held in use during the last complete scan, across all roots.
    /// Returns empty when `Reconciliation.in_use_files == 0` (including after a
    /// 1.10.2 scan that did not know to delete `in-use-files/`).
    pub fn in_use_files(&self) -> Result<BTreeMap<SourceRootId, InUseFiles>> {
        if !self.reconciliation_has_in_use()? {
            return Ok(BTreeMap::new());
        }
        self.examined(IN_USE)
    }

    /// [`Self::in_use_files`] of one root, without opening those of the others,
    /// also if [`Self::examinations_are_older`].
    pub fn in_use_files_in(&self, root: SourceRootId) -> Result<Option<InUseFiles>> {
        if !self.reconciliation_has_in_use()? || self.examinations_match()?.is_none() {
            return Ok(None);
        }
        let key = in_use_key(root);
        self.with_index(|index| index.resource(&key))?
            .map(|body| {
                decode(&body).with_context(|| format!("stored source examination {key} is invalid"))
            })
            .transpose()
    }

    /// Symbolic links and Windows junctions skipped during the last complete
    /// scan, across all roots. Absent roots had none.
    pub fn skipped_links(&self) -> Result<BTreeMap<SourceRootId, SkippedLinks>> {
        self.examined(SKIPPED_LINKS)
    }

    /// [`Self::skipped_links`] of one root, without opening those of the others,
    /// also if [`Self::examinations_are_older`].
    pub fn skipped_links_in(&self, root: SourceRootId) -> Result<Option<SkippedLinks>> {
        if self.examinations_match()?.is_none() {
            return Ok(None);
        }
        let key = skipped_links_key(root);
        self.with_index(|index| index.resource(&key))?
            .map(|body| {
                decode(&body).with_context(|| format!("stored source examination {key} is invalid"))
            })
            .transpose()
    }

    /// What the last complete scan left out as generated files, or suggested to
    /// leave out, across all roots. It holds what that scan found, also if
    /// [`Self::examinations_are_older`]: its `left_out_by` says which setting it
    /// belongs to. A root without an entry had nothing to report, or was last
    /// scanned by a version without the rule.
    pub fn generated_files(&self) -> Result<BTreeMap<SourceRootId, JudgedFiles>> {
        if self.examinations_match()?.is_none() {
            return Ok(BTreeMap::new());
        }
        self.family(GENERATED)
    }

    /// Whether the indexed file at `path` has a stored file-check stamp.
    pub fn has_file_stat(&self, path: &str) -> Result<bool> {
        self.with_index(|index| index.has_file_stat(path))
    }

    fn reconciliation_has_in_use(&self) -> Result<bool> {
        Ok(match self.reconciliation() {
            Ok(Some(record)) => record.in_use_files > 0,
            _ => false,
        })
    }

    fn examined<T: Serialize + DeserializeOwned>(
        &self,
        prefix: &str,
    ) -> Result<BTreeMap<SourceRootId, T>> {
        if !self.examines_current_sources()? {
            return Ok(BTreeMap::new());
        }
        self.family(prefix)
    }

    fn family<T: Serialize + DeserializeOwned>(
        &self,
        prefix: &str,
    ) -> Result<BTreeMap<SourceRootId, T>> {
        self.with_index(|index| index.resources_below(prefix, MAX_SOURCE_ROOTS))?
            .into_iter()
            .map(|(key, body)| {
                let root = key
                    .strip_prefix(prefix)
                    .context("unexpected source examination key")?
                    .parse::<SourceRootId>()?;
                let value = decode(&body)
                    .with_context(|| format!("stored source examination {key} is invalid"))?;
                Ok((root, value))
            })
            .collect()
    }
}
