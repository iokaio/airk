// SPDX-License-Identifier: Apache-2.0
//! Whether one folder's index accounts for its saved files, and the evidence
//! behind that answer.
//!
//! Freshness is neither search coverage (what a search could examine) nor
//! source verification (whether one cited span still matches its file).
//! [`derive`] is the only place that turns evidence into a state. It is pure:
//! the caller supplies the clock and every observation.
use crate::{
    identity::{RevisionToken, Sha256Digest, framed_digest},
    index_catalog::IndexId,
    service_progress::{JobRetry, JobWork, ProgressUnit, WorkActivity, WorkPhase},
    service_records::JobKind,
    service_watch::{WatchMark, WatchReading},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub const RECONCILIATION_VERSION: u32 = 1;
pub const MAX_RECONCILIATION_BYTES: usize = 1024;
const MAX_OBSERVATION_BYTES: usize = 4096;

/// [`Reconciliation::roots`]: one digest over the canonical identity bytes of a
/// folder's source roots, whatever order they are listed in.
pub fn scanned_roots_digest(mut roots: Vec<Vec<u8>>) -> Sha256Digest {
    roots.sort_unstable();
    roots.dedup();
    framed_digest(
        b"airk/scanned-root-identities/1",
        &roots.iter().map(Vec::as_slice).collect::<Vec<_>>(),
    )
}

/// Ordered worst first, so a mixed selection reports its worst folder.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum IndexFreshness {
    /// No evidence accounts for the saved files as of now or a dated check.
    Unknown,
    /// Saved files changed after the last reconciliation began.
    ChangesDetected,
    /// A reconciliation of this folder is running.
    Refreshing,
    /// A completed reconciliation covers this publication at `checked_unix_ms`.
    Current,
}

impl IndexFreshness {
    /// The one-word summary of several folders; `None` for no folders.
    pub fn summary(folders: &[FolderFreshness]) -> Option<Self> {
        folders.iter().map(|folder| folder.state).min()
    }
}

/// Why a folder is not current, or why a dated check has not been extended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FreshnessReason {
    /// No full reconciliation has completed for this index.
    NeverIndexed,
    /// Watching is off.
    Unwatched,
    /// Native watching cannot vouch for this folder, because of its size or the
    /// operating system. Only a completed check can.
    Polled,
    /// Change notices may have been missed since the last reconciliation.
    WatchGap,
    ReconciliationFailed,
    /// Canceled, or a later publication did not complete a reconciliation.
    ReconciliationInterrupted,
    /// A requested reconciliation, or the watcher's closing report on the last
    /// one, is outstanding.
    ReconciliationPending,
    /// The folder is paused with a reconciliation outstanding.
    Paused,
    /// One or more files were held by another program during the last scan.
    FilesInUse,
    /// The evidence could not be read, or this caller may not see it.
    EvidenceUnavailable,
}

/// Why the newest attempt failed. The list is closed: a code that names an
/// error number, a path or anything else maps to `refresh_failed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FailureCode {
    SourceUnavailable,
    SourceChanged,
    SourceLimitExceeded,
    SourceFileInUse,
    IgnoreControlGitReference,
    IgnoreControlGitLayout,
    IgnoreControlGitUnreadable,
    ProtectedSourceBoundary,
    StorageFull,
    StorageQuotaReached,
    IndexOldFormat,
    IndexDamaged,
    IndexBusy,
    WorkStalled,
    WorkInterrupted,
    RefreshFailed,
}

