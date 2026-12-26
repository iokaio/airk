// SPDX-License-Identifier: Apache-2.0
//! Freshness of real publications. Each test supplies the service's job and
//! watcher sample, so nothing here waits for a watcher or sleeps.
use crate::{
    Kernel, RefreshRequest, RetainedCheck, SourceRootChanged,
    current::indexing::{Step, observing_steps},
    service_execution,
};
use airk_core::{
    agent_assist::document::DocumentRequest,
    evidence_read::{
        EvidenceMember, EvidenceMemberPage, EvidenceMemberReply, LineSpan, MemberOperation,
        MemberOutput, ReadOutput,
    },
    identity::{Incarnation, RevisionToken, Sha256Digest},
    index_freshness::{
        AttemptOutcome, FailureCode, FolderFreshness, FreshnessCoverage, FreshnessReason as Reason,
        IndexFreshness as State, Reconciliation, RefreshAttempt, RefreshJob, RefreshReceipt,
        SourceAttempt, SourceObservation, WatchEvidence, WatchOpening,
    },
    location_selection::Location,
    location_tree::TreeRoot,
    read_scope::ReadAudience,
    scoped_reads::MemberSelection,
    service::{ProjectRegistration, WorkerIdentity},
    service_resources::WorkAllowance,
    service_watch::{WatchMark, WatchReading},
    verification::{VerificationBudget, VerificationMode},
};
use anyhow::{Context, Result, bail};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

mod examinations;
mod generated_files;
mod resource_bodies;

struct Folder {
    _directory: tempfile::TempDir,
    root: PathBuf,
    data: PathBuf,
    identity: WorkerIdentity,
    kernel: Kernel,
    /// What the service's board says about this folder now.
    board: Arc<Mutex<Option<WatchReading>>>,
    /// Configured roots besides the folder itself.
    added: Vec<String>,
}

fn job(byte: u8) -> Sha256Digest {
    Sha256Digest::from_bytes([byte; 32])
}

/// A report of one watcher whose watch is never interrupted in these tests.
fn mark(changes: u64) -> WatchMark {
    WatchMark {
        watcher: Incarnation::from_bytes([8; 16]),
        configuration_epoch: 1,
        gap_epoch: Some(5),
        changes,
    }
}

impl Folder {
    fn new(files: &[(&str, &str)]) -> Result<Self> {
        let directory = tempfile::tempdir()?;
        let root = directory.path().join("source");
        let data = directory.path().join("data");
        std::fs::create_dir(&root)?;
        std::fs::create_dir(&data)?;
        for (name, text) in files {
            std::fs::write(root.join(name), text)?;
        }
        let (root, data) = (root.canonicalize()?, data.canonicalize()?);
        let project = ProjectRegistration::new(
            root.to_str().context("root")?.into(),
            data.to_str().context("data")?.into(),
            "fresh".into(),
        )?
        .binding;
        let identity = WorkerIdentity {
            service: Incarnation::from_bytes([1; 16]),
            worker: Incarnation::from_bytes([2; 16]),
            project,
            fencing_generation: 1,
        };
        let board = Arc::new(Mutex::new(None));
        let now = board.clone();
        let kernel = Kernel::open_service_collection(&root, Some(data.clone()), "fresh")?
            .with_service_freshness(identity, Arc::new(move || *now.lock().unwrap()))?;
        Ok(Self {
            _directory: directory,
            root,
            data,
            identity,
            kernel,
            board,
            added: vec![],
        })
    }

    /// Forty files. Rewriting them fills a first batch of 32 and leaves the
    /// rest for the last one.
    fn large() -> Result<Self> {
        let files = (0..40)
            .map(|file| (format!("note_{file:02}.txt"), format!("note {file:02}\n")))
            .collect::<Vec<_>>();
        let files = files
            .iter()
            .map(|(name, text)| (name.as_str(), text.as_str()))
            .collect::<Vec<_>>();
        Self::new(&files)
    }

    fn rewrite_large(&self, text: &str) -> Result<()> {
        for file in 0..40 {
            std::fs::write(
                self.root.join(format!("note_{file:02}.txt")),
                format!("{text} {file:02}\n"),
            )?;
        }
        Ok(())
    }

    fn publication(&self) -> Result<RevisionToken> {
        Ok(crate::current::runtime::revision(
            self.kernel.current_reader()?.token()?,
        ))
    }

    fn proof(&self) -> Result<Reconciliation> {
        self.kernel
            .current_reader()?
            .reconciliation()?
            .context("no reconciliation record")
    }

    fn files(&self) -> Result<Vec<String>> {
        Ok(self.kernel.list_files("", 100, 4096)?.paths)
    }

    /// Everything a reader can tell the selected index by.
    fn selected(&self) -> Result<(RevisionToken, Reconciliation, Vec<String>)> {
        Ok((self.publication()?, self.proof()?, self.files()?))
    }

    /// What the watcher says once it has closed the job with this number.
    fn reading(&self, changes: u64, closed: u8) -> Result<WatchReading> {
        Ok(WatchReading {
            report: 1,
            mark: mark(changes),
            pending: false,
            roots: Some(airk_ingest::root_identity::observe_roots(
                std::iter::once(self.root.to_str().context("root")?)
                    .chain(self.added.iter().map(String::as_str)),
            )?),
            closed: Some(job(closed)),
        })
    }

    /// The watcher's board changes. The worker's sample stays as it is.
    fn report(&self, now: Option<WatchReading>) {
        *self.board.lock().unwrap() = now;
    }

    /// The worker takes up a sample, and the board has not changed since.
    fn deliver(&self, sample: SourceObservation) -> Result<()> {
        self.report(sample.reading);
        self.kernel
            .observe_service_freshness(self.identity, Some(sample))
    }

    /// The service's sample with native watching, after `attempt`.
    fn observe(&self, reading: WatchReading, attempt: SourceAttempt) -> Result<()> {
        self.deliver(SourceObservation {
            watch: WatchEvidence::Native,
            reading: Some(reading),
            ..unwatched(attempt)
        })
    }

    /// Someone asked for this refresh. The watcher had counted `changes` then.
    fn request(id: u8, changes: u64) -> RefreshRequest {
        RefreshRequest {
            refresh: Some(RefreshAttempt {
                job_id: job(id),
                attempt: 1,
            }),
            explicit: true,
            watch: Some(WatchOpening {
                mode: WatchEvidence::Native,
                configuration_epoch: 1,
                mark: Some(mark(changes)),
            }),
        }
    }

    /// Someone asked for this refresh of a folder that is not watched.
    fn run_unwatched(&self, id: u8) -> Result<RefreshReceipt> {
        let (_, receipt) = self.kernel.refresh_service_sources(RefreshRequest {
            watch: Some(WatchOpening {
                mode: WatchEvidence::Off,
                configuration_epoch: 1,
                mark: None,
            }),
            ..Self::request(id, 0)
        })?;
        Ok(receipt)
    }

    fn run(&self, id: u8, changes: u64) -> Result<RefreshReceipt> {
        let (_, receipt) = self
            .kernel
            .refresh_service_sources(Self::request(id, changes))?;
        Ok(receipt)
    }

    /// Run one whole-folder refresh and describe it as the service would.
    fn refresh(&self, id: u8, changes: u64) -> Result<SourceAttempt> {
        let receipt = self.run(id, changes)?;
        assert_eq!(receipt.proof, self.proof()?, "the receipt is the proof");
        assert_eq!(receipt.proof.publication, self.publication()?);
        Ok(succeeded(&receipt))
    }

    fn expect(&self, state: State, reason: Option<Reason>) -> FolderFreshness {
        let answer = self.kernel.index_freshness();
        assert_eq!((answer.state, answer.reason), (state, reason), "{answer:?}");
        answer
    }
}

fn succeeded(receipt: &RefreshReceipt) -> SourceAttempt {
    SourceAttempt {
        job: receipt.proof.refresh.map(|refresh| refresh.job_id),
        attempt: receipt.proof.refresh.map(|refresh| refresh.attempt),
        outcome: AttemptOutcome::Succeeded,
        publication: Some(receipt.proof.publication),
        failure: None,
    }
}

