// SPDX-License-Identifier: Apache-2.0
//! Tests for the read-budget batch (non-text and >32 MiB non-Office files must
//! not exhaust `read_bytes`) and F7-B2-4 (held files with a stored Format
//! refusal stay left out instead of in-use).
use airk_core::Snapshot;
#[cfg(windows)]
use airk_ingest::file_checks::{Refusal, StoredRefusals};
use airk_ingest::{
    ExtractionExecution, IndexReport, ScanLimits,
    adapters::profile::{ExtractionPolicy, RuleMatch, SelectionRule},
    file_checks::{self, Environment, FileChecks, FileStamp, Stored},
    observations::{DisappearanceCause, ReuseBasis, ScanObservation, VerifiedReuse},
    scan_observed_v2_with_budgets, scan_payloads_with_optional_control_snapshot,
};
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path};

const UNIFIED_NOT_TEXT: &str = "binary or non-UTF-8; extractor unavailable";
const TEXT_LIMIT: usize = airk_core::extraction::MAX_TEXT_BYTES; // 32 MiB

fn empty(root: &Path) -> Result<Snapshot> {
    Ok(Snapshot::empty(
        root.canonicalize()?.to_string_lossy().into_owned(),
    ))
}

fn default_policy() -> ExtractionPolicy {
    ExtractionPolicy {
        retained_profile: None,
        legacy_fallback_detail: None,
        detail: None,
        version: 1,
        rules: vec![],
    }
}

fn scan_with_limits(
    root: &Path,
    data: &Path,
    previous: &Snapshot,
    limits: ScanLimits,
    policy: &ExtractionPolicy,
) -> Result<(Snapshot, IndexReport, ScanObservation)> {
    scan_observed_v2_with_budgets(
        root,
        data,
        previous,
        &BTreeMap::new(),
        limits,
        policy,
        false,
        |_| Ok(None),
        |_, artifact, _| Ok(artifact.clone()),
    )
}

struct OffsetValues(file_checks::NativeValues);
impl file_checks::ValueSource for OffsetValues {
    fn file(&mut self, file: &fs::File, path: &Path) -> file_checks::Observation {
        self.0.file(file, path)
    }
    fn now_unix_ns(&mut self) -> i64 {
        self.0.now_unix_ns() + 10_000_000_000
    }
    fn elapsed_ns(&mut self) -> i64 {
        self.0.elapsed_ns()
    }
}

/// Fault reproducer from `to-writer-read-budget.md` (scaled proportionally with
/// injected small `ScanLimits`): 100 KiB of text fits easily in `corpus_bytes`
/// (256 KiB) and `read_bytes` (512 KiB), while 10 binary files totaling 1,000 KiB
/// exceed `read_bytes` if read completely.
#[test]
fn non_text_files_do_not_exhaust_read_budget_with_small_limits() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;

    let text = "pub fn keeps_text_indexed() {}\n".repeat(3200);
    assert!(text.len() >= 96 * 1024 && text.len() <= 128 * 1024);
    fs::write(root.path().join("src.rs"), &text)?;

    let mut bin = vec![0u8; 100 * 1024];
    bin[0] = 0x89;
    bin[1] = b'P';
    bin[2] = b'N';
    bin[3] = b'G';
    bin[16] = 0x00;
    bin[17] = 0xFF;
    for i in 0..10 {
        fs::write(root.path().join(format!("clip_{i:02}.bin")), &bin)?;
    }

    let limits = ScanLimits {
        files: 100,
        file_bytes: 2 * 1024 * 1024,
        corpus_bytes: 256 * 1024,
        extracted_bytes: 256 * 1024,
        read_bytes: 512 * 1024,
        ..Default::default()
    };

    let (snapshot, report, observation) = scan_with_limits(
        root.path(),
        data.path(),
        &empty(root.path())?,
        limits,
        &default_policy(),
    )?;
    assert_eq!(snapshot.artifacts.len(), 1);
    assert!(snapshot.artifacts.contains_key("src.rs"));
    assert_eq!(report.indexed, 1);
    assert_eq!(report.skipped.len(), 10);
    for skip in &report.skipped {
        assert_eq!(skip.reason, UNIFIED_NOT_TEXT);
        assert_eq!(skip.code.as_deref(), Some("extraction_failed"));
    }
    // 100 KiB text + 10 * 4 KiB prefix = ~140 KiB, far below 512 KiB read_bytes.
    assert!(
        observation.usage.source_read_bytes < 200 * 1024,
        "expected binary reads to stop after first step, got {} bytes",
        observation.usage.source_read_bytes
    );
    Ok(())
}

/// Many small binary files (photo-library workload): 200 binary files of 64 KiB
/// each (12.8 MiB total) fit easily inside an injected 2 MiB `read_bytes` budget
/// because the first step is 4 KiB.
#[test]
fn many_small_binary_files_stay_within_small_read_budget() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    fs::write(root.path().join("readme.md"), "# Photo Notes\n")?;
    let mut photo = vec![b'a'; 64 * 1024];
    photo[0] = 0xFF;
    photo[1] = 0xD8;
    photo[2] = 0xFF;
    for i in 0..200 {
        fs::write(root.path().join(format!("img_{i:03}.jpg")), &photo)?;
    }

    let limits = ScanLimits {
        files: 500,
        file_bytes: 1024 * 1024,
        corpus_bytes: 512 * 1024,
        extracted_bytes: 512 * 1024,
        read_bytes: 2 * 1024 * 1024,
        ..Default::default()
    };
    let (snap, rep, obs) = scan_with_limits(
        root.path(),
        data.path(),
        &empty(root.path())?,
        limits,
        &default_policy(),
    )?;
    assert_eq!(snap.artifacts.len(), 1);
    assert_eq!(rep.skipped.len(), 200);
    assert_eq!(obs.examined[""].omitted.files(), 200);
    // 200 * 4 KiB + 14 B = 819,214 bytes (< 900 KiB).
    assert!(
        obs.usage.source_read_bytes <= 200 * 4096 + 64,
        "expected <= 819,264 bytes read, got {}",
        obs.usage.source_read_bytes
    );
    Ok(())
}