impl FailureCode {
    /// The public name of a durable job failure code.
    pub fn of_job(code: &str) -> Self {
        match code {
            "source_unavailable" => Self::SourceUnavailable,
            "source_root_changed" | "excluded_folder_unplaced" => Self::SourceChanged,
            "source_file_in_use" => Self::SourceFileInUse,
            "ignore_control_git_reference" => Self::IgnoreControlGitReference,
            "ignore_control_git_layout" | "ignore_control_git_name_equivalence" => {
                Self::IgnoreControlGitLayout
            }
            "ignore_control_git_unreadable" => Self::IgnoreControlGitUnreadable,
            "protected_source_boundary" => Self::ProtectedSourceBoundary,
            "physical_storage_headroom" | "filesystem_storage_full" | "sqlite_storage_full" => {
                Self::StorageFull
            }
            "storage_quota_root" | "storage_quota_collection" | "storage_quota_reservation" => {
                Self::StorageQuotaReached
            }
            "index_old_format" => Self::IndexOldFormat,
            "current_database_admission_busy" | "quota_ledger_busy" => Self::IndexBusy,
            "work_stalled" => Self::WorkStalled,
            "interrupted_maintenance_or_retry_exhausted" => Self::WorkInterrupted,
            code if code.ends_with("source_byte_limit_exceeded")
                || code.ends_with("extracted_byte_limit_exceeded")
                || code.ends_with("source_file_limit_exceeded") =>
            {
                Self::SourceLimitExceeded
            }
            code if code.ends_with("index_retained_evidence_damaged") => Self::IndexDamaged,
            _ => Self::RefreshFailed,
        }
    }
    /// Retain the specific name-equivalence guidance where the raw job code
    /// is available. The public freshness enum has a single layout category.
    pub fn git_job_message(code: &str) -> Option<&'static str> {
        if code == "ignore_control_git_name_equivalence" {
            return Some(
                "AIRK cannot use exclusions with this Git folder yet, because the names of its folders contain letters that AIRK cannot compare safely. AIRK did not index the folder.",
            );
        }
        Self::of_job(code).git_message()
    }

    /// Safe guidance for a failed linked Git exclusion check.
    pub fn git_message(self) -> Option<&'static str> {
        match self {
            Self::IgnoreControlGitReference => Some(
                "AIRK could not check the Git link of this worktree or submodule, so it did not index the folder. Run git status there to see if the link is broken.",
            ),
            Self::IgnoreControlGitLayout => Some(
                "AIRK cannot use exclusions with this Git folder layout yet, so it did not index the folder. Remove the exclusions of this folder to index it.",
            ),
            Self::IgnoreControlGitUnreadable => Some(
                "AIRK could not read the Git files of this folder. Another program may be using them. Try again shortly.",
            ),
            _ => None,
        }
    }
}

/// What a report is about. It never widens what the caller may see.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FreshnessCoverage {
    /// The whole indexed folder, also when the read was narrowed to part of it.
    Folder,
    /// The part of the folder this caller may read. The state is `current` with
    /// its date or `unknown` with `evidence_unavailable`, and nothing else.
    Selection,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// The running job for a folder. Queued and paused work is job status only.
/// Optional fields (`kind`, `phase`, `activity`, `elapsed_ms`, `unpaused_idle_ms`,
/// `stalled`) appear only in `airk_status` (`airk.index.status/3`), never in
/// search, overview or map-change evidence replies (Decision 196).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RefreshJob {
    pub job_id: Sha256Digest,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<JobKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<JobWork>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<WorkPhase>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<WorkActivity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<ProgressUnit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_stop: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry: Option<JobRetry>,
    pub processed: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unpaused_idle_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub stalled: bool,
}

impl RefreshJob {
    /// Minimal reconciliation shape used by evidence replies and legacy callers.
    pub fn simple(job_id: Sha256Digest, processed: u64, total: Option<u64>) -> Self {
        Self {
            job_id,
            kind: None,
            work: None,
            phase: None,
            activity: None,
            unit: None,
            can_stop: None,
            retry: None,
            processed,
            total,
            elapsed_ms: None,
            unpaused_idle_ms: None,
            stalled: false,
        }
    }

    /// Whether this running job is an indexing/reconciliation pass that puts
    /// freshness into `IndexFreshness::Refreshing` (Decision 196).
    pub fn is_reconcile(self) -> bool {
        match self.work {
            Some(work) => work == JobWork::Indexing,
            None => matches!(
                self.kind,
                None | Some(JobKind::Index | JobKind::Reconcile | JobKind::Rebuild)
            ),
        }
    }

