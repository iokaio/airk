// SPDX-License-Identifier: Apache-2.0

use super::{super::budget::StopToken, *};
use airk_core::agent_assist::{Confidence, FileRole, TestLink, TestWitness, TestsTarget};
use std::{fs, sync::atomic::AtomicBool};

const SOURCE: &str = "pub(crate) fn calculate_total() -> i32 {\n    2\n}\n";
const TEST: &str = "#[test]\nfn fails() {\n    let result = crate::calculator::calculate_total();\n    assert_eq!(result, 1);\n}\n";
const EDIT: &str = "src/calculator.rs";
const TEST_PATH: &str = "src/calculator_tests.rs";

fn digest(text: &str) -> Sha256Digest {
    Sha256Digest::from_bytes(Sha256::digest(text.as_bytes()).into())
}

fn coverage(source: &str) -> CoveringTests {
    CoveringTests {
        schema: TESTS_SCHEMA.into(),
        target: TestsTarget {
            path: EDIT.into(),
            symbol: None,
        },
        target_hash: Some(digest(source).to_string()),
        hook_publication: Some("fixture-publication".into()),
        role: FileRole::Source,
        language: "rust".into(),
        catalog_entry: "rust".into(),
        symbols: vec!["calculate_total".into()],
        links: vec![TestLink {
            path: TEST_PATH.into(),
            evidence: LinkEvidence::Reference,
            confidence: Confidence::High,
            uses: vec!["calculate_total".into()],
            tests: vec!["fails".into()],
            witnesses: vec![TestWitness {
                test: "fails".into(),
                symbol: "calculate_total".into(),
                line: 3,
            }],
            verified_references: Vec::new(),
            content_hash: Some(digest(TEST).to_string()),
            framework: Some("builtin".into()),
        }],
        more_links: 0,
        commands: Vec::new(),
        note: None,
        examined: 1,
        examination_truncated: false,
        settings: None,
    }
}

#[test]
fn failure_link_checks_scope_annotations_on_the_canonical_coverage_reply() {
    let mut covered = coverage(SOURCE);
    covered.hook_publication = Some(format!("airk-r1:{}:1:{}", "0".repeat(32), digest(SOURCE)));
    let mut wire = serde_json::to_value(&covered).unwrap();
    wire["read_scope"] = json!({"source": "named", "index_ids": ["fixture"]});
    assert_eq!(
        decode_coverage(wire.clone(), "fixture", EDIT),
        Some(covered)
    );
    assert!(decode_coverage(wire.clone(), "another", EDIT).is_none());
    wire["read_scope"]["index_ids"] = json!(["fixture", "another"]);
    assert!(decode_coverage(wire, "fixture", EDIT).is_none());
}

fn fixture() -> tempfile::TempDir {
    let root = airk_host::test_support::tempdir().unwrap();
    fs::create_dir(root.path().join("src")).unwrap();
    for (path, text) in [
        (
            "Cargo.toml",
            "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\n",
        ),
        (
            "src/lib.rs",
            "mod calculator;\n#[cfg(test)]\nmod calculator_tests;\n",
        ),
        (EDIT, SOURCE),
        (TEST_PATH, TEST),
    ] {
        fs::write(root.path().join(path), text).unwrap();
    }
    root
}

fn edit(root: &Path, scan: &ScanBudget<'_>) -> Edit {
    install_edit(
        root,
        Located {
            index: "fixture".into(),
            root: root.display().to_string(),
            relative: String::new(),
        },
        1,
        EDIT.into(),
        vec![EditedRange {
            path: EDIT.into(),
            first_line: 2,
            line_sha256: vec![digest("    2")],
        }],
        scan,
    )
    .unwrap()
}

#[test]
fn failure_link_proves_one_edit_and_rejects_stale_index_and_live_replacement() {
    let root = fixture();
    let stop = AtomicBool::new(false);
    let scan = || ScanBudget::new(StopToken::new(&stop, None), SCAN_LIMITS);
    let edit = edit(root.path(), &scan());
    let possible = |publication: &CoveringTests| {
        prepare(
            Inputs {
                publication,
                edit: &edit,
                root: root.path(),
            },
            &scan(),
        )
    };

    let prepared = possible(&coverage(SOURCE)).unwrap();
    let [candidate] = prepared.candidates.as_slice() else {
        panic!("expected one link")
    };
    assert_eq!(candidate.proof.test, "calculator_tests::fails");
    assert_eq!(candidate.proof.test_line, 2);
    assert_eq!(candidate.proof.reference_line, 3);
    assert_eq!((candidate.edit_first, candidate.edit_last), (2, 2));
    assert!(prepared.snapshot.recheck(root.path(), &scan()).is_some());

    let stale = SOURCE.replace("    2", "    9");
    assert!(possible(&coverage(&stale)).is_none());
    fs::write(root.path().join(EDIT), &stale).unwrap();
    assert!(prepared.snapshot.recheck(root.path(), &scan()).is_none());
    assert!(
        possible(&coverage(&stale)).is_none(),
        "matching index still cannot attest the earlier edit"
    );
}