fn unfinished(id: u8, outcome: AttemptOutcome, failure: Option<FailureCode>) -> SourceAttempt {
    SourceAttempt {
        job: Some(job(id)),
        attempt: Some(1),
        outcome,
        publication: None,
        failure,
    }
}

/// The service's sample with watching off.
fn unwatched(attempt: SourceAttempt) -> SourceObservation {
    SourceObservation {
        observed_unix_ms: 1,
        watch: WatchEvidence::Off,
        configuration_epoch: 1,
        reading: None,
        pending: false,
        paused: false,
        active: None,
        attempt: Some(attempt),
    }
}

#[test]
fn a_file_added_at_the_same_commit_is_a_change_while_earlier_citations_still_verify() -> Result<()>
{
    let folder = Folder::new(&[("policy.md", "# Policy\nKeep receipts.\n")])?;
    // Git has nothing to say here: HEAD names the same commit throughout.
    let head = folder.root.join(".git/HEAD");
    std::fs::create_dir(folder.root.join(".git"))?;
    std::fs::write(&head, "1111111111111111111111111111111111111111\n")?;
    let first = folder.refresh(1, 0)?;
    let proof = folder.proof()?;
    folder.observe(folder.reading(0, 1)?, first.clone())?;
    let current = folder.expect(State::Current, None);
    assert_eq!(current.checked_unix_ms, proof.completed_unix_ms);
    assert_eq!(current.describes, FreshnessCoverage::Folder);

    let cited = serde_json::to_value(
        folder
            .kernel
            .file_info_conditional("policy.md", &Default::default())?,
    )?;
    std::fs::write(folder.root.join("added.md"), "# Added\nA new rule.\n")?;
    folder.observe(folder.reading(1, 1)?, first)?;

    let receipt = folder.kernel.verify_returned_sources(
        &cited,
        VerificationBudget {
            mode: VerificationMode::Report,
            max_sources: 25,
            max_bytes: 16 * 1024 * 1024,
            deadline_ms: 2000,
        },
    )?;
    assert_eq!(receipt.status, "verified");
    let changed = folder.expect(State::ChangesDetected, None);
    assert_eq!(changed.changes, None, "nobody counted the changed files");
    assert_eq!(
        changed.last_reconciled_unix_ms,
        Some(proof.completed_unix_ms)
    );
    let wire = serde_json::to_string(&changed)?;
    assert!(!wire.contains("added.md"), "{wire}");
    assert_eq!(folder.files()?, ["policy.md"]);
    assert_eq!(
        std::fs::read_to_string(&head)?,
        "1111111111111111111111111111111111111111\n"
    );

    // This scan began after the watcher had counted that change.
    let second = folder.refresh(2, 1)?;
    folder.observe(folder.reading(1, 2)?, second)?;
    folder.expect(State::Current, None);
    assert_eq!(folder.files()?, ["added.md", "policy.md"]);
    Ok(())
}

#[test]
fn a_reply_whose_own_check_finds_a_changed_file_stops_saying_current() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n"), ("b.txt", "beta\n")])?;
    let first = folder.refresh(1, 0)?;
    let checked = folder.proof()?.completed_unix_ms;
    folder.observe(folder.reading(0, 1)?, first)?;
    let mut replies = ["a.txt", "b.txt"].map(|path| {
        let mut reply = serde_json::to_value(
            folder
                .kernel
                .file_info_conditional(path, &Default::default())
                .unwrap(),
        )
        .unwrap();
        reply["freshness"] = serde_json::to_value(folder.expect(State::Current, None)).unwrap();
        reply
    });
    // The watcher has not reported either of these yet.
    std::fs::write(folder.root.join("a.txt"), "other\n")?;
    std::fs::remove_file(folder.root.join("b.txt"))?;
    for reply in &mut replies {
        let receipt = folder.kernel.verify_returned_sources(
            reply,
            VerificationBudget {
                mode: VerificationMode::Report,
                max_sources: 25,
                max_bytes: 16 * 1024 * 1024,
                deadline_ms: 2000,
            },
        )?;
        airk_core::verification::attach_response(reply, receipt)?;
        assert_eq!(reply["freshness"]["state"], "changes_detected", "{reply}");
        assert_eq!(reply["freshness"]["last_reconciled_unix_ms"], checked);
        assert_eq!(
            reply["freshness"]["checked_unix_ms"],
            reply["source_verification"]["observed_to_unix_ms"]
        );
    }
    Ok(())
}

#[test]
fn a_reply_about_an_earlier_publication_never_borrows_the_newer_ones_check() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n")])?;
    let first = folder.refresh(1, 0)?;
    let earlier = folder.publication()?;
    folder.observe(folder.reading(0, 1)?, first)?;
    let answer = folder.kernel.publication_freshness(earlier);
    assert_eq!((answer.state, answer.reason), (State::Current, None));

    // Evidence was read, and then another publication was selected.
    std::fs::write(folder.root.join("a.txt"), "other\n")?;
    let second = folder.refresh(2, 1)?;
    let later = folder.publication()?;
    assert_ne!(earlier, later);
    folder.observe(folder.reading(1, 2)?, second)?;
    folder.expect(State::Current, None);
    assert_eq!(
        folder.kernel.publication_freshness(later).state,
        State::Current
    );
    let answer = folder.kernel.publication_freshness(earlier);
    assert_eq!(
        (answer.state, answer.reason),
        (State::Unknown, Some(Reason::ReconciliationInterrupted))
    );
    Ok(())
}

/// The sample of a folder that is watched and at rest after `receipt`.
fn at_rest(folder: &Folder, receipt: &RefreshReceipt, closed: u8) -> Result<SourceObservation> {
    Ok(SourceObservation {
        watch: WatchEvidence::Native,
        reading: Some(folder.reading(0, closed)?),
        ..unwatched(succeeded(receipt))
    })
}

/// One owner's selection of the whole folder.
fn authority(folder: &Folder) -> Result<crate::scoped_reads::SelectionReadAuthority> {
    let mut authority = crate::scoped_reads::tests::fixture(&folder.kernel.root_id());
    authority.backing = folder.identity.project;
    folder
        .kernel
        .observe_catalog_sources(authority.sources.clone())?;
    Ok(authority)
}

fn member(
    authority: &crate::scoped_reads::SelectionReadAuthority,
    operation: MemberOperation,
) -> EvidenceMember {
    EvidenceMember {
        audience: ReadAudience::Owner,
        index_id: authority.index_id,
        roots: vec![TreeRoot {
            source_root_id: authority.sources[0].source_root_id,
            aliases: Vec::new(),
        }],
        selection: MemberSelection {
            index_id: authority.index_id,
            arms: vec![authority.arms[0].1.clone()],
            exclude: Vec::new(),
            withheld: Vec::new(),
        },
        included: Vec::new(),
        excluded: Vec::new(),
        repositories: Vec::new(),
        refresh: None,
        operation,
    }
}

fn search_alpha() -> Result<MemberOperation> {
    Ok(MemberOperation::Search {
        input: serde_json::from_value(serde_json::json!({
            "query": "alpha", "kind": "definition"
        }))?,
        depth: 8,
    })
}

fn read_operation(
    path: &str,
    lines: Option<LineSpan>,
    continuation: Option<String>,
) -> Result<MemberOperation> {
    let mut request: DocumentRequest = serde_json::from_value(serde_json::json!({"path": path}))?;
    request.continuation = continuation;
    Ok(MemberOperation::Read {
        cited: None,
        request,
        lines,
        binding: Sha256Digest::from_bytes([9; 32]),
        payload_bytes: 16 * 1024,
    })
}

fn page(kernel: &Kernel, folder: &Folder, member: &EvidenceMember) -> Result<EvidenceMemberPage> {
    let deadline = Instant::now() + Duration::from_secs(120);
    match kernel.scoped_evidence_member(folder.identity.project, member, deadline)? {
        EvidenceMemberReply::Page(page) => Ok(*page),
        reply => bail!("expected a page, got {reply:?}"),
    }
}

