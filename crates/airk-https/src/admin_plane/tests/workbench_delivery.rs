// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    service_events::{
        workbench::{
            WorkbenchEventPage, WorkbenchEventPosition, WorkbenchEventScope,
            WorkbenchEventSnapshot, WorkbenchNativeEvent, WorkbenchTrailNotice,
            WorkbenchTrailObservationKind, WorkbenchTrailReadRequest, WorkbenchTrailStatus,
        },
        workbench_lifecycle::{WorkbenchOwnerEvent, WorkbenchTurnCursor},
    },
    workbench_records::WorkbenchId,
};
use contract::workbench_events::WorkbenchStreamResync;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use tokio::sync::Notify;

const OWNER: Incarnation = Incarnation::from_bytes([1; 16]);
const CONVERSATION: Incarnation = Incarnation::from_bytes([2; 16]);
const CLICK: Incarnation = Incarnation::from_bytes([3; 16]);
const OTHER_CLICK: Incarnation = Incarnation::from_bytes([4; 16]);

fn turn_scope() -> WorkbenchEventScope {
    WorkbenchEventScope::Turn {
        conversation_id: CONVERSATION,
        click_id: CLICK,
    }
}

fn turn_snapshot() -> WorkbenchEventSnapshot {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/split/i3/workbench_event_cases.json"
    ))
    .unwrap();
    let retained = cases["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "retained_gap_remains_visible_after_current_checkpoint")
        .unwrap();
    serde_json::from_value(retained["expected"]["current_lines"][0]["snapshot"].clone()).unwrap()
}

#[test]
fn workbench_trail_notice_suppresses_an_unadmitted_root() {
    use airk_core::{
        index_catalog::{PathScope, ScopeAtom},
        workbench_records::TrailEvent,
    };
    let row: TrailEvent = serde_json::from_str(
        include_str!("../../../../airk-core/tests/fixtures/workbench_records/trail-event-v1.jsonl")
            .lines()
            .nth(3)
            .unwrap(),
    )
    .unwrap();
    let locator = row.event.locator().unwrap();
    let below = ScopeAtom {
        source_root_id: locator.source_root_id,
        kind: PathScope::Subtree,
        path: "tests".into(),
    };
    let outside = ScopeAtom {
        path: "tests-other".into(),
        ..below.clone()
    };
    let project = |roots: &[ScopeAtom]| {
        WorkbenchTrailNotice::from_admitted_row(&row, row.index_id, row.session_id, roots)
    };
    assert!(project(&[outside]).is_none());
    let notice = serde_json::to_value(project(&[below]).unwrap()).unwrap();
    assert_eq!(notice["sequence"], 4);
    assert_eq!(notice["observation_kind"], "output_assertion");
    assert!(notice.get("source_relative_path").is_none());
    assert!(notice.get("event").is_none());
}

fn trail_notice() -> WorkbenchTrailNotice {
    serde_json::from_value(json!({
        "event_id":"04".repeat(16),"index_id":format!("idx_{}", "05".repeat(16)),
        "session_id":"02".repeat(16),"turn_id":null,"sequence":91,
        "status":"asserted","observation_kind":"agent_statement"
    }))
    .unwrap()
}

#[derive(Clone)]
struct TestOwner {
    alive: Arc<AtomicBool>,
}

struct Fixture {
    reads: AtomicUsize,
    observed: Notify,
    count: u32,
    text_bytes: AtomicUsize,
    service: Incarnation,
    draws: Arc<AtomicU64>,
    owner: TestOwner,
}

struct Source {
    fixture: Arc<Fixture>,
    owner: TestOwner,
}

