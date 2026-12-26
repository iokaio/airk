// SPDX-License-Identifier: Apache-2.0
//! File checks: the rules alone, then scans of a folder with injected file
//! values and clock.
use super::*;

const SECOND: i64 = 1_000_000_000;

fn values(size: u64, modified_s: i64, changed_s: i64, file: u8) -> FileValues {
    FileValues {
        size,
        modified_ns: modified_s * SECOND,
        changed_ns: changed_s * SECOND,
        identity: [file; IDENTITY_BYTES],
    }
}

#[test]
fn values_are_kept_only_if_both_readings_agree_and_are_old_enough() {
    let file = values(10, 100, 100, 1);
    let reliable = Observation::Reliable(file);
    // Opened 3 s after the newest time: kept.
    assert_eq!(settle(reliable, reliable, 103 * SECOND), Some(file));
    // A change inside the margin, by either time.
    assert_eq!(settle(reliable, reliable, 103 * SECOND - 1), None);
    let changed_later = values(10, 100, 101, 1);
    assert_eq!(
        settle(
            Observation::Reliable(changed_later),
            Observation::Reliable(changed_later),
            103 * SECOND
        ),
        None
    );
    // A change during the read, of any one value.
    for during in [
        values(11, 100, 100, 1),
        values(10, 99, 100, 1),
        values(10, 100, 99, 1),
        values(10, 100, 100, 2),
    ] {
        assert_eq!(
            settle(reliable, Observation::Reliable(during), 200 * SECOND),
            None,
            "{during:?}"
        );
    }
    // An unreliable reading at either end.
    assert_eq!(
        settle(Observation::Unreliable, reliable, 200 * SECOND),
        None
    );
    assert_eq!(
        settle(reliable, Observation::Unreliable, 200 * SECOND),
        None
    );
    // A file time in the future of the clock.
    assert_eq!(settle(reliable, reliable, 50 * SECOND), None);
    assert_eq!(settle(reliable, reliable, i64::MIN), None, "no overflow");
}

fn stamp(values: FileValues, rules: u8) -> FileStamp {
    FileStamp {
        values,
        rules: Sha256Digest::from_bytes([rules; 32]),
    }
}

#[test]
fn a_file_stays_unopened_only_with_equal_values_and_controls() {
    let stored = stamp(values(10, 100, 100, 1), 7);
    let rules = Sha256Digest::from_bytes([7; 32]);
    let now = Observation::Reliable;
    assert!(unchanged(Some(&stored), now(stored.values), Some(&rules)));
    assert!(
        !unchanged(None, now(stored.values), Some(&rules)),
        "missing"
    );
    assert!(
        !unchanged(Some(&stored), Observation::Unreliable, Some(&rules)),
        "unreliable"
    );
    assert!(
        !unchanged(
            Some(&stored),
            now(stored.values),
            Some(&Sha256Digest::from_bytes([8; 32]))
        ),
        "an ignore control changed"
    );
    assert!(
        !unchanged(Some(&stored), now(stored.values), None),
        "the controls cannot be compared"
    );
    for changed in [
        values(11, 100, 100, 1),
        // An edit that keeps the size and the modified time.
        values(10, 100, 105, 1),
        values(10, 101, 100, 1),
        // A file replaced under the same name.
        values(10, 100, 100, 2),
    ] {
        assert!(
            !unchanged(Some(&stored), now(changed), Some(&rules)),
            "{changed:?}"
        );
    }
}

#[test]
fn every_input_other_than_the_bytes_changes_the_digest() -> Result<()> {
    let registry = crate::adapters::registry::AdapterRegistry::baseline();
    let policy = crate::adapters::profile::ExtractionPolicy {
        retained_profile: None,
        legacy_fallback_detail: None,
        detail: None,
        version: 1,
        rules: vec![],
    };
    let none = BTreeMap::new();
    let base = inputs_digest(&policy, &registry, &none)?;
    assert_eq!(base, inputs_digest(&policy, &registry, &none)?, "stable");
    assert_ne!(
        base,
        digest_of("native-facts/0", &policy, &registry, &none)?,
        "the extractor version"
    );
    let detailed = crate::adapters::profile::ExtractionPolicy {
        detail: Some(airk_core::extraction::IndexDetail::Essential),
        ..policy.clone()
    };
    assert_ne!(base, inputs_digest(&detailed, &registry, &none)?, "profile");
    let configured = BTreeMap::from([("compile_commands.json".to_owned(), b"[]".to_vec())]);
    let header = inputs_digest(&policy, &registry, &configured)?;
    assert_ne!(base, header, "a header configuration");
    let edited = BTreeMap::from([("compile_commands.json".to_owned(), b"[ ]".to_vec())]);
    assert_ne!(
        header,
        inputs_digest(&policy, &registry, &edited)?,
        "its content"
    );
    let mut extended = registry.clone();
    extended.register_compound_suffix(".t06d.test", "text")?;
    assert_eq!(registry.fingerprint()?, registry.clone().fingerprint()?);
    assert_ne!(
        base,
        inputs_digest(&policy, &extended, &none)?,
        "the registry of the build"
    );
    Ok(())
}

#[test]
fn only_a_format_refusal_has_a_cause_and_reasons_are_bounded() {
    assert_eq!(RefusalCause::parse("format"), Some(RefusalCause::Format));
    assert_eq!(RefusalCause::Format.as_str(), "format");
    for other in ["limit", "content", "budget", ""] {
        assert_eq!(RefusalCause::parse(other), None, "{other}");
    }
    let long = "é".repeat(MAX_REASON_BYTES);
    let cut = bounded_reason(&long);
    assert!(cut.len() <= MAX_REASON_BYTES && long.starts_with(&cut));
    assert_eq!(cut.len(), MAX_REASON_BYTES, "1024 bytes are 512 characters");
    assert_eq!(bounded_reason("short"), "short");
}

