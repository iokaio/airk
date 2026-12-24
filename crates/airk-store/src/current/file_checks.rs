// SPDX-License-Identifier: Apache-2.0
//! What a scan records about its files beside the evidence: the values that
//! let an automatic check leave an unchanged file unopened, the files that
//! indexing refused, the record that binds both to the inputs they were taken
//! under, and the extractor that produced every stored file. See the index
//! contract, "File checks".
use crate::index::{FileStat, IndexReader, Refusal};
use airk_core::identity::Sha256Digest;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Meta key of [`FileChecks`] in `index.sqlite3`.
pub const FILE_CHECKS_KEY: &str = "file_checks";
pub const FILE_CHECKS_VERSION: u32 = 1;
pub const MAX_FILE_CHECKS_BYTES: usize = 512;
/// Meta key of the extractor version that produced every stored file. Only a
/// scan that started from files of that version, or a complete scan, writes
/// it, so an interrupted scan under a new extractor leaves the old one named.
pub const PRODUCER_KEY: &str = "producer";
const MAX_PRODUCER_BYTES: usize = 256;

/// The record of the last complete scan's file checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileChecks {
    pub version: u32,
    /// Every input of a file's entry other than its own bytes, under which the
    /// stored values and refusals were taken. A check whose inputs differ
    /// opens every file.
    pub inputs: Sha256Digest,
    /// When the last complete scan that opened every eligible file started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_read_unix_ms: Option<u64>,
    /// When an automatic check found a missed daily full read, which it then
    /// makes up after a delay. Absent while none is missed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_unix_ms: Option<u64>,
    /// When the last complete check started. A later check that starts
    /// earlier saw the clock go back and trusts no stored value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_unix_ms: Option<u64>,
}

impl FileChecks {
    pub fn encode(&self) -> Result<Vec<u8>> {
        ensure!(
            self.version == FILE_CHECKS_VERSION,
            "unsupported file check record"
        );
        let bytes = serde_json::to_vec(self)?;
        ensure!(
            bytes.len() <= MAX_FILE_CHECKS_BYTES,
            "file check record exceeds its bound"
        );
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() <= MAX_FILE_CHECKS_BYTES,
            "file check record exceeds its bound"
        );
        let value: Self = serde_json::from_slice(bytes)?;
        ensure!(value.encode()? == bytes, "noncanonical file check record");
        Ok(value)
    }
}

/// What a batch of a scan writes about its files. The default writes
/// nothing.
#[derive(Clone, Debug, Default)]
pub struct ObservedFiles {
    /// Replaces the stored record. Only a complete scan sets it.
    pub checks: Option<FileChecks>,
    /// The values of the files the scan opened; `None` clears them. A row
    /// whose values are already stored is not written again.
    pub stats: Vec<(String, Option<FileStat>)>,
    /// Refusals to remember (`Some`) or forget (`None`), by sorted path: only
    /// those that differ from the stored ones. Only a complete scan sets them.
    pub refusals: Vec<(String, Option<Refusal>)>,
    /// Names [`airk_core::EXTRACTOR_VERSION`] as the producer of every stored
    /// file after this batch.
    pub produced: bool,
}

impl ObservedFiles {
    pub(crate) fn meta(&self) -> Result<Vec<(String, Vec<u8>)>> {
        let mut meta = Vec::new();
        if let Some(checks) = &self.checks {
            meta.push((FILE_CHECKS_KEY.to_owned(), checks.encode()?));
        }
        if self.produced {
            meta.push((
                PRODUCER_KEY.to_owned(),
                airk_core::EXTRACTOR_VERSION.as_bytes().to_vec(),
            ));
        }
        Ok(meta)
    }

    /// The bytes that writing this may add, charged to the index size cap and
    /// the free-space check like every other row of the batch.
    pub fn growth(&self) -> Result<u64> {
        let stats = self.stats.iter().map(|(path, stat)| {
            path.len() as u64 + stat.as_ref().map_or(0, FileStat::stored_bytes)
        });
        let refusals = self.refusals.iter().map(|(path, refusal)| {
            refusal
                .as_ref()
                .map_or(path.len() as u64, |refusal| refusal.stored_bytes(path))
        });
        let meta = self
            .meta()?
            .into_iter()
            .map(|(key, value)| (key.len() + value.len()) as u64);
        Ok(stats
            .chain(refusals)
            .chain(meta)
            .fold(0u64, u64::saturating_add))
    }
}

/// The stored record, values and refusals that an automatic check compares.
#[derive(Clone, Debug, Default)]
pub struct StoredFiles {
    pub checks: Option<FileChecks>,
    pub stats: BTreeMap<String, FileStat>,
    pub refusals: BTreeMap<String, Refusal>,
}

pub(crate) fn stored_checks(index: &IndexReader) -> Result<Option<FileChecks>> {
    index
        .bounded_meta(FILE_CHECKS_KEY, MAX_FILE_CHECKS_BYTES)?
        .as_deref()
        .map(FileChecks::decode)
        .transpose()
}

/// Whether every stored file was produced by this build's extractor.
pub(crate) fn produced_here(index: &IndexReader) -> Result<bool> {
    Ok(index
        .bounded_meta(PRODUCER_KEY, MAX_PRODUCER_BYTES)?
        .is_some_and(|producer| producer == airk_core::EXTRACTOR_VERSION.as_bytes()))
}

pub(crate) fn stored_files(index: &IndexReader) -> Result<StoredFiles> {
    Ok(StoredFiles {
        checks: stored_checks(index)?,
        stats: index.file_stats()?,
        refusals: index.refusals()?,
    })
}

#[cfg(test)]
mod tests;
