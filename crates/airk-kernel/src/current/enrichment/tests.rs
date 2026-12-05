// SPDX-License-Identifier: Apache-2.0
use super::*;
use sha2::{Digest, Sha256};
use std::{fs, io::ErrorKind};

mod graph_spec_tests;

fn pending_fixture() -> Result<(tempfile::TempDir, Kernel)> {
    // Model admission requires physical ancestors, including macOS /var aliases.
    let directory = tempfile::Builder::new().tempdir_in(std::env::temp_dir().canonicalize()?)?;
    let root = directory.path().join("source");
    let data = directory.path().join("data");
    let model = data.join("models/local");
    fs::create_dir_all(&root)?;
    fs::create_dir_all(&model)?;
    fs::write(root.join("fixture.txt"), "authenticate\n")?;
    let vocabulary = serde_json::to_vec(&serde_json::json!({"authenticate":[1.0,0.0]}))?;
    fs::write(model.join("vocabulary.json"), &vocabulary)?;
    fs::write(
        model.join("model.json"),
        serde_json::to_vec(&serde_json::json!({
            "schema":1,"name":"original-semantic-failure-fixture","license":"Apache-2.0",
            "dimensions":2,"sha256":format!("{:x}", Sha256::digest(&vocabulary))
        }))?,
    )?;
    let kernel = Kernel::open(&root, Some(data))?;
    kernel.scheduled_index(false, false)?;
    assert_eq!(
        kernel.status()?.semantic_readiness.state,
        SemanticState::Pending
    );
    Ok((directory, kernel))
}

#[test]
fn semantic_upgrade_replaces_graph_and_cache_preserves_text_and_resumes() -> Result<()> {
    let (_owner, kernel) = pending_fixture()?;
    kernel.run_scheduled_enrichment()?;
    let before = kernel.status()?;
    assert!(before.indexed_vectors > 0);
    let read = kernel.current_reader()?;
    let old_pipeline = read.head().graph_head.scope.specification;
    let original = read
        .artifact("fixture.txt")?
        .context("missing retained fixture")?;
    drop(read);
    // Change only the model; leave an unreadable live source to prove replacement
    // builds from retained evidence rather than silently re-extracting sources.
    fs::remove_file(kernel.root.join("fixture.txt"))?;
    let model = kernel.data_root.join("models/local");
    let vocabulary = br#"{"authenticate":[0.0,1.0]}"#;
    fs::write(model.join("vocabulary.json"), vocabulary)?;
    fs::write(
        model.join("model.json"),
        serde_json::to_vec(&serde_json::json!({
            "schema":1,"name":"replacement-fixture","license":"Apache-2.0","dimensions":2,
            "sha256":format!("{:x}",Sha256::digest(vocabulary))
        }))?,
    )?;
    assert!(kernel.replace_semantic_state()?.revision.is_some());
    let pending = kernel.status()?;
    assert_eq!(
        (pending.files, pending.chunks),
        (before.files, before.chunks)
    );
    assert_eq!(pending.indexed_vectors, 0);
    assert_eq!(pending.semantic_readiness.state, SemanticState::Pending);
    let read = kernel.current_reader()?;
    assert_ne!(read.head().graph_head.scope.specification, old_pipeline);
    let retained = read
        .artifact("fixture.txt")?
        .context("lost retained fixture")?;
    assert_eq!(retained.content_hash, original.content_hash);
    assert_eq!(
        retained
            .retained
            .context("missing replacement payload")?
            .object,
        original
            .retained
            .context("missing original payload")?
            .object,
    );
    let work = read_work(&read, &kernel.store)?.context("missing replacement work")?;
    assert!(work.force_recompute);
    assert_eq!(
        work.pending
            .iter()
            .map(|input| input.path.as_str())
            .collect::<Vec<_>>(),
        ["fixture.txt"]
    );
    drop(read);
    let reopened = Kernel::open(&kernel.root, Some(kernel.data_root.clone()))?;
    assert!(reopened.replace_semantic_state()?.revision.is_some());
    assert_eq!(
        reopened.status()?.generation,
        pending.generation,
        "restart reset pending work"
    );
    reopened.run_scheduled_enrichment()?;
    let ready = reopened.status()?;
    assert_eq!(ready.semantic_readiness.state, SemanticState::Ready);
    assert!(ready.indexed_vectors > 0);
    assert_eq!(ready.files, before.files);
    reopened.configure_vectors(false)?;
    reopened.replace_semantic_state()?;
    let disabled = reopened.status()?;
    assert_eq!(disabled.indexed_vectors, 0);
    assert_eq!(disabled.semantic_readiness.state, SemanticState::Disabled);
    assert_eq!(
        (disabled.files, disabled.chunks),
        (before.files, before.chunks)
    );
    assert!(!reopened.root.join("fixture.txt").exists());
    Ok(())
}

