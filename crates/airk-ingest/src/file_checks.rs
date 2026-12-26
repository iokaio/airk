// SPDX-License-Identifier: Apache-2.0
//! Which files an automatic check opens (Decision 186).
//!
//! A scan that is given [`FileChecks`] reads the size, modified time, change
//! time and native identity of every file it opens, from the opened file,
//! before and after its content. Two reliable readings that differ, or a
//! reliable identity of the reopened path that differs, end the scan with the
//! source-changed failure: those bytes close no publication. It keeps the
//! values only if both readings are reliable and equal, and if the file's last
//! change is at least [`MARGIN_NS`] older than the start of the check.
//! Otherwise it keeps none, so that the next check opens the file again.
//!
//! Each kept value is stamped with the digest of the ignore controls that
//! applied to the file (`rules`), taken from the captures of the protected
//! walker that admitted it (`policy_ignore`). In a folder without permanent
//! restrictions that walker walks every root before any document is read;
//! if it withholds a branch or refuses, the scan repeats the walk as the
//! ordinary one, reads every file and keeps no values
//! ([`CheckedFiles::walk_repeated`]). With stored values, a file is not opened
//! only if, under the same [`inputs_digest`], the values read now through the
//! protected source traversal equal the stored ones and the controls equal
//! those of the stored stamp. Its stored entry, or its stored refusal, then
//! stands. Every other file is opened: one with a changed or missing value, one
//! on a file system that `airk_process::file_values::reliable` does not trust,
//! one whose values or controls cannot be read, and every file when the inputs
//! changed.
//!
//! The margin: the coarsest timestamp of a trusted file system is one second
//! (HFS+, and ext file systems with 128-byte inodes). A write after the moment
//! `o` gets a time of at least `o - g - d - s`, where `g` is that granule, `d`
//! the lag of the kernel's coarse clock behind the clock AIRK reads (at most
//! one tick, 16 ms), and `s` a step back of the wall clock small enough to go
//! unnoticed (below [`CLOCK_STEP_NS`], 1 s). Values whose newest time is at
//! least 3 s before the start of the check thus differ from those of any write
//! after it started, however late in the check the file is read.
//!
//! The clock: the check reads the wall clock and a monotonic clock at its
//! start and again at its end. If the wall clock moved [`CLOCK_STEP_NS`] less
//! than the monotonic one, it was set back during the check. A check that left
//! any file unopened then fails with [`ClockStepped`]: its unopened files were
//! judged by a clock now known to be wrong, so it supports no `current`. A
//! check that opened every file keeps no values and no refusals at all.
//!
//! Limit (Decision 186): a program that changes a file and keeps all of these
//! values is noticed only by the next full read.
use airk_core::identity::{Sha256Digest, framed_digest};
pub use airk_process::file_values::{FileValues, IDENTITY_BYTES, Observation};
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs::File,
    path::{Path, PathBuf},
};

/// What locates the global git configuration: the running process's, or one
/// that a test sets. The walker reads nothing else of the environment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Environment {
    /// The base of global patterns, as the ordinary walk anchors them.
    pub current_dir: Option<PathBuf>,
    pub home: Option<PathBuf>,
    pub git_config_global: Option<OsString>,
    pub git_config_system: Option<OsString>,
    pub xdg_config_home: Option<OsString>,
}

impl Environment {
    /// The running process's.
    pub fn native() -> Self {
        let variable = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
        Self {
            current_dir: std::env::current_dir().ok(),
            home: home(),
            git_config_global: variable("GIT_CONFIG_GLOBAL"),
            git_config_system: variable("GIT_CONFIG_SYSTEM"),
            xdg_config_home: variable("XDG_CONFIG_HOME"),
        }
    }
}

#[allow(deprecated)]
fn home() -> Option<PathBuf> {
    std::env::home_dir()
}

