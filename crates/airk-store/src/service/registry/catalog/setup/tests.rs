// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service::{ServiceLease, registry::ServiceRegistry};
use airk_core::index_catalog::IndexId;

pub(super) fn fixture() -> Result<(tempfile::TempDir, ServiceRegistry, IndexSetupRequest)> {
    let temp = tempfile::tempdir()?;
    let base = temp.path().canonicalize()?;
    for name in ["control", "source", "alias", "other"] {
        std::fs::create_dir(base.join(name))?;
    }
    let control = base.join("control");
    let mut genesis = super::super::genesis::CatalogGenesis::begin(
        ServiceLease::acquire(&control)?,
        Sha256Digest::from_bytes([71; 32]),
        Incarnation::from_bytes([72; 16]),
    )?;
    let receipt = genesis.initialize()?;
    // This fixture enables only isolated Store metadata tests. It does not
    // qualify or invoke production activation/readiness or native preparation.
    let db = Connection::open(control.join("service-1.4.sqlite3"))?;
    db.execute("UPDATE index_catalog_meta SET activated=1 WHERE id=1", [])?;
    drop(db);
    let mut owner = super::super::super::owner_record(&control, true, receipt.namespace)?;
    owner.catalog_upgrade = None;
    owner.complete(&control)?;
    drop(genesis);
    let registry = ServiceRegistry::open(&control, receipt.namespace)?;
    let revision = registry.catalog_state()?.context("catalog")?.revision;
    let request = IndexSetupRequest {
        caller: Incarnation::from_bytes([73; 16]),
        key: RequestKey {
            namespace: receipt.namespace,
            epoch: 0,
            nonce: Incarnation::from_bytes([74; 16]),
        },
        expected_catalog_revision: revision,
        name: "Reviewed index".into(),
        registration: ProjectRegistration::new(
            base.join("source").to_str().unwrap().into(),
            base.join("data").to_str().unwrap().into(),
            "fixture".into(),
        )?,
        sources: vec![
            SetupSource {
                canonical_path: base.join("source").to_str().unwrap().into(),
                aliases: vec![],
                owner: true,
            },
            SetupSource {
                canonical_path: base.join("alias").to_str().unwrap().into(),
                aliases: vec!["support".into()],
                owner: false,
            },
        ],
        setup_watch: true,
        exclusions: vec![],
        moves: None,
        generated_files: None,
    };
    Ok((temp, registry, request))
}
#[test]
fn setup_reservation_refuses_stale_and_current_requests_for_a_live_name() -> Result<()> {
    use super::super::IndexNameConflict;

    let (owner, mut registry, mut claim) = fixture()?;
    claim.name = "Réviewed index".into();
    let mut contender = claim.clone();
    contender.key.nonce = Incarnation::from_bytes([75; 16]);
    let other = owner.path().canonicalize()?.join("other");
    contender.registration = ProjectRegistration::new(
        other.to_str().unwrap().into(),
        owner
            .path()
            .canonicalize()?
            .join("other-data")
            .to_str()
            .unwrap()
            .into(),
        "other".into(),
    )?;
    contender.sources = vec![SetupSource {
        canonical_path: contender.registration.root.clone(),
        aliases: vec![],
        owner: true,
    }];

    let reserved = registry.reserve_index_setup(&claim)?;
    let expected = IndexNameConflict {
        index_id: reserved.index_id,
    };
    let rejected = registry.reserve_index_setup(&contender).unwrap_err();
    assert_eq!(
        rejected.downcast_ref::<IndexNameConflict>(),
        Some(&expected)
    );
    assert_eq!(
        registry.catalog_state()?.unwrap().revision,
        reserved.catalog_revision
    );

    let prepared = registry.record_index_preparation(
        claim.caller,
        &claim.key,
        reserved.request_digest,
        &native(&reserved, reserved.catalog_revision)?,
    )?;
    let ready = registry.complete_index_setup(
        claim.caller,
        &claim.key,
        reserved.request_digest,
        &completion(&prepared, prepared.catalog_revision),
        None,
    )?;
    contender.expected_catalog_revision = ready.catalog_revision;
    for name in ["Réviewed index", "RÉVIEWED INDEX"] {
        contender.name = name.into();
        let rejected = registry.reserve_index_setup(&contender).unwrap_err();
        assert_eq!(
            rejected.downcast_ref::<IndexNameConflict>(),
            Some(&expected)
        );
    }
    assert_eq!(
        registry.catalog_state()?.unwrap().revision,
        ready.catalog_revision
    );
    assert!(
        registry
            .index_setup_receipt(contender.caller, &contender.key)?
            .is_none()
    );
    assert!(!registry.is_registered(contender.registration.binding)?);
    assert_eq!(registry.reserve_index_setup(&claim)?, ready);
    Ok(())
}

fn native(
    receipt: &IndexSetupReceipt,
    revision: CatalogRevision,
) -> Result<NativeIndexPreparation> {
    // Trusted adapter stand-in: these unit tests verify metadata admission only.
    // The CLI integration must validate actual storage/source identities first.
    NativeIndexPreparation::from_validated_native_review(
        receipt.request.registration.clone(),
        receipt.request.sources.clone(),
        Sha256Digest::from_bytes([75; 32]),
        Sha256Digest::from_bytes([76; 32]),
        SetupPreparationReview {
            expected_catalog_revision: revision,
            expected_source_revision: receipt.source_revision,
        },
    )
}
fn no_work(registry: &ServiceRegistry) -> Result<()> {
    let counts:(i64,i64,i64,i64) = registry.connection.query_row("SELECT (SELECT count(*) FROM service_watch),(SELECT count(*) FROM service_background),(SELECT count(*) FROM service_jobs),(SELECT count(*) FROM query_projects)",[],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?)))?;
    assert_eq!(counts, (0, 0, 0, 0));
    Ok(())
}
fn completion(receipt: &IndexSetupReceipt, revision: CatalogRevision) -> SetupCompletion {
    SetupCompletion {
        legacy_adoption: None,
        prepared_digest: receipt.preparation.as_ref().unwrap().digest,
        expected_catalog_revision: revision,
        expected_source_revision: receipt.source_revision,
        exclusions: None,
    }
}

#[test]
fn clean_break_source_census_keeps_distinct_indexes_shared_roots_and_excludes_retired_backing()
-> Result<()> {
    let (owner, mut registry, mut request) = fixture()?;
    request.expected_catalog_revision = registry.catalog_state()?.unwrap().revision;
    fn complete(registry: &mut ServiceRegistry, request: &IndexSetupRequest) -> Result<()> {
        let reserved = registry.reserve_index_setup(request)?;
        let prepared = registry.record_index_preparation(
            request.caller,
            &request.key,
            reserved.request_digest,
            &native(&reserved, reserved.catalog_revision)?,
        )?;
        registry.complete_index_setup(
            request.caller,
            &request.key,
            reserved.request_digest,
            &completion(&prepared, prepared.catalog_revision),
            None,
        )?;
        Ok(())
    }
    complete(&mut registry, &request)?;
    let mut second = request.clone();
    second.key.nonce = Incarnation::from_bytes([91; 16]);
    second.expected_catalog_revision = registry.catalog_state()?.unwrap().revision;
    second.name = "Independent index of shared sources".into();
    second.registration = ProjectRegistration::new(
        request.registration.root.clone(),
        owner.path().join("second-storage").to_str().unwrap().into(),
        "second".into(),
    )?;
    second.sources[1].canonical_path = owner.path().join("other").to_str().unwrap().into();
    second.sources[1].aliases = vec!["other-source".into()];
    complete(&mut registry, &second)?;
    let revision = registry.catalog_state()?.unwrap().revision;
    let sources = registry.catalog_clean_break_sources(revision)?;
    assert_eq!(sources.len(), 2);
    assert_ne!(sources[0].0.id, sources[1].0.id);
    assert_ne!(sources[0].0.backing.binding, sources[1].0.backing.binding);
    for (index, roots, policy) in &sources {
        assert_eq!(index.backing.root, request.registration.root);
        assert_eq!(roots.len(), 2);
        assert!(policy.is_none());
        assert!(
            !Path::new(&index.backing.data_root).exists(),
            "source census must not create or open historical index storage"
        );
    }
    assert_ne!(
        sources[0]
            .1
            .iter()
            .find(|root| !root.owner)
            .unwrap()
            .canonical_path,
        sources[1]
            .1
            .iter()
            .find(|root| !root.owner)
            .unwrap()
            .canonical_path
    );
    registry.connection.execute(
        "UPDATE index_definitions SET tombstone=1 WHERE active_registration=?1",
        [second.registration.binding.to_string()],
    )?;
    registry.connection.execute(
        "UPDATE projects SET registered=0 WHERE binding=?1",
        [second.registration.binding.to_string()],
    )?;
    let sources = registry.catalog_clean_break_sources(revision)?;
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].0.backing, request.registration);
    assert!(
        registry
            .catalog_clean_break_sources(revision.next()?)
            .is_err()
    );
    Ok(())
}

#[test]
fn reservation_and_native_preparation_remain_pending_until_exact_once_ready() -> Result<()> {
    let (_temp, mut registry, request) = fixture()?;
    let reserved = registry.reserve_index_setup(&request)?;
    assert_eq!(reserved.stage, SetupStage::Reserved);
    let checkpoint = crate::service::registry::checkpoint::snapshot(&registry.root)?;
    assert!(checkpoint.unfinished.iter().any(|work| work.kind == KIND
        && work.id == reserved.operation_id.to_string()
        && work.state == "reserved"));
    assert_eq!(
        registry.get(request.registration.binding)?.registration,
        request.registration
    );
    assert!(registry.index_setup_pending(request.registration.binding)?);
    assert_eq!(reserved.source_ids.len(), request.sources.len());
    assert_ne!(reserved.source_ids[0], reserved.source_ids[1]);
    no_work(&registry)?;
    assert!(
        !Path::new(&request.registration.data_root).exists(),
        "Store reservation must not create storage"
    );
    assert!(
        registry
            .register_with_setup(&request.registration, Some(true))
            .is_err()
    );
    assert!(
        registry
            .register_missing_with_setup(&request.registration, Some(true))
            .is_err()
    );
    no_work(&registry)?;
    let proof = native(&reserved, reserved.catalog_revision)?;
    let prepared = registry.record_index_preparation(
        request.caller,
        &request.key,
        reserved.request_digest,
        &proof,
    )?;
    assert_eq!(prepared.stage, SetupStage::Prepared);
    assert!(
        crate::service::registry::checkpoint::snapshot(&registry.root)?
            .unfinished
            .iter()
            .any(|work| work.kind == KIND && work.state == "prepared")
    );
    assert!(registry.index_setup_pending(request.registration.binding)?);
    no_work(&registry)?;
    let finish = completion(&prepared, prepared.catalog_revision);
    let ready = registry.complete_index_setup(
        request.caller,
        &request.key,
        reserved.request_digest,
        &finish,
        None,
    )?;
    assert_eq!(ready.stage, SetupStage::Ready);
    let checkpoint = crate::service::registry::checkpoint::snapshot(&registry.root)?;
    assert!(
        checkpoint.unfinished.is_empty(),
        "completed setup is immutable history, not accepted running work"
    );
    assert!(
        checkpoint
            .tables
            .iter()
            .any(|table| table.name == "index_operation_receipts" && table.rows == Some(1)),
        "terminal receipt remains in the full checkpoint digest"
    );
    assert_eq!(ready.source_revision, CatalogRevision::INITIAL.next()?);
    assert!(!registry.index_setup_pending(request.registration.binding)?);
    let state:(bool,i64,i64,bool)=registry.connection.query_row("SELECT w.enabled,w.configuration_epoch,w.requested,b.source_pending FROM service_watch w JOIN service_background b ON b.project=w.project",[],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?)))?;
    assert_eq!(state, (true, 1, 1, true));
    assert_eq!(
        registry.complete_index_setup(
            request.caller,
            &request.key,
            reserved.request_digest,
            &finish,
            None
        )?,
        ready
    );
    assert_eq!(registry.reserve_index_setup(&request)?, ready);
    assert_eq!(
        registry.record_index_preparation(
            request.caller,
            &request.key,
            reserved.request_digest,
            &proof
        )?,
        ready
    );
    let after: (i64, i64) = registry.connection.query_row(
        "SELECT configuration_epoch,requested FROM service_watch",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    assert_eq!(after, (1, 1), "replay must not schedule another setup");
    assert_eq!(
        registry
            .connection
            .query_row("SELECT count(*) FROM group_rules", [], |row| row
                .get::<_, i64>(0))?,
        0
    );
    Ok(())
}

#[test]
fn checkpoint_setup_terminal_requires_exact_valid_owner_and_preserves_unknown_work() -> Result<()> {
    let (_temp, mut registry, request) = fixture()?;
    let reserved = registry.reserve_index_setup(&request)?;
    let proof = native(&reserved, reserved.catalog_revision)?;
    let prepared = registry.record_index_preparation(
        request.caller,
        &request.key,
        reserved.request_digest,
        &proof,
    )?;
    let ready = registry.complete_index_setup(
        request.caller,
        &request.key,
        reserved.request_digest,
        &completion(&prepared, prepared.catalog_revision),
        None,
    )?;
    let id = ready.operation_id.to_string();
    let original = serde_json::to_vec(&ready)?;
    let observe =
        |registry: &ServiceRegistry| crate::service::registry::checkpoint::snapshot(&registry.root);
    assert!(observe(&registry)?.unfinished.is_empty());
    let before = registry.connection.total_changes();
    let first = observe(&registry)?.digest()?;
    assert_eq!(first, observe(&registry)?.digest()?);
    assert_eq!(
        before,
        registry.connection.total_changes(),
        "checkpoint is a nonmutating read"
    );
    for (kind, stage) in [
        ("unknown_owner", "ready"),
        ("unknown_owner", "complete"),
        (KIND, "unknown_phase"),
    ] {
        registry.connection.execute(
            "UPDATE index_operation_receipts SET kind=?1,stage=?2 WHERE id=?3",
            params![kind, stage, id],
        )?;
        assert!(
            observe(&registry)?
                .unfinished
                .iter()
                .any(|work| work.id == id && work.kind == kind && work.state == stage)
        );
    }
    registry.connection.execute(
        "UPDATE index_operation_receipts SET kind=?1,stage='ready',payload=X'7b7d' WHERE id=?2",
        params![KIND, id],
    )?;
    assert!(
        observe(&registry).is_err(),
        "ready text cannot authorize malformed proof"
    );
    registry.connection.execute(
        "UPDATE index_operation_receipts SET payload=?1,revision=revision+1 WHERE id=?2",
        params![original, id],
    )?;
    assert!(
        observe(&registry).is_err(),
        "crossed SQL revision cannot authorize a terminal receipt"
    );
    registry.connection.execute(
        "UPDATE index_operation_receipts SET revision=revision-1,id=?1 WHERE id=?2",
        params![Incarnation::from_bytes([222; 16]).to_string(), id],
    )?;
    assert!(
        observe(&registry).is_err(),
        "crossed SQL operation cannot authorize a terminal receipt"
    );
    Ok(())
}