#[test]
fn source_changes_preserve_forced_recomputation_for_unfinished_semantic_work() -> Result<()> {
    let (_directory, kernel) = pending_fixture()?;
    let read = kernel.current_reader()?;
    let mut previous = read_work(&read, &kernel.store)?.unwrap();
    previous.force_recompute = true;
    let job = Sha256Digest::from_bytes([42; 32]);
    previous.regeneration_job = Some(job);
    previous.recompute_boundary = Some(RecomputeBoundary {
        graph: read.head().graph_head.scope.graph_instance,
        first_id: read.head().graph_head.allocated_count,
    });
    let configuration = read.collection_state()?.unwrap().configuration;
    let snapshot = kernel.current_scan_projection(&read)?;
    let (path, artifact) = snapshot.artifacts.first_key_value().unwrap();
    let changes = BTreeMap::from([(
        path.clone(),
        ArtifactChange::Upsert(Box::new(CapturedInput::new(artifact.clone()))),
    )]);
    let next = prepare_work(
        &snapshot,
        &changes,
        Some(&previous),
        &configuration.vector_selection,
        configuration.model.as_ref().unwrap().pipeline_digest,
        false,
    )?;
    assert!(next.force_recompute);
    assert_eq!(next.regeneration_job, Some(job));
    assert_eq!(next.pending.len(), 1);
    assert_eq!(
        next.recompute_boundary.as_ref().unwrap().first_id,
        previous.recompute_boundary.as_ref().unwrap().first_id
    );
    let full = prepare_work(
        &snapshot,
        &changes,
        Some(&previous),
        &configuration.vector_selection,
        configuration.model.as_ref().unwrap().pipeline_digest,
        true,
    )?;
    assert!(
        full.recompute_boundary.is_none(),
        "new forced rebuild cannot reuse a preceding work boundary"
    );
    assert!(
        full.regeneration_job.is_none(),
        "new full work cannot inherit an older job identity"
    );
    // Older canonical manifests omit the additive field and remain readable.
    previous.regeneration_job = None;
    previous.recompute_boundary = None;
    let bytes = previous.canonical_bytes()?;
    assert!(!String::from_utf8_lossy(&bytes).contains("regeneration_job"));
    assert!(SemanticWork::from_bytes(&bytes)?.regeneration_job.is_none());
    Ok(())
}

#[test]
fn bounded_drain_prioritizes_edits_and_docs_yields_on_pause_and_sweeps_once() -> Result<()> {
    let (_directory, kernel) = pending_fixture()?;
    for index in 0..64 {
        fs::write(
            kernel.root.join(format!("a_{index:02}.txt")),
            "authenticate\n",
        )?;
    }
    fs::write(
        kernel.root.join("README.md"),
        "# Authenticate\nauthenticate\n",
    )?;
    fs::write(kernel.root.join("z_recent.txt"), "authenticate\n")?;
    kernel.scheduled_index(false, false)?;
    fs::write(kernel.root.join("z_recent.txt"), "authenticate updated\n")?;
    assert!(
        kernel
            .scheduled_index_selected(false, false, Some(&["z_recent.txt".into()]), true)?
            .path_scoped
    );
    let orphan = kernel
        .store
        .directory()
        .join("objects/models")
        .join("f".repeat(64));
    fs::write(&orphan, b"unreferenced model capture")?;
    let observed = orphan.clone();
    let early_sweep = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let sweep_observation = early_sweep.clone();
    let with_progress = kernel.clone().with_index_progress(move |event| {
        if event.phase == "enrichment_committed" && !observed.exists() {
            sweep_observation.store(true, std::sync::atomic::Ordering::Release);
        }
    });
    let outcome =
        with_progress.run_scheduled_enrichment_bounded(8, Some(std::time::Duration::ZERO))?;
    assert_eq!(outcome.state, "enriched", "{:?}", outcome.error);
    let report = outcome.report.unwrap();
    assert_eq!(report.semantic_readiness.unwrap().completed_artifacts, 32);
    assert!(report.publish_us > 0);
    assert!(report.indexed_vectors.unwrap() > 0);
    assert!(report.maintenance_error.is_none());
    assert!(
        !early_sweep.load(std::sync::atomic::Ordering::Acquire),
        "sweep must wait for the drain boundary"
    );
    assert!(!orphan.exists());
    let read = kernel.current_reader()?;
    let work = read_work(&read, &kernel.store)?.unwrap();
    assert!(
        !work
            .pending
            .iter()
            .any(|pending| matches!(pending.path.as_str(), "README.md" | "z_recent.txt"))
    );
    work.validate()?;
    drop(read);
    let queue = airk_store::scheduler::Queue::new(&kernel.data_root);
    let owner = kernel.root_id();
    let paused = kernel.clone().with_index_progress(move |event| {
        if event.phase == "enrichment_committed" {
            queue.pause("default", &owner, true).unwrap();
        }
    });
    let outcome =
        paused.run_scheduled_enrichment_bounded(8, Some(std::time::Duration::from_secs(60)))?;
    assert_eq!(
        outcome
            .report
            .unwrap()
            .semantic_readiness
            .unwrap()
            .completed_artifacts,
        64
    );
    assert_eq!(kernel.run_scheduled_enrichment()?.state, "paused");
    kernel.schedule_pause(false)?;
    let outcome =
        kernel.run_scheduled_enrichment_bounded(8, Some(std::time::Duration::from_secs(60)))?;
    assert_eq!(
        outcome.report.unwrap().semantic_readiness.unwrap().state,
        SemanticState::Ready
    );
    Ok(())
}