    /// Evidence-reply projection (Search, Overview, Map change): keeps only an
    /// indexing pass, with only its ID and 1.10.2 count semantics (files read
    /// with a known total, or no count) (Decision 196).
    pub fn for_evidence_reply(self) -> Option<Self> {
        self.is_reconcile().then(|| {
            let keep_counts = match self.unit {
                Some(ProgressUnit::FilesRead) => self.total.is_some(),
                Some(_) => false,
                None => self.phase.is_none(),
            };
            let (processed, total) = if keep_counts {
                (self.processed, self.total)
            } else {
                (0, None)
            };
            Self::simple(self.job_id, processed, total)
        })
    }
}

/// One indexed folder's answer. It never names a file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FolderFreshness {
    /// Absent only where no catalog identity is bound to the read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index_id: Option<IndexId>,
    pub describes: FreshnessCoverage,
    pub state: IndexFreshness,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<FreshnessReason>,
    /// For `current`, the reconciliation this state describes. For every
    /// other state, when this report was derived.
    pub checked_unix_ms: u64,
    /// The last completed full reconciliation, even if it no longer applies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_reconciled_unix_ms: Option<u64>,
    /// A measured number of changed files. Absent means not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<RefreshJob>,
    /// Why the newest attempt failed. Only the owner's folder status has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<FailureCode>,
}

impl FolderFreshness {
    /// Whether this record says only what its coverage may say. A record of a
    /// selection is `current` with its date or `unknown` because the evidence
    /// is unavailable: every other state, count, job and reason describes the
    /// whole folder.
    pub fn states_only_its_coverage(&self) -> bool {
        self.describes == FreshnessCoverage::Folder
            || (self.changes.is_none()
                && self.job.is_none()
                && self.failure.is_none()
                && match self.state {
                    IndexFreshness::Current => self.reason.is_none(),
                    IndexFreshness::Unknown => {
                        self.reason == Some(FreshnessReason::EvidenceUnavailable)
                            && self.last_reconciled_unix_ms.is_none()
                    }
                    _ => false,
                })
    }

    /// The answer when the evidence cannot be read.
    pub fn unavailable(
        index_id: Option<IndexId>,
        describes: FreshnessCoverage,
        now_unix_ms: u64,
    ) -> Self {
        Self {
            index_id,
            describes,
            state: IndexFreshness::Unknown,
            reason: Some(FreshnessReason::EvidenceUnavailable),
            checked_unix_ms: now_unix_ms,
            last_reconciled_unix_ms: None,
            changes: None,
            job: None,
            failure: None,
        }
    }

    /// The longest answer [`derive`] can give for this folder and coverage,
    /// for whoever must reserve its bytes. It says nothing about the folder.
    pub fn longest(&self) -> Self {
        // Thirteen digits last until the year 2286.
        let time = 9_999_999_999_999;
        let dated = Self {
            state: IndexFreshness::Current,
            reason: None,
            last_reconciled_unix_ms: Some(time),
            ..Self::unavailable(self.index_id, self.describes, time)
        };
        if self.describes == FreshnessCoverage::Selection {
            return dated;
        }
        Self {
            state: IndexFreshness::Refreshing,
            reason: Some(FreshnessReason::NeverIndexed),
            job: Some(RefreshJob::simple(
                Sha256Digest::from_bytes([0; 32]),
                u64::from(u32::MAX),
                Some(u64::from(u32::MAX)),
            )),
            failure: Some(FailureCode::ProtectedSourceBoundary),
            ..dated
        }
    }

    /// Evidence-reply projection (Search, Overview, Map change): drops folder
    /// failure codes and non-reconcile or detailed status fields (Decision 196).
    pub fn for_evidence_reply(self) -> Self {
        Self {
            failure: None,
            job: self.job.and_then(RefreshJob::for_evidence_reply),
            ..self
        }
    }

