// SPDX-License-Identifier: Apache-2.0
//! Symbolic links and Windows junctions in one source root that indexing
//! skipped without following.
//!
//! Like [`crate::in_use_files::InUseFiles`], a missing `skipped-links/`
//! resource means no link was skipped in that root (it is written only when
//! `total() > 0` and deleted once every link is gone). A body that does not
//! decode is an error.
//!
//! Counts (`directories`, `files`, `other`) are complete. `entries` is a
//! bounded sample of up to [`MAX_SKIPPED_LINK_PATHS`] paths and
//! [`MAX_SKIPPED_LINK_PATH_BYTES`] total path bytes, strictly ascending by
//! relative path with no repeats. Targets are never followed, read, or named.
use crate::index_catalog::relative_path;
use anyhow::ensure;
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};

/// Named skipped links per source root.
pub const MAX_SKIPPED_LINK_PATHS: usize = 1_024;
/// All named skipped link paths together, per source root.
pub const MAX_SKIPPED_LINK_PATH_BYTES: usize = 256 * 1024;

/// What kind of skipped link the filesystem entry itself reports, without
/// following its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkippedLinkKind {
    /// Directory symbolic link or Windows NTFS junction.
    Directory,
    /// File symbolic link.
    File,
    /// Symbolic link whose target kind is unknown without following (Unix).
    Other,
}

/// One skipped link, relative to its source root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkippedLinkEntry {
    pub path: String,
    pub kind: SkippedLinkKind,
    /// Root-relative path of the link's target when it was proven in memory to
    /// point to an indexed file (or a folder containing at least one indexed
    /// file) inside the same source root (`""` for the root itself). Absent in
    /// every case of doubt or for targets outside the source root. Stored only
    /// inside private index state and never sent in any reply, error, or log.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indexed_target: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SkippedLinks {
    pub directories: u64,
    pub files: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub other: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<SkippedLinkEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSkippedLinks {
    directories: u64,
    files: u64,
    #[serde(default)]
    other: u64,
    #[serde(default)]
    entries: Vec<SkippedLinkEntry>,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

impl<'de> Deserialize<'de> for SkippedLinks {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawSkippedLinks::deserialize(deserializer)?;
        let value = Self {
            directories: raw.directories,
            files: raw.files,
            other: raw.other,
            entries: raw.entries,
        };
        checked(&value).map_err(D::Error::custom)?;
        Ok(value)
    }
}

impl SkippedLinks {
    pub fn total(&self) -> u64 {
        self.directories
            .saturating_add(self.files)
            .saturating_add(self.other)
    }

    pub fn is_empty(&self) -> bool {
        self.total() == 0
    }

    /// True when some skipped links could not be named in `entries` (because of
    /// the path/byte limits or an unrepresentable name).
    pub fn is_truncated(&self) -> bool {
        (self.entries.len() as u64) < self.total()
    }

    /// Count one skipped link whose path cannot be represented as UTF-8.
    pub fn record_unnamed(&mut self, kind: SkippedLinkKind) {
        self.bump(kind);
    }

    /// Count one skipped link and name it while bounds and path rules allow.
    /// Re-recording an already-named path is a no-op. Returns `true` iff `path`
    /// was newly inserted into `entries`.
    pub fn record(&mut self, path: &str, kind: SkippedLinkKind) -> bool {
        let valid = relative_path(path, false).is_ok();
        let insert_at = if valid {
            match self
                .entries
                .binary_search_by(|entry| entry.path.as_str().cmp(path))
            {
                Ok(_) => return false,
                Err(place) => Some(place),
            }
        } else {
            None
        };
        self.bump(kind);
        let held = self.path_bytes();
        if let Some(place) = insert_at
            && self.entries.len() < MAX_SKIPPED_LINK_PATHS
            && held.saturating_add(path.len()) <= MAX_SKIPPED_LINK_PATH_BYTES
        {
            self.entries.insert(
                place,
                SkippedLinkEntry {
                    path: path.to_owned(),
                    kind,
                    indexed_target: None,
                },
            );
            return true;
        }
        false
    }

    /// Record the verified in-folder indexed target for an already-named link
    /// entry while bounds and path rules allow. Returns `true` if stored.
    pub fn set_indexed_target(&mut self, path: &str, target: String) -> bool {
        if relative_path(&target, true).is_err() {
            return false;
        }
        let Ok(index) = self
            .entries
            .binary_search_by(|entry| entry.path.as_str().cmp(path))
        else {
            return false;
        };
        let old_len = self.entries[index]
            .indexed_target
            .as_ref()
            .map_or(0, String::len);
        let next_bytes = self
            .target_bytes()
            .saturating_sub(old_len)
            .saturating_add(target.len());
        if next_bytes > MAX_SKIPPED_LINK_PATH_BYTES {
            return false;
        }
        self.entries[index].indexed_target = Some(target);
        true
    }

    fn bump(&mut self, kind: SkippedLinkKind) {
        match kind {
            SkippedLinkKind::Directory => self.directories = self.directories.saturating_add(1),
            SkippedLinkKind::File => self.files = self.files.saturating_add(1),
            SkippedLinkKind::Other => self.other = self.other.saturating_add(1),
        }
    }

    fn path_bytes(&self) -> usize {
        self.entries.iter().map(|entry| entry.path.len()).sum()
    }

    fn target_bytes(&self) -> usize {
        self.entries
            .iter()
            .filter_map(|entry| entry.indexed_target.as_ref())
            .map(String::len)
            .sum()
    }
}

