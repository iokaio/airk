// SPDX-License-Identifier: Apache-2.0
//! File custody shared by the two native case-witness peers.
use airk_core::{identity::Sha256Digest, workbench_records::WorkbenchId};
use airk_process::directory::{OpenedDirectory, identity};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

pub const RECORDS: &str = "workbench-records";
pub const OUTPUTS: &str = "case-outputs";
pub const STAGING: &str = "output.part";
pub const DOCUMENT: &str = "output.docx";

pub struct PinnedInput {
    _parent: OpenedDirectory,
    file: File,
}

impl PinnedInput {
    pub fn open(path: &Path, executable: bool) -> Result<Self> {
        let parent = OpenedDirectory::open(path.parent().context("case input parent missing")?)?;
        let name = path.file_name().context("case input name missing")?;
        let file = if executable {
            parent.open_executable(name)?
        } else {
            parent.open_regular_file(name)?
        };
        Ok(Self {
            _parent: parent,
            file,
        })
    }

    pub fn object_identity(&self) -> Result<airk_process::directory::ObjectIdentity> {
        Ok(identity(&self.file)?)
    }

    pub fn same_file(&self, other: &Self) -> Result<bool> {
        Ok(identity(&self.file)? == identity(&other.file)?)
    }

    pub fn sha256(&self, limit: u64) -> Result<Sha256Digest> {
        digest(&self.file, limit)
    }

    pub fn bytes(&self, limit: u64) -> Result<Vec<u8>> {
        bounded_bytes(&self.file, limit)
    }
}

pub fn digest(mut file: &File, limit: u64) -> Result<Sha256Digest> {
    file.seek(SeekFrom::Start(0))?;
    let mut hasher = Sha256::new();
    let bytes = std::io::copy(&mut file.take(limit + 1), &mut hasher)?;
    ensure!(bytes <= limit, "case file exceeds its byte limit");
    Ok(Sha256Digest::from_bytes(hasher.finalize().into()))
}

pub fn bounded_bytes(mut file: &File, limit: u64) -> Result<Vec<u8>> {
    file.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= limit,
        "case file exceeds its byte limit"
    );
    Ok(bytes)
}

pub fn open_run_dir(control: &Path, run: WorkbenchId) -> Result<OpenedDirectory> {
    let mut directory = OpenedDirectory::open(control)?;
    crate::endpoint::require_protected_parent_handle(directory.as_file())?;
    for name in [RECORDS, OUTPUTS, &run.to_string()] {
        directory = directory.open_child(OsStr::new(name))?;
        crate::endpoint::require_private_directory_handle(directory.as_file())?;
    }
    Ok(directory)
}
