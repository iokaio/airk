// SPDX-License-Identifier: Apache-2.0
//! Decision 88 recording cases. Expected hashes are SHA-256 of the fixture
//! bytes; labels are the fixed strings from the contract.
use super::*;
use airk_core::workbench_records::{LineCounts, TrailEvent, WorkspaceChangeKind};
use airk_ipc::workbench_recording::{HostActivity, TimedHostActivity};
use sha2::{Digest, Sha256};

fn id(byte: u8) -> WorkbenchId {
    Incarnation::from_bytes([byte; 16]).try_into().unwrap()
}

fn root_id() -> SourceRootId {
    SourceRootId::from_identity(Incarnation::from_bytes([8; 16]))
}

fn admit_all() -> HasherAdmitted {
    Arc::new(|| true)
}

fn sha(bytes: &[u8]) -> Option<Sha256Digest> {
    Some(Sha256Digest::from_bytes(Sha256::digest(bytes).into()))
}

struct Fixture {
    scratch: airk_ipc::test_support::PrivateTempDir,
    project: PathBuf,
    registry: Registry,
    bound: TurnBinding,
}

impl Fixture {
    fn new(outside: bool) -> Result<Self> {
        let scratch = airk_ipc::test_support::PrivateTempDir::new()?;
        let project = scratch.path().join("project");
        std::fs::create_dir(&project)?;
        let project = project.canonicalize()?;
        let bound = TurnBinding {
            service_instance: Incarnation::from_bytes([1; 16]),
            owner: Incarnation::from_bytes([2; 16]),
            conversation: id(3),
            click: id(4),
            process_owner: Incarnation::from_bytes([5; 16]),
            scope: Sha256Digest::from_bytes([6; 32]),
            index: IndexId::from_identity(Incarnation::from_bytes([7; 16])),
            roots: [root_id()].into(),
            other_indexes: BTreeMap::new(),
            write_folder_outside_project: outside,
            write_root: (!outside).then(|| WriteRoot {
                source_root_id: root_id(),
                source_root: project.clone(),
                write_folder: PathBuf::new(),
            }),
            cwd: project.clone(),
            client: Client::Codex,
            expected_vendor_session: None,
        };
        let control = scratch.path().join("control");
        airk_ipc::endpoint::prepare_root(&control)?;
        let registry = Registry::new(bound.service_instance, &control)?;
        Ok(Self {
            scratch,
            project,
            registry,
            bound,
        })
    }

    fn rows(&self, handle: TurnHandle) -> Result<Vec<TrailEvent>> {
        let scope = RecordScope::new(self.bound.index, self.bound.roots.iter().copied());
        self.registry.repo.read_snapshot(|snapshot| {
            let mut rows = Vec::new();
            let head = snapshot
                .sequence_head(&scope, handle.session())?
                .unwrap_or(0);
            snapshot.scan_trail(&scope, handle.session(), 0, head, |row| {
                rows.push(row);
                Ok(true)
            })?;
            Ok(rows)
        })
    }

    fn baseline(&self, handle: TurnHandle) -> Result<bool> {
        self.registry.workspace_baseline(
            handle,
            self.bound.process_owner,
            Some(None),
            Some(self.scratch.path().join("control")),
            None,
            admit_all(),
            WitnessLimits::default(),
        )
    }

    fn drained(&self, handle: TurnHandle) -> Result<()> {
        self.registry.append_process_activity(
            handle,
            self.bound.process_owner,
            TimedHostActivity {
                observed_at_ms: 1,
                activity: HostActivity::TreeDrained { confirmed: true },
            },
            None,
        )?;
        Ok(())
    }
}

fn coverage_of(rows: &[TrailEvent]) -> &WorkspaceCoverage {
    rows.iter()
        .find_map(|row| match &row.event {
            Observation::WorkspaceCoverage(coverage) => Some(coverage.as_ref()),
            _ => None,
        })
        .expect("coverage row")
}