/// A member's document comes from the publication of the rest of its reply. The
/// watcher's board is asked after the member opened its reader and before the
/// document is read, and that question publishes.
#[test]
fn a_document_stays_with_the_publication_of_its_member_read() -> Result<()> {
    let text = format!("# Long\n\n{}", "One cited paragraph.\n".repeat(1500));
    let folder = Folder::new(&[("long.md", &text)])?;
    let authority = authority(&folder)?;
    let first = folder.run(1, 0)?;
    let sample = at_rest(&folder, &first, 1)?;
    let armed = Arc::new(Mutex::new(None::<(u8, &str)>));
    let (publish, reading) = (armed.clone(), sample.reading);
    let (publisher, root) = (folder.kernel.clone(), folder.root.clone());
    let reader = Kernel::open_service_collection(&folder.root, Some(folder.data.clone()), "fresh")?
        .with_service_freshness(
            folder.identity,
            Arc::new(move || {
                if let Some((id, name)) = publish.lock().unwrap().take() {
                    std::fs::write(root.join(name), "# Added\n").unwrap();
                    publisher
                        .refresh_service_sources(Folder::request(id, 0))
                        .unwrap();
                }
                reading
            }),
        )?;
    reader.observe_service_freshness(folder.identity, Some(sample))?;
    let reader = reader.with_selection_reads(authority.clone())?;
    let ask = |continuation: Option<String>| -> Result<_> {
        let operation = read_operation("long.md", None, continuation)?;
        let page = page(&reader, &folder, &member(&authority, operation))?;
        let MemberOutput::Read(output) = page.output else {
            bail!("a read returns read output");
        };
        let ReadOutput::Document(reply) = *output else {
            bail!("a document returns a document page");
        };
        Ok((page.revision, page.freshness.state, reply))
    };
    let mut continuation = None;
    for (id, name) in [(2, "b.md"), (3, "c.md")] {
        let before = folder.publication()?;
        *armed.lock().unwrap() = Some((id, name));
        let (revision, state, reply) = ask(continuation)?;
        assert!(armed.lock().unwrap().is_none(), "the scan ran");
        assert_ne!(folder.publication()?, before);
        assert_eq!((revision, reply.revision), (before, before));
        assert!(!reply.locations.is_empty());
        assert_eq!(state, State::Unknown, "another publication replaced it");
        // The next turn reads a later page of the publication that is now selected.
        let (revision, _, reply) = ask(None)?;
        assert_eq!(revision, folder.publication()?);
        continuation = Some(reply.continuation.context("a later page")?);
    }
    Ok(())
}

/// Why the last attempt failed is in the folder's status and in no reply with
/// evidence.
#[test]
fn a_failed_attempt_is_explained_by_the_status_and_not_beside_evidence() -> Result<()> {
    let folder = Folder::new(&[
        ("a.rs", "pub fn alpha() {}\n"),
        ("notes.md", "# Notes\nKeep receipts.\n"),
    ])?;
    let authority = authority(&folder)?;
    folder.run(1, 0)?;
    let why = FailureCode::SourceUnavailable;
    folder.deliver(unwatched(unfinished(2, AttemptOutcome::Failed, Some(why))))?;
    let whole = folder.kernel.with_selection_reads(authority.clone())?;
    let lines = Some(LineSpan { start: 1, end: 2 });
    let at = Location {
        index_id: authority.index_id,
        source_root_id: authority.sources[0].source_root_id,
        path: "a.rs".into(),
    };
    for operation in [
        search_alpha()?,
        read_operation("a.rs", None, None)?,
        read_operation("notes.md", lines, None)?,
        read_operation("notes.md", None, None)?,
        MemberOperation::Locate {
            at: vec![at],
            files: true,
        },
    ] {
        let search = matches!(operation, MemberOperation::Search { .. });
        let page = page(&whole, &folder, &member(&authority, operation))?;
        assert_eq!(page.freshness.failure, None, "{page:?}");
        assert_eq!(page.freshness.state, State::Unknown);
        if search {
            // The whole folder was searched, so the reply still says that much.
            assert_eq!(page.freshness.describes, FreshnessCoverage::Folder);
            assert_eq!(page.freshness.reason, Some(Reason::ReconciliationFailed));
        }
    }
    let status = folder.expect(State::Unknown, Some(Reason::ReconciliationFailed));
    assert_eq!(status.failure, Some(why));
    Ok(())
}

/// A request keeps the publication that it opened. When another one is
/// selected before the answer is derived, the evidence stays and the answer is
/// not `current`, although the job view still shows the first one at rest.
#[test]
fn a_member_read_of_a_replaced_publication_is_never_current() -> Result<()> {
    let folder = Folder::new(&[("a.rs", "pub fn alpha() {}\n")])?;
    let authority = authority(&folder)?;
    let first = folder.run(1, 0)?;
    folder.deliver(at_rest(&folder, &first, 1)?)?;
    let member = member(&authority, search_alpha()?);
    let ask = |kernel: &Kernel| -> Result<_> {
        let deadline = Instant::now() + Duration::from_secs(120);
        let reply = kernel.scoped_evidence_member(folder.identity.project, &member, deadline)?;
        let EvidenceMemberReply::Page(page) = reply else {
            bail!("expected a page, got {reply:?}");
        };
        let MemberOutput::Search(found) = page.output else {
            bail!("a search returns search output");
        };
        let paths: Vec<_> = found.hits.into_iter().map(|hit| hit.result.path).collect();
        assert_eq!(paths, ["a.rs"]);
        Ok((page.revision, page.freshness))
    };
    let whole = folder.kernel.with_selection_reads(authority)?;
    let held = whole.for_scoped_read_request()?;
    let p1 = first.proof.publication;
    let (read, derived) = ask(&held)?;
    assert_eq!((read, derived.state), (p1, State::Current));

    // The answer is derived. What is published now changes neither the answer
    // nor the evidence that the request goes on to read.
    std::fs::write(folder.root.join("b.rs"), "pub fn beta() {}\n")?;
    let second = folder.run(2, 0)?;
    assert_ne!(second.proof.publication, p1);
    assert_eq!(derived.state, State::Current);
    assert_eq!(derived.checked_unix_ms, first.proof.completed_unix_ms);

    // Derived now, for the same evidence and with the same job view.
    let (read, freshness) = ask(&held)?;
    assert_eq!(read, p1);
    assert_eq!(
        (freshness.state, freshness.reason),
        (State::Unknown, Some(Reason::ReconciliationInterrupted))
    );
    // While the job view shows a running scan, that is the answer.
    let running = RefreshJob::simple(job(3), 1, None);
    folder.deliver(SourceObservation {
        active: Some(running),
        ..at_rest(&folder, &first, 1)?
    })?;
    let (read, freshness) = ask(&held)?;
    assert_eq!(read, p1);
    assert_eq!(
        (freshness.state, freshness.job),
        (State::Refreshing, Some(running))
    );
    // A read of one file describes a selection. It says no more than that the
    // evidence for `current` is missing, with the same scan running.
    let lines = Some(LineSpan { start: 1, end: 1 });
    let operation = read_operation("a.rs", lines, None)?;
    let narrowed = page(
        &held,
        &folder,
        &EvidenceMember {
            operation,
            ..member.clone()
        },
    )?;
    assert_eq!(narrowed.revision, p1);
    let freshness = narrowed.freshness;
    assert_eq!(
        (freshness.describes, freshness.state, freshness.reason),
        (
            FreshnessCoverage::Selection,
            State::Unknown,
            Some(Reason::EvidenceUnavailable)
        )
    );
    assert_eq!((freshness.job, freshness.changes), (None, None));
    // A new request reads the new publication and gets its answer.
    folder.deliver(at_rest(&folder, &second, 2)?)?;
    let (read, freshness) = ask(&whole)?;
    assert_eq!(
        (read, freshness.state),
        (second.proof.publication, State::Current)
    );
    Ok(())
}

