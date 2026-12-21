// SPDX-License-Identifier: Apache-2.0
//! Plain readers refuse the private fast path and preserve strict evidence.
use super::*;

#[test]
fn ordinary_readers_refuse_private_ranges_and_keep_exact_strict_values() -> Result<()> {
    let root = crate::unlinked_tempdir()?;
    let data = crate::unlinked_tempdir()?;
    let source = format!(
        "first a\u{e9}\u{754c}\u{1f980}\n{}\nlast",
        "body\n".repeat(30_000)
    );
    for path in ["source.html", "document.txt"] {
        std::fs::write(root.path().join(path), &source)?;
    }
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let read = kernel.current_reader()?;
    assert!(!read.private_query_eligible()?);
    for path in ["source.html", "document.txt"] {
        assert!(read.native_line_projection(&kernel.store, path)?.is_none());
        assert!(read.text_range_projection(&kernel.store, path)?.is_none());
        for (budget, text, truncated) in [
            (1, "f", true),
            (7, "first a", true),
            (100, "first aé界🦀\n", false),
        ] {
            let selected = kernel.read_file(path, 1, 1, budget)?;
            assert_eq!(selected.hits.len(), 1);
            assert_eq!(selected.hits[0].text, text);
            assert_eq!(selected.hits[0].citation.path, path);
            assert_eq!(
                selected.hits[0].citation.location,
                airk_core::DocumentLocation::Lines { start: 1, end: 1 }
            );
            assert_eq!(selected.truncated, truncated);
            assert_eq!(selected.hits[0].truncated, truncated);
        }
    }
    Ok(())
}

#[cfg(windows)]
mod missing_row {
    use super::*;
    use airk_core::{
        DocumentLocation, SearchQuery,
        identity::{Incarnation, Sha256Digest},
        service::{JobKind, JobOutcome, JobState, ProjectRegistration, WorkerIdentity},
    };
    use airk_store::{
        FileStore,
        current::{CurrentRead, CurrentToken},
        index::DATABASE_FILE,
        service::{
            ProjectLease,
            collection::integrity::{LexicalAuditArm, LexicalAuditCursor, LexicalAuditWaiter},
            data_scope,
            registry::{AuditDrainProof, AuditEvidence, IntegrityAuditState, ServiceRegistry},
        },
    };
    use rusqlite::{Connection, OpenFlags, params};
    use sha2::{Digest, Sha256};
    use std::{
        cell::Cell,
        fs,
        path::PathBuf,
        sync::{Arc, Mutex},
        time::{Duration, Instant},
    };

    const TARGET: &str = "target.txt";
    const CONTROL: &str = "control.txt";
    const TARGET_TEXT: &str = "repairneedle café 界";
    const CONTROL_TEXT: &str = "controlneedle façade";
    // Advance only the scheduler's injected observation clock. The actual
    // automatic cohort and worker fence are minted by the production registry.
    const NOW: u64 = 1;

    /// A service folder of two files whose index lost the search row of
    /// `TARGET`, and the claimed automatic Verify job that shall find it.
    /// Its turns look for the row as long as they need.
    struct MissingRow {
        kernel: Kernel,
        store: FileStore,
        registry: ServiceRegistry,
        registration: ProjectRegistration,
        lease: Arc<ProjectLease>,
        bound: data_scope::BoundDataRoot,
        job: Sha256Digest,
        /// The publication without the row.
        previous: CurrentToken,
        control: PathBuf,
        source: PathBuf,
        database: PathBuf,
        target: i64,
        positive: i64,
        _folders: (tempfile::TempDir, airk_ipc::test_support::PrivateTempDir),
    }

