// SPDX-License-Identifier: Apache-2.0
use super::*;

fn pending(registration: airk_core::service::ProjectRegistration, epoch: u64) -> Pending {
    Pending {
        registration,
        epoch,
        observed: true,
        expected: 0,
        digest: airk_core::identity::Sha256Digest::from_bytes([7; 32]),
        roots: Vec::new(),
    }
}

#[test]
fn unavailable_policy_discards_binding_and_recovers_at_same_epoch() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let base = owner.path().canonicalize()?;
    let source = base.join("source");
    std::fs::create_dir(&source)?;
    std::fs::write(source.join("retained.txt"), b"original source")?;
    let registration = airk_core::service::ProjectRegistration::new(
        source.to_str().unwrap().into(),
        base.join("data").to_str().unwrap().into(),
        "policy-recovery".into(),
    )?;
    let mut watcher = SourceWatcher::new();
    assert!(install_policy_observation(
        &mut watcher,
        pending(registration.clone(), 1),
        Ok((None, Vec::new()))
    )?);
    assert_eq!(watcher.counts().1, 1);
    let unavailable = Err(std::io::Error::new(
        std::io::ErrorKind::WouldBlock,
        "native policy observation temporarily unavailable",
    )
    .into());
    assert!(!install_policy_observation(
        &mut watcher,
        pending(registration.clone(), 1),
        unavailable
    )?);
    assert_eq!(watcher.counts(), (0, 0));
    let observations = watcher.observations(16);
    assert_eq!(observations.len(), 1);
    assert_eq!(observations[0].project, registration.binding);
    assert_eq!(observations[0].epoch, 1);
    assert_eq!(
        observations[0].failure,
        Some(airk_core::service_watch::WatchFailure::MetadataUnavailable)
    );
    assert!(watcher.notices(16)?.is_empty());
    assert!(install_policy_observation(
        &mut watcher,
        pending(registration, 1),
        Ok((None, Vec::new()))
    )?);
    assert_eq!(watcher.counts().1, 1);
    assert_eq!(
        std::fs::read(source.join("retained.txt"))?,
        b"original source"
    );
    assert!(!base.join("data").exists());
    Ok(())
}

#[test]
fn legacy_policy_absence_is_known_but_active_catalog_missing_index_refuses() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let base = owner.path().canonicalize()?;
    let legacy = base.join("legacy");
    crate::local_ipc::prepare_root(&legacy)?;
    let instance = airk_kernel::service_broker::new_instance_id()?;
    let registry = airk_store::service::registry::ServiceRegistry::open(&legacy, instance)?;
    let binding = airk_core::identity::Sha256Digest::from_bytes([8; 32]);
    assert!(source_policy(&registry, binding)?.is_none());
    drop(registry);
    let active = airk_host::catalog_test_fixture::authority_one(&base.join("active"), instance)?;
    let error = source_policy(&active, binding).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("no current native index binding")
    );
    Ok(())
}