/// NUL / invalid UTF-8 at start, middle, step boundaries (4095, 4096, 69631,
/// 69632), end, truncated multi-byte UTF-8 at EOF (R8), and invalid byte after
/// NUL in the same step and in a later step all produce the unified reason and
/// stop at the first bad step.
#[test]
fn nul_and_invalid_utf8_positions_and_split_multibyte_boundaries() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;

    let make = |len: usize, mutate: &dyn Fn(&mut [u8])| {
        let mut buf = vec![b'a'; len];
        mutate(&mut buf);
        buf
    };

    // Bad files:
    fs::write(
        root.path().join("nul_start.dat"),
        make(100_000, &|b| b[0] = 0),
    )?;
    fs::write(
        root.path().join("inv_start.dat"),
        make(100_000, &|b| b[0] = 0xFF),
    )?;
    fs::write(
        root.path().join("nul_4095.dat"),
        make(100_000, &|b| b[4095] = 0),
    )?;
    fs::write(
        root.path().join("nul_4096.dat"),
        make(100_000, &|b| b[4096] = 0),
    )?;
    fs::write(
        root.path().join("inv_4095.dat"),
        make(100_000, &|b| b[4095] = 0x80),
    )?;
    fs::write(
        root.path().join("inv_4096.dat"),
        make(100_000, &|b| b[4096] = 0x80),
    )?;
    fs::write(
        root.path().join("nul_mid.dat"),
        make(150_000, &|b| b[30_000] = 0),
    )?;
    fs::write(
        root.path().join("nul_step2_end.dat"),
        make(150_000, &|b| b[4096 + 65536 - 1] = 0),
    )?;
    fs::write(
        root.path().join("inv_step3_start.dat"),
        make(150_000, &|b| b[4096 + 65536] = 0xFE),
    )?;
    fs::write(
        root.path().join("nul_eof.dat"),
        make(80_000, &|b| b[79_999] = 0),
    )?;
    fs::write(
        root.path().join("inv_eof.dat"),
        make(80_000, &|b| b[79_999] = 0xFF),
    )?;
    // R8: incomplete 3-byte UTF-8 sequence at EOF (0xE2 0x82 without final 0xAC).
    fs::write(
        root.path().join("trunc_utf8_eof.dat"),
        make(5_000, &|b| {
            b[4_998] = 0xE2;
            b[4_999] = 0x82;
        }),
    )?;
    // Invalid byte after NUL in the same step AND in a later step: identical unified reason.
    fs::write(
        root.path().join("nul_then_inv_same.dat"),
        make(100_000, &|b| {
            b[10] = 0;
            b[20] = 0xFF;
        }),
    )?;
    fs::write(
        root.path().join("nul_then_inv_later.dat"),
        make(100_000, &|b| {
            b[10] = 0;
            b[20_000] = 0xFF;
        }),
    )?;

    // Valid UTF-8 with multi-byte characters split across BOTH step boundaries:
    // 2-byte 'é' (0xC3 0xA9) across 4096, and 4-byte '🚀' (0xF0 0x9F 0x9A 0x80) across 4096+65536.
    let mut split_valid = vec![b'x'; 80_000];
    split_valid[4095] = 0xC3;
    split_valid[4096] = 0xA9;
    split_valid[4096 + 65536 - 2] = 0xF0;
    split_valid[4096 + 65536 - 1] = 0x9F;
    split_valid[4096 + 65536] = 0x9A;
    split_valid[4096 + 65536 + 1] = 0x80;
    assert!(std::str::from_utf8(&split_valid).is_ok());
    let expected_hash = format!("{:x}", Sha256::digest(&split_valid));
    fs::write(root.path().join("split_utf8.txt"), &split_valid)?;

    let (snap, rep, obs) = scan_with_limits(
        root.path(),
        data.path(),
        &empty(root.path())?,
        ScanLimits::default(),
        &default_policy(),
    )?;

    assert_eq!(snap.artifacts.len(), 1);
    assert_eq!(snap.artifacts["split_utf8.txt"].content_hash, expected_hash);
    assert_eq!(rep.skipped.len(), 14);
    for skip in &rep.skipped {
        assert_eq!(skip.reason, UNIFIED_NOT_TEXT, "file: {}", skip.path);
        assert_eq!(
            skip.code.as_deref(),
            Some("extraction_failed"),
            "file: {}",
            skip.path
        );
    }
    assert_eq!(obs.examined[""].omitted.files(), 14);

    // Check individual early-stop byte count on `nul_start.dat` alone: must be exactly 4,096 B!
    let single_root = tempfile::tempdir()?;
    let single_data = tempfile::tempdir()?;
    fs::write(
        single_root.path().join("nul_start.dat"),
        make(100_000, &|b| b[0] = 0),
    )?;
    let (_, _, single_obs) = scan_with_limits(
        single_root.path(),
        single_data.path(),
        &empty(single_root.path())?,
        ScanLimits::default(),
        &default_policy(),
    )?;
    assert_eq!(single_obs.usage.source_read_bytes, 4_096);
    Ok(())
}

