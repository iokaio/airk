// SPDX-License-Identifier: Apache-2.0
//! A small real index for the tests of one member's work.
use crate::Kernel;
use airk_core::{
    evidence_read::{EvidenceMember, MemberOperation},
    identity::{Incarnation, Sha256Digest},
    index_catalog::{IndexId, PathScope, SourceRootId},
    location_selection::Location,
    location_tree::TreeRoot,
    scoped_reads::{CompiledPathAtom, CompiledReadScope, MemberSelection, ReadArm},
};
use anyhow::Result;

pub(super) struct Indexed {
    root: tempfile::TempDir,
    _data: tempfile::TempDir,
    pub(super) kernel: Kernel,
}

impl Indexed {
    /// Change a saved file and leave the index as it is.
    pub(super) fn write(&self, path: &str, text: &str) -> Result<()> {
        Ok(std::fs::write(self.root.path().join(path), text)?)
    }

    pub(super) fn remove(&self, path: &str) -> Result<()> {
        Ok(std::fs::remove_file(self.root.path().join(path))?)
    }

    /// The bytes that retaining `path` reserves.
    pub(super) fn stored(&self, path: &str) -> Result<u64> {
        let artifact = self.kernel.current_reader()?.artifact(path)?;
        let retained = artifact.and_then(|artifact| artifact.retained);
        Ok(retained.expect("a retained extraction").object_bytes as u64)
    }
}

pub(super) fn indexed(files: &[(&str, &str)]) -> Result<Indexed> {
    let (root, data) = (tempfile::tempdir()?, tempfile::tempdir()?);
    for (path, text) in files {
        let file = root.path().join(path);
        std::fs::create_dir_all(file.parent().expect("a parent"))?;
        std::fs::write(file, text)?;
    }
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    Ok(Indexed {
        root,
        _data: data,
        kernel,
    })
}

pub(super) fn member() -> EvidenceMember {
    let index_id = IndexId::from_identity(Incarnation::from_bytes([2; 16]));
    let source_root_id = SourceRootId::from_identity(Incarnation::from_bytes([3; 16]));
    let root = Location {
        index_id,
        source_root_id,
        path: String::new(),
    };
    EvidenceMember {
        audience: airk_core::read_scope::ReadAudience::Owner,
        index_id,
        roots: vec![TreeRoot {
            source_root_id,
            aliases: Vec::new(),
        }],
        selection: MemberSelection {
            index_id,
            arms: vec![ReadArm::below(root)],
            exclude: Vec::new(),
            withheld: Vec::new(),
        },
        included: Vec::new(),
        excluded: Vec::new(),
        repositories: Vec::new(),
        refresh: None,
        operation: MemberOperation::Locate {
            at: Vec::new(),
            files: false,
        },
    }
}

/// The whole root without what a shared rule withholds.
pub(super) fn without(withheld: &[&str]) -> CompiledReadScope {
    CompiledReadScope {
        fingerprint: Sha256Digest::from_bytes([8; 32]),
        atoms: vec![CompiledPathAtom {
            kind: PathScope::Subtree,
            path: String::new(),
            stops: Vec::new(),
        }],
        source_atoms: Vec::new(),
        external_aliases: Vec::new(),
        exclude: Vec::new(),
        source_exclude: Vec::new(),
        withheld: withheld.iter().map(|path| (*path).to_owned()).collect(),
        source_withheld: Vec::new(),
    }
}
