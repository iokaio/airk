// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::identity::Sha256Digest;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

fn id(byte: u8) -> Incarnation {
    Incarnation::from_bytes([byte; 16])
}
fn owner(pid: u32, created: u64) -> ProcessIdentity {
    #[cfg(target_os = "linux")]
    return ProcessIdentity::Fixture(pid, created);
    #[cfg(not(target_os = "linux"))]
    ProcessIdentity {
        pid,
        creation: FileTime(created),
    }
}

fn claim(prepared: bool) -> Claim {
    let packet_sha256 = Sha256Digest::from_bytes([7; 32]);
    Claim {
        claim_id: id(6),
        conversation_id: id(4).try_into().unwrap(),
        click_id: id(5).try_into().unwrap(),
        packet_id: id(8),
        packet_sha256,
        read_scope_id: Sha256Digest::from_bytes([9; 32]),
        commitment: if prepared {
            Commitment::prepared(id(1), id(6), id(8), packet_sha256)
        } else {
            Commitment::Transfer {
                claim_transfer_sha256: Sha256Digest::from_bytes([10; 32]),
            }
        },
    }
}

fn grant(live: Arc<AtomicBool>) -> LiveGrant {
    LiveGrant {
        members: vec![(
            IndexId::from_identity(id(40)),
            [(
                SourceRootId::from_identity(id(41)),
                std::path::PathBuf::from("fixture"),
            )]
            .into(),
        )],
        window_selection: airk_core::service::WindowScopeSelection {
            namespace: id(101),
            expected_catalog_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
            index_ids: vec![IndexId::from_identity(id(40))],
            project_ids: vec![airk_core::index_catalog::QueryProjectId::from_identity(id(
                43,
            ))],
        },
        owner_live: Box::new(move || live.load(Ordering::Acquire)),
        selection: crate::workbench_records::binding::RecordingSelection::fixture(
            id(1),
            claim(true).read_scope_id,
        )
        .unwrap(),
    }
}

fn setup() -> (Admission, Instant, Arc<AtomicBool>) {
    let mut admission = Admission::new();
    admission
        .open(id(1), id(2), Issuer::Window(owner(36, 100)))
        .unwrap();
    (admission, Instant::now(), Arc::new(AtomicBool::new(true)))
}

fn reserve(
    admission: &mut Admission,
    authorization: Authorization,
    live: Arc<AtomicBool>,
    now: Instant,
) {
    let lease = WindowLease::from_bytes([11; 32]);
    let (connection, _) = admission
        .authorize(
            id(1),
            owner(36, 100),
            id(3),
            &lease,
            authorization,
            id(15),
            now,
            |request| {
                assert_eq!(request.window_id, id(3));
                assert_eq!(request.lease.as_str(), lease.as_str());
                assert_eq!(request.claim.key(), claim(false).key());
                Ok(grant(live))
            },
        )
        .unwrap();
    assert_eq!(connection, id(2));
    admission.settle_delivery(id(15), true, now).unwrap();
}

#[test]
fn wrong_issuer_and_wrong_host_leave_original_recording_challenge_intact() {
    let (mut admission, now, live) = setup();
    let original = claim(false);
    let lease = WindowLease::from_bytes([11; 32]);
    assert_eq!(
        admission.authorize(
            id(1),
            owner(36, 101),
            id(3),
            &lease,
            Authorization::Transfer { claim: original },
            id(15),
            now,
            |_| panic!("wrong native issuer reaches grant resolver")
        ),
        Err(RecordingPeerUnverified)
    );
    reserve(
        &mut admission,
        Authorization::Transfer { claim: original },
        live,
        now,
    );
    admission
        .open(id(21), id(22), Issuer::Window(owner(37, 101)))
        .unwrap();
    assert_eq!(
        admission
            .consume(id(21), id(22), id(15), original, now)
            .err(),
        Some(RecordingPeerUnverified)
    );
    assert!(
        admission
            .consume(id(1), id(2), id(15), original, now)
            .is_ok()
    );
    assert_eq!(
        admission.consume(id(1), id(2), id(15), original, now).err(),
        Some(RecordingChallengeStale)
    );
}

#[test]
fn prepared_scope_owner_authorizes_host_minted_commitment_exactly_once() {
    let (mut admission, now, live) = setup();
    let original = claim(true);
    let wrong = Commitment::prepared(
        id(25),
        original.claim_id,
        original.packet_id,
        original.packet_sha256,
    );
    assert_eq!(
        admission.stage(
            id(1),
            id(2),
            Claim {
                commitment: wrong,
                ..original
            }
        ),
        Err(RecordingBindingMismatch)
    );
    admission.stage(id(1), id(2), original).unwrap();
    reserve(
        &mut admission,
        Authorization::Prepared {
            conversation_id: original.conversation_id,
            click_id: original.click_id,
            packet_id: original.packet_id,
            packet_sha256: original.packet_sha256,
            read_scope_id: original.read_scope_id,
        },
        live,
        now,
    );
    let changed = Claim {
        read_scope_id: Sha256Digest::from_bytes([28; 32]),
        ..original
    };
    assert_eq!(
        admission.consume(id(1), id(2), id(15), changed, now).err(),
        Some(RecordingBindingMismatch)
    );
    assert_eq!(
        admission.consume(id(1), id(2), id(15), original, now).err(),
        Some(RecordingChallengeStale)
    );
}