    /// The answer for a read narrowed to part of the folder, as [`derive`]
    /// gives it: only `current` and its date survive. Counts, jobs, failures
    /// and reasons describe the whole folder and are dropped.
    pub fn narrowed(self, now_unix_ms: u64) -> Self {
        match (self.describes, self.state) {
            (FreshnessCoverage::Selection, _) => self,
            (FreshnessCoverage::Folder, IndexFreshness::Current) => Self {
                describes: FreshnessCoverage::Selection,
                reason: None,
                changes: None,
                job: None,
                failure: None,
                ..self
            },
            (FreshnessCoverage::Folder, _) => {
                Self::unavailable(self.index_id, FreshnessCoverage::Selection, now_unix_ms)
            }
        }
    }

    /// What is left of this answer once the source check of the same reply found
    /// a changed or missing file at `observed_unix_ms`. Only `current` yields.
    pub fn contradicted(self, observed_unix_ms: u64) -> Self {
        match (self.state, self.describes) {
            (IndexFreshness::Current, FreshnessCoverage::Folder) => Self {
                state: IndexFreshness::ChangesDetected,
                checked_unix_ms: observed_unix_ms,
                ..self
            },
            (IndexFreshness::Current, FreshnessCoverage::Selection) => {
                Self::unavailable(self.index_id, self.describes, observed_unix_ms)
            }
            _ => self,
        }
    }
}

/// The service job, and its attempt, that ran a scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefreshAttempt {
    pub job_id: Sha256Digest,
    pub attempt: u32,
}

/// How the folder was watched when a scan began.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WatchOpening {
    pub mode: WatchEvidence,
    /// The registered watch configuration of that moment, also with watching off.
    pub configuration_epoch: u64,
    /// The watcher's last report from before the scan, if there was one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<WatchMark>,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// Proof that one complete scan accounted for the saved files of one exact
/// publication. Stored with that publication, also when nothing changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reconciliation {
    pub version: u32,
    pub publication: RevisionToken,
    /// The roots and source policy that were scanned.
    pub sources: Sha256Digest,
    /// The directory objects those roots named both before and after the scan.
    /// Absent if any of them could not be identified. Only an automatic scan
    /// may lack it, and such a proof never supports `current`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roots: Option<Sha256Digest>,
    /// Absent for local work, and where the service could not read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch: Option<WatchOpening>,
    /// The job that ran the scan. Absent for local work without a service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<RefreshAttempt>,
    /// Both times are for display. They order nothing.
    pub started_unix_ms: u64,
    pub completed_unix_ms: u64,
    /// Files held by another program during this scan. Omitted when zero.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub in_use_files: u64,
}

impl Reconciliation {
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let bytes = serde_json::to_vec(self)?;
        ensure!(
            bytes.len() <= MAX_RECONCILIATION_BYTES,
            "reconciliation record exceeds its bound"
        );
        Ok(bytes)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() <= MAX_RECONCILIATION_BYTES,
            "reconciliation record exceeds its bound"
        );
        let value: Self = serde_json::from_slice(bytes)?;
        ensure!(
            value.encode()? == bytes,
            "noncanonical reconciliation record"
        );
        Ok(value)
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            self.version == RECONCILIATION_VERSION
                && self.started_unix_ms <= self.completed_unix_ms,
            "invalid reconciliation record"
        );
        Ok(())
    }
}

/// One finished full scan, before the store names the publication it covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReconciledScan {
    pub sources: Sha256Digest,
    pub roots: Option<Sha256Digest>,
    pub watch: Option<WatchOpening>,
    pub refresh: Option<RefreshAttempt>,
    pub started_unix_ms: u64,
    pub completed_unix_ms: u64,
    pub in_use_files: u64,
}