#[test]
fn workspace_witness_labels_a_concurrent_edit_as_changed_during_the_turn() -> Result<()> {
    let f = Fixture::new(false)?;
    // Written just before the turn: a hot file, hashed in the baseline.
    std::fs::write(f.project.join("notes.txt"), b"draft\n")?;
    let handle = f.registry.register_fixture(f.bound.clone(), || true)?;
    assert!(f.baseline(handle)?);
    // The person edits the file while the agent runs.
    std::fs::write(f.project.join("notes.txt"), b"edited by me\n")?;
    f.drained(handle)?;
    let rows = f.rows(handle)?;
    let change = rows
        .iter()
        .find(|row| matches!(row.event, Observation::WorkspaceChange(_)))
        .expect("change row");
    // Host witness, no client: nothing is attributed to the agent.
    assert_eq!(change.witness.kind, WitnessKind::WorkbenchHost);
    assert_eq!(change.witness.client, None);
    assert_eq!(change.status, Status::Observed);
    assert_eq!(change.turn_id, Some(f.bound.click));
    let Observation::WorkspaceChange(row) = &change.event else {
        unreachable!()
    };
    assert_eq!(
        row.as_ref(),
        &WorkspaceChange {
            source_root_id: root_id(),
            path: "notes.txt".into(),
            change: WorkspaceChangeKind::Modified,
            sensitive: false,
            before_sha256: sha(b"draft\n"),
            before_unavailable: None,
            after_sha256: sha(b"edited by me\n"),
            lines: Some(LineCounts {
                added: 1,
                removed: 1
            }),
        }
    );
    assert!(
        row.summary(Some(""))
            .starts_with("Changed during this turn · Modified · notes.txt · +1 −1 · ")
    );
    let coverage = coverage_of(&rows);
    assert!(coverage.complete, "{:?}", coverage.limits);
    assert_eq!(coverage.write_folder.as_deref(), Some(""));
    assert_eq!((coverage.counts.modified, coverage.counts.listed), (1, 1));
    assert!(
        coverage
            .summary()
            .ends_with("Only the write folder was observed.")
    );
    // Rows carry no file content in either capture.
    let bytes = serde_json::to_string(&rows)?;
    assert!(!bytes.contains("edited by me") && !bytes.contains("draft"));
    Ok(())
}