/// R1 & R2: a partial read MUST NEVER trigger reuse lookup (neither under another
/// path nor under the same path) and MUST NEVER expose a partial hash.
#[test]
fn partial_read_never_reuses_indexed_text_under_same_or_other_path() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let prefix = "fn known_good_text() -> u32 { 42 }\n".repeat(200); // > 4096 bytes
    let prefix_hash = format!("{:x}", Sha256::digest(prefix.as_bytes()));
    fs::write(root.path().join("a.rs"), &prefix)?;

    let (snap1, _, _) = scan_with_limits(
        root.path(),
        data.path(),
        &empty(root.path())?,
        ScanLimits::default(),
        &default_policy(),
    )?;
    assert_eq!(snap1.artifacts["a.rs"].content_hash, prefix_hash);
    let a_artifact = snap1.artifacts["a.rs"].clone();

    // Case 1: second file `b.rs` has exact same text prefix followed by a NUL byte!
    // Case 2: overwrite `a.rs` itself with exact same text prefix followed by a NUL byte!
    let mut poisoned = prefix.as_bytes().to_vec();
    poisoned.push(0);
    poisoned.extend_from_slice(b"trailing");
    fs::write(root.path().join("b.rs"), &poisoned)?;
    fs::write(root.path().join("a.rs"), &poisoned)?;

    let mut lookup_paths = Vec::new();
    let (snap2, rep2, obs2) = scan_observed_v2_with_budgets(
        root.path(),
        data.path(),
        &snap1,
        &BTreeMap::new(),
        ScanLimits::default(),
        &default_policy(),
        false,
        |req| {
            lookup_paths.push(req.path.to_owned());
            Ok(Some(VerifiedReuse {
                artifact: a_artifact.clone(),
                basis: ReuseBasis::PriorContent,
            }))
        },
        |_, artifact, _| Ok(artifact.clone()),
    )?;
    assert!(
        lookup_paths.is_empty(),
        "R1: lookup must NEVER be called for partial/not-text reads, got {:?}",
        lookup_paths
    );
    assert!(snap2.artifacts.is_empty());
    assert_eq!(rep2.skipped.len(), 2);
    assert_eq!(obs2.examined[""].omitted.files(), 2);
    assert_eq!(
        obs2.disappeared.get("a.rs"),
        Some(&DisappearanceCause::Unsupported)
    );
    Ok(())
}

/// R9 & final rules: exact 32 MiB text is indexed; 32 MiB + 1 byte text AND
/// 32 MiB + 1 byte binary are both refused with `extraction_budget_exceeded` /
/// `"text exceeds 32 MiB extraction limit"`, NOT omitted, NOT remembered, and
/// each reads AT MOST 4,096 bytes even under small injected `read_bytes`.
#[test]
fn thirty_two_mib_boundary_exact_text_indexed_and_over_limit_reads_only_prefix() -> Result<()> {
    // 1. 32 MiB + 1 text AND 32 MiB + 1 binary under a tiny 64 KiB read_bytes budget!
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let over_text = vec![b'a'; TEXT_LIMIT + 1];
    let mut over_bin = vec![b'b'; TEXT_LIMIT + 1];
    over_bin[0] = 0;
    over_bin[1] = 0xFF;
    fs::write(root.path().join("big_text.txt"), &over_text)?;
    fs::write(root.path().join("big_bin.bin"), &over_bin)?;

    let small_limits = ScanLimits {
        files: 100,
        file_bytes: 64 * 1024 * 1024,
        corpus_bytes: 64 * 1024 * 1024,
        extracted_bytes: 64 * 1024 * 1024,
        read_bytes: 64 * 1024, // Only 64 KiB for two 32+ MiB files!
        ..Default::default()
    };
    let mut values = OffsetValues(file_checks::NativeValues::default());
    let (snap, rep, obs) = scan_payloads_with_optional_control_snapshot(
        root.path(),
        data.path(),
        &empty(root.path())?,
        &BTreeMap::new(),
        small_limits,
        &default_policy(),
        false,
        ExtractionExecution::default(),
        None,
        None,
        None,
        Some(FileChecks {
            values: &mut values,
            environment: Environment::native(),
            limits: Default::default(),
            start: None,
            stored: None,
            held_refusals: None,
        }),
        |_| Ok(None),
        |_, artifact, _, _| Ok(artifact.clone()),
    )?;
    assert!(snap.artifacts.is_empty());
    assert_eq!(rep.skipped.len(), 2);
    for skip in &rep.skipped {
        assert_eq!(skip.reason, "text exceeds 32 MiB extraction limit");
        assert_eq!(skip.code.as_deref(), Some("extraction_budget_exceeded"));
    }
    // Neither omitted nor remembered as a Format refusal.
    assert_eq!(obs.examined[""].omitted.files(), 0);
    assert!(obs.checked.refused.is_empty());
    // Exactly 4,096 bytes read per file = 8,192 bytes total!
    assert_eq!(obs.usage.source_read_bytes, 2 * 4_096);

    // 2. Exact 32 MiB valid UTF-8 text is STILL indexed (R9)!
    let exact_root = tempfile::tempdir()?;
    let exact_data = tempfile::tempdir()?;
    let mut exact = vec![b'z'; TEXT_LIMIT];
    for pos in (63..TEXT_LIMIT).step_by(64) {
        exact[pos] = b'\n';
    }
    let expected_hash = format!("{:x}", Sha256::digest(&exact));
    fs::write(exact_root.path().join("exact_32mib.txt"), &exact)?;
    let (snap_exact, rep_exact, obs_exact) = scan_with_limits(
        exact_root.path(),
        exact_data.path(),
        &empty(exact_root.path())?,
        ScanLimits {
            files: 100,
            file_bytes: 64 * 1024 * 1024,
            corpus_bytes: 64 * 1024 * 1024,
            extracted_bytes: 64 * 1024 * 1024,
            read_bytes: 64 * 1024 * 1024,
            ..Default::default()
        },
        &default_policy(),
    )?;
    assert_eq!(snap_exact.artifacts.len(), 1);
    assert_eq!(
        snap_exact.artifacts["exact_32mib.txt"].content_hash,
        expected_hash
    );
    assert_eq!(rep_exact.indexed, 1);
    assert_eq!(obs_exact.usage.source_read_bytes, TEXT_LIMIT);
    Ok(())
}

