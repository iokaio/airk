// SPDX-License-Identifier: Apache-2.0
//! What the last full scan observed in each source root: repository boundaries
//! and the files that indexing omits by format.
//!
//! Each root has one resource per kind, stored as canonical JSON in the same
//! transaction as the publication it describes. A missing resource means the
//! root was never examined. It never means an empty result. A body that does
//! not decode is an error.
//!
//! Only a publication that records a complete reconciliation writes or deletes
//! these resources. They describe the sources of that reconciliation. After the
//! roots or the source policy changed, every root counts as never examined until
//! the next complete scan, because a stored path may be excluded by now.
use super::{CurrentRead, plain_writer::PlainRead};
use airk_core::{
    index_catalog::{MAX_SOURCE_ROOTS, SourceRootId},
    omitted_files::OmittedFiles,
    repository_boundaries::SourceBoundaries,
};
use anyhow::{Context, Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;

const BOUNDARIES: &str = "repository-boundaries/";
const OMITTED: &str = "omitted-files/";

pub fn boundaries_key(root: SourceRootId) -> String {
    format!("{BOUNDARIES}{root}")
}

pub fn omitted_key(root: SourceRootId) -> String {
    format!("{OMITTED}{root}")
}

/// Either family's key, with the one spelling that a root ID has.
pub(super) fn is_key(key: &str) -> bool {
    [BOUNDARIES, OMITTED].into_iter().any(|prefix| {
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
        Some(body) => decode::<OmittedFiles>(body).map(|_| ()),
    }
    .with_context(|| format!("source examination {key} is invalid"))
}

/// One root, as a complete scan observed it.
#[derive(Clone, Copy, Debug)]
pub struct Examined<'a> {
    pub boundaries: &'a SourceBoundaries,
    pub omitted: &'a OmittedFiles,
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
    /// The stored bodies of both families, not decoded: the next complete scan
    /// replaces one that is damaged.
    pub fn stored_examinations(&self) -> Result<BTreeMap<String, Vec<u8>>> {
        let mut stored = BTreeMap::new();
        for prefix in [BOUNDARIES, OMITTED] {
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
    /// scan keeps both. A record that cannot be read vouches for nothing.
    fn examines_current_sources(&self) -> Result<bool> {
        let covered = match self.reconciliation() {
            Ok(Some(record)) => record.sources,
            Ok(None) => return Ok(true),
            Err(_) => return Ok(false),
        };
        Ok(self
            .collection_state()?
            .is_some_and(|state| state.configuration.source_identity() == covered))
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

    fn examined<T: Serialize + DeserializeOwned>(
        &self,
        prefix: &str,
    ) -> Result<BTreeMap<SourceRootId, T>> {
        if !self.examines_current_sources()? {
            return Ok(BTreeMap::new());
        }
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
