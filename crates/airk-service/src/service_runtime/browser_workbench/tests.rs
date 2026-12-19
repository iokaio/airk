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
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        recording: None,
    });
    let registration = registry.reserve(project, helper.clone()).unwrap();
    assert!(registry.reserve(project, helper.clone()).is_err());
    assert!(registry.lookup(project).is_none());
    let (service, mut host) = tokio::io::duplex(4 * 1024);
    let generation = helper.generation;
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
            selected.request(WorkbenchOwnerRequest::Capabilities {}).await,
            Ok(WorkbenchOwnerOutcome::Capabilities { clients }) if clients.is_empty()
        ));
        use super::BrowserFeedbackRequest as Feedback;
        let stale = Feedback::RequestReview {
            owner_generation: Incarnation::from_bytes([8; 16]),
            review_id: Incarnation::from_bytes([4; 16]),
        };
        assert_eq!(selected.feedback(stale).await, Err("feedback_review_stale"));
        let form = selected.feedback(Feedback::Form {}).await.unwrap();
        assert_eq!(form["owner_generation"], json!(generation));
        assert_eq!(form["status"], "form");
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
        peer: Arc::new(peer),
        closed: closed.clone(),
    };
    let (requests, _commands) = mpsc::channel(1);
    let helper = Arc::new(Helper {
        generation,
        ready: AtomicBool::new(false),
        closed,
        requests,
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
async fn dropping_browser_scope_revokes_the_selection() -> Result<()> {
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
    assert!(gate.with_live_selection(ticket, &reference, || ()).is_ok());
    drop(relay);
    assert!(gate.with_live_selection(ticket, &reference, || ()).is_err());
    Ok(())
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

#[tokio::test]
async fn retired_browser_turns_refuse_before_service_or_helper_lookup() -> Result<()> {
    use airk_endpoint::admin_contract::local::workbench::decode;

    let project: QueryProjectId = "prj_01010101010101010101010101010101".parse()?;
    let handler = admin_handler(Arc::new(OnceLock::new()));
    let address = json!({
        "owner_generation":Incarnation::from_bytes([2; 16]),
        "conversation_id":Incarnation::from_bytes([3; 16]),
        "click_id":Incarnation::from_bytes([4; 16])
    });
    for operation in ["workbench.turn.read", "workbench.turn.stop"] {
        let request = decode(operation, &serde_json::to_vec(&address)?).unwrap();
        assert_eq!(handler(project, request).await, Err(TURNS_RETIRED));
    }
    assert_eq!(
        handler(project, BrowserWorkbenchCall::Capabilities).await,
        Err("service_draining")
    );
    Ok(())
}