#[test]
fn published_enrichment_reports_model_reclamation_failure() -> Result<()> {
    let (_directory, kernel) = pending_fixture()?;
    let blocked = kernel
        .store
        .directory()
        .join("objects/models")
        .join("f".repeat(64));
    fs::create_dir(&blocked)?;
    let outcome = kernel.run_scheduled_enrichment()?;
    assert_eq!(outcome.state, "enriched");
    let report = outcome
        .report
        .context("missing committed enrichment report")?;
    let failure = report
        .maintenance_error
        .context("missing model reclamation failure")?;
    assert_eq!(failure, "current_object_cleanup_failed");
    assert_eq!(
        kernel.status()?.semantic_readiness.state,
        SemanticState::Ready
    );
    assert!(blocked.is_dir());
    Ok(())
}

#[test]
fn direct_index_reports_sweep_failure_without_serializing_the_private_path() -> Result<()> {
    let (directory, kernel) = pending_fixture()?;
    let before = kernel.current_reader()?.token()?;
    let text = "authenticate changed retained text";
    fs::write(kernel.root().join("fixture.txt"), text)?;
    let alias_source = directory.path().join("unrelated-model-copy");
    fs::write(&alias_source, b"non-owned model object fixture")?;
    let blocked = kernel
        .store
        .directory()
        .join("objects/models")
        .join("f".repeat(64));
    fs::hard_link(&alias_source, &blocked)?;
    let private = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let observed = private.clone();
    let report = crate::diagnostics::with_private_index_maintenance_log(
        move |error| observed.borrow_mut().push(format!("{error:#}")),
        || kernel.index(),
    )?;
    assert_eq!(
        report.maintenance_error.as_deref(),
        Some("current_object_cleanup_failed")
    );
    let log = private.borrow();
    assert!(
        log.iter()
            .any(|cause| cause.contains(blocked.to_str().unwrap())),
        "{log:?}"
    );
    let json = serde_json::to_string(&report)?;
    let path = serde_json::to_string(blocked.to_str().unwrap())?;
    assert!(!json.contains(&path[1..path.len() - 1]), "{json}");
    let after = kernel.current_reader()?.token()?;
    assert_ne!(after, before);
    assert_eq!(after.sequence, report.generation);
    assert_eq!(
        kernel.read_file("fixture.txt", 1, 1, 1024)?.hits[0].text,
        text
    );
    assert!(blocked.exists());
    Ok(())
}