/// How much older than the start of the check a file's newest time must be for
/// its values to be kept.
pub const MARGIN_NS: i64 = 3_000_000_000;
/// How far the wall clock may fall behind the monotonic one during a check
/// before the check counts it as set back.
pub const CLOCK_STEP_NS: i64 = 1_000_000_000;
/// Longest refusal reason that is reported or kept; a longer one is cut at a
/// character.
pub const MAX_REASON_BYTES: usize = 1024;
/// Refusals one check remembers, and the bytes of their paths and reasons.
/// Refused files beyond either bound are reported as usual and opened again
/// by the next check.
pub const MAX_REMEMBERED_REFUSALS: usize = 100_000;
pub const MAX_REMEMBERED_REFUSAL_BYTES: usize = 32 * 1024 * 1024;

/// The bounds of the refusals one check remembers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefusalLimits {
    pub files: usize,
    /// Bytes of their paths and reasons.
    pub bytes: usize,
}

impl Default for RefusalLimits {
    fn default() -> Self {
        Self {
            files: MAX_REMEMBERED_REFUSALS,
            bytes: MAX_REMEMBERED_REFUSAL_BYTES,
        }
    }
}

/// Reads file values and the clocks. Tests supply their own.
pub trait ValueSource {
    /// The values of an opened file; `path` names it, for test sources.
    fn file(&mut self, file: &File, path: &Path) -> Observation;
    /// Nanoseconds since the Unix epoch.
    fn now_unix_ns(&mut self) -> i64;
    /// Nanoseconds of a monotonic clock since an arbitrary start.
    fn elapsed_ns(&mut self) -> i64;
}

/// The values of the running system. A value that cannot be read counts as
/// unreliable, so the file is opened.
#[derive(Debug)]
pub struct NativeValues {
    observer: airk_process::file_values::Observer,
    origin: std::time::Instant,
}

impl Default for NativeValues {
    fn default() -> Self {
        Self::since(std::time::Instant::now())
    }
}

impl NativeValues {
    /// Values whose monotonic clock counts from `origin`, so that a caller can
    /// compare its readings across checks.
    pub fn since(origin: std::time::Instant) -> Self {
        Self {
            observer: Default::default(),
            origin,
        }
    }
}

impl ValueSource for NativeValues {
    fn file(&mut self, file: &File, _path: &Path) -> Observation {
        self.observer.file(file).unwrap_or(Observation::Unreliable)
    }
    fn now_unix_ns(&mut self) -> i64 {
        match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            Ok(after) => i64::try_from(after.as_nanos()).unwrap_or(i64::MAX),
            Err(before) => i64::try_from(before.duration().as_nanos()).map_or(i64::MIN, |ns| -ns),
        }
    }
    fn elapsed_ns(&mut self) -> i64 {
        i64::try_from(self.origin.elapsed().as_nanos()).unwrap_or(i64::MAX)
    }
}

/// Why indexing refused a file it opened, among the refusals a check
/// remembers. Only a typed refusal that the bytes alone decide is one: a file
/// that is not text that any adapter reads. A scan budget, a read error, an
/// extraction limit and any other extraction failure are reported again by the
/// next check, which opens the file; a refusal by name or size needs no open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RefusalCause {
    /// Not text that any adapter reads; counted as an omitted file.
    Format,
}

impl RefusalCause {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Format => "format",
        }
    }
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "format" => Some(Self::Format),
            _ => None,
        }
    }
    /// The code of the skip report, as when the file was opened.
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::Format => "extraction_failed",
        }
    }
}

/// A file's values with the digest of the ignore controls that applied to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    pub values: FileValues,
    pub rules: Sha256Digest,
}

/// A file that indexing refused, with its stamp when it was opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub cause: RefusalCause,
    pub reason: String,
    pub stamp: FileStamp,
}