impl WorkbenchEventSource for Source {
    fn owner_id(&self) -> Incarnation {
        OWNER
    }
    fn is_live(&self) -> bool {
        self.owner.alive.load(Ordering::SeqCst)
    }
    fn read(
        &self,
        query: WorkbenchRead,
    ) -> Pin<Box<dyn Future<Output = Result<WorkbenchEventPage, WorkbenchStreamResync>> + Send>>
    {
        let after = query.position.as_ref().map_or(0, |position| position.after);
        let position = |generation, after| WorkbenchEventPosition {
            source_generation: generation,
            scope: query.scope.clone(),
            after,
            through: None,
        };
        let page = match query.scope {
            WorkbenchEventScope::Turn { .. } if query.current => WorkbenchEventPage {
                events: Vec::new(),
                snapshot: Some(turn_snapshot()),
                next: None,
                tail: position(OWNER, u64::from(self.fixture.count)),
                gap: false,
            },
            WorkbenchEventScope::Turn { click_id, .. } => {
                let text_bytes = self.fixture.text_bytes.load(Ordering::SeqCst);
                let tail = u64::from(self.fixture.count);
                let through = query.position.and_then(|p| p.through).unwrap_or(tail);
                let last = (after + 32).min(through);
                let events = (after + 1..=last)
                    .map(|sequence| WorkbenchNativeEvent::Owner {
                        event: Box::new(WorkbenchOwnerEvent::Output {
                            cursor: WorkbenchTurnCursor {
                                owner_id: OWNER,
                                conversation_id: CONVERSATION,
                                click_id,
                                sequence: u32::try_from(sequence).unwrap(),
                            },
                            text: if text_bytes == 0 {
                                format!("event {sequence}")
                            } else {
                                "x".repeat(text_bytes)
                            },
                        }),
                    })
                    .collect();
                WorkbenchEventPage {
                    events,
                    snapshot: None,
                    next: (last < through).then(|| WorkbenchEventPosition {
                        through: Some(through),
                        ..position(OWNER, last)
                    }),
                    tail: position(OWNER, tail),
                    gap: false,
                }
            }
            WorkbenchEventScope::Trail { .. } => {
                let notice = trail_notice();
                WorkbenchEventPage {
                    events: (after < notice.sequence)
                        .then_some(WorkbenchNativeEvent::Trail { notice })
                        .into_iter()
                        .collect(),
                    snapshot: None,
                    next: None,
                    tail: position(OWNER, 91),
                    gap: false,
                }
            }
        };
        self.fixture.reads.fetch_add(1, Ordering::SeqCst);
        self.fixture.observed.notify_one();
        Box::pin(async move { Ok(page) })
    }
}

fn workbench_plane(count: u32) -> (AdminPlane, Arc<Fixture>) {
    let (mut plane, _, _) = r04_recovery_plane(vec![]);
    // This stream can issue more than 255 synthetic tokens in one session.
    let draws = Arc::new(AtomicU64::new(0));
    let counter = draws.clone();
    plane.random = Arc::new(move || {
        let mut bytes = [0; 32];
        bytes[..16].copy_from_slice(test_token(counter.fetch_add(1, Ordering::SeqCst)).as_bytes());
        Some(bytes)
    });
    let fixture = Arc::new(Fixture {
        reads: AtomicUsize::new(0),
        observed: Notify::new(),
        count,
        text_bytes: AtomicUsize::new(0),
        service: plane.instance,
        draws,
        owner: TestOwner {
            alive: Arc::new(AtomicBool::new(true)),
        },
    });
    let native = fixture.clone();
    (
        plane.with_browser_event_source(Arc::new(move |_| {
            Some(Arc::new(Source {
                fixture: native.clone(),
                owner: native.owner.clone(),
            }))
        })),
        fixture,
    )
}

fn test_token(draw: u64) -> Incarnation {
    let mut bytes = [0; 16];
    bytes[..8].copy_from_slice(&draw.to_le_bytes());
    Incarnation::from_bytes(bytes)
}

const PROJECT: &str = "prj_11111111111111111111111111111111";
const OTHER_PROJECT: &str = "prj_22222222222222222222222222222222";

async fn subscribe(
    plane: &AdminPlane,
    project: &str,
    subscription: Value,
    peer: ConnectionPeer,
) -> HttpResponse {
    let target = format!("/admin/api/v1/spaces/{project}/events");
    let body = json!({"workbench": subscription}).to_string();
    plane
        .handle(
            request("POST", &target, &[HOST, ORIGIN, JSON], &body),
            Some(peer),
            PORT,
            false,
        )
        .await
}

async fn events(plane: &AdminPlane, subscription: Value) -> HttpResponse {
    subscribe(
        plane,
        PROJECT,
        subscription,
        ConnectionPeer::workbench_fixture(),
    )
    .await
}

