// SPDX-License-Identifier: Apache-2.0
//! Files in one source root that another program held during the last scan.
//!
//! Unlike [`crate::omitted_files::OmittedFiles`], a missing `in-use-files/`
//! resource means no file was held in that root (it is only written when
//! `total() > 0` and deleted once every file is readable again). A body that
//! does not decode is an error.
//!
//! Counts (`stale` and `missing`) are complete. `entries` is a bounded sample
//! of up to [`MAX_IN_USE_PATHS`] paths and [`MAX_IN_USE_PATH_BYTES`] total path
//! bytes, strictly ascending by relative path with no repeats.
use crate::index_catalog::relative_path;
use anyhow::ensure;
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};

/// Named held files per source root.
pub const MAX_IN_USE_PATHS: usize = 1_024;
/// All named held paths together, per source root.
pub const MAX_IN_USE_PATH_BYTES: usize = 256 * 1024;

/// One held file, relative to its source root (or spelled as the index spells
/// it inside `InUseSummary`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InUseFileEntry {
    pub path: String,
    /// True when earlier indexed content was kept; false when the file was
    /// never indexed (missing from the index).
    pub stale: bool,
}

/// Why returned indexed content for a file may be out of date.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ContentStaleness {
    /// Another program held the file during the last scan or live read;
    /// indexed content may be out of date.
    FileInUse,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct InUseFiles {
    /// Held files whose earlier indexed content was kept.
    pub stale: u64,
    /// Held files with no earlier indexed content (missing from the index).
    pub missing: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<InUseFileEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawInUseFiles {
    stale: u64,
    missing: u64,
    #[serde(default)]
    entries: Vec<InUseFileEntry>,
}

impl<'de> Deserialize<'de> for InUseFiles {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawInUseFiles::deserialize(deserializer)?;
        let value = Self {
            stale: raw.stale,
            missing: raw.missing,
            entries: raw.entries,
        };
        checked(&value).map_err(D::Error::custom)?;
        Ok(value)
    }
}

impl InUseFiles {
    pub fn total(&self) -> u64 {
        self.stale.saturating_add(self.missing)
    }

    pub fn is_empty(&self) -> bool {
        self.total() == 0
    }

    /// True when some held files could not be named in `entries` (because of
    /// the path/byte limits or an unrepresentable name).
    pub fn is_truncated(&self) -> bool {
        (self.entries.len() as u64) < self.total()
    }

    /// Look up a named held entry by source-root-relative path.
    pub fn entry(&self, path: &str) -> Option<&InUseFileEntry> {
        self.entries
            .binary_search_by(|entry| entry.path.as_str().cmp(path))
            .ok()
            .map(|index| &self.entries[index])
    }

    /// Count one held file and name it while bounds and path rules allow.
    /// Re-recording an already-named path is a no-op so a held build input
    /// that was also walked as a source file is never counted twice.
    pub fn record(&mut self, path: &str, stale: bool) {
        let valid = relative_path(path, false).is_ok();
        let insert_at = if valid {
            match self
                .entries
                .binary_search_by(|entry| entry.path.as_str().cmp(path))
            {
                Ok(_) => return,
                Err(place) => Some(place),
            }
        } else {
            None
        };
        if stale {
            self.stale = self.stale.saturating_add(1);
        } else {
            self.missing = self.missing.saturating_add(1);
        }
        let held = self.path_bytes();
        if let Some(place) = insert_at
            && self.entries.len() < MAX_IN_USE_PATHS
            && held.saturating_add(path.len()) <= MAX_IN_USE_PATH_BYTES
        {
            self.entries.insert(
                place,
                InUseFileEntry {
                    path: path.to_owned(),
                    stale,
                },
            );
        }
    }

    fn path_bytes(&self) -> usize {
        self.entries.iter().map(|entry| entry.path.len()).sum()
    }
}

fn checked(value: &InUseFiles) -> anyhow::Result<()> {
    ensure!(
        value.total() >= 1,
        "stored in-use file list must not be empty"
    );
    ensure!(
        value.entries.len() <= MAX_IN_USE_PATHS && value.path_bytes() <= MAX_IN_USE_PATH_BYTES,
        "in-use file list exceeds bounds"
    );
    ensure!(
        value
            .entries
            .windows(2)
            .all(|pair| pair[0].path < pair[1].path),
        "in-use file paths must ascend with no repeats"
    );
    let mut sampled_stale = 0u64;
    let mut sampled_missing = 0u64;
    for entry in &value.entries {
        relative_path(&entry.path, false)?;
        if entry.stale {
            sampled_stale += 1;
        } else {
            sampled_missing += 1;
        }
    }
    ensure!(
        sampled_stale <= value.stale && sampled_missing <= value.missing,
        "in-use file counts are smaller than listed entries"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_stale_and_missing_deduplicates_and_keeps_bounds() {
        let mut files = InUseFiles::default();
        files.record("b.txt", true);
        files.record("a.txt", false);
        files.record("b.txt", true);
        assert_eq!(files.stale, 1);
        assert_eq!(files.missing, 1);
        assert_eq!(files.total(), 2);
        assert!(!files.is_truncated());
        assert_eq!(
            files.entries,
            vec![
                InUseFileEntry {
                    path: "a.txt".into(),
                    stale: false,
                },
                InUseFileEntry {
                    path: "b.txt".into(),
                    stale: true,
                },
            ]
        );
        let wire = serde_json::to_vec(&files).unwrap();
        assert_eq!(serde_json::from_slice::<InUseFiles>(&wire).unwrap(), files);
    }

    #[test]
    fn counts_unusual_names_and_truncation_past_1024_entries() {
        let mut files = InUseFiles::default();
        files.record("../bad.txt", false);
        assert_eq!(files.missing, 1);
        assert!(files.entries.is_empty());
        assert!(files.is_truncated());

        let mut many = InUseFiles::default();
        for i in 0..1030 {
            many.record(&format!("f{i:04}.txt"), true);
        }
        assert_eq!(many.stale, 1030);
        assert_eq!(many.entries.len(), MAX_IN_USE_PATHS);
        assert!(many.is_truncated());
        let wire = serde_json::to_vec(&many).unwrap();
        assert_eq!(serde_json::from_slice::<InUseFiles>(&wire).unwrap(), many);
    }

    #[test]
    fn refuses_malformed_or_empty_stored_records() {
        for bad in [
            r#"{"stale":0,"missing":0}"#,
            r#"{"stale":1,"missing":0,"entries":[{"path":"a.txt","stale":false}]}"#,
            r#"{"stale":1,"missing":0,"entries":[{"path":"b.txt","stale":true},{"path":"a.txt","stale":true}]}"#,
            r#"{"stale":2,"missing":0,"entries":[{"path":"a.txt","stale":true},{"path":"a.txt","stale":true}]}"#,
            r#"{"stale":1,"missing":0,"entries":[{"path":"../x.txt","stale":true}]}"#,
            r#"{"stale":1,"missing":0,"extra":1}"#,
        ] {
            assert!(
                serde_json::from_str::<InUseFiles>(bad).is_err(),
                "expected error for {bad}"
            );
        }
    }
}