#[test]
fn recording_expiry_and_w4_loss_have_distinct_refusals() {
    for revoked in [false, true] {
        let (mut admission, now, live) = setup();
        let original = claim(false);
        reserve(
            &mut admission,
            Authorization::Transfer { claim: original },
            live.clone(),
            now,
        );
        if revoked {
            live.store(false, Ordering::Release);
        }
        let code = if revoked {
            RecordingScopeStale
        } else {
            RecordingChallengeExpired
        };
        assert_eq!(
            admission
                .consume(id(1), id(2), id(15), original, now + CHALLENGE_TIMEOUT)
                .err(),
            Some(code)
        );
    }
}

#[test]
fn host_replacement_cannot_reissue_confirmed_recording_click() {
    let (mut admission, now, live) = setup();
    let original = claim(false);
    reserve(
        &mut admission,
        Authorization::Transfer { claim: original },
        live,
        now,
    );
    admission.close(id(1), id(2));
    assert_eq!(
        admission.open(id(1), id(2), Issuer::Window(owner(36, 100))),
        Err(RecordingPeerUnverified)
    );
    admission
        .open(id(21), id(22), Issuer::Window(owner(36, 100)))
        .unwrap();
    assert_eq!(
        admission.authorize(
            id(21),
            owner(36, 100),
            id(3),
            &WindowLease::from_bytes([11; 32]),
            Authorization::Transfer { claim: original },
            id(25),
            now,
            |_| panic!("replayed click reaches grant resolver")
        ),
        Err(RecordingChallengeStale)
    );
}

#[test]
fn late_delivery_cannot_make_the_recording_challenge_ready() {
    let (mut admission, now, live) = setup();
    let claim = claim(false);
    admission
        .authorize(
            id(1),
            owner(36, 100),
            id(3),
            &WindowLease::from_bytes([11; 32]),
            Authorization::Transfer { claim },
            id(15),
            now,
            |_| Ok(grant(live)),
        )
        .unwrap();
    assert_eq!(
        admission.settle_delivery(id(15), true, now + CHALLENGE_TIMEOUT),
        Err(RecordingChallengeExpired)
    );
    assert_eq!(
        admission.consume(id(1), id(2), id(15), claim, now).err(),
        Some(RecordingChallengeStale)
    );
}

#[test]
fn browser_recording_uses_only_the_staged_helper_turn_and_single_use_challenge() {
    let generation = id(1);
    let connection = id(2);
    let peer = owner(36, 100);
    let now = Instant::now();
    let mut admission = Admission::new();
    admission
        .open(generation, connection, Issuer::Browser(peer.clone()))
        .unwrap();
    let staged = claim(true);
    let coordinates = |packet_sha256| Authorization::Prepared {
        conversation_id: staged.conversation_id,
        click_id: staged.click_id,
        packet_id: staged.packet_id,
        packet_sha256,
        read_scope_id: staged.read_scope_id,
    };
    assert_eq!(
        admission.authorize_browser(
            generation,
            peer.clone(),
            coordinates(staged.packet_sha256),
            id(15),
            now,
            |_| panic!("must stage on the original connection before authorizing")
        ),
        Err(RecordingBindingMismatch)
    );
    admission.stage(generation, connection, staged).unwrap();
    for (wrong_generation, wrong_peer) in [(id(20), peer.clone()), (generation, owner(36, 101))] {
        assert_eq!(
            admission.authorize_browser(
                wrong_generation,
                wrong_peer,
                coordinates(staged.packet_sha256),
                id(15),
                now,
                |_| panic!("foreign helper reached scope resolution")
            ),
            Err(RecordingPeerUnverified)
        );
    }
    assert_eq!(
        admission.authorize(
            generation,
            peer.clone(),
            id(3),
            &WindowLease::from_bytes([11; 32]),
            coordinates(staged.packet_sha256),
            id(15),
            now,
            |_| panic!("native Window authorization entered the browser role")
        ),
        Err(RecordingPeerUnverified)
    );
    assert_eq!(
        admission.authorize_browser(
            generation,
            peer.clone(),
            Authorization::Transfer {
                claim: claim(false)
            },
            id(15),
            now,
            |_| panic!("browser transfer reached scope resolution")
        ),
        Err(RecordingBindingMismatch)
    );
    assert_eq!(
        admission.authorize_browser(
            generation,
            peer.clone(),
            coordinates(Sha256Digest::from_bytes([3; 32])),
            id(15),
            now,
            |_| panic!("changed packet reached scope resolution")
        ),
        Err(RecordingBindingMismatch)
    );
    let live = Arc::new(AtomicBool::new(true));
    assert_eq!(
        admission.authorize_browser(
            generation,
            peer.clone(),
            coordinates(staged.packet_sha256),
            id(15),
            now,
            |resolved| {
                assert_eq!(resolved, staged);
                Ok(grant(live.clone()))
            }
        ),
        Ok((connection, staged))
    );
    admission.settle_delivery(id(15), true, now).unwrap();
    let grant = admission
        .consume(generation, connection, id(15), staged, now)
        .unwrap();
    assert!(grant.is_live());
    assert_eq!(
        admission
            .consume(generation, connection, id(15), staged, now)
            .err(),
        Some(RecordingChallengeStale)
    );
    live.store(false, Ordering::Release);
    assert!(!grant.is_live());
}