#[test]
fn checkpoint_completed_history_at_canonical_receipt_capacity_remains_readable() -> Result<()> {
    // Component capacity fixture: exact typed receipt encoding under the
    // unchanged canonical 1024-row trigger; no claim of mutation admission.
    let (_temp, mut registry, request) = fixture()?;
    let tx = registry.connection.transaction()?;
    for n in 0u128..1024 {
        let key = RequestKey {
            nonce: Incarnation::from_bytes(n.to_be_bytes()),
            ..request.key.clone()
        };
        let saved = airk_core::catalog_management::CatalogReceipt {
            schema: 1,
            operation_id: catalog_operation_id(request.caller, &key)?,
            caller: request.caller,
            key,
            request_digest: Sha256Digest::from_bytes([41; 32]),
            catalog_revision: CatalogRevision::INITIAL,
            authority_fence_required: false,
        };
        tx.execute("INSERT INTO index_operation_receipts VALUES(?1,'catalog_management','metadata_applied',1,?2)",
            params![saved.operation_id.to_string(),serde_json::to_vec(&saved)?])?;
    }
    assert!(
        tx.execute(
            "INSERT INTO index_operation_receipts VALUES(?1,'unknown_owner','prepared',1,X'7b7d')",
            [Incarnation::from_bytes([255; 16]).to_string()]
        )
        .is_err(),
        "checkpoint coverage must preserve the native receipt capacity guard"
    );
    tx.commit()?;
    let changes = registry.connection.total_changes();
    let checkpoint = crate::service::registry::checkpoint::snapshot(&registry.root)?;
    assert!(checkpoint.unfinished.is_empty());
    assert!(
        checkpoint
            .tables
            .iter()
            .any(|table| table.name == "index_operation_receipts" && table.rows == Some(1024))
    );
    assert_eq!(changes, registry.connection.total_changes());
    Ok(())
}

#[test]
fn accepted_setup_replays_before_epoch_and_revision_but_reused_body_refuses() -> Result<()> {
    let (_temp, mut registry, request) = fixture()?;
    let receipt = registry.reserve_index_setup(&request)?;
    registry.connection.execute(
        "UPDATE service_meta SET request_epoch=request_epoch+1 WHERE id=1",
        [],
    )?;
    registry.connection.execute(
        "UPDATE index_catalog_meta SET revision=revision+1 WHERE id=1",
        [],
    )?;
    assert_eq!(registry.reserve_index_setup(&request)?, receipt);
    assert_eq!(
        registry.index_setup_receipt(request.caller, &request.key)?,
        Some(receipt.clone())
    );
    let mut changed = request.clone();
    changed.name = "another reviewed name".into();
    assert!(registry.reserve_index_setup(&changed).is_err());
    let mut new = request.clone();
    new.key.nonce = Incarnation::from_bytes([77; 16]);
    assert!(registry.reserve_index_setup(&new).is_err());
    let revision = registry.catalog_state()?.unwrap().revision;
    let proof = native(&receipt, revision)?;
    let prepared = registry.record_index_preparation(
        request.caller,
        &request.key,
        receipt.request_digest,
        &proof,
    )?;
    let finish = completion(&prepared, revision);
    let ready = registry.complete_index_setup(
        request.caller,
        &request.key,
        receipt.request_digest,
        &finish,
        None,
    )?;
    registry.connection.execute(
        "UPDATE index_catalog_meta SET revision=revision+1 WHERE id=1",
        [],
    )?;
    assert_eq!(
        registry.complete_index_setup(
            request.caller,
            &request.key,
            receipt.request_digest,
            &finish,
            None
        )?,
        ready
    );
    let mut different = finish.clone();
    different.expected_catalog_revision = different.expected_catalog_revision.next()?;
    assert!(
        registry
            .complete_index_setup(
                request.caller,
                &request.key,
                receipt.request_digest,
                &different,
                None
            )
            .is_err()
    );
    Ok(())
}

#[test]
fn live_authority_refuses_legacy_only_registration_and_keeps_ready_reopen() -> Result<()> {
    let (temp, mut registry, request) = fixture()?;
    let reserved = registry.reserve_index_setup(&request)?;
    let proof = native(&reserved, reserved.catalog_revision)?;
    let prepared = registry.record_index_preparation(
        request.caller,
        &request.key,
        reserved.request_digest,
        &proof,
    )?;
    registry.complete_index_setup(
        request.caller,
        &request.key,
        reserved.request_digest,
        &completion(&prepared, prepared.catalog_revision),
        None,
    )?;
    // Exercise the private registration admission guard without advertising or
    // opening an unsupported production contract in this inactive F source slice.
    registry.connection.execute(
        "UPDATE index_catalog_meta SET authority_contract=1 WHERE id=1",
        [],
    )?;
    let base = temp.path().canonicalize()?;
    let other = ProjectRegistration::new(
        base.join("other").to_str().unwrap().into(),
        base.join("other-data").to_str().unwrap().into(),
        "other".into(),
    )?;
    assert!(registry.register(&other).is_err());
    assert!(registry.register_with_setup(&other, Some(true)).is_err());
    assert!(
        registry
            .register_missing_with_setup(&other, Some(true))
            .is_err()
    );
    assert!(!registry.is_registered(other.binding)?);
    registry.register(&request.registration)?;
    registry.register_with_setup(&request.registration, Some(true))?;
    assert_eq!(
        registry.connection.query_row(
            "SELECT configuration_epoch FROM service_watch",
            [],
            |row| row.get::<_, i64>(0)
        )?,
        1
    );
    registry.connection.execute(
        "UPDATE index_definitions SET tombstone=1 WHERE id=?1",
        [reserved.index_id.to_string()],
    )?;
    assert!(registry.register(&request.registration).is_err());
    registry.connection.execute("UPDATE index_definitions SET tombstone=0,source_import_state='pending_metadata' WHERE id=?1",[reserved.index_id.to_string()])?;
    assert!(registry.register(&request.registration).is_err());
    registry.connection.execute("UPDATE index_definitions SET source_import_state='complete',active_registration=NULL WHERE id=?1",[reserved.index_id.to_string()])?;
    assert!(registry.register(&request.registration).is_err());
    Ok(())
}

#[test]
fn pending_aliases_and_retained_backings_fence_legacy_reservations() -> Result<()> {
    let (temp, mut registry, request) = fixture()?;
    let reserved = registry.reserve_index_setup(&request)?;
    no_work(&registry)?;
    let base = temp.path().canonicalize()?;
    let alias_data = ProjectRegistration::new(
        base.join("other").to_str().unwrap().into(),
        base.join("alias/new-data").to_str().unwrap().into(),
        "overlap".into(),
    )?;
    assert!(registry.register(&alias_data).is_err());
    assert!(!base.join("alias/new-data").exists());
    assert!(!registry.is_registered(alias_data.binding)?);
    // A published/native watch roster cannot remove the independent reservation.
    registry.connection.execute("INSERT INTO service_watch(project,enabled,requested,indexed,configuration_epoch,roots,roots_observed,native_roots,backend,attempts,next_ms) VALUES(?1,0,0,0,0,x'5b5d',0,0,'disabled',0,0)",[request.registration.binding.to_string()])?;
    assert!(registry.register(&alias_data).is_err());
    registry.connection.execute(
        "DELETE FROM service_watch WHERE project=?1",
        [request.registration.binding.to_string()],
    )?;
    registry.connection.execute("PRAGMA foreign_keys=ON", [])?;
    registry.connection.execute(
        "DELETE FROM projects WHERE binding=?1",
        [request.registration.binding.to_string()],
    )?;
    let source_in_retained_data = ProjectRegistration::new(
        base.join("data/another-source").to_str().unwrap().into(),
        base.join("other-data").to_str().unwrap().into(),
        "retained".into(),
    )?;
    assert!(registry.register(&source_in_retained_data).is_err());
    let same_backing = ProjectRegistration::new(
        base.join("other").to_str().unwrap().into(),
        request.registration.data_root.clone(),
        request.registration.collection.clone(),
    )?;
    assert!(registry.register(&same_backing).is_err());
    let proof = native(&reserved, reserved.catalog_revision)?;
    assert!(
        registry
            .record_index_preparation(
                request.caller,
                &request.key,
                reserved.request_digest,
                &proof
            )
            .is_err(),
        "preparation cannot resurrect removed registration"
    );
    Ok(())
}

#[test]
fn stale_or_different_native_proof_never_makes_pending_metadata_ready() -> Result<()> {
    let (_temp, mut registry, request) = fixture()?;
    let reserved = registry.reserve_index_setup(&request)?;
    let mut wrong = native(&reserved, reserved.catalog_revision)?;
    wrong.sources[1].aliases = vec!["different".into()];
    assert!(
        registry
            .record_index_preparation(
                request.caller,
                &request.key,
                reserved.request_digest,
                &wrong
            )
            .is_err()
    );
    let mut stale = native(&reserved, CatalogRevision::INITIAL)?;
    assert!(
        registry
            .record_index_preparation(
                request.caller,
                &request.key,
                reserved.request_digest,
                &stale
            )
            .is_err()
    );
    stale.review.expected_catalog_revision = reserved.catalog_revision;
    let prepared = registry.record_index_preparation(
        request.caller,
        &request.key,
        reserved.request_digest,
        &stale,
    )?;
    wrong = native(&reserved, reserved.catalog_revision)?;
    wrong.storage_identity = Sha256Digest::from_bytes([78; 32]);
    assert!(
        registry
            .record_index_preparation(
                request.caller,
                &request.key,
                reserved.request_digest,
                &wrong
            )
            .is_err()
    );
    let mut finish = completion(&prepared, prepared.catalog_revision);
    finish.expected_source_revision = finish.expected_source_revision.next()?;
    assert!(
        registry
            .complete_index_setup(
                request.caller,
                &request.key,
                reserved.request_digest,
                &finish,
                None
            )
            .is_err()
    );
    finish.expected_source_revision = reserved.source_revision;
    registry.connection.execute(
        "DELETE FROM index_source_aliases WHERE index_id=?1",
        [reserved.index_id.to_string()],
    )?;
    assert!(
        registry
            .complete_index_setup(
                request.caller,
                &request.key,
                reserved.request_digest,
                &finish,
                None
            )
            .is_err()
    );
    assert!(registry.index_setup_pending(request.registration.binding)?);
    no_work(&registry)?;
    Ok(())
}

#[test]
fn full_receipt_capacity_refuses_before_any_registration_or_index() -> Result<()> {
    let (_temp, mut registry, request) = fixture()?;
    for n in 1..=1024u128 {
        registry.connection.execute(
            "INSERT INTO index_operation_receipts VALUES(?1,'fixture','saved',1,x'7b7d')",
            [Incarnation::from_bytes(n.to_be_bytes()).to_string()],
        )?;
    }
    assert!(registry.reserve_index_setup(&request).is_err());
    assert!(!registry.is_registered(request.registration.binding)?);
    assert_eq!(
        registry
            .connection
            .query_row("SELECT count(*) FROM index_definitions", [], |row| row
                .get::<_, i64>(0))?,
        0
    );
    no_work(&registry)?;
    Ok(())
}

#[test]
fn index_capacity_failure_rolls_back_accepted_receipt_and_legacy_registration() -> Result<()> {
    let (_temp, mut registry, request) = fixture()?;
    for n in 1..=1024u128 {
        let index = IndexId::from_identity(Incarnation::from_bytes(n.to_be_bytes()));
        let registration = ProjectRegistration::new(
            format!("/fictional/source-{n}"),
            format!("/fictional/data-{n}"),
            "fixture".into(),
        )?;
        registry.connection.execute("INSERT INTO index_definitions VALUES(?1,?2,NULL,?3,?4,'collections-1.4','fixture','fixture',1,1,0,NULL,0,'pending_metadata')",params![index.to_string(),registration.binding.to_string(),registration.root,registration.data_root])?;
    }
    assert!(registry.reserve_index_setup(&request).is_err());
    assert!(!registry.is_registered(request.registration.binding)?);
    assert!(
        registry
            .index_setup_receipt(request.caller, &request.key)?
            .is_none()
    );
    assert_eq!(
        registry.connection.query_row(
            "SELECT count(*) FROM index_operation_receipts",
            [],
            |row| row.get::<_, i64>(0)
        )?,
        0
    );
    no_work(&registry)?;
    Ok(())
}

#[test]
fn pending_native_fence_blocks_new_setup_stages_but_not_exact_receipt_replay() -> Result<()> {
    let (_temp, mut registry, request) = fixture()?;
    let reserved = registry.reserve_index_setup(&request)?;
    let id = Incarnation::from_bytes([79; 16]);
    registry.connection.execute("INSERT INTO index_operation_receipts VALUES(?1,'catalog_management_fenced','prepared',1,x'7b7d')",[id.to_string()])?;
    assert_eq!(registry.reserve_index_setup(&request)?, reserved);
    let proof = native(&reserved, reserved.catalog_revision)?;
    assert!(
        registry
            .record_index_preparation(
                request.caller,
                &request.key,
                reserved.request_digest,
                &proof
            )
            .is_err()
    );
    no_work(&registry)?;
    registry.connection.execute(
        "DELETE FROM index_operation_receipts WHERE id=?1",
        [id.to_string()],
    )?;
    let prepared = registry.record_index_preparation(
        request.caller,
        &request.key,
        reserved.request_digest,
        &proof,
    )?;
    registry.connection.execute("INSERT INTO index_operation_receipts VALUES(?1,'catalog_management_fenced','prepared',1,x'7b7d')",[id.to_string()])?;
    assert!(
        registry
            .complete_index_setup(
                request.caller,
                &request.key,
                reserved.request_digest,
                &completion(&prepared, prepared.catalog_revision),
                None
            )
            .is_err()
    );
    no_work(&registry)?;
    Ok(())
}