/// The selected publication is looked at last and as one observation. A batch
/// that was published after every other input was read counts, and so does a
/// rebuilt index that is switched in after the look has read the old slot. The
/// evidence stays that of the first publication.
#[test]
fn a_publication_just_before_or_during_the_last_look_is_noticed() -> Result<()> {
    for at in [super::Look::Inputs, super::Look::Slot] {
        let folder = Folder::new(&[("a.rs", "pub fn alpha() {}\n")])?;
        let authority = authority(&folder)?;
        let first = folder.run(1, 0)?;
        folder.deliver(at_rest(&folder, &first, 1)?)?;
        let member = member(&authority, search_alpha()?);
        let held = folder
            .kernel
            .with_selection_reads(authority)?
            .for_scoped_read_request()?
            .with_read_wait(|_| panic!("a changed selection is not looked at again"));
        let before = page(&held, &folder, &member)?;
        assert_eq!(before.freshness.state, State::Current);

        let (publisher, added) = (folder.kernel.clone(), folder.root.join("b.rs"));
        let act = move || {
            std::fs::write(&added, "pub fn alpha() {}\n").unwrap();
            let request = Folder::request(2, 0);
            if at == super::Look::Slot {
                publisher.rebuild_service_for(job(2), request).unwrap();
            } else {
                publisher.refresh_service_sources(request).unwrap();
            }
        };
        super::INTERRUPTION.with_borrow_mut(|next| *next = Some((at, Box::new(act))));
        let after = page(&held, &folder, &member)?;
        assert!(super::INTERRUPTION.with_borrow(Option::is_none), "it ran");
        let selected = folder.kernel.refresh_service_snapshot()?;
        let now = super::revision(selected.current_reader()?.token()?);
        assert_ne!(now, first.proof.publication);
        assert_eq!(
            now.incarnation != first.proof.publication.incarnation,
            at == super::Look::Slot
        );
        assert_eq!(after.revision, first.proof.publication);
        assert_eq!(
            serde_json::to_value(&after.output)?,
            serde_json::to_value(&before.output)?
        );
        assert_eq!(
            (after.freshness.state, after.freshness.reason),
            (State::Unknown, Some(Reason::ReconciliationInterrupted))
        );
    }
    Ok(())
}

/// The manifest lock, held as a writer holds it until it is dropped.
fn hold_manifest(folder: &Folder) -> Result<Arc<Mutex<Option<std::fs::File>>>> {
    let manifest = std::fs::File::options()
        .read(true)
        .write(true)
        .open(folder.data.join("collections-1.4/fresh/manifest.lock"))?;
    manifest.try_lock()?;
    Ok(Arc::new(Mutex::new(Some(manifest))))
}

/// A writer often holds the manifest right after a job, when the caller of the
/// refresh reads its result. The last look then waits a moment. What it sees
/// afterwards is the answer: the same publication, or another one, which is
/// not looked at again. It ends at once when the caller has left.
#[test]
fn the_last_look_waits_a_moment_for_a_busy_manifest() -> Result<()> {
    #[derive(Clone, Copy, PartialEq)]
    enum Meanwhile {
        Released,
        Published,
        Left,
    }
    for (meanwhile, state, reason) in [
        (Meanwhile::Released, State::Current, None),
        (
            Meanwhile::Published,
            State::Unknown,
            Some(Reason::ReconciliationInterrupted),
        ),
        (
            Meanwhile::Left,
            State::Unknown,
            Some(Reason::EvidenceUnavailable),
        ),
    ] {
        let folder = Folder::new(&[("a.rs", "pub fn alpha() {}\n")])?;
        let authority = authority(&folder)?;
        let first = folder.run(1, 0)?;
        folder.deliver(at_rest(&folder, &first, 1)?)?;
        let member = member(&authority, search_alpha()?);
        let held = folder
            .kernel
            .with_selection_reads(authority)?
            .for_scoped_read_request()?;
        let before = page(&held, &folder, &member)?;

        let manifest = hold_manifest(&folder)?;
        let asked = Arc::new(AtomicUsize::new(0));
        let (lock, asking) = (manifest.clone(), asked.clone());
        let (publisher, added) = (folder.kernel.clone(), folder.root.join("b.rs"));
        let held = held.with_read_wait(move |_| {
            if asking.fetch_add(1, Ordering::SeqCst) == 0 && meanwhile != Meanwhile::Left {
                drop(lock.lock().unwrap().take());
                if meanwhile == Meanwhile::Published {
                    std::fs::write(&added, "pub fn alpha() {}\n").unwrap();
                    publisher
                        .refresh_service_sources(Folder::request(2, 0))
                        .unwrap();
                }
            }
            meanwhile != Meanwhile::Left
        });
        let after = page(&held, &folder, &member)?;
        assert_eq!(
            (after.freshness.state, after.freshness.reason),
            (state, reason)
        );
        assert_eq!(after.revision, first.proof.publication);
        assert_eq!(
            serde_json::to_value(&after.output)?,
            serde_json::to_value(&before.output)?
        );
        // Once before the pause and once after it; a caller that left is asked once.
        let left = meanwhile == Meanwhile::Left;
        assert_eq!(asked.load(Ordering::SeqCst), if left { 1 } else { 2 });
        assert_eq!(manifest.lock().unwrap().is_some(), left);
    }
    Ok(())
}

/// A new read selects its slot under the same lock, and waits for it as long.
#[test]
fn a_new_read_waits_a_moment_for_a_busy_manifest() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n")])?;
    let first = folder.run(1, 0)?;
    let manifest = hold_manifest(&folder)?;
    let refused = folder.kernel.clone().with_read_wait(|_| false);
    let error = refused
        .refresh_service_snapshot()
        .err()
        .context("refused")?;
    let hint = crate::retrieval_retry::read_retry_hint(&error).context("typed refusal")?;
    assert_eq!((hint.code, hint.retry_after_ms), ("selection_busy", 25));

    let lock = manifest.clone();
    let patient = folder.kernel.clone().with_read_wait(move |_| {
        drop(lock.lock().unwrap().take());
        true
    });
    let read = patient.refresh_service_snapshot()?.current_reader()?;
    assert_eq!(super::revision(read.token()?), first.proof.publication);
    assert!(manifest.lock().unwrap().is_none());
    Ok(())
}

/// A page is delivered also while the manifest stays held, which it is until
/// the reply is here, and says that the evidence for `current` is missing.
#[test]
fn a_page_is_delivered_while_the_last_look_is_blocked() -> Result<()> {
    let folder = Folder::new(&[("a.rs", "pub fn alpha() {}\n")])?;
    let authority = authority(&folder)?;
    let first = folder.run(1, 0)?;
    folder.deliver(at_rest(&folder, &first, 1)?)?;
    let member = member(&authority, search_alpha()?);
    let held = folder
        .kernel
        .with_selection_reads(authority)?
        .for_scoped_read_request()?;
    let before = page(&held, &folder, &member)?;
    let manifest = hold_manifest(&folder)?;
    let blocked = page(&held, &folder, &member)?;
    drop(manifest);
    assert_eq!(blocked.revision, first.proof.publication);
    assert_eq!(
        serde_json::to_value(&blocked.output)?,
        serde_json::to_value(&before.output)?
    );
    assert_eq!(
        (blocked.freshness.state, blocked.freshness.reason),
        (State::Unknown, Some(Reason::EvidenceUnavailable))
    );
    let after = page(&held, &folder, &member)?;
    assert_eq!(after.freshness.state, State::Current);
    Ok(())
}

