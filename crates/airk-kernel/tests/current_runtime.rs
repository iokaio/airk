// SPDX-License-Identifier: Apache-2.0
use airk_core::{SearchQuery, readiness::DiscoveryState};
use airk_kernel::Kernel;
use anyhow::Result;

fn unlinked_tempdir() -> Result<tempfile::TempDir> {
    // macOS exposes temporary paths through /var.
    Ok(tempfile::Builder::new().tempdir_in(std::env::temp_dir().canonicalize()?)?)
}

/// Compare independently exposed scalar output with detailed publication-bound observations.
fn assert_summary_parity(kernel: &Kernel) -> Result<()> {
    let status = kernel.status()?;
    let summary = kernel.status_summary()?;
    assert_eq!(summary["schema"], "airk.index.status/3");
    assert_eq!(summary["index_state"], "available");
    assert_eq!(summary["files"], status.files);
    assert_eq!(summary["generation"], status.generation);
    assert_eq!(
        summary["publication"]["token"],
        serde_json::to_value(
            status
                .publication
                .as_ref()
                .expect("published fixture")
                .token
        )?
    );
    assert_eq!(
        summary["discovery_readiness"]["state"],
        serde_json::to_value(status.discovery_readiness.state)?
    );
    Ok(())
}

#[test]
#[ignore = "large repository capacity qualification; run explicitly in release mode"]
fn twelve_thousand_files_publish_reopen_update_and_reclaim() -> Result<()> {
    let root = unlinked_tempdir()?;
    let data = unlinked_tempdir()?;
    for file in 0..12_000 {
        std::fs::write(
            root.path().join(format!("fixture_{file:05}.rs")),
            format!("pub fn fixture_{file:05}() -> usize {{ {file} }}\n"),
        )?;
    }
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    let cold = kernel.index()?;
    assert!(cold.maintenance_error.is_none(), "{cold:?}");
    assert_eq!(kernel.status()?.files, 12_000);
    let current = cold.current.unwrap();
    assert_eq!(current.changed_artifacts, 12_000);
    println!("large repository cold: {current:?}");
    drop(kernel);
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    assert_eq!(kernel.status()?.files, 12_000);
    assert_eq!(kernel.index()?.current.unwrap().changed_artifacts, 0);
    std::fs::write(
        root.path().join("fixture_00000.rs"),
        "pub fn changed_fixture() {}\n",
    )?;
    let changed = kernel.index()?;
    assert!(changed.maintenance_error.is_none());
    assert_eq!(changed.current.unwrap().changed_artifacts, 1);
    let result = kernel.search(&SearchQuery {
        text: "changed_fixture".into(),
        path_prefix: None,
        limit: 10,
        max_bytes: 4096,
    })?;
    assert_eq!(result.hits[0].citation.path, "fixture_00000.rs");
    std::fs::remove_file(root.path().join("fixture_11999.rs"))?;
    let removed = kernel.index()?;
    assert!(removed.maintenance_error.is_none());
    assert_eq!(kernel.status()?.files, 11_999);
    Ok(())
}

/// One publication whose units span several 32-unit embedding batches. Graph
/// insertion of one batch overlaps inference of the next; a unit text repeated
/// across a batch boundary must still share the first batch's graph node.
#[test]
fn public_runtime_indexes_updates_and_reads_current_evidence() -> Result<()> {
    let directory = unlinked_tempdir()?;
    let root = directory.path().join("source");
    std::fs::create_dir(&root)?;
    std::fs::write(root.join("a.txt"), "alpha original\n")?;
    std::fs::write(root.join("b.txt"), "beta retained\n")?;
    let kernel = Kernel::open(&root, Some(directory.path().join("state")))?;
    kernel.index()?;
    let before = kernel.status()?;
    assert_eq!(before.files, 2);
    assert_summary_parity(&kernel)?;
    assert!(
        directory
            .path()
            .join("state/collections-1.2/default/index.sqlite3")
            .is_file()
    );
    assert!(
        !directory
            .path()
            .join("state/collections-1.2/default/current.sqlite3")
            .exists()
    );
    let query = SearchQuery {
        text: "alpha".into(),
        path_prefix: None,
        limit: 10,
        max_bytes: 4096,
    };
    assert_eq!(kernel.search(&query)?.hits[0].text, "alpha original\n");
    kernel.index()?;
    assert_eq!(kernel.status()?.publication, before.publication);
    std::fs::write(root.join("a.txt"), "gamma changed\n")?;
    kernel.index()?;
    assert!(kernel.search(&query)?.hits.is_empty());
    assert_eq!(
        kernel.read_file("b.txt", 1, 1, 4096)?.hits[0].text,
        "beta retained\n"
    );
    std::fs::remove_file(root.join("a.txt"))?;
    kernel.index()?;
    assert_eq!(kernel.list_files("", 10, 4096)?.paths, ["b.txt"]);
    assert_eq!(kernel.status()?.files, 1);
    Ok(())
}