/// R4: Office vs non-Office is decided by the selected adapter, NOT the file
/// ending. A real `.docx` with NUL bytes is indexed under default policy; a
/// `.docx` overridden to a text adapter stops early as non-text.
#[test]
fn office_vs_non_office_follows_selected_adapter_not_extension() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let docx_bytes = include_bytes!("../../../fixtures/split/agent_document/export.docx");
    assert!(
        docx_bytes.contains(&0),
        "real docx ZIP must contain NUL bytes"
    );
    fs::write(root.path().join("real.docx"), docx_bytes)?;
    fs::write(root.path().join("forced_text.docx"), docx_bytes)?;

    let policy = ExtractionPolicy {
        retained_profile: None,
        legacy_fallback_detail: None,
        detail: None,
        version: 1,
        rules: vec![SelectionRule {
            selector: RuleMatch::Exact {
                path: "forced_text.docx".into(),
            },
            case_sensitive: true,
            adapter_id: "text".into(),
        }],
    };
    let (snap, rep, obs) = scan_with_limits(
        root.path(),
        data.path(),
        &empty(root.path())?,
        ScanLimits::default(),
        &policy,
    )?;
    assert_eq!(snap.artifacts.len(), 1);
    assert_eq!(snap.artifacts["real.docx"].language, "docx");
    assert_eq!(rep.skipped.len(), 1);
    assert_eq!(rep.skipped[0].path, "forced_text.docx");
    assert_eq!(rep.skipped[0].reason, UNIFIED_NOT_TEXT);
    assert_eq!(rep.skipped[0].code.as_deref(), Some("extraction_failed"));
    assert_eq!(obs.examined[""].omitted.files(), 1);
    // `real.docx` read completely + `forced_text.docx` stopped at 4,096 bytes.
    assert_eq!(
        obs.usage.source_read_bytes,
        docx_bytes.len() + docx_bytes.len().min(4_096)
    );
    Ok(())
}