/// The selected publication is looked up after everything else, so one that
/// arrives while the evidence is collected counts.
#[test]
fn a_publication_during_the_look_at_the_watcher_is_noticed() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n")])?;
    let first = folder.run(1, 0)?;
    let sample = at_rest(&folder, &first, 1)?;
    let armed = Arc::new(AtomicBool::new(false));
    let (publish, reading) = (armed.clone(), sample.reading);
    let (publisher, added) = (folder.kernel.clone(), folder.root.join("b.txt"));
    let reader = Kernel::open_service_collection(&folder.root, Some(folder.data.clone()), "fresh")?
        .with_service_freshness(
            folder.identity,
            Arc::new(move || {
                if publish.swap(false, Ordering::SeqCst) {
                    std::fs::write(&added, "beta\n").unwrap();
                    publisher
                        .refresh_service_sources(Folder::request(2, 0))
                        .unwrap();
                }
                reading
            }),
        )?;
    reader.observe_service_freshness(folder.identity, Some(sample))?;
    assert_eq!(reader.index_freshness().state, State::Current);
    armed.store(true, Ordering::SeqCst);
    let answer = reader.index_freshness();
    assert!(!armed.load(Ordering::SeqCst), "the scan ran");
    assert_ne!(folder.publication()?, first.proof.publication);
    assert_eq!(
        (answer.state, answer.reason),
        (State::Unknown, Some(Reason::ReconciliationInterrupted))
    );
    Ok(())
}

#[test]
fn a_rename_and_a_deletion_are_accounted_for_only_by_the_next_full_scan() -> Result<()> {
    let folder = Folder::new(&[
        ("a.txt", "alpha\n"),
        ("b.txt", "beta\n"),
        ("c.txt", "gamma\n"),
    ])?;
    let first = folder.refresh(1, 0)?;
    let proof = folder.proof()?;
    std::fs::rename(folder.root.join("a.txt"), folder.root.join("z.txt"))?;
    std::fs::remove_file(folder.root.join("b.txt"))?;
    folder.observe(folder.reading(3, 1)?, first)?;
    folder.expect(State::ChangesDetected, None);
    assert_eq!(folder.files()?, ["a.txt", "b.txt", "c.txt"]);

    let second = folder.refresh(2, 3)?;
    assert_ne!(folder.publication()?, proof.publication);
    folder.observe(folder.reading(3, 2)?, second)?;
    folder.expect(State::Current, None);
    assert_eq!(folder.files()?, ["c.txt", "z.txt"]);
    Ok(())
}

#[test]
fn a_refresh_that_finds_nothing_dates_the_same_publication_with_watching_off() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n")])?;
    let earlier = folder.run_unwatched(1)?;
    let waited = folder.run_unwatched(2)?;
    assert_eq!(waited.proof.publication, earlier.proof.publication);
    assert_eq!(
        waited.proof.refresh,
        Some(RefreshAttempt {
            job_id: job(2),
            attempt: 1
        })
    );
    let publication = waited.proof.publication;
    let receipt = |id, attempt, publication| {
        folder.kernel.refresh_receipt(
            RefreshAttempt {
                job_id: job(id),
                attempt,
            },
            publication,
        )
    };
    assert_eq!(receipt(2, 1, publication)?.as_ref(), Some(&waited));
    // An earlier job, another attempt and another publication have none.
    assert_eq!(receipt(1, 1, publication)?, None);
    assert_eq!(receipt(2, 2, publication)?, None);
    assert_eq!(
        receipt(
            2,
            1,
            RevisionToken {
                generation: publication.generation + 1,
                ..publication
            }
        )?,
        None
    );

    folder.deliver(unwatched(succeeded(&waited)))?;
    let passive = folder.expect(State::Unknown, Some(Reason::Unwatched));
    assert_eq!(
        passive.last_reconciled_unix_ms,
        Some(waited.proof.completed_unix_ms)
    );
    let answer = folder.kernel.freshness_after_refresh(&waited);
    assert_eq!(
        (answer.state, answer.reason, answer.checked_unix_ms),
        (
            State::Current,
            Some(Reason::Unwatched),
            waited.proof.completed_unix_ms
        )
    );
    // An earlier refresh no longer vouches once a newer one has finished, and
    // another attempt of the same job is another scan.
    let mut retried = waited.clone();
    retried.proof.refresh.as_mut().unwrap().attempt = 2;
    for other in [earlier, retried] {
        let answer = folder.kernel.freshness_after_refresh(&other);
        assert_eq!(
            (answer.state, answer.reason),
            (State::Unknown, Some(Reason::Unwatched))
        );
    }
    Ok(())
}

/// The scan is stored before the service's sample can say that its job ended.
#[test]
fn a_waited_refresh_claims_nothing_while_its_job_or_later_work_is_outstanding() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n")])?;
    let earlier = folder.run_unwatched(1)?;
    let waited = folder.run_unwatched(2)?;
    assert_eq!(waited.proof.publication, earlier.proof.publication);
    let answer = |sample| -> Result<(State, Option<Reason>)> {
        folder.deliver(sample)?;
        let answer = folder.kernel.freshness_after_refresh(&waited);
        Ok((answer.state, answer.reason))
    };
    let outstanding = (State::Unknown, Some(Reason::ReconciliationPending));
    // The sample still names the earlier job, with the very same publication.
    assert_eq!(answer(unwatched(succeeded(&earlier)))?, outstanding);
    // A request that came later carries no file time, and needs none.
    let later = SourceObservation {
        pending: true,
        ..unwatched(succeeded(&waited))
    };
    assert_eq!(answer(later.clone())?, outstanding);
    let paused = (State::Unknown, Some(Reason::Paused));
    assert_eq!(
        answer(SourceObservation {
            paused: true,
            ..later.clone()
        })?,
        paused
    );
    let running = RefreshJob::simple(job(3), 1, None);
    // Paused work is not refreshing, whatever else the sample says.
    assert_eq!(
        answer(SourceObservation {
            paused: true,
            active: Some(running),
            ..later.clone()
        })?,
        paused
    );
    assert_eq!(
        answer(SourceObservation {
            active: Some(running),
            ..later.clone()
        })?,
        (State::Refreshing, None)
    );
    // An impossible sample is refused, and the one before it stays.
    let impossible = SourceObservation {
        active: Some(RefreshJob {
            processed: 2,
            total: Some(1),
            ..running
        }),
        ..later
    };
    assert!(folder.deliver(impossible).is_err());
    folder.expect(State::Refreshing, None);
    assert_eq!(
        answer(unwatched(succeeded(&waited)))?,
        (State::Current, Some(Reason::Unwatched))
    );
    Ok(())
}

#[test]
fn an_explicit_refresh_becomes_visible_in_one_step() -> Result<()> {
    let folder = Folder::large()?;
    folder.run(1, 0)?;
    let before = folder.selected()?;
    folder.rewrite_large("rewritten")?;
    std::fs::write(folder.root.join("added.txt"), "added\n")?;

    let (reader, expected) = (folder.kernel.clone(), before.0);
    let steps = std::rc::Rc::new(std::cell::RefCell::new(vec![]));
    let seen = steps.clone();
    let receipt = observing_steps(
        move |step| {
            let visible = crate::current::runtime::revision(reader.current_reader()?.token()?);
            assert_eq!(visible, expected, "{step:?} changed what readers see");
            let files = reader.list_files("", 100, 4096)?.paths;
            assert!(!files.contains(&"added.txt".to_owned()), "{step:?}");
            seen.borrow_mut().push(step);
            Ok(())
        },
        || folder.run(2, 0),
    )?;
    // A slow machine may stage more than one batch.
    let mut steps = steps.borrow().clone();
    steps.dedup();
    assert_eq!(
        steps,
        [
            Step::Identifying,
            Step::Staged,
            Step::Scanned,
            Step::Identifying,
            Step::Publishing,
            Step::Committing
        ]
    );
    let after = folder.selected()?;
    assert_eq!(after.0.generation, before.0.generation + 1);
    assert_eq!(after.0, receipt.proof.publication);
    assert_eq!(after.1, receipt.proof);
    assert_eq!(after.2.len(), 41);

    // An automatic scan of the same folder stays progressive.
    folder.rewrite_large("again")?;
    folder.kernel.index_service_sources()?;
    assert!(folder.publication()?.generation > after.0.generation + 1);
    Ok(())
}