#[test]
fn refused_project_cleanup_keeps_the_guard_and_allows_another_retirement_draft() -> Result<()> {
    use airk_catalog_control::catalog_source_change_control::draft;
    use airk_core::{
        catalog_fences::{FencePlan, FencePreparation, WorkerDrainObligation},
        catalog_setup::SetupSource,
        catalog_source_draft::{SourceMutationDraftSelection, SourceMutationSelection},
        identity::Incarnation,
        index_catalog::IndexId,
        service::{ProjectRegistration, RequestKey},
    };
    use airk_host::catalog_test_fixture::{authority_one, reviewed_index};

    let owner = airk_host::test_support::tempdir()?;
    let base = owner.path().canonicalize()?;
    let runtime = base.join("control");
    let service = airk_kernel::service_broker::new_instance_id()?;
    drop(authority_one(&runtime, service)?);
    let lease = airk_store::service::ServiceLease::acquire(&runtime)?;
    let mut registry = ServiceRegistry::open_for_service(&lease, service)?;
    let mut setup = |name: &str, seed| -> Result<(ProjectRegistration, IndexId)> {
        std::fs::create_dir(base.join(format!("{name}-source")))?;
        let registration = ProjectRegistration::new(
            base.join(format!("{name}-source")).to_str().unwrap().into(),
            base.join(format!("{name}-data")).to_str().unwrap().into(),
            name.into(),
        )?;
        reviewed_index(
            &mut registry,
            &registration,
            vec![SetupSource {
                canonical_path: registration.root.clone(),
                aliases: Vec::new(),
                owner: true,
            }],
            seed,
        )?;
        let index = registry
            .catalog_index_for_binding(registration.binding)?
            .unwrap();
        Ok((registration, index.id))
    };
    let (registration, retired) = setup("retired", 31)?;
    let (_, live) = setup("live", 48)?;
    let selection = |registry: &ServiceRegistry, index_id, nonce| -> Result<_> {
        let (namespace, epoch) = registry.saved_request_epoch()?;
        Ok(SourceMutationDraftSelection {
            key: RequestKey {
                namespace,
                epoch,
                nonce: Incarnation::from_bytes([nonce; 16]),
            },
            expected_catalog_revision: registry.catalog_state()?.unwrap().revision,
            index_id,
            change: SourceMutationSelection::RetireIndex,
        })
    };

    let binding = registration.binding;
    let approved = registry
        .catalog_index_for_binding(binding)?
        .context("approved folder")?;
    let review = selection(&registry, retired, 61)?;
    let reviewed = draft(&mut registry, &runtime, &review)?;
    let request = &reviewed.request;
    let plan =
        FencePlan::new(service, 1, Vec::new())?.with_worker_obligation(WorkerDrainObligation {
            index_id: retired,
            backing: binding,
            workers: Vec::new(),
            providers: Vec::new(),
        })?;
    let FencePreparation::Prepared(intent) =
        registry.catalog_prepare_fence(request, reviewed.preview_digest, &plan)?
    else {
        anyhow::bail!("expected fresh retirement fence");
    };
    registry.catalog_record_fence_confirmations(
        request.caller,
        &request.key,
        intent.prepared_digest,
        &[],
    )?;
    registry.catalog_apply_fenced(request, reviewed.preview_digest, intent.prepared_digest)?;
    // The user removed the folder. Its files wait for a reviewed purge.
    assert!(registry.pending_project_removals(None, 1)?.is_empty());
    let mut purge = request.clone();
    (purge.key.namespace, purge.key.epoch) = registry.saved_request_epoch()?;
    purge.key.nonce = Incarnation::from_bytes([63; 16]);
    purge.expected_catalog_revision = registry.catalog_state()?.context("catalog state")?.revision;
    purge.operation = airk_core::catalog_management::CatalogOperation::PurgeIndex {
        id: retired,
        expected_definition_revision: approved.definition_revision.next()?,
    };
    let preview = registry.catalog_preview(&purge)?.identity()?;
    registry.catalog_apply(&purge, preview)?;

    let data = std::path::Path::new(&registration.data_root);
    let collections = data.join("collections-1.4");
    std::fs::create_dir_all(&collections)?;
    let canary = collections.join("unowned-file");
    std::fs::write(&canary, b"preserve")?;
    let init = protocol::Init {
        protocol: PROTOCOL_VERSION,
        version: env!("CARGO_PKG_VERSION").into(),
        runtime,
        service,
        worker: airk_kernel::service_broker::new_instance_id()?,
    };
    let mut removal_registry = Some(registry);
    let mut failed_removals = BTreeSet::new();
    for _ in 0..2 {
        assert!(matches!(
            cleanup_removed_project(&init, &mut removal_registry, &mut failed_removals, binding),
            Reply::RemovalResult { project, complete: false, failed: true } if project == binding
        ));
    }
    let registry = removal_registry.as_mut().unwrap();
    assert!(failed_removals.contains(&binding));
    let live_selection = selection(registry, live, 62)?;
    let live_draft = draft(registry, &init.runtime, &live_selection)?;
    live_draft.validate()?;
    assert_eq!(live_draft.request.key, live_selection.key);
    assert_eq!(
        live_draft.request.expected_catalog_revision,
        live_selection.expected_catalog_revision
    );
    assert!(registry.catalog_pending_fence()?.is_none());
    assert!(!registry.project_was_removed(binding)?);
    assert_eq!(
        registry.pending_project_removals(None, 1)?,
        vec![registration]
    );
    assert_eq!(std::fs::read(canary)?, b"preserve");

    let raw = airk_host::service_logs::export_raw(&init.runtime)?;
    let diagnostic: serde_json::Value = serde_json::from_slice(&raw)?;
    assert_eq!(diagnostic["kind"], "service_error");
    assert_eq!(diagnostic["operation"], "project_removal");
    assert_eq!(diagnostic["failure"]["code"], "project_removal_failed");
    assert_eq!(
        diagnostic["failure"]["detail"]["chain"],
        format!(
            "0: cleanup retired project {binding}\n1: unbound retired collection namespace is not empty\n"
        )
    );
    Ok(())
}