#[test]
fn drain_adapter_keeps_both_committed_generation_and_cleanup_outcome() -> Result<()> {
    let (_directory, kernel) = pending_fixture()?;
    let read = kernel.current_reader()?;
    let before = read.token()?;
    let configuration = read
        .collection_state()?
        .context("pending configuration missing")?
        .configuration;
    drop(read);
    let model = kernel.open_configured_model(
        configuration
            .model
            .as_ref()
            .context("fixture model missing")?,
    )?;
    let blocked = kernel
        .store
        .directory()
        .join("objects/models")
        .join("f".repeat(64));
    fs::create_dir(&blocked)?;
    let execution = crate::execution::acquire(&kernel.data_root)?;
    let result = kernel.drain_with_failure_record(
        &model,
        &configuration.vector_selection,
        &mut EmbeddingCacheStats::default(),
        1,
        None,
        DrainAdmission {
            execution: &execution,
            deadline: None,
            expected_publication: Some(before),
        },
    )?;
    let after = kernel.current_reader()?.token()?;
    assert_ne!(after, before);
    assert_eq!(result.generation, Some(after.sequence));
    assert_eq!(
        result.maintenance_error.as_deref(),
        Some("current_object_cleanup_failed")
    );
    assert!(blocked.is_dir());
    Ok(())
}

#[test]
fn public_resume_keeps_committed_generation_and_content_free_cleanup_outcome() -> Result<()> {
    let (_directory, kernel) = pending_fixture()?;
    let before = kernel.current_reader()?.token()?;
    let blocked = kernel
        .store
        .directory()
        .join("objects/models")
        .join("f".repeat(64));
    fs::create_dir(&blocked)?;

    let result = kernel.resume_current_enrichment()?;
    let after = kernel.current_reader()?.token()?;
    assert_ne!(before, after);
    assert_eq!(result.generation, Some(after.sequence));
    assert_eq!(
        result.maintenance_error.as_deref(),
        Some("current_object_cleanup_failed")
    );
    let serialized = serde_json::to_string(&result)?;
    let private_path = serde_json::to_string(blocked.to_str().unwrap())?;
    assert!(!serialized.contains(&private_path[1..private_path.len() - 1]));
    assert!(blocked.is_dir());
    Ok(())
}

#[test]
fn semantic_replacement_reports_cleanup_even_when_no_work_is_queued() -> Result<()> {
    let (_directory, kernel) = pending_fixture()?;
    let before = kernel.current_reader()?.token()?;
    let blocked = kernel
        .store
        .directory()
        .join("objects/models")
        .join("f".repeat(64));
    fs::create_dir(&blocked)?;
    kernel.configure_vectors(false)?;
    let result = kernel.replace_semantic_state()?;
    let after = kernel.current_reader()?.token()?;
    assert_ne!(after, before);
    assert_eq!(
        result.revision,
        Some(super::super::runtime::revision(after))
    );
    assert_eq!(
        result.maintenance_error.as_deref(),
        Some("current_object_cleanup_failed")
    );
    assert_eq!(
        kernel.status()?.semantic_readiness.state,
        SemanticState::Disabled
    );
    assert!(blocked.is_dir());
    assert!(kernel.index()?.fully_ready_us.is_none());
    Ok(())
}

#[test]
fn semantic_drain_refuses_to_observe_readiness_for_a_newer_publication() -> Result<()> {
    let (_directory, kernel) = pending_fixture()?;
    let read = kernel.current_reader()?;
    let before = read.token()?;
    let configuration = read
        .collection_state()?
        .context("pending configuration missing")?
        .configuration;
    drop(read);
    let model = kernel.open_configured_model(
        configuration
            .model
            .as_ref()
            .context("fixture model missing")?,
    )?;
    kernel.resume_current_enrichment()?;
    let after = kernel.current_reader()?.token()?;
    assert_ne!(after, before);
    assert_eq!(
        kernel.status()?.semantic_readiness.state,
        SemanticState::Ready
    );
    let execution = crate::execution::acquire(&kernel.data_root)?;
    let result = kernel.drain_with_failure_record(
        &model,
        &configuration.vector_selection,
        &mut EmbeddingCacheStats::default(),
        1,
        None,
        DrainAdmission {
            execution: &execution,
            deadline: None,
            expected_publication: Some(before),
        },
    )?;
    assert!(result.generation.is_none());
    assert!(result.publication.is_none());
    assert_eq!(kernel.current_reader()?.token()?, after);
    Ok(())
}