/// The publication and its dated check outlive a refresh that stops anywhere
/// before its one commit, for either reason.
#[test]
fn a_refresh_that_stops_before_its_commit_changes_nothing() -> Result<()> {
    let folder = Folder::large()?;
    let earlier = folder.run(1, 0)?;
    let before = folder.selected()?;
    let scope = service_execution::ExecutionScope::new();
    scope.install(&folder.data, folder.identity)?;

    let stop = |case: u8, at: Option<Step>, cancel: bool| -> Result<anyhow::Error> {
        let _bound = scope.bind_thread();
        let grant = WorkAllowance {
            id: Incarnation::from_bytes([case; 16]),
            identity: folder.identity,
            job: job(case),
            extraction_threads: 1,
            inference_threads: 1,
            working_memory_bytes: 256 << 20,
            background_io_bytes_per_second: 32 << 20,
            ttl_ms: 300_000,
        };
        service_execution::activate(&grant)?;
        let (identity, id) = (folder.identity, grant.id);
        let halt = move || -> Result<()> {
            if cancel {
                service_execution::control(identity, id, false, true)
            } else {
                anyhow::bail!("injected failure")
            }
        };
        let error = service_execution::run(grant, || {
            if at.is_none() {
                halt()?;
            }
            observing_steps(
                move |step| if Some(step) == at { halt() } else { Ok(()) },
                || folder.run(case, 0),
            )
        })
        .err()
        .context("a stopped refresh completed")?;
        assert_eq!(
            error.is::<service_execution::Canceled>(),
            cancel,
            "{at:?}: {error:#}"
        );
        Ok(error)
    };

    let mut case = 10;
    let mut check = |at: Option<Step>, cancel: bool| -> Result<()> {
        case += 1;
        let error = stop(case, at, cancel)?;
        assert_eq!(folder.selected()?, before, "{at:?} cancel={cancel}");
        if at.is_some() || cancel {
            let retained = error
                .downcast_ref::<RetainedCheck>()
                .context("the error does not name what is still selected")?;
            assert_eq!(retained.publication, before.0);
            assert_eq!(retained.reconciliation.as_ref(), Some(&before.1));
        }
        // The attempt ended without success, so nothing is vouched for, and
        // the last check keeps its date.
        let (outcome, failure, reason) = if cancel {
            (
                AttemptOutcome::Canceled,
                None,
                Reason::ReconciliationInterrupted,
            )
        } else {
            (
                AttemptOutcome::Failed,
                Some(FailureCode::RefreshFailed),
                Reason::ReconciliationFailed,
            )
        };
        folder.observe(folder.reading(0, case)?, unfinished(case, outcome, failure))?;
        let answer = folder.expect(State::Unknown, Some(reason));
        assert_eq!(answer.failure, failure);
        assert_eq!(
            answer.last_reconciled_unix_ms,
            Some(before.1.completed_unix_ms)
        );
        assert_eq!(
            folder.kernel.freshness_after_refresh(&earlier).state,
            State::Unknown
        );
        Ok(())
    };
    // Nothing has changed yet, so only the check would be recorded.
    for cancel in [false, true] {
        check(Some(Step::Recording), cancel)?;
    }
    folder.rewrite_large("rewritten")?;
    for at in [None, Some(Step::Staged), Some(Step::Committing)] {
        for cancel in [false, true] {
            check(at, cancel)?;
        }
    }
    // The stopped attempts left nothing behind that blocks the next one.
    let receipt = folder.run(40, 0)?;
    assert_eq!(
        receipt.proof.publication.generation,
        before.0.generation + 1
    );
    Ok(())
}

#[test]
fn a_refresh_whose_folder_is_gone_keeps_the_publication_and_says_so() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n")])?;
    folder.run(1, 0)?;
    let before = folder.selected()?;
    let reading = folder.reading(0, 1)?;
    let away = folder.root.with_file_name("away");
    std::fs::rename(&folder.root, &away)?;
    assert!(folder.run(2, 0).is_err());
    std::fs::rename(&away, &folder.root)?;

    assert_eq!(folder.selected()?, before);
    folder.observe(
        reading,
        unfinished(
            2,
            AttemptOutcome::Failed,
            Some(FailureCode::SourceUnavailable),
        ),
    )?;
    let answer = folder.expect(State::Unknown, Some(Reason::ReconciliationFailed));
    assert_eq!(answer.failure, Some(FailureCode::SourceUnavailable));
    assert_eq!(
        answer.last_reconciled_unix_ms,
        Some(before.1.completed_unix_ms)
    );
    // A read's own reply does not repeat the folder's failure.
    assert_eq!(folder.kernel.publication_freshness(before.0).failure, None);
    Ok(())
}

#[test]
fn a_root_replaced_during_the_scan_fails_it() -> Result<()> {
    let folder = Folder::large()?;
    folder.run(1, 0)?;
    let before = folder.selected()?;
    folder.rewrite_large("rewritten")?;
    let root = folder.root.clone();
    let error = observing_steps(
        move |step| {
            if step == Step::Scanned {
                std::fs::rename(&root, root.with_file_name("away"))?;
                std::fs::create_dir(&root)?;
            }
            Ok(())
        },
        || folder.run(2, 0),
    )
    .err()
    .context("a scan of two directories completed as one")?;
    assert!(error.is::<SourceRootChanged>(), "{error:#}");
    assert_eq!(folder.selected()?, before);
    Ok(())
}

/// The system cannot say which directory a root names, before or after the
/// scan. A refresh that someone asked for then fails and changes nothing. An
/// automatic scan publishes, and its check supports no `current`.
#[test]
fn a_root_that_cannot_be_identified_fails_a_refresh_that_was_asked_for() -> Result<()> {
    for failing in [1, 2] {
        let folder = Folder::large()?;
        folder.run(1, 0)?;
        let before = folder.selected()?;
        folder.rewrite_large("rewritten")?;
        let unidentified = || {
            let mut reading = 0;
            move |step| {
                if step == Step::Identifying {
                    reading += 1;
                    anyhow::ensure!(reading != failing, "injected identity failure");
                }
                Ok(())
            }
        };
        let error = observing_steps(unidentified(), || folder.run(2, 0))
            .err()
            .context("a refresh succeeded without its roots")?;
        assert!(
            error.is::<crate::service_projects::SourceUnavailable>(),
            "{failing}: {error:#}"
        );
        assert_eq!(folder.selected()?, before, "{failing}");

        let (_, receipt) = observing_steps(unidentified(), || {
            folder.kernel.refresh_service_sources(RefreshRequest {
                explicit: false,
                ..Folder::request(3, 0)
            })
        })?;
        assert_eq!(receipt.proof.roots, None, "{failing}");
        assert_ne!(receipt.proof.publication, before.0);
        folder.observe(folder.reading(0, 3)?, succeeded(&receipt))?;
        folder.expect(State::Unknown, Some(Reason::WatchGap));
        assert_eq!(
            folder.kernel.freshness_after_refresh(&receipt).state,
            State::Unknown
        );
    }
    Ok(())
}