impl ReconciledScan {
    pub fn bind(self, publication: RevisionToken) -> Reconciliation {
        Reconciliation {
            version: RECONCILIATION_VERSION,
            publication,
            sources: self.sources,
            roots: self.roots,
            watch: self.watch,
            refresh: self.refresh,
            started_unix_ms: self.started_unix_ms,
            completed_unix_ms: self.completed_unix_ms,
            in_use_files: self.in_use_files,
        }
    }
}

/// What a finished whole-folder refresh hands to whoever waited for it: the
/// stored proof itself, which names its job, attempt, publication and check.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefreshReceipt {
    pub proof: Reconciliation,
}

/// Whether watching may vouch for this folder at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatchEvidence {
    Off,
    /// Watching prompts scans but cannot prove that it missed nothing.
    Polled,
    /// The watcher's report decides.
    Native,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttemptOutcome {
    Succeeded,
    Failed,
    Canceled,
}

/// The newest finished attempt to reconcile the folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceAttempt {
    /// Absent for local work that has no service job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<Sha256Digest>,
    /// Which attempt of that job finished. Absent once the service no longer
    /// keeps the job's own record, only this outcome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<u32>,
    pub outcome: AttemptOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publication: Option<RevisionToken>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<FailureCode>,
}

/// One coherent sample of the service's jobs and watcher for a folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceObservation {
    pub observed_unix_ms: u64,
    pub watch: WatchEvidence,
    /// The registered watch configuration now in force.
    pub configuration_epoch: u64,
    /// The running watcher's report for the configuration now in force.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading: Option<WatchReading>,
    /// A notice or request, buffered or durable, that no completed job covers.
    pub pending: bool,
    pub paused: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<RefreshJob>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<SourceAttempt>,
}

impl SourceObservation {
    /// What is left of this sample, given the watcher's report at this moment.
    /// A reader applies it at delivery, so a sample taken before a loss, a new
    /// configuration or a notice never outlives it. Changes that were seen stay
    /// facts; everything that supports `current` has to be reported again.
    pub fn confirmed_by(mut self, now: Option<&WatchReading>) -> Self {
        let Some(sampled) = self.reading.as_mut() else {
            return self;
        };
        match now {
            Some(now) if now.report == sampled.report => {
                // Notices wait in the watcher's queue, or it has gone silent.
                if now.closed != sampled.closed {
                    sampled.closed = None;
                }
            }
            _ => {
                let same = now.filter(|now| now.mark.comparable(&sampled.mark));
                if let Some(now) = same {
                    sampled.mark.changes = sampled.mark.changes.max(now.mark.changes);
                }
                if same.is_none_or(|now| now.mark.gap_epoch != sampled.mark.gap_epoch) {
                    sampled.mark.gap_epoch = None;
                    sampled.roots = None;
                }
                sampled.closed = None;
                self.pending = true;
            }
        }
        self
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.attempt.as_ref().is_none_or(|attempt| {
                attempt.failure.is_none() || attempt.outcome == AttemptOutcome::Failed
            }) && self.active.is_none_or(|job| {
                job.total.is_none_or(|total| job.processed <= total)
                    && job
                        .unpaused_idle_ms
                        .is_none_or(|idle| job.elapsed_ms.is_none_or(|elapsed| idle <= elapsed))
            }),
            "invalid folder observation"
        );
        ensure!(
            serde_json::to_vec(self)?.len() <= MAX_OBSERVATION_BYTES,
            "folder observation exceeds its bound"
        );
        Ok(())
    }
}