#[test]
fn recorded_approvals_do_not_block_settlement_for_an_indexed_turn() -> Result<()> {
    use airk_core::{
        agent_assist::receipt::Termination,
        service_events::workbench_lifecycle::WorkbenchPermissionResolution,
        workbench_records::{AgentDecision, AgentDecisionChoice, AgentDecisionStage, Capture},
    };

    // The scored Copilot turn requested and received two approvals before exit.
    // Keep that order for all three producers of the same host activity.
    for client in [Client::Copilot, Client::ClaudeCode, Client::Codex] {
        let mut f = Fixture::new(false)?;
        f.bound.client = client;
        std::fs::write(f.project.join("notes.txt"), b"draft\n")?;
        let handle = f.registry.register_fixture(f.bound.clone(), || true)?;
        assert!(f.baseline(handle)?);
        let publication = RevisionToken {
            incarnation: Incarnation::from_bytes([9; 16]),
            generation: 5,
            revision: Sha256Digest::from_bytes([6; 32]),
        };
        let report = |at, activity| {
            f.registry.append_process_activity(
                handle,
                f.bound.process_owner,
                TimedHostActivity {
                    observed_at_ms: at,
                    activity,
                },
                Some(publication),
            )
        };
        assert_eq!(report(1, HostActivity::Launch)?, Some(Capture::Outline));
        for (offset, decision_id) in [(2, id(11)), (4, id(12))] {
            assert_eq!(
                report(
                    offset,
                    HostActivity::AgentDecision(AgentDecision {
                        decision_id,
                        decision: AgentDecisionStage::Prompt {
                            text: Some("Update file".into()),
                            choices: vec![AgentDecisionChoice::Deny, AgentDecisionChoice::Allow],
                            labels: Some(vec!["Deny".into(), "Allow once".into()]),
                        },
                    })
                )?,
                Some(Capture::Outline)
            );
            assert_eq!(
                report(
                    offset + 1,
                    HostActivity::AgentDecision(AgentDecision {
                        decision_id,
                        decision: AgentDecisionStage::Resolved {
                            answer: Some(AgentDecisionChoice::Allow),
                            outcome: WorkbenchPermissionResolution::Answered,
                        },
                    })
                )?,
                Some(Capture::Outline)
            );
        }
        std::fs::write(f.project.join("notes.txt"), b"approved edit\n")?;
        assert_eq!(
            report(
                6,
                HostActivity::Exit {
                    termination: Termination::Exit { code: 0 },
                }
            )?,
            Some(Capture::Outline)
        );
        f.drained(handle)?;
        f.registry.close(handle)?;

        let rows = f.rows(handle)?;
        assert_eq!(rows[0].publication, Some(publication));
        for (pair, decision_id) in rows[1..5].as_chunks::<2>().0.iter().zip([id(11), id(12)]) {
            for row in pair {
                assert_eq!(row.witness.client, Some(client));
                assert_eq!(row.publication, None);
            }
            assert!(
                matches!(&pair[0].event, Observation::AgentDecision(AgentDecision {
                decision_id: id, decision: AgentDecisionStage::Prompt { .. }
            }) if *id == decision_id)
            );
            assert!(
                matches!(&pair[1].event, Observation::AgentDecision(AgentDecision {
                decision_id: id,
                decision: AgentDecisionStage::Resolved {
                    answer: Some(AgentDecisionChoice::Allow),
                    outcome: WorkbenchPermissionResolution::Answered,
                },
            }) if *id == decision_id)
            );
        }
        assert!(matches!(rows[5].event, Observation::CommandExit { .. }));
        assert_eq!(rows[5].publication, Some(publication));
        assert!(coverage_of(&rows).complete);
        assert_eq!(coverage_of(&rows).counts.modified, 1);
    }
    Ok(())
}

#[test]
fn workspace_witness_without_drain_records_a_missing_settlement() -> Result<()> {
    let f = Fixture::new(false)?;
    let handle = f.registry.register_fixture(f.bound.clone(), || true)?;
    assert!(f.baseline(handle)?);
    std::fs::write(f.project.join("late.txt"), b"x\n")?;
    f.registry.close(handle)?;
    let rows = f.rows(handle)?;
    assert!(
        !rows
            .iter()
            .any(|row| matches!(row.event, Observation::WorkspaceChange(_)))
    );
    let coverage = coverage_of(&rows);
    assert!(!coverage.complete);
    assert_eq!(coverage.limits, vec![CoverageLimit::SettlementMissing]);
    assert_eq!(coverage.window.and_then(|window| window.settled_ms), None);
    assert!(
        coverage
            .summary()
            .contains("Partial: some changes may be missing.")
    );
    Ok(())
}

#[test]
fn workspace_witness_outside_the_project_records_only_coverage() -> Result<()> {
    let f = Fixture::new(true)?;
    let handle = f.registry.register_fixture(f.bound.clone(), || true)?;
    assert!(!f.baseline(handle)?);
    f.drained(handle)?;
    let rows = f.rows(handle)?;
    let coverage = coverage_of(&rows);
    assert_eq!(coverage.source_root_id, None);
    assert_eq!(coverage.write_folder, None);
    assert_eq!(
        coverage.limits,
        vec![CoverageLimit::WriteFolderOutsideProject]
    );
    assert!(
        !rows
            .iter()
            .any(|row| matches!(row.event, Observation::WorkspaceChange(_)))
    );
    Ok(())
}

