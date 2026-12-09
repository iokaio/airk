// SPDX-License-Identifier: Apache-2.0
//! Bounded content-free process diagnostics; log records are not indexed evidence.
use crate::identity::{Incarnation, Sha256Digest};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LogKind {
    ServiceStarted,
    ShutdownRequested,
    IdleExit,
    SignalExit,
    ServiceStopped,
    ServiceFailed,
    PreviousInstanceEndedWithoutRecord,
    ControlFailed,
    ControlCapacity,
    PeerRejected,
    ConnectionFailed,
    WorkerFailed,
    JobFailed,
    WorkerStopped,
    ModelFailed,
    ModelRecovery,
    ModelStopped,
    SourceWorkerFailed,
    SourceTraversalUnavailable,
    SourceTraversalRecovered,
    SourceProjectRemoved,
    ProjectRemovalCompleted,
    ProjectRemovalFailed,
    MetadataUnavailable,
    RecordsDropped,
}
/// An earlier instance disappeared without recording a terminal outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreviousServiceExit {
    #[schemars(with = "String")]
    pub instance: Incarnation,
    /// Absent for a predecessor that did not record its process identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_id: Option<u32>,
    pub last_log_unix_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_status: Option<u32>,
}

/// The process identity attached by the resident service's log writer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResidentProcess {
    pub process_id: u32,
    /// Windows creation FILETIME, high word first, kept exact in JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub windows_created: Option<WindowsCreationTime>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WindowsCreationTime {
    pub high: u32,
    pub low: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LogRecord {
    pub schema: u32,
    #[schemars(with = "String")]
    pub instance: Incarnation,
    pub observed_unix_ms: u64,
    pub kind: LogKind,
    #[schemars(with = "Option<String>")]
    pub project: Option<Sha256Digest>,
    #[schemars(with = "Option<String>")]
    pub job: Option<Sha256Digest>,
    pub count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process: Option<ResidentProcess>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_exit: Option<PreviousServiceExit>,
}
impl LogRecord {
    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.schema == 1
                && self.count > 0
                && (self.kind == LogKind::RecordsDropped || self.count == 1)
                && (self.job.is_none() || self.project.is_some()),
            "invalid diagnostic log record"
        );
        anyhow::ensure!(
            self.code.as_ref().is_none_or(|code| !code.is_empty()
                && code.len() <= 128
                && code
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')),
            "invalid diagnostic failure code"
        );
        ensure!(
            self.process.is_none_or(|process| process.process_id != 0)
                && self.message.as_ref().is_none_or(|message| {
                    !message.is_empty()
                        && message.len() <= 160
                        && !message.chars().any(char::is_control)
                }),
            "invalid diagnostic process or message"
        );
        match self.kind {
            LogKind::ServiceFailed => ensure!(
                self.process.is_some()
                    && self.code.is_some()
                    && self.message.is_some()
                    && self.previous_exit.is_none()
                    && self.project.is_none(),
                "invalid terminal failure log record"
            ),
            LogKind::PreviousInstanceEndedWithoutRecord => ensure!(
                self.previous_exit
                    .is_some_and(|exit| match exit.process_id {
                        Some(pid) => pid != 0,
                        None => exit.exit_status.is_none(),
                    })
                    && self.process.is_none()
                    && self.project.is_none()
                    && self.message.is_none(),
                "invalid previous service exit log record"
            ),
            _ => ensure!(
                self.previous_exit.is_none() && self.message.is_none(),
                "unexpected exit detail"
            ),
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogPage {
    pub schema: u32,
    /// Oldest first within the bounded recent selection. Always cached records.
    pub records: Vec<LogRecord>,
    pub stored_bytes: u64,
    pub malformed_records: u32,
    pub tail_truncated: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogTelemetry {
    pub available: bool,
    pub dropped_records: u64,
    pub write_failures: u64,
}

/// One bounded read for the project binding already carried by diagnostic jobs.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScopedLogRequest {
    #[schemars(with = "String")]
    pub project: Sha256Digest,
    pub limit: usize,
}

impl ScopedLogRequest {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (1..=32).contains(&self.limit),
            "invalid diagnostic log page bound"
        );
        Ok(())
    }
}

/// Project-only diagnostics. The owner-wide ring counters are deliberately absent.
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScopedLogPage {
    pub schema: u32,
    #[schemars(with = "String")]
    pub project: Sha256Digest,
    pub records: Vec<LogRecord>,
    pub tail_truncated: bool,
}

/// The largest retained log record (U86; moved from `airk-cli`).
pub const MAX_RECORD_BYTES: usize = 768;

/// Add one retained file's tail to `page`, newest record first. Files are
/// read newest first; `started_mid_file` is true when the read began after
/// the file's start. Returns `true` once `limit` records are held (U86).
pub fn read_tail(page: &mut LogPage, bytes: &[u8], started_mid_file: bool, limit: usize) -> bool {
    read_tail_for(page, bytes, started_mid_file, limit, None)
}

