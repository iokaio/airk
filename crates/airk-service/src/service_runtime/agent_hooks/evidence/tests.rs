// SPDX-License-Identifier: Apache-2.0

use super::*;
use std::{fs, sync::atomic::AtomicBool};

fn read<'a>(root: &Path, flag: &'a AtomicBool) -> Evidence<'a> {
    Evidence::open(
        root,
        StopToken::new(flag, None),
        ReadLimits {
            files: 3,
            file_bytes: 8,
            total_bytes: 12,
        },
    )
    .unwrap()
}

#[test]
fn same_bytes_in_a_replacement_file_invalidate_the_citation() {
    let root = airk_host::test_support::tempdir().unwrap();
    let path = root.path().join("fact.md");
    fs::write(&path, "sample").unwrap();
    let flag = AtomicBool::new(false);
    let mut evidence = read(root.path(), &flag);
    assert_eq!(evidence.load("fact.md").unwrap().as_deref(), Some("sample"));
    assert!(evidence.verify_cited(root.path()).is_some());
    fs::rename(&path, root.path().join("previous.md")).unwrap();
    fs::write(&path, "sample").unwrap();
    assert!(evidence.verify_cited(root.path()).is_none());
}

#[test]
fn a_hard_link_is_not_an_evidence_file() {
    let root = airk_host::test_support::tempdir().unwrap();
    fs::write(root.path().join("one.md"), "same").unwrap();
    fs::hard_link(root.path().join("one.md"), root.path().join("alias.md")).unwrap();
    let flag = AtomicBool::new(false);
    let mut evidence = read(root.path(), &flag);
    assert_eq!(evidence.load("alias.md"), Err(ReadFailure::Unusable));
}

#[test]
fn no_receipt_is_created_without_a_retained_dependency() {
    let root = airk_host::test_support::tempdir().unwrap();
    let flag = AtomicBool::new(false);
    let evidence = read(root.path(), &flag);
    assert!(evidence.verify_cited(root.path()).is_none());
}

#[test]
fn growth_and_newly_present_files_invalidate_evidence() {
    let root = airk_host::test_support::tempdir().unwrap();
    let path = root.path().join("fact.md");
    fs::write(&path, "one").unwrap();
    let flag = AtomicBool::new(false);
    let mut evidence = read(root.path(), &flag);
    assert_eq!(evidence.load("fact.md").unwrap().as_deref(), Some("one"));
    assert_eq!(evidence.load("other.md").unwrap(), None);
    fs::write(root.path().join("other.md"), "new").unwrap();
    assert!(evidence.verify_cited(root.path()).is_none());
    let mut evidence = read(root.path(), &flag);
    evidence.load("fact.md").unwrap().unwrap();
    fs::write(&path, "now too large").unwrap();
    assert!(evidence.verify_cited(root.path()).is_none());
    assert_eq!(evidence.load("fact.md"), Err(ReadFailure::PerFile));
    let (bytes, result) = read_bounded(io::repeat(b'x'), 8);
    assert_eq!(bytes, 9);
    assert!(result.is_none());
}
