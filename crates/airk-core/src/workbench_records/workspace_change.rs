// SPDX-License-Identifier: Apache-2.0
//! Decision 88: files that changed in a turn's write folder, observed by the
//! Workbench host's two snapshots. Rows record what changed during the turn,
//! never who changed it, and carry no file content.

use super::*;

pub const WORKSPACE_TRAIL_SCHEMA: &str = "airk.workbench.trail-event/6";

/// Fixed label every surface shows for a change row.
pub const WORKSPACE_CHANGE_LABEL: &str = "Changed during this turn";
/// Fixed sentence every surface shows with the coverage row.
pub const WORKSPACE_OBSERVED_NOTICE: &str = "Only the write folder was observed.";
/// Fixed sentence for coverage that is not complete.
pub const WORKSPACE_PARTIAL_NOTICE: &str = "Partial: some changes may be missing.";

/// At most this many change rows per turn. The coverage row counts the rest.
pub const MAX_WORKSPACE_CHANGE_ROWS: usize = 500;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceChangeKind {
    Added,
    Modified,
    Removed,
}

impl WorkspaceChangeKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Added => "Added",
            Self::Modified => "Modified",
            Self::Removed => "Removed",
        }
    }
}

/// Why a before hash is absent although the file existed at the baseline.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum BeforeUnavailable {
    /// The file changed before the background hasher reached it.
    ChangedBeforeHashed,
    /// The hashing budget ran out, or settlement stopped the hasher first.
    Budget,
    /// The baseline bytes could not be read.
    Unreadable,
}