async fn line(response: &mut HttpResponse) -> Value {
    let next = tokio::time::timeout(Duration::from_secs(5), response.body_mut().frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    serde_json::from_slice(&next.into_data().unwrap()).unwrap()
}

async fn wait_reads(fixture: &Fixture, count: usize) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while fixture.reads.load(Ordering::SeqCst) < count {
            fixture.observed.notified().await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn workbench_events_refuse_missing_process_proof_before_lookup() {
    let (plane, fixture) = workbench_plane(2);
    let response = subscribe(
        &plane,
        PROJECT,
        json!({"scope":turn_scope()}),
        ConnectionPeer::proven(PeerProof::SameUser),
    )
    .await;
    assert_eq!(response.status(), 403);
    assert_eq!(fixture.reads.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn workbench_slow_reader_reconnects_without_resending_work() {
    let (plane, fixture) = workbench_plane(2);
    let mut body = events(&plane, json!({"scope":turn_scope()})).await;
    assert_eq!(body.status(), 200);
    wait_reads(&fixture, 1).await;
    let first = line(&mut body).await;
    assert_eq!(first["event"]["event"]["text"], "event 1");
    drop(body);
    let mut resumed = events(
        &plane,
        json!({"scope":turn_scope(),"cursor":first["cursor"]}),
    )
    .await;
    assert_eq!(
        line(&mut resumed).await["event"]["event"]["text"],
        "event 2"
    );
    assert!(fixture.owner.alive.load(Ordering::SeqCst));
}

#[tokio::test]
async fn workbench_overflow_ends_with_the_complete_queued_prefix() {
    let (plane, fixture) = workbench_plane(300);
    let mut body = events(&plane, json!({"scope":turn_scope()})).await;
    wait_reads(&fixture, 9).await;
    for sequence in 1..=256 {
        assert_eq!(
            line(&mut body).await["event"]["event"]["cursor"]["sequence"],
            sequence
        );
    }
    assert_eq!(
        line(&mut body).await,
        json!({"kind":"resync","reason":"overflow"})
    );
    assert_eq!(line(&mut body).await, json!({"kind":"closing"}));
}

#[tokio::test]
async fn workbench_helper_exit_and_service_replacement_discard_private_backlog() {
    for reason in ["owner_ended", "service_restarted"] {
        let (plane, fixture) = workbench_plane(2);
        let stream = events(&plane, json!({"scope":turn_scope()})).await;
        wait_reads(&fixture, 1).await;
        if reason == "owner_ended" {
            fixture.owner.alive.store(false, Ordering::SeqCst);
        } else {
            plane.end();
        }
        assert_stream_end(stream, reason).await;
    }
}

#[tokio::test]
async fn workbench_cursor_does_not_cross_projects_or_turn_scopes() {
    let (plane, _) = workbench_plane(2);
    let mut stream = events(&plane, json!({"scope":turn_scope()})).await;
    let cursor = line(&mut stream).await["cursor"].clone();
    drop(stream);
    let wrong_project = subscribe(
        &plane,
        OTHER_PROJECT,
        json!({"scope":turn_scope(),"cursor":cursor}),
        ConnectionPeer::workbench_fixture(),
    )
    .await;
    assert_stream_end(wrong_project, "cursor_unavailable").await;
    let wrong_scope = events(
        &plane,
        json!({"scope":{
        "kind":"turn","conversation_id":CONVERSATION,"click_id":OTHER_CLICK
    },"cursor":cursor}),
    )
    .await;
    assert_stream_end(wrong_scope, "cursor_unavailable").await;
}

async fn assert_stream_end(mut response: HttpResponse, reason: &str) {
    assert_eq!(response.status(), 200);
    assert_eq!(
        line(&mut response).await,
        json!({"kind":"resync","reason":reason})
    );
    assert_eq!(line(&mut response).await, json!({"kind":"closing"}));
    assert!(response.body_mut().frame().await.is_none());
}

#[tokio::test]
async fn workbench_revocation_overrides_an_overflowed_private_backlog() {
    let (plane, fixture) = workbench_plane(300);
    let response = events(&plane, json!({"scope":turn_scope()})).await;
    wait_reads(&fixture, 9).await;
    plane.end();
    assert_stream_end(response, "service_restarted").await;
}

#[tokio::test]
async fn workbench_byte_overflow_does_not_register_the_rejected_cursor() {
    let (plane, fixture) = workbench_plane(3);
    let text_bytes = 400 * 1024;
    fixture.text_bytes.store(text_bytes, Ordering::SeqCst);
    let first_draw = fixture.draws.load(Ordering::SeqCst);
    let mut response = events(&plane, json!({"scope":turn_scope()})).await;
    wait_reads(&fixture, 1).await;
    for sequence in 1..=2 {
        let delivered = line(&mut response).await;
        assert_eq!(delivered["event"]["event"]["cursor"]["sequence"], sequence);
        assert_eq!(
            delivered["event"]["event"]["text"].as_str().unwrap().len(),
            text_bytes
        );
    }
    assert_stream_end(response, "overflow").await;
    assert_eq!(fixture.draws.load(Ordering::SeqCst), first_draw + 3);
    let rejected = test_token(first_draw + 2);
    assert!(
        plane
            .secrets()
            .sessions
            .workbench_cursor(PROJECT, rejected)
            .is_none()
    );
    let missing = events(&plane, json!({"scope":turn_scope(),"cursor":rejected})).await;
    assert_stream_end(missing, "cursor_unavailable").await;
}

#[tokio::test]
async fn workbench_evicted_cursor_requires_resynchronization() {
    let (plane, fixture) = workbench_plane(300);
    let mut first = events(&plane, json!({"scope":turn_scope()})).await;
    wait_reads(&fixture, 9).await;
    let original = line(&mut first).await["cursor"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    drop(first);
    assert!(
        plane
            .secrets()
            .sessions
            .workbench_cursor(PROJECT, original)
            .is_some()
    );
    let mut checkpoint = events(&plane, json!({"scope":turn_scope(),"start_at":"current"})).await;
    assert_eq!(line(&mut checkpoint).await["kind"], "checkpoint");
    drop(checkpoint);
    assert!(
        plane
            .secrets()
            .sessions
            .workbench_cursor(PROJECT, original)
            .is_none()
    );
    let evicted = events(&plane, json!({"scope":turn_scope(),"cursor":original})).await;
    assert_stream_end(evicted, "cursor_unavailable").await;
}

#[test]
fn workbench_child_event_requires_the_original_parent_click() {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/split/i3/workbench_event_cases.json"
    ))
    .unwrap();
    let case = cases["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "reconnect_at_last_complete_cursor_only_observes")
        .unwrap();
    let mut event = case["expected"]["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|line| line["event"]["event"]["kind"] == "child")
        .unwrap()["event"]
        .clone();
    let admitted: WorkbenchNativeEvent = serde_json::from_value(event.clone()).unwrap();
    assert_eq!(admitted.scoped_sequence(&turn_scope(), OWNER).unwrap(), 5);
    event["event"]["child"]["parent_click_id"] = json!(OTHER_CLICK);
    let foreign: WorkbenchNativeEvent = serde_json::from_value(event).unwrap();
    assert!(foreign.scoped_sequence(&turn_scope(), OWNER).is_err());
}

#[tokio::test]
async fn workbench_i3_matches_the_i2_notice_and_turn_with_the_frame_codec() {
    let (plane, fixture) = workbench_plane(7);
    let notice = trail_notice();
    assert_eq!(notice.status, WorkbenchTrailStatus::Asserted);
    assert_eq!(
        notice.observation_kind,
        WorkbenchTrailObservationKind::AgentStatement
    );
    let projection = WorkbenchTrailReadRequest {
        index_id: notice.index_id,
        session_id: notice.session_id,
        cursor: None,
    };
    let scope = projection.scope();
    let session: WorkbenchId = notice.session_id;
    let grant = SelectionScopeRef {
        owner: SelectionOwnerKind::Admin,
        grant_nonce: Incarnation::from_bytes([7; 16]),
        service_instance: fixture.service,
        scope_identity: Sha256Digest::from_bytes([8; 32]),
        catalog_revision: CatalogRevision::INITIAL,
    };
    let native = WorkbenchEventPage {
        events: vec![WorkbenchNativeEvent::Trail { notice }],
        snapshot: None,
        next: None,
        gap: false,
        tail: WorkbenchEventPosition {
            source_generation: fixture.service,
            scope: scope.clone(),
            after: 91,
            through: None,
        },
    };
    let outcome = projection
        .project(
            OWNER,
            SelectionScopeRef {
                owner: SelectionOwnerKind::Window,
                ..grant
            },
            native,
        )
        .unwrap();
    let mut encoded = Vec::new();
    airk_ipc::frame::write_frame_limited(
        &mut encoded,
        &json!({"id":session,"outcome":outcome}),
        65536,
    )
    .unwrap();
    let decoded: Value = airk_ipc::frame::read_frame_limited(&mut encoded.as_slice(), 65536)
        .unwrap()
        .unwrap();
    let mut i3 = events(&plane, json!({"scope":scope})).await;
    assert_eq!(i3.status(), 200);
    let delivered = line(&mut i3).await;
    assert_eq!(
        decoded["outcome"]["events"][0]["notice"],
        delivered["event"]["notice"]
    );
    drop(i3);
    let mut current = events(&plane, json!({"scope":turn_scope(),"start_at":"current"})).await;
    let delivered = line(&mut current).await;
    assert_eq!(delivered["kind"], "checkpoint");
    let WorkbenchEventSnapshot::Turn { turn } = turn_snapshot() else {
        panic!("retained turn");
    };
    let mut encoded = Vec::new();
    airk_ipc::frame::write_frame_limited(
        &mut encoded,
        &json!({"id":session,"outcome":{
            "status":"turn_read","turn":turn,"events":[],"next_cursor":null,"gap":false
        }}),
        65536,
    )
    .unwrap();
    let decoded: Value = airk_ipc::frame::read_frame_limited(&mut encoded.as_slice(), 65536)
        .unwrap()
        .unwrap();
    assert_eq!(decoded["outcome"]["turn"], delivered["snapshot"]["turn"]);
}
