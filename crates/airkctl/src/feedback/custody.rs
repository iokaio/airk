// SPDX-License-Identifier: Apache-2.0
//! Per-user feedback dispatch receipts. The submit lock serializes publication.

use airk_ipc::{endpoint, private_record};
use airk_process::directory::OpenedDirectory;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, ffi::OsStr, io, path::Path};

const ROOT: &str = ".airk-feedback-custody";
const FILE: &str = "dispatches.json";
const SCHEMA: &str = "airk-feedback-custody/1";
const MAX_ENTRIES: usize = 256;
const MAX_BYTES: usize = 32 * 1024;
pub(super) const TTL_SECONDS: u64 = 7 * 24 * 60 * 60;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    schema: String,
    dispatches: BTreeMap<String, u64>,
}

pub(super) struct Custody {
    home: OpenedDirectory,
    root: Option<OpenedDirectory>,
    record: Record,
}

impl Custody {
    pub fn open(home: &Path) -> Result<Self> {
        let home = OpenedDirectory::open(home)?;
        endpoint::require_protected_parent_handle(home.as_file())?;
        let root = match home.open_child(OsStr::new(ROOT)) {
            Ok(root) => Some(root),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        let saved = match &root {
            Some(root) => private_record::read_private_at(root, FILE, MAX_BYTES)?,
            None => None,
        };
        let record = match saved {
            Some(bytes) => serde_json::from_slice::<Record>(&bytes)?,
            None => Record {
                schema: SCHEMA.into(),
                dispatches: BTreeMap::new(),
            },
        };
        ensure!(
            record.schema == SCHEMA
                && record.dispatches.len() <= MAX_ENTRIES
                && record.dispatches.keys().all(|digest| digest.len() == 64
                    && digest
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))),
            "invalid feedback custody record"
        );
        Ok(Self { home, root, record })
    }

    pub fn pending(&self, digest: &str, now: u64) -> bool {
        self.record
            .dispatches
            .get(digest)
            .is_some_and(|then| live(*then, now))
    }

    /// Record the handoff before starting gh issue create. Keep both posted
    /// and uncertain attempts because the caller may miss a successful receipt.
    pub fn dispatch(&mut self, digest: String, now: u64) -> Result<()> {
        self.record.dispatches.retain(|_, then| live(*then, now));
        ensure!(
            self.record.dispatches.len() < MAX_ENTRIES
                || self.record.dispatches.contains_key(&digest),
            "feedback custody is at capacity"
        );
        self.record.dispatches.insert(digest, now);
        if self.root.is_none() {
            self.root = Some(endpoint::create_root_at(&self.home, OsStr::new(ROOT))?);
        }
        let bytes = serde_json::to_vec(&self.record)?;
        private_record::write_private_at(
            self.root.as_ref().expect("private feedback directory"),
            FILE,
            &bytes,
            MAX_BYTES,
            true,
        )
    }
}

fn live(then: u64, now: u64) -> bool {
    // A backwards clock cannot authorize an earlier duplicate.
    now.saturating_sub(then) < TTL_SECONDS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feedback_custody_full_record_preserves_every_live_digest() {
        let home = airk_ipc::test_support::PrivateTempDir::new().unwrap();
        let mut custody = Custody::open(home.path()).unwrap();
        let now = 1_000_000;
        for value in 0..256 {
            custody
                .record
                .dispatches
                .insert(format!("{value:064x}"), now);
        }
        let existing = "0".repeat(64);
        let new = format!("{:064x}", 256);
        custody.dispatch(existing.clone(), now).unwrap();
        assert!(custody.dispatch(new.clone(), now + 1).is_err());
        let reopened = Custody::open(home.path()).unwrap();
        assert_eq!(reopened.record.dispatches.len(), 256);
        assert!(reopened.pending(&existing, now + 1));
        assert!(!reopened.pending(&new, now + 1));
    }

    #[test]
    fn feedback_custody_expires_at_seven_days_and_keeps_a_private_record() {
        let home = airk_ipc::test_support::PrivateTempDir::new().unwrap();
        let first = "ab".repeat(32);
        let second = "cd".repeat(32);
        let now = 1_000_000;
        assert!(!Custody::open(home.path()).unwrap().pending(&first, now));
        assert!(!home.path().join(ROOT).exists());
        Custody::open(home.path())
            .unwrap()
            .dispatch(first.clone(), now)
            .unwrap();
        let root = OpenedDirectory::open(&home.path().join(ROOT)).unwrap();
        endpoint::require_private_directory_handle(root.as_file()).unwrap();
        let file = root.open_file(OsStr::new(FILE)).unwrap();
        endpoint::require_private_metadata_handle(&file).unwrap();
        let saved = Custody::open(home.path()).unwrap();
        assert!(saved.pending(&first, now - 1));
        let expires = now + 7 * 24 * 60 * 60;
        assert!(saved.pending(&first, expires - 1));
        assert!(!saved.pending(&first, expires));
        let mut replacement = Custody::open(home.path()).unwrap();
        drop(file);
        drop(root);
        replacement.dispatch(second.clone(), expires).unwrap();
        let replacement = Custody::open(home.path()).unwrap();
        assert!(!replacement.record.dispatches.contains_key(&first));
        assert!(replacement.pending(&second, expires));
    }
}