#[test]
fn refusals_are_remembered_within_both_bounds() {
    let mut checked = CheckedFiles {
        limits: RefusalLimits {
            files: 2,
            bytes: 20,
        },
        ..Default::default()
    };
    let refusal = |reason: &str| Refusal {
        cause: RefusalCause::Format,
        reason: reason.into(),
        stamp: stamp(values(1, 1, 1, 1), 1),
    };
    // 5 + 4 bytes, then 5 + 4 more.
    checked.remember("a.bin".into(), refusal("NUL!"));
    checked.remember("b.bin".into(), refusal("NUL!"));
    assert_eq!((checked.refused.len(), checked.refused_bytes), (2, 18));
    // The third file passes the count bound.
    checked.remember("c.bin".into(), refusal("x"));
    // A remembered file may be replaced, within the byte bound only.
    checked.remember("a.bin".into(), refusal("NUL!!!"));
    assert_eq!(checked.refused_bytes, 20);
    checked.remember("a.bin".into(), refusal("NUL!!!!"));
    assert_eq!(
        (
            checked.refused.keys().cloned().collect::<Vec<_>>(),
            checked.refused["a.bin"].reason.as_str(),
            checked.refused_bytes,
            checked.refusals_withheld
        ),
        (
            vec!["a.bin".to_owned(), "b.bin".to_owned()],
            "NUL!!!",
            20,
            2
        )
    );
    checked
        .opened
        .insert("d.txt".into(), Some(stamp(values(1, 1, 1, 2), 1)));
    checked.distrust();
    assert!(checked.clock_stepped && checked.refused.is_empty());
    assert_eq!(checked.opened["d.txt"], None);
    assert_eq!((checked.refused_bytes, checked.refusals_withheld), (0, 4));
}

// Scans of a real folder whose file values and clocks come from `Fake`. Every
// expected list below is written by hand from the fixture.

use crate::adapters::profile::{ExtractionPolicy, RuleMatch, SelectionRule};
use airk_core::{Artifact, ArtifactRef, Snapshot, extraction::ExtractionProfile};
use std::{collections::VecDeque, fs, path::PathBuf};

/// The clock at the start of every check unless a test sets another.
const NOW_S: i64 = 1_000;
/// Bytes that are not text: refused for their format.
const BINARY: &[u8] = &[0xd0, 0xcf, 0x11, 0xe0, 0x00];

/// File values and clocks that a test sets. A reading of an opened file takes
/// the next scripted value of its path, if any, else the path's values.
#[derive(Default)]
struct Fake {
    /// The wall clock at the start of a check.
    now: i64,
    /// How far the wall clock and the monotonic clock have moved at every
    /// later reading within a check; `None` keeps both where they started.
    later: Option<(i64, i64)>,
    clock_readings: usize,
    values: BTreeMap<PathBuf, FileValues>,
    script: BTreeMap<PathBuf, VecDeque<FileValues>>,
    readings: BTreeMap<PathBuf, usize>,
    /// When the first path is read, write the second with these bytes.
    rewrite: Option<(PathBuf, PathBuf, Vec<u8>)>,
}

impl ValueSource for Fake {
    fn file(&mut self, _file: &File, path: &Path) -> Observation {
        *self.readings.entry(path.to_path_buf()).or_default() += 1;
        if self
            .rewrite
            .as_ref()
            .is_some_and(|(trigger, _, _)| trigger == path)
            && let Some((_, target, bytes)) = self.rewrite.take()
        {
            fs::write(target, bytes).expect("rewrite a control during the check");
        }
        let scripted = self.script.get_mut(path).and_then(VecDeque::pop_front);
        scripted
            .or_else(|| self.values.get(path).copied())
            .map_or(Observation::Unreliable, Observation::Reliable)
    }
    fn now_unix_ns(&mut self) -> i64 {
        self.clock_readings += 1;
        match self.later {
            Some((wall, _)) if self.clock_readings > 1 => self.now + wall,
            _ => self.now,
        }
    }
    fn elapsed_ns(&mut self) -> i64 {
        match self.later {
            Some((_, monotonic)) if self.clock_readings > 1 => monotonic,
            _ => 0,
        }
    }
}

/// A watched folder and what its index stored, kept as the service keeps it:
/// opened files store the stamps the scan kept, unopened ones keep theirs.
struct Folder {
    _temp: tempfile::TempDir,
    root: PathBuf,
    data: PathBuf,
    environment: Environment,
    limits: RefusalLimits,
    policy: ExtractionPolicy,
    previous: Snapshot,
    inputs: Option<Sha256Digest>,
    entries: BTreeMap<String, FileStamp>,
    refused: BTreeMap<String, Refusal>,
    fake: Fake,
    /// The report and the observed files of the last check.
    report: crate::IndexReport,
    checked: CheckedFiles,
}

/// What one check did.
#[derive(Debug, PartialEq, Eq)]
struct Check {
    /// Files whose content the scan read, with their values.
    opened: Vec<String>,
    indexed: Vec<String>,
    skipped: Vec<(String, String)>,
    omitted: u64,
    removed: usize,
    read: usize,
    unopened: usize,
}