#[test]
fn secondary_writer_contention_preserves_primary_permission_and_corruption_errors() -> Result<()> {
    let (_directory, kernel) = pending_fixture()?;
    let token = kernel.current_reader()?.token()?;
    let database = rusqlite::Connection::open_with_flags(
        kernel.store.directory().join("index.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
    )?;
    let (encoding, body): (i64, Vec<u8>) =
        database.query_row("SELECT encoding, body FROM payloads", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
    assert_eq!(
        database.execute(
            "UPDATE payloads SET encoding=0, body=zeroblob(raw_bytes)",
            []
        )?,
        1
    );
    let corrupt = {
        let read = kernel.current_reader()?;
        let artifact = read
            .artifact("fixture.txt")?
            .context("fixture artifact missing")?;
        read.load_retained(&artifact).unwrap_err()
    };
    assert_eq!(
        database.execute(
            "UPDATE payloads SET encoding=?1, body=?2",
            rusqlite::params![encoding, body]
        )?,
        1
    );
    drop(database);
    let writer = kernel.store.lock()?;
    let permission = anyhow::Error::new(std::io::Error::new(
        ErrorKind::PermissionDenied,
        "primary source permission fixture",
    ));
    for (original, expected, permission) in [
        (
            permission,
            "primary source permission fixture",
            Some(ErrorKind::PermissionDenied),
        ),
        (corrupt, "index payload does not match its digest", None),
    ] {
        let error = kernel.semantic_failure(original);
        assert!(
            error
                .downcast_ref::<crate::CurrentGateContention>()
                .is_none(),
            "{error:#}"
        );
        assert_eq!(
            error
                .downcast_ref::<std::io::Error>()
                .map(|error| error.kind()),
            permission
        );
        let message = format!("{error:#}");
        assert!(message.contains(expected), "{message}");
        assert!(
            message.contains("record failed semantic enrichment also failed: index writer locked"),
            "{message}"
        );
        let read = kernel.current_reader()?;
        assert_eq!(read.token()?, token);
        assert!(read_work(&read, &kernel.store)?.unwrap().failure.is_none());
    }
    drop(writer);
    assert_eq!(
        kernel.status()?.publication.unwrap().token,
        super::super::runtime::revision(token)
    );
    Ok(())
}

#[test]
fn drain_validation_failure_is_not_replaced_by_failure_recording_quota_pressure() -> Result<()> {
    let (_directory, kernel) = pending_fixture()?;
    let execution = crate::execution::acquire(&kernel.data_root)?;
    let read = kernel.current_reader()?;
    let configuration = read.collection_state()?.unwrap().configuration;
    let model = EmbeddingModel::open_objects(
        kernel.store.directory(),
        configuration.model.as_ref().unwrap(),
    )?;
    let quota = kernel.collection_quota()?;
    let status = quota.status()?;
    let allocated = &status.collections["default"];
    let mut policy = quota.policy()?;
    policy.collections.insert(
        "default".into(),
        allocated.used_bytes + allocated.reserved_bytes,
    );
    quota.configure(policy)?;
    let token = read.token()?;
    let mut selection = configuration.vector_selection;
    selection
        .exclusions
        .push(airk_core::vector_selection::VectorExclusionRule {
            id: "different-selection".into(),
            basename: Some("unrelated.txt".into()),
            ..Default::default()
        });
    let error = kernel
        .drain_with_failure_record(
            &model,
            &selection,
            &mut EmbeddingCacheStats::default(),
            1,
            None,
            DrainAdmission {
                execution: &execution,
                deadline: None,
                expected_publication: None,
            },
        )
        .unwrap_err();
    assert!(
        error
            .downcast_ref::<crate::CurrentGateContention>()
            .is_none(),
        "{error:#}"
    );
    assert!(
        format!("{error:#}").contains("pending semantic work differs from current configuration"),
        "{error:#}"
    );
    assert!(
        format!("{error:#}").contains(
            "record failed semantic enrichment also failed: quota reservation must be positive"
        ),
        "{error:#}"
    );
    let read = kernel.current_reader()?;
    assert_eq!(read.token()?, token);
    assert!(read_work(&read, &kernel.store)?.unwrap().failure.is_none());
    Ok(())
}

#[test]
fn resolved_gate_contention_does_not_publish_failed_semantic_state() -> Result<()> {
    let (_directory, kernel) = pending_fixture()?;
    let read = kernel.current_reader()?;
    let token = read.token()?;
    let scope = read.head().scope.clone();
    let quota = kernel.collection_quota()?;
    let writer = kernel.store.lock()?;
    let capacity = kernel.store.current_database_capacity(&scope)?;
    let original = kernel
        .store
        .current_write(&writer, &quota, &scope, capacity)
        .err()
        .context("fixture gate was not held")?;
    assert!(
        original
            .downcast_ref::<crate::CurrentGateContention>()
            .is_some()
    );
    drop(writer);
    drop(read);
    // Contention can clear before the failure handler runs. It still must not
    // turn temporary publication exclusion into durable failed semantic work.
    let error = kernel.semantic_failure(original);
    assert!(
        error
            .downcast_ref::<crate::CurrentGateContention>()
            .is_some()
    );
    let read = kernel.current_reader()?;
    assert_eq!(read.token()?, token);
    assert!(read_work(&read, &kernel.store)?.unwrap().failure.is_none());
    drop(read);
    kernel.resume_current_enrichment()?;
    assert_eq!(
        kernel.status()?.semantic_readiness.state,
        SemanticState::Ready
    );
    Ok(())
}

#[test]
fn model_open_failure_keeps_its_cause_when_recording_also_fails() -> Result<()> {
    let (_directory, kernel) = pending_fixture()?;
    let read = kernel.current_reader()?;
    let objects = read
        .collection_state()?
        .unwrap()
        .configuration
        .model
        .unwrap();
    let object = &objects.assets[&airk_core::model_objects::ModelAssetName::VocabularyJson];
    let path = kernel
        .store
        .directory()
        .join("objects/models")
        .join(object.sha256.to_string());
    let bytes = fs::read(&path)?;
    fs::write(&path, vec![b'x'; bytes.len()])?;
    let token = read.token()?;
    drop(read);
    let _writer = kernel.store.lock()?;
    for scheduled in [false, true] {
        let error = if scheduled {
            kernel.resume_current_enrichment_batches(1).unwrap_err()
        } else {
            kernel.resume_current_enrichment().unwrap_err()
        };
        let message = format!("{error:#}");
        assert!(
            message.contains("model object digest or length mismatch"),
            "{message}"
        );
        assert!(
            message.contains("record failed semantic enrichment also failed: index writer locked"),
            "{message}"
        );
        assert!(
            error
                .downcast_ref::<crate::CurrentGateContention>()
                .is_none()
        );
    }
    assert_eq!(fs::read(&path)?, vec![b'x'; bytes.len()]);
    let read = kernel.current_reader()?;
    assert_eq!(read.token()?, token);
    assert!(read_work(&read, &kernel.store)?.unwrap().failure.is_none());
    Ok(())
}

#[test]
fn service_vector_repair_reports_a_shared_key_deferred_then_repairs_it_after_full_discovery()
-> Result<()> {
    use airk_core::vector_selection::VectorExclusionRule;
    use airk_store::current::plain_writer::PlainPublication;

    let (_directory, local) = pending_fixture()?;
    fs::write(local.root().join("outside.txt"), "authenticate\n")?;
    let kernel = Kernel::open_service_collection(
        local.root(),
        Some(local.data_root.clone()),
        "repair-fixture",
    )?;
    kernel
        .index()
        .context("publish the initial two ready aliases")?;
    let original = kernel.store.plain_read()?;
    assert_eq!(
        original.reader().rows_for_paths(&["fixture.txt".into()])?,
        [0]
    );
    assert_eq!(
        original.reader().rows_for_paths(&["outside.txt".into()])?,
        [0]
    );
    drop(original);

    let selection = VectorSelectionPolicy {
        exclusions: vec![VectorExclusionRule {
            id: "exclude-fixture-sibling".into(),
            basename: Some("outside.txt".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    kernel.configure_vector_selection(selection.clone())?;
    {
        let read = kernel.store.plain_read()?;
        let mut configuration = read
            .collection_state()?
            .context("fixture state")?
            .configuration;
        configuration.vector_selection = selection;
        drop(read);
        // The progressive writer may publish configuration before it reaches
        // the old file excluded by that configuration.
        let lock = kernel.store.lock()?;
        kernel
            .store
            .plain_writer(&lock)?
            .publish(PlainPublication {
                changes: vec![],
                resources: vec![],
                configuration: Some(&configuration),
                recount: true,
            })?;
    }
    let subset = kernel.begin_service_vector_regeneration(Sha256Digest::from_bytes([41; 32]))?;
    assert_eq!(subset.selected_artifacts, 1);
    let report = kernel.service_enrichment_turn()?;
    assert_eq!(report.embedding_inferences, 0);
    let failure = "repair incomplete for 1 shared items outside the current selection";
    assert_eq!(
        report.semantic_readiness.unwrap().failure.as_deref(),
        Some(failure)
    );
    assert_eq!(
        kernel.status()?.semantic_readiness.failure.as_deref(),
        Some(failure)
    );
    let unchanged = kernel.index_service_sources()?;
    assert_eq!(
        unchanged.semantic_readiness.unwrap().failure.as_deref(),
        Some(failure),
        "an ordinary source pass must preserve the completed deferred report"
    );
    assert_eq!(
        kernel.status()?.semantic_readiness.failure.as_deref(),
        Some(failure)
    );
    let deferred = kernel.store.plain_read()?;
    assert_eq!(
        deferred.reader().rows_for_paths(&["fixture.txt".into()])?,
        [0]
    );
    assert_eq!(
        deferred.reader().rows_for_paths(&["outside.txt".into()])?,
        [0]
    );
    drop(deferred);

    kernel.configure_vector_selection(VectorSelectionPolicy::default())?;
    kernel
        .index_service_sources()
        .context("complete discovery with both files eligible")?;
    let full = kernel.begin_service_vector_regeneration(Sha256Digest::from_bytes([42; 32]))?;
    assert_eq!(full.selected_artifacts, 2);
    let pin = kernel.current_reader()?;
    let report = kernel.service_enrichment_turn()?;
    assert_eq!(report.embedding_inferences, 1);
    let readiness = report.semantic_readiness.unwrap();
    assert_eq!(readiness.state, SemanticState::Ready);
    assert_eq!(readiness.completed_artifacts, 2);
    assert!(readiness.failure.is_none());
    let repaired = kernel.store.plain_read()?;
    let a = repaired.reader().rows_for_paths(&["fixture.txt".into()])?;
    assert_eq!(a, [1]);
    assert_eq!(
        repaired.reader().rows_for_paths(&["outside.txt".into()])?,
        a
    );
    let (_, old_generation, rows_with_retirements) = repaired.reader().vector_setup()?.unwrap();
    assert_eq!(rows_with_retirements, 2);
    assert!(repaired.resource("vector-retired-slots")?.is_some());
    let old_file = kernel
        .store
        .directory()
        .join(format!("vectors-{old_generation}.f32"));
    drop(repaired);
    assert!(kernel.maintain_current()?.pending);
    assert!(
        old_file.is_file(),
        "the reader still pins its physical generation"
    );
    drop(pin);
    let quota = airk_store::quota::Quota::for_store(&kernel.store)?;
    let bytes = fs::read(&old_file)?;
    let before = quota.status()?;
    let mut limited = airk_store::quota::QuotaPolicy::default();
    // The dense replacement is a 64-byte header and one two-f32 row.
    limited.collections.insert(
        "repair-fixture".into(),
        before.collections["repair-fixture"].used_bytes + 71,
    );
    quota.configure(limited)?;
    let blocked = kernel.maintain_current()?;
    assert!(blocked.pending);
    assert_eq!(blocked.removed_files, 0);
    assert_eq!(fs::read(&old_file)?, bytes);
    let still_repaired = kernel.store.plain_read()?;
    let (_, generation, rows) = still_repaired.reader().vector_setup()?.unwrap();
    assert_eq!((generation, rows), (old_generation, 2));
    assert!(still_repaired.resource("vector-retired-slots")?.is_some());
    drop(still_repaired);
    quota.configure(airk_store::quota::QuotaPolicy::default())?;

    let reclaimed = kernel.maintain_current()?;
    assert!(!reclaimed.pending);
    assert!(reclaimed.removed_bytes >= 8);
    assert!(!old_file.exists());
    let compact = kernel.store.plain_read()?;
    assert!(compact.resource("vector-retired-slots")?.is_none());
    let (_, generation, rows) = compact.reader().vector_setup()?.unwrap();
    assert_eq!((generation, rows), (old_generation + 1, 1));
    assert_eq!(
        compact
            .reader()
            .rows_for_paths(&["fixture.txt".into(), "outside.txt".into()])?,
        [0]
    );
    Ok(())
}

#[test]
fn repaired_vector_generation_survives_writer_open_and_reconfiguration_while_pinned() -> Result<()>
{
    let (_directory, local) = pending_fixture()?;
    let kernel = Kernel::open_service_collection(
        local.root(),
        Some(local.data_root.clone()),
        "reconfigure-repair-fixture",
    )?;
    kernel.index()?;
    let reader = kernel.current_reader()?;
    kernel.begin_service_vector_regeneration(Sha256Digest::from_bytes([51; 32]))?;
    let report = kernel.service_enrichment_turn()?;
    assert_eq!(report.embedding_inferences, 1);

    let repaired = kernel.store.plain_read()?;
    let (setup, generation, rows) = repaired.reader().vector_setup()?.unwrap();
    assert_eq!(rows, 2);
    assert!(repaired.resource("vector-retired-slots")?.is_some());
    drop(repaired);
    let old_path = kernel
        .store
        .directory()
        .join(format!("vectors-{generation}.f32"));

    {
        let lock = kernel.store.lock()?;
        // Use the same writer as shared-model reconfiguration, which does not
        // require the separate collection-local model replacement gate.
        let mut writer = kernel.store.plain_writer(&lock)?;
        assert!(writer.configure_vectors(None)?);
        drop(writer);
        kernel.store.reclaim_obsolete_vector_generations(&lock)?;
        let mut reopened = kernel.store.plain_writer(&lock)?;
        assert!(reopened.configure_vectors(Some(&setup))?);
        drop(reopened);
        kernel.store.reclaim_obsolete_vector_generations(&lock)?;
    }
    assert!(old_path.is_file());
    assert!(kernel.maintain_current()?.pending);
    let (hits, _) = reader.ranked_vector_units(setup.pipeline, &[1.0, 0.0], None, None, 4, 4)?;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].path, "fixture.txt");
    let active = kernel.store.plain_read()?;
    let (_, next, rows) = active.reader().vector_setup()?.unwrap();
    assert_eq!((next, rows), (generation + 1, 0));
    drop(active);

    drop(reader);
    let sweep = kernel.maintain_current()?;
    assert!(!sweep.pending);
    assert_eq!(sweep.removed_files, 1);
    assert!(!old_path.exists());
    Ok(())
}

#[test]
fn source_edit_leaves_approved_repair_and_finishes_as_ordinary_pending_work() -> Result<()> {
    use airk_store::index::VectorState;

    let (_directory, local) = pending_fixture()?;
    fs::write(local.root().join("stable.txt"), "stable authenticate\n")?;
    let kernel = Kernel::open_service_collection(
        local.root(),
        Some(local.data_root.clone()),
        "changed-repair-fixture",
    )?;
    kernel.index()?;
    let job = Sha256Digest::from_bytes([61; 32]);
    kernel.begin_service_vector_regeneration(job)?;
    let before = read_plain_work(&kernel.store.plain_read()?)?.unwrap();
    assert_eq!(before.regeneration_job, Some(job));
    assert_eq!(
        before
            .pending
            .iter()
            .map(|item| item.path.as_str())
            .collect::<Vec<_>>(),
        ["fixture.txt", "stable.txt"]
    );

    fs::write(
        kernel.root().join("fixture.txt"),
        "new bytes authenticate\n",
    )?;
    kernel.index_service_sources()?;
    let edited = kernel.store.plain_read()?;
    let after = read_plain_work(&edited)?.unwrap();
    assert_eq!(after.regeneration_job, Some(job));
    assert_eq!(after.recompute_boundary, before.recompute_boundary);
    assert_eq!(after.selection_digest, before.selection_digest);
    assert_eq!(after.pending, before.pending[1..]);
    assert_eq!(
        edited.reader().file("fixture.txt")?.unwrap().vector_state,
        VectorState::Pending
    );
    drop(edited);

    let (_, repaired) = kernel.resume_current_enrichment_batches_bounded(1, None)?;
    assert_eq!(repaired.embedding_inferences, 1);
    let intermediate = kernel.store.plain_read()?;
    assert_eq!(
        read_plain_work(&intermediate)?.unwrap().regeneration_job,
        Some(job)
    );
    assert_eq!(
        intermediate
            .reader()
            .file("fixture.txt")?
            .unwrap()
            .vector_state,
        VectorState::Pending
    );
    assert_eq!(
        repaired.semantic_readiness.unwrap().state,
        SemanticState::Partial
    );
    drop(intermediate);

    let ordinary = kernel.resume_current_enrichment()?;
    let committed = kernel.store.plain_read()?;
    assert_eq!(ordinary.generation, Some(committed.sequence()));
    assert_eq!(committed.reader().units("fixture.txt")?.len(), 1);
    let work = read_plain_work(&committed)?.unwrap();
    assert!(work.regeneration_job.is_none());
    assert!(work.pending.is_empty());
    assert_eq!(
        committed
            .reader()
            .file("fixture.txt")?
            .unwrap()
            .vector_state,
        VectorState::Done
    );
    assert_eq!(
        ordinary.semantic_readiness.unwrap().state,
        SemanticState::Ready
    );
    Ok(())
}