/// Filter by the admitted binding before the result limit consumes a record.
pub fn read_tail_for(
    page: &mut LogPage,
    bytes: &[u8],
    started_mid_file: bool,
    limit: usize,
    project: Option<Sha256Digest>,
) -> bool {
    let start = u64::from(started_mid_file);
    let complete_tail = bytes.last() == Some(&b'\n');
    page.tail_truncated |= start > 0 || !complete_tail;
    let mut lines: Vec<_> = bytes.split(|byte| *byte == b'\n').collect();
    if start > 0 && !lines.is_empty() {
        lines.remove(0);
    }
    if !lines.is_empty() {
        lines.pop();
    } // empty terminator or unfinished last record
    for line in lines.into_iter().rev() {
        if line.len() > MAX_RECORD_BYTES {
            page.malformed_records += 1;
            continue;
        }
        match serde_json::from_slice::<LogRecord>(line) {
            Ok(mut record) if record.validate().is_ok() => {
                if project.is_none() || record.project == project {
                    if project.is_some() {
                        record.process = None;
                    }
                    page.records.push(record);
                }
            }
            _ => page.malformed_records += 1,
        }
        if page.records.len() == limit {
            // The recent page cannot certify that older records were absent.
            page.tail_truncated = true;
            break;
        }
    }
    page.records.len() == limit
}

/// Put the records oldest first and hold the page to its encoded bound (U86).
pub fn finish(mut page: LogPage, output_bytes: usize) -> Result<LogPage> {
    page.records.reverse();
    ensure!(
        serde_json::to_vec(&page)?.len() <= output_bytes,
        "diagnostic log page exceeds bound"
    );
    Ok(page)
}

/// The text form of a recent page (U86; moved from `airk-cli`).
pub fn render(page: &LogPage) -> Result<String> {
    let mut text = format!(
        "Cached AIRK process log; not index freshness.\nStored bytes: {}; malformed records: {}; tail limited/incomplete: {}\n",
        page.stored_bytes, page.malformed_records, page.tail_truncated
    );
    ensure!(
        page.schema == 1 && page.records.len() <= 32,
        "invalid diagnostic log page"
    );
    for record in &page.records {
        record.validate()?;
        text.push_str(&format!(
            "{} {} {:?} count={}",
            record.observed_unix_ms, record.instance, record.kind, record.count
        ));
        if let Some(project) = record.project {
            text.push_str(&format!(" project={project}"));
        }
        if let Some(job) = record.job {
            text.push_str(&format!(" job={job}"));
        }
        if let Some(code) = &record.code {
            text.push_str(&format!(" code={code}"));
        }
        if let Some(process) = record.process {
            text.push_str(&format!(" pid={}", process.process_id));
        }
        if let Some(message) = &record.message {
            text.push_str(&format!(" message={message}"));
        }
        if let Some(exit) = record.previous_exit {
            text.push_str(&format!(" {exit}"));
        }
        text.push('\n');
    }
    ensure!(text.len() <= 48 << 10, "diagnostic summary exceeds bound");
    Ok(text)
}

impl std::fmt::Display for PreviousServiceExit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "Previous instance ended without a record (instance {}, PID ",
            self.instance
        )?;
        match self.process_id {
            Some(pid) => write!(formatter, "{pid}")?,
            None => formatter.write_str("unavailable")?,
        }
        write!(
            formatter,
            ", last log {} ms since Unix epoch, exit status ",
            self.last_log_unix_ms
        )?;
        match self.exit_status {
            Some(status) => write!(formatter, "{status})"),
            None => formatter.write_str("unavailable)"),
        }
    }
}

/// The summary ring's folder and its ownership record, beside the control
/// root (U86/U89; moved from `airk-cli`).
pub const LOG_DIRECTORY: &str = "logs-1.4";
pub const LOG_OWNER: &str = "logs-1.4.owner.json";
/// The raw job-error ring's folder and its ownership record.
pub const RAW_LOG_DIRECTORY: &str = "job-errors-1";
pub const RAW_LOG_OWNER: &str = "job-errors-1.owner.json";
/// Ring files, newest first.
pub const LOG_FILES: [&str; 21] = [
    "current.jsonl",
    "previous-1.jsonl",
    "previous-2.jsonl",
    "previous-3.jsonl",
    "previous-4.jsonl",
    "previous-5.jsonl",
    "previous-6.jsonl",
    "previous-7.jsonl",
    "previous-8.jsonl",
    "previous-9.jsonl",
    "previous-10.jsonl",
    "previous-11.jsonl",
    "previous-12.jsonl",
    "previous-13.jsonl",
    "previous-14.jsonl",
    "previous-15.jsonl",
    "previous-16.jsonl",
    "previous-17.jsonl",
    "previous-18.jsonl",
    "previous-19.jsonl",
    "previous-20.jsonl",
];
/// The largest ring file.
pub const MAX_LOG_FILE_BYTES: u64 = 10_000_000;
/// The retention high-water mark of a ring.
pub const MAX_RETAINED_LOG_BYTES: u64 = 200_000_000;
/// How much of the newest files a recent page reads.
pub const RECENT_READ_BYTES: usize = 64 << 10;

/// The ownership digest a ring's owner record holds: the control root's
/// canonical location (U86; moved from `airk-cli`).
pub fn owner_digest(canonical_root: &std::path::Path) -> Sha256Digest {
    crate::identity::framed_digest(
        b"airk-diagnostic-log-owner/1.4",
        &[canonical_root.as_os_str().as_encoded_bytes()],
    )
}