#[test]
fn scheduled_cold_scan_commits_bounded_batches_and_closes_discovery() -> Result<()> {
    let root = unlinked_tempdir()?;
    let data = unlinked_tempdir()?;
    for file in 0..40 {
        std::fs::write(
            root.path().join(format!("fixture_{file:02}.txt")),
            format!("distinct fixture {file:02}\n"),
        )?;
    }
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    let report = kernel.scheduled_index(false, false)?;
    assert_eq!(report.current.unwrap().changed_artifacts, 40);
    assert!(report.generation >= 3);
    assert!(report.first_ready_us.is_some());
    let status = kernel.status()?;
    assert_eq!(status.files, 40);
    assert_eq!(status.discovery_readiness.state, DiscoveryState::Ready);
    assert_eq!(status.discovery_readiness.total_artifacts, Some(40));
    assert_eq!(status.discovery_readiness.committed_artifacts, 40);
    let query = SearchQuery {
        text: "distinct fixture 39".into(),
        path_prefix: Some("fixture_39.txt".into()),
        limit: 10,
        max_bytes: 4096,
    };
    assert_eq!(
        kernel.search(&query)?.hits[0].citation.path,
        "fixture_39.txt"
    );
    drop(kernel);
    let reopened = Kernel::open(root.path(), Some(data.path().into()))?;
    assert_eq!(
        reopened.status()?.discovery_readiness.state,
        DiscoveryState::Ready
    );
    assert_eq!(reopened.index()?.current.unwrap().changed_artifacts, 0);
    Ok(())
}

#[test]
fn old_namespace_is_untouched_and_exact_tokens_and_cursors_expire() -> Result<()> {
    use airk_core::{discovery::DiscoveryOptions, evidence::EvidenceReadOptions};
    let root = unlinked_tempdir()?;
    let data = unlinked_tempdir()?;
    let old = data.path().join("collections/default");
    std::fs::create_dir_all(&old)?;
    std::fs::write(old.join("index.sqlite3"), "old index sentinel")?;
    std::fs::write(old.join("vector-policy.json"), "old policy sentinel")?;
    std::fs::write(root.path().join("a.txt"), "alpha\n")?;
    std::fs::write(root.path().join("b.txt"), "beta\n")?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.index()?;
    let first = kernel.read_file_conditional("a.txt", 1, 1, 4096, &Default::default())?;
    assert!(
        kernel
            .read_file_conditional(
                "a.txt",
                1,
                1,
                4096,
                &EvidenceReadOptions {
                    known_hash: Some("00".repeat(32).parse()?),
                    ..Default::default()
                }
            )
            .unwrap_err()
            .to_string()
            .contains("known_hash does not match")
    );
    let revision = first.read.publication.unwrap().token;
    let page = kernel.list_files_page("", 1, 4096, &Default::default())?;
    let cursor = page.page.cursor;
    std::fs::write(root.path().join("b.txt"), "gamma\n")?;
    kernel.index()?;
    assert!(
        kernel
            .read_file_conditional(
                "a.txt",
                1,
                1,
                4096,
                &EvidenceReadOptions {
                    revision: Some(revision),
                    ..Default::default()
                }
            )
            .is_err()
    );
    assert!(
        kernel
            .list_files_page(
                "",
                1,
                4096,
                &DiscoveryOptions {
                    minimal: false,
                    cursor,
                    ..Default::default()
                }
            )
            .is_err()
    );
    let unchanged = kernel.read_file_conditional(
        "a.txt",
        1,
        1,
        4096,
        &EvidenceReadOptions {
            if_evidence: first.read.validator,
            ..Default::default()
        },
    )?;
    assert!(unchanged.content.is_none());
    assert_eq!(
        std::fs::read_to_string(old.join("index.sqlite3"))?,
        "old index sentinel"
    );
    assert_eq!(
        std::fs::read_to_string(old.join("vector-policy.json"))?,
        "old policy sentinel"
    );
    assert!(
        kernel
            .history_availability(&airk_kernel::HistoryAvailabilityRequest {
                revision: None,
                cursor: None,
                limit: 1,
                max_bytes: 4096
            })
            .is_err()
    );
    assert!(kernel.checkpoints().is_err());
    Ok(())
}