/// Everything one answer depends on.
#[derive(Clone, Debug)]
pub struct FreshnessInput {
    pub index_id: Option<IndexId>,
    pub now_unix_ms: u64,
    /// The publication being read, if there is one.
    pub publication: Option<RevisionToken>,
    /// Another publication was already selected when the rest of this evidence
    /// had been collected. The job and watcher may not have reported it yet.
    pub superseded: bool,
    /// Identity of the roots and source policy saved now.
    pub sources: Option<Sha256Digest>,
    pub reconciliation: Option<Reconciliation>,
    pub source: Option<SourceObservation>,
    /// The sample is recent enough to speak for now. An old one still reports
    /// changes and failures, which are facts, but supports nothing else.
    pub live: bool,
    /// The receipt of the refresh this reader waited for, if any.
    pub receipt: Option<RefreshReceipt>,
    /// A measured number of changed files, if one was measured.
    pub changes: Option<u64>,
    /// The caller may see the whole folder, whatever this read selects.
    pub whole_folder: bool,
}

/// Derive one folder's freshness. Evidence that is missing yields `Unknown`.
pub fn derive(input: &FreshnessInput) -> FolderFreshness {
    let source = input.source.as_ref();
    let active = source
        .filter(|_| input.live)
        .and_then(|source| source.active)
        .filter(|job| !source.is_some_and(|s| s.paused) || !job.is_reconcile());
    let (state, reason) = decide(input, source, active.is_some_and(RefreshJob::is_reconcile));
    let dated = input.reconciliation.as_ref().map(|r| r.completed_unix_ms);
    if !input.whole_folder {
        // Anything else would tell this caller about work or files outside what
        // it may read. Only this one bit, and the date it rests on, remains.
        return match (state, dated) {
            (IndexFreshness::Current, Some(checked)) => FolderFreshness {
                state,
                reason: None,
                checked_unix_ms: checked,
                last_reconciled_unix_ms: dated,
                ..FolderFreshness::unavailable(
                    input.index_id,
                    FreshnessCoverage::Selection,
                    input.now_unix_ms,
                )
            },
            _ => FolderFreshness::unavailable(
                input.index_id,
                FreshnessCoverage::Selection,
                input.now_unix_ms,
            ),
        };
    }
    FolderFreshness {
        index_id: input.index_id,
        describes: FreshnessCoverage::Folder,
        state,
        reason,
        checked_unix_ms: match state {
            IndexFreshness::Current => dated.unwrap_or(input.now_unix_ms),
            _ => input.now_unix_ms,
        },
        last_reconciled_unix_ms: dated,
        changes: input
            .changes
            .filter(|_| state == IndexFreshness::ChangesDetected),
        job: active,
        failure: source
            .and_then(|source| source.attempt.as_ref())
            .and_then(|attempt| attempt.failure),
    }
}

fn decide(
    input: &FreshnessInput,
    source: Option<&SourceObservation>,
    refreshing: bool,
) -> (IndexFreshness, Option<FreshnessReason>) {
    use FreshnessReason as Reason;
    use IndexFreshness as State;

    let unknown = |reason| (State::Unknown, Some(reason));
    let never = input.publication.is_none() || input.reconciliation.is_none();
    if refreshing {
        return (State::Refreshing, never.then_some(Reason::NeverIndexed));
    }
    // What is known about changes and attempts belongs to the newer one.
    if input.superseded {
        return unknown(Reason::ReconciliationInterrupted);
    }
    let (Some(publication), Some(proof)) = (input.publication, &input.reconciliation) else {
        return unknown(Reason::NeverIndexed);
    };
    let Some(source) = source else {
        return unknown(Reason::EvidenceUnavailable);
    };
    let failed = source
        .attempt
        .as_ref()
        .and_then(|attempt| match attempt.outcome {
            AttemptOutcome::Succeeded => None,
            AttemptOutcome::Failed => Some(Reason::ReconciliationFailed),
            AttemptOutcome::Canceled => Some(Reason::ReconciliationInterrupted),
        });
    let paused = source.pending && source.paused;
    let watch_limit = watch_limit(source, proof);
    // A scan accounts for what was saved before it began. A notice taken up
    // after the scan's opening report may be about a later change.
    if changed_after(source, proof) {
        let reason = failed
            .or(watch_limit.filter(|reason| *reason != Reason::ReconciliationPending))
            .or(paused.then_some(Reason::Paused))
            .or((proof.in_use_files > 0).then_some(Reason::FilesInUse));
        return (State::ChangesDetected, reason);
    }
    if let Some(failed) = failed {
        return unknown(failed);
    }
    if input.sources != Some(proof.sources) {
        return unknown(Reason::ReconciliationPending);
    }
    if proof.publication != publication {
        return unknown(Reason::ReconciliationInterrupted);
    }
    if !input.live {
        return unknown(Reason::EvidenceUnavailable);
    }
    if paused {
        return unknown(Reason::Paused);
    }
    // A known request, or a job whose success names another scan, leaves
    // something outstanding whatever else holds.
    if source.pending || !settled(source, proof) {
        return unknown(
            watch_limit
                .filter(|reason| *reason == Reason::WatchGap)
                .unwrap_or(Reason::ReconciliationPending),
        );
    }
    // Held files prevent reporting `current`, including with a refresh receipt,
    // polling, or watching off.
    if proof.in_use_files > 0 {
        return unknown(Reason::FilesInUse);
    }
    let Some(limit) = watch_limit else {
        return (State::Current, None);
    };
    let waited = input
        .receipt
        .as_ref()
        .is_some_and(|receipt| receipt.proof == *proof);
    if waited && dated_check_holds(source, proof) {
        return (State::Current, Some(limit));
    }
    unknown(limit)
}