impl Folder {
    fn new() -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let base = temp.path().canonicalize()?;
        let (root, data) = (base.join("source"), base.join("data"));
        fs::create_dir(&root)?;
        fs::create_dir(&data)?;
        // No global git configuration: an empty home and no system file.
        let environment = Environment {
            current_dir: None,
            home: Some(base.join("home")),
            git_config_global: None,
            git_config_system: Some(base.join("no-system-gitconfig").into_os_string()),
            xdg_config_home: None,
        };
        Ok(Self {
            _temp: temp,
            previous: Snapshot::empty(root.to_string_lossy().into_owned()),
            root,
            data,
            environment,
            limits: RefusalLimits::default(),
            policy: ExtractionPolicy {
                retained_profile: None,
                legacy_fallback_detail: None,
                detail: None,
                version: 1,
                rules: vec![],
            },
            inputs: None,
            entries: BTreeMap::new(),
            refused: BTreeMap::new(),
            fake: Fake {
                now: NOW_S * SECOND,
                ..Fake::default()
            },
            report: Default::default(),
            checked: Default::default(),
        })
    }

    /// Write a file whose values are then `now`.
    fn write(&mut self, path: &str, content: impl AsRef<[u8]>, now: FileValues) -> Result<()> {
        fs::write(self.root.join(path), content)?;
        self.set(path, Some(now));
        Ok(())
    }

    /// The values a path has; `None` is a value AIRK cannot rely on.
    fn set(&mut self, path: &str, now: Option<FileValues>) {
        let native = self.root.join(path);
        match now {
            Some(now) => self.fake.values.insert(native, now),
            None => self.fake.values.remove(&native),
        };
    }

    /// The readings of a path in the next check, in order.
    fn script(&mut self, path: &str, readings: &[FileValues]) {
        self.fake
            .script
            .insert(self.root.join(path), readings.iter().copied().collect());
    }

    /// An automatic check: stored values, once there are any, leave unchanged
    /// files unopened.
    fn check(&mut self) -> Result<Check> {
        self.scan(false)
    }

    /// A full read opens every file.
    fn full_read(&mut self) -> Result<Check> {
        self.scan(true)
    }

    fn scan(&mut self, full: bool) -> Result<Check> {
        self.fake.readings.clear();
        self.fake.clock_readings = 0;
        let stored = match (full, self.inputs) {
            (false, Some(inputs)) => Some(Stored {
                inputs,
                entries: &self.entries,
                refused: &self.refused,
            }),
            _ => None,
        };
        let (snapshot, report, observation) = crate::scan_payloads_with_optional_control_snapshot(
            &self.root,
            &self.data,
            &self.previous,
            &BTreeMap::new(),
            crate::ScanLimits::default(),
            &self.policy,
            false,
            crate::ExtractionExecution::default(),
            None,
            None,
            None,
            Some(FileChecks {
                values: &mut self.fake,
                stored,
                held_refusals: None,
                environment: self.environment.clone(),
                limits: self.limits,
                start: None,
            }),
            |_| Ok(None),
            retain,
        )?;
        let checked = observation.checked.clone();
        let mut entries = BTreeMap::new();
        for path in snapshot.artifacts.keys() {
            let kept = match checked.opened.get(path) {
                Some(kept) => *kept,
                None => self.entries.get(path).copied(),
            };
            if let Some(kept) = kept {
                entries.insert(path.clone(), kept);
            }
        }
        // One reading for a probe; three for a read: before and after the
        // content, and of the reopened path; four for a probe and a read.
        let mut opened = Vec::new();
        let mut probes = 0;
        for (path, readings) in &self.fake.readings {
            assert!(matches!(readings, 1 | 3 | 4), "{path:?}: {readings}");
            probes += usize::from(matches!(readings, 1 | 4));
            if *readings >= 3 {
                opened.push(
                    path.strip_prefix(&self.root)?
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
        opened.sort();
        assert_eq!(checked.opened_files, opened.len());
        assert_eq!(checked.probes, probes);
        let mut skipped: Vec<_> = report
            .skipped
            .iter()
            .map(|file| (file.path.clone(), file.code.clone().unwrap_or_default()))
            .collect();
        skipped.sort();
        let check = Check {
            opened,
            indexed: snapshot.artifacts.keys().cloned().collect(),
            skipped,
            omitted: observation
                .examined
                .get("")
                .map_or(0, |examined| examined.omitted.files()),
            removed: report.removed,
            read: observation.usage.source_read_bytes,
            unopened: checked.unopened_files,
        };
        self.previous = snapshot;
        self.inputs = checked.inputs;
        self.entries = entries;
        self.refused = checked.refused.clone();
        self.report = report;
        self.checked = checked;
        Ok(check)
    }

    fn values(&self) -> BTreeMap<String, FileValues> {
        self.entries
            .iter()
            .map(|(path, stamp)| (path.clone(), stamp.values))
            .collect()
    }
}

/// Keep an artifact as the service does, with the profile it was extracted
/// with; a check may leave only such an entry unopened.
fn retain(
    profile: &ExtractionProfile,
    artifact: &Artifact,
    _bytes: &[u8],
    _payload: Option<&airk_core::extraction::ExtractionPayload>,
) -> Result<Artifact> {
    let mut kept = artifact.clone();
    kept.retained = Some(ArtifactRef {
        legacy_origin: None,
        source_encoding: None,
        payload_encoding: None,
        object: String::new(),
        object_bytes: 0,
        raw_source: false,
        chunks: artifact.chunk_count(),
        extracted_bytes: artifact.extracted_bytes(),
        facts: 0,
        profile: Some(profile.clone()),
        older_extractor: false,
    });
    Ok(kept)
}

fn check(opened: &[&str], indexed: &[&str], read: usize, unopened: usize) -> Check {
    Check {
        opened: opened.iter().map(|path| (*path).into()).collect(),
        indexed: indexed.iter().map(|path| (*path).into()).collect(),
        skipped: vec![],
        omitted: 0,
        removed: 0,
        read,
        unopened,
    }
}

/// Two text files, "Alpha.\n" (7 bytes) and "Beta.\n" (6 bytes), last
/// changed long before the clock, and a first check that reads both.
fn two_files() -> Result<Folder> {
    let mut folder = Folder::new()?;
    folder.write("a.txt", "Alpha.\n", values(7, 100, 100, 1))?;
    folder.write("b.txt", "Beta.\n", values(6, 100, 100, 2))?;
    assert_eq!(
        folder.check()?,
        check(&["a.txt", "b.txt"], &["a.txt", "b.txt"], 13, 0),
        "the first check has no stored values"
    );
    Ok(folder)
}

#[test]
fn nothing_changed_so_no_file_is_opened() -> Result<()> {
    let mut folder = two_files()?;
    assert_eq!(folder.check()?, check(&[], &["a.txt", "b.txt"], 0, 2));
    assert_eq!(folder.check()?, check(&[], &["a.txt", "b.txt"], 0, 2));
    assert_eq!(
        folder.values(),
        BTreeMap::from([
            ("a.txt".into(), values(7, 100, 100, 1)),
            ("b.txt".into(), values(6, 100, 100, 2)),
        ])
    );
    let counts = crate::read_counts::last_here().expect("the check counted its reads");
    assert_eq!((counts.documents.opens, counts.probes), (0, 2));
    Ok(())
}

#[test]
fn one_edit_opens_one_file() -> Result<()> {
    let mut folder = two_files()?;
    folder.write("a.txt", "Alpha, edited.\n", values(15, 300, 300, 1))?;
    assert_eq!(
        folder.check()?,
        check(&["a.txt"], &["a.txt", "b.txt"], 15, 1)
    );
    assert_eq!(folder.values()["a.txt"], values(15, 300, 300, 1));
    assert_eq!(folder.check()?, check(&[], &["a.txt", "b.txt"], 0, 2));

    // Truncating a file to zero bytes still counts its successful opening in
    // `read_counts`, with zero bytes read.
    folder.write("a.txt", "", values(0, 400, 400, 1))?;
    assert_eq!(
        folder.check()?,
        check(&["a.txt"], &["a.txt", "b.txt"], 0, 1)
    );
    let counts = crate::read_counts::last_here().expect("the check counted its reads");
    assert_eq!(
        counts.documents,
        crate::read_counts::Tally { opens: 1, bytes: 0 }
    );
    Ok(())
}

#[test]
fn a_change_that_keeps_the_size_and_modified_time_is_opened() -> Result<()> {
    let mut folder = two_files()?;
    let before = folder.previous.artifacts["a.txt"].content_hash.clone();
    folder.write("a.txt", "Alpho.\n", values(7, 100, 300, 1))?;
    assert_eq!(
        folder.check()?,
        check(&["a.txt"], &["a.txt", "b.txt"], 7, 1)
    );
    assert_ne!(folder.previous.artifacts["a.txt"].content_hash, before);
    Ok(())
}

#[test]
fn a_file_replaced_under_the_same_name_is_opened() -> Result<()> {
    let mut folder = two_files()?;
    // The same size and times, but another file.
    folder.write("a.txt", "Alpha.\n", values(7, 100, 100, 9))?;
    assert_eq!(
        folder.check()?,
        check(&["a.txt"], &["a.txt", "b.txt"], 7, 1)
    );
    Ok(())
}

#[test]
fn a_renamed_file_is_opened_under_its_new_name() -> Result<()> {
    let mut folder = two_files()?;
    fs::rename(folder.root.join("a.txt"), folder.root.join("c.txt"))?;
    folder.set("a.txt", None);
    folder.set("c.txt", Some(values(7, 100, 100, 1)));
    assert_eq!(
        folder.check()?,
        Check {
            removed: 1,
            ..check(&["c.txt"], &["b.txt", "c.txt"], 7, 1)
        }
    );
    assert_eq!(
        folder.entries.keys().collect::<Vec<_>>(),
        ["b.txt", "c.txt"]
    );
    Ok(())
}

#[test]
fn a_missing_or_unreliable_value_opens_the_file() -> Result<()> {
    let mut folder = two_files()?;
    // A file system AIRK cannot rely on, or a value it cannot read.
    folder.set("a.txt", None);
    assert_eq!(
        folder.check()?,
        check(&["a.txt"], &["a.txt", "b.txt"], 7, 1)
    );
    assert_eq!(
        folder.check()?,
        check(&["a.txt"], &["a.txt", "b.txt"], 7, 1)
    );
    assert!(!folder.entries.contains_key("a.txt"), "nothing to compare");
    // Reliable again: the missing stored value still opens it once.
    folder.set("a.txt", Some(values(7, 100, 100, 1)));
    assert_eq!(
        folder.check()?,
        check(&["a.txt"], &["a.txt", "b.txt"], 7, 1)
    );
    assert_eq!(folder.check()?, check(&[], &["a.txt", "b.txt"], 0, 2));
    Ok(())
}

#[test]
fn a_recent_change_is_opened_until_it_is_older_than_the_margin() -> Result<()> {
    let mut folder = two_files()?;
    // Changed one second before the check started: inside the margin.
    folder.write("a.txt", "Alpha, edited.\n", values(15, 999, 999, 1))?;
    assert_eq!(
        folder.check()?,
        check(&["a.txt"], &["a.txt", "b.txt"], 15, 1)
    );
    assert!(!folder.entries.contains_key("a.txt"));
    // Two seconds after the change is still inside the margin of three.
    folder.fake.now = 1_001 * SECOND;
    assert_eq!(
        folder.check()?,
        check(&["a.txt"], &["a.txt", "b.txt"], 15, 1)
    );
    assert!(!folder.entries.contains_key("a.txt"));
    // A check that starts exactly the margin later keeps its values.
    folder.fake.now = 1_002 * SECOND;
    assert_eq!(
        folder.check()?,
        check(&["a.txt"], &["a.txt", "b.txt"], 15, 1)
    );
    assert_eq!(folder.values()["a.txt"], values(15, 999, 999, 1));
    folder.fake.now = 1_003 * SECOND;
    assert_eq!(folder.check()?, check(&[], &["a.txt", "b.txt"], 0, 2));
    Ok(())
}

#[test]
fn a_file_read_late_in_a_check_is_measured_against_its_start() -> Result<()> {
    let mut folder = two_files()?;
    folder.write("a.txt", "Alpha, edited.\n", values(15, 999, 999, 1))?;
    // The check starts at 1000 s and reads the file 500 s later. Against the
    // clock at the read, the change would be old enough to keep.
    folder.fake.later = Some((500 * SECOND, 500 * SECOND));
    assert_eq!(
        folder.check()?,
        check(&["a.txt"], &["a.txt", "b.txt"], 15, 1)
    );
    assert!(!folder.entries.contains_key("a.txt"));
    assert!(!folder.checked.clock_stepped);
    Ok(())
}

// Blocker 2 of T06d r1: a check that relied on a skip cannot stand once its
// clock is known to have gone back.
#[test]
fn a_clock_set_back_after_a_skip_fails_the_check() -> Result<()> {
    let mut folder = two_files()?;
    let kept = folder.values();
    folder.write("a.txt", "Alpha, edited.\n", values(15, 300, 300, 1))?;
    // Five seconds pass on the monotonic clock; the wall clock goes back ten.
    folder.fake.later = Some((-10 * SECOND, 5 * SECOND));
    let error = folder.check().expect_err("b.txt was left unopened");
    assert!(error.is::<ClockStepped>(), "{error:#}");
    assert_eq!(folder.values(), kept, "nothing of the failed check is kept");
    // With the clock running on, the next check opens only the edited file.
    folder.fake.later = None;
    assert_eq!(
        folder.check()?,
        check(&["a.txt"], &["a.txt", "b.txt"], 15, 1)
    );
    Ok(())
}

#[test]
fn a_clock_set_back_during_a_full_read_keeps_nothing() -> Result<()> {
    let mut folder = two_files()?;
    folder.write("a.txt", "Alpha, edited.\n", values(15, 300, 300, 1))?;
    folder.write("old.doc", BINARY, values(5, 100, 100, 6))?;
    folder.fake.later = Some((-10 * SECOND, 5 * SECOND));
    assert_eq!(
        folder.full_read()?,
        Check {
            skipped: vec![("old.doc".into(), "extraction_failed".into())],
            omitted: 1,
            ..check(&["a.txt", "b.txt", "old.doc"], &["a.txt", "b.txt"], 26, 0)
        }
    );
    assert!(folder.checked.clock_stepped);
    assert!(folder.entries.is_empty());
    assert!(folder.refused.is_empty());
    assert_eq!(folder.checked.refusals_withheld, 1);
    // Within the allowance of one second, the clock ran on.
    folder.fake.later = Some((4 * SECOND, 5 * SECOND));
    folder.check()?;
    assert!(!folder.checked.clock_stepped);
    assert_eq!(folder.values()["a.txt"], values(15, 300, 300, 1));
    Ok(())
}

#[test]
fn a_change_during_the_read_fails_the_check() -> Result<()> {
    let mut folder = two_files()?;
    let edited = values(15, 300, 300, 1);
    folder.write("a.txt", "Alpha, edited.\n", edited)?;
    // The probe and the reading before the content agree; the one after
    // has a new change time.
    folder.script("a.txt", &[edited, edited, values(15, 300, 301, 1)]);
    let error = folder.check().expect_err("the bytes may be torn");
    assert!(
        format!("{error:#}").contains("source changed during scan; retry indexing"),
        "{error:#}"
    );
    // The next check reads it again, and keeps its values.
    assert_eq!(
        folder.check()?,
        check(&["a.txt"], &["a.txt", "b.txt"], 15, 1)
    );
    assert_eq!(folder.values()["a.txt"], edited);
    assert_eq!(folder.check()?, check(&[], &["a.txt", "b.txt"], 0, 2));
    Ok(())
}

#[test]
fn a_reopened_path_with_another_identity_fails_the_check() -> Result<()> {
    let mut folder = two_files()?;
    let edited = values(15, 300, 300, 1);
    folder.write("a.txt", "Alpha, edited.\n", edited)?;
    folder.script("a.txt", &[edited, edited, edited, values(15, 300, 300, 2)]);
    let error = folder.check().expect_err("the path names another file");
    assert!(
        format!("{error:#}").contains("source replaced during scan; retry indexing"),
        "{error:#}"
    );
    Ok(())
}

#[test]
fn a_changed_profile_opens_every_file() -> Result<()> {
    let mut folder = two_files()?;
    // Version 3 is the only policy that names a detail level.
    folder.policy.version = 3;
    folder.policy.detail = Some(airk_core::extraction::IndexDetail::Essential);
    assert_eq!(
        folder.check()?,
        check(&["a.txt", "b.txt"], &["a.txt", "b.txt"], 13, 0)
    );
    assert_eq!(folder.check()?, check(&[], &["a.txt", "b.txt"], 0, 2));
    Ok(())
}

#[test]
fn a_changed_header_configuration_opens_every_file() -> Result<()> {
    let mut folder = Folder::new()?;
    folder.policy = ExtractionPolicy {
        version: 2,
        rules: vec![SelectionRule {
            selector: RuleMatch::HeaderContext {
                prefix: String::new(),
                configuration: "compile_commands.json".into(),
            },
            case_sensitive: true,
            adapter_id: "c".into(),
        }],
        ..folder.policy.clone()
    };
    folder.write("a.txt", "Alpha.\n", values(7, 100, 100, 1))?;
    folder.write("compile_commands.json", "[]", values(2, 100, 100, 3))?;
    let all = ["a.txt", "compile_commands.json"];
    // The configuration is captured, and so read, by every check.
    assert_eq!(folder.check()?, check(&["a.txt"], &all, 9, 0));
    assert_eq!(folder.check()?, check(&[], &all, 2, 1));
    folder.write("compile_commands.json", "[ ]", values(3, 300, 300, 3))?;
    assert_eq!(folder.check()?, check(&["a.txt"], &all, 10, 0));
    assert_eq!(folder.check()?, check(&[], &all, 3, 1));
    Ok(())
}

/// Replaces `ignore_rules_apply_on_every_check`, which expected an edit of
/// the ignore rules to leave the files they still admit unopened.
#[test]
fn an_ignore_edit_reopens_every_file_it_still_admits() -> Result<()> {
    let mut folder = two_files()?;
    // A rule that excludes only itself and a file that does not exist.
    folder.write(
        ".airkignore",
        "c.txt\n.airkignore\n",
        values(19, 300, 300, 4),
    )?;
    assert_eq!(
        folder.check()?,
        check(&["a.txt", "b.txt"], &["a.txt", "b.txt"], 13, 0),
        "a periodic check without a hint"
    );
    assert_eq!(folder.check()?, check(&[], &["a.txt", "b.txt"], 0, 2));
    // Now it excludes `b.txt`; `a.txt` is still admitted and still reopened.
    folder.write(
        ".airkignore",
        "b.txt\n.airkignore\n",
        values(19, 400, 400, 4),
    )?;
    assert_eq!(
        folder.check()?,
        Check {
            removed: 1,
            ..check(&["a.txt"], &["a.txt"], 7, 0)
        }
    );
    fs::remove_file(folder.root.join(".airkignore"))?;
    folder.set(".airkignore", None);
    assert_eq!(
        folder.check()?,
        check(&["a.txt", "b.txt"], &["a.txt", "b.txt"], 13, 0)
    );
    Ok(())
}

#[test]
fn an_ignore_edit_in_a_folder_reopens_only_the_files_below_it() -> Result<()> {
    let mut folder = two_files()?;
    fs::create_dir(folder.root.join("docs"))?;
    folder.write("docs/c.txt", "Gamma.\n", values(7, 100, 100, 3))?;
    assert_eq!(
        folder.check()?,
        check(&["docs/c.txt"], &["a.txt", "b.txt", "docs/c.txt"], 7, 2)
    );
    folder.write(
        "docs/.gitignore",
        "d.txt\n.gitignore\n",
        values(18, 300, 300, 4),
    )?;
    assert_eq!(
        folder.check()?,
        check(&["docs/c.txt"], &["a.txt", "b.txt", "docs/c.txt"], 7, 2)
    );
    Ok(())
}

#[test]
fn only_a_refusal_of_the_format_is_remembered() -> Result<()> {
    let mut folder = Folder::new()?;
    folder.write("a.txt", "Alpha.\n", values(7, 100, 100, 1))?;
    folder.write("broken.docx", "not an archive", values(14, 100, 100, 5))?;
    folder.write("old.doc", BINARY, values(5, 100, 100, 6))?;
    let refused = vec![
        ("broken.docx".to_owned(), "extraction_failed".to_owned()),
        ("old.doc".to_owned(), "extraction_failed".to_owned()),
    ];
    assert_eq!(
        folder.check()?,
        Check {
            skipped: refused.clone(),
            omitted: 1,
            ..check(&["a.txt", "broken.docx", "old.doc"], &["a.txt"], 26, 0)
        }
    );
    let first = folder.report.skipped.clone();
    let remembered = |folder: &Folder| {
        folder
            .refused
            .iter()
            .map(|(path, refusal)| (path.clone(), refusal.cause, refusal.stamp.values))
            .collect::<Vec<_>>()
    };
    let stored = vec![(
        "old.doc".to_owned(),
        RefusalCause::Format,
        values(5, 100, 100, 6),
    )];
    assert_eq!(remembered(&folder), stored);
    // Unchanged: the format refusal stands, reported and counted as omitted
    // without a read. The malformed document is read again.
    let unchanged = Check {
        skipped: refused.clone(),
        omitted: 1,
        ..check(&["broken.docx"], &["a.txt"], 14, 2)
    };
    assert_eq!(folder.check()?, unchanged);
    assert_eq!(
        folder.report.skipped, first,
        "the same codes and reasons, opened or not"
    );
    assert_eq!(
        (
            folder.report.skipped_truncated,
            folder.checked.refusals_withheld
        ),
        (0, 0)
    );
    assert_eq!(remembered(&folder), stored);
    assert_eq!(folder.check()?, unchanged);
    // Changed into text, it is opened and indexed.
    folder.write("old.doc", "Plain text.\n", values(12, 300, 300, 6))?;
    assert_eq!(
        folder.check()?,
        Check {
            skipped: refused[..1].to_vec(),
            ..check(&["broken.docx", "old.doc"], &["a.txt", "old.doc"], 26, 1)
        }
    );
    assert!(remembered(&folder).is_empty());
    assert_eq!(folder.values()["old.doc"], values(12, 300, 300, 6));
    Ok(())
}

#[test]
fn a_refusal_for_the_extraction_budget_is_reported_again() -> Result<()> {
    let mut folder = Folder::new()?;
    // Larger than one file's extraction budget; sparse, so cheap to write.
    let size = (32 << 20) + 1;
    fs::File::create(folder.root.join("disk.img"))?.set_len(size)?;
    folder.set("disk.img", Some(values(size, 100, 100, 7)));
    for _ in 0..2 {
        let checked = folder.check()?;
        assert_eq!(checked.opened, ["disk.img"]);
        assert_eq!(
            checked.skipped,
            [(
                "disk.img".to_owned(),
                "extraction_budget_exceeded".to_owned()
            )]
        );
        assert_eq!(checked.unopened, 0);
        assert!(folder.refused.is_empty());
    }
    Ok(())
}

#[test]
fn refusals_past_the_bound_are_reported_and_read_again() -> Result<()> {
    let mut folder = Folder::new()?;
    folder.limits = RefusalLimits {
        files: 1,
        bytes: MAX_REMEMBERED_REFUSAL_BYTES,
    };
    folder.write("a.bin", BINARY, values(5, 100, 100, 1))?;
    folder.write("b.bin", BINARY, values(5, 100, 100, 2))?;
    let both = vec![
        ("a.bin".to_owned(), "extraction_failed".to_owned()),
        ("b.bin".to_owned(), "extraction_failed".to_owned()),
    ];
    assert_eq!(
        folder.check()?,
        Check {
            skipped: both.clone(),
            omitted: 2,
            ..check(&["a.bin", "b.bin"], &[], 10, 0)
        }
    );
    // The scan meets `a.bin` first; the bound is reached at `b.bin`.
    assert_eq!(folder.refused.keys().collect::<Vec<_>>(), ["a.bin"]);
    assert_eq!(folder.checked.refusals_withheld, 1);
    assert_eq!(
        folder.check()?,
        Check {
            skipped: both,
            omitted: 2,
            ..check(&["b.bin"], &[], 5, 1)
        },
        "both are still reported and counted"
    );
    Ok(())
}

#[test]
fn a_file_with_selection_diagnostics_is_read_on_every_check() -> Result<()> {
    let mut folder = Folder::new()?;
    folder.write("original.h", "int original(\n", values(14, 100, 100, 1))?;
    assert_eq!(
        folder.check()?,
        check(&["original.h"], &["original.h"], 14, 0)
    );
    let first = folder.report.selection_diagnostics.clone();
    assert_eq!(first.len(), 1);
    assert!(!folder.entries.contains_key("original.h"));
    assert_eq!(
        folder.check()?,
        check(&["original.h"], &["original.h"], 14, 0)
    );
    assert_eq!(folder.report.selection_diagnostics, first);
    Ok(())
}

#[test]
fn a_deleted_file_is_noticed_without_opening_a_file() -> Result<()> {
    let mut folder = two_files()?;
    fs::remove_file(folder.root.join("b.txt"))?;
    folder.set("b.txt", None);
    assert_eq!(
        folder.check()?,
        Check {
            removed: 1,
            ..check(&[], &["a.txt"], 0, 1)
        }
    );
    assert_eq!(folder.entries.keys().collect::<Vec<_>>(), ["a.txt"]);
    Ok(())
}

#[test]
fn a_full_read_opens_every_unchanged_file() -> Result<()> {
    let mut folder = two_files()?;
    assert_eq!(
        folder.full_read()?,
        check(&["a.txt", "b.txt"], &["a.txt", "b.txt"], 13, 0)
    );
    assert_eq!(folder.check()?, check(&[], &["a.txt", "b.txt"], 0, 2));
    Ok(())
}

// The rest: the stamp of a file is taken from the controls as the walker
// captured them to admit it, never from a second read.

/// A control written after the walk and before a file's stamp is taken does
/// not enter that stamp: the walk did not use it. The next check captures it
/// and reopens every file below it.
#[test]
fn a_control_written_after_the_walk_is_not_in_the_stamps() -> Result<()> {
    let mut folder = two_files()?;
    folder.write("a.txt", "Alpha, edited.\n", values(15, 300, 300, 1))?;
    folder.fake.rewrite = Some((
        folder.root.join("a.txt"),
        folder.root.join(".gitignore"),
        b".gitignore\nc.txt\n".to_vec(),
    ));
    assert_eq!(
        folder.check()?,
        check(&["a.txt"], &["a.txt", "b.txt"], 15, 1)
    );
    assert!(!folder.checked.walk_repeated);
    assert_eq!(
        folder.check()?,
        check(&["a.txt", "b.txt"], &["a.txt", "b.txt"], 21, 0),
        "both stamps name the controls without the new file"
    );
    assert_eq!(folder.check()?, check(&[], &["a.txt", "b.txt"], 0, 2));
    Ok(())
}

/// A control the protected walker cannot use, here one that is not UTF-8, is
/// captured once and trusted for nothing: the walk is repeated as the
/// ordinary one, every file is read and no values are kept, on every check.
#[test]
fn an_unusable_control_is_read_once_and_leaves_nothing_unopened() -> Result<()> {
    let mut folder = two_files()?;
    let before = crate::read_counts::last_here().expect("counted").ignore;
    fs::write(folder.root.join(".ignore"), [0xff])?;
    for _ in 0..2 {
        let check = folder.check()?;
        assert!(folder.checked.walk_repeated);
        assert_eq!(check.unopened, 0);
        assert!(check.opened.contains(&"a.txt".to_owned()), "{check:?}");
        assert!(folder.checked.opened.values().all(Option::is_none));
        let ignore = crate::read_counts::last_here().expect("counted").ignore;
        assert_eq!(
            (ignore.opens, ignore.bytes),
            (before.opens + 1, before.bytes + 1),
            "the walker read the one-byte control once, and nothing else read it"
        );
    }
    Ok(())
}

/// Nested `.gitignore`, `.ignore` and `.airkignore` files and global excludes:
/// the protected walk that a check takes admits exactly what the ordinary
/// walk admits, and what this test expects by hand. The ordinary walk gets
/// the global excludes file directly; its only pattern has no slash, so its
/// base makes no difference. A nested whitelist whose first line starts with
/// two byte-order marks holds as in the ordinary reader, which removes both,
/// and a later check reads the document it admits when it changes.
#[test]
fn the_protected_walk_admits_what_the_ordinary_walk_admits() -> Result<()> {
    let mut folder = Folder::new()?;
    let base = folder
        .root
        .parent()
        .expect("the source folder has a parent")
        .to_path_buf();
    let global = base.join("global.ignore");
    fs::write(&global, "*.log\n")?;
    let home = base.join("home");
    fs::create_dir_all(&home)?;
    fs::write(
        home.join(".gitconfig"),
        format!("[core]\n\texcludesFile = {}\n", global.display()),
    )?;
    folder.environment.current_dir = Some(base.clone());
    folder.environment.home = Some(home);
    for (path, text) in [
        (".gitignore", "build/\n*.tmp\nreport.txt\n"),
        (".ignore", "*.bak\n"),
        (".airkignore", "!keep.tmp\n"),
        ("a.txt", "Alpha.\n"),
        ("b.tmp", "temporary\n"),
        ("keep.tmp", "kept\n"),
        ("c.bak", "backup\n"),
        ("run.log", "log\n"),
        ("build/out.txt", "built\n"),
        ("docs/.gitignore", "draft.txt\nold.txt\n"),
        ("docs/.airkignore", "!draft.txt\n"),
        ("docs/c.txt", "Gamma.\n"),
        ("docs/draft.txt", "Draft.\n"),
        ("docs/old.txt", "Old.\n"),
        ("docs/nested/.ignore", "!x.bak\n"),
        ("docs/nested/x.bak", "kept backup\n"),
        ("docs/nested/.gitignore", "\u{feff}\u{feff}!report.txt\n"),
        ("docs/nested/report.txt", "Report.\n"),
        ("report.txt", "Ignored.\n"),
    ] {
        let native = folder.root.join(path);
        fs::create_dir_all(native.parent().expect("a file has a parent"))?;
        let size = text.len() as u64;
        folder.write(path, text, values(size, 100, 100, 7))?;
    }
    folder.check()?;
    assert!(!folder.checked.walk_repeated);
    let mut protected: Vec<String> = folder.previous.artifacts.keys().cloned().collect();
    protected.extend(folder.report.skipped.iter().map(|file| file.path.clone()));
    protected.sort();
    protected.dedup();

    let mut ordinary = crate::source_scope::builder(&folder.root);
    ordinary.git_global(false);
    assert!(ordinary.add_ignore(&global).is_none());
    let mut walked = Vec::new();
    for entry in ordinary.build() {
        let entry = entry?;
        if entry.file_type().is_some_and(|kind| kind.is_file()) {
            walked.push(
                entry
                    .path()
                    .strip_prefix(&folder.root)?
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        }
    }
    walked.sort();
    let expected = [
        ".airkignore",
        ".gitignore",
        ".ignore",
        "a.txt",
        "docs/.airkignore",
        "docs/.gitignore",
        "docs/c.txt",
        "docs/draft.txt",
        "docs/nested/.gitignore",
        "docs/nested/.ignore",
        "docs/nested/report.txt",
        "docs/nested/x.bak",
        "keep.tmp",
    ];
    assert_eq!(walked, expected, "the ordinary walk");
    assert_eq!(protected, expected, "the protected walk");

    // A same-size edit of the whitelisted document: the automatic check
    // opens it alone, and the publication keeps it with its new content.
    let before = folder.previous.artifacts["docs/nested/report.txt"]
        .content_hash
        .clone();
    folder.write(
        "docs/nested/report.txt",
        "Rep0rt.\n",
        values(8, 300, 300, 7),
    )?;
    let check = folder.check()?;
    assert!(!folder.checked.walk_repeated);
    assert_eq!(check.opened, ["docs/nested/report.txt"]);
    assert_eq!(check.read, 8);
    assert!(check.indexed.contains(&"docs/nested/report.txt".to_owned()));
    assert_ne!(
        folder.previous.artifacts["docs/nested/report.txt"].content_hash,
        before
    );
    Ok(())
}

/// A submodule or a worktree: the protected walker withholds a folder whose
/// `.git` is a file. The check repeats the walk as the ordinary one, which
/// enters it, reads every file and keeps no values.
#[test]
fn a_branch_the_walker_withholds_repeats_the_walk_as_the_ordinary_one() -> Result<()> {
    let mut folder = two_files()?;
    fs::create_dir(folder.root.join("sub"))?;
    fs::write(
        folder.root.join("sub/.git"),
        "gitdir: ../.git/modules/sub\n",
    )?;
    folder.write("sub/s.txt", "Sub.\n", values(5, 100, 100, 5))?;
    for _ in 0..2 {
        let check = folder.check()?;
        assert!(folder.checked.walk_repeated);
        assert_eq!(check.indexed, ["a.txt", "b.txt", "sub/s.txt"]);
        assert_eq!(check.opened, ["a.txt", "b.txt", "sub/s.txt"]);
        assert_eq!(check.unopened, 0);
        assert!(folder.checked.opened.values().all(Option::is_none));
    }
    Ok(())
}

/// A control over the walker's budget is refused before it is read. The
/// check repeats the walk as the ordinary one, which applies it.
#[test]
fn a_control_over_the_budget_repeats_the_walk_as_the_ordinary_one() -> Result<()> {
    let mut folder = two_files()?;
    let mut rules = b".gitignore\nb.txt\n".to_vec();
    rules.resize(crate::policy_ignore::MAX_FILE_BYTES + 1, b'\n');
    fs::write(folder.root.join(".gitignore"), &rules)?;
    for _ in 0..2 {
        let check = folder.check()?;
        assert!(folder.checked.walk_repeated);
        assert_eq!(check.indexed, ["a.txt"], "the ordinary walk applied it");
        assert_eq!(check.opened, ["a.txt"]);
        assert_eq!(check.unopened, 0);
        let ignore = crate::read_counts::last_here().expect("counted").ignore;
        assert!(
            ignore.bytes <= crate::policy_ignore::MAX_FILE_BYTES as u64,
            "the refused control was not read: {ignore:?}"
        );
    }
    Ok(())
}

/// F2 coordinator note 1: when the protected prewalk falls back to the ordinary
/// streaming walk (`walk_repeated == true`), files already counted before the
/// fallback must not be counted a second time.
#[test]
fn repeated_walk_does_not_double_count_discovered_files() -> Result<()> {
    let mut folder = two_files()?;
    fs::create_dir(folder.root.join("a_dir"))?;
    for i in 0..40 {
        folder.write(
            &format!("a_dir/f{i:02}.txt"),
            format!("file {i}\n"),
            values(7, 100, 100, 10 + i),
        )?;
    }
    fs::create_dir(folder.root.join("z_bad"))?;
    fs::write(folder.root.join("z_bad/.ignore"), [0xff])?;
    folder.write("z_bad/x.txt", "x\n", values(2, 100, 100, 60))?;
    folder.write("z_bad/y.txt", "y\n", values(2, 100, 100, 61))?;

    let discovered = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let counter = discovered.clone();
    let check = crate::with_discovery_progress(
        move |delta| {
            counter.fetch_add(delta, std::sync::atomic::Ordering::Relaxed);
        },
        || folder.check(),
    )?;
    assert!(
        folder.checked.walk_repeated,
        "test must trigger repeated walk"
    );
    // Expected files walked: a.txt, b.txt, 40 in a_dir/, 2 in z_bad/, plus
    // z_bad/.ignore (skipped as non-UTF-8) = 45 files on disk (exceeds the
    // 32-file batch threshold so prewalk already emitted before repeat).
    assert_eq!(check.indexed.len(), 44);
    let total = discovered.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(
        total, 45,
        "repeated walk must not double-count discovered files (got {total})"
    );
    Ok(())
}