#[test]
fn failure_link_joins_only_exact_target_and_test() {
    let root = fixture();
    let stop = AtomicBool::new(false);
    let scan = ScanBudget::new(StopToken::new(&stop, None), SCAN_LIMITS);
    let edit = edit(root.path(), &scan);
    let prepared = prepare(
        Inputs {
            publication: &coverage(SOURCE),
            edit: &edit,
            root: root.path(),
        },
        &scan,
    )
    .unwrap();
    let directory = build_directory_digest("C:/fixture");
    let receipt = |package, target, name| receipts::FailedTest {
        package,
        target,
        name,
        build_directory: directory,
    };
    let test = "calculator_tests::fails";
    let selected = |failure| {
        join(
            &prepared.project,
            "c:/fixture",
            &prepared.candidates,
            &[failure],
            |_| true,
        )
        .is_ok()
    };
    assert!(selected(receipt("fixture", "fixture", test)));
    assert!(!selected(receipt("fixture", "other_target", test)));
    assert!(!selected(receipt("other_package", "fixture", test)));
    assert!(!selected(receipt(
        "fixture",
        "fixture",
        "other_tests::fails"
    )));
    assert!(!selected(receipts::FailedTest {
        build_directory: build_directory_digest("C:/other"),
        ..receipt("fixture", "fixture", test)
    }));
    let mut first = prepared.candidates[0].clone();
    let mut second = first.clone();
    second.proof.test = "calculator_tests::also_fails".into();
    let failed = [
        receipt("fixture", "fixture", test),
        receipt("fixture", "fixture", &second.proof.test),
    ];
    let pick = |candidates: &[Candidate], unshown: fn(&Candidate) -> bool| {
        join(
            &prepared.project,
            "C:/fixture",
            candidates,
            &failed,
            unshown,
        )
        .map(|candidate| candidate.proof.test.clone())
    };
    assert_eq!(
        pick(&[first.clone(), second.clone()], |candidate| {
            candidate.proof.test.ends_with("also_fails")
        })
        .unwrap(),
        second.proof.test
    );
    first.already_seen = true;
    assert_eq!(
        pick(&[first, second.clone()], |_| true).unwrap(),
        second.proof.test
    );
    assert!(matches!(
        join(
            &prepared.project,
            "C:/fixture",
            &prepared.candidates,
            &[],
            |_| true
        ),
        Err(Reason::ProofFailed)
    ));
}

#[cfg(any(unix, windows))]
#[test]
fn failure_link_detects_changed_bytes_with_restored_modified_time() {
    use std::fs::{File, FileTimes};
    let root = fixture();
    let stop = AtomicBool::new(false);
    let scan = || ScanBudget::new(StopToken::new(&stop, None), SCAN_LIMITS);
    let edit = edit(root.path(), &scan());
    let prepared = prepare(
        Inputs {
            publication: &coverage(SOURCE),
            edit: &edit,
            root: root.path(),
        },
        &scan(),
    )
    .unwrap();
    assert!(prepared.snapshot.recheck(root.path(), &scan()).is_some());

    let path = root.path().join(TEST_PATH);
    let earlier = fs::metadata(&path).unwrap();
    let modified = earlier.modified().unwrap();
    let changed = TEST.replace("assert_eq!(result, 1)", "assert_eq!(result, 9)");
    assert_ne!(changed, TEST);
    fs::write(&path, changed).unwrap();
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_times(FileTimes::new().set_modified(modified))
        .unwrap();
    let current = fs::metadata(&path).unwrap();
    assert_eq!(current.len(), earlier.len());
    assert_eq!(current.modified().unwrap(), modified);
    assert!(prepared.snapshot.recheck(root.path(), &scan()).is_none());
}

#[test]
fn failure_link_shadow_budget_counts_messages_once() {
    let policy = Policy {
        request_budget: 1,
        session_budget: 2,
        ..Policy::default()
    };
    let mut shadow = ShadowBudget::default();
    let mut ticket = Ticket {
        generation: 1,
        turn: 1,
        cwd: "fixture".into(),
    };
    assert!(!shadow.charge(&policy, &ticket, 101, 100));
    assert!(shadow.charge(&policy, &ticket, 100, 100));
    assert!(!shadow.charge(&policy, &ticket, 1, 100));
    ticket.turn += 1;
    assert!(shadow.charge(&policy, &ticket, 1, 100));
    ticket.turn += 1;
    assert!(!shadow.charge(&policy, &ticket, 1, 100));
    ticket.generation += 1;
    assert!(shadow.charge(&policy, &ticket, 1, 100));
}