impl BeforeUnavailable {
    pub fn label(self) -> &'static str {
        match self {
            Self::ChangedBeforeHashed => "changed before it could be hashed",
            Self::Budget => "hashing budget reached",
            Self::Unreadable => "could not be read",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LineCounts {
    pub added: u32,
    pub removed: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceChange {
    pub source_root_id: SourceRootId,
    /// Source-root-relative slash path, in the indexer's exact walk spelling.
    pub path: String,
    pub change: WorkspaceChangeKind,
    /// A privacy-excluded file: only the path and change kind are kept.
    pub sensitive: bool,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<Sha256Digest>")]
    pub before_sha256: Option<Sha256Digest>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<BeforeUnavailable>")]
    pub before_unavailable: Option<BeforeUnavailable>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<Sha256Digest>")]
    pub after_sha256: Option<Sha256Digest>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<LineCounts>")]
    pub lines: Option<LineCounts>,
}

impl WorkspaceChange {
    pub(super) fn validate(&self) -> Checked<()> {
        require(
            crate::index_catalog::relative_path(&self.path, false).is_ok()
                && !self.path.chars().any(char::is_control),
        )?;
        if self.sensitive {
            return require(
                self.before_sha256.is_none()
                    && self.before_unavailable.is_none()
                    && self.after_sha256.is_none()
                    && self.lines.is_none(),
            );
        }
        let before_known = self.before_sha256.is_some();
        let before_ok = before_known != self.before_unavailable.is_some();
        let shape = match self.change {
            WorkspaceChangeKind::Added => {
                !before_known
                    && self.before_unavailable.is_none()
                    && self.after_sha256.is_some()
                    && self.lines.is_none_or(|lines| lines.removed == 0)
            }
            WorkspaceChangeKind::Modified => {
                before_ok
                    && self.after_sha256.is_some()
                    && self.after_sha256 != self.before_sha256
                    && (before_known || self.lines.is_none())
            }
            WorkspaceChangeKind::Removed => {
                before_ok
                    && self.after_sha256.is_none()
                    && self.lines.is_none_or(|lines| lines.added == 0)
                    && (before_known || self.lines.is_none())
            }
        };
        require(shape)
    }
}

impl WorkspaceChange {
    /// The path as shown: relative to the write folder when the row lies
    /// inside it, otherwise relative to the source root.
    pub fn display_path(&self, write_folder: Option<&str>) -> &str {
        match write_folder.filter(|folder| !folder.is_empty()) {
            Some(folder) => self
                .path
                .strip_prefix(folder)
                .and_then(|tail| tail.strip_prefix('/'))
                .unwrap_or(&self.path),
            None => &self.path,
        }
    }

    /// The one-line rendering every text surface uses.
    pub fn summary(&self, write_folder: Option<&str>) -> String {
        let mut line = format!(
            "{WORKSPACE_CHANGE_LABEL} · {} · {}",
            self.change.label(),
            self.display_path(write_folder)
        );
        if self.sensitive {
            line.push_str(" · contents withheld");
            return line;
        }
        if let Some(lines) = self.lines {
            line.push_str(&format!(" · +{} −{}", lines.added, lines.removed));
        }
        let short = |digest: &Sha256Digest| digest.to_string()[..8].to_string();
        match (
            &self.before_sha256,
            self.before_unavailable,
            &self.after_sha256,
        ) {
            (Some(before), _, Some(after)) => {
                line.push_str(&format!(" · {} → {}", short(before), short(after)))
            }
            (Some(before), _, None) => line.push_str(&format!(" · was {}", short(before))),
            (None, reason, after) => {
                if let Some(reason) = reason {
                    line.push_str(&format!(" · before: {}", reason.label()));
                }
                if let Some(after) = after {
                    line.push_str(&format!(" · now {}", short(after)));
                }
            }
        }
        line
    }
}

/// What the witness looked at. Only the write folder is observed in layer 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceObserved {
    WriteFolderOnly,
}

/// Every reason the change list may be incomplete.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CoverageLimit {
    Time,
    Files,
    Bytes,
    Rows,
    Unreadable,
    DrainUnconfirmed,
    BaselineUnavailable,
    SettlementMissing,
    WriteFolderOutsideProject,
}

impl CoverageLimit {
    pub fn label(self) -> &'static str {
        match self {
            Self::Time => "time budget reached",
            Self::Files => "file budget reached",
            Self::Bytes => "hashing budget reached",
            Self::Rows => "row limit reached",
            Self::Unreadable => "some files could not be read",
            Self::DrainUnconfirmed => "agent process exit not confirmed",
            Self::BaselineUnavailable => "no snapshot before the turn",
            Self::SettlementMissing => "no snapshot after the turn",
            Self::WriteFolderOutsideProject => "write folder is outside the project",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceCounts {
    pub added: u32,
    pub modified: u32,
    pub removed: u32,
    /// Change rows written for this turn.
    pub listed: u32,
    /// Changes found but not listed, or files that could not be classified.
    pub unlisted: u32,
    /// Files compared between the two snapshots.
    pub compared: u32,
    /// Entries skipped by the indexer's ignore rules.
    pub ignored: u32,
    pub unreadable: u32,
    pub links_not_followed: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceWindow {
    pub baseline_started_ms: u64,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<u64>")]
    pub settled_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceCoverage {
    /// Null when the write folder lies outside the project.
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<SourceRootId>")]
    pub source_root_id: Option<SourceRootId>,
    /// Source-root-relative write folder. Empty for the root itself.
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub write_folder: Option<String>,
    pub observed: WorkspaceObserved,
    pub complete: bool,
    pub limits: Vec<CoverageLimit>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<WorkspaceWindow>")]
    pub window: Option<WorkspaceWindow>,
    pub counts: WorkspaceCounts,
}

impl WorkspaceCoverage {
    pub(super) fn validate(&self) -> Checked<()> {
        let c = self.counts;
        let outside = self
            .limits
            .contains(&CoverageLimit::WriteFolderOutsideProject);
        require(
            self.source_root_id.is_some() == self.write_folder.is_some()
                && self.source_root_id.is_none() == outside
                && self.write_folder.as_deref().is_none_or(|folder| {
                    crate::index_catalog::relative_path(folder, true).is_ok()
                        && !folder.chars().any(char::is_control)
                })
                && self.complete == self.limits.is_empty()
                && self.limits.len() <= 9
                && self.limits.windows(2).all(|pair| pair[0] < pair[1])
                && self.window.is_none_or(|window| {
                    window.baseline_started_ms <= MAX_JSON_INTEGER
                        && window.settled_ms.is_none_or(|settled| {
                            settled >= window.baseline_started_ms && settled <= MAX_JSON_INTEGER
                        })
                })
                && (!outside || (self.window.is_none() && c == WorkspaceCounts::default()))
                && u64::from(c.listed)
                    <= u64::from(c.added) + u64::from(c.modified) + u64::from(c.removed)
                && c.listed as usize <= MAX_WORKSPACE_CHANGE_ROWS,
        )
    }

    /// The one sentence every surface shows for this coverage.
    pub fn summary(&self) -> String {
        let c = self.counts;
        let counts = format!(
            "{} added, {} modified, {} removed",
            c.added, c.modified, c.removed
        );
        if self.complete {
            return format!("File changes: {counts}. {WORKSPACE_OBSERVED_NOTICE}");
        }
        let reasons = self
            .limits
            .iter()
            .map(|limit| limit.label())
            .collect::<Vec<_>>()
            .join("; ");
        let unlisted = if c.unlisted > 0 {
            format!(" {} not listed.", c.unlisted)
        } else {
            String::new()
        };
        format!(
            "File changes: {counts}.{unlisted} {WORKSPACE_OBSERVED_NOTICE} {WORKSPACE_PARTIAL_NOTICE} Reasons: {reasons}."
        )
    }
}

/// Stable event identity for one change row in a session.
pub fn workspace_change_observation_id(
    session: WorkbenchId,
    root: SourceRootId,
    path: &str,
    change: WorkspaceChangeKind,
) -> Checked<WorkbenchId> {
    let kind: &[u8] = match change {
        WorkspaceChangeKind::Added => b"added",
        WorkspaceChangeKind::Modified => b"modified",
        WorkspaceChangeKind::Removed => b"removed",
    };
    event_identity(
        session,
        b"workspace-change",
        &[root.identity().as_bytes().as_slice(), kind, path.as_bytes()].concat(),
    )
}

/// Stable event identity for the single coverage row in a session.
pub fn workspace_coverage_observation_id(session: WorkbenchId) -> Checked<WorkbenchId> {
    event_identity(session, b"workspace-change-coverage", b"")
}

fn event_identity(session: WorkbenchId, domain: &[u8], input: &[u8]) -> Checked<WorkbenchId> {
    let digest = framed_digest(
        b"airk.workbench.event-identity/1",
        &[Incarnation::from(session).as_bytes(), domain, input],
    );
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&digest.as_bytes()[..16]);
    Incarnation::from_bytes(bytes).try_into()
}
