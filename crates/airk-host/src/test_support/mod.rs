// SPDX-License-Identifier: Apache-2.0

//! Scratch paths for native component tests.

use std::{io, path::PathBuf};

/// Resolve the Darwin temporary parent before the test creates any children.
/// Native readers can then refuse links inside the fixture as usual.
pub fn temp_base() -> io::Result<PathBuf> {
    let base = tempfile::env::temp_dir();
    #[cfg(target_os = "macos")]
    {
        base.canonicalize()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(base)
    }
}

/// A unique scratch directory that is removed when the fixture drops.
pub fn tempdir() -> io::Result<tempfile::TempDir> {
    tempfile::tempdir_in(temp_base()?)
}
