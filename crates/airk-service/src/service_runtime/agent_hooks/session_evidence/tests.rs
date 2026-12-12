// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service_runtime::agent_hooks::{
    budget::{ScanLimits, StopToken},
    evidence::ReadLimits,
};
use airk_core::identity::{Incarnation, RevisionToken};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, sync::atomic::AtomicBool};

fn digest(text: &str) -> Sha256Digest {
    Sha256Digest::from_bytes(Sha256::digest(text.as_bytes()).into())
}

fn candidate(
    source: EvidenceSource,
    path: &str,
    returned: Option<(u32, &[&str])>,
) -> EvidenceCandidate {
    EvidenceCandidate {
        source,
        observation: Observation {
            path: path.into(),
            first_line: returned.map(|(first, _)| first),
            last_line: returned.map(|(first, lines)| first + lines.len() as u32 - 1),
            line_sha256: returned.map_or_else(Vec::new, |(_, lines)| {
                lines.iter().map(|line| line_sha256(line)).collect()
            }),
        },
        indexed: None,
    }
}

fn indexed(source: EvidenceSource, text: &str) -> EvidenceCandidate {
    EvidenceCandidate {
        indexed: Some(IndexedRevision {
            index: IndexId::from_identity(Incarnation::from_bytes([7; 16])),
            source_root: None,
            publication: RevisionToken {
                incarnation: Incarnation::from_bytes([2; 16]),
                generation: 42,
                revision: digest("index-42"),
            },
            content_hash: Some(digest(text)),
        }),
        ..candidate(source, "docs.md", Some((2, &["matched line"])))
    }
}

fn work<'a>(
    root: &Path,
    token: StopToken<'a>,
    matches: usize,
    bytes: usize,
) -> (Evidence<'a>, ScanBudget<'a>) {
    (
        Evidence::open(
            root,
            token,
            ReadLimits {
                files: 8,
                file_bytes: 1024,
                total_bytes: 4096,
            },
        )
        .unwrap(),
        ScanBudget::new(token, ScanLimits { matches, bytes }),
    )
}

fn verify_sample(
    root: &Path,
    evidence: &mut Evidence<'_>,
    scan: &ScanBudget<'_>,
    candidates: &[EvidenceCandidate],
) -> Result<VerifiedSessionEvidence, Stop> {
    let activation = Activation {
        request: RequestIntents::default(),
        root: root.to_owned(),
        candidates: candidates.to_vec(),
    };
    verify(&activation, evidence, scan, |candidate| {
        candidates
            .iter()
            .any(|item| item.source == candidate.source && item.path() == candidate.path())
    })
}

#[test]
fn verifies_all_sources_and_preserves_physical_lines() {
    let root = airk_host::test_support::tempdir().unwrap();
    let text = "intro\r\nmatched line\r\n\r\n";
    fs::write(root.path().join("docs.md"), text).unwrap();
    let cancel = AtomicBool::new(false);
    let (mut evidence, scan) = work(root.path(), StopToken::new(&cancel, None), 100, 1000);
    let mut location = indexed(EvidenceSource::AirkLocations, text)
        .indexed
        .unwrap();
    location.content_hash = None;
    let inputs = [
        candidate(
            EvidenceSource::ClaudeRead,
            "docs.md",
            Some((2, &["matched line", ""])),
        ),
        candidate(
            EvidenceSource::GrepLines,
            "docs.md",
            Some((2, &["matched line"])),
        ),
        candidate(EvidenceSource::GrepFiles, "docs.md", None),
        candidate(EvidenceSource::Glob, "docs.md", None),
        indexed(EvidenceSource::AirkSearch, text),
        indexed(EvidenceSource::AirkRead, text),
        EvidenceCandidate {
            indexed: Some(location),
            ..candidate(EvidenceSource::AirkLocations, "docs.md", None)
        },
        candidate(EvidenceSource::PromptPath, "docs.md", None),
    ];
    let batch = verify_sample(root.path(), &mut evidence, &scan, &inputs).unwrap();
    assert!(batch.proof.unwrap().contains_file("docs.md"));
    assert_eq!(batch.items.len(), inputs.len());
    for (item, input) in batch.items.iter().zip(inputs) {
        assert_eq!(item.source, input.source);
        assert_eq!(item.path, input.path());
        assert_eq!(item.revision, digest(text));
        assert_eq!(
            item.lines,
            input.observation.first_line.unwrap_or(1)..=input.observation.last_line.unwrap_or(3)
        );
    }
    assert_eq!(batch.items[0].text, "matched line\r\n\r\n");
    assert_eq!(batch.items[1].text, "matched line\r\n");
    assert_eq!(batch.items[2].text, text);
}

