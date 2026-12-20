// SPDX-License-Identifier: Apache-2.0
//! What the last full scan observed in each source root: repository boundaries
//! and the files that indexing omits by format.
//!
//! Each root has one resource per kind, stored as canonical JSON in the same
//! transaction as the publication it describes. A missing resource means the
//! root was never examined. It never means an empty result. A body that does
//! not decode is an error.
use super::CurrentRead;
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

    fn examined<T: Serialize + DeserializeOwned>(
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