#[test]
fn terminal_receipt_budget_is_reserved_before_setup_acceptance() -> Result<()> {
    let (temp, mut registry, mut request) = fixture()?;
    let base = temp.path().canonicalize()?;
    let first_extra = request.sources.len();
    for n in 0..5 {
        request.sources.push(SetupSource {
            canonical_path: base.join(format!("budget-{n}")).to_str().unwrap().into(),
            aliases: vec![format!("budget{n}")],
            owner: false,
        });
    }
    // Real temp-root length and Windows JSON escaping are variable. Pad the
    // measured encoding, distributing ASCII bytes within each path's real
    // 4096-byte allowance instead of assuming five fixed long paths fit.
    for source in first_extra..request.sources.len() {
        let length = serde_json::to_vec(&request)?.len();
        assert!(
            length <= 15800,
            "short fixture paths already exceed the target"
        );
        let capacity = 4096usize
            .checked_sub(request.sources[source].canonical_path.len())
            .unwrap();
        let padding = (15800 - length).min(capacity);
        request.sources[source]
            .canonical_path
            .push_str(&"p".repeat(padding));
    }
    assert_eq!(serde_json::to_vec(&request)?.len(), 15800);
    request.validate()?;
    assert!(serde_json::to_vec(&request)?.len() < MAX_RECEIPT_BYTES);
    // Even the earliest valid Ready shape exceeds the durable receipt budget;
    // the native worst-revision reservation therefore cannot safely accept it.
    let prepared_digest = Sha256Digest::from_bytes([255; 32]);
    let terminal = IndexSetupReceipt {
        legacy_adoption: None,
        generated_files: None,
        schema: 1,
        operation_id: catalog_operation_id(request.caller, &request.key)?,
        request: request.clone(),
        request_digest: request.identity()?,
        index_id: setup_index_id(&request)?,
        source_ids: setup_source_ids(&request)?,
        stage: SetupStage::Ready,
        catalog_revision: CatalogRevision::INITIAL.next()?.next()?,
        source_revision: CatalogRevision::INITIAL.next()?,
        preparation: Some(PreparationEvidence {
            legacy_adoption: None,
            digest: prepared_digest,
            storage_identity: prepared_digest,
            source_configuration_digest: prepared_digest,
            review: SetupPreparationReview {
                expected_catalog_revision: CatalogRevision::INITIAL.next()?,
                expected_source_revision: CatalogRevision::INITIAL,
            },
        }),
        completion: Some(SetupCompletion {
            legacy_adoption: None,
            prepared_digest,
            expected_catalog_revision: CatalogRevision::INITIAL.next()?,
            expected_source_revision: CatalogRevision::INITIAL,
            exclusions: None,
        }),
    };
    assert!(serde_json::to_vec(&terminal)?.len() > MAX_RECEIPT_BYTES);
    let before = registry.connection.total_changes();
    let revision = registry.catalog_state()?.unwrap().revision;
    let error = registry.reserve_index_setup(&request).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("catalog JSON byte budget exceeded"),
        "unexpected setup refusal: {error:#}"
    );
    assert!(!registry.is_registered(request.registration.binding)?);
    assert!(
        registry
            .index_setup_receipt(request.caller, &request.key)?
            .is_none()
    );
    no_work(&registry)?;
    let counts: (i64, i64, i64, i64) = registry.connection.query_row(
        "SELECT (SELECT count(*) FROM projects),(SELECT count(*) FROM index_definitions),(SELECT count(*) FROM index_sources),(SELECT count(*) FROM index_operation_receipts)",
        [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    assert_eq!(counts, (0, 0, 0, 0));
    assert_eq!(registry.connection.total_changes(), before);
    assert_eq!(registry.catalog_state()?.unwrap().revision, revision);
    assert!(!Path::new(&request.registration.data_root).exists());
    let mut json = serde_json::to_value(&request)?;
    json["prepared"] = serde_json::json!(true);
    assert!(
        serde_json::from_value::<IndexSetupRequest>(json).is_err(),
        "frontend preparation assertions are not accepted"
    );
    Ok(())
}

#[test]
fn unsupported_native_alias_shapes_refuse_before_any_setup_reservation() -> Result<()> {
    let (_temp, mut registry, request) = fixture()?;
    let before = registry.connection.total_changes();
    let revision = registry.catalog_state()?.unwrap().revision;
    for primary in [true, false] {
        let mut unsupported = request.clone();
        if primary {
            unsupported.sources[0].aliases.push("primary_alias".into());
        } else {
            unsupported.sources[1].aliases.push("second_alias".into());
        }
        assert!(registry.reserve_index_setup(&unsupported).is_err());
        assert!(!registry.is_registered(request.registration.binding)?);
        assert!(
            registry
                .index_setup_receipt(request.caller, &request.key)?
                .is_none()
        );
        assert_eq!(registry.catalog_state()?.unwrap().revision, revision);
        let counts:(i64,i64,i64)=registry.connection.query_row("SELECT (SELECT count(*) FROM index_definitions),(SELECT count(*) FROM index_sources),(SELECT count(*) FROM index_operation_receipts)",[],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?)))?;
        assert_eq!(counts, (0, 0, 0));
        no_work(&registry)?;
        assert!(!Path::new(&request.registration.data_root).exists());
    }
    assert_eq!(registry.connection.total_changes(), before);
    Ok(())
}

