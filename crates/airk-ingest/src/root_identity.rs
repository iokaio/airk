// SPDX-License-Identifier: Apache-2.0
//! One digest over the native identities of a folder's source roots. The
//! identity itself, and its limits on each system, are in
//! `airk_process::root_identity`.
use airk_core::identity::{Sha256Digest, framed_digest};
pub use airk_process::root_identity::RootIdentity;
use anyhow::Result;
use std::path::Path;

/// One digest over a folder's roots, whatever order they are listed in.
pub fn roots_digest<'a>(roots: impl IntoIterator<Item = &'a RootIdentity>) -> Sha256Digest {
    let mut fields = roots
        .into_iter()
        .map(RootIdentity::canonical_bytes)
        .collect::<Vec<_>>();
    fields.sort_unstable();
    fields.dedup();
    framed_digest(
        b"airk/scanned-root-identities/1",
        &fields.iter().map(Vec::as_slice).collect::<Vec<_>>(),
    )
}

/// The same digest, read from the directories now.
pub fn observe_roots<'a>(roots: impl IntoIterator<Item = &'a str>) -> Result<Sha256Digest> {
    let identities = roots
        .into_iter()
        .map(|root| RootIdentity::of(Path::new(root)))
        .collect::<Result<Vec<_>>>()?;
    Ok(roots_digest(&identities))
}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_process::root_identity::CreationTime;

    #[test]
    fn the_digest_covers_every_root_once_in_any_order() {
        let root = |path: &str, file| RootIdentity {
            path: path.into(),
            volume: 1,
            file,
            created: CreationTime::Known { unix_ns: 3 },
        };
        let (first, second) = (root("/work/a", 2), root("/work/b", 2));
        assert_eq!(
            roots_digest([&first, &second]),
            roots_digest([&second, &first, &second])
        );
        assert_ne!(roots_digest([&first]), roots_digest([&first, &second]));
        assert_ne!(
            roots_digest([&first]),
            roots_digest([&root("/work/a", 9)]),
            "another directory at the same path"
        );
    }
}