/// The worker's sample says `current` and is not replaced. Only the board that
/// it shares with the service changes.
#[test]
fn a_cached_sample_does_not_outlive_what_the_watcher_withdraws() -> Result<()> {
    let mut folder = Folder::new(&[("a.txt", "alpha\n")])?;
    // Exercise what changes on the board while the sampled report is still
    // fresh. Cache-age expiry is covered separately in service_freshness.
    folder.kernel.freeze_service_freshness_clock(Instant::now());
    let done = folder.refresh(1, 0)?;
    let sampled = folder.reading(0, 1)?;
    folder.observe(sampled, done)?;
    folder.expect(State::Current, None);
    let publication = folder.publication()?;
    let now = |change: fn(&mut WatchReading)| {
        let mut now = WatchReading {
            report: 2,
            ..sampled
        };
        change(&mut now);
        Some(now)
    };
    let gap = (State::Unknown, Some(Reason::WatchGap));
    for (case, now, expected) in [
        ("no watcher", None, gap),
        (
            "released",
            now(|now| {
                now.mark.gap_epoch = None;
                now.roots = None;
                now.closed = None;
            }),
            gap,
        ),
        (
            "another configuration",
            now(|now| now.mark.configuration_epoch = 2),
            gap,
        ),
        (
            "a change",
            now(|now| now.mark.changes = 1),
            (State::ChangesDetected, None),
        ),
        (
            "notices in the queue",
            Some(WatchReading {
                closed: None,
                ..sampled
            }),
            (State::Unknown, Some(Reason::ReconciliationPending)),
        ),
    ] {
        folder.report(now);
        for answer in [
            folder.kernel.index_freshness(),
            folder.kernel.publication_freshness(publication),
        ] {
            assert_eq!((answer.state, answer.reason), expected, "{case}");
        }
        // Nothing was lost if the watcher still says what it said.
        folder.report(Some(sampled));
        folder.expect(State::Current, None);
    }
    Ok(())
}

#[test]
fn a_change_noticed_after_the_scan_began_is_not_covered_by_it() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n")])?;
    let receipt = folder.run(1, 7)?;
    let done = succeeded(&receipt);
    folder.observe(folder.reading(7, 1)?, done.clone())?;
    folder.expect(State::Current, None);
    // The watcher has not yet emptied its queue since the scan ended.
    folder.observe(
        WatchReading {
            closed: None,
            ..folder.reading(7, 1)?
        },
        done.clone(),
    )?;
    folder.expect(State::Unknown, Some(Reason::ReconciliationPending));
    folder.observe(folder.reading(8, 1)?, done.clone())?;
    folder.expect(State::ChangesDetected, None);
    // Waiting for that very scan does not hide the change.
    assert_eq!(
        folder.kernel.freshness_after_refresh(&receipt).state,
        State::ChangesDetected
    );
    // Neither another watcher nor another watch saw every change since then.
    for other in [
        WatchMark {
            watcher: Incarnation::from_bytes([9; 16]),
            ..mark(7)
        },
        WatchMark {
            gap_epoch: Some(6),
            ..mark(7)
        },
        WatchMark {
            gap_epoch: None,
            ..mark(7)
        },
    ] {
        folder.observe(
            WatchReading {
                mark: other,
                ..folder.reading(7, 1)?
            },
            done.clone(),
        )?;
        folder.expect(State::Unknown, Some(Reason::WatchGap));
        assert_eq!(
            folder.kernel.freshness_after_refresh(&receipt).state,
            State::Unknown,
            "a gap defeats the check that was waited for"
        );
    }
    Ok(())
}

#[test]
fn a_pass_over_named_paths_never_vouches_for_the_folder() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n"), ("b.txt", "beta\n")])?;
    let first = folder.refresh(1, 0)?;
    let proof = folder.proof()?;
    std::fs::write(folder.root.join("a.txt"), "alpha again\n")?;
    std::fs::write(folder.root.join("b.txt"), "beta again\n")?;
    folder.kernel.index_paths(&["a.txt".into()])?;
    assert_ne!(folder.publication()?, proof.publication);
    assert_eq!(folder.proof()?, proof, "the dated check stays with its own");
    folder.observe(folder.reading(0, 1)?, first)?;
    folder.expect(State::Unknown, Some(Reason::ReconciliationInterrupted));

    let second = folder.refresh(2, 0)?;
    folder.observe(folder.reading(0, 2)?, second)?;
    folder.expect(State::Current, None);
    Ok(())
}

#[test]
fn only_the_final_batch_of_the_first_scan_completes_a_reconciliation() -> Result<()> {
    let folder = Folder::large()?;
    folder.expect(State::Unknown, Some(Reason::NeverIndexed));
    // Nothing complete exists yet, so even an explicit first scan publishes as
    // it goes.
    let (report, receipt) = folder
        .kernel
        .refresh_service_sources(Folder::request(1, 0))?;
    assert!(report.generation > 1, "the scan published in batches");
    assert_eq!(receipt.proof.publication.generation, report.generation);
    assert_eq!(receipt.proof.publication, folder.publication()?);
    folder.observe(folder.reading(0, 1)?, succeeded(&receipt))?;
    folder.expect(State::Current, None);
    Ok(())
}

#[test]
fn a_new_or_replaced_source_root_needs_its_own_reconciliation() -> Result<()> {
    let mut folder = Folder::new(&[("a.txt", "alpha\n")])?;
    let extra = folder.root.with_file_name("extra");
    std::fs::create_dir(&extra)?;
    std::fs::write(extra.join("b.txt"), "beta\n")?;
    let first = folder.refresh(1, 0)?;
    folder.observe(folder.reading(0, 1)?, first)?;
    folder.expect(State::Current, None);
    folder.kernel.add_root("extra", &extra)?;
    folder.expect(State::Unknown, Some(Reason::ReconciliationPending));
    folder.added = vec![extra.to_str().context("extra")?.into()];
    let second = folder.refresh(2, 0)?;
    folder.observe(folder.reading(0, 2)?, second.clone())?;
    folder.expect(State::Current, None);

    // Another directory at the same path, which no notice reported.
    std::fs::rename(&extra, extra.with_file_name("extra_old"))?;
    std::fs::create_dir(&extra)?;
    std::fs::write(extra.join("b.txt"), "beta\n")?;
    folder.observe(folder.reading(0, 2)?, second)?;
    folder.expect(State::Unknown, Some(Reason::WatchGap));
    Ok(())
}

/// Two callers of the same folder. Only work, files and failures outside the
/// second caller's part differ between the samples.
#[test]
fn a_caller_limited_to_part_of_the_folder_learns_one_bit() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n")])?;
    std::fs::create_dir(folder.root.join("public"))?;
    std::fs::write(folder.root.join("public/b.txt"), "beta\n")?;
    let receipt = folder.run(1, 0)?;
    let checked = receipt.proof.completed_unix_ms;

    let mut authority = crate::scoped_reads::tests::fixture(&folder.kernel.root_id());
    authority.backing = folder.identity.project;
    let index_id = Some(authority.index_id);
    let whole = folder.kernel.with_selection_reads(authority.clone())?;
    authority.arms[0].1.include.at.path = "public".into();
    let part = folder.kernel.with_selection_reads(authority)?;

    let idle = SourceObservation {
        watch: WatchEvidence::Native,
        reading: Some(folder.reading(0, 1)?),
        ..unwatched(succeeded(&receipt))
    };
    folder.deliver(idle.clone())?;
    for (kernel, describes) in [
        (&whole, FreshnessCoverage::Folder),
        (&part, FreshnessCoverage::Selection),
    ] {
        assert_eq!(
            kernel.index_freshness(),
            FolderFreshness {
                index_id,
                describes,
                state: State::Current,
                reason: None,
                checked_unix_ms: checked,
                last_reconciled_unix_ms: Some(checked),
                changes: None,
                job: None,
                failure: None,
            }
        );
    }

    let samples = [
        // A changed file that the limited caller may not read.
        (
            SourceObservation {
                reading: Some(folder.reading(1, 1)?),
                ..idle.clone()
            },
            State::ChangesDetected,
            None,
        ),
        (
            SourceObservation {
                active: Some(RefreshJob::simple(job(3), 4, Some(9))),
                pending: true,
                ..idle.clone()
            },
            State::Refreshing,
            None,
        ),
        (
            SourceObservation {
                pending: true,
                paused: true,
                ..idle.clone()
            },
            State::Unknown,
            Some(Reason::Paused),
        ),
        (
            SourceObservation {
                attempt: Some(unfinished(
                    3,
                    AttemptOutcome::Failed,
                    Some(FailureCode::StorageFull),
                )),
                ..idle.clone()
            },
            State::Unknown,
            Some(Reason::ReconciliationFailed),
        ),
        (
            SourceObservation {
                watch: WatchEvidence::Off,
                reading: None,
                ..idle
            },
            State::Unknown,
            Some(Reason::Unwatched),
        ),
    ];
    for (sample, state, reason) in samples {
        folder.deliver(sample)?;
        let full = whole.index_freshness();
        assert_eq!(
            (full.describes, full.state, full.reason),
            (FreshnessCoverage::Folder, state, reason)
        );
        let withheld = |mut answer: FolderFreshness| {
            assert!(answer.checked_unix_ms >= checked, "when it was derived");
            answer.checked_unix_ms = 0;
            answer
                == FolderFreshness {
                    index_id,
                    describes: FreshnessCoverage::Selection,
                    state: State::Unknown,
                    reason: Some(Reason::EvidenceUnavailable),
                    checked_unix_ms: 0,
                    last_reconciled_unix_ms: None,
                    changes: None,
                    job: None,
                    failure: None,
                }
        };
        assert!(withheld(part.index_freshness()), "{state:?} {reason:?}");
        assert!(
            withheld(part.publication_freshness(receipt.proof.publication)),
            "{state:?} {reason:?}"
        );
        // Not even a receipt widens what this caller may learn.
        assert!(
            withheld(part.freshness_after_refresh(&receipt)),
            "{state:?} {reason:?}"
        );
    }
    let receipt = folder.run_unwatched(2)?;
    let checked = receipt.proof.completed_unix_ms;
    folder.deliver(unwatched(succeeded(&receipt)))?;
    // With watching off, the check that a reader waited for counts. The limited
    // caller sees that bit, and not that watching is off.
    let waited = part.freshness_after_refresh(&receipt);
    assert_eq!((waited.state, waited.reason), (State::Current, None));
    assert_eq!(waited.checked_unix_ms, checked);

    assert_eq!(whole.status_summary()?["freshness"]["describes"], "folder");
    assert!(
        part.status_summary().is_err(),
        "status is for whole folders"
    );
    Ok(())
}