    impl MissingRow {
        fn new() -> Result<Self> {
            let temporary = crate::unlinked_tempdir()?;
            let source = temporary.path().join("source");
            let private = airk_ipc::test_support::PrivateTempDir::new()?;
            let data = private.path().join("data");
            fs::create_dir(&data)?;
            let control = temporary.path().join("control");
            fs::create_dir(&source)?;
            fs::create_dir(&control)?;
            let source = source.canonicalize()?;
            let data = data.canonicalize()?;
            fs::write(source.join(TARGET), TARGET_TEXT)?;
            fs::write(source.join(CONTROL), CONTROL_TEXT)?;

            let namespace = Incarnation::from_bytes([211; 16]);
            let registration = ProjectRegistration::new(
                source.to_str().context("non-UTF8 fixture source")?.into(),
                data.to_str().context("non-UTF8 fixture data")?.into(),
                "fixture".into(),
            )?;
            let mut registry = ServiceRegistry::open(&control, namespace)?;
            registry.register(&registration)?;
            let bound = data_scope::bind(&data, &control, namespace)?;
            let kernel = Kernel::open_service_collection(&source, Some(data), "fixture")?;
            kernel.configure_vectors(false)?;
            kernel.index()?;

            let mut lease = ProjectLease::acquire(&control, registration.binding)?;
            registry.admit_worker(&mut lease)?;
            let lease = Arc::new(lease);
            let worker = WorkerIdentity {
                service: namespace,
                worker: Incarnation::from_bytes([212; 16]),
                project: registration.binding,
                fencing_generation: lease.identity().1.context("worker epoch missing")?,
            };
            assert!(!kernel.try_arm_native_owner(&mut registry, lease.clone(), &bound, worker)?);
            assert_eq!(
                kernel.read_file(TARGET, 1, 1, 4096)?.hits[0].text,
                TARGET_TEXT
            );
            let store = kernel
                .service_collection
                .as_ref()
                .context("native fixture collection missing")?
                .selected_store()?;
            let database = store.directory().join(DATABASE_FILE);
            let injected =
                Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
            let target: i64 = injected.query_row(
                "SELECT c.id FROM chunks c JOIN files f ON f.id=c.file_id WHERE f.path=?1 AND c.ordinal=0",
                [TARGET],
                |row| row.get(0),
            )?;
            let positive: i64 = injected.query_row(
                "SELECT c.id FROM chunks c JOIN files f ON f.id=c.file_id WHERE f.path=?1 AND c.ordinal=0",
                [CONTROL],
                |row| row.get(0),
            )?;
            let previous = store.plain_read()?.token();
            assert_eq!(
                injected.execute("DELETE FROM fts WHERE rowid=?1", [target])?,
                1
            );
            drop(injected);
            let observed = kernel.current_reader()?;
            assert_eq!(observed.token()?, previous);
            registry.observe_retained_audit_index(&lease, &observed, NOW, 64 << 20)?;
            drop(observed);
            let due = registry.due_automatic_audits(NOW, 8)?;
            let [(project, revision)] = due.as_slice() else {
                anyhow::bail!("expected one due automatic Verify: {due:?}");
            };
            assert_eq!(*project, registration.binding);
            let job = registry.enqueue_automatic_audit(
                *project,
                *revision,
                namespace,
                Incarnation::from_bytes([213; 16]),
                NOW,
            )?;
            assert_eq!(job.kind, JobKind::Verify);
            registry
                .claim_job_id(&lease, job.id)?
                .context("automatic Verify was not claimed")?;
            kernel
                .lexical_audit
                .lock()
                .unwrap()
                .end_search_when(|| false);
            Ok(Self {
                kernel,
                store,
                registry,
                registration,
                lease,
                bound,
                job: job.id,
                previous,
                control,
                source,
                database,
                target,
                positive,
                _folders: (temporary, private),
            })
        }

