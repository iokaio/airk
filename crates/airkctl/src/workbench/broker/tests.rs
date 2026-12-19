// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::contract::workbench_admission::{EditMode, History, TurnKind};
use crate::contract::workbench_owner::WorkbenchSendTurn;
use airk_core::{
    combined_reads::MemberAvailability,
    index_catalog::{CatalogRevision, IndexId, QueryProjectId},
    scoped_reads::{ScopeSelectionObservation, SelectionOwnerKind},
    service::WindowScopeSelection,
    workbench_packet::{TurnDraft, freeze_turn},
};
use std::sync::{Arc, Mutex};

fn id(byte: u8) -> Incarnation {
    Incarnation::from_bytes([byte; 16])
}

fn scope() -> (GrantedScope, SelectedScopeObservation) {
    let revision = CatalogRevision::try_from(7).unwrap();
    let grant = GrantedScope {
        selection: WindowScopeSelection {
            namespace: id(1),
            expected_catalog_revision: revision,
            index_ids: vec![IndexId::from_identity(id(2))],
            project_ids: vec![QueryProjectId::from_identity(id(3))],
        },
        identity: Sha256Digest::from_bytes([4; 32]),
    };
    let observation = SelectedScopeObservation {
        index_ids: grant.selection.index_ids.clone(),
        project_ids: grant.selection.project_ids.clone(),
        selection: ScopeSelectionObservation {
            owner: SelectionOwnerKind::Window,
            scope_identity: grant.identity,
            catalog_revision: revision,
        },
        member_availability: MemberAvailability::Report,
        identity: Sha256Digest::from_bytes([5; 32]),
    };
    (grant, observation)
}

#[test]
fn window_publication_observation_distinguishes_transient_errors_and_confirmed_absence() {
    let (grant, mut scope) = scope();
    scope.member_availability = MemberAvailability::Require;
    let index = scope.index_ids[0];
    let absence = serde_json::json!({"isError":true,"structuredContent":{
        "selection":scope,"partial":true,"error":{"code":"member_unavailable","failed_members":[index]},
        "members":[{"index_id":index,"outcome":"failed","is_error":true}],
        "publication_vector":{"authority":scope.identity,"observed_from_unix_ms":1,"observed_to_unix_ms":2,
            "members":[{"index_id":index,"state":"unpublished"}]}}});
    let mut uncertain = absence.clone();
    uncertain["structuredContent"]["publication_vector"]["members"][0]["state"] =
        serde_json::json!("unobserved");
    let lease = WindowLease::from_bytes([12; 32]);
    for (reply, expected) in [
        (
            ControlResponse::ToolCallFailed {
                message: "deadline".into(),
            },
            Err(PUBLICATION_UNVERIFIED),
        ),
        (
            ControlResponse::Failure {
                code: "registry_busy".into(),
            },
            Err(PUBLICATION_UNVERIFIED),
        ),
        (
            ControlResponse::ToolResult { result: uncertain },
            Ok(airk_core::combined_reads::PublicationObservation::Unobserved),
        ),
        (
            ControlResponse::Failure {
                code: "scope_refused".into(),
            },
            Err(WORKBENCH_SCOPE_CHANGED),
        ),
        (
            ControlResponse::ToolResult { result: absence },
            Ok(airk_core::combined_reads::PublicationObservation::Unpublished),
        ),
    ] {
        let reply = serde_json::to_value(reply).unwrap();
        let request = |_, _| Ok(serde_json::from_value(reply.clone()).unwrap());
        let authority = WindowAuthority {
            instance: id(8),
            window_id: id(9),
            lease: &lease,
            epoch: 1,
            generation: 1,
            scope: Some(&grant),
            root: None,
            request: Some(&request),
        };
        for deadline in [None, Some(Instant::now() + Duration::from_secs(1))] {
            let actual = authority
                .publications_until(&scope, deadline)
                .map(|binding| binding.publication_vector.members[0].state);
            assert_eq!(actual, expected);
        }
    }
}