/// A replacement index carries the check of the job that built it.
#[test]
fn a_rebuild_names_its_job_in_the_check_it_selects() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n")])?;
    folder.run(1, 0)?;
    let before = folder.publication()?;
    let token = folder
        .kernel
        .rebuild_service_for(job(2), Folder::request(2, 0))?;
    let receipt = folder
        .kernel
        .refresh_receipt(
            RefreshAttempt {
                job_id: job(2),
                attempt: 1,
            },
            token,
        )?
        .context("the rebuilt index has no check")?;
    assert_eq!(receipt.proof.publication, token);
    assert_ne!(token.incarnation, before.incarnation);
    Ok(())
}

/// One folder's part of a search after a refresh. With watching off, only the
/// stored check of that very job dates the folder. A job that this
/// publication does not come from proves nothing, and the search still answers.
#[test]
fn a_search_after_a_refresh_is_dated_only_by_that_very_job() -> Result<()> {
    use airk_core::evidence_read::FinishedRefresh;
    let mut folder = Folder::new(&[("a.txt", "alpha\n")])?;
    // The fixture delivers one sample. Keep it live while varying the refresh
    // identity. Cache expiry has its own test in service_freshness.
    folder.kernel.freeze_service_freshness_clock(Instant::now());
    folder.run_unwatched(1)?;
    let waited = folder.run_unwatched(2)?;
    let publication = waited.proof.publication;
    let authority = authority(&folder)?;
    let search = member(
        &authority,
        MemberOperation::Search {
            input: serde_json::from_value(serde_json::json!({"query": "alpha"}))?,
            depth: 8,
        },
    );
    let session = folder.kernel.with_selection_reads(authority)?;
    folder.deliver(unwatched(succeeded(&waited)))?;
    let state = |refresh| -> Result<(State, Option<Reason>)> {
        let member = EvidenceMember {
            refresh,
            ..search.clone()
        };
        let freshness = page(&session, &folder, &member)?.freshness;
        Ok((freshness.state, freshness.reason))
    };
    let finished = |id, attempt, publication| {
        Some(FinishedRefresh {
            job_id: job(id),
            attempt,
            publication,
        })
    };
    assert_eq!(
        state(finished(2, 1, publication))?,
        (State::Current, Some(Reason::Unwatched))
    );
    let undated = (State::Unknown, Some(Reason::Unwatched));
    assert_eq!(state(None)?, undated);
    assert_eq!(state(finished(1, 1, publication))?, undated, "another job");
    assert_eq!(state(finished(2, 2, publication))?, undated, "another run");
    let later = RevisionToken {
        generation: publication.generation + 1,
        ..publication
    };
    assert_eq!(
        state(finished(2, 1, later))?,
        undated,
        "another publication"
    );
    Ok(())
}

/// A sample speaks for a refresh only when it names that job, and with native
/// watching only when the watcher has also closed it.
#[test]
fn a_worker_knows_a_refresh_from_the_sample_after_it() -> Result<()> {
    let folder = Folder::new(&[("a.txt", "alpha\n")])?;
    assert!(!folder.kernel.knows_refresh(job(2)), "no sample yet");
    let first = folder.run_unwatched(1)?;
    folder.deliver(unwatched(succeeded(&first)))?;
    let second = folder.run_unwatched(2)?;
    assert!(!folder.kernel.knows_refresh(job(2)), "a sample of job 1");
    folder.deliver(unwatched(succeeded(&second)))?;
    assert!(folder.kernel.knows_refresh(job(2)));
    assert!(!folder.kernel.knows_refresh(job(1)));

    let attempt = succeeded(&folder.run(3, 0)?);
    folder.observe(folder.reading(0, 2)?, attempt.clone())?;
    assert!(!folder.kernel.knows_refresh(job(3)), "still open");
    folder.observe(folder.reading(0, 3)?, attempt)?;
    assert!(folder.kernel.knows_refresh(job(3)));
    Ok(())
}

/// A folder whose first full pass publishes a batch and fails before completing
/// emits `CoverageGap::ScanIncomplete` on agent evidence reads until a full pass
/// records reconciliation.
#[test]
fn incomplete_first_scan_emits_scan_incomplete_gap_until_reconciled() -> Result<()> {
    let mut folder = Folder::large()?;
    folder.kernel.freeze_service_freshness_clock(Instant::now());
    // Allow the first progressive batch (32 files) to publish, then fail before
    // the 40-file pass completes.
    folder
        .kernel
        .configure_scan_limits(crate::limits::ScanLimits {
            files: 35,
            ..crate::limits::ScanLimits::default()
        })?;
    assert!(
        folder
            .kernel
            .refresh_service_sources(Folder::request(1, 0))
            .is_err(),
        "first pass should fail on file limit after publishing an intermediate batch"
    );
    assert!(
        folder.kernel.current_reader()?.reconciliation()?.is_none(),
        "failed first pass must not record a complete reconciliation"
    );

    let authority = authority(&folder)?;
    let index_id = authority.index_id;
    let search = member(
        &authority,
        MemberOperation::Search {
            input: serde_json::from_value(serde_json::json!({"query": "alpha"}))?,
            depth: 8,
        },
    );
    let session = folder.kernel.with_selection_reads(authority)?;
    let partial = page(&session, &folder, &search)?;
    assert_eq!(partial.freshness.reason, Some(Reason::NeverIndexed));
    assert!(
        partial
            .gaps
            .contains(&airk_core::evidence_report::CoverageGap::ScanIncomplete { index_id }),
        "partial index must report scan_incomplete gap, got {:?}",
        partial.gaps
    );

    // After resetting limits and finishing a complete pass, scan_incomplete clears.
    folder.kernel.reset_scan_limits()?;
    let (_, receipt) = folder
        .kernel
        .refresh_service_sources(Folder::request(2, 0))?;
    folder.observe(folder.reading(0, 2)?, succeeded(&receipt))?;
    let complete = page(&session, &folder, &search)?;
    assert!(
        !complete
            .gaps
            .contains(&airk_core::evidence_report::CoverageGap::ScanIncomplete { index_id }),
        "complete reconciled index must not report scan_incomplete, got {:?}",
        complete.gaps
    );
    Ok(())
}