/// Stored values that a check may leave files unopened by.
pub struct Stored<'a> {
    /// The inputs the stored values and refusals were taken under.
    pub inputs: Sha256Digest,
    /// Stamps of files with an index entry.
    pub entries: &'a BTreeMap<String, FileStamp>,
    /// Files without an index entry that indexing refused.
    pub refused: &'a BTreeMap<String, Refusal>,
}

/// Stored refusals that a scan may consult only when a file cannot be opened
/// because another program holds it. Unlike [`Stored`], this never leaves a
/// readable file unopened, so full reads still open every readable file.
pub struct StoredRefusals<'a> {
    /// The inputs the stored refusals were taken under.
    pub inputs: Sha256Digest,
    /// Files without an index entry that indexing previously refused.
    pub refused: &'a BTreeMap<String, Refusal>,
}

/// What a scan does with file values.
pub struct FileChecks<'a> {
    pub values: &'a mut dyn ValueSource,
    /// `None` opens every file: a full read.
    pub stored: Option<Stored<'a>>,
    /// Stored refusals consulted only when a file is held in use, including on
    /// full reads (explicit refresh, first check after restart, daily full
    /// read). Never leaves a readable file unopened.
    pub held_refusals: Option<StoredRefusals<'a>>,
    /// What locates the global git configuration, normally
    /// [`Environment::native`].
    pub environment: Environment,
    pub limits: RefusalLimits,
    /// The wall and monotonic clocks, in nanoseconds, that the caller read
    /// from `values` at the start of the check. The scan then measures from
    /// that one reading, so the caller's continuity check and the scan's own
    /// leave no interval between them unobserved. `None` reads them when the
    /// scan starts.
    pub start: Option<(i64, i64)>,
}

/// What a scan with [`FileChecks`] observed, for its caller to store.
#[derive(Clone, Debug, Default)]
pub struct CheckedFiles {
    /// The digest of this scan's inputs.
    pub inputs: Option<Sha256Digest>,
    /// Every file this scan opened that it indexed or reused, and the stamp to
    /// keep for it; `None` keeps none.
    pub opened: BTreeMap<String, Option<FileStamp>>,
    /// Refused files to remember: those this scan opened and those it left
    /// unopened, within `limits`.
    pub refused: BTreeMap<String, Refusal>,
    pub limits: RefusalLimits,
    /// Bytes of the paths and reasons in `refused`.
    pub refused_bytes: usize,
    /// Refusals that did not fit the bounds; reported, not remembered.
    pub refusals_withheld: usize,
    /// Files whose content this scan read, and files it left unopened.
    pub opened_files: usize,
    pub unopened_files: usize,
    /// Metadata probes of files that stored values might leave unopened.
    pub probes: usize,
    /// The protected walk withheld a branch or refused, so the walk was
    /// repeated as the ordinary one and no values were kept.
    pub walk_repeated: bool,
    /// The wall clock was set back during the check: nothing is kept.
    pub clock_stepped: bool,
}

impl CheckedFiles {
    /// Remember one refusal within the bounds; count it otherwise.
    pub(crate) fn remember(&mut self, path: String, refusal: Refusal) {
        let bytes = path.len() + refusal.reason.len();
        let replaced = self
            .refused
            .get(&path)
            .map_or(0, |old| path.len() + old.reason.len());
        let total = self.refused_bytes - replaced + bytes;
        if (replaced == 0 && self.refused.len() >= self.limits.files) || total > self.limits.bytes {
            self.refusals_withheld += 1;
            return;
        }
        self.refused_bytes = total;
        self.refused.insert(path, refusal);
    }

    /// After a check whose clock was set back: keep nothing.
    pub(crate) fn distrust(&mut self) {
        self.clock_stepped = true;
        for kept in self.opened.values_mut() {
            *kept = None;
        }
        self.refusals_withheld += self.refused.len();
        self.refused.clear();
        self.refused_bytes = 0;
    }
}

/// A check that left files unopened saw its wall clock set back: the scan
/// fails, so that its result cannot make the index `current`.
#[derive(Debug)]
pub struct ClockStepped;