        /// How many search rows `TARGET` and `CONTROL` have.
        fn rows(&self) -> Result<(i64, i64)> {
            let connection =
                Connection::open_with_flags(&self.database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            Ok(connection.query_row(
                "SELECT (SELECT count(*) FROM fts WHERE rowid=?1),
                        (SELECT count(*) FROM fts WHERE rowid=?2)",
                params![self.target, self.positive],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?)
        }

        /// Whether the repair holds the writer of the collection now.
        fn repairing(&self) -> Result<bool> {
            match self.store.lock() {
                Ok(_) => Ok(false),
                Err(error)
                    if error.chain().any(|cause| {
                        matches!(cause.downcast_ref(), Some(fs::TryLockError::WouldBlock))
                    }) =>
                {
                    Ok(true)
                }
                Err(error) => Err(error),
            }
        }

        /// What a new request finds for `text` now, and in which publication.
        fn search(&self, text: &str) -> Result<(u64, usize)> {
            let reply = self
                .kernel
                .refresh_service_snapshot()?
                .search(&SearchQuery {
                    text: text.into(),
                    path_prefix: None,
                    limit: 2,
                    max_bytes: 4096,
                })?;
            Ok((reply.generation, reply.hits.len()))
        }

        /// A cursor whose search takes its time, and in which a request waits
        /// for the row of `TARGET`.
        fn nominated(&self) -> Result<(LexicalAuditCursor, LexicalAuditWaiter)> {
            let mut cursor = LexicalAuditCursor::default();
            cursor.end_search_when(|| false);
            let query = SearchQuery {
                text: "repairneedle".into(),
                path_prefix: Some(TARGET.into()),
                limit: 2,
                max_bytes: 4096,
            };
            let read = self.kernel.current_reader()?;
            let nomination = LexicalAuditCursor::prove_exact_search_miss(&read, &query, || Ok(()))?
                .context("the missing row was not nominated")?;
            let waiter = cursor
                .note_search_miss_with_waiter(
                    nomination,
                    Instant::now() + Duration::from_secs(3600),
                    |_| {},
                )
                .context("the nomination has no wait slot")?;
            Ok((cursor, waiter))
        }

        /// The saved intent of the running cohort names `head`.
        fn assert_intent(&mut self, head: CurrentToken) -> Result<()> {
            assert_ne!(head, self.previous);
            for (head, arm) in [
                (self.previous, LexicalAuditArm::Stale),
                (head, LexicalAuditArm::Deferred),
            ] {
                assert_eq!(
                    self.registry
                        .arm_existing_lexical_audit(&self.lease, head, NOW)?,
                    arm
                );
            }
            Ok(())
        }

        fn lexical_turn(
            &self,
            cursor: &mut LexicalAuditCursor,
            checkpoint: impl Fn() -> Result<()>,
        ) -> Result<()> {
            let authorize = |read: &Arc<_>| self.kernel.attach_source_policy_read(read);
            self.authorized_turn(cursor, authorize, checkpoint)
        }

        fn authorized_turn(
            &self,
            cursor: &mut LexicalAuditCursor,
            authorize: impl Fn(&Arc<CurrentRead>) -> Result<()>,
            checkpoint: impl Fn() -> Result<()>,
        ) -> Result<()> {
            let cohort = self
                .registry
                .automatic_audit_context(&self.lease, self.job)?
                .context("automatic Verify cohort missing")?;
            self.kernel
                .service_collection
                .as_ref()
                .context("fixture collection missing")?
                .integrity_owner(&self.registry, &self.lease, &self.bound)?
                .check_automatic_lexical_turn(&cohort, cursor, authorize, checkpoint)
        }
    }

    /// The time for the search may end at any question. Before the row is
    /// found the turn yields and changes nothing. The first turn that may ask
    /// often enough to find it has no question left, and still repairs it.
    #[test]
    fn a_row_that_was_found_is_repaired_after_the_time_for_the_search() -> Result<()> {
        let row = MissingRow::new()?;
        for questions in 0..200 {
            // What the turn does, in order: `q` asks whether the time for the
            // search is over, `s` is a safe point, `r` one of the repair.
            let steps = Arc::new(Mutex::new(String::new()));
            let mut cursor = LexicalAuditCursor::default();
            let asked = steps.clone();
            cursor.end_search_when(move || {
                let mut steps = asked.lock().unwrap();
                steps.push('q');
                steps.matches('q').count() > questions
            });
            row.lexical_turn(&mut cursor, || {
                let step = if row.repairing()? { 'r' } else { 's' };
                steps.lock().unwrap().push(step);
                Ok(())
            })?;
            let steps = steps.lock().unwrap();
            let token = row.store.plain_read()?.token();
            if token == row.previous {
                assert_eq!(row.rows()?, (0, 1));
                assert!(!steps.contains('r'), "a repair yielded: {steps}");
                continue;
            }
            assert_eq!(steps.matches('q').count(), questions);
            let (_, found) = steps.rsplit_once('q').context("nothing was searched")?;
            // From the found row on only safe points follow.
            let repair = found.strip_prefix('s').context("the found row was asked")?;
            assert!(!repair.is_empty() && repair.chars().all(|step| step == 'r'));
            assert_eq!(token.sequence, row.previous.sequence + 1);
            assert_eq!(row.rows()?, (1, 1));
            return Ok(());
        }
        anyhow::bail!("the search never found the missing row")
    }

    /// A canceled job leaves at every safe point of the repair with its own
    /// error and drain proof, and without recorded damage. Before the commit
    /// nothing changed. After it the publication and its intent stay, and the
    /// request that waits is not told of a repair that was not checked.
    #[test]
    fn a_cancellation_ends_the_repair_at_every_safe_point() -> Result<()> {
        let mut row = MissingRow::new()?;
        for canceled_at in 1..50 {
            let points = Cell::new(0);
            let (mut cursor, _waiter) = row.nominated()?;
            let error = row
                .lexical_turn(&mut cursor, || {
                    if row.repairing()? {
                        points.set(points.get() + 1);
                        ensure!(
                            points.get() != canceled_at,
                            crate::service_execution::Canceled
                        );
                    }
                    Ok(())
                })
                .err()
                .context("no safe point follows the commit")?;
            assert!(
                error.is::<crate::service_execution::Canceled>(),
                "{error:#}"
            );
            assert!(AuditDrainProof::from_error(&error).is_some());
            assert!(cursor.take_verified_search_completion().is_none());
            assert!(
                row.registry
                    .recorded_integrity_damage(&row.lease)?
                    .is_empty()
            );
            let token = row.store.plain_read()?.token();
            if token == row.previous {
                assert_eq!(row.rows()?, (0, 1));
                continue;
            }
            assert!(canceled_at > 1, "no safe point precedes the commit");
            assert_eq!(token.sequence, row.previous.sequence + 1);
            assert_eq!(row.rows()?, (1, 1));
            return row.assert_intent(token);
        }
        anyhow::bail!("the repair never committed")
    }

    /// The repair keeps other writers out until it is checked, and readers in:
    /// before the commit and directly after it, at the safe point and when the
    /// look at the new publication begins.
    #[test]
    fn readers_continue_and_writers_wait_until_the_repair_is_checked() -> Result<()> {
        let row = MissingRow::new()?;
        let (before, after) = (row.previous.sequence, row.previous.sequence + 1);
        let seen = Mutex::new(Vec::new());
        let look = |event: char| -> Result<()> {
            if row.repairing()? {
                let (generation, repaired) = row.search("repairneedle")?;
                assert_eq!(repaired, usize::from(generation == after));
                assert_eq!(row.search("controlneedle")?, (generation, 1));
                seen.lock().unwrap().push((event, generation));
            }
            Ok(())
        };
        let (mut cursor, _waiter) = row.nominated()?;
        row.authorized_turn(
            &mut cursor,
            |read| {
                look('a')?;
                row.kernel.attach_source_policy_read(read)
            },
            || look('s'),
        )?;
        let seen = seen.into_inner().unwrap();
        let (committed, uncommitted): (Vec<_>, Vec<_>) = seen
            .into_iter()
            .partition(|(_, generation)| *generation == after);
        assert!(!uncommitted.is_empty());
        assert!(uncommitted.iter().all(|event| *event == ('s', before)));
        assert_eq!(committed, [('s', after), ('a', after)]);
        assert!(!row.repairing()?, "the turn ended with its guards held");
        let delivery = cursor
            .take_verified_search_completion()
            .context("the checked repair was not reported")?;
        assert_eq!(delivery.notice().new, row.store.plain_read()?.token());
        Ok(())
    }

    /// The registry saves a cancellation before the worker hears of it. The
    /// turn that runs meanwhile ends with one typed cancellation and one drain
    /// proof, and the worker's settlement leaves neither veto nor damage.
    #[test]
    fn a_saved_cancellation_ends_the_turn_before_the_worker_hears_of_it() -> Result<()> {
        let mut row = MissingRow::new()?;
        let (control, job) = (row.control.clone(), row.job);
        let namespace = row.registry.incarnation()?;
        // The first question follows a safe point that saw no cancellation.
        row.kernel
            .lexical_audit
            .lock()
            .unwrap()
            .end_search_when(move || {
                ServiceRegistry::open(&control, namespace)
                    .and_then(|mut registry| registry.request_cancellation(job))
                    .expect("the cancellation was not saved");
                false
            });
        let error = row
            .kernel
            .verify_service_turn_inner(
                &row.registry,
                &row.lease,
                &row.bound,
                row.job,
                64 << 20,
                None,
                Some(NOW),
            )
            .err()
            .context("a canceled turn completed")?;
        assert!(row.registry.cancellation_requested(row.job)?);
        let proof = AuditDrainProof::from_error(&error).context("drain proof missing")?;
        assert!(
            error.is::<crate::service_execution::Canceled>(),
            "{error:#}"
        );
        let causes: Vec<_> = error.chain().map(ToString::to_string).collect();
        assert_eq!(
            causes,
            [
                proof.to_string(),
                crate::service_execution::Canceled.to_string()
            ]
        );
        assert_eq!(row.store.plain_read()?.token(), row.previous);
        assert_eq!(row.rows()?, (0, 1));
        let settled = row.registry.complete_job_with_query_audit_at(
            &row.lease,
            row.job,
            JobOutcome::Canceled,
            NOW,
            None,
            (Some(AuditEvidence::Drained(&proof)), None),
        )?;
        assert_eq!(settled.state, JobState::Canceled);
        assert_eq!(
            row.registry.integrity_audit_state(&row.lease)?,
            IntegrityAuditState::Clear
        );
        assert!(
            row.registry
                .recorded_integrity_damage(&row.lease)?
                .is_empty()
        );
        Ok(())
    }

    /// The cohort's saved intent follows the committed repair even when the
    /// turn then fails at the new publication.
    #[test]
    fn a_committed_repair_stays_with_its_cohort_when_the_look_at_it_fails() -> Result<()> {
        let mut row = MissingRow::new()?;
        let mut cursor = LexicalAuditCursor::default();
        cursor.end_search_when(|| false);
        let error = row
            .authorized_turn(
                &mut cursor,
                |read| {
                    ensure!(read.token()? == row.previous, "injected refusal");
                    row.kernel.attach_source_policy_read(read)
                },
                || Ok(()),
            )
            .unwrap_err();
        assert_eq!(error.to_string(), "injected refusal");
        let committed = row.store.plain_read()?.token();
        assert_eq!(committed.sequence, row.previous.sequence + 1);
        row.assert_intent(committed)
    }

    #[test]
    fn automatic_verify_restores_missing_plain_fts_before_canonical_search() -> Result<()> {
        let row = MissingRow::new()?;
        let pinned = row.store.plain_read()?;
        assert_eq!(pinned.token(), row.previous);
        let MissingRow {
            kernel,
            store,
            mut registry,
            registration,
            lease,
            bound,
            job,
            previous,
            control: _,
            source,
            database,
            target,
            positive,
            _folders,
        } = row;
        let namespace = registry.incarnation()?;
        let fts_rows = |connection: &Connection| -> Result<(i64, i64)> {
            Ok(connection.query_row(
                "SELECT (SELECT count(*) FROM fts WHERE rowid=?1),
                        (SELECT count(*) FROM fts WHERE rowid=?2)",
                params![target, positive],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?)
        };
        let cohort = registry
            .automatic_audit_context(&lease, job)?
            .context("automatic Verify cohort missing")?;
        assert!(!cohort.manual());
        let turn = kernel.verify_service_turn_inner(
            &registry,
            &lease,
            &bound,
            job,
            64 << 20,
            None,
            Some(NOW),
        )?;
        let proof = turn
            .query_completed
            .as_ref()
            .context("automatic Verify did not produce its sealed completion")?;
        registry.complete_automatic_audit(&lease, proof, NOW)?;
        let settled = registry.job(job)?;
        assert_eq!(settled.state, JobState::Succeeded);
        assert!(matches!(
            settled.outcome,
            Some(JobOutcome::Succeeded { revision: Some(revision) }) if revision == proof.revision()
        ));

        // Prove publication and physical restoration before issuing any Search.
        let repaired = store.plain_read()?.token();
        assert_eq!(repaired.incarnation, previous.incarnation);
        assert_eq!(repaired.sequence, previous.sequence + 1);
        assert_eq!(repaired.sequence, proof.revision().generation);
        assert_eq!(repaired.digest, proof.revision().revision);
        assert_eq!(pinned.token(), previous);
        let seen = kernel.current_reader()?;
        registry.observe_retained_audit_index(&lease, &seen, NOW + 1, 64 << 20)?;
        drop(seen);
        assert!(registry.due_automatic_audits(NOW + 1, 8)?.is_empty());
        let after = Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        assert_eq!(fts_rows(&after)?, (1, 1));
        drop(after);
        drop(pinned);

        let search = |literal: &str| {
            kernel.search(&SearchQuery {
                text: literal.into(),
                path_prefix: None,
                limit: 2,
                max_bytes: 4096,
            })
        };
        for (literal, path, text) in [
            ("repairneedle", TARGET, TARGET_TEXT),
            ("controlneedle", CONTROL, CONTROL_TEXT),
        ] {
            let reply = search(literal)?;
            assert_eq!(reply.generation, repaired.sequence);
            assert!(!reply.truncated);
            let [hit] = reply.hits.as_slice() else {
                anyhow::bail!("expected one canonical Search hit for {literal}");
            };
            assert!(!hit.truncated);
            assert_eq!(hit.text, text);
            assert_eq!(hit.citation.path, path);
            assert_eq!(
                hit.citation.content_hash,
                format!("{:x}", Sha256::digest(text.as_bytes()))
            );
            assert_eq!(
                hit.citation.location,
                DocumentLocation::Lines { start: 1, end: 1 }
            );
            assert_eq!((hit.citation.start_line, hit.citation.end_line), (1, 1));
            assert_eq!(fs::read(source.join(path))?, text.as_bytes());
        }
        let no_match = search("unmatchedneedle")?;
        assert_eq!(no_match.generation, repaired.sequence);
        assert!(!no_match.truncated);
        assert!(no_match.hits.is_empty());
        // With no new source publication and no queued recent paths, a later
        // idle sweep must find the older missing row through the same lane.
        let idle_time = proof
            .observation()
            .lexical_unix_ms
            .checked_add(24 * 60 * 60 * 1000)
            .context("idle audit clock overflow")?;
        let damaged = Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        assert_eq!(
            damaged.execute("DELETE FROM fts WHERE rowid=?1", [positive])?,
            1
        );
        assert_eq!(fts_rows(&damaged)?, (1, 0));
        drop(damaged);
        assert_eq!(store.plain_read()?.token(), repaired);
        let due = registry.due_automatic_audits(idle_time, 8)?;
        let [(idle_project, idle_revision)] = due.as_slice() else {
            anyhow::bail!("expected one due idle Verify: {due:?}");
        };
        assert_eq!(*idle_project, registration.binding);
        let idle_job = registry.enqueue_automatic_audit(
            *idle_project,
            *idle_revision,
            namespace,
            Incarnation::from_bytes([214; 16]),
            idle_time,
        )?;
        registry
            .claim_job_id(&lease, idle_job.id)?
            .context("idle Verify was not claimed")?;
        let turn = kernel.verify_service_turn_inner(
            &registry,
            &lease,
            &bound,
            idle_job.id,
            64 << 20,
            None,
            Some(idle_time),
        )?;
        let idle_proof = turn
            .query_completed
            .as_ref()
            .context("idle Verify did not produce its sealed completion")?;
        registry.complete_automatic_audit(&lease, idle_proof, idle_time)?;
        let idle_token = store.plain_read()?.token();
        assert_eq!(idle_token.sequence, repaired.sequence + 1);
        assert_eq!(idle_token.digest, idle_proof.revision().revision);
        let after = Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        assert_eq!(fts_rows(&after)?, (1, 1));
        drop(after);
        let reply = search("controlneedle")?;
        assert_eq!(reply.generation, idle_token.sequence);
        assert!(!reply.truncated);
        let [hit] = reply.hits.as_slice() else {
            anyhow::bail!("expected one canonical Search hit after idle Verify");
        };
        assert_eq!(
            (hit.citation.path.as_str(), hit.text.as_str()),
            (CONTROL, CONTROL_TEXT)
        );
        let request_time = idle_time
            .checked_add(1)
            .context("repair request clock overflow")?;
        assert!(registry.due_automatic_audits(request_time, 8)?.is_empty());
        let (wake, nomination) = std::sync::mpsc::sync_channel(1);
        let selected = kernel
            .refresh_service_snapshot()?
            .with_lexical_nomination_checkpoint(|| Ok(()))
            .with_lexical_audit_wake(move || {
                let _ = wake.try_send(());
            });
        let query = |text: &str| SearchQuery {
            text: text.into(),
            path_prefix: Some(TARGET.into()),
            limit: 2,
            max_bytes: 4096,
        };
        let exact = |request: &Kernel, text: &str| {
            request.search_response_with_filters(
                &query(text),
                crate::current::CurrentSearchMode::Lexical,
                None,
                &airk_core::result_page::ResultFilters::default(),
            )
        };
        assert!(exact(&selected, "unmatchedneedle")?.hits.is_empty());
        assert_eq!(
            nomination.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Empty)
        );
        assert!(
            kernel
                .lexical_audit
                .lock()
                .unwrap()
                .pending_search_arm()
                .is_none()
        );
        let damaged = Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        assert_eq!(
            damaged.execute("DELETE FROM fts WHERE rowid=?1", [target])?,
            1
        );
        assert_eq!(fts_rows(&damaged)?, (0, 1));
        drop(damaged);
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        let (waiting, reservation) = selected.clone().with_lexical_repair_waiter(
            idle_token,
            std::time::Instant::now() + std::time::Duration::from_secs(3600),
            move |verified| {
                let _ = send.try_send(verified);
            },
        );
        let ordinary = exact(&waiting, "repairneedle")?;
        assert!(reservation.is_registered());
        let duplicate = exact(&selected, "repairneedle")?;
        for reply in [&ordinary, &duplicate] {
            assert_eq!(reply.generation, idle_token.sequence);
            assert!(!reply.truncated && reply.hits.is_empty());
        }
        assert!(registry.due_automatic_audits(request_time, 8)?.is_empty());
        nomination
            .try_recv()
            .context("exact lexical miss did not wake the Verify owner")?;
        kernel.arm_pending_lexical_audit_at(&mut registry, &lease, Some(request_time))?;
        let due = registry.due_automatic_audits(request_time, 8)?;
        let [(request_project, request_revision)] = due.as_slice() else {
            anyhow::bail!("expected one due retrieval-nominated Verify: {due:?}");
        };
        assert_eq!(*request_project, registration.binding);
        let requested = registry.enqueue_automatic_audit(
            *request_project,
            *request_revision,
            namespace,
            Incarnation::from_bytes([215; 16]),
            request_time,
        )?;
        registry
            .claim_job_id(&lease, requested.id)?
            .context("nominated Verify was not claimed")?;
        let turn = kernel.verify_service_turn_inner(
            &registry,
            &lease,
            &bound,
            requested.id,
            64 << 20,
            None,
            Some(request_time),
        )?;
        let recovered = turn
            .query_completed
            .as_ref()
            .context("nominated Verify did not complete")?;
        registry.complete_automatic_audit(&lease, recovered, request_time)?;
        let token = store.plain_read()?.token();
        assert_eq!(token.sequence, idle_token.sequence + 1);
        assert_eq!(token.digest, recovered.revision().revision);
        let notice = receive
            .try_recv()
            .context("verified repair did not notify the reader")?;
        assert_eq!(notice.old, idle_token);
        assert_eq!(notice.new, token);
        assert!(!notice.elapsed.is_zero());
        let corrected = selected
            .replay_verified_lexical_repair(
                notice,
                &ordinary,
                &query("repairneedle"),
                None,
                &airk_core::result_page::ResultFilters::default(),
            )?
            .context("one-shot canonical replay declined the verified citation")?;
        assert_eq!(corrected.evidence.generation, token.sequence);
        assert_eq!(corrected.evidence.hits[0].citation.path, TARGET);
        let reply = exact(&selected, "repairneedle")?;
        assert!(selected.observed_lexical_repair_times().is_some());
        assert_eq!(reply.generation, token.sequence);
        let [hit] = reply.hits.as_slice() else {
            anyhow::bail!("expected one exact Search hit after nominated repair");
        };
        assert_eq!(
            (hit.citation.path.as_str(), hit.text.as_str()),
            (TARGET, TARGET_TEXT)
        );
        assert_eq!((hit.citation.start_line, hit.citation.end_line), (1, 1));
        assert!(
            kernel
                .lexical_audit
                .lock()
                .unwrap()
                .pending_search_arm()
                .is_none()
        );

        assert!(registry.recorded_integrity_damage(&lease)?.is_empty());
        kernel.settle_native_owner_after_owned_drain(&mut registry)?;
        Ok(())
    }
}
