// SPDX-License-Identifier: Apache-2.0

use super::*;
use airk_core::agent_assist::{
    hook::{HOOK_SCHEMA, HookEventKind, ToolKind},
    receipt::{BashHookCapture, parse_bash_hook_capture},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

fn id(byte: u8) -> WorkbenchId {
    Incarnation::from_bytes([byte; 16]).try_into().unwrap()
}

fn binding(root: PathBuf) -> TurnBinding {
    TurnBinding {
        service_instance: Incarnation::from_bytes([1; 16]),
        owner: Incarnation::from_bytes([2; 16]),
        conversation: id(3),
        click: id(4),
        process_owner: Incarnation::from_bytes([5; 16]),
        scope: Sha256Digest::from_bytes([6; 32]),
        index: IndexId::from_identity(Incarnation::from_bytes([7; 16])),
        roots: [SourceRootId::from_identity(Incarnation::from_bytes(
            [8; 16],
        ))]
        .into(),
        other_indexes: BTreeMap::new(),
        write_folder_outside_project: false,
        write_root: None,
        cwd: root,
        client: Client::ClaudeCode,
        expected_vendor_session: Some("fixture-vendor".into()),
    }
}

fn hook(cwd: &std::path::Path) -> HookEvent {
    let capture = parse_bash_hook_capture(BashHookCapture {
        argv: &["cargo", "test", "--lib"],
        session_id: "fixture-vendor",
        tool_use_id: "fixture-tool",
        termination: Termination::Exit { code: 0 },
        capture: CaptureState::Unknown,
        merged_output: "running 1 test\ntest fixture ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n",
    });
    assert!(matches!(
        capture,
        airk_core::agent_assist::receipt::CommandResult::Observed(_)
    ));
    HookEvent {
        schema: HOOK_SCHEMA.into(),
        client: HookClient::ClaudeCode,
        session: "fixture-vendor".into(),
        agent: None,
        cwd: cwd.to_string_lossy().into(),
        event: HookEventKind::PostToolUse {
            tool: ToolKind::Other,
            paths: Vec::new(),
        },
        observations: Vec::new(),
        tool_evidence: None,
        failure_link: None,
        command_result: Some(capture.into()),
        profile: None,
    }
}

#[test]
fn workbench_binding_legacy_fences_require_exact_image_and_receipt_support() {
    let owner = airk_host::test_support::tempdir().unwrap();
    let event = hook(owner.path());
    let actual = "01".repeat(32);
    let image = Sha256Digest::from_bytes([1; 32]);
    assert!(
        qualify_legacy_receipt(&event, ReceiptFence::Ordinary, true, true)
            .unwrap()
            .is_none()
    );
    assert!(
        qualify_legacy_receipt(&event, ReceiptFence::Instance, true, true)
            .unwrap()
            .is_some()
    );
    assert!(
        qualify_legacy_receipt(&event, ReceiptFence::Instance, true, false)
            .unwrap()
            .is_none()
    );
    let image_fence = || ReceiptFence::InstalledImage {
        expected: image,
        actual: &actual,
    };
    assert!(
        qualify_legacy_receipt(&event, image_fence(), true, true)
            .unwrap()
            .is_some()
    );
    assert_eq!(
        qualify_legacy_receipt(&event, image_fence(), false, true).err(),
        Some("agent_hook_receipt_unsupported")
    );
    assert_eq!(
        qualify_legacy_receipt(
            &event,
            ReceiptFence::InstalledImage {
                expected: Sha256Digest::from_bytes([2; 32]),
                actual: &actual
            },
            true,
            true,
        )
        .err(),
        Some("agent_hook_service_image_changed")
    );
}

#[test]
fn workbench_binding_scopes_receipts_and_stable_execution_identity() -> Result<()> {
    let temp = airk_ipc::test_support::PrivateTempDir::new()?;
    let control = temp.path().join("control");
    airk_ipc::endpoint::prepare_root(&control)?;
    let repo = super::super::bind(&control)?;
    let selected = binding(temp.path().canonicalize()?);
    let registry = Registry::new(selected.service_instance, &control)?;
    let live = Arc::new(AtomicBool::new(true));
    let lease = live.clone();
    let turn =
        registry.register_fixture(selected.clone(), move || lease.load(Ordering::Acquire))?;
    let repeated = registry.register_fixture(selected.clone(), || true)?;
    assert_eq!(turn.session(), repeated.session());
    let mut conflicting = selected.clone();
    conflicting.scope = Sha256Digest::from_bytes([9; 32]);
    assert!(registry.register_fixture(conflicting, || true).is_err());
    assert!(registry.bind_vendor(turn, "unapproved").is_err());

    let event = hook(&selected.cwd);
    let peer = HookParticipant {
        child: None,
        client: HookClient::ClaudeCode,
        vendor_session: "fixture-vendor".into(),
        vendor_child: None,
    };
    let receipt = qualify_legacy_receipt(&event, ReceiptFence::Instance, true, true)
        .expect("valid receipt route")
        .expect("qualified receipt")
        .for_recording()
        .expect("resolved receipt cwd");
    assert!(
        registry
            .append_hook_receipt(turn, &peer, &receipt, 10, None)?
            .is_none()
    );
    assert!(!control.join("workbench-records").exists());
    registry.bind_vendor(turn, &peer.vendor_session)?;
    assert!(
        registry
            .append_hook_receipt(
                turn,
                &HookParticipant {
                    child: Some(id(9)),
                    ..peer.clone()
                },
                &receipt,
                10,
                None
            )?
            .is_none()
    );

    let registered = registry
        .append_hook_receipt(turn, &peer, &receipt, 10, None)?
        .context("registered receipt absent")?;
    let WriteResult::Accepted(first) = registered else {
        bail!("recording unavailable")
    };
    let retried = registry.append_hook_receipt(turn, &peer, &receipt, 20, None)?;
    assert!(matches!(retried, Some(WriteResult::Accepted(ref row)) if row == &first));
    let scope = RecordScope::new(selected.index, selected.roots.iter().copied());
    let super::super::Lookup::Found(row) = repo.read_event(&scope, first.id)? else {
        bail!("receipt missing from native reopen")
    };
    assert_eq!(row.session_id, turn.session());
    assert_eq!(row.turn_id, Some(selected.click));
    assert!(matches!(row.event, Observation::TestReceipt { .. }));

    let each = |byte, event| HostObservation {
        id: id(byte),
        at_ms: 30,
        publication: None,
        gaps: Vec::new(),
        event,
        origin: Origin::Host,
        execution: Some(Sha256Digest::from_bytes([10; 32])),
    };
    let saved_execution = |receipt| -> Result<WorkbenchId> {
        let WriteResult::Accepted(saved): WriteResult<TrailReceipt> = receipt else {
            bail!("host observation refused")
        };
        let super::super::Lookup::Found(mut stored) = repo.read_event(&scope, saved.id)? else {
            bail!("host observation missing")
        };
        Ok(*execution_slot(&mut stored.event).context("stored execution missing")?)
    };
    let launch = registry.append_host(
        turn,
        each(
            11,
            Observation::CommandLaunch {
                execution_id: id(12),
                command_text: None,
            },
        ),
    )?;
    let exit = registry.append_host(
        turn,
        each(
            13,
            Observation::CommandExit {
                execution_id: id(14),
                termination: Termination::Exit { code: 0 },
            },
        ),
    )?;
    assert_eq!(saved_execution(launch)?, saved_execution(exit)?);
    assert!(
        Registry::new(Incarnation::from_bytes([15; 16]), &control)?
            .register_fixture(selected, || true)
            .is_err()
    );
    live.store(false, Ordering::Release);
    assert!(
        registry
            .append_hook_receipt(turn, &peer, &receipt, 20, None)
            .is_err()
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn workbench_child_receipt_keeps_gaps_under_its_own_turn_and_closes_independently() -> Result<()> {
    let temp = airk_ipc::test_support::PrivateTempDir::new()?;
    let control = temp.path().join("control");
    airk_ipc::endpoint::prepare_root(&control)?;
    let repo = super::super::bind(&control)?;
    let selected = binding(temp.path().canonicalize()?);
    let registry = Registry::new(selected.service_instance, &control)?;
    let turn = registry.register_fixture(selected.clone(), || true)?;
    registry.bind_vendor(turn, "fixture-vendor")?;
    let child = id(20);
    let participant = HookParticipant {
        child: Some(child),
        client: HookClient::ClaudeCode,
        vendor_session: "child-fixture-vendor".into(),
        vendor_child: None,
    };
    for parent_id in [
        selected.click,
        selected.conversation,
        selected.owner.try_into()?,
        selected.process_owner.try_into()?,
        selected.service_instance.try_into()?,
        turn.session(),
    ] {
        assert!(
            registry
                .bind_child_session(
                    turn,
                    HookParticipant {
                        child: Some(parent_id),
                        ..participant.clone()
                    }
                )
                .is_err()
        );
    }
    registry.bind_child_session(turn, participant.clone())?;
    let mut event = hook(&selected.cwd);
    event.session = participant.vendor_session.clone();
    let receipt = qualify_legacy_receipt(&event, ReceiptFence::Instance, true, true)
        .expect("qualified recording route")
        .expect("qualified child receipt")
        .for_recording()
        .expect("resolved child receipt cwd");
    let Some(WriteResult::Accepted(saved)) =
        registry.append_hook_receipt(turn, &participant, &receipt, 10, None)?
    else {
        bail!("child receipt was not recorded");
    };
    let scope = RecordScope::new(selected.index, selected.roots.iter().copied());
    let super::super::Lookup::Found(row) = repo.read_event(&scope, saved.id)? else {
        bail!("child receipt missing from native reopen");
    };
    assert_eq!(row.session_id, turn.session());
    assert_eq!(row.turn_id, Some(child));
    assert!(
        row.gaps
            .iter()
            .any(|gap| gap.kind == GapKind::CaptureTruncated)
    );
    registry.close_child_session(turn, child)?;
    assert!(
        registry
            .append_hook_receipt(turn, &participant, &receipt, 20, None)?
            .is_none()
    );
    assert!(
        registry
            .bind_child_session(turn, participant.clone())
            .is_err()
    );
    assert!(
        registry
            .bind_child_session(
                turn,
                HookParticipant {
                    child: Some(id(21)),
                    ..participant
                }
            )
            .is_err()
    );
    assert!(registry.is_live(turn));
    Ok(())
}

#[test]
fn recording_address_rechecks_the_registered_click_scope_and_activity_policy_after_close()
-> Result<()> {
    use crate::workbench_records::ClassPolicy;
    use airk_core::workbench_records::RecordClass;
    let root = airk_ipc::test_support::PrivateTempDir::new()?;
    let binding = binding(root.path().canonicalize()?);
    let registry = Registry::new(binding.service_instance, root.path())?;
    let live = Arc::new(AtomicBool::new(true));
    let grant = live.clone();
    let turn = registry.register_fixture(binding.clone(), move || grant.load(Ordering::SeqCst))?;
    let address = registry
        .recording_address(turn)?
        .context("live recording address")?;
    assert_eq!(address.index_id, binding.index);
    assert_eq!(address.session_id, turn.session());
    assert!(
        registry
            .recording_address(TurnHandle {
                session: id(200),
                ..turn
            })?
            .is_none()
    );
    registry.close(turn)?;
    assert!(registry.recording_address(turn)?.is_some());
    let policy = ClassPolicy::default_for(RecordClass::Activity);
    registry.repo.set_policy(
        RecordClass::Activity,
        ClassPolicy {
            enabled: false,
            ..policy
        },
    )?;
    assert!(registry.recording_address(turn)?.is_none());
    let record_scope = RecordScope::new(binding.index, binding.roots.iter().copied());
    let off = registry.register_fixture(
        TurnBinding {
            write_folder_outside_project: true,
            write_root: None,
            click: id(19),
            process_owner: Incarnation::from_bytes([20; 16]),
            ..binding
        },
        || true,
    )?;
    registry.repo.set_policy(
        RecordClass::Activity,
        ClassPolicy::default_for(RecordClass::Activity),
    )?;
    assert!(registry.recording_address(off)?.is_none());
    assert_eq!(
        registry
            .repo
            .read_snapshot(|snapshot| snapshot.sequence_head(&record_scope, off.session()))?,
        None
    );
    assert!(registry.recording_address(turn)?.is_some());
    live.store(false, Ordering::SeqCst);
    assert!(registry.recording_address(turn)?.is_none());
    Ok(())
}

#[test]
fn host_activity_checks_process_capture_and_recording_at_write_time() -> Result<()> {
    use crate::workbench_records::ClassPolicy;
    use airk_core::workbench_records::{Capture, RecordClass};
    use airk_ipc::workbench_recording::{HostActivity, TimedHostActivity};

    let scratch = airk_ipc::test_support::PrivateTempDir::new()?;
    let bound = binding(scratch.path().canonicalize()?);
    let registry = Registry::new(bound.service_instance, scratch.path())?;
    let scope = RecordScope::new(bound.index, bound.roots.iter().copied());
    let rows = |handle: TurnHandle| {
        registry.repo.read_snapshot(|snapshot| {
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
    };
    let publication = RevisionToken {
        incarnation: Incarnation::from_bytes([99; 16]),
        generation: 3,
        revision: Sha256Digest::from_bytes([97; 32]),
    };
    let observe = |handle, process, activity| {
        registry.append_process_activity(
            handle,
            process,
            TimedHostActivity {
                observed_at_ms: 1,
                activity,
            },
            Some(publication),
        )
    };
    let statement = |text: &str| HostActivity::ClientOutput {
        statement: Some(text.into()),
        truncated: false,
    };
    let set = |enabled, capture| {
        registry.repo.set_policy(
            RecordClass::Activity,
            ClassPolicy {
                enabled,
                capture: Some(capture),
                ..ClassPolicy::default_for(RecordClass::Activity)
            },
        )
    };
    set(true, Capture::FullText)?;
    let handle = registry.register_fixture(bound.clone(), || true)?;
    assert_eq!(
        observe(handle, bound.process_owner, HostActivity::Launch)?,
        Some(Capture::FullText)
    );
    assert!(
        observe(
            handle,
            Incarnation::from_bytes([90; 16]),
            statement("unrelated")
        )
        .is_err()
    );
    set(true, Capture::Outline)?;
    assert_eq!(
        observe(
            handle,
            bound.process_owner,
            statement("private reply canary")
        )?,
        Some(Capture::Outline)
    );
    assert_eq!(
        observe(
            handle,
            bound.process_owner,
            statement("private reply canary")
        )?,
        Some(Capture::Outline)
    );
    observe(
        handle,
        bound.process_owner,
        HostActivity::Exit {
            termination: Termination::Cancellation,
        },
    )?;
    let saved = rows(handle)?;
    assert_eq!(saved.len(), 3);
    assert!(saved.iter().all(|row| {
        row.publication == Some(publication)
            && row
                .gaps
                .iter()
                .all(|gap| gap.kind != GapKind::RevisionUnavailable)
    }));
    assert!(matches!(
        saved[2].event,
        Observation::CommandExit {
            termination: Termination::Cancellation,
            ..
        }
    ));
    assert_eq!(
        saved[1].event,
        Observation::AgentStatement {
            statement_text: None
        }
    );
    assert_eq!(saved[1].capture, Capture::Outline);
    assert!(!serde_json::to_string(&saved)?.contains("private reply canary"));
    registry.close(handle)?;
    set(false, Capture::Outline)?;
    let off_process = Incarnation::from_bytes([70; 16]);
    let off = registry.register_fixture(
        TurnBinding {
            click: id(70),
            process_owner: off_process,
            ..bound.clone()
        },
        || true,
    )?;
    assert_eq!(observe(off, off_process, HostActivity::Launch)?, None);
    set(true, Capture::FullText)?;
    assert_eq!(observe(off, off_process, statement("off canary"))?, None);
    assert!(rows(off)?.is_empty());
    registry.close(off)?;
    for (click, text, expected) in [
        (71, "The checks passed.", Some("The checks passed.")),
        (72, "Read ../private/file", None),
        (73, "password=private-value", None),
    ] {
        let process = Incarnation::from_bytes([click; 16]);
        let handle = registry.register_fixture(
            TurnBinding {
                click: id(click),
                process_owner: process,
                ..bound.clone()
            },
            || true,
        )?;
        observe(handle, process, statement(text))?;
        registry.close(handle)?;
        let saved = rows(handle)?;
        assert_eq!(saved.len(), 1);
        assert_eq!(
            saved[0].event,
            Observation::AgentStatement {
                statement_text: expected.map(str::to_owned)
            }
        );
    }
    assert!(
        observe(
            handle,
            bound.process_owner,
            HostActivity::Exit {
                termination: Termination::Exit { code: 0 }
            }
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn host_activity_records_agent_prompt_answer_and_delivery_in_outline() -> Result<()> {
    use crate::workbench_records::ClassPolicy;
    use airk_core::{
        service_events::workbench_lifecycle::WorkbenchPermissionResolution,
        workbench_records::{
            AgentDecision, AgentDecisionChoice, AgentDecisionStage, Capture, RecordClass,
        },
    };
    use airk_ipc::workbench_recording::{HostActivity, TimedHostActivity};

    let scratch = airk_ipc::test_support::PrivateTempDir::new()?;
    let bound = binding(scratch.path().canonicalize()?);
    let registry = Registry::new(bound.service_instance, scratch.path())?;
    registry.repo.set_policy(
        RecordClass::Activity,
        ClassPolicy {
            enabled: true,
            capture: Some(Capture::Outline),
            ..ClassPolicy::default_for(RecordClass::Activity)
        },
    )?;
    let handle = registry.register_fixture(bound.clone(), || true)?;
    let decision_id = id(75);
    for stage in [
        AgentDecisionStage::Prompt {
            text: Some("May I update the fixture?".into()),
            choices: vec![AgentDecisionChoice::Deny, AgentDecisionChoice::Allow],
            labels: Some(vec!["Keep the file".into(), "Approve this change".into()]),
        },
        AgentDecisionStage::Resolved {
            answer: Some(AgentDecisionChoice::Deny),
            outcome: WorkbenchPermissionResolution::Answered,
        },
    ] {
        let observation = TimedHostActivity {
            observed_at_ms: 1,
            activity: HostActivity::AgentDecision(AgentDecision {
                decision_id,
                decision: stage,
            }),
        };
        for _ in 0..2 {
            assert_eq!(
                registry.append_process_activity(
                    handle,
                    bound.process_owner,
                    observation.clone(),
                    None,
                )?,
                Some(Capture::Outline)
            );
        }
    }
    registry.repo.set_policy(
        RecordClass::Activity,
        ClassPolicy {
            enabled: true,
            capture: Some(Capture::FullText),
            ..ClassPolicy::default_for(RecordClass::Activity)
        },
    )?;
    let feedback_id = id(76);
    assert_eq!(
        registry.append_process_activity(
            handle,
            bound.process_owner,
            TimedHostActivity {
                observed_at_ms: 2,
                activity: HostActivity::AgentDecision(AgentDecision {
                    decision_id: feedback_id,
                    decision: AgentDecisionStage::Feedback {
                        reason:
                            airk_core::workbench_records::WorkbenchAgentFailureReason::AgentError,
                        message: Some("token: abc123".into()),
                    },
                }),
            },
            None,
        )?,
        Some(Capture::FullText),
    );
    registry.close(handle)?;
    let scope = RecordScope::new(bound.index, bound.roots.iter().copied());
    let rows = registry.repo.read_snapshot(|snapshot| {
        let mut rows = Vec::new();
        let head = snapshot.sequence_head(&scope, handle.session())?.unwrap();
        snapshot.scan_trail(&scope, handle.session(), 0, head, |row| {
            rows.push(serde_json::to_value(row)?);
            Ok(true)
        })?;
        Ok(rows)
    })?;
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["schema"], "airk.workbench.trail-event/5");
    assert_eq!(
        rows[0]["event"],
        serde_json::json!({
            "kind":"agent_decision","decision_id":decision_id,
            "decision":{"stage":"prompt","text":null,"choices":["deny","allow"],"labels":null},
        })
    );
    assert_eq!(
        rows[1]["event"],
        serde_json::json!({
            "kind":"agent_decision","decision_id":decision_id,
            "decision":{"stage":"resolved","answer":"deny","outcome":"answered"},
        })
    );
    assert_eq!(
        rows[2]["event"],
        serde_json::json!({
            "kind":"agent_decision","decision_id":feedback_id,
            "decision":{"stage":"feedback","reason":"agent_error","message":"token: [redacted]"},
        })
    );
    assert!(
        rows[2]["gaps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|gap| gap["kind"] == "capture_truncated")
    );
    assert!(!rows[2].to_string().contains("abc123"));
    Ok(())
}

#[test]
fn host_activity_reopens_url_guidance_and_masks_secrets() -> Result<()> {
    use crate::workbench_records::ClassPolicy;
    use airk_core::workbench_records::{
        AgentDecision, AgentDecisionChoice, AgentDecisionStage, Capture, RecordClass,
        WorkbenchAgentFailureReason,
    };
    use airk_ipc::workbench_recording::{HostActivity, TimedHostActivity};

    let scratch = airk_ipc::test_support::PrivateTempDir::new()?;
    let bound = binding(scratch.path().canonicalize()?);
    let registry = Registry::new(bound.service_instance, scratch.path())?;
    registry.repo.set_policy(
        RecordClass::Activity,
        ClassPolicy {
            enabled: true,
            capture: Some(Capture::FullText),
            ..ClassPolicy::default_for(RecordClass::Activity)
        },
    )?;
    let handle = registry.register_fixture(bound.clone(), || true)?;
    let cases = [
        (
            "Visit https://auth.example/login",
            Some("Visit https://auth.example/login"),
        ),
        (
            "Visit https://auth.example/login?token=opaque&next=app",
            Some("Visit https://auth.example/login?token=[redacted]&next=app"),
        ),
        (
            "Visit https://alice:opaque@auth.example/login",
            Some("Visit https://[redacted]@auth.example/login"),
        ),
        (
            "Visit http://auth.example/login then use password opaque",
            Some("Visit http://auth.example/login then use password [redacted]"),
        ),
        (
            "Visit https://auth.example/login then present credentials opaque",
            Some("Visit https://auth.example/login then present credentials [redacted]"),
        ),
        (
            "Visit https://auth.example/login then use api key opaque",
            Some("Visit https://auth.example/login then use api key [redacted]"),
        ),
        (
            "Visit https://auth.example/login or open /private/local",
            None,
        ),
        ("Visit file:///private/local", None),
        (
            r"Visit https://auth.example/login or C:\private\local",
            None,
        ),
    ];
    for (n, (input, _)) in cases.iter().enumerate() {
        for decision in [
            AgentDecisionStage::Prompt {
                text: Some((*input).into()),
                choices: vec![AgentDecisionChoice::Deny],
                labels: Some(vec![(*input).into()]),
            },
            AgentDecisionStage::Feedback {
                reason: WorkbenchAgentFailureReason::AgentError,
                message: Some((*input).into()),
            },
        ] {
            registry.append_process_activity(
                handle,
                bound.process_owner,
                TimedHostActivity {
                    observed_at_ms: 1,
                    activity: HostActivity::AgentDecision(AgentDecision {
                        decision_id: id(100 + u8::try_from(n)?),
                        decision,
                    }),
                },
                None,
            )?;
        }
    }
    registry.close(handle)?;
    let scope = RecordScope::new(bound.index, bound.roots.iter().copied());
    registry.repo.read_snapshot(|snapshot| {
        let head = snapshot.sequence_head(&scope, handle.session())?.unwrap();
        let mut count = 0;
        snapshot.scan_trail(&scope, handle.session(), 0, head, |row| {
            let expected = cases[count / 2].1;
            let Observation::AgentDecision(decision) = &row.event else {
                panic!("expected decision")
            };
            match &decision.decision {
                AgentDecisionStage::Prompt { text, labels, .. } => {
                    assert_eq!(text.as_deref(), expected);
                    assert_eq!(labels.as_ref().map(|labels| labels[0].as_str()), expected);
                }
                AgentDecisionStage::Feedback { message, .. } => {
                    assert_eq!(message.as_deref(), expected)
                }
                AgentDecisionStage::Resolved { .. } => panic!("unexpected resolution"),
            }
            count += 1;
            Ok(true)
        })?;
        assert_eq!(count, 2 * cases.len());
        Ok(())
    })
}

fn scope_observation(binding: &TurnBinding, located: bool) -> HostObservation {
    use airk_core::workbench_records::{Action, SourceLocator};
    let publication = RevisionToken {
        incarnation: binding.service_instance,
        generation: 1,
        revision: binding.scope,
    };
    HostObservation {
        id: id(45),
        at_ms: 1,
        publication: Some(publication),
        gaps: Vec::new(),
        event: if located {
            Observation::FileAction {
                action: Action::Read,
                source: SourceLocator {
                    index_id: binding.index,
                    source_root_id: *binding.roots.first().unwrap(),
                    publication,
                    source_relative_path: "guide.md".into(),
                    content_sha256: None,
                    lines: None,
                },
            }
        } else {
            Observation::AgentStatement {
                statement_text: None,
            }
        },
        origin: if located {
            Origin::Host
        } else {
            Origin::ClientStream
        },
        execution: None,
    }
}

#[test]
fn host_activity_revoke_before_final_admission_discards_located_and_unlocated_writes() -> Result<()>
{
    use std::{
        sync::{Barrier, atomic::AtomicUsize, mpsc},
        time::Duration,
    };

    for located in [false, true] {
        let root = airk_ipc::test_support::PrivateTempDir::new()?;
        let binding = binding(root.path().canonicalize()?);
        let registry = Registry::new(binding.service_instance, root.path())?;
        let selection = RecordingSelection::fixture(binding.service_instance, binding.scope)?;
        let scope = RecordScope::new(binding.index, binding.roots.iter().copied());
        let observation = scope_observation(&binding, located);
        let (entered, reached) = mpsc::channel();
        let resume = Arc::new(Barrier::new(2));
        let checks = Arc::new(AtomicUsize::new(0));
        let turn = registry.register(binding, selection.clone(), {
            let checks = checks.clone();
            let resume = resume.clone();
            move || {
                // live_turn checked the selection. Pause the writer immediately
                // before it takes the final native admission for its store write.
                if checks.fetch_add(1, Ordering::SeqCst) == 1 {
                    entered.send(()).unwrap();
                    resume.wait();
                }
                true
            }
        })?;
        checks.store(0, Ordering::SeqCst);
        std::thread::scope(|threads| -> Result<()> {
            let writer = threads.spawn(|| registry.append_host(turn, observation));
            reached.recv_timeout(Duration::from_secs(10))?;
            selection
                .gate
                .revoke_selection(&[selection.reference.grant_nonce])?;
            resume.wait();
            let error = writer.join().unwrap().expect_err("revoked write");
            assert!(error.to_string().contains("binding expired"));
            Ok(())
        })?;
        registry.repo.read_snapshot(|snapshot| {
            assert_eq!(snapshot.sequence_head(&scope, turn.session())?, None);
            snapshot.scan_trail(&scope, turn.session(), 0, u64::from(u32::MAX), |_| {
                panic!("revoked observation reached the trail")
            })
        })?;
    }
    Ok(())
}

#[test]
fn host_activity_final_admission_serializes_revocation_through_commit() -> Result<()> {
    use std::{sync::mpsc, time::Duration};
    for located in [false, true] {
        let root = airk_ipc::test_support::PrivateTempDir::new()?;
        let binding = binding(root.path().canonicalize()?);
        let registry = Registry::new(binding.service_instance, root.path())?;
        let selection = RecordingSelection::fixture(binding.service_instance, binding.scope)?;
        let scope = RecordScope::new(binding.index, binding.roots.iter().copied());
        let observation = scope_observation(&binding, located);
        let turn = registry.register(binding, selection.clone(), || true)?;
        let (entered, reached) = mpsc::channel();
        let (resume, held) = mpsc::channel();
        std::thread::scope(|threads| -> Result<()> {
            let writer = threads.spawn(move || {
                registry.append_host_at_capture(turn, observation, |draft, _| {
                    entered.send(()).unwrap();
                    held.recv_timeout(Duration::from_secs(10)).unwrap();
                    draft
                })
            });
            reached.recv_timeout(Duration::from_secs(10))?;
            // The SQLite transaction is open on the writer alone. Prove the
            // native revocation lock is still held without timing a blocked thread.
            let fenced = selection.gate.admission_held_for_test();
            resume.send(())?;
            selection
                .gate
                .revoke_selection(&[selection.reference.grant_nonce])?;
            let persisted = super::super::bind(root.path())?
                .read_snapshot(|snapshot| snapshot.sequence_head(&scope, turn.session()))?;
            assert!(fenced);
            assert_eq!(persisted, Some(1));
            assert!(
                matches!(writer.join().unwrap()?, WriteResult::Accepted(row) if row.sequence == 1)
            );
            Ok(())
        })?;
    }
    Ok(())
}

struct ConcurrentTrail {
    root: airk_ipc::test_support::PrivateTempDir,
    registry: Registry,
    selection: RecordingSelection,
    binding: TurnBinding,
    earlier: TurnHandle,
    writer: TurnHandle,
}

impl ConcurrentTrail {
    fn new(writer_live: impl Fn() -> bool + Send + Sync + 'static) -> Result<Self> {
        let root = airk_ipc::test_support::PrivateTempDir::new()?;
        let binding = binding(root.path().canonicalize()?);
        let registry = Registry::new(binding.service_instance, root.path())?;
        let selection = RecordingSelection::fixture(binding.service_instance, binding.scope)?;
        let earlier = registry.register(binding.clone(), selection.clone(), || true)?;
        let observation = scope_observation(&binding, false);
        ensure!(matches!(
            registry.append_host(earlier, observation)?,
            WriteResult::Accepted(_)
        ));
        let writer = registry.register(
            TurnBinding {
                process_owner: Incarnation::from(id(83)),
                conversation: id(84),
                click: id(85),
                ..binding.clone()
            },
            selection.clone(),
            writer_live,
        )?;
        Ok(Self {
            root,
            registry,
            selection,
            binding,
            earlier,
            writer,
        })
    }

    fn scope(&self) -> RecordScope {
        RecordScope::new(self.binding.index, self.binding.roots.iter().copied())
    }

    fn write(&self) -> Result<()> {
        let observation = scope_observation(&self.binding, false);
        ensure!(
            matches!(self.registry.append_host(self.writer, observation)?, WriteResult::Accepted(row) if row.sequence == 1)
        );
        Ok(())
    }

    fn assert_saved(&self) -> Result<()> {
        let scope = self.scope();
        self.registry.repo.read_snapshot(|snapshot| {
            assert_eq!(
                snapshot.sequence_head(&scope, self.writer.session())?,
                Some(1)
            );
            let mut count = 0;
            snapshot.scan_trail(&scope, self.writer.session(), 0, 1, |row| {
                assert_eq!(row.sequence, 1);
                count += 1;
                Ok(true)
            })?;
            assert_eq!(count, 1);
            Ok(())
        })
    }
}

// Shorter than the SQLite busy timeout. Every synchronization wait is bounded,
// so losing the catalog/SQLite order fails the interleaving promptly.
const CONTENTION_DEADLINE: std::time::Duration = std::time::Duration::from_secs(3);

fn finish_contention(case: impl FnOnce() -> Result<()> + Send + 'static) -> Result<()> {
    let (send, receive) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let _ = send.send(case());
    });
    let result = receive
        .recv_timeout(CONTENTION_DEADLINE * 4)
        .context("recording operation deadlocked")?;
    worker.join().unwrap();
    result
}

#[test]
fn host_activity_append_completes_while_removal_waits_for_catalog_admission() -> Result<()> {
    use std::sync::mpsc;
    finish_contention(|| {
        let fixture = ConcurrentTrail::new(|| true)?;
        let repo = &fixture.registry.repo;
        let selection = &fixture.selection;
        let scope = fixture.scope();
        let plan = repo.preview_trail_removal(&scope, fixture.earlier.session())?;
        let (entered, reached) = mpsc::channel();
        let (resume, released) = mpsc::channel();
        let (written, completed) = mpsc::channel();
        std::thread::scope(|threads| -> Result<()> {
            let removal = threads.spawn(move || {
                repo.apply_trail_removal(&scope, &plan, |remove| {
                    entered.send(())?;
                    released.recv_timeout(CONTENTION_DEADLINE)?;
                    selection.gate.with_issue(selection.ticket, remove)?
                })
            });
            reached.recv_timeout(CONTENTION_DEADLINE)?;
            let fixture = &fixture;
            threads.spawn(move || written.send(fixture.write()));
            let observed = completed.recv_timeout(CONTENTION_DEADLINE);
            // Release the removal even if the append timed out.
            let _ = resume.send(());
            observed??;
            assert_eq!(removal.join().unwrap()?, 1);
            Ok(())
        })?;
        let missing = repo
            .preview_trail_removal(&fixture.scope(), fixture.earlier.session())
            .unwrap_err();
        assert_eq!(
            missing.downcast_ref(),
            Some(&airk_core::workbench_records::trail_management::TrailRemovalRefusal::Missing)
        );
        fixture.assert_saved()
    })
}

#[test]
fn host_activity_append_and_direct_sessions_finish_in_catalog_order() -> Result<()> {
    use crate::workbench_records::reads::{Owner, Scope};
    use std::sync::mpsc;
    finish_contention(|| {
        let (attempt, attempted) = mpsc::channel();
        let writing = Arc::new(AtomicBool::new(false));
        let fixture = ConcurrentTrail::new({
            let writing = writing.clone();
            move || {
                if writing.swap(false, Ordering::AcqRel) {
                    attempt.send(()).unwrap();
                }
                true
            }
        })?;
        let (entered, scanning) = mpsc::channel();
        let (resume, released) = mpsc::channel();
        let (written, completed) = mpsc::channel();
        let owner = Owner::new()?;
        let scope = Scope {
            instance: fixture.binding.service_instance,
            identity: fixture.binding.scope,
            index: fixture.binding.index,
            roots: fixture.binding.roots.clone(),
            current: None,
            list_project: None,
            trail_members: Default::default(),
            exact_mcp_session: false,
        };
        let selection = &fixture.selection;
        let root = fixture.root.path();
        std::thread::scope(|threads| -> Result<()> {
            let scan = threads.spawn(move || {
                owner.catalog_trail_sessions(
                    root,
                    &scope,
                    Default::default(),
                    &selection.gate,
                    selection.ticket,
                    &|| {
                        entered.send(selection.gate.admission_held_for_test())?;
                        released.recv_timeout(CONTENTION_DEADLINE)?;
                        Ok(())
                    },
                )
            });
            let held_during_scan = scanning.recv_timeout(CONTENTION_DEADLINE)?;
            writing.store(true, Ordering::Release);
            let fixture = &fixture;
            threads.spawn(move || written.send(fixture.write()));
            attempted.recv_timeout(CONTENTION_DEADLINE)?;
            resume.send(())?;
            assert!(
                held_during_scan,
                "direct session read must enter SQLite with the catalog held"
            );
            completed.recv_timeout(CONTENTION_DEADLINE)??;
            assert_eq!(
                scan.join().unwrap()?.sessions,
                vec![fixture.earlier.session()]
            );
            Ok(())
        })?;
        fixture.assert_saved()
    })
}
