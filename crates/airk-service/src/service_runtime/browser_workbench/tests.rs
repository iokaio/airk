// SPDX-License-Identifier: Apache-2.0
use super::*;

#[cfg(target_os = "linux")]
#[test]
fn pid_reuse_browser_helper_cannot_reuse_a_dead_registration() -> anyhow::Result<()> {
    use std::process::{Command, Stdio};
    let mut child = Command::new("/bin/cat")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()?;
    let peer = Arc::new(local_ipc::NativePeer::from_child(&mut child)?);
    let checking = local_ipc::NativePeer::from_child(&mut child)?;
    let helper = RecordingHelper {
        project: QueryProjectId::from_identity(Incarnation::from_bytes([1; 16])),
        generation: Incarnation::from_bytes([2; 16]),
        peer,
        closed: CancellationToken::new(),
    };
    assert!(helper.matches(&checking));
    drop(child.stdin.take());
    assert!(child.wait()?.success());
    assert_eq!(checking.pid(), helper.peer.pid());
    assert!(!helper.matches(&checking));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn browser_context_prepare_can_deliver_after_the_ordinary_reply_deadline() -> Result<()> {
    use airk_core::workbench_owner::WorkbenchOwnerReply;
    use std::time::Duration;

    let id = Incarnation::from_bytes([1; 16]);
    let scope = "02".repeat(32);
    let prepare = serde_json::from_value(json!({"prepare_turn":{
        "conversation_id":id, "viewed_revision":id, "adapter_id":"codex", "working_directory":".",
        "history":{"kind":"fresh"}, "turn_kind":"work", "edit_mode":"read_only",
        "captured_scope":{"project_ids":[], "index_ids":[], "identity":scope,
            "member_availability":"report",
            "selection":{"owner":"admin", "scope_identity":scope, "catalog_revision":1}},
        "draft":{"revision":id, "read_scope_id":scope, "destination":"fixture",
            "prompt":"review", "context_enabled":true, "attachment_budget_bytes":null,
            "history":[], "skill":null, "evidence":[]}
    }}))?;
    let (mut output, mut host) = tokio::io::duplex(4096);
    let (replies, mut incoming) = mpsc::channel(1);
    let wait = tokio::spawn(async move { relay(&mut output, &mut incoming, prepare, None).await });
    let frame: WorkbenchOwnerRequestFrame = read_helper_frame(&mut host, HELPER_REQUEST_BYTES)
        .await?
        .context("expected context Prepare")?;
    tokio::time::advance(Duration::from_secs(13)).await;
    tokio::task::yield_now().await;
    assert!(!wait.is_finished());
    replies
        .send(WorkbenchOwnerOutputFrame::Reply(WorkbenchOwnerReply {
            id: frame.id,
            outcome: WorkbenchOwnerOutcome::Refused {
                code: "fixture".into(),
                retryable: false,
            },
        }))
        .await?;
    assert!(
        matches!(wait.await??, WorkbenchOwnerOutcome::Refused { code, .. } if code == "fixture")
    );
    Ok(())
}

#[tokio::test]
async fn retained_helper_connection_is_project_pinned_and_eof_revokes_it() -> Result<()> {
    let project: QueryProjectId = "prj_01010101010101010101010101010101".parse()?;
    let foreign: QueryProjectId = "prj_02020202020202020202020202020202".parse()?;
    let registry = Registry::default();
    let (requests, jobs) = mpsc::channel(2);
    let helper = Arc::new(Helper {
        generation: Incarnation::from_bytes([7; 16]),
        ready: AtomicBool::new(false),
        closed: registry.closed.child_token(),
        requests,
        conversations: Default::default(),
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        recording: None,
    });
    let registration = registry.reserve(project, helper.clone()).unwrap();
    assert!(registry.reserve(project, helper.clone()).is_err());
    assert!(registry.lookup(project).is_none());
    let (service, mut host) = tokio::io::duplex(4 * 1024);
    let generation = helper.generation;
    let conversation = Incarnation::from_bytes([3; 16]);
    let click = Incarnation::from_bytes([4; 16]);
    let permission = Incarnation::from_bytes([5; 16]);
    helper
        .conversations
        .lock()
        .await
        .spent
        .insert((conversation, click));
    let decision = |generation, conversation_id, choice: &str| BrowserPermissionDecision {
        owner_generation: generation,
        conversation_id,
        click_id: click,
        permission_id: permission,
        choice_id: choice.into(),
    };
    let fake = async {
        let hello: WorkbenchOwnerRequestFrame = read_helper_frame(&mut host, HELPER_REQUEST_BYTES)
            .await?
            .unwrap();
        assert!(matches!(
            serde_json::from_str(hello.request.get())?,
            WorkbenchOwnerRequest::Hello {
                protocol: 1,
                owner_kind: WorkbenchOwnerKind::BrowserPage
            }
        ));
        local_ipc::write_message(
            &mut host,
            &json!({
                "id":hello.id,
                "outcome":{"status":"hello","protocol":1,"owner_id":generation,"lease_ms":0}
            }),
            HELPER_FRAME_DEADLINE,
        )
        .await?;
        let read: WorkbenchOwnerRequestFrame = read_helper_frame(&mut host, HELPER_REQUEST_BYTES)
            .await?
            .unwrap();
        assert!(matches!(
            serde_json::from_str(read.request.get())?,
            WorkbenchOwnerRequest::Capabilities {}
        ));
        local_ipc::write_message(
            &mut host,
            &json!({"id":read.id,"outcome":{"status":"capabilities","clients":[]}}),
            HELPER_FRAME_DEADLINE,
        )
        .await?;
        let frame: WorkbenchOwnerRequestFrame = read_helper_frame(&mut host, HELPER_REQUEST_BYTES)
            .await?
            .context("feedback form frame")?;
        assert_eq!(
            serde_json::from_str::<Value>(frame.request.get())?,
            json!({"feedback_form":{}})
        );
        local_ipc::write_message(&mut host, &json!({"id":frame.id,"outcome":{"status":"feedback_form","form":{
            "destination":"github.com/iokaio/airk-feedback","notice":"Public","kinds":[],"title_limit":120,"field_limit":4096,"body_limit":16384
        }}}), HELPER_FRAME_DEADLINE).await?;
        for (offered_choice, outcome) in [
            (
                "forged",
                json!({"status":"refused","code":"workbench_permission_choice_refused","retryable":false}),
            ),
            (
                "deny",
                json!({"status":"permission_relayed","permission_id":permission}),
            ),
            (
                "deny",
                json!({"status":"refused","code":"workbench_permission_stale","retryable":false}),
            ),
        ] {
            let frame: WorkbenchOwnerRequestFrame =
                read_helper_frame(&mut host, HELPER_REQUEST_BYTES)
                    .await?
                    .context("expected permission decision")?;
            let request = serde_json::from_str(frame.request.get())?;
            assert!(matches!(
                request,
                WorkbenchOwnerRequest::DecidePermission {
                    conversation_id, click_id, permission_id, choice_id,
                } if conversation_id == conversation && click_id == click
                    && permission_id == permission && choice_id == offered_choice
            ));
            local_ipc::write_message(
                &mut host,
                &json!({"id":frame.id,"outcome":outcome}),
                HELPER_FRAME_DEADLINE,
            )
            .await?;
        }
        drop(host);
        Ok::<_, anyhow::Error>(())
    };
    let page = async {
        let selected = loop {
            if let Some(selected) = registry.lookup(project) {
                break selected;
            }
            tokio::task::yield_now().await;
        };
        assert!(registry.lookup(foreign).is_none());
        assert!(matches!(
            selected.request(WorkbenchOwnerRequest::Capabilities {}, None).await,
            Ok(WorkbenchOwnerOutcome::Capabilities { clients }) if clients.is_empty()
        ));
        use super::BrowserFeedbackRequest as Feedback;
        let stale = Feedback::RequestReview {
            owner_generation: Incarnation::from_bytes([8; 16]),
            review_id: click,
        };
        assert_eq!(selected.feedback(stale).await, Err("feedback_review_stale"));
        let form = selected.feedback(Feedback::Form {}).await.unwrap();
        assert_eq!(form["owner_generation"], json!(generation));
        assert_eq!(form["status"], "form");
        assert_eq!(
            selected
                .decide_permission(decision(
                    Incarnation::from_bytes([8; 16]),
                    conversation,
                    "deny"
                ))
                .await,
            Err(PERMISSION_STALE)
        );
        assert_eq!(
            selected
                .decide_permission(decision(
                    generation,
                    Incarnation::from_bytes([9; 16]),
                    "deny"
                ))
                .await,
            Err(PERMISSION_STALE)
        );
        assert_eq!(
            selected
                .decide_permission(decision(generation, conversation, "forged"))
                .await,
            Err(PERMISSION_CHOICE_REFUSED)
        );
        assert_eq!(
            selected
                .decide_permission(decision(generation, conversation, "deny"))
                .await
                .expect("exact pending permission must relay"),
            json!({"status":"permission_relayed","permission_id":permission})
        );
        assert_eq!(
            selected
                .decide_permission(decision(generation, conversation, "deny"))
                .await,
            Err(PERMISSION_STALE)
        );
        Ok::<_, anyhow::Error>(())
    };
    let (relay, host, page) = tokio::time::timeout(HELPER_FRAME_DEADLINE, async {
        tokio::join!(drive(service, &helper, jobs), fake, page)
    })
    .await?;
    relay?;
    host?;
    page?;
    drop(registration);
    assert!(helper.closed.is_cancelled());
    assert_eq!(
        helper
            .decide_permission(decision(generation, conversation, "deny"))
            .await,
        Err(PERMISSION_STALE)
    );
    assert!(registry.lookup(project).is_none());
    Ok(())
}

#[cfg(windows)]
#[tokio::test]
async fn browser_recording_open_requires_the_registered_live_helper_generation() -> Result<()> {
    let registry = Registry::default();
    let project: QueryProjectId = "prj_01010101010101010101010101010101".parse()?;
    let foreign: QueryProjectId = "prj_02020202020202020202020202020202".parse()?;
    let generation = new_instance_id()?;
    let address = format!(r"\\.\pipe\airk-1.4-wb-recording-helper-{generation}");
    let mut listener = local_ipc::Listener::bind(&address)?;
    let (_control, (_service, peer)) =
        tokio::try_join!(local_ipc::connect(&address), listener.accept_attested())?;
    let (_recording, (_service_recording, recording_peer)) =
        tokio::try_join!(local_ipc::connect(&address), listener.accept_attested())?;
    let closed = registry.closed.child_token();
    let recording = RecordingHelper {
        project,
        generation,
        peer: Arc::new(peer),
        closed: closed.clone(),
    };
    let (requests, _commands) = mpsc::channel(1);
    let helper = Arc::new(Helper {
        generation,
        ready: AtomicBool::new(false),
        closed,
        requests,
        conversations: Default::default(),
        recording: Some(recording),
    });
    let registration = registry.reserve(project, helper.clone()).unwrap();
    assert!(registry.reserve(foreign, helper).is_err());
    assert!(
        registry
            .recording_helper(new_instance_id()?, &recording_peer)
            .is_none()
    );
    let held = registry
        .recording_helper(generation, &recording_peer)
        .expect("second pipe from the retained process");
    assert_eq!(held.project, project);
    assert!(held.live());
    drop(registration);
    assert!(
        !held.live(),
        "a retained proof loses authority when the registration ends"
    );
    assert!(
        registry
            .recording_helper(generation, &recording_peer)
            .is_none()
    );
    Ok(())
}

#[cfg(windows)]
#[tokio::test]
async fn browser_recording_retains_the_selection_and_observes_its_revocation() -> Result<()> {
    use airk_core::{
        combined_reads::MemberAvailability, identity::Sha256Digest, index_catalog::CatalogRevision,
        scoped_reads::ScopeSelectionObservation,
    };

    let instance = new_instance_id()?;
    let namespace = new_instance_id()?;
    let revision = CatalogRevision::INITIAL;
    let gate = NativeCatalogAdmission::new(instance, namespace, revision, 1)?;
    let ticket = gate.begin_issue(namespace, revision)?;
    let reference = SelectionScopeRef {
        owner: SelectionOwnerKind::Admin,
        scope_identity: Sha256Digest::from_bytes([4; 32]),
        catalog_revision: revision,
        service_instance: instance,
        grant_nonce: new_instance_id()?,
    };
    gate.register_selection(&reference)?;
    let relay = Arc::new(Scope {
        selection_control: None,
        runtime: tokio::runtime::Handle::current(),
        gate: gate.clone(),
        ticket,
        reference,
        resolved: ResolvedSelection {
            project_ids: Vec::new(),
            members: Vec::new(),
            selection: ScopeSelectionObservation {
                owner: reference.owner,
                scope_identity: reference.scope_identity,
                catalog_revision: revision,
            },
            member_availability: MemberAvailability::Report,
        },
    });
    let turn = Arc::clone(&relay);
    drop(relay);
    assert!(turn.recording_live());
    gate.revoke_selection(&[reference.grant_nonce])?;
    assert!(!turn.recording_live());
    Ok(())
}

#[test]
fn browser_required_publication_distinguishes_confirmed_absence_from_an_unverified_read() {
    let index = format!("idx_{}", "11".repeat(16));
    let selection = json!({"project_ids":[format!("prj_{}", "22".repeat(16))],"index_ids":[index],
        "selection":{"owner":"admin","scope_identity":"33".repeat(32),"catalog_revision":1},
        "member_availability":"require","identity":"44".repeat(32)});
    let scope = serde_json::from_value(selection.clone()).unwrap();
    let mut result = json!({"isError":true, "structuredContent":{"partial":true, "selection":selection,
        "members":[{"index_id":index,"outcome":"failed","is_error":true}],
        "publication_vector":{"authority":"55".repeat(32),"observed_from_unix_ms":1,"observed_to_unix_ms":2,
            "members":[{"index_id":index,"state":"unpublished"}]},
        "error":{"code":"member_unavailable","failed_members":[index]}}});
    let absent = observed_binding(&result, &scope).unwrap();
    assert!(absent.snapshot_warnings(&absent).unwrap().is_empty());
    result["structuredContent"]["publication_vector"]["members"][0]["state"] = json!("unobserved");
    let unobserved = observed_binding(&result, &scope).unwrap();
    assert_eq!(
        absent.snapshot_warnings(&unobserved).unwrap()[0].status,
        airk_core::workbench_records::SnapshotStatus::CouldNotVerify
    );
}

#[test]
fn browser_profile_skill_projection_preserves_native_failure_fields() {
    use airk_core::workbench_skills::SkillFailure;
    for (code, uncertain, locations) in [
        ("workbench_skill_revision_changed", false, vec![]),
        ("workbench_skill_unmanaged", false, vec![]),
        ("workbench_skill_unsafe_target", false, vec![]),
        (
            "workbench_skill_publication_unconfirmed",
            true,
            vec![
                "fixture/SKILL.md",
                "fixture/.airk-stage-one",
                "fixture/receipts",
            ],
        ),
    ] {
        let expected = serde_json::json!({"code":code,"detail":"Preserve the native observation","uncertain":uncertain,"recovery_locations":locations});
        let result = project_skill_result(WorkbenchOwnerOutcome::SkillRefused {
            skill_error: serde_json::from_value::<SkillFailure>(expected.clone()).unwrap(),
        })
        .unwrap();
        assert_eq!(result, serde_json::json!({"skill_error":expected}));
    }
}