#[test]
fn refuses_stale_lines_stale_indexed_bytes_unwitnessed_spans_and_absence() {
    let root = airk_host::test_support::tempdir().unwrap();
    fs::write(root.path().join("docs.md"), "intro\nmatched line\n").unwrap();
    let cancel = AtomicBool::new(false);
    let (mut evidence, scan) = work(root.path(), StopToken::new(&cancel, None), 100, 1000);
    let inputs = [
        candidate(
            EvidenceSource::ClaudeRead,
            "docs.md",
            Some((2, &["older line"])),
        ),
        candidate(EvidenceSource::GrepLines, "docs.md", Some((3, &[""]))),
        candidate(EvidenceSource::ClaudeRead, "docs.md", None),
        indexed(EvidenceSource::AirkSearch, "old header\nmatched line\n"),
        candidate(EvidenceSource::Glob, "missing.md", None),
        candidate(EvidenceSource::PromptPath, "../outside.md", None),
    ];
    let batch = verify_sample(root.path(), &mut evidence, &scan, &inputs).unwrap();
    assert!(batch.items.is_empty());
    assert!(batch.proof.is_none());
}

#[test]
fn budget_and_cancellation_refuse_partial_results() {
    let root = airk_host::test_support::tempdir().unwrap();
    fs::write(root.path().join("docs.md"), "intro\nmatched line\n").unwrap();
    let cancel = AtomicBool::new(false);
    let inputs = [candidate(EvidenceSource::PromptPath, "docs.md", None)];
    for (matches, bytes) in [(2, 1000), (100, 10), (100, 49)] {
        let (mut evidence, scan) = work(root.path(), StopToken::new(&cancel, None), matches, bytes);
        assert!(matches!(
            verify_sample(root.path(), &mut evidence, &scan, &inputs),
            Err(Stop::Limit)
        ));
    }
    let (mut evidence, scan) = work(root.path(), StopToken::new(&cancel, None), 100, 1000);
    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(matches!(
        verify_sample(root.path(), &mut evidence, &scan, &inputs),
        Err(Stop::Cancelled)
    ));
}

#[test]
fn reused_readers_charge_every_dependency_at_recheck() {
    let root = airk_host::test_support::tempdir().unwrap();
    fs::write(root.path().join("prior.md"), "x".repeat(500)).unwrap();
    fs::write(root.path().join("docs.md"), "hi\n").unwrap();
    let cancel = AtomicBool::new(false);
    let candidate = candidate(EvidenceSource::PromptPath, "docs.md", None);
    let inputs = [candidate];
    let token = StopToken::new(&cancel, None);
    let (mut evidence, scan) = work(root.path(), token, 100, 11);
    assert!(evidence.load("prior.md").unwrap().is_some());
    assert!(matches!(
        verify_sample(root.path(), &mut evidence, &scan, &inputs),
        Err(Stop::Limit)
    ));
    let scan = ScanBudget::new(
        token,
        ScanLimits {
            matches: 100,
            bytes: 512,
        },
    );
    let batch = verify_sample(root.path(), &mut evidence, &scan, &inputs).unwrap();
    let proof = batch.proof.unwrap();
    assert!(proof.contains_file("prior.md") && proof.contains_file("docs.md"));
    assert_eq!(scan.remaining().bytes, 0);
}

#[test]
fn one_line_grep_sources_remain_distinguishable() {
    let root = airk_host::test_support::tempdir().unwrap();
    fs::write(root.path().join("docs.md"), "one line\n").unwrap();
    let cancel = AtomicBool::new(false);
    let (mut evidence, scan) = work(root.path(), StopToken::new(&cancel, None), 100, 1000);
    let inputs = [
        candidate(
            EvidenceSource::GrepLines,
            "docs.md",
            Some((1, &["one line"])),
        ),
        candidate(EvidenceSource::GrepFiles, "docs.md", None),
        candidate(
            EvidenceSource::GrepFiles,
            "docs.md",
            Some((1, &["one line"])),
        ),
    ];
    let batch = verify_sample(root.path(), &mut evidence, &scan, &inputs).unwrap();
    let [lines, files] = batch.items.as_slice() else {
        panic!("expected two distinct sources")
    };
    assert_eq!(lines.text, files.text);
    assert_eq!(lines.lines, files.lines);
    assert_eq!(lines.source, EvidenceSource::GrepLines);
    assert_eq!(files.source, EvidenceSource::GrepFiles);
}

