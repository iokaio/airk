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
    let event = hook(&std::env::temp_dir());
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
    let temp = tempfile::tempdir()?;
    let control = temp.path().join("control");
    airk_ipc::endpoint::prepare_root(&control)?;
    let repo = super::super::bind(&control)?;
    let selected = binding(temp.path().canonicalize()?);
    let registry = Registry::new(selected.service_instance, &control)?;
    let live = Arc::new(AtomicBool::new(true));
    let lease = live.clone();
    let turn = registry.register(selected.clone(), move || lease.load(Ordering::Acquire))?;
    let repeated = registry.register(selected.clone(), || true)?;
    assert_eq!(turn.session(), repeated.session());
    let mut conflicting = selected.clone();
    conflicting.scope = Sha256Digest::from_bytes([9; 32]);
    assert!(registry.register(conflicting, || true).is_err());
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
            .register(selected, || true)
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
    let temp = tempfile::tempdir()?;
    let control = temp.path().join("control");
    airk_ipc::endpoint::prepare_root(&control)?;
    let repo = super::super::bind(&control)?;
    let selected = binding(temp.path().canonicalize()?);
    let registry = Registry::new(selected.service_instance, &control)?;
    let turn = registry.register(selected.clone(), || true)?;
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
    let root = tempfile::tempdir()?;
    let binding = binding(root.path().canonicalize()?);
    let registry = Registry::new(binding.service_instance, root.path())?;
    let live = Arc::new(AtomicBool::new(true));
    let grant = live.clone();
    let turn = registry.register(binding.clone(), move || grant.load(Ordering::SeqCst))?;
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
    let off = registry.register(
        TurnBinding {
            write_folder_outside_project: true,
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