#[test]
fn one_file_publication_work_does_not_expand_with_unchanged_corpus() -> Result<()> {
    for count in [8, 64] {
        let root = unlinked_tempdir()?;
        let data = unlinked_tempdir()?;
        for file in 0..count {
            std::fs::write(
                root.path().join(format!("original-{file:03}.txt")),
                format!("original stable fixture {file}\n"),
            )?;
        }
        let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
        let cold = kernel.index()?;
        assert_eq!(cold.current.unwrap().changed_artifacts, count);
        assert!(cold.maintenance_error.is_none());
        assert_eq!(kernel.index()?.current.unwrap().changed_artifacts, 0);
        std::fs::write(
            root.path().join("original-000.txt"),
            "replacement exact fixture\n",
        )?;
        let edit = kernel.index()?;
        assert_eq!(edit.indexed, 1);
        assert_eq!(edit.reused, count - 1);
        let work = edit.current.unwrap();
        assert_eq!(
            (
                work.changed_artifacts,
                work.lexical_documents,
                work.graph_records
            ),
            (1, 1, 0)
        );
        assert!(edit.maintenance_error.is_none());
        let directory = data.path().join("collections-1.2/default");
        let db = rusqlite::Connection::open_with_flags(
            directory.join("index.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let rows: (i64, i64) = db.query_row(
            "SELECT (SELECT count(*) FROM files), (SELECT count(*) FROM payloads)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let expected_rows = i64::try_from(count)?;
        assert_eq!(rows, (expected_rows, expected_rows));
        assert!(!directory.join("objects/sources").exists());
        assert_eq!(kernel.maintain_current()?.removed_files, 0);
    }
    Ok(())
}

#[test]
fn delayed_progressive_publication_keeps_captures_through_reopen() -> Result<()> {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let root = unlinked_tempdir()?;
    let data = unlinked_tempdir()?;
    for file in 0..65 {
        std::fs::write(
            root.path().join(format!("file_{file:02}.txt")),
            format!("authenticate original capture {file}\n").repeat(100),
        )?;
    }
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.configure_compression(airk_core::compression::CompressionMode::Automatic)?;
    let delayed = Arc::new(AtomicBool::new(false));
    let signal = delayed.clone();
    let observed = kernel.clone().with_index_progress(move |event| {
        if event.phase == "base_committed" && !signal.swap(true, Ordering::AcqRel) {
            // Retained inputs survive a delayed publication, compression and reopen. Unit tests force the time/size boundaries.
            std::thread::sleep(std::time::Duration::from_millis(2100));
        }
    });
    let report = observed.scheduled_index(false, false)?;
    assert!(delayed.load(Ordering::Acquire));
    assert!(report.maintenance_error.is_none(), "{report:?}");
    assert_eq!(
        kernel.status()?.discovery_readiness.state,
        DiscoveryState::Ready
    );
    drop(observed);
    drop(kernel);
    let reopened = Kernel::open(root.path(), Some(data.path().into()))?;
    let status = reopened.status()?;
    assert_eq!(status.files, 65);
    for file in 0..65 {
        let read = reopened.read_file(&format!("file_{file:02}.txt"), 1, 1, 4096)?;
        assert!(
            read.hits[0]
                .text
                .contains(&format!("original capture {file}\n"))
        );
    }
    let query = SearchQuery {
        text: "authenticate".into(),
        path_prefix: Some("file_64.txt".into()),
        limit: 1,
        max_bytes: 4096,
    };
    assert_eq!(
        reopened.search(&query)?.hits[0].citation.path,
        "file_64.txt"
    );
    assert_eq!(reopened.scheduled_index(false, false)?.reused, 65);
    assert!(!reopened.maintain_current()?.pending);
    Ok(())
}

#[cfg(all(windows, feature = "test-support"))]
mod watcher_freshness {
    use airk_core::{
        identity::{Incarnation, Sha256Digest},
        index_freshness::{
            AttemptOutcome, FreshnessReason as Reason, IndexFreshness as State, RefreshAttempt,
            SourceAttempt, SourceObservation, WatchEvidence, WatchOpening,
        },
        service::{ProjectRegistration, WorkerIdentity},
        service_watch::{WatchMark, WatchReading},
    };
    use airk_kernel::{
        Kernel, RefreshRequest,
        source_watch::{Binding, SourceWatcher},
    };
    use anyhow::{Context, Result, ensure};
    use std::{
        fs,
        path::PathBuf,
        sync::{Arc, Mutex, mpsc},
        time::{Duration, Instant},
    };

    const LIMIT: Duration = Duration::from_secs(10);

    struct Folder {
        _fixture: tempfile::TempDir,
        source: PathBuf,
        identity: WorkerIdentity,
        kernel: Kernel,
        watcher: SourceWatcher,
        board: Arc<Mutex<Option<WatchReading>>>,
        clock: Arc<Mutex<Instant>>,
    }

    impl Folder {
        fn new() -> Result<Self> {
            let fixture = tempfile::tempdir()?;
            let root = fixture.path().canonicalize()?;
            let source = root.join("source");
            let data = root.join("data");
            fs::create_dir(&source)?;
            fs::create_dir(&data)?;
            fs::write(source.join("note.txt"), "original lighthouse evidence\n")?;
            let registration = ProjectRegistration::new(
                source.to_str().context("source")?.into(),
                data.to_str().context("data")?.into(),
                "watch-freshness".into(),
            )?;
            let identity = WorkerIdentity {
                service: Incarnation::from_bytes([1; 16]),
                worker: Incarnation::from_bytes([2; 16]),
                project: registration.binding,
                fencing_generation: 1,
            };
            let board = Arc::new(Mutex::new(None));
            let reading = board.clone();
            let kernel =
                Kernel::open_service_collection(&source, Some(data), &registration.collection)?
                    .with_service_freshness(identity, Arc::new(move || *reading.lock().unwrap()))?;
            let clock = Arc::new(Mutex::new(Instant::now()));
            let time = clock.clone();
            let mut watcher = SourceWatcher::with_test_clock(move || *time.lock().unwrap());
            assert!(watcher.install(Binding {
                source_policy: None,
                registration,
                epoch: 1,
                configuration_observed: true,
                additional_roots: vec![],
                remembered: airk_ingest::remembered_folders::RememberedFolders::none(),
            })?);
            Ok(Self {
                _fixture: fixture,
                source,
                identity,
                kernel,
                watcher,
                board,
                clock,
            })
        }

        fn turn(&mut self) -> Result<()> {
            self.watcher.poll()?;
            self.drain_continuity();
            Ok(())
        }

        fn drain_continuity(&mut self) {
            let mut board = self.board.lock().unwrap();
            for update in self.watcher.continuity_updates(16) {
                if update.project != self.identity.project {
                    continue;
                }
                *board = Some(WatchReading {
                    report: board.map_or(1, |last| last.report + 1),
                    mark: WatchMark {
                        watcher: self.identity.worker,
                        configuration_epoch: update.epoch,
                        gap_epoch: update.continuity.gap_epoch,
                        changes: update.continuity.changes,
                    },
                    pending: update.continuity.pending,
                    roots: update.continuity.roots,
                    closed: update.continuity.closed,
                });
            }
        }

        fn until(&mut self, ready: impl Fn(WatchReading) -> bool) -> Result<WatchReading> {
            let deadline = Instant::now() + LIMIT;
            loop {
                self.turn()?;
                if let Some(reading) = *self.board.lock().unwrap()
                    && ready(reading)
                {
                    return Ok(reading);
                }
                ensure!(Instant::now() < deadline, "watcher report deadline");
            }
        }

        fn reconcile(&mut self, ordinal: u8) -> Result<WatchReading> {
            // Make the native watcher's debounce deadline due without sleeping.
            let deadline = Instant::now() + LIMIT;
            let opening = loop {
                *self.clock.lock().unwrap() += Duration::from_secs(10);
                self.turn()?;
                for notice in self.watcher.notices(16)? {
                    self.watcher
                        .acknowledge(notice.project, notice.epoch, notice.sequence);
                }
                if let Some(reading) = *self.board.lock().unwrap()
                    && reading.mark.gap_epoch.is_some()
                    && !reading.pending
                {
                    break reading;
                }
                ensure!(Instant::now() < deadline, "watcher reconciliation deadline");
            };
            let refresh = RefreshAttempt {
                job_id: Sha256Digest::from_bytes([ordinal; 32]),
                attempt: 1,
            };
            let (_, receipt) = self.kernel.refresh_service_sources(RefreshRequest {
                explicit: true,
                refresh: Some(refresh),
                watch: Some(WatchOpening {
                    mode: WatchEvidence::Native,
                    configuration_epoch: 1,
                    mark: Some(opening.mark),
                }),
            })?;
            self.watcher.close(self.identity.project, refresh.job_id);
            let closed = self.until(|reading| reading.closed == Some(refresh.job_id))?;
            self.kernel.observe_service_freshness(
                self.identity,
                Some(SourceObservation {
                    observed_unix_ms: 1,
                    watch: WatchEvidence::Native,
                    configuration_epoch: 1,
                    reading: Some(closed),
                    pending: false,
                    paused: false,
                    active: None,
                    attempt: Some(SourceAttempt {
                        job: Some(refresh.job_id),
                        attempt: Some(refresh.attempt),
                        outcome: AttemptOutcome::Succeeded,
                        publication: Some(receipt.proof.publication),
                        failure: None,
                    }),
                }),
            )?;
            let state = self.kernel.index_freshness();
            assert_eq!(state.state, State::Current, "{state:?}");
            Ok(closed)
        }
    }

    #[test]
    fn watcher_loss_withdraws_current_before_another_worker_sample() -> Result<()> {
        let mut folder = Folder::new()?;
        folder.reconcile(1)?;
        let before = folder.board.lock().unwrap().context("last report")?;
        assert!(before.closed.is_some() && before.roots.is_some());
        folder.watcher.fail_adapter();
        let deadline = Instant::now() + LIMIT;
        while folder.watcher.poll().is_ok() {
            ensure!(Instant::now() < deadline, "native adapter did not fail");
        }
        folder.watcher.retire_adapter();
        assert!(folder.watcher.retired());
        folder.drain_continuity();
        let withdrawal = folder.board.lock().unwrap().context("adapter withdrawal")?;
        assert!(withdrawal.report > before.report);
        assert!(withdrawal.mark.gap_epoch.is_none());
        assert!(withdrawal.closed.is_none());
        assert!(withdrawal.roots.is_none());
        let result = folder.kernel.index_freshness();
        assert_eq!(
            (result.state, result.reason),
            (State::Unknown, Some(Reason::WatchGap)),
            "{result:?}"
        );
        folder.watcher.end_retired();
        Ok(())
    }

    #[test]
    fn real_windows_notice_buffer_loss_withdraws_current_until_another_reconciliation() -> Result<()>
    {
        let mut folder = Folder::new()?;
        let (entered, waiting) = mpsc::sync_channel(1);
        let (release, resume) = mpsc::sync_channel(0);
        let (loss, lost) = mpsc::sync_channel(1);
        let mut first = true;
        folder.watcher.observe_test_windows_events(move |event| {
            if event.paths.iter().any(|path| path.ends_with("trigger.txt")) && first {
                first = false;
                let _ = entered.send(());
                let _ = resume.recv_timeout(LIMIT);
            }
            if matches!(
                event.info(),
                Some("notices discarded" | "notices not recorded")
            ) {
                let _ = loss.try_send(());
            }
        });
        // The adapter is shared. Overflow on a second root ends the watch
        // of the otherwise untouched folder without a known edit in it.
        let noise = folder
            .source
            .parent()
            .context("fixture root")?
            .join("noise");
        fs::create_dir(&noise)?;
        assert!(
            folder.watcher.install(Binding {
                source_policy: None,
                registration: ProjectRegistration::new(
                    noise.to_str().context("noise root")?.into(),
                    folder
                        .source
                        .parent()
                        .context("fixture root")?
                        .join("noise-data")
                        .to_str()
                        .context("noise data")?
                        .into(),
                    "noise".into(),
                )?,
                epoch: 1,
                configuration_observed: true,
                additional_roots: vec![],
                remembered: airk_ingest::remembered_folders::RememberedFolders::none(),
            })?
        );
        let before = folder.reconcile(1)?;
        fs::write(noise.join("trigger.txt"), "wake native adapter")?;
        waiting
            .recv_timeout(LIMIT)
            .context("native adapter did not enter trigger callback")?;
        // One completion is already waiting while the adapter is blocked. More
        // than 100 KiB of long-name records then overfill Windows' 16 KiB buffer.
        for ordinal in 0..200 {
            fs::write(
                noise.join(format!("{ordinal:0>240}.txt")),
                "more notice data",
            )?;
        }
        release.send(())?;
        lost.recv_timeout(LIMIT)
            .context("Windows did not report loss of its own buffer")?;
        let changed = folder.until(|reading| reading.mark.gap_epoch != before.mark.gap_epoch)?;
        assert_ne!(changed.mark.gap_epoch, before.mark.gap_epoch);
        let state = folder.kernel.index_freshness();
        assert_eq!(
            (state.state, state.reason),
            (State::Unknown, Some(Reason::WatchGap)),
            "{state:?}"
        );
        let after = folder.reconcile(2)?;
        assert_ne!(before.mark.gap_epoch, after.mark.gap_epoch);
        Ok(())
    }

    #[test]
    fn queued_native_notice_does_not_mask_verification_of_the_changed_folder() -> Result<()> {
        use airk_core::verification::{VerificationBudget, VerificationMode, attach_response};
        use serde_json::to_value;

        let mut changed = Folder::new()?;
        let mut stable = Folder::new()?;
        let (queued, received) = mpsc::sync_channel(1);
        let (release, wait) = mpsc::sync_channel(0);
        let mut first = true;
        changed.watcher.observe_test_windows_events(move |event| {
            if first && event.paths.iter().any(|path| path.ends_with("note.txt")) {
                first = false;
                let _ = queued.send(());
                let _ = wait.recv_timeout(LIMIT);
            }
        });
        changed.reconcile(1)?;
        stable.reconcile(1)?;

        fs::write(
            changed.source.join("note.txt"),
            "replaced lighthouse evidence\n",
        )?;
        received
            .recv_timeout(LIMIT)
            .context("native notification was not queued")?;
        for (folder, expected) in [(&changed, "changes_detected"), (&stable, "current")] {
            let mut reply = to_value(
                folder
                    .kernel
                    .file_info_conditional("note.txt", &Default::default())?,
            )?;
            let fresh = folder.kernel.index_freshness();
            assert_eq!(fresh.state, State::Current, "{fresh:?}");
            reply["freshness"] = to_value(fresh)?;
            let verification = folder.kernel.verify_returned_sources(
                &reply,
                VerificationBudget {
                    mode: VerificationMode::Report,
                    max_sources: 25,
                    max_bytes: 16 * 1024 * 1024,
                    deadline_ms: 2000,
                },
            )?;
            assert_eq!(verification.sources.len(), 1);
            assert_eq!(
                to_value(verification.sources[0].state)?,
                if expected == "current" {
                    "matched"
                } else {
                    "mismatch"
                }
            );
            attach_response(&mut reply, verification)?;
            assert_eq!(reply["freshness"]["state"], expected, "{reply}");
        }
        release.send(())?;
        Ok(())
    }
}