#[test]
fn an_unverified_publication_never_enters_the_verified_item() {
    let root = airk_host::test_support::tempdir().unwrap();
    let text = "intro\nmatched line\n";
    fs::write(root.path().join("docs.md"), text).unwrap();
    let cancel = AtomicBool::new(false);
    let (mut evidence, scan) = work(root.path(), StopToken::new(&cancel, None), 100, 1000);
    let mut input = indexed(EvidenceSource::AirkSearch, text);
    let reported = input.indexed.as_mut().unwrap();
    reported.publication.incarnation = Incarnation::from_bytes([255; 16]);
    reported.publication.generation = u64::MAX;
    let batch = verify_sample(root.path(), &mut evidence, &scan, &[input]).unwrap();
    let [
        VerifiedItem {
            source,
            path,
            revision,
            lines,
            text: current,
        },
    ] = batch.items.as_slice()
    else {
        panic!("expected a fresh working-tree witness")
    };
    assert_eq!(*source, EvidenceSource::AirkSearch);
    assert_eq!(path, "docs.md");
    assert_eq!(*revision, digest(text));
    assert_eq!(*lines, 2..=2);
    assert_eq!(current, "matched line\n");
}

#[test]
fn refuses_an_evidence_reader_for_another_worktree() {
    let root = airk_host::test_support::tempdir().unwrap();
    let foreign = airk_host::test_support::tempdir().unwrap();
    for tree in [&root, &foreign] {
        fs::write(tree.path().join("docs.md"), "identical\n").unwrap();
    }
    let cancel = AtomicBool::new(false);
    let (mut evidence, scan) = work(foreign.path(), StopToken::new(&cancel, None), 100, 1000);
    let inputs = [candidate(EvidenceSource::PromptPath, "docs.md", None)];
    assert!(matches!(
        verify_sample(root.path(), &mut evidence, &scan, &inputs),
        Err(Stop::Failed)
    ));
}

#[test]
fn scopes_snapshots_and_discards_previous_prompt_paths() {
    use airk_core::agent_assist::hook::HookClient;
    let mut sessions = Sessions::default();
    let policy = Policy::default();
    let key = SessionKey {
        client: HookClient::ClaudeCode,
        session: "one".into(),
        agent: None,
    };
    sessions.observe(&policy, &key, "C:/tree", 1);
    let request = RequestIntents::recognize("Review docs.md");
    sessions.set_activation(&key, "C:/tree", &request);
    sessions.note_session_evidence(
        &policy,
        &key,
        "C:/tree",
        candidate(EvidenceSource::Glob, "docs.md", None),
    );
    sessions.note_session_evidence(
        &policy,
        &key,
        "C:/tree",
        candidate(EvidenceSource::PromptPath, "docs.md", None),
    );
    let ticket = sessions.ticket(&key).unwrap();
    assert_eq!(
        sessions.activation(&key, &ticket, "C:/tree"),
        Some(&request)
    );
    assert!(sessions.activation(&key, &ticket, "C:/foreign").is_none());
    assert_eq!(sessions.session_evidence(&key, &ticket, "C:/tree").len(), 2);
    assert!(
        sessions
            .session_evidence(&key, &ticket, "C:/foreign")
            .is_empty()
    );
    sessions.new_turn(&key);
    assert!(
        sessions
            .session_evidence(&key, &ticket, "C:/tree")
            .is_empty()
    );
    let current = sessions.ticket(&key).unwrap();
    assert!(sessions.activation(&key, &current, "C:/tree").is_none());
    assert_eq!(
        sessions.session_evidence(&key, &current, "C:/tree").len(),
        1
    );
    sessions.forget_edited_ranges("C:/tree", &["docs.md".into()]);
    assert!(
        sessions
            .session_evidence(&key, &current, "C:/tree")
            .is_empty()
    );
}

#[test]
fn indexed_candidate_uses_only_its_catalog_source() {
    let revision = indexed(EvidenceSource::AirkSearch, "body").indexed.unwrap();
    let scoped = IndexSource {
        index: revision.index,
        id: SourceRootId::from_identity(Incarnation::from_bytes([4; 16])),
        singleton: false,
    };
    assert!(!scoped.admits(&revision));
    assert!(
        IndexSource {
            singleton: true,
            ..scoped
        }
        .admits(&revision)
    );
    assert!(!scoped.admits(&IndexedRevision {
        source_root: Some(SourceRootId::from_identity(Incarnation::from_bytes(
            [5; 16]
        ))),
        ..revision.clone()
    }));
    assert!(scoped.admits(&IndexedRevision {
        source_root: Some(scoped.id),
        ..revision
    }));
}