/// R5 & FileChecks: a second check leaves an early-stopped binary file unopened,
/// reopens it when it changes to valid text, AND fails as "source changed during
/// scan" if the binary file changes during its short 4 KiB read.
#[test]
fn early_stopped_binary_remembers_refusal_reopens_on_change_and_catches_mid_read_change()
-> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let bin_path = root.path().join("movie.mp4");
    let mut bin = vec![0u8; 64 * 1024];
    bin[0] = 0;
    bin[4] = b'f';
    bin[5] = b't';
    bin[6] = b'y';
    bin[7] = b'p';
    fs::write(&bin_path, &bin)?;
    fs::write(root.path().join("note.txt"), "hello\n")?;

    let policy = default_policy();
    let limits = ScanLimits::default();
    let mut values = OffsetValues(file_checks::NativeValues::default());

    // Pass 1: stops at 4,096 B and remembers Format refusal stamp.
    let (snap1, rep1, obs1) = scan_payloads_with_optional_control_snapshot(
        root.path(),
        data.path(),
        &empty(root.path())?,
        &BTreeMap::new(),
        limits,
        &policy,
        false,
        ExtractionExecution::default(),
        None,
        None,
        None,
        Some(FileChecks {
            values: &mut values,
            environment: Environment::native(),
            limits: Default::default(),
            start: None,
            stored: None,
            held_refusals: None,
        }),
        |_| Ok(None),
        |_, artifact, _, _| Ok(artifact.clone()),
    )?;
    assert_eq!(rep1.skipped.len(), 1);
    assert_eq!(obs1.usage.source_read_bytes, 4_096 + 6);
    assert!(obs1.checked.refused.contains_key("movie.mp4"));

    let entries: BTreeMap<String, FileStamp> = obs1
        .checked
        .opened
        .into_iter()
        .filter_map(|(k, v)| v.map(|s| (k, s)))
        .collect();
    let refused = obs1.checked.refused;
    let inputs = obs1.checked.inputs.expect("inputs");

    // Pass 2: unchanged -> both files stay unopened, 0 bytes read!
    let (_snap2, rep2, obs2) = scan_payloads_with_optional_control_snapshot(
        root.path(),
        data.path(),
        &snap1,
        &BTreeMap::new(),
        limits,
        &policy,
        false,
        ExtractionExecution::default(),
        None,
        None,
        None,
        Some(FileChecks {
            values: &mut values,
            environment: Environment::native(),
            limits: Default::default(),
            start: None,
            stored: Some(Stored {
                inputs,
                entries: &entries,
                refused: &refused,
            }),
            held_refusals: None,
        }),
        |_| Ok(None),
        |_, artifact, _, _| Ok(artifact.clone()),
    )?;
    // Early-stopped `movie.mp4` stays unopened (0 bytes read from it);
    // only `note.txt` (6 bytes, since dummy emit omits retained.profile) is opened.
    assert_eq!(obs2.checked.unopened_files, 1);
    assert_eq!(obs2.checked.opened_files, 1);
    assert_eq!(obs2.usage.source_read_bytes, 6);
    assert_eq!(rep2.skipped.len(), 1);

    // Pass 3: replace `movie.mp4` with valid text -> reopened and indexed!
    fs::write(&bin_path, "now plain text\n")?;
    let (snap3, rep3, obs3) = scan_payloads_with_optional_control_snapshot(
        root.path(),
        data.path(),
        &snap1,
        &BTreeMap::new(),
        limits,
        &policy,
        false,
        ExtractionExecution::default(),
        None,
        None,
        None,
        Some(FileChecks {
            values: &mut values,
            environment: Environment::native(),
            limits: Default::default(),
            start: None,
            stored: Some(Stored {
                inputs,
                entries: &entries,
                refused: &refused,
            }),
            held_refusals: None,
        }),
        |_| Ok(None),
        |_, artifact, _, _| Ok(artifact.clone()),
    )?;
    assert_eq!(snap3.artifacts.len(), 2);
    assert!(snap3.artifacts.contains_key("movie.mp4"));
    assert!(rep3.skipped.is_empty());
    assert_eq!(obs3.examined[""].omitted.files(), 0);

    // Pass 4 (R5): binary file changing during its short 4 KiB read -> `finish_identity_check`
    // sees `first != second` and fails with "source changed during scan".
    fs::write(&bin_path, &bin)?;
    struct ChangeBetweenReadings {
        inner: OffsetValues,
        target: std::path::PathBuf,
        calls: usize,
    }
    impl file_checks::ValueSource for ChangeBetweenReadings {
        fn file(&mut self, file: &fs::File, path: &Path) -> file_checks::Observation {
            let obs = self.inner.file(file, path);
            if path == self.target {
                self.calls += 1;
                if self.calls == 2
                    && let file_checks::Observation::Reliable(mut v) = obs
                {
                    v.modified_ns += 1_000_000;
                    return file_checks::Observation::Reliable(v);
                }
            }
            obs
        }
        fn now_unix_ns(&mut self) -> i64 {
            self.inner.now_unix_ns()
        }
        fn elapsed_ns(&mut self) -> i64 {
            self.inner.elapsed_ns()
        }
    }
    let mut mutator = ChangeBetweenReadings {
        inner: OffsetValues(file_checks::NativeValues::default()),
        target: root.path().canonicalize()?.join("movie.mp4"),
        calls: 0,
    };
    let err = scan_payloads_with_optional_control_snapshot(
        root.path(),
        data.path(),
        &empty(root.path())?,
        &BTreeMap::new(),
        limits,
        &policy,
        false,
        ExtractionExecution::default(),
        None,
        None,
        None,
        Some(FileChecks {
            values: &mut mutator,
            environment: Environment::native(),
            limits: Default::default(),
            start: None,
            stored: None,
            held_refusals: None,
        }),
        |_| Ok(None),
        |_, artifact, _, _| Ok(artifact.clone()),
    )
    .expect_err("R5: mid-read modification of binary file must fail scan");
    assert!(
        err.to_string().contains("source changed during scan"),
        "expected 'source changed during scan', got: {err}"
    );
    Ok(())
}

/// R6 & R8: hitting `read_bytes` right on a split multi-byte UTF-8 character
/// MUST fail as budget exhaustion (never accepted as complete, never misread as
/// NotText); an exact-fit budget indexes the whole file.
#[test]
fn budget_exhaustion_on_split_utf8_fails_budget_and_exact_fit_succeeds() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let mut content = vec![b'a'; 10_000];
    content[4095] = 0xC3;
    content[4096] = 0xA9; // 'é' straddling byte 4096
    let expected_hash = format!("{:x}", Sha256::digest(&content));
    fs::write(root.path().join("text.txt"), &content)?;

    // Budget = 4,096 bytes: stops right on the first byte of 'é' -> MUST fail budget!
    let err = scan_with_limits(
        root.path(),
        data.path(),
        &empty(root.path())?,
        ScanLimits {
            read_bytes: 4_096,
            ..Default::default()
        },
        &default_policy(),
    )
    .expect_err("R6: budget exhaustion mid-character must fail scan");
    assert!(
        err.to_string()
            .contains("workspace raw source read budget exhausted"),
        "expected budget error, got: {err}"
    );

    // Exact-fit budget = 10,000 bytes: succeeds and produces exact hash!
    let (snap, rep, obs) = scan_with_limits(
        root.path(),
        data.path(),
        &empty(root.path())?,
        ScanLimits {
            read_bytes: 10_000,
            ..Default::default()
        },
        &default_policy(),
    )?;
    assert_eq!(rep.indexed, 1);
    assert_eq!(snap.artifacts["text.txt"].content_hash, expected_hash);
    assert_eq!(obs.usage.source_read_bytes, 10_000);
    Ok(())
}