#[test]
fn workspace_witness_without_a_source_policy_takes_no_baseline() -> Result<()> {
    let f = Fixture::new(false)?;
    let handle = f.registry.register_fixture(f.bound.clone(), || true)?;
    let observed = f.registry.workspace_baseline(
        handle,
        f.bound.process_owner,
        None,
        None,
        None,
        admit_all(),
        WitnessLimits::default(),
    )?;
    assert!(!observed);
    f.drained(handle)?;
    let coverage = coverage_of(&f.rows(handle)?).clone();
    assert_eq!(coverage.limits, vec![CoverageLimit::BaselineUnavailable]);
    assert_eq!(coverage.source_root_id, Some(root_id()));
    Ok(())
}

#[test]
fn workspace_witness_closed_during_the_baseline_records_a_missing_settlement() -> Result<()> {
    let f = Fixture::new(false)?;
    std::fs::write(f.project.join("early.txt"), b"x\n")?;
    let handle = f.registry.register_fixture(f.bound.clone(), || true)?;
    let begun = f
        .registry
        .begin_workspace_baseline(handle, f.bound.process_owner, None)?
        .expect("an edit turn inside the project");
    let folder = begun.folder.clone();
    // The walk is still running when the host closes the registration.
    let taken = Baseline::take(
        WitnessFolder {
            policy: None,
            ..folder
        },
        WitnessLimits::default(),
        SystemTime::now(),
    );
    f.registry.close(handle)?;
    let started = Arc::new(AtomicBool::new(false));
    let hasher_started = started.clone();
    let installed = f.registry.finish_workspace_baseline(
        handle,
        begun,
        Some(taken),
        Some(Box::new(())),
        Arc::new(move || {
            hasher_started.store(true, Ordering::Release);
            true
        }),
    )?;
    assert!(
        !installed,
        "a closed registration must not install a hasher"
    );
    assert!(!started.load(Ordering::Acquire));
    let rows = f.rows(handle)?;
    let coverage = coverage_of(&rows);
    assert_eq!(coverage.limits, vec![CoverageLimit::SettlementMissing]);
    assert_eq!(coverage.window.and_then(|window| window.settled_ms), None);
    assert!(!coverage.complete);
    Ok(())
}

#[test]
fn workspace_witness_hasher_waits_for_resource_admission_and_reports_the_budget() -> Result<()> {
    let f = Fixture::new(false)?;
    std::fs::write(f.project.join("big.txt"), b"before\n")?;
    let old = SystemTime::now() - std::time::Duration::from_secs(3600);
    std::fs::File::options()
        .write(true)
        .open(f.project.join("big.txt"))?
        .set_times(std::fs::FileTimes::new().set_modified(old))?;
    let handle = f.registry.register_fixture(f.bound.clone(), || true)?;
    let asked = Arc::new(AtomicBool::new(false));
    let observed = asked.clone();
    // The injected service preset refuses background work.
    let refused: HasherAdmitted = Arc::new(move || {
        observed.store(true, Ordering::Release);
        false
    });
    assert!(f.registry.workspace_baseline(
        handle,
        f.bound.process_owner,
        Some(None),
        None,
        Some(Box::new(())),
        refused,
        WitnessLimits::default(),
    )?);
    std::fs::write(f.project.join("big.txt"), b"after!!\n")?;
    f.drained(handle)?;
    assert!(
        asked.load(Ordering::Acquire),
        "the hasher asked for admission"
    );
    let rows = f.rows(handle)?;
    let change = rows
        .iter()
        .find_map(|row| match &row.event {
            Observation::WorkspaceChange(change) => Some(change.as_ref().clone()),
            _ => None,
        })
        .expect("change row");
    assert_eq!(change.before_sha256, None);
    assert_eq!(
        change.before_unavailable,
        Some(airk_core::workbench_records::BeforeUnavailable::Budget)
    );
    Ok(())
}