impl std::fmt::Display for ClockStepped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the clock was set back during the scan; retry indexing")
    }
}

impl std::error::Error for ClockStepped {}

/// The wall and monotonic clocks at the start of a check.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Started {
    pub unix_ns: i64,
    monotonic_ns: i64,
}

impl Started {
    pub(crate) fn now(values: &mut dyn ValueSource) -> Self {
        Self::at((values.now_unix_ns(), values.elapsed_ns()))
    }

    /// The readings a caller took from the same values.
    pub(crate) fn at((unix_ns, monotonic_ns): (i64, i64)) -> Self {
        Self {
            unix_ns,
            monotonic_ns,
        }
    }

    /// Whether the wall clock was set back since the start.
    pub(crate) fn stepped_back(&self, values: &mut dyn ValueSource) -> bool {
        let wall = values.now_unix_ns().saturating_sub(self.unix_ns);
        let monotonic = values.elapsed_ns().saturating_sub(self.monotonic_ns);
        wall < monotonic.saturating_sub(CLOCK_STEP_NS)
    }
}

/// The values to keep from two readings of one opened file, taken before and
/// after its content. `started_ns` is the wall clock at the start of the check.
pub fn settle(before: Observation, after: Observation, started_ns: i64) -> Option<FileValues> {
    let (Observation::Reliable(before), Observation::Reliable(after)) = (before, after) else {
        return None;
    };
    let newest = after.modified_ns.max(after.changed_ns);
    (before == after && started_ns.checked_sub(newest)? >= MARGIN_NS).then_some(after)
}

/// Whether a file may stay unopened: its values now are reliable and equal the
/// stored ones, and so are the controls that apply to it.
pub fn unchanged(
    stored: Option<&FileStamp>,
    now: Observation,
    rules: Option<&Sha256Digest>,
) -> bool {
    matches!(
        (stored, now, rules),
        (Some(stored), Observation::Reliable(now), Some(rules))
            if stored.values == now && stored.rules == *rules
    )
}

/// The digest of every input of a file's entry other than its own bytes, path
/// and root: the extractor version, the extraction policy (with its profile,
/// detail and rules), the adapter registry of this build, and the declared
/// header configurations as captured. The source policy decides only whether a
/// file is visited, and every check applies it again; the ignore controls are
/// in each file's stamp (`ProtectedIgnore::rules_of`).
pub fn inputs_digest(
    policy: &crate::adapters::profile::ExtractionPolicy,
    registry: &crate::adapters::registry::AdapterRegistry,
    captured: &BTreeMap<String, Vec<u8>>,
) -> Result<Sha256Digest> {
    digest_of(airk_core::EXTRACTOR_VERSION, policy, registry, captured)
}

fn digest_of(
    extractor: &str,
    policy: &crate::adapters::profile::ExtractionPolicy,
    registry: &crate::adapters::registry::AdapterRegistry,
    captured: &BTreeMap<String, Vec<u8>>,
) -> Result<Sha256Digest> {
    let mut fields = vec![
        extractor.as_bytes().to_vec(),
        serde_json::to_vec(policy)?,
        registry.fingerprint()?.as_bytes().to_vec(),
    ];
    for (path, bytes) in captured {
        fields.push(path.as_bytes().to_vec());
        fields.push(Sha256::digest(bytes).to_vec());
    }
    Ok(framed_digest(
        b"airk/file-check-inputs/1",
        &fields.iter().map(Vec::as_slice).collect::<Vec<_>>(),
    ))
}

/// A refusal reason cut to [`MAX_REASON_BYTES`] at a character boundary.
pub(crate) fn bounded_reason(reason: &str) -> String {
    let mut end = reason.len().min(MAX_REASON_BYTES);
    while !reason.is_char_boundary(end) {
        end -= 1;
    }
    reason[..end].to_owned()
}

#[cfg(test)]
mod tests;