/// R12: mixed folder (code, docs, Office docx, PDF, binary files) preserves
/// exact artifacts, hashes, skip order, and omission totals while bounding
/// `source_read_bytes` and `extraction_coordinator_source_peak_bytes`.
#[test]
fn mixed_folder_preserves_report_order_and_artifacts_with_lower_bytes_read() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let code = "pub fn mix_order() -> i32 { 7 }\n";
    let md = "# Guide\n\nMixed folder notes.\n";
    let docx = include_bytes!("../../../fixtures/split/agent_document/export.docx");
    let mut big_bin = vec![0u8; 512 * 1024];
    big_bin[0] = 0;
    big_bin[1] = 0xFF;

    fs::write(root.path().join("01_code.rs"), code)?;
    fs::write(root.path().join("02_doc.pdf"), b"%PDF-1.7\n")?;
    fs::write(root.path().join("03_video.mp4"), &big_bin)?;
    fs::write(root.path().join("04_notes.md"), md)?;
    fs::write(root.path().join("05_report.docx"), docx)?;
    fs::write(root.path().join("06_archive.zip"), &big_bin)?;

    let (snap, rep, obs) = scan_with_limits(
        root.path(),
        data.path(),
        &empty(root.path())?,
        ScanLimits::default(),
        &default_policy(),
    )?;

    assert_eq!(
        snap.artifacts.keys().cloned().collect::<Vec<_>>(),
        vec!["01_code.rs", "04_notes.md", "05_report.docx"]
    );
    assert_eq!(
        snap.artifacts["01_code.rs"].content_hash,
        format!("{:x}", Sha256::digest(code.as_bytes()))
    );
    assert_eq!(
        snap.artifacts["04_notes.md"].content_hash,
        format!("{:x}", Sha256::digest(md.as_bytes()))
    );
    assert_eq!(
        snap.artifacts["05_report.docx"].content_hash,
        format!("{:x}", Sha256::digest(docx))
    );
    // Exact source order preserved in `report.skipped` (R12):
    let skipped_paths: Vec<&str> = rep.skipped.iter().map(|s| s.path.as_str()).collect();
    assert_eq!(
        skipped_paths,
        vec!["02_doc.pdf", "03_video.mp4", "06_archive.zip"]
    );
    assert_eq!(rep.skipped[0].code.as_deref(), Some("unsupported_format"));
    assert_eq!(rep.skipped[1].code.as_deref(), Some("extraction_failed"));
    assert_eq!(rep.skipped[1].reason, UNIFIED_NOT_TEXT);
    assert_eq!(rep.skipped[2].code.as_deref(), Some("extraction_failed"));
    assert_eq!(rep.skipped[2].reason, UNIFIED_NOT_TEXT);
    assert_eq!(obs.examined[""].omitted.files(), 3);
    // Only 4,096 B read from each 512 KiB binary, 0 B from PDF!
    assert_eq!(
        obs.usage.source_read_bytes,
        code.len() + md.len() + docx.len() + 2 * 4_096
    );
    assert!(
        rep.extraction_coordinator_source_peak_bytes < 512 * 1024,
        "peak bytes must stay well below 512 KiB binary size"
    );
    Ok(())
}