fn frozen(grant: &GrantedScope) -> Box<TurnRequest> {
    let draft = TurnDraft {
        revision: id(6),
        read_scope_id: grant.identity,
        destination: "fixture".into(),
        prompt: "approved text".into(),
        history: Vec::new(),
        skill: None,
        context_enabled: false,
        attachment_budget_bytes: None,
        evidence: Vec::new(),
    };
    let TurnOutcome::Ready { request, .. } = freeze_turn(&draft, draft.revision, id(7)).outcome
    else {
        panic!("fixture must freeze");
    };
    request
}

#[test]
fn prepared_is_staged_then_authorized_with_the_native_window_before_send() {
    check_recording_attempt(
        WorkbenchOwnerKind::VscodePanel,
        None,
        PostClaimRead::Current,
    );
    check_recording_attempt(
        WorkbenchOwnerKind::TerminalConsole,
        None,
        PostClaimRead::Current,
    );
}

#[test]
fn recording_scope_refusal_is_typed_and_does_not_cancel_or_replay_send() {
    check_recording_attempt(
        WorkbenchOwnerKind::VscodePanel,
        Some(wire::Code::RecordingScopeStale),
        PostClaimRead::Current,
    );
    check_recording_attempt(
        WorkbenchOwnerKind::TerminalConsole,
        Some(wire::Code::RecordingScopeStale),
        PostClaimRead::Current,
    );
}

#[cfg(all(debug_assertions, feature = "test-support"))]
#[test]
fn unverified_editor_fixture_refuses_recording_before_discovery() {
    let (grant, _) = scope();
    let lease = WindowLease::from_bytes([12; 32]);
    let authority = WindowAuthority {
        instance: id(8),
        window_id: id(9),
        lease: &lease,
        epoch: 1,
        generation: 2,
        scope: Some(&grant),
        root: None,
        request: None,
    };
    let coordinates =
        prepared_authorization((id(1), id(2)), Packet::from(frozen(&grant).as_ref())).unwrap();
    let mut broker = Broker {
        fixture_host: true,
        ..Broker::default()
    };
    assert_eq!(
        broker.authorize(&authority, id(3), coordinates, Instant::now() + DEADLINE),
        Err(wire::Code::RecordingPeerUnverified)
    );
}

#[test]
fn a_failed_observation_after_claim_admits_the_frozen_packet_with_a_warning() {
    check_recording_attempt(WorkbenchOwnerKind::VscodePanel, None, PostClaimRead::Failed);
}

