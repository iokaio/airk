// SPDX-License-Identifier: Apache-2.0
//! `generated-files.json` of an index, beside `roots.json`. Setup writes it for
//! a new index. An index without it gets only suggestions (Decision 201).
use airk_core::generated_files::GeneratedFilesDefault;
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::{ErrorKind, Read},
    path::Path,
};

/// The setting saved in `directory`. A file that is there but cannot be used is
/// an error and never counts as a missing one.
pub fn load(directory: &Path) -> Result<Option<GeneratedFilesDefault>> {
    let path = directory.join(GeneratedFilesDefault::FILE);
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).context("read the setting for generated files"),
    };
    ensure!(
        metadata.is_file() && !metadata.file_type().is_symlink(),
        "refusing linked or non-file setting for generated files"
    );
    let mut bytes = Vec::new();
    fs::File::open(&path)?
        .take(GeneratedFilesDefault::MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= GeneratedFilesDefault::MAX_BYTES,
        "the setting for generated files is too long"
    );
    GeneratedFilesDefault::read(&bytes).map(Some)
}

#[cfg(test)]
mod tests;