fn checked(value: &SkippedLinks) -> anyhow::Result<()> {
    ensure!(
        value.total() >= 1,
        "stored skipped link list must not be empty"
    );
    ensure!(
        value.entries.len() <= MAX_SKIPPED_LINK_PATHS
            && value.path_bytes() <= MAX_SKIPPED_LINK_PATH_BYTES
            && value.target_bytes() <= MAX_SKIPPED_LINK_PATH_BYTES,
        "skipped link list exceeds bounds"
    );
    ensure!(
        value
            .entries
            .windows(2)
            .all(|pair| pair[0].path < pair[1].path),
        "skipped link paths must ascend with no repeats"
    );
    let mut sampled_dirs = 0u64;
    let mut sampled_files = 0u64;
    let mut sampled_other = 0u64;
    for entry in &value.entries {
        relative_path(&entry.path, false)?;
        if let Some(target) = &entry.indexed_target {
            relative_path(target, true)?;
        }
        match entry.kind {
            SkippedLinkKind::Directory => sampled_dirs += 1,
            SkippedLinkKind::File => sampled_files += 1,
            SkippedLinkKind::Other => sampled_other += 1,
        }
    }
    ensure!(
        sampled_dirs <= value.directories
            && sampled_files <= value.files
            && sampled_other <= value.other,
        "skipped link counts are smaller than listed entries"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_kinds_deduplicates_and_keeps_bounds() {
        let mut links = SkippedLinks::default();
        links.record("z_dir", SkippedLinkKind::Directory);
        links.record("a_file", SkippedLinkKind::File);
        links.record("m_other", SkippedLinkKind::Other);
        links.record("z_dir", SkippedLinkKind::Directory);
        assert_eq!(links.directories, 1);
        assert_eq!(links.files, 1);
        assert_eq!(links.other, 1);
        assert_eq!(links.total(), 3);
        assert!(!links.is_truncated());
        assert_eq!(
            links.entries,
            vec![
                SkippedLinkEntry {
                    path: "a_file".into(),
                    kind: SkippedLinkKind::File,
                    indexed_target: None,
                },
                SkippedLinkEntry {
                    path: "m_other".into(),
                    kind: SkippedLinkKind::Other,
                    indexed_target: None,
                },
                SkippedLinkEntry {
                    path: "z_dir".into(),
                    kind: SkippedLinkKind::Directory,
                    indexed_target: None,
                },
            ]
        );
        let wire = serde_json::to_vec(&links).unwrap();
        assert_eq!(
            serde_json::from_slice::<SkippedLinks>(&wire).unwrap(),
            links
        );

        // Optional indexed_target round-trips (including root "") and old
        // records without it decode cleanly.
        assert!(links.set_indexed_target("a_file", "docs/real.md".into()));
        assert!(links.set_indexed_target("z_dir", String::new()));
        assert!(!links.set_indexed_target("a_file", "../escape".into()));
        let with_targets = serde_json::to_vec(&links).unwrap();
        assert_eq!(
            serde_json::from_slice::<SkippedLinks>(&with_targets).unwrap(),
            links
        );
        let legacy = r#"{"directories":0,"files":1,"entries":[{"path":"a_file","kind":"file"}]}"#;
        let decoded: SkippedLinks = serde_json::from_str(legacy).unwrap();
        assert_eq!(decoded.entries[0].indexed_target, None);
    }

    #[test]
    fn counts_unusual_names_and_truncation_past_1024_entries() {
        let mut links = SkippedLinks::default();
        links.record("../bad", SkippedLinkKind::File);
        links.record_unnamed(SkippedLinkKind::Other);
        assert_eq!(links.files, 1);
        assert_eq!(links.other, 1);
        assert!(links.entries.is_empty());
        assert!(links.is_truncated());

        let mut many = SkippedLinks::default();
        for i in 0..1030 {
            many.record(&format!("link_{i:04}"), SkippedLinkKind::Directory);
        }
        assert_eq!(many.directories, 1030);
        assert_eq!(many.entries.len(), MAX_SKIPPED_LINK_PATHS);
        assert!(many.is_truncated());
        let wire = serde_json::to_vec(&many).unwrap();
        assert_eq!(serde_json::from_slice::<SkippedLinks>(&wire).unwrap(), many);
    }

    #[test]
    fn handles_10000_links_with_exact_total_and_bounded_paths() {
        let mut links = SkippedLinks::default();
        for i in 0..10_000 {
            links.record(
                &format!("node_links/pkg_{i:05}"),
                SkippedLinkKind::Directory,
            );
        }
        assert_eq!(links.total(), 10_000);
        assert_eq!(links.directories, 10_000);
        assert_eq!(links.entries.len(), MAX_SKIPPED_LINK_PATHS);
        assert!(links.is_truncated());
        let wire = serde_json::to_vec(&links).unwrap();
        assert_eq!(
            serde_json::from_slice::<SkippedLinks>(&wire).unwrap(),
            links
        );
    }

    #[test]
    fn refuses_malformed_or_empty_stored_records() {
        for bad in [
            r#"{"directories":0,"files":0}"#,
            r#"{"directories":1,"files":0,"entries":[{"path":"a","kind":"file"}]}"#,
            r#"{"directories":2,"files":0,"entries":[{"path":"b","kind":"directory"},{"path":"a","kind":"directory"}]}"#,
            r#"{"directories":2,"files":0,"entries":[{"path":"a","kind":"directory"},{"path":"a","kind":"directory"}]}"#,
            r#"{"directories":1,"files":0,"entries":[{"path":"../x","kind":"directory"}]}"#,
            r#"{"directories":0,"files":1,"entries":[{"path":"a","kind":"file","indexed_target":"../x"}]}"#,
            r#"{"directories":1,"files":0,"extra":1}"#,
        ] {
            assert!(
                serde_json::from_str::<SkippedLinks>(bad).is_err(),
                "expected error for {bad}"
            );
        }
    }
}