#[test]
fn late_publication_reply_uses_unobserved_warnings_and_relays_before_the_claim_expires() {
    check_recording_attempt(
        WorkbenchOwnerKind::TerminalConsole,
        None,
        PostClaimRead::Late,
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PostClaimRead {
    Current,
    Failed,
    Late,
}

fn check_recording_attempt(
    owner: WorkbenchOwnerKind,
    expected_refusal: Option<wire::Code>,
    read: PostClaimRead,
) {
    let (grant, scope) = scope();
    let packet = frozen(&grant);
    let coords = Packet::from(packet.as_ref());
    let lease = WindowLease::from_bytes([12; 32]);
    let result = serde_json::json!({"structuredContent":{
        "selection":scope,"partial":false,"error":null,
        "publication_vector":{
            "authority":scope.identity,"observed_from_unix_ms":10,"observed_to_unix_ms":20,
            "members":[{"index_id":scope.index_ids[0],"state":"unpublished"}]
        }
    }});
    let observation = std::cell::Cell::new(0);
    let started = Instant::now();
    let clock = std::cell::Cell::new(started);
    let request = |method, cutoff: Option<Instant>| {
        assert!(
            matches!(method, ControlMethod::ToolsCall { tool, .. } if tool == "airk_list_files")
        );
        let count = observation.get() + 1;
        observation.set(count);
        if count == 1 {
            assert!(cutoff.is_none());
        } else if read == PostClaimRead::Late {
            let cutoff = cutoff.expect("Send has a bounded observation");
            assert_eq!(cutoff.duration_since(started), Duration::from_secs(4));
            // The service finished, but the reply arrived after the advisory cutoff.
            clock.set(cutoff + Duration::from_millis(1));
        }
        if read == PostClaimRead::Failed && count == 2 {
            return Ok(ControlResponse::ToolCallFailed {
                message: "fixture read deadline".into(),
            });
        }
        Ok(ControlResponse::ToolResult {
            result: result.clone(),
        })
    };
    let authority = WindowAuthority {
        instance: id(8),
        window_id: id(9),
        lease: &lease,
        epoch: 1,
        generation: 2,
        scope: Some(&grant),
        root: None,
        request: Some(&request),
    };
    let order = Arc::new(Mutex::new(Vec::new()));
    let mut broker = Broker {
        epoch: Some(1),
        generation: 2,
        owner: Some(id(10)),
        ..Broker::default()
    };
    broker.prepared.insert(
        id(11),
        Preview {
            packet: coords,
            binding: WorkbenchPublicationBinding::from_snapshot_read(&result).unwrap(),
        },
    );
    broker.fixture = Some(Fixture {
        exchange: Box::new({
            let order = order.clone();
            let serialized_packet = serde_json::to_string(&packet).unwrap();
            move |request| match request {
                Request::WorkbenchAdmissionClaim(control) => {
                    assert!(
                        matches!(*control, WorkbenchAdmissionControl::Prepared { packet_id, .. } if packet_id == coords.id)
                    );
                    order.lock().unwrap().push("stage");
                    Ok(Outcome::WorkbenchAdmissionHeld {})
                }
                Request::Send(send) => {
                    assert_eq!(send.click_id, id(13));
                    assert_eq!(send.packet.get(), serialized_packet);
                    order.lock().unwrap().push("send");
                    if read == PostClaimRead::Current {
                        return Ok(refused("fixture_vendor_unavailable"));
                    }
                    let turn = serde_json::from_value(serde_json::json!({
                        "receipt":{"owner_id":id(10),"conversation_id":id(11),"click_id":id(13),
                            "packet_id":coords.id,"packet_sha256":coords.sha256,"read_scope_id":coords.scope,
                            "adapter_id":"claude","adapter_version":"fixture","executable":"fixture",
                            "process_owner_id":id(14),"allow_subagents":false,"child_limit":0,
                            "destination":"fixture","effective_edit_mode":"read_only","intended_write_folder":null,
                            "history":{"kind":"fresh"},"turn_kind":"read_only"},
                        "phase":"admitted","vendor_session_id":null,"vendor_turn_id":null,
                        "terminal_kind":null,"uncertain_reason":null,"stop_status":"not_started"
                    })).unwrap();
                    Ok(Outcome::Turn { turn })
                }
                _ => panic!("unexpected host request"),
            }
        }),
        authorize: Box::new({
            let order = order.clone();
            move |authority, owner, payload| {
                assert_eq!(authority.instance, id(8));
                assert_eq!(authority.window_id, id(9));
                assert_eq!(
                    authority.lease.as_str(),
                    WindowLease::from_bytes([12; 32]).as_str()
                );
                assert_eq!(owner, id(10));
                assert!(matches!(payload, Authorization::Prepared {
                    conversation_id, click_id, packet_id, packet_sha256, read_scope_id
                } if Incarnation::from(conversation_id) == id(11) && Incarnation::from(click_id) == id(13)
                    && packet_id == coords.id && packet_sha256 == coords.sha256 && read_scope_id == coords.scope));
                order.lock().unwrap().push("authorize");
                expected_refusal.map_or(Ok(()), Err)
            }
        }),
    });

    let prepared = || {
        Request::WorkbenchAdmissionClaim(Box::new(WorkbenchAdmissionControl::Prepared {
            conversation_id: id(11),
            click_id: id(13),
            packet_id: coords.id,
            current_scope: Box::new(scope.clone()),
            preview_binding: None,
            current_binding: None,
            send_anyway: false,
        }))
    };
    let retired = broker.request(&authority, owner, prepared(), || true);
    assert!(
        matches!(retired, Outcome::Refused { code, retryable: false } if code == "workbench_agent_turns_retired")
    );
    assert!(
        order.lock().unwrap().is_empty(),
        "retired admission reached an owner or recording authorization"
    );
    assert!(matches!(
        broker
            .process(&authority, owner, prepared(), &|| true, &|| clock.get())
            .unwrap(),
        Outcome::WorkbenchAdmissionHeld {}
    ));
    assert_eq!(broker.take_recording_refusal(), expected_refusal);
    assert_eq!(broker.take_recording_refusal(), None);
    let send = || {
        Request::Send(Box::new(WorkbenchSendTurn {
            conversation_id: id(11),
            click_id: id(13),
            packet: serde_json::value::to_raw_value(&packet).unwrap(),
            adapter_id: "claude".into(),
            history: History::Fresh,
            turn_kind: TurnKind::ReadOnly,
            edit_mode: EditMode::ReadOnly,
            allow_subagents: false,
        }))
    };
    let sent = broker
        .process(&authority, owner, send(), &|| true, &|| clock.get())
        .unwrap_or_else(refused);
    assert!(clock.get() < started + Duration::from_secs(5));
    if read != PostClaimRead::Current {
        let Outcome::Turn { turn } = sent else {
            panic!("expected dispatch of the frozen packet")
        };
        assert_eq!(
            serde_json::to_value(turn.snapshot_warnings).unwrap(),
            serde_json::json!([{"index_id":scope.index_ids[0],"status":"could_not_verify"}])
        );
    } else {
        assert!(
            matches!(sent, Outcome::Refused { code, .. } if code == "fixture_vendor_unavailable")
        );
    }
    assert!(
        matches!(broker.request(&authority, owner, send(), || true), Outcome::Refused { code, retryable: false } if code == "workbench_agent_turns_retired")
    );
    assert!(
        matches!(broker.request(&authority, owner, prepared(), || true), Outcome::Refused { code, retryable: false } if code == "workbench_agent_turns_retired")
    );
    assert_eq!(*order.lock().unwrap(), ["stage", "authorize", "send"]);
}

#[test]
fn window_observation_must_match_digest_revision_and_member_sets() {
    let (grant, legit) = scope();
    assert!(grant.matches(&legit));
    let mut other = legit.clone();
    other.selection.scope_identity = Sha256Digest::from_bytes([9; 32]);
    assert!(!grant.matches(&other));
    let mut other = legit.clone();
    other.selection.catalog_revision = CatalogRevision::try_from(8).unwrap();
    assert!(!grant.matches(&other));
    let mut other = legit.clone();
    other.project_ids = Vec::new();
    assert!(!grant.matches(&other));
    let mut other = legit;
    other.selection.owner = SelectionOwnerKind::Admin;
    assert!(!grant.matches(&other));
}

#[test]
fn delayed_prepare_is_busy_and_a_disconnected_owner_is_lost() {
    use airk_core::workbench_owner::WorkbenchPrepareTurn;
    let (grant, captured_scope) = scope();
    let prepare = Request::PrepareTurn(Box::new(WorkbenchPrepareTurn {
        conversation_id: id(11),
        viewed_revision: id(4),
        captured_scope,
        preview_binding: None,
        adapter_id: "codex".into(),
        working_directory: ".".into(),
        history: History::Fresh,
        turn_kind: TurnKind::Work,
        edit_mode: EditMode::ReadOnly,
        permission_revision: None,
        draft: TurnDraft {
            revision: id(4),
            read_scope_id: grant.identity,
            destination: "fixture".into(),
            prompt: "review".into(),
            context_enabled: false,
            attachment_budget_bytes: None,
            history: Vec::new(),
            skill: None,
            evidence: Vec::new(),
        },
    }));
    let (input, requests) = mpsc::sync_channel(2);
    let output = Arc::new(Mutex::new(Replies {
        input: Some(input),
        ..Default::default()
    }));
    let mut broker = Broker {
        host: Some(Host {
            child: None,
            output: output.clone(),
        }),
        owner: Some(id(7)),
        ..Default::default()
    };
    assert!(matches!(broker.relay(prepare, Instant::now()), Err(BUSY)));
    assert!(matches!(
        refused(BUSY),
        Outcome::Refused {
            retryable: true,
            ..
        }
    ));
    assert_eq!(broker.owner, Some(id(7)));
    let late = requests.try_recv().expect("Prepare reached the same relay");
    // An undelivered request is a capacity refusal, never a reply timeout or disconnect.
    let host = broker.host.as_ref().unwrap();
    let first = host.write(Request::RenewOwner {}, None).unwrap();
    let second = host.write(Request::RenewOwner {}, None).unwrap();
    assert!(matches!(
        host.write(Request::RenewOwner {}, None),
        Err(CAPACITY)
    ));
    for receiver in [first, second] {
        let frame = requests.try_recv().unwrap();
        output
            .lock()
            .unwrap()
            .pending
            .remove(&frame.id)
            .unwrap()
            .send(Ok(Outcome::OwnerRenewed { lease_ms: 30_000 }))
            .unwrap();
        assert!(matches!(
            receiver.try_recv(),
            Ok(Ok(Outcome::OwnerRenewed { .. }))
        ));
    }
    let route = output
        .lock()
        .unwrap()
        .pending
        .remove(&late.id)
        .expect("late reply retains its own route");
    assert!(route.send(Ok(refused("fixture_late_reply"))).is_err());
    let peer = std::thread::spawn(move || {
        let renew = requests.recv().unwrap();
        output
            .lock()
            .unwrap()
            .pending
            .remove(&renew.id)
            .unwrap()
            .send(Ok(Outcome::OwnerRenewed { lease_ms: 30_000 }))
            .unwrap();
    });
    assert!(matches!(
        broker.relay(Request::RenewOwner {}, Instant::now() + DEADLINE),
        Ok(Outcome::OwnerRenewed { .. })
    ));
    peer.join().unwrap();
    assert!(matches!(
        broker.relay(Request::RenewOwner {}, Instant::now() + DEADLINE),
        Err(LOST)
    ));
    assert!(broker.host.is_none() && broker.owner.is_none());
}

#[test]
fn broken_owner_input_wakes_the_first_exchange_while_output_is_open() {
    let (input, writer) = io::pipe().unwrap();
    drop(input);
    let (reader, _open_output) = io::pipe().unwrap();
    let mut host = Host::attach(None, writer, reader).unwrap();
    let (finished, first) = mpsc::channel();
    let task = std::thread::spawn(move || {
        let outcome = host.exchange(
            Request::RenewOwner {},
            Instant::now() + Duration::from_secs(30),
        );
        finished.send(matches!(outcome, Err(LOST))).unwrap();
        assert!(matches!(
            host.write(Request::RenewOwner {}, None),
            Err(LOST)
        ));
    });
    assert!(
        first
            .recv_timeout(DEADLINE)
            .expect("writer must wake the pending exchange")
    );
    task.join().unwrap();
}

#[test]
fn invalid_owner_frames_and_unknown_reply_ids_are_sticky_protocol_refusals() {
    use std::io::Write;
    for invalid_bytes in [
        Some(vec![0, 0, 0, 1, b'?']),
        Some(
            ((MAX_RESPONSE_FRAME_BYTES + 1) as u32)
                .to_be_bytes()
                .to_vec(),
        ),
        None,
    ] {
        let (mut requests, writer) = io::pipe().unwrap();
        let (reader, mut replies) = io::pipe().unwrap();
        let mut host = Host::attach(None, writer, reader).unwrap();
        let peer = std::thread::spawn(move || {
            let req: WorkbenchOwnerRequestFrame =
                read_frame_limited(&mut requests, MAX_REQUEST_FRAME_BYTES)
                    .unwrap()
                    .unwrap();
            if let Some(bytes) = invalid_bytes {
                replies.write_all(&bytes).unwrap();
            } else {
                let mut different = *req.id.as_bytes();
                different[0] ^= 1;
                write_frame_limited(
                    &mut replies,
                    &airk_core::workbench_owner::WorkbenchOwnerReply {
                        id: Incarnation::from_bytes(different),
                        outcome: Outcome::OwnerRenewed { lease_ms: 30_000 },
                    },
                    MAX_RESPONSE_FRAME_BYTES,
                )
                .unwrap();
            }
            // The invalid stream closes the writer without accepting another request.
            assert!(
                read_frame_limited::<_, WorkbenchOwnerRequestFrame>(
                    &mut requests,
                    MAX_REQUEST_FRAME_BYTES
                )
                .unwrap()
                .is_none()
            );
        });
        assert!(matches!(
            host.exchange(Request::RenewOwner {}, Instant::now() + DEADLINE),
            Err(PROTOCOL)
        ));
        assert!(matches!(
            host.write(Request::RenewOwner {}, None),
            Err(PROTOCOL)
        ));
        assert!(matches!(
            refused(PROTOCOL),
            Outcome::Refused {
                retryable: false,
                ..
            }
        ));
        peer.join().unwrap();
    }
}

#[tokio::test]
async fn bound_owner_stdio_keeps_its_window_and_renewal_channel_available_while_a_call_is_held()
-> anyhow::Result<()> {
    use crate::workbench::window::LeaseRenewal;
    use airk_core::service::ControlRequest;
    use airk_ipc::endpoint::{Listener, endpoint, prepare_root, read_message, write_message};
    use std::io::Write;
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("window");
    prepare_root(&root)?;
    let mut service = Listener::bind(&endpoint(&root, "control")?)?;
    let lease = WindowLease::from_bytes([3; 32]);
    let timer = LeaseRenewal::window(&root, id(1), id(2), &lease, 30_000).unwrap();
    let (mut requests, input) = io::pipe()?;
    let (output, mut replies) = io::pipe()?;
    let mut host = Host::attach(None, input, output)?;
    let renewals = OwnerRenewals::default();
    renewals.install(12, 37, &host);
    let wait = Duration::from_secs(10);
    let (seen, waiting) = tokio::sync::oneshot::channel();
    let (release, done) = mpsc::sync_channel(1);
    let peer = tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        let held: WorkbenchOwnerRequestFrame =
            read_frame_limited(&mut requests, MAX_REQUEST_FRAME_BYTES)?.unwrap();
        assert!(matches!(
            serde_json::from_str::<Request>(held.request.get())?,
            Request::Capabilities {}
        ));
        seen.send(()).unwrap();
        let renew: WorkbenchOwnerRequestFrame =
            read_frame_limited(&mut requests, MAX_REQUEST_FRAME_BYTES)?.unwrap();
        assert!(matches!(
            serde_json::from_str::<Request>(renew.request.get())?,
            Request::RenewOwner {}
        ));
        let outcome = serde_json::json!({"id":renew.id,"outcome":{"status":"owner_renewed","lease_ms":30000}});
        write_frame_limited(&mut replies, &outcome, MAX_RESPONSE_FRAME_BYTES)?;
        replies.flush()?;
        done.recv_timeout(wait)?;
        let result = serde_json::json!({"id":held.id,"outcome":{"status":"refused","code":"fixture_reply","retryable":false}});
        write_frame_limited(&mut replies, &result, MAX_RESPONSE_FRAME_BYTES)?;
        replies.flush()?;
        Ok(())
    });
    let call = tokio::task::spawn_blocking(move || {
        host.exchange(Request::Capabilities {}, Instant::now() + wait)
    });
    tokio::time::timeout(wait, waiting).await??;
    assert!(matches!(
        renewals.renew(12, 38, || true),
        Outcome::Refused { .. }
    ));
    timer.tick_handle()();
    let mut stream = tokio::time::timeout(wait, service.accept()).await??;
    let w2: ControlRequest = read_message(&mut stream, wait).await?.unwrap();
    assert_eq!(w2.expected_instance, Some(id(1)));
    assert!(
        matches!(w2.method, ControlMethod::WindowRenew {window_id, lease: sent, ..} if window_id == id(2) && sent.as_str() == lease.as_str())
    );
    write_message(
        &mut stream,
        &ControlResponse::WindowRenewed { ttl_ms: 30_000 },
        wait,
    )
    .await?;
    let active = renewals.clone();
    let renewed = tokio::task::spawn_blocking(move || active.renew(12, 37, || true)).await?;
    assert!(matches!(
        renewed,
        Outcome::OwnerRenewed { lease_ms: 30_000 }
    ));
    assert!(!call.is_finished());
    release.send(())?;
    assert!(matches!(call.await?, Ok(Outcome::Refused {code,..}) if code == "fixture_reply"));
    peer.await??;
    renewals.close();
    assert!(matches!(
        renewals.renew(12, 37, || true),
        Outcome::Refused { .. }
    ));
    Ok(())
}