/// F7-B2-4: a file with a stored `RefusalCause::Format` refusal (e.g. a locked
/// `.sqlite` database) that is held in use on a later pass stays left out
/// (omitted + remembered refusal) and is NOT reported as in use; once unlocked
/// and replaced by valid text, it is indexed cleanly.
#[cfg(windows)]
#[test]
fn held_known_unsupported_file_stays_left_out_not_in_use() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;

    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    fs::write(root.path().join("notes.txt"), "indexed text\n")?;
    let mut db = b"SQLite format 3\0".to_vec();
    db.extend_from_slice(&[0u8, 0xFF, 0xFE, 0x01, 0x02]);
    let db_path = root.path().join("cache.sqlite");
    fs::write(&db_path, &db)?;

    let policy = default_policy();
    let limits = ScanLimits::default();
    let mut values = OffsetValues(file_checks::NativeValues::default());
    let (snap1, _rep1, obs1) = scan_payloads_with_optional_control_snapshot(
        root.path(),
        data.path(),
        &empty(root.path())?,
        &BTreeMap::new(),
        limits,
        &policy,
        false,
        ExtractionExecution::default(),
        None,
        None,
        None,
        Some(FileChecks {
            values: &mut values,
            environment: Environment::native(),
            limits: Default::default(),
            start: None,
            stored: None,
            held_refusals: None,
        }),
        |_| Ok(None),
        |_, artifact, _, _| Ok(artifact.clone()),
    )?;
    assert_eq!(snap1.artifacts.len(), 1);
    let stored_refusal: Refusal = obs1
        .checked
        .refused
        .get("cache.sqlite")
        .expect("pass 1 must store Format refusal for cache.sqlite")
        .clone();
    assert_eq!(stored_refusal.cause, file_checks::RefusalCause::Format);

    let entries: BTreeMap<String, FileStamp> = obs1
        .checked
        .opened
        .into_iter()
        .filter_map(|(k, v)| v.map(|s| (k, s)))
        .collect();
    let refused: BTreeMap<String, Refusal> = obs1.checked.refused;
    let inputs = obs1.checked.inputs.expect("inputs");

    // F7-RB-1 & F7-RB-2: even when `cache.sqlite` (a KNOWN_BINARY_EXTENSIONS
    // database) is modified AND held with a real Windows exclusive lock on a
    // full read (`stored: None`, `held_refusals: Some(...)`), it stays left out
    // while readable `notes.txt` is still opened.
    let mut modified_db = db.clone();
    modified_db.extend_from_slice(b"\x00extra page bytes");
    fs::write(&db_path, &modified_db)?;
    let hold = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&db_path)?;
    let (_snap2, rep2, obs2) = scan_payloads_with_optional_control_snapshot(
        root.path(),
        data.path(),
        &snap1,
        &BTreeMap::new(),
        limits,
        &policy,
        false,
        ExtractionExecution::default(),
        None,
        None,
        None,
        Some(FileChecks {
            values: &mut values,
            environment: Environment::native(),
            limits: Default::default(),
            start: None,
            stored: None,
            held_refusals: Some(StoredRefusals {
                inputs,
                refused: &refused,
            }),
        }),
        |_| Ok(None),
        |_, artifact, _, _| Ok(artifact.clone()),
    )?;

    assert!(
        obs2.in_use_paths.is_empty(),
        "F7-B2-4/F7-RB-1: held known-binary .sqlite must NOT be recorded in_use_paths: {:?}",
        obs2.in_use_paths
    );
    assert_eq!(
        obs2.checked.unopened_files, 0,
        "F7-RB-2: full read with held_refusals must still open every readable file"
    );
    assert!(
        obs2.usage.source_read_bytes >= "indexed text\n".len(),
        "F7-RB-2: readable notes.txt must be read on a full read"
    );
    assert!(
        obs2.examined
            .get("")
            .is_some_and(|e| e.omitted.files() == 1),
        "F7-B2-4: held known-unsupported file must remain counted as omitted: {:?}",
        obs2.examined
    );
    assert!(
        rep2.skipped
            .iter()
            .any(|s| s.path == "cache.sqlite" && s.code.as_deref() == Some("extraction_failed")),
        "F7-B2-4: skip must keep extraction_failed (not file_in_use): {:?}",
        rep2.skipped
    );
    assert!(
        obs2.checked.refused.contains_key("cache.sqlite"),
        "F7-B2-4: stored Format refusal must be preserved"
    );

    // Release lock and replace with valid text -> pass 3 indexes it cleanly.
    drop(hold);
    fs::write(&db_path, "replaced with valid utf8 text\n")?;
    let (snap3, rep3, obs3) = scan_payloads_with_optional_control_snapshot(
        root.path(),
        data.path(),
        &snap1,
        &BTreeMap::new(),
        limits,
        &policy,
        false,
        ExtractionExecution::default(),
        None,
        None,
        None,
        Some(FileChecks {
            values: &mut values,
            environment: Environment::native(),
            limits: Default::default(),
            start: None,
            stored: Some(Stored {
                inputs,
                entries: &entries,
                refused: &obs2.checked.refused,
            }),
            held_refusals: Some(StoredRefusals {
                inputs,
                refused: &obs2.checked.refused,
            }),
        }),
        |_| Ok(None),
        |_, artifact, _, _| Ok(artifact.clone()),
    )?;
    assert_eq!(snap3.artifacts.len(), 2);
    assert!(snap3.artifacts.contains_key("cache.sqlite"));
    assert!(rep3.skipped.is_empty());
    assert_eq!(obs3.examined[""].omitted.files(), 0);
    Ok(())
}