/// Whether the completed check is itself the evidence for the reader that
/// waited for it. That needs known roots, and watching that could not have
/// vouched for the folder at any time since the scan began. Where native
/// watching began and then ended, the end is a known gap.
fn dated_check_holds(source: &SourceObservation, proof: &Reconciliation) -> bool {
    proof.roots.is_some()
        && source.watch != WatchEvidence::Native
        && match proof.watch {
            Some(opening) => {
                opening.mode == source.watch
                    && opening.configuration_epoch == source.configuration_epoch
            }
            // Local work has no service and no watcher to lose.
            None => proof.refresh.is_none(),
        }
}

/// The watcher's report from before the scan.
fn opening_mark(proof: &Reconciliation) -> Option<WatchMark> {
    proof.watch.and_then(|opening| opening.mark)
}

fn changed_after(source: &SourceObservation, proof: &Reconciliation) -> bool {
    source
        .reading
        .zip(opening_mark(proof))
        .is_some_and(|(now, then)| now.mark.comparable(&then) && now.mark.changes > then.changes)
}

/// The newest finished attempt is the one that wrote this proof.
fn settled(source: &SourceObservation, proof: &Reconciliation) -> bool {
    match (&source.attempt, proof.refresh) {
        (Some(attempt), Some(refresh)) => {
            attempt.job == Some(refresh.job_id)
                && attempt
                    .attempt
                    .is_none_or(|number| number == refresh.attempt)
                && attempt.outcome == AttemptOutcome::Succeeded
                && attempt.publication == Some(proof.publication)
        }
        (None, None) => true,
        _ => false,
    }
}

/// Why watching cannot vouch for the time since the scan began.
fn watch_limit(source: &SourceObservation, proof: &Reconciliation) -> Option<FreshnessReason> {
    match source.watch {
        WatchEvidence::Off => return Some(FreshnessReason::Unwatched),
        WatchEvidence::Polled => return Some(FreshnessReason::Polled),
        WatchEvidence::Native => {}
    }
    let unbroken = source
        .reading
        .zip(opening_mark(proof))
        .filter(|(now, then)| {
            now.mark.unbroken(then) && now.roots.is_some() && now.roots == proof.roots
        });
    let Some((reading, _)) = unbroken else {
        return Some(FreshnessReason::WatchGap);
    };
    // The watcher has not yet emptied its queue since the scan ended.
    let closed = proof.refresh.map(|refresh| refresh.job_id);
    (closed.is_none() || reading.closed != closed).then_some(FreshnessReason::ReconciliationPending)
}

#[cfg(test)]
mod tests;