/// A folder is read by itself. A group of the same name beside it would make the
/// plain name ambiguous right after the folder is added.
#[test]
fn setup_leaves_the_folder_and_no_group() -> Result<()> {
    let (_temp, mut registry, request) = fixture()?;
    let reserved = registry.reserve_index_setup(&request)?;
    let prepared = registry.record_index_preparation(
        request.caller,
        &request.key,
        reserved.request_digest,
        &native(&reserved, reserved.catalog_revision)?,
    )?;
    let finish = completion(&prepared, prepared.catalog_revision);
    let state = |registry: &ServiceRegistry| -> Result<(i64, i64, i64, i64, u64)> {
        let counts = registry.connection.query_row(
            "SELECT (SELECT count(*) FROM index_definitions WHERE source_import_state='complete'),(SELECT count(*) FROM query_projects),(SELECT count(*) FROM group_rules),(SELECT count(*) FROM service_jobs)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        let revision = registry.catalog_state()?.context("catalog")?.revision.get();
        Ok((counts.0, counts.1, counts.2, counts.3, revision))
    };
    let complete = |registry: &mut ServiceRegistry| {
        registry.complete_index_setup(
            request.caller,
            &request.key,
            reserved.request_digest,
            &finish,
            None,
        )
    };
    let ready = complete(&mut registry)?;
    assert_eq!(ready.stage, SetupStage::Ready);
    let after = state(&registry)?;
    assert_eq!((after.0, after.1, after.2), (1, 0, 0));
    // An exact retry answers the completed receipt and changes nothing.
    assert_eq!(complete(&mut registry)?, ready);
    assert_eq!(state(&registry)?, after);
    Ok(())
}

/// The folder becomes ready together with its policy. Until the policy job is
/// done, no other job of the folder can be claimed, so no excluded file is read.
#[test]
fn setup_with_exclusions_admits_its_policy_before_any_index_job() -> Result<()> {
    use airk_core::{
        catalog_source_change::source_job_id,
        index_catalog::PathScope,
        service::{JobKind, JobState},
    };

    let (_temp, mut registry, mut request) = fixture()?;
    let source = request.registration.root.clone();
    request.exclusions = vec![SetupExclusion {
        source: source.clone(),
        kind: PathScope::Subtree,
        path: "private".into(),
        size: None,
    }];
    let binding = request.registration.binding;
    let reserved = registry.reserve_index_setup(&request)?;
    no_work(&registry)?;
    let prepared = registry.record_index_preparation(
        request.caller,
        &request.key,
        reserved.request_digest,
        &native(&reserved, reserved.catalog_revision)?,
    )?;
    let configuration = reserved
        .policy_configuration(
            Incarnation::from_bytes([80; 16]),
            Sha256Digest::from_bytes([81; 32]),
        )?
        .context("policy configuration")?;
    let work = ConfigurationWork {
        engine: Sha256Digest::from_bytes([82; 32]),
        request: configuration,
    };
    let policy = reserved.policy()?.context("policy")?;
    let job = source_job_id(binding, request.caller, &request.key)?;
    let mut finish = completion(&prepared, prepared.catalog_revision);

    // Neither half may be missing, and the job is the one of this setup.
    let refused = |registry: &mut ServiceRegistry, finish: &SetupCompletion, work| {
        let error = registry
            .complete_index_setup(
                request.caller,
                &request.key,
                reserved.request_digest,
                finish,
                work,
            )
            .expect_err("an incomplete exclusion admission is refused");
        assert!(registry.index_setup_pending(binding).unwrap(), "{error:#}");
    };
    refused(&mut registry, &finish, Some(&work));
    finish.exclusions = Some(SetupPolicyAdmission {
        job,
        policy_digest: policy.identity()?,
    });
    refused(&mut registry, &finish, None);
    let mut foreign = work.clone();
    let airk_core::service_configuration::ProjectConfiguration::ApplySourcePolicy {
        policy: changed,
        ..
    } = &mut foreign.request.configuration
    else {
        anyhow::bail!("policy work");
    };
    changed.denies[0].path = "public".into();
    refused(&mut registry, &finish, Some(&foreign));
    no_work(&registry)?;

    let ready = registry.complete_index_setup(
        request.caller,
        &request.key,
        reserved.request_digest,
        &finish,
        Some(&work),
    )?;
    assert_eq!(ready.stage, SetupStage::Ready);
    assert_eq!(
        serde_json::to_value(&ready)?["completion"]["exclusions"],
        serde_json::json!({"job": job, "policy_digest": policy.identity()?})
    );
    let index = super::super::operations::index_record(&registry.connection, ready.index_id)?;
    let reference = index.policy.context("the index names its policy")?;
    assert_eq!(
        (reference.epoch, reference.digest),
        (CatalogRevision::INITIAL, policy.identity()?)
    );
    let status = registry
        .catalog_policy_status(ready.index_id)?
        .context("policy status")?;
    assert_eq!((status.job, status.application), (job, None));
    assert_eq!(status.operation_id, ready.operation_id);
    assert!(super::super::policy::require_claim(
        &registry.connection,
        job
    )?);

    // Indexing is due, and it is not admitted before the policy is applied.
    assert!(registry.due_background_jobs(None, 8)?.is_empty());
    let revision: i64 = registry.connection.query_row(
        "SELECT revision FROM service_background WHERE project=?1",
        [binding.to_string()],
        |row| row.get(0),
    )?;
    let error = registry
        .enqueue_background_job(
            binding,
            u64::try_from(revision)?,
            Incarnation::from_bytes([90; 16]),
            Incarnation::from_bytes([91; 16]),
        )
        .expect_err("no index job before the policy is applied");
    assert!(
        format!("{error:#}").contains("source policy removal remains pending"),
        "{error:#}"
    );
    assert!(registry.has_background_work()?);
    let eligible = |registry: &ServiceRegistry| -> Result<Vec<String>> {
        let mut statement = registry.connection.prepare(&format!(
            "SELECT j.id FROM service_jobs j WHERE j.state='pending' AND {}",
            super::super::policy::JOB_ELIGIBILITY
        ))?;
        let rows = statement
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    };
    assert_eq!(eligible(&registry)?, [job.to_string()]);
    let record = super::super::super::jobs::record(&registry.connection, job)?;
    assert_eq!(
        (record.kind, record.state, record.project),
        (JobKind::Configure, JobState::Pending, binding)
    );

    // An exact retry answers the completed receipt and queues nothing more.
    assert_eq!(
        registry.complete_index_setup(
            request.caller,
            &request.key,
            reserved.request_digest,
            &finish,
            Some(&work),
        )?,
        ready
    );
    let jobs: i64 =
        registry
            .connection
            .query_row("SELECT count(*) FROM service_jobs", [], |row| row.get(0))?;
    assert_eq!(jobs, 1);
    Ok(())
}

#[test]
fn clean_break_first_index_waits_for_an_explicit_review_without_enabling_watch() -> Result<()> {
    let (_temp, mut registry, mut request) = fixture()?;
    request.setup_watch = false;
    let source = Path::new(&request.registration.root).join("original.txt");
    std::fs::write(&source, b"unchanged source")?;
    no_work(&registry)?;
    let reserved = registry.reserve_index_setup(&request)?;
    no_work(&registry)?;
    let prepared = registry.record_index_preparation(
        request.caller,
        &request.key,
        reserved.request_digest,
        &native(&reserved, reserved.catalog_revision)?,
    )?;
    no_work(&registry)?;
    let ready = registry.complete_index_setup(
        request.caller,
        &request.key,
        reserved.request_digest,
        &completion(&prepared, prepared.catalog_revision),
        None,
    )?;
    assert_eq!(ready.stage, SetupStage::Ready);
    let scheduled: (bool, bool, i64) = registry.connection.query_row(
        "SELECT service_background.source_pending, service_watch.enabled, service_watch.requested
         FROM service_background JOIN service_watch USING(project)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(scheduled, (true, false, 0));
    assert_eq!(std::fs::read(source)?, b"unchanged source");
    Ok(())
}

fn publication_index(
    opened: bool,
) -> Result<(tempfile::TempDir, ServiceRegistry, IndexSetupReceipt)> {
    use crate::service::{collection::Collection, data_scope};

    let (temp, mut registry, mut request) = fixture()?;
    // Use the shared activated-catalog fixture with authority 1.
    let promotion = registry.connection.unchecked_transaction()?;
    promotion.execute(
        "UPDATE index_catalog_meta SET authority_contract=1,revision=revision+1 WHERE id=1 AND authority_contract=0",
        [],
    )?;
    promotion.commit()?;
    request.expected_catalog_revision = registry.catalog_state()?.unwrap().revision;

    let reserved = registry.reserve_index_setup(&request)?;
    let backing = &reserved.request.registration;
    data_scope::bind(
        Path::new(&backing.data_root),
        &registry.root,
        request.key.namespace,
    )?;
    let incarnation = Incarnation::from_bytes([201; 16]);
    let collection = Collection::initialize(
        Path::new(&backing.data_root),
        &backing.root,
        &backing.collection,
        incarnation,
    )?;
    let scope = crate::current::CurrentScope {
        root: backing.root.clone(),
        collection: backing.collection.clone(),
        incarnation,
    };
    let configuration = crate::current::collection::CollectionConfiguration {
        retained_profile: None,
        source_policy_digest: None,
        generated_files_digest: None,
        roots: Default::default(),
        extractor_version: "fixture/1".into(),
        extraction_policy_digest: Sha256Digest::from_bytes([201; 32]),
        index_detail: airk_core::extraction::IndexDetail::Balanced,
        vector_selection: Default::default(),
        model: None,
    };
    if opened {
        collection.with_selected_writer(|store, writer| {
            store.plain_create(writer, &scope, &configuration)
        })?;
    }
    let prepared = registry.record_index_preparation(
        request.caller,
        &request.key,
        reserved.request_digest,
        &native(&reserved, reserved.catalog_revision)?,
    )?;
    let ready = registry.complete_index_setup(
        request.caller,
        &request.key,
        reserved.request_digest,
        &completion(&prepared, prepared.catalog_revision),
        None,
    )?;
    Ok((temp, registry, ready))
}

#[test]
fn checkpoint_busy_retained_index_names_the_locked_index_and_preserves_the_cause() -> Result<()> {
    use crate::service::registry::checkpoint;

    let (_temp, registry, ready) = publication_index(true)?;
    let backing = &ready.request.registration;
    let collection = Path::new(&backing.data_root)
        .join("collections-1.4")
        .join(&backing.collection);
    let hold = crate::service::acquire_existing_file(&collection, "manifest.lock")?;
    let error = checkpoint::inspect_recoverable_publications(&registry.root).unwrap_err();
    assert!(checkpoint::is_read_contention(&error), "{error:#}");
    assert_eq!(
        checkpoint::busy_retained_index(&error),
        Some(ready.request.name.as_str())
    );
    let message = format!("{error:#}");
    assert!(
        !message.contains("restore") && !message.contains("airk folder remove"),
        "{message}"
    );
    drop(hold);
    checkpoint::inspect_recoverable_publications(&registry.root)?;
    Ok(())
}

#[test]
fn retained_publications_accept_retired_index_with_exclusion_leftovers() -> Result<()> {
    use crate::service::registry::checkpoint::{self, PublicationState};
    use airk_core::{
        catalog_fences::{FencePlan, FencePreparation, WorkerDrainObligation},
        catalog_management::{CatalogOperation, CatalogRequest},
        catalog_source_change::IndexRetirementReason,
        index_catalog::{DenyId, PathScope, ScopeAtom},
        service_configuration::{ConfigurationRequest, ProjectConfiguration},
        source_policy::{PolicyChange, SourcePolicy},
    };

    let (_temp, mut registry, ready) = publication_index(true)?;
    let index = ready.index_id;
    let backing = ready.request.registration;
    let data = Path::new(&backing.data_root);
    let directory = data.join("collections-1.4").join(&backing.collection);
    let source = Path::new(&backing.root).join("private.rs");
    std::fs::write(&source, "pub struct Private;\n")?;
    let definition = super::super::operations::index_record(&registry.connection, index)?;
    let roots = super::super::policy::source_roots(&registry.connection, index)?;
    let selector = ScopeAtom {
        source_root_id: roots.iter().find(|root| root.owner).unwrap().id,
        kind: PathScope::Exact,
        path: "private.rs".into(),
    };
    let rule_id = DenyId::from_identity(Incarnation::from_bytes([202; 16]));
    let policy = SourcePolicy::initial_trim(&definition, roots, rule_id, selector.clone())?;
    let caller = ready.request.caller;
    let request = |registry: &mut ServiceRegistry, nonce, operation| -> Result<CatalogRequest> {
        let (namespace, epoch) = registry.request_epoch()?;
        Ok(CatalogRequest {
            caller,
            key: RequestKey {
                namespace,
                epoch,
                nonce: Incarnation::from_bytes([nonce; 16]),
            },
            expected_catalog_revision: registry.catalog_state()?.unwrap().revision,
            operation,
        })
    };
    let apply = |registry: &mut ServiceRegistry, request: &CatalogRequest| -> Result<()> {
        let digest = registry.catalog_preview(request)?.identity()?;
        let plan = FencePlan::new(Incarnation::from_bytes([203; 16]), 1, vec![])?
            .with_worker_obligation(WorkerDrainObligation {
                index_id: index,
                backing: backing.binding,
                workers: vec![],
                providers: vec![],
            })?;
        let FencePreparation::Prepared(intent) =
            registry.catalog_prepare_fence(request, digest, &plan)?
        else {
            anyhow::bail!("fresh fixture fence required");
        };
        registry.catalog_record_fence_confirmations(
            caller,
            &request.key,
            intent.prepared_digest,
            &[],
        )?;
        registry.catalog_apply_fenced(request, digest, intent.prepared_digest)?;
        Ok(())
    };
    let (namespace, epoch) = registry.request_epoch()?;
    let key = RequestKey {
        namespace,
        epoch,
        nonce: Incarnation::from_bytes([204; 16]),
    };
    let trim = request(
        &mut registry,
        204,
        CatalogOperation::ChangeIndexPolicy {
            id: index,
            expected_source_revision: definition.source_revision,
            expected_policy_epoch: 0,
            expected_policy_digest: None,
            change: PolicyChange::Trim { rule_id, selector },
            engine_identity: Sha256Digest::from_bytes([205; 32]),
            configuration: Box::new(ConfigurationRequest {
                prepare: false,
                incarnation: namespace,
                settings: backing.binding,
                configuration: ProjectConfiguration::ApplySourcePolicy {
                    policy: Box::new(policy),
                    operation_id: catalog_operation_id(caller, &key)?,
                },
            }),
        },
    )?;
    apply(&mut registry, &trim)?;
    let definition = super::super::operations::index_record(&registry.connection, index)?;
    let retirement = request(
        &mut registry,
        206,
        CatalogOperation::RetireIndex {
            id: index,
            expected_definition_revision: definition.definition_revision,
            expected_source_revision: definition.source_revision,
            reason: IndexRetirementReason::Explicit,
        },
    )?;
    apply(&mut registry, &retirement)?;
    assert!(!registry.is_registered(backing.binding)?);
    assert!(registry.pending_project_removals(None, 1)?.is_empty());
    super::super::fixture::purge(&mut registry, index)?;
    assert!(!registry.pending_project_removals(None, 1)?.is_empty());
    assert!(directory.join("active.json").is_file());
    let unfinished = checkpoint::snapshot(&registry.root);
    checkpoint::verify_retained_publication_formats(&registry.root)?;

    for _ in 0..16 {
        if registry.purge_removed_project_turn(backing.binding)? {
            break;
        }
    }
    assert!(registry.project_removal_complete(backing.binding)?);
    assert!(!directory.join("active.json").try_exists()?);
    assert!(!directory.join("manifest.lock").try_exists()?);
    let files = ["service-owner.json", "source-policy.json"].map(|name| directory.join(name));
    let before = files.each_ref().map(std::fs::read);
    assert!(
        before
            .iter()
            .all(|result| result.as_ref().is_ok_and(|bytes| !bytes.is_empty()))
    );

    let compatible = checkpoint::verify_retained_publication_formats(&registry.root);
    let finished = checkpoint::snapshot(&registry.root);
    assert!(
        compatible.is_ok() && finished.is_ok(),
        "admission: {compatible:#?}; checkpoint: {finished:#?}"
    );
    for state in [unfinished?, finished?] {
        assert!(state.project_bindings.contains(&backing.binding));
        let row = state
            .publications
            .iter()
            .find(|row| row.binding == backing.binding)
            .unwrap();
        assert!(!row.registered);
        assert!(matches!(
            row.publication,
            PublicationState::UnavailableStorage
        ));
    }
    for (path, bytes) in files.iter().zip(before) {
        assert_eq!(std::fs::read(path)?, bytes?);
    }
    assert_eq!(std::fs::read_to_string(source)?, "pub struct Private;\n");
    Ok(())
}

#[test]
fn retained_publications_refuse_and_name_an_active_index_with_missing_manifest() -> Result<()> {
    use crate::service::registry::checkpoint;

    let (_temp, registry, ready) = publication_index(true)?;
    checkpoint::verify_retained_publication_formats(&registry.root)?;
    let backing = ready.request.registration;
    let directory = Path::new(&backing.data_root)
        .join("collections-1.4")
        .join(backing.collection);
    std::fs::remove_file(directory.join("active.json"))?;
    let error = checkpoint::verify_retained_publication_formats(&registry.root).unwrap_err();
    assert!(
        format!("{error:#}").contains(&ready.request.name),
        "{error:#}"
    );
    assert!(!directory.join("active.json").try_exists()?);
    Ok(())
}

#[test]
fn kept_publications_list_an_index_in_an_older_format_and_refuse_damage() -> Result<()> {
    use crate::{index::IncompatibleIndex, service::registry::checkpoint};

    fn database(folder: &Path) -> Result<Option<std::path::PathBuf>> {
        for entry in std::fs::read_dir(folder)? {
            let path = entry?.path();
            if path.ends_with(crate::index::DATABASE_FILE) {
                return Ok(Some(path));
            }
            if path.is_dir()
                && let Some(found) = database(&path)?
            {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }
    for (change, old) in [
        ("another schema", true),
        ("the first publication file", true),
        ("no database", false),
    ] {
        let (_temp, registry, ready) = publication_index(true)?;
        let backing = ready.request.registration;
        let directory = Path::new(&backing.data_root)
            .join("collections-1.4")
            .join(&backing.collection);
        let current = checkpoint::inspect_kept_publications(&registry.root)?;
        assert!(current.old_format.is_empty() && current.unavailable.is_empty());

        let database = database(&directory)?.context("the fixture has no index database")?;
        match change {
            "another schema" => {
                Connection::open(&database)?.pragma_update(None, "user_version", 4)?
            }
            "the first publication file" => {
                std::fs::rename(&database, database.with_file_name("current.sqlite3"))?;
            }
            _ => std::fs::write(&database, b"no database at all")?,
        }
        // An upgrade still refuses every one of them.
        let refused = checkpoint::verify_retained_publication_formats(&registry.root).unwrap_err();
        assert_eq!(
            refused.is::<IncompatibleIndex>(),
            old,
            "{change}: {refused:#}"
        );
        let kept = checkpoint::inspect_kept_publications(&registry.root);
        if old {
            assert_eq!(
                kept?.old_format,
                [checkpoint::OldPublication {
                    name: ready.request.name,
                    binding: backing.binding,
                }],
                "{change}"
            );
        } else {
            assert!(!kept.unwrap_err().is::<IncompatibleIndex>(), "{change}");
        }
    }
    Ok(())
}

#[test]
fn inspect_recoverable_publications_lists_corrupt_and_refuses_future_schema() -> Result<()> {
    use crate::{index::IncompatibleIndex, service::registry::checkpoint};

    // 1. Corrupt SQLite file -> listed in unreadable (while strict readers still refuse).
    {
        let (_temp, registry, ready) = publication_index(true)?;
        let backing = ready.request.registration;
        let directory = Path::new(&backing.data_root)
            .join("collections-1.4")
            .join(&backing.collection);
        let mut db = None;
        for entry in std::fs::read_dir(directory.join("incarnations"))? {
            let candidate = entry?.path().join(crate::index::DATABASE_FILE);
            if candidate.is_file() {
                db = Some(candidate);
                break;
            }
        }
        let db = db.context("fixture index database missing")?;
        std::fs::write(&db, b"not a valid sqlite database at all")?;

        assert!(checkpoint::verify_retained_publication_formats(&registry.root).is_err());
        assert!(checkpoint::inspect_kept_publications(&registry.root).is_err());
        let found = checkpoint::inspect_recoverable_publications(&registry.root)?;
        assert_eq!(found.unreadable.len(), 1);
        assert_eq!(found.unreadable[0].name, ready.request.name);
        assert_eq!(found.unreadable[0].binding, backing.binding);
    }

    // 2. Future schema (user_version = 32767) -> STILL refuses with IncompatibleIndex!
    {
        let (_temp, registry, ready) = publication_index(true)?;
        let backing = ready.request.registration;
        let directory = Path::new(&backing.data_root)
            .join("collections-1.4")
            .join(&backing.collection);
        let mut db = None;
        for entry in std::fs::read_dir(directory.join("incarnations"))? {
            let candidate = entry?.path().join(crate::index::DATABASE_FILE);
            if candidate.is_file() {
                db = Some(candidate);
                break;
            }
        }
        let db = db.context("fixture index database missing")?;
        Connection::open(&db)?.pragma_update(None, "user_version", 32767)?;
        let err = checkpoint::inspect_recoverable_publications(&registry.root).unwrap_err();
        assert!(
            err.is::<IncompatibleIndex>(),
            "future schema must still refuse with IncompatibleIndex: {err:#}"
        );
    }
    Ok(())
}

fn setup_two_publications() -> Result<(
    tempfile::TempDir,
    ServiceRegistry,
    IndexSetupReceipt,
    std::path::PathBuf,
    std::path::PathBuf,
    Vec<u8>,
)> {
    use crate::service::collection::Collection;

    let (temp, mut registry, ready_a) = publication_index(true)?;
    let caller = Incarnation::from_bytes([17; 16]);
    let (namespace, epoch) = registry.request_epoch()?;
    let source_b = temp.path().canonicalize()?.join("source-healthy");
    std::fs::create_dir_all(&source_b)?;
    let source_b_str = source_b.to_str().context("utf-8 source_b")?.to_owned();
    let data_root = ready_a.request.registration.data_root.clone();
    let req_b = IndexSetupRequest {
        caller,
        key: RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([18; 16]),
        },
        expected_catalog_revision: registry.catalog_state()?.context("catalog")?.revision,
        name: "healthy-sibling".into(),
        moves: None,
        generated_files: None,
        registration: ProjectRegistration::new(
            source_b_str.clone(),
            data_root.clone(),
            "healthy-sibling".into(),
        )?,
        sources: vec![SetupSource {
            canonical_path: source_b_str,
            aliases: vec![],
            owner: true,
        }],
        setup_watch: false,
        exclusions: vec![],
    };
    let reserved = registry.reserve_index_setup(&req_b)?;
    let prepared = registry.record_index_preparation(
        req_b.caller,
        &req_b.key,
        reserved.request_digest,
        &native(&reserved, reserved.catalog_revision)?,
    )?;
    let ready_b = registry.complete_index_setup(
        req_b.caller,
        &req_b.key,
        reserved.request_digest,
        &completion(&prepared, prepared.catalog_revision),
        None,
    )?;
    let inc_b = Incarnation::from_bytes([19; 16]);
    let col_b = Collection::initialize(
        Path::new(&data_root),
        &ready_b.request.registration.root,
        &ready_b.request.registration.collection,
        inc_b,
    )?;
    let scope_b = crate::current::CurrentScope {
        root: ready_b.request.registration.root.clone(),
        collection: ready_b.request.registration.collection.clone(),
        incarnation: inc_b,
    };
    let config_b = crate::current::collection::CollectionConfiguration {
        retained_profile: None,
        source_policy_digest: None,
        generated_files_digest: None,
        roots: Default::default(),
        extractor_version: "fixture/1".into(),
        extraction_policy_digest: Sha256Digest::from_bytes([202; 32]),
        index_detail: airk_core::extraction::IndexDetail::Balanced,
        vector_selection: Default::default(),
        model: None,
    };
    col_b.with_selected_writer(|store, writer| store.plain_create(writer, &scope_b, &config_b))?;
    let store_b = col_b.selected_store()?;
    let healthy_db = store_b.directory().join(crate::index::DATABASE_FILE);
    let healthy_bytes = std::fs::read(&healthy_db)?;
    let target_dir = Path::new(&data_root)
        .join("collections-1.4")
        .join(&ready_a.request.registration.collection);
    Ok((
        temp,
        registry,
        ready_a,
        target_dir,
        healthy_db,
        healthy_bytes,
    ))
}

#[test]
fn inspect_recoverable_publications_point4_typed_damage_and_refusals() -> Result<()> {
    use crate::service::registry::checkpoint;
    let setup_pair = setup_two_publications;

    // 1. active.json empty, truncated, or invalid JSON -> damage (listed in unreadable), healthy sibling untouched.
    for (label, bad_bytes) in [
        ("empty", b"".as_slice()),
        ("truncated", b"{\"version\":140".as_slice()),
        ("invalid_json", b"not json at all".as_slice()),
    ] {
        let (_temp, registry, ready_a, target_dir, healthy_db, healthy_bytes) = setup_pair()?;
        std::fs::write(target_dir.join("active.json"), bad_bytes)?;
        let found = checkpoint::inspect_recoverable_publications(&registry.root)
            .with_context(|| format!("{label} active.json should classify as unreadable"))?;
        assert_eq!(found.unreadable.len(), 1, "{label}");
        assert_eq!(found.unreadable[0].name, ready_a.request.name, "{label}");
        assert!(
            found.unavailable.is_empty() && found.old_format.is_empty(),
            "{label}"
        );
        assert_eq!(
            std::fs::read(&healthy_db)?,
            healthy_bytes,
            "{label}: healthy sibling bytes changed"
        );
    }

    // 2. active.json valid JSON that this build does not understand -> REFUSE, healthy sibling untouched.
    for (label, make_json) in [
        (
            "unknown_version_json",
            Box::new(|_orig: &str| br#"{"version":999,"future_feature":true}"#.to_vec())
                as Box<dyn Fn(&str) -> Vec<u8>>,
        ),
        (
            "unknown_extra_field_json",
            Box::new(|orig: &str| {
                let mut value: serde_json::Value = serde_json::from_str(orig).unwrap();
                value
                    .as_object_mut()
                    .unwrap()
                    .insert("future_field".into(), serde_json::Value::Bool(true));
                serde_json::to_vec(&value).unwrap()
            }) as Box<dyn Fn(&str) -> Vec<u8>>,
        ),
    ] {
        let (_temp, registry, _ready_a, target_dir, healthy_db, healthy_bytes) = setup_pair()?;
        let orig = std::fs::read_to_string(target_dir.join("active.json"))?;
        std::fs::write(target_dir.join("active.json"), make_json(&orig))?;
        let err = checkpoint::inspect_recoverable_publications(&registry.root).expect_err(
            &format!("{label}: valid unknown JSON active.json must refuse"),
        );
        assert!(
            !crate::index::is_corrupt_index_error(&err),
            "{label}: must not classify valid unknown JSON as CorruptIndex: {err:#}"
        );
        assert_eq!(
            std::fs::read(&healthy_db)?,
            healthy_bytes,
            "{label}: healthy sibling bytes changed"
        );
    }

    // 3. Unparseable adoption receipt in service registry -> REFUSE (names adoption receipt), healthy sibling untouched.
    {
        let (_temp, registry, ready_a, _target_dir, healthy_db, healthy_bytes) = setup_pair()?;
        registry.connection.execute(
            "UPDATE index_definitions SET source_import_state='pending_metadata' WHERE id=?1",
            [ready_a.index_id.to_string()],
        )?;
        // Valid JSON wrapper that matches json_extract but fails IndexSetupReceipt deserialization.
        let unparseable_receipt = format!(
            "{{\"request\":{{\"registration\":{{\"binding\":\"{}\"}}}},\"stage\":\"prepared\",\"unexpected\":1}}",
            ready_a.request.registration.binding
        );
        registry.connection.execute(
            "INSERT INTO index_operation_receipts VALUES(?1,?2,'prepared',1,?3)",
            rusqlite::params![
                Incarnation::from_bytes([91; 16]).to_string(),
                KIND,
                unparseable_receipt.as_bytes(),
            ],
        )?;
        let err = checkpoint::inspect_recoverable_publications(&registry.root)
            .expect_err("unparseable adoption receipt must refuse inspection");
        assert!(
            format!("{err:#}").contains("adoption receipt"),
            "error must name adoption receipt: {err:#}"
        );
        assert_eq!(std::fs::read(&healthy_db)?, healthy_bytes);
    }

    // 4. Service registry SQL/table error -> REFUSE (never index damage), healthy sibling untouched.
    {
        let (_temp, registry, _ready_a, _target_dir, healthy_db, healthy_bytes) = setup_pair()?;
        registry
            .connection
            .execute("DROP TABLE index_operation_receipts", [])?;
        registry.connection.execute(
            "UPDATE index_definitions SET source_import_state='pending_metadata'",
            [],
        )?;
        let err = checkpoint::inspect_recoverable_publications(&registry.root)
            .expect_err("service registry error must refuse inspection");
        assert!(
            !crate::index::is_corrupt_index_error(&err),
            "registry error must never classify as CorruptIndex: {err:#}"
        );
        assert_eq!(std::fs::read(&healthy_db)?, healthy_bytes);
    }

    // 5. Empty 0-byte index.sqlite3 -> damage (listed in unreadable), healthy sibling untouched.
    {
        let (_temp, registry, ready_a, target_dir, healthy_db, healthy_bytes) = setup_pair()?;
        let mut db = None;
        for entry in std::fs::read_dir(target_dir.join("incarnations"))? {
            let candidate = entry?.path().join(crate::index::DATABASE_FILE);
            if candidate.is_file() {
                db = Some(candidate);
                break;
            }
        }
        std::fs::write(db.context("target db missing")?, b"")?;
        let found = checkpoint::inspect_recoverable_publications(&registry.root)?;
        assert_eq!(found.unreadable.len(), 1);
        assert_eq!(found.unreadable[0].name, ready_a.request.name);
        assert_eq!(std::fs::read(&healthy_db)?, healthy_bytes);
    }

    Ok(())
}

#[test]
fn inspect_recoverable_publications_deleted_database_and_incarnation_slot() -> Result<()> {
    use crate::service::registry::checkpoint;

    let setup_finished = || -> Result<_> {
        let (temp, registry, ready_a, target_dir, healthy_db, healthy_bytes) =
            setup_two_publications()?;
        crate::service::registry::background::set(
            &registry.connection,
            ready_a.request.registration.binding,
            false,
        )?;
        assert!(!registry.project_setup_pending(ready_a.request.registration.binding)?);
        Ok((
            temp,
            registry,
            ready_a,
            target_dir,
            healthy_db,
            healthy_bytes,
        ))
    };

    // 1. Finished build with index.sqlite3 deleted (both without and with leftover -wal/-shm):
    //    named in `unavailable`, healthy sibling keeps exact bytes.
    for with_sidecars in [false, true] {
        let (_temp, registry, ready_a, target_dir, healthy_db, healthy_bytes) = setup_finished()?;
        let mut slot_dir = None;
        for entry in std::fs::read_dir(target_dir.join("incarnations"))? {
            let dir = entry?.path();
            if dir.join(crate::index::DATABASE_FILE).is_file() {
                slot_dir = Some(dir);
                break;
            }
        }
        let slot_dir = slot_dir.context("active slot missing")?;
        std::fs::remove_file(slot_dir.join(crate::index::DATABASE_FILE))?;
        if with_sidecars {
            std::fs::write(slot_dir.join("index.sqlite3-wal"), b"stale wal bytes")?;
            std::fs::write(slot_dir.join("index.sqlite3-shm"), b"stale shm bytes")?;
        }
        let found = checkpoint::inspect_recoverable_publications(&registry.root)?;
        assert_eq!(
            found.unavailable.len(),
            1,
            "with_sidecars={with_sidecars}: deleted index.sqlite3 after finished build must be unavailable: {found:?}"
        );
        assert_eq!(found.unavailable[0].name, ready_a.request.name);
        assert!(found.unreadable.is_empty());
        assert_eq!(std::fs::read(&healthy_db)?, healthy_bytes);
    }

    // 2. New index before its first build (`project_setup_pending == true`, collection folder +
    //    active.json present, index.sqlite3 absent, with and without -wal/-shm): stays Empty,
    //    NOT reported as unavailable or unreadable, healthy sibling keeps exact bytes.
    for with_sidecars in [false, true] {
        let (_temp, registry, ready_a, target_dir, healthy_db, healthy_bytes) =
            setup_two_publications()?;
        let mut slot_dir = None;
        for entry in std::fs::read_dir(target_dir.join("incarnations"))? {
            let dir = entry?.path();
            if dir.join(crate::index::DATABASE_FILE).is_file() {
                slot_dir = Some(dir);
                break;
            }
        }
        let slot_dir = slot_dir.context("active slot missing")?;
        std::fs::remove_file(slot_dir.join(crate::index::DATABASE_FILE))?;
        if with_sidecars {
            std::fs::write(slot_dir.join("index.sqlite3-wal"), b"stale wal bytes")?;
            std::fs::write(slot_dir.join("index.sqlite3-shm"), b"stale shm bytes")?;
        }
        crate::service::registry::background::set(
            &registry.connection,
            ready_a.request.registration.binding,
            true,
        )?;
        assert!(registry.project_setup_pending(ready_a.request.registration.binding)?);
        let found = checkpoint::inspect_recoverable_publications(&registry.root)?;
        assert!(
            found.unavailable.is_empty()
                && found.unreadable.is_empty()
                && found.old_format.is_empty(),
            "with_sidecars={with_sidecars}: unbuilt pending index must stay Empty: {found:?}"
        );
        assert_eq!(std::fs::read(&healthy_db)?, healthy_bytes);
        std::fs::remove_dir_all(&target_dir)?;
        let found = checkpoint::inspect_recoverable_publications(&registry.root)?;
        assert!(
            found.unavailable.is_empty() && found.unreadable.is_empty(),
            "{found:?}"
        );
        assert_eq!(std::fs::read(&healthy_db)?, healthy_bytes);
    }

    // 3. Deleted active `incarnations/<slot>` directory while `active.json` stays:
    //    named in `unreadable` (does NOT stop review), healthy sibling keeps exact bytes.
    {
        let (_temp, registry, ready_a, target_dir, healthy_db, healthy_bytes) = setup_finished()?;
        for entry in std::fs::read_dir(target_dir.join("incarnations"))? {
            std::fs::remove_dir_all(entry?.path())?;
        }
        let found = checkpoint::inspect_recoverable_publications(&registry.root)?;
        assert_eq!(
            found.unreadable.len(),
            1,
            "deleted active incarnation slot must be reported as unreadable: {found:?}"
        );
        assert_eq!(found.unreadable[0].name, ready_a.request.name);
        assert!(found.unavailable.is_empty());
        assert_eq!(std::fs::read(&healthy_db)?, healthy_bytes);
    }

    Ok(())
}

#[test]
fn failed_first_index_without_a_database_is_not_missing_setup_storage() -> Result<()> {
    use crate::service::{ProjectLease, registry::checkpoint};
    use airk_core::service::JobOutcome;

    for absent_collection in [false, true] {
        let (_temp, mut registry, ready) = publication_index(false)?;
        let backing = &ready.request.registration;
        let logical = Path::new(&backing.data_root)
            .join("collections-1.4")
            .join(&backing.collection);
        let before = checkpoint::inspect_recoverable_publications(&registry.root)?;
        assert!(
            before.unavailable.is_empty(),
            "ordinary first work is pending"
        );
        assert!(before.never_indexed.is_empty());
        let (due, revision) = registry.due_background_jobs(None, 4)?[0];
        assert_eq!(due, backing.binding);
        registry.configure_watch(due, false)?;
        let job = registry.enqueue_background_job(
            due,
            revision,
            Incarnation::from_bytes([211; 16]),
            Incarnation::from_bytes([212; 16]),
        )?;
        let mut lease = ProjectLease::acquire(&registry.root, due)?;
        registry.admit_worker(&mut lease)?;
        registry
            .claim_job_id(&lease, job.id)?
            .context("first source claim")?;
        registry.complete_job(
            &lease,
            job.id,
            JobOutcome::Failed {
                code: "source_unavailable".into(),
            },
        )?;
        drop(lease);
        assert!(!registry.project_setup_pending(due)?);
        assert!(!logical.join(".current-gates").exists());
        if absent_collection {
            std::fs::rename(&logical, logical.with_extension("offline"))?;
        } else {
            let slots = logical.join("incarnations");
            std::fs::create_dir_all(&slots)?;
            std::fs::write(slots.join(".DS_Store"), b"stray metadata")?;
        }
        let found = checkpoint::inspect_recoverable_publications(&registry.root)?;
        assert!(found.unreadable.is_empty(), "{found:?}");
        if absent_collection {
            assert!(found.never_indexed.is_empty());
            assert_eq!(found.unavailable.len(), 1);
            assert_eq!(found.unavailable[0].name, ready.request.name);
        } else {
            assert!(found.unavailable.is_empty(), "{found:?}");
            assert_eq!(found.never_indexed, [ready.request.name]);
            #[cfg(unix)]
            {
                let link = logical.join("incarnations/aliased-slot");
                std::os::unix::fs::symlink(&logical, &link)?;
                assert!(checkpoint::inspect_recoverable_publications(&registry.root).is_err());
                std::fs::remove_file(link)?;
            }
        }
        assert_eq!(logical.exists(), !absent_collection);
        assert!(!logical.join(".current-gates").exists());
        if !absent_collection {
            registry.configure_watch(due, true)?;
            registry.connection.execute(
                "UPDATE service_watch SET requested=indexed+1,next_ms=0,blocked_revision=NULL WHERE project=?1",
                [due.to_string()],
            )?;
            // Retain the failed receipt and advance its saved retry to the
            // due position, without waiting for the worker's real backoff.
            registry.connection.execute(
                "UPDATE service_recovery_budget SET next_ms=0 WHERE scope IN('source:'||?1,'source_backoff:'||?1)",
                [due.to_string()],
            )?;
            assert_eq!(
                registry
                    .due_source_projects(None, 1, 4)?
                    .first()
                    .map(|row| row.0),
                Some(due)
            );
            let automatic = checkpoint::inspect_recoverable_publications(&registry.root)?;
            assert!(
                automatic.never_indexed.is_empty() && automatic.unavailable.is_empty(),
                "{automatic:?}"
            );
            registry.configure_watch(due, false)?;
        }
        let _ = registry.enqueue_internal(
            due,
            Incarnation::from_bytes([211; 16]),
            airk_core::service::JobKind::Rebuild,
            Incarnation::from_bytes([213; 16]),
        )?;
        let pending = checkpoint::inspect_recoverable_publications(&registry.root)?;
        assert_eq!(pending.unavailable.len(), usize::from(absent_collection));
        assert!(pending.never_indexed.is_empty());
    }
    Ok(())
}

#[test]
fn g15_pruned_completed_scan_still_prevents_never_indexed_classification() -> Result<()> {
    use crate::service::{ProjectLease, collection::Collection, registry::checkpoint};
    use airk_core::service::{JobKind, JobOutcome, RequestKey};

    let (temp, mut registry, ready) = publication_index(true)?;
    let backing = &ready.request.registration;
    registry.configure_watch(backing.binding, true)?;
    let finished = build(&mut registry, backing, Settled::CommittedScan)?;
    assert!(
        registry
            .watch(backing.binding)?
            .observation
            .last_reconciled_unix_ms
            .is_some()
    );
    registry.configure_watch(backing.binding, false)?;
    prune(&registry, finished)?;

    let (namespace, epoch) = registry.request_epoch()?;
    let caller = Incarnation::from_bytes([191; 16]);
    let job = registry.enqueue(
        backing.binding,
        caller,
        &RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([192; 16]),
        },
        JobKind::Index,
    )?;
    let mut lease = ProjectLease::acquire(&registry.root, backing.binding)?;
    registry.admit_worker(&mut lease)?;
    registry
        .claim_job_id(&lease, job.id)?
        .context("second job was not claimed")?;
    registry.complete_job(
        &lease,
        job.id,
        JobOutcome::Failed {
            code: "source_unavailable".into(),
        },
    )?;
    drop(lease);

    let collection = Collection::existing(
        Path::new(&backing.data_root),
        &backing.root,
        &backing.collection,
    )?;
    let store = collection.select_for_diagnostics()?;
    for (name, saved) in [
        (crate::current::OWNER_FILE, "old-owner.json"),
        (crate::index::DATABASE_FILE, "old-index.sqlite3"),
    ] {
        std::fs::rename(store.directory().join(name), temp.path().join(saved))?;
    }
    let found = checkpoint::inspect_recoverable_publications(&registry.root)?;
    assert!(found.never_indexed.is_empty(), "{found:?}");
    assert_eq!(found.unavailable.len(), 1, "{found:?}");
    assert_eq!(found.unavailable[0].binding, backing.binding);
    Ok(())
}

#[test]
fn retained_publication_starting_states() -> Result<()> {
    use crate::service::registry::checkpoint;
    let mut failures = Vec::new();
    for (state, previously_opened, expected_message) in [
        ("storage absent", true, ""),
        ("index added but never opened", false, ""),
        ("storage damaged", true, "run airk folder remove idx_"),
    ] {
        let (_temp, registry, ready) = publication_index(previously_opened)?;
        let backing = &ready.request.registration;
        let directory = Path::new(&backing.data_root)
            .join("collections-1.4")
            .join(&backing.collection);
        match state {
            "storage absent" => {
                // An index with completed setup is unavailable if its
                // storage later disappears. Clear the fixture's pending job.
                crate::service::registry::background::set(
                    &registry.connection,
                    backing.binding,
                    false,
                )?;
                assert!(!registry.project_setup_pending(backing.binding)?);
                std::fs::rename(&directory, directory.with_extension("offline"))?;
            }
            "storage damaged" => std::fs::remove_file(directory.join("active.json"))?,
            _ => assert!(!directory.join(".current-gates").exists()),
        }
        let result = checkpoint::verify_retained_publication_formats(&registry.root);
        let actual = result.as_ref().err().map(|error| format!("{error:#}"));
        if (expected_message.is_empty() && actual.is_some())
            || (!expected_message.is_empty()
                && actual
                    .as_ref()
                    .is_none_or(|error| !error.contains(expected_message)))
        {
            failures.push(format!(
                "{state}: expected {expected_message:?}, got {actual:?}"
            ));
        }
        if let Ok(unavailable) = result {
            if state == "storage absent" {
                ensure!(
                    unavailable.len() == 1
                        && unavailable[0].name == "Reviewed index"
                        && unavailable[0].storage == directory,
                    "the unavailable selection was not reported"
                );
            } else {
                ensure!(
                    unavailable.is_empty(),
                    "an unopened index was reported lost"
                );
            }
        }
        assert!(registry.is_registered(backing.binding)?);
        if !previously_opened {
            assert!(!directory.join(".current-gates").exists());
        }
    }
    ensure!(
        failures.is_empty(),
        "retained publication states:\n{}",
        failures.join("\n")
    );
    Ok(())
}

/// The reviewed move of an index, from what the registry says about it now.
fn move_to(
    registry: &mut ServiceRegistry,
    caller: Incarnation,
    index: IndexId,
    data_root: &str,
    nonce: u8,
) -> Result<IndexSetupRequest> {
    let current = registry.movable_index(index)?;
    let (namespace, epoch) = registry.request_epoch()?;
    Ok(IndexSetupRequest {
        caller,
        key: RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([nonce; 16]),
        },
        expected_catalog_revision: registry.catalog_state()?.context("catalog")?.revision,
        name: current.name,
        moves: Some(SetupMove {
            index_id: index,
            from: current.registration.binding,
            definition_revision: current.definition_revision,
            source_revision: current.source_revision,
        }),
        generated_files: None,
        registration: ProjectRegistration::new(
            current.registration.root,
            data_root.into(),
            current.registration.collection,
        )?,
        sources: current.sources,
        setup_watch: current.watch,
        exclusions: current.exclusions,
    })
}

fn move_refusal(
    registry: &mut ServiceRegistry,
    request: &IndexSetupRequest,
) -> Result<IndexSetupConflict> {
    let revision = registry.catalog_state()?.context("catalog")?.revision;
    let error = registry
        .reserve_index_setup(request)
        .expect_err("the move is refused");
    assert_eq!(
        registry.catalog_state()?.context("catalog")?.revision,
        revision
    );
    error
        .downcast_ref::<IndexSetupConflict>()
        .copied()
        .with_context(|| format!("an untyped refusal: {error:#}"))
}

fn complete_move(
    registry: &mut ServiceRegistry,
    request: &IndexSetupRequest,
) -> Result<IndexSetupReceipt> {
    let reserved = registry.reserve_index_setup(request)?;
    if reserved.stage == SetupStage::Ready {
        return Ok(reserved);
    }
    let prepared = registry.record_index_preparation(
        request.caller,
        &request.key,
        reserved.request_digest,
        &native(&reserved, reserved.catalog_revision)?,
    )?;
    registry.complete_index_setup(
        request.caller,
        &request.key,
        reserved.request_digest,
        &completion(&prepared, prepared.catalog_revision),
        None,
    )
}

/// Removes a folder as the user does, with its reviewed fence.
fn retire(
    registry: &mut ServiceRegistry,
    caller: Incarnation,
    index: IndexId,
    nonce: u8,
) -> Result<()> {
    use airk_core::{
        catalog_fences::{FencePlan, FencePreparation, WorkerDrainObligation},
        catalog_management::{CatalogOperation, CatalogRequest},
        catalog_source_change::IndexRetirementReason,
    };

    let definition = super::super::operations::index_record(&registry.connection, index)?;
    let (namespace, epoch) = registry.request_epoch()?;
    let request = CatalogRequest {
        caller,
        key: RequestKey {
            namespace,
            epoch,
            nonce: Incarnation::from_bytes([nonce; 16]),
        },
        expected_catalog_revision: registry.catalog_state()?.context("catalog")?.revision,
        operation: CatalogOperation::RetireIndex {
            id: index,
            expected_definition_revision: definition.definition_revision,
            expected_source_revision: definition.source_revision,
            reason: IndexRetirementReason::Explicit,
        },
    };
    let digest = registry.catalog_preview(&request)?.identity()?;
    let plan = FencePlan::new(Incarnation::from_bytes([nonce; 16]), 1, vec![])?
        .with_worker_obligation(WorkerDrainObligation {
            index_id: index,
            backing: definition.backing.binding,
            workers: vec![],
            providers: vec![],
        })?;
    let FencePreparation::Prepared(intent) =
        registry.catalog_prepare_fence(&request, digest, &plan)?
    else {
        anyhow::bail!("a new fence is required");
    };
    registry.catalog_record_fence_confirmations(
        caller,
        &request.key,
        intent.prepared_digest,
        &[],
    )?;
    registry.catalog_apply_fenced(&request, digest, intent.prepared_digest)?;
    Ok(())
}

/// Gives storage one finished job, with what the settlement of a job decides.
fn finish_job(
    registry: &ServiceRegistry,
    id: &str,
    storage: &ProjectRegistration,
    kind: &str,
    state: &str,
    outcome: serde_json::Value,
) -> Result<()> {
    registry.connection.execute(
        "INSERT INTO service_jobs(id,project,kind,state,epoch,attempts,outcome) VALUES(?1,?2,?3,?4,0,1,?5)",
        params![
            id.repeat(64),
            storage.binding.to_string(),
            kind,
            state,
            serde_json::to_vec(&outcome)?
        ],
    )?;
    super::super::super::project_removal::settle_build(&registry.connection, id.repeat(64).parse()?)
}
/// How the service learns that a complete build has ended.
#[derive(Debug, Clone, Copy)]
enum Settled {
    Worker,
    /// The worker is gone. The index holds the proof of its complete scan.
    CommittedScan,
    /// The worker is gone. The index holds the receipt of its switch.
    CommittedRebuild,
}
/// Builds the index in this storage through the queue, as a worker does.
fn build(
    registry: &mut ServiceRegistry,
    storage: &ProjectRegistration,
    settled: Settled,
) -> Result<Sha256Digest> {
    use crate::service::{ProjectLease, registry::CommittedScan};
    use airk_core::{
        identity::RevisionToken,
        index_freshness::{RECONCILIATION_VERSION, Reconciliation, RefreshAttempt},
        service::{JobKind, JobOutcome, JobState},
    };
    let publication = RevisionToken {
        incarnation: Incarnation::from_bytes([10; 16]),
        generation: 2,
        revision: Sha256Digest::from_bytes([11; 32]),
    };
    let (namespace, epoch) = registry.request_epoch()?;
    let caller = Incarnation::from_bytes([12; 16]);
    let key = RequestKey {
        namespace,
        epoch,
        nonce: caller,
    };
    let kind = match settled {
        Settled::CommittedRebuild => JobKind::Rebuild,
        _ => JobKind::Index,
    };
    let job = registry.enqueue(storage.binding, caller, &key, kind)?.id;
    let root = registry.root.clone();
    let mut lease = ProjectLease::acquire(&root, storage.binding)?;
    registry.admit_worker(&mut lease)?;
    let claimed = registry.claim_job_id(&lease, job)?.context("claimed")?;
    if !matches!(settled, Settled::Worker) {
        drop(lease);
        lease = ProjectLease::acquire(&root, storage.binding)?;
        registry.admit_worker(&mut lease)?;
    }
    match settled {
        Settled::Worker => {
            let revision = Some(publication);
            registry.complete_job(&lease, job, JobOutcome::Succeeded { revision })?;
        }
        Settled::CommittedScan => {
            let proof = Reconciliation {
                version: RECONCILIATION_VERSION,
                publication,
                sources: Sha256Digest::from_bytes([13; 32]),
                roots: None,
                watch: None,
                refresh: Some(RefreshAttempt {
                    job_id: job,
                    attempt: claimed.attempts,
                }),
                started_unix_ms: 100,
                completed_unix_ms: 200,
                in_use_files: 0,
            };
            registry.recover_committed_jobs(
                &lease,
                None,
                CommittedScan::Read(Some(&crate::current::plain::FinishedScan {
                    check: proof,
                    source_policy: None,
                })),
            )?;
        }
        Settled::CommittedRebuild => {
            let receipt = crate::service::collection::RebuildReceipt {
                job,
                token: crate::current::CurrentToken {
                    incarnation: publication.incarnation,
                    sequence: publication.generation,
                    digest: publication.revision,
                },
            };
            registry.recover_committed_jobs(&lease, Some(&receipt), CommittedScan::Read(None))?;
        }
    }
    assert_eq!(registry.job(job)?.state, JobState::Succeeded);
    Ok(job)
}
/// Old receipts go when there are too many of them.
fn prune(registry: &ServiceRegistry, job: Sha256Digest) -> Result<()> {
    assert_eq!(
        registry
            .connection
            .execute("DELETE FROM service_jobs WHERE id=?1", [job.to_string()])?,
        1
    );
    Ok(())
}
/// The request of another move, made without asking whether the index can move.
fn onward(
    registry: &mut ServiceRegistry,
    last: &IndexSetupRequest,
    data_root: &str,
    nonce: u8,
) -> Result<IndexSetupRequest> {
    let mut next = last.clone();
    next.key.nonce = Incarnation::from_bytes([nonce; 16]);
    next.key.epoch = registry.request_epoch()?.1;
    next.expected_catalog_revision = registry.catalog_state()?.context("catalog")?.revision;
    let moves = next.moves.as_mut().context("a move")?;
    moves.from = last.registration.binding;
    moves.source_revision = moves.source_revision.next()?;
    next.registration = ProjectRegistration::new(
        last.registration.root.clone(),
        data_root.into(),
        last.registration.collection.clone(),
    )?;
    Ok(next)
}
fn built(generation: u64) -> serde_json::Value {
    serde_json::json!({"state": "succeeded", "revision": {
        "incarnation": "0a".repeat(16), "generation": generation, "revision": "0b".repeat(32),
    }})
}
fn delete_storage(registry: &mut ServiceRegistry, storage: &ProjectRegistration) -> Result<()> {
    for _ in 0..64 {
        if registry.purge_removed_project_turn(storage.binding)? {
            return Ok(());
        }
    }
    anyhow::bail!("the old storage is not deleted")
}

/// What the owner decided about a folder and its groups, which no move changes.
fn decisions(registry: &ServiceRegistry) -> Result<Vec<String>> {
    let mut rows = Vec::new();
    for sql in [
        "SELECT id||name||backing_root||collection||tombstone FROM index_definitions",
        "SELECT id||index_id||canonical_path||owner||enabled FROM index_sources",
        "SELECT index_id||source_id||alias FROM index_source_aliases",
        "SELECT project_id||id||index_id||source_id||mode||path||witness||coalesce(review,'-') FROM group_rules",
        "SELECT index_id||enabled||revision FROM agent_availability",
    ] {
        let mut statement = registry.connection.prepare(sql)?;
        let mut found = statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        found.sort();
        assert!(!found.is_empty(), "{sql}");
        rows.extend(found);
    }
    Ok(rows)
}

#[test]
fn a_moved_index_keeps_what_the_owner_decided_and_leaves_its_files_until_it_is_built() -> Result<()>
{
    let (temp, mut registry, ready) = publication_index(true)?;
    let caller = ready.request.caller;
    let index = ready.index_id;
    let first = ready.request.registration.clone();
    let group =
        airk_core::index_catalog::QueryProjectId::from_identity(Incarnation::from_bytes([210; 16]));
    registry.connection.execute(
        "INSERT INTO query_projects VALUES(?1,'Payments',1,1,1)",
        [group.to_string()],
    )?;
    for (rule, source) in ready.source_ids.iter().enumerate() {
        registry.connection.execute(
            "INSERT INTO group_rules VALUES(?1,?2,?3,?4,'subtree','',?5,NULL)",
            params![
                group.to_string(),
                format!("rule_{:032x}", rule + 1),
                index.to_string(),
                source.to_string(),
                "7".repeat(64)
            ],
        )?;
    }
    registry.connection.execute(
        "INSERT INTO agent_availability VALUES(?1,1,3,NULL)",
        [index.to_string()],
    )?;
    registry.pause(first.binding, true)?;
    let decided = decisions(&registry)?;
    let files = Path::new(&first.data_root)
        .join("collections-1.4")
        .join(&first.collection);
    let owner = files.join("service-owner.json");
    assert!(owner.is_file());

    let other = temp.path().canonicalize()?.join("other-storage");
    let other = other.to_str().context("UTF-8")?;
    let request = move_to(&mut registry, caller, index, other, 211)?;
    let mut stale = request.clone();
    stale.moves.as_mut().unwrap().source_revision = ready.source_revision.next()?;
    assert_eq!(
        move_refusal(&mut registry, &stale)?,
        IndexSetupConflict::StaleRevision
    );
    let mut stale = request.clone();
    stale.setup_watch = !stale.setup_watch;
    assert_eq!(
        move_refusal(&mut registry, &stale)?,
        IndexSetupConflict::StaleRevision
    );

    // Until the new storage is prepared, the folder uses the old one.
    let reserved = registry.reserve_index_setup(&request)?;
    // A move lists the sources by their identity, a new folder in its own order.
    let mut sources = ready.source_ids.clone();
    sources.sort();
    assert_eq!((reserved.index_id, &reserved.source_ids), (index, &sources));
    let backing = |registry: &ServiceRegistry| -> Result<ProjectRegistration> {
        Ok(super::super::operations::index_record(&registry.connection, index)?.backing)
    };
    assert_eq!(backing(&registry)?, first);
    assert!(registry.is_registered(first.binding)?);
    assert!(!registry.bindings()?.contains(&request.registration.binding));

    let moved = complete_move(&mut registry, &request)?;
    assert_eq!(moved.stage, SetupStage::Ready);
    assert_eq!(moved.source_revision, ready.source_revision.next()?);
    assert_eq!(complete_move(&mut registry, &request)?, moved);
    assert_eq!(backing(&registry)?, request.registration);
    assert_eq!(decisions(&registry)?, decided);
    let second = registry.watch(request.registration.binding)?;
    assert!(second.project.paused);
    assert_eq!(second.observation.enabled, ready.request.setup_watch);
    assert!(!registry.is_registered(first.binding)?);

    // The files that it left stay until there is an index in the new storage.
    assert!(registry.pending_project_removals(None, 32)?.is_empty());
    assert!(registry.purge_removed_project_turn(first.binding)?);
    assert!(owner.is_file());
    // Nor can the index move on: a third place, or back, waits for the build and
    // for the deletion after it.
    let third = temp.path().canonicalize()?.join("third-storage");
    let third = third.to_str().context("UTF-8")?.to_owned();
    let refused = |registry: &mut ServiceRegistry| -> Result<()> {
        let error = registry.movable_index(index).err().context("it can move")?;
        assert_eq!(
            error.downcast_ref::<IndexSetupConflict>(),
            Some(&IndexSetupConflict::MoveBusy)
        );
        for (target, nonce) in [(&third, 212), (&first.data_root, 214)] {
            let next = onward(registry, &request, target, nonce)?;
            assert_eq!(
                move_refusal(registry, &next)?,
                IndexSetupConflict::MoveBusy,
                "{target}"
            );
        }
        Ok(())
    };
    refused(&mut registry)?;
    // A build that stops has published its first batches. The recovery then
    // returns that publication, and other jobs name one that they only read.
    let new = &request.registration;
    let stopped = serde_json::json!({"state": "failed", "code": "interrupted"});
    finish_job(&registry, "1", new, "index", "failed", stopped)?;
    finish_job(&registry, "2", new, "recover", "succeeded", built(1))?;
    finish_job(&registry, "3", new, "repair", "succeeded", built(1))?;
    finish_job(&registry, "4", new, "verify", "succeeded", built(1))?;
    let nothing = serde_json::json!({"state": "succeeded", "revision": null});
    finish_job(&registry, "5", new, "index", "succeeded", nothing)?;
    registry.connection.execute(
        "INSERT INTO service_source_outcomes VALUES(?1,99,?2,'succeeded',?3)",
        params![
            new.binding.to_string(),
            "3".repeat(64),
            serde_json::to_vec(&built(1))?
        ],
    )?;
    assert!(registry.pending_project_removals(None, 32)?.is_empty());
    assert!(registry.purge_removed_project_turn(first.binding)?);
    assert!(owner.is_file());

    registry.pause(new.binding, false)?;
    let job = build(&mut registry, new, Settled::Worker)?;
    assert_eq!(
        registry.pending_project_removals(None, 32)?,
        std::slice::from_ref(&first)
    );
    refused(&mut registry)?;
    // A directory that is away for a moment proves nothing.
    let away = files.with_extension("away");
    let target = away.clone();
    crate::service::collection::REMOVAL_STEPS.set(Some(Box::new(move |step, path| {
        if step == "collection seen" {
            std::fs::rename(path, &target)?;
        }
        Ok(())
    })));
    let turn = registry.purge_removed_project_turn(first.binding);
    crate::service::collection::REMOVAL_STEPS.set(None);
    assert!(!turn?);
    assert_eq!(
        registry.pending_project_removals(None, 32)?,
        std::slice::from_ref(&first)
    );
    std::fs::rename(&away, &files)?;
    // The decision outlives the job that proved it.
    assert!(!registry.purge_removed_project_turn(first.binding)?);
    assert!(files.is_dir());
    refused(&mut registry)?;
    prune(&registry, job)?;
    delete_storage(&mut registry, &first)?;
    assert!(!files.try_exists()?);
    assert!(!registry.bindings()?.contains(&first.binding));
    assert!(registry.pending_project_removals(None, 32)?.is_empty());
    // The folder is still in use, so nothing calls it removed.
    assert!(!registry.source_was_removed(&first.root)?);
    assert_eq!(decisions(&registry)?, decided);

    // It can move back to the storage that it left.
    let back = move_to(&mut registry, caller, index, &first.data_root, 213)?;
    let returned = complete_move(&mut registry, &back)?;
    assert_eq!(returned.source_revision, moved.source_revision.next()?);
    assert_eq!(backing(&registry)?, first);
    assert_eq!(decisions(&registry)?, decided);
    Ok(())
}

/// Whoever settles the complete build decides in the same transaction that the old
/// storage goes. The receipt of the build can be pruned before the first turn.
#[test]
fn a_complete_build_decides_about_the_old_storage_before_its_receipt_can_go() -> Result<()> {
    for settled in [
        Settled::Worker,
        Settled::CommittedScan,
        Settled::CommittedRebuild,
    ] {
        let (temp, mut registry, ready) = publication_index(true)?;
        let first = ready.request.registration.clone();
        let other = temp.path().canonicalize()?.join("other-storage");
        let request = move_to(
            &mut registry,
            ready.request.caller,
            ready.index_id,
            other.to_str().context("UTF-8")?,
            211,
        )?;
        complete_move(&mut registry, &request)?;
        assert!(registry.pending_project_removals(None, 32)?.is_empty());
        let job = build(&mut registry, &request.registration, settled)?;
        prune(&registry, job)?;
        assert_eq!(
            registry.pending_project_removals(None, 32)?,
            std::slice::from_ref(&first),
            "{settled:?}"
        );
        delete_storage(&mut registry, &first)?;
        let files = Path::new(&first.data_root)
            .join("collections-1.4")
            .join(&first.collection);
        assert!(!files.try_exists()?, "{settled:?}");
    }
    Ok(())
}

/// Removing the folder decides nothing about storage that was not replaced yet:
/// both places keep their files until the user reviews and purges them.
#[test]
fn a_folder_removed_before_its_moved_index_is_built_keeps_both_storages_until_the_purge()
-> Result<()> {
    use super::super::{fixture::purge_request, operations::index_record};
    use airk_core::index_catalog::RemovedIndexData;

    let (temp, mut registry, ready) = publication_index(true)?;
    let first = ready.request.registration.clone();
    let other = temp.path().canonicalize()?.join("other-storage");
    let request = move_to(
        &mut registry,
        ready.request.caller,
        ready.index_id,
        other.to_str().context("UTF-8")?,
        214,
    )?;
    complete_move(&mut registry, &request)?;
    let second = request.registration;
    let second_files = Path::new(&second.data_root)
        .join("collections-1.4")
        .join(&second.collection);
    crate::service::data_scope::bind(
        Path::new(&second.data_root),
        &registry.root,
        registry.incarnation()?,
    )?;
    crate::service::collection::Collection::initialize(
        Path::new(&second.data_root),
        &second.root,
        &second.collection,
        Incarnation::from_bytes([216; 16]),
    )?;
    let first_files = Path::new(&first.data_root)
        .join("collections-1.4")
        .join(&first.collection);
    let stopped = serde_json::json!({"state": "failed", "code": "interrupted"});
    finish_job(&registry, "1", &second, "index", "failed", stopped)?;

    retire(&mut registry, ready.request.caller, ready.index_id, 217)?;
    let state = |registry: &ServiceRegistry| -> Result<Option<RemovedIndexData>> {
        Ok(index_record(&registry.connection, ready.index_id)?.index_data)
    };
    assert_eq!(state(&registry)?, Some(RemovedIndexData::Retained));
    // A build that ends after the removal does not decide either.
    finish_job(&registry, "2", &second, "index", "succeeded", built(1))?;
    assert_eq!(state(&registry)?, Some(RemovedIndexData::Retained));
    assert!(registry.pending_project_removals(None, 32)?.is_empty());
    for binding in [first.binding, second.binding] {
        assert!(registry.purge_removed_project_turn(binding)?);
        // The uninstaller names the folder that still has files here.
        let owner = registry
            .retained_index_for_binding(binding)?
            .context("retained")?;
        assert_eq!(owner.id, ready.index_id);
    }
    assert!(first_files.is_dir() && second_files.is_dir());

    // The purge deletes only what its review named, not every registration that
    // carries the same guard.
    let unnamed = "f".repeat(64);
    registry.connection.execute(
        "INSERT INTO projects SELECT ?1,payload,epoch,paused,registered,cleanup_guard FROM projects WHERE binding=?2",
        [&unnamed, &first.binding.to_string()],
    )?;
    let purge = purge_request(&mut registry, ready.index_id, 218)?;
    let preview = registry.catalog_preview(&purge)?;
    let count = |directory: &Path| -> Result<(u64, u64)> {
        let (mut found, mut pending) = ((0, 0), vec![directory.to_path_buf()]);
        while let Some(path) = pending.pop() {
            for entry in std::fs::read_dir(path)? {
                let entry = entry?;
                if entry.file_type()?.is_dir() {
                    pending.push(entry.path());
                } else {
                    found = (found.0 + 1, found.1 + entry.metadata()?.len());
                }
            }
        }
        Ok(found)
    };
    let row = |storage: &ProjectRegistration, directory: &Path| -> Result<serde_json::Value> {
        let (files, bytes) = count(directory)?;
        assert!(files > 0 && bytes > 0);
        Ok(serde_json::json!({
            "data_root": storage.data_root, "collection": storage.collection,
            "files": files, "bytes": bytes, "complete": true,
        }))
    };
    assert_eq!(
        serde_json::to_value(&preview.retained_index)?,
        serde_json::json!([row(&second, &second_files)?, row(&first, &first_files)?])
    );
    // A file more in the storage that the index left is another review.
    std::fs::write(first_files.join("later"), b"1")?;
    assert!(registry.catalog_apply(&purge, preview.identity()?).is_err());
    std::fs::remove_file(first_files.join("later"))?;

    registry.catalog_apply(&purge, preview.identity()?)?;
    let guard = |binding: &str| -> Result<String> {
        Ok(registry.connection.query_row(
            "SELECT cleanup_guard FROM projects WHERE binding=?1",
            [binding],
            |row| row.get(0),
        )?)
    };
    assert_ne!(guard(&unnamed)?, guard(&first.binding.to_string())?);
    registry
        .connection
        .execute("DELETE FROM projects WHERE binding=?1", [&unnamed])?;
    let mut pending: Vec<_> = registry
        .pending_project_removals(None, 32)?
        .into_iter()
        .map(|storage| storage.data_root)
        .collect();
    let mut expected = vec![first.data_root.clone(), second.data_root.clone()];
    pending.sort();
    expected.sort();
    assert_eq!(pending, expected);
    delete_storage(&mut registry, &second)?;
    assert!(!second_files.try_exists()? && first_files.is_dir());
    assert_eq!(state(&registry)?, Some(RemovedIndexData::Purging));
    delete_storage(&mut registry, &first)?;
    assert!(!first_files.try_exists()?);
    assert_eq!(state(&registry)?, None);
    Ok(())
}

/// The exclusions of the policy travel with the index. While one is still being
/// applied, the index cannot move.
#[test]
fn a_move_takes_the_exclusions_along_and_waits_for_a_change_that_is_not_applied() -> Result<()> {
    use airk_core::{
        catalog_policy::SourcePolicyApplyReport,
        catalog_source_change::source_job_id,
        index_catalog::{DenyId, PathScope},
        remembered_folders::{FolderNumber, FolderPlace, RememberedFolder},
        size_exclusions::{SizeExclusion, SizeLimit},
        source_policy::{DenyReason, DenyRule, SourcePolicy},
    };

    let (temp, mut registry, mut request) = fixture()?;
    let root = request.registration.root.clone();
    request.exclusions = vec![SetupExclusion {
        source: root.clone(),
        kind: PathScope::Subtree,
        path: "private".into(),
        size: None,
    }];
    let finish = |registry: &mut ServiceRegistry, request: &IndexSetupRequest| {
        let reserved = registry.reserve_index_setup(request)?;
        let prepared = registry.record_index_preparation(
            request.caller,
            &request.key,
            reserved.request_digest,
            &native(&reserved, reserved.catalog_revision)?,
        )?;
        let work = ConfigurationWork {
            engine: Sha256Digest::from_bytes([82; 32]),
            request: reserved
                .policy_configuration(
                    Incarnation::from_bytes([80; 16]),
                    Sha256Digest::from_bytes([81; 32]),
                )?
                .context("policy")?,
        };
        let mut completion = completion(&prepared, prepared.catalog_revision);
        completion.exclusions = Some(SetupPolicyAdmission {
            job: source_job_id(request.registration.binding, request.caller, &request.key)?,
            policy_digest: reserved.policy()?.context("policy")?.identity()?,
        });
        registry.complete_index_setup(
            request.caller,
            &request.key,
            reserved.request_digest,
            &completion,
            Some(&work),
        )
    };
    let ready = finish(&mut registry, &request)?;
    let busy = registry
        .movable_index(ready.index_id)
        .err()
        .context("a pending exclusion refuses the move")?;
    assert_eq!(
        busy.downcast_ref::<IndexSetupConflict>(),
        Some(&IndexSetupConflict::MoveBusy)
    );

    let mut policy =
        super::super::policy::snapshot(&registry.connection, ready.index_id)?.context("policy")?;
    // AIRK left out another folder for its size since.
    let size = SizeExclusion {
        limit: SizeLimit::Files,
        allowed: 10,
        measured: 14,
        source_bytes: 700,
        files: 8,
        extracted_bytes: None,
    };
    policy.policy.denies.push(DenyRule {
        path: "runs".into(),
        rule_id: DenyId::from_identity(Incarnation::from_bytes([84; 16])),
        reason: DenyReason::Size,
        size: Some(size),
        ..policy.policy.denies[0].clone()
    });
    registry.connection.execute(
        "UPDATE index_definitions SET policy_digest=?1 WHERE id=?2",
        params![
            policy.policy.identity()?.to_string(),
            ready.index_id.to_string()
        ],
    )?;
    policy.application = Some(SourcePolicyApplyReport {
        observed_unix_ms: 1,
        policy_digest: policy.policy.identity()?,
        operation_id: policy.operation_id,
        removal_publication: None,
        no_index: true,
        removed_artifacts: 0,
        retired_components: vec![],
        physical_cleanup_pending: false,
        reclaimed_files: 0,
        reclaimed_bytes: None,
        cleanup_error: None,
    });
    policy.application_job = Some(policy.job);
    // What the first exclusion remembers moves along too.
    let folder = |rule_id| RememberedFolder {
        rule_id,
        volume: Some(5),
        source: FolderNumber::new(1, None),
        folder: FolderNumber::new(2, Some(3)),
        place: FolderPlace::Moved(Some("renamed".into())),
    };
    policy.remembered = vec![folder(policy.policy.denies[0].rule_id)];
    super::super::policy::write_snapshot(&registry.connection, &policy)?;
    // An applied policy keeps a record of itself next to the index and in its owner.
    let first = request.registration.clone();
    let data = Path::new(&first.data_root);
    std::fs::create_dir_all(data)?;
    crate::service::data_scope::bind(data, &registry.root, registry.incarnation()?)?;
    let collection = crate::service::collection::Collection::initialize(
        data,
        &first.root,
        &first.collection,
        Incarnation::from_bytes([83; 16]),
    )?;
    let files = data.join("collections-1.4").join(&first.collection);
    collection.retain_source_policy(&policy.policy)?;
    crate::current::policy_capsule::PolicyCapsule {
        schema: 1,
        policy: policy.policy.clone(),
        operation_id: policy.operation_id,
        application: policy.application.clone(),
        planned_removal: None,
    }
    .save(&files)?;
    drop(collection);
    let other = temp.path().canonicalize()?.join("other-storage");
    let moving = move_to(
        &mut registry,
        request.caller,
        ready.index_id,
        other.to_str().context("UTF-8")?,
        215,
    )?;
    let mut kept = request.exclusions.clone();
    kept.push(SetupExclusion {
        path: "runs".into(),
        size: Some(size),
        ..kept[0].clone()
    });
    assert_eq!(moving.exclusions, kept);
    // The request can neither drop an exclusion nor say that AIRK made one, or
    // that it was for another size.
    let without = vec![];
    let mut by_airk = kept.clone();
    by_airk[0].size = Some(size);
    let mut by_user = kept.clone();
    by_user[1].size = None;
    let mut other_size = kept.clone();
    other_size[1].size = Some(SizeExclusion { files: 9, ..size });
    for exclusions in [without, by_airk, by_user, other_size] {
        let changed = IndexSetupRequest {
            exclusions,
            ..moving.clone()
        };
        assert_eq!(
            move_refusal(&mut registry, &changed)?,
            IndexSetupConflict::StaleRevision
        );
    }
    let moved = finish(&mut registry, &moving)?;
    let after = super::super::policy::snapshot(&registry.connection, ready.index_id)?
        .context("the moved index keeps its policy")?;
    let rules = |policy: &SourcePolicy| {
        let denies = policy.denies.iter();
        denies
            .map(|rule| (rule.path.clone(), rule.reason, rule.size))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        rules(&after.policy),
        [
            ("private".into(), DenyReason::Trim, None),
            ("runs".into(), DenyReason::Size, Some(size)),
        ]
    );
    assert_eq!(after.remembered, [folder(after.policy.denies[0].rule_id)]);
    assert_eq!(after.policy.owner_binding, moving.registration.binding);
    assert_eq!(after.operation_id, moved.operation_id);
    assert!(after.application.is_none());
    let owner = ready.source_ids[0];
    assert!(!after.policy.allows_canonical(owner, "private/key.txt"));
    assert!(after.policy.allows_canonical(owner, "public.txt"));

    // The old storage goes, and with it the record of the exclusions. A file
    // that AIRK does not know stops the deletion.
    finish_job(
        &registry,
        "9",
        &moving.registration,
        "rebuild",
        "succeeded",
        built(1),
    )?;
    assert_eq!(
        registry.pending_project_removals(None, 32)?,
        std::slice::from_ref(&first)
    );
    let foreign = files.join("not-ours.txt");
    std::fs::write(&foreign, b"kept")?;
    let mut turns = 0;
    let refused = loop {
        match registry.purge_removed_project_turn(first.binding) {
            Ok(done) => assert!(!done, "an unknown file was passed over"),
            Err(error) => break error,
        }
        turns += 1;
        assert!(turns < 64, "the unknown file is not found");
    };
    assert!(format!("{refused:#}").contains("unknown removal entry is preserved"));
    assert!(foreign.is_file() && files.join("service-owner.json").is_file());
    std::fs::remove_file(foreign)?;
    // Everything but the exclusions and the owner record is gone by now. A turn
    // that stops between these two leaves the exclusions, which the next accepts.
    let steps = |name: &'static str, change: fn(&Path) -> Result<()>| {
        crate::service::collection::REMOVAL_STEPS.set(Some(Box::new(move |step, path| {
            if step == name { change(path) } else { Ok(()) }
        })));
    };
    let turn = |registry: &mut ServiceRegistry| -> Result<bool> {
        for _ in 0..64 {
            if registry.purge_removed_project_turn(first.binding)? {
                return Ok(true);
            }
        }
        Ok(false)
    };
    // Another directory with the same names takes the place of the collection.
    const NAMES: [&str; 2] = ["service-owner.json", "source-policy.json"];
    let replace: fn(&Path) -> Result<()> = |path| {
        std::fs::rename(path, path.with_extension("away"))?;
        std::fs::create_dir(path)?;
        for name in NAMES {
            std::fs::write(path.join(name), b"not ours")?;
        }
        Ok(())
    };
    let away = files.with_extension("away");
    // Another file takes the place of one that the turn has seen.
    fn swap(path: &Path, name: &str) -> Result<()> {
        std::fs::rename(path.join(name), path.with_extension("own"))?;
        std::fs::write(path.join(name), b"not ours")?;
        Ok(())
    }
    let swaps: [fn(&Path) -> Result<()>; 2] =
        [|path| swap(path, NAMES[0]), |path| swap(path, NAMES[1])];
    let owned = std::fs::read(files.join(NAMES[0]))?;
    for (name, change) in NAMES.iter().zip(swaps) {
        steps("policy admitted", change);
        assert!(turn(&mut registry).is_err(), "{name}");
        crate::service::collection::REMOVAL_STEPS.set(None);
        assert_eq!(std::fs::read(files.join(name))?, b"not ours");
        std::fs::remove_file(files.join(name))?;
        std::fs::rename(files.with_extension("own"), files.join(name))?;
        std::fs::write(files.join(NAMES[0]), &owned)?;
    }
    let mut kept = Vec::new();
    for (step, left) in [("policy inventory", 2), ("policy admitted", 0)] {
        steps(step, replace);
        assert!(turn(&mut registry).is_err(), "{step}");
        crate::service::collection::REMOVAL_STEPS.set(None);
        for name in NAMES {
            assert_eq!(std::fs::read(files.join(name))?, b"not ours", "{step}");
        }
        assert_eq!(
            registry.pending_project_removals(None, 32)?,
            std::slice::from_ref(&first)
        );
        // Before the check nothing was deleted. After it only the directory that
        // was checked lost its files, wherever its path is by then.
        assert_eq!(std::fs::read_dir(&away)?.count(), left, "{step}");
        if left == 2 {
            for name in NAMES {
                kept.push(std::fs::read(away.join(name))?);
            }
        }
        std::fs::remove_dir_all(&files)?;
        std::fs::rename(&away, &files)?;
    }
    for (name, bytes) in NAMES.iter().zip(&kept) {
        std::fs::write(files.join(name), bytes)?;
    }
    steps("policy owner removed", |_| anyhow::bail!("stopped"));
    assert!(turn(&mut registry).is_err());
    crate::service::collection::REMOVAL_STEPS.set(None);
    assert!(!files.join(NAMES[0]).try_exists()? && files.join(NAMES[1]).is_file());
    assert!(turn(&mut registry)?);
    assert!(!files.try_exists()?);
    assert!(!registry.bindings()?.contains(&first.binding));
    Ok(())
}

#[test]
fn the_storage_of_an_index_changes_only_with_its_registration_and_a_new_source_revision()
-> Result<()> {
    let (_temp, registry, ready) = publication_index(false)?;
    let other = ready.request.registration.data_root.clone() + "-other";
    let binding = "5".repeat(64);
    registry.connection.execute(
        "INSERT INTO projects SELECT ?1,payload,epoch,paused,registered,NULL FROM projects",
        [&binding],
    )?;
    for (change, message) in [
        ("data_root=?1", "changes only with a move"),
        (
            "legacy_binding=?2,active_registration=?2",
            "changes only with a move",
        ),
        (
            "data_root=?1,legacy_binding=?2,active_registration=?2",
            "changes only with a move",
        ),
        ("collection='other',source_revision=9", "is immutable"),
        ("backing_root='/other',source_revision=9", "is immutable"),
    ] {
        let error = registry
            .connection
            .execute(
                &format!("UPDATE index_definitions SET {change} WHERE ?1<>?2"),
                [&other, &binding],
            )
            .expect_err(change);
        assert!(
            format!("{error:#}").contains(message),
            "{change}: {error:#}"
        );
    }
    // The move itself is the only way, and it needs its prepared receipt.
    let mut before = ready.clone();
    before.stage = SetupStage::Prepared;
    before.completion = None;
    before.request.registration = ProjectRegistration::new(
        ready.request.registration.root.clone(),
        other,
        ready.request.registration.collection.clone(),
    )?;
    before.request.moves = Some(SetupMove {
        index_id: ready.index_id,
        from: ready.request.registration.binding,
        definition_revision: CatalogRevision::INITIAL,
        source_revision: ready.source_revision,
    });
    let mut after = before.clone();
    after.source_revision = before.source_revision.next()?;
    let error = switch_storage(&registry.connection, &registry.root, &before, &after)
        .expect_err("nobody reviewed this move");
    assert!(
        format!("{error:#}").contains("lacks its exact native setup reservation"),
        "{error:#}"
    );
    Ok(())
}