/// F7-RB-1: a non-binary-extension file whose stored Format refusal no longer
/// matches its size or modified time (for example `build.log` rewritten from
/// UTF-16 to UTF-8 while held open) MUST be reported as in use and drop its
/// old refusal; an unchanged non-binary file (`unchanged.dat`) that is held
/// keeps its stored refusal and stays left out.
#[cfg(windows)]
#[test]
fn held_changed_non_binary_file_is_in_use_while_unchanged_stays_left_out() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;

    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    fs::write(root.path().join("notes.txt"), "indexed text\n")?;
    let log_path = root.path().join("build.log");
    let same_size_path = root.path().join("same_size.log");
    let unchanged_path = root.path().join("unchanged.dat");
    // UTF-16LE with NUL bytes: refused as non-text on pass 1.
    let utf16_bytes = b"\xFF\xFEb\x00u\x00i\x00l\x00d\x00\n\x00";
    fs::write(&log_path, utf16_bytes)?;
    fs::write(&same_size_path, utf16_bytes)?;
    fs::write(&unchanged_path, b"raw\x00\xFF\xFEbinary")?;

    let policy = default_policy();
    let limits = ScanLimits::default();
    let mut values = OffsetValues(file_checks::NativeValues::default());
    let (snap1, _rep1, obs1) = scan_payloads_with_optional_control_snapshot(
        root.path(),
        data.path(),
        &empty(root.path())?,
        &BTreeMap::new(),
        limits,
        &policy,
        false,
        ExtractionExecution::default(),
        None,
        None,
        None,
        Some(FileChecks {
            values: &mut values,
            environment: Environment::native(),
            limits: Default::default(),
            start: None,
            stored: None,
            held_refusals: None,
        }),
        |_| Ok(None),
        |_, artifact, _, _| Ok(artifact.clone()),
    )?;
    assert!(obs1.checked.refused.contains_key("build.log"));
    assert!(obs1.checked.refused.contains_key("same_size.log"));
    assert!(obs1.checked.refused.contains_key("unchanged.dat"));

    let entries: BTreeMap<String, FileStamp> = obs1
        .checked
        .opened
        .into_iter()
        .filter_map(|(k, v)| v.map(|s| (k, s)))
        .collect();
    let refused: BTreeMap<String, Refusal> = obs1.checked.refused;
    let inputs = obs1.checked.inputs.expect("inputs");

    // Rewrite `build.log` with different size UTF-8 text and hold it.
    fs::write(&log_path, "now valid utf-8 text with a new size\n")?;
    // Rewrite `same_size.log` with the exact same byte length as UTF-8 and a
    // bumped modified time, then hold it.
    assert_eq!("valid utf-8!\n\n".len(), utf16_bytes.len());
    fs::write(&same_size_path, "valid utf-8!\n\n")?;
    {
        let f = fs::OpenOptions::new().write(true).open(&same_size_path)?;
        f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5))?;
    }
    let _hold_log = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&log_path)?;
    let _hold_same_size = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&same_size_path)?;
    // Hold `unchanged.dat` without modifying its bytes or metadata.
    let _hold_unchanged = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&unchanged_path)?;

    let (_snap2, rep2, obs2) = scan_payloads_with_optional_control_snapshot(
        root.path(),
        data.path(),
        &snap1,
        &BTreeMap::new(),
        limits,
        &policy,
        false,
        ExtractionExecution::default(),
        None,
        None,
        None,
        Some(FileChecks {
            values: &mut values,
            environment: Environment::native(),
            limits: Default::default(),
            start: None,
            stored: Some(Stored {
                inputs,
                entries: &entries,
                refused: &refused,
            }),
            held_refusals: Some(StoredRefusals {
                inputs,
                refused: &refused,
            }),
        }),
        |_| Ok(None),
        |_, artifact, _, _| Ok(artifact.clone()),
    )?;

    // Changed non-binary files MUST be reported as in use, NOT left out, and
    // their old refusals MUST NOT be kept.
    assert!(
        obs2.in_use_paths.contains_key("build.log"),
        "changed build.log must be in in_use_paths: {:?}",
        obs2.in_use_paths
    );
    assert!(
        obs2.in_use_paths.contains_key("same_size.log"),
        "mtime-changed same_size.log must be in in_use_paths: {:?}",
        obs2.in_use_paths
    );
    assert!(
        !obs2.checked.refused.contains_key("build.log"),
        "old refusal for changed build.log must be dropped"
    );
    assert!(
        !obs2.checked.refused.contains_key("same_size.log"),
        "old refusal for changed same_size.log must be dropped"
    );
    assert!(
        rep2.skipped
            .iter()
            .any(|s| s.path == "build.log" && s.code.as_deref() == Some("file_in_use")),
        "build.log skip must be file_in_use: {:?}",
        rep2.skipped
    );
    assert!(
        rep2.skipped
            .iter()
            .any(|s| s.path == "same_size.log" && s.code.as_deref() == Some("file_in_use")),
        "same_size.log skip must be file_in_use: {:?}",
        rep2.skipped
    );

    // Unchanged non-binary file stays left out with its stored refusal.
    assert!(
        !obs2.in_use_paths.contains_key("unchanged.dat"),
        "unchanged held file must NOT be in in_use_paths: {:?}",
        obs2.in_use_paths
    );
    assert!(
        obs2.checked.refused.contains_key("unchanged.dat"),
        "unchanged held file must preserve its stored Format refusal"
    );
    assert_eq!(obs2.examined[""].omitted.files(), 1);
    assert!(
        rep2.skipped
            .iter()
            .any(|s| s.path == "unchanged.dat" && s.code.as_deref() == Some("extraction_failed")),
        "unchanged.dat skip must remain extraction_failed: {:?}",
        rep2.skipped
    );
    Ok(())
}

/// F7-RB-4 / R3: a binary file whose suffix carries a selection ambiguity
/// warning (`.v`) stops early after the 4 KiB prefix, reports the selection
/// warning and omission, and does NOT remember a stored refusal.
#[test]
fn binary_file_with_selection_warning_reports_warning_and_remembers_no_refusal() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    fs::write(root.path().join("ok.txt"), "hello\n")?;
    let mut bin = vec![b'x'; 64 * 1024];
    bin[10] = 0;
    fs::write(root.path().join("ambig.v"), &bin)?;

    let policy = default_policy();
    let limits = ScanLimits::default();
    let mut values = OffsetValues(file_checks::NativeValues::default());
    let (snap, rep, obs) = scan_payloads_with_optional_control_snapshot(
        root.path(),
        data.path(),
        &empty(root.path())?,
        &BTreeMap::new(),
        limits,
        &policy,
        false,
        ExtractionExecution::default(),
        None,
        None,
        None,
        Some(FileChecks {
            values: &mut values,
            environment: Environment::native(),
            limits: Default::default(),
            start: None,
            stored: None,
            held_refusals: None,
        }),
        |_| Ok(None),
        |_, artifact, _, _| Ok(artifact.clone()),
    )?;

    assert_eq!(snap.artifacts.len(), 1);
    assert!(snap.artifacts.contains_key("ok.txt"));
    assert_eq!(obs.usage.source_read_bytes, 4_096 + "hello\n".len());
    assert!(
        rep.selection_diagnostics
            .iter()
            .any(|w| w.path == "ambig.v" && w.reason.contains("Ambiguous")),
        "selection ambiguity warning must be reported: {:?}",
        rep.selection_diagnostics
    );
    assert!(
        rep.skipped.iter().any(|s| s.path == "ambig.v"
            && s.reason == UNIFIED_NOT_TEXT
            && s.code.as_deref() == Some("extraction_failed")),
        "ambig.v must be skipped with unified non-text reason: {:?}",
        rep.skipped
    );
    assert_eq!(obs.examined[""].omitted.files(), 1);
    assert!(
        !obs.checked.refused.contains_key("ambig.v"),
        "R3: refused file with selection ambiguity warning must not be remembered"
    );
    Ok(())
}
