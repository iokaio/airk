// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_kernel::current::{CurrentUpdater, SemanticUpdate};
use airk_retrieval::model::{EmbeddingCacheContext, EmbeddingCacheStats, EmbeddingModel};
use airk_store::current::CurrentToken;
use airk_store::current::postings::Lookup;

struct PlainFixture {
    source: std::path::PathBuf,
    kernel: airk_kernel::Kernel,
    store: FileStore,
    directory: tempfile::TempDir,
}

impl PlainFixture {
    fn new(files: &[(&str, &str)]) -> Result<Self> {
        let directory = unlinked_tempdir()?;
        let source = directory.path().join("source");
        let data = directory.path().join("data");
        std::fs::create_dir(&source)?;
        for (path, text) in files {
            std::fs::write(source.join(path), text)?;
        }
        let kernel = airk_kernel::Kernel::open(&source, Some(data.clone()))?;
        kernel.configure_vectors(false)?;
        kernel.initialize()?;
        let store = FileStore::new(data.join("collections-1.2/default"));
        Ok(Self {
            directory,
            source,
            kernel,
            store,
        })
    }

    fn read(&self) -> Result<Arc<airk_store::current::CurrentRead>> {
        let root = self.source.canonicalize()?;
        let scope = self
            .store
            .current_scope(
                root.to_str().context("fixture root is not UTF-8")?,
                "default",
            )?
            .context("fixture has no plain publication")?;
        self.store.current_read(&scope)
    }
}

fn configuration() -> airk_store::current::collection::CollectionConfiguration {
    airk_store::current::collection::CollectionConfiguration {
        retained_profile: None,
        source_policy_digest: None,
        roots: Default::default(),
        extractor_version: "current-update-test/1".into(),
        extraction_policy_digest: Sha256Digest::from_bytes([42; 32]),
        index_detail: airk_core::extraction::IndexDetail::Balanced,
        vector_selection: Default::default(),
        model: None,
    }
}

fn upsert(fixture: &Fixture, path: &str, text: &str) -> Result<ArtifactChange> {
    Ok(ArtifactChange::Upsert(Box::new(
        retained_lexical_artifact(fixture, path, text)?.1,
    )))
}

fn updater<'a>(
    fixture: &'a Fixture,
    lock: &'a airk_store::WriterLock,
    reservation: &'a Reservation,
) -> CurrentUpdater<'a> {
    CurrentUpdater {
        store: &fixture.store,
        quota: &fixture.quota,
        scope: &fixture.scope,
        writer: lock,
        reservation,
        configuration: None,
    }
}

fn search(fixture: &Fixture, text: &str) -> Result<airk_kernel::current::CurrentLexicalEvidence> {
    let read = fixture.store.current_read(&fixture.scope)?;
    let query = SearchQuery {
        text: text.into(),
        path_prefix: None,
        limit: 10,
        max_bytes: 4096,
    };
    let lexical = airk_kernel::current::open_selected_lexical(&fixture.store, &read)?;
    airk_kernel::current::materialize_lexical(
        &fixture.store,
        &read,
        &query,
        lexical.search(&query)?,
    )
}

#[test]
fn coordinator_publishes_only_changed_paths_and_reclaims_old_lexical_files() -> Result<()> {
    let fixture = PlainFixture::new(&[("a.txt", "alpha body"), ("b.txt", "beta body")])?;
    let first = fixture
        .kernel
        .index()?
        .current
        .context("initial work missing")?;
    assert_eq!(
        (
            first.changed_artifacts,
            first.lexical_documents,
            first.graph_records
        ),
        (2, 2, 0)
    );
    let read = fixture.read()?;
    let initial_token = read.token()?;
    let counts = read
        .collection_state()?
        .context("initial state missing")?
        .counts;
    assert_eq!(
        (
            counts.files,
            counts.chunks,
            counts.facts,
            counts.source_bytes
        ),
        (2, 2, 0, 19)
    );
    let unchanged = serde_json::to_value(read.artifact("b.txt")?)?;
    let query = |text: &str| SearchQuery {
        text: text.into(),
        path_prefix: None,
        limit: 10,
        max_bytes: 4096,
    };
    assert_eq!(
        fixture.kernel.search(&query("alpha"))?.hits[0]
            .citation
            .path,
        "a.txt"
    );
    drop(read);

    std::fs::write(fixture.source.join("a.txt"), "gamma body")?;
    let next = fixture
        .kernel
        .index()?
        .current
        .context("edit work missing")?;
    assert_eq!(
        (
            next.changed_artifacts,
            next.lexical_documents,
            next.graph_records
        ),
        (1, 1, 0)
    );
    let read = fixture.read()?;
    assert_eq!(
        read.collection_state()?
            .context("updated state missing")?
            .counts,
        counts
    );
    assert!(read.require_token(&initial_token).is_err());
    assert_eq!(serde_json::to_value(read.artifact("b.txt")?)?, unchanged);
    assert_eq!(
        read.lookup_paths(Lookup::Files, "", None, 10)?.paths,
        ["a.txt", "b.txt"]
    );
    assert!(!fixture.store.directory().join("lexical-0").exists());
    assert!(!fixture.store.directory().join("lexical-1").exists());
    assert!(fixture.kernel.search(&query("alpha"))?.hits.is_empty());
    assert_eq!(
        fixture.kernel.search(&query("gamma"))?.hits[0].text,
        "gamma body"
    );
    assert_eq!(
        fixture.kernel.search(&query("beta"))?.hits[0].citation.path,
        "b.txt"
    );
    Ok(())
}

#[test]
fn coordinator_reuses_shared_vectors_tombstones_and_resurrects_exact_ids() -> Result<()> {
    let model_dir = unlinked_tempdir()?;
    let vocabulary = serde_json::to_vec(&serde_json::json!({
        "alpha": [1.,0.,0.,0.,0.,0.,0.,0.],
        "beta": [0.,1.,0.,0.,0.,0.,0.,0.],
        "gamma": [0.,0.,1.,0.,0.,0.,0.,0.]
    }))?;
    std::fs::write(model_dir.path().join("vocabulary.json"), &vocabulary)?;
    std::fs::write(
        model_dir.path().join("model.json"),
        serde_json::to_vec(&serde_json::json!({
            "schema": 1, "name": "original-current-update-fixture", "license": "Apache-2.0",
            "dimensions": DIMENSIONS, "sha256": format!("{:x}", Sha256::digest(&vocabulary))
        }))?,
    )?;
    let model = EmbeddingModel::open(model_dir.path())?;
    let objects = airk_retrieval::model::inspect_object_plan(model_dir.path())?;
    let fixture = Fixture::with_pipeline(objects.pipeline_digest)?;
    let reservation = fixture.quota.reserve(&fixture.scope.collection, 1 << 20)?;
    airk_store::model_objects::ModelObjects::new(fixture.store.directory()).retain(
        model_dir.path(),
        &objects,
        &reservation,
    )?;
    drop(reservation);
    let selection = airk_core::vector_selection::VectorSelectionPolicy::default();
    let mut applied = configuration();
    applied.model = Some(objects.clone());
    let initial = fixture.store.current_read(&fixture.scope)?.token()?;
    let lock = fixture.store.lock()?;
    fixture
        .store
        .current_write(&lock, &fixture.quota, &fixture.scope, CAPACITY)?
        .initialize_collection(&initial, &applied)?;
    drop(lock);
    let apply = |changes: Vec<ArtifactChange>| -> Result<EmbeddingCacheStats> {
        let reservation = fixture
            .quota
            .reserve(&fixture.scope.collection, 512 << 20)?;
        let lock = fixture.store.lock()?;
        let mut stats = EmbeddingCacheStats::default();
        updater(&fixture, &lock, &reservation).apply(
            &changes,
            Some(SemanticUpdate {
                model: &model,
                objects: objects.clone(),
                selection: &selection,
                defer: false,
                cache: EmbeddingCacheContext {
                    cache: None,
                    bypass: false,
                    stats: &mut stats,
                    max_workers: 1,
                    working_memory_bytes: 128 << 20,
                },
            }),
        )?;
        Ok(stats)
    };
    let cold = apply(vec![
        upsert(&fixture, "a.txt", "alpha")?,
        upsert(&fixture, "b.txt", "alpha")?,
        upsert(&fixture, "c.txt", "beta")?,
    ])?;
    assert_eq!(cold.vector_graph_nodes, 2);
    assert_eq!(cold.vector_reused_inputs, 1);
    use airk_kernel::current::{CurrentSearchMode, search_current};
    let current_search = |mode, prefix, max_bytes, expected: Option<&CurrentToken>| {
        search_current(
            &fixture.store,
            &fixture.scope,
            expected,
            mode,
            &SearchQuery {
                text: "alpha".into(),
                path_prefix: prefix,
                limit: 10,
                max_bytes,
            },
            Arc::new(|_| Ok(())),
        )
    };
    let vector = current_search(CurrentSearchMode::Vector, None, 4096, None)?;
    assert_eq!(vector.hits.len(), 3);
    assert_eq!(vector.hits[0].citation.path, "a.txt");
    assert_eq!(vector.hits[1].citation.path, "b.txt");
    let hybrid = current_search(CurrentSearchMode::Hybrid, None, 4096, Some(&vector.token))?;
    assert_eq!(hybrid.hits.len(), 3);
    assert_eq!(hybrid.token, vector.token);
    // Scope selection must rank beta even though alpha is globally nearer.
    let scoped = current_search(CurrentSearchMode::Vector, Some("c.".into()), 4096, None)?;
    assert_eq!(scoped.hits.len(), 1);
    assert_eq!(scoped.hits[0].text, "beta");
    assert!(!scoped.truncated);
    assert!(
        current_search(
            CurrentSearchMode::Vector,
            Some("absent/".into()),
            4096,
            None
        )?
        .hits
        .is_empty()
    );
    let tiny = current_search(CurrentSearchMode::Hybrid, None, 3, None)?;
    assert_eq!(tiny.hits.len(), 1);
    assert_eq!(tiny.hits[0].text, "alp");
    assert!(tiny.truncated && tiny.hits[0].truncated);
    let descriptor = model.cache_descriptor()?;
    let alpha = airk_core::embedding::embedding_key(&descriptor, b"alpha")?;
    let beta = airk_core::embedding::embedding_key(&descriptor, b"beta")?;
    let read = fixture.store.current_read(&fixture.scope)?;
    let alpha_id = read.vector_binding(alpha)?.unwrap().graph_id;
    assert_eq!(
        read.collection_state()?.unwrap().configuration.model,
        Some(objects.clone())
    );
    let beta_id = read.vector_binding(beta)?.unwrap().graph_id;
    let pointers = read.vector_occurrence_pointers(alpha)?.unwrap();
    assert_eq!(pointers.len(), 2);
    assert_eq!(
        read.occurrence_hit(&fixture.store, &pointers[0])?.text,
        "alpha"
    );
    drop(read);
    let changed = apply(vec![
        upsert(&fixture, "a.txt", "gamma")?,
        ArtifactChange::Delete("b.txt".into()),
    ])?;
    assert_eq!(changed.vector_graph_nodes, 1);
    assert!(current_search(CurrentSearchMode::Vector, None, 4096, Some(&vector.token)).is_err());
    let refreshed = current_search(CurrentSearchMode::Hybrid, None, 4096, None)?;
    assert!(
        refreshed
            .hits
            .iter()
            .all(|hit| hit.citation.path != "b.txt" && hit.text != "alpha")
    );
    let read = fixture.store.current_read(&fixture.scope)?;
    assert!(!read.read(alpha_id)?.live);
    assert!(read.occurrence_hit(&fixture.store, &pointers[0]).is_err());
    assert_eq!(read.vector_binding(beta)?.unwrap().graph_id, beta_id);
    assert!(read.read(beta_id)?.live);
    drop(read);
    let restored = apply(vec![upsert(&fixture, "d.txt", "alpha")?])?;
    assert_eq!(restored.vector_graph_nodes, 0);
    assert_eq!(restored.inferences, 0);
    let read = fixture.store.current_read(&fixture.scope)?;
    assert_eq!(read.vector_binding(alpha)?.unwrap().graph_id, alpha_id);
    assert!(read.read(alpha_id)?.live);
    assert_eq!(
        read.vector_occurrence_pointers(alpha)?.unwrap()[0].path,
        "d.txt"
    );
    drop(read);
    assert_eq!(search(&fixture, "alpha")?.hits[0].citation.path, "d.txt");
    let restored = current_search(CurrentSearchMode::Vector, None, 4096, None)?;
    assert_eq!(restored.hits[0].citation.path, "d.txt");
    // Shared current gates prevent observing an applying writer, and a corrupt
    // retained source cannot be replaced with the live workspace's contents.
    let lock = fixture.store.lock()?;
    let writer = fixture
        .store
        .current_write(&lock, &fixture.quota, &fixture.scope, CAPACITY)?;
    assert!(current_search(CurrentSearchMode::Vector, None, 4096, None).is_err());
    drop(writer);
    drop(lock);
    let source = fixture
        .store
        .current_read(&fixture.scope)?
        .artifact("d.txt")?
        .unwrap()
        .content_hash;
    std::fs::write(
        fixture
            .store
            .directory()
            .join("objects/sources")
            .join(source),
        b"wrong",
    )?;
    assert!(current_search(CurrentSearchMode::Vector, None, 4096, None).is_err());
    Ok(())
}

#[test]
fn current_search_handles_lexical_only_state_and_validates_exact_tokens() -> Result<()> {
    use airk_kernel::current::{CurrentSearchMode, search_current};
    let fixture = PlainFixture::new(&[("a.txt", "alpha body")])?;
    fixture.kernel.index()?;
    let read = fixture.read()?;
    let scope = read.head().scope.clone();
    let token = read.token()?;
    drop(read);
    let query = SearchQuery {
        text: "alpha".into(),
        path_prefix: None,
        limit: 1,
        max_bytes: 100,
    };
    let search = |mode, token| {
        search_current(
            &fixture.store,
            &scope,
            token,
            mode,
            &query,
            Arc::new(|_| Ok(())),
        )
    };
    let response = search(CurrentSearchMode::Lexical, Some(&token))?;
    assert_eq!(response.hits[0].text, "alpha body");
    assert!(!response.truncated);
    assert!(search(CurrentSearchMode::Vector, None).is_err());
    assert!(search(CurrentSearchMode::Hybrid, None).is_err());
    let mut foreign = token;
    foreign.sequence += 1;
    assert!(search(CurrentSearchMode::Lexical, Some(&foreign)).is_err());
    Ok(())
}

#[test]
fn coordinator_admission_and_captured_source_failures_leave_the_head_unchanged() -> Result<()> {
    let fixture = Fixture::new()?;
    let changes = [upsert(&fixture, "a.txt", "alpha")?];
    let before = fixture.store.current_read(&fixture.scope)?.token()?;
    // Metadata plus even the minimum private graph cannot fit this admission,
    // independently of how the overlay adapts to a larger reservation.
    let reservation = fixture.quota.reserve(&fixture.scope.collection, 16 << 10)?;
    let lock = fixture.store.lock()?;
    assert!(
        updater(&fixture, &lock, &reservation)
            .apply(&changes, None)
            .is_err()
    );
    drop(lock);
    drop(reservation);
    assert_eq!(fixture.store.current_read(&fixture.scope)?.token()?, before);
    assert!(!fixture.store.directory().join("lexical-1").exists());
    let ArtifactChange::Upsert(input) = &changes[0] else {
        unreachable!()
    };
    std::fs::write(
        fixture
            .store
            .directory()
            .join("objects/sources")
            .join(&input.artifact.content_hash),
        b"wrong",
    )?;
    let reservation = fixture
        .quota
        .reserve(&fixture.scope.collection, 512 << 20)?;
    let lock = fixture.store.lock()?;
    assert!(
        updater(&fixture, &lock, &reservation)
            .apply(&changes, None)
            .is_err()
    );
    drop(lock);
    drop(reservation);
    assert_eq!(fixture.store.current_read(&fixture.scope)?.token()?, before);
    assert!(search(&fixture, "alpha")?.hits.is_empty());
    Ok(())
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
enum CrashPoint {
    Prepared,
    Applying,
    Committed,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CrashCase {
    data: std::path::PathBuf,
    scope: CurrentScope,
    point: CrashPoint,
}

#[test]
fn coordinator_process_child() -> Result<()> {
    use airk_kernel::current::CurrentUpdateStage;
    let Ok(encoded) = std::env::var("AIRK_CURRENT_UPDATER_CASE") else {
        return Ok(());
    };
    let case: CrashCase = serde_json::from_str(&encoded)?;
    let stop = match case.point {
        CrashPoint::Prepared => CurrentUpdateStage::Prepared,
        CrashPoint::Applying => CurrentUpdateStage::Applying,
        CrashPoint::Committed => CurrentUpdateStage::Committed,
    };
    let quota = Quota::open(&case.data)?;
    let store = FileStore::new(
        case.data
            .join("collections-1.2")
            .join(&case.scope.collection),
    );
    let reservation = quota.reserve(&case.scope.collection, 512 << 20)?;
    let lock = store.lock()?;
    CurrentUpdater {
        store: &store,
        quota: &quota,
        scope: &case.scope,
        writer: &lock,
        reservation: &reservation,
        configuration: None,
    }
    .apply_observed(
        &[ArtifactChange::Delete("a.txt".into())],
        None,
        &mut |stage| {
            if stage == stop {
                std::process::exit(73);
            }
        },
    )?;
    anyhow::bail!("requested current update boundary was not observed")
}

#[test]
fn coordinator_process_exit_preserves_committed_evidence_without_live_sources() -> Result<()> {
    for point in [
        CrashPoint::Prepared,
        CrashPoint::Applying,
        CrashPoint::Committed,
    ] {
        let fixture =
            PlainFixture::new(&[("a.txt", "alpha committed"), ("b.txt", "beta retained")])?;
        fixture.kernel.index()?;
        let read = fixture.read()?;
        let before = read.token()?;
        let scope = read.head().scope.clone();
        drop(read);
        let case = CrashCase {
            data: fixture.directory.path().join("data"),
            scope: scope.clone(),
            point,
        };
        let output = std::process::Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "current_update::coordinator_process_child",
                "--nocapture",
            ])
            .env("AIRK_CURRENT_UPDATER_CASE", serde_json::to_string(&case)?)
            .output()?;
        ensure!(
            output.status.code() == Some(73),
            "current updater child failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        // The retained publication must settle even though its live source changed.
        std::fs::write(fixture.source.join("a.txt"), b"later live edit")?;
        let quota = Quota::open(&case.data)?;
        let recovered = airk_kernel::current::recover_current(&fixture.store, &quota, &scope)?;
        assert_eq!(
            recovered.action,
            airk_kernel::current::CurrentRecoveryAction::AlreadyReady
        );
        let read = fixture.read()?;
        assert_eq!(read.token()?, recovered.token);
        let count = read
            .collection_state()?
            .context("recovered state missing")?
            .counts
            .files;
        if matches!(point, CrashPoint::Committed) {
            assert_eq!(recovered.token.sequence, before.sequence + 1);
            assert!(read.require_token(&before).is_err());
            assert!(read.artifact("a.txt")?.is_none());
            assert_eq!(count, 1);
        } else {
            assert_eq!(recovered.token, before);
            assert!(read.artifact("a.txt")?.is_some());
            assert_eq!(count, 2);
        }
        drop(read);

        let query = SearchQuery {
            text: "alpha".into(),
            path_prefix: None,
            limit: 10,
            max_bytes: 4096,
        };
        let lexical = fixture.kernel.search(&query)?;
        if matches!(point, CrashPoint::Committed) {
            assert!(lexical.hits.is_empty());
        } else {
            assert_eq!(lexical.hits[0].text, "alpha committed");
        }
        assert_eq!(
            fixture.kernel.read_file("b.txt", 1, 1, 4096)?.hits[0].text,
            "beta retained"
        );
        assert_eq!(
            airk_kernel::current::recover_current(&fixture.store, &quota, &scope)?.token,
            recovered.token
        );
        assert_eq!(
            std::fs::read(fixture.source.join("a.txt"))?,
            b"later live edit"
        );
    }
    Ok(())
}

#[test]
fn collection_configuration_and_counters_follow_atomic_updates() -> Result<()> {
    let fixture = PlainFixture::new(&[("a.txt", "alpha"), ("b.txt", "beta")])?;
    let initial = fixture.read()?;
    assert_eq!(
        initial
            .collection_state()?
            .context("initial state missing")?
            .counts
            .files,
        0
    );
    let initialized = initial.token()?;
    drop(initial);
    fixture.kernel.initialize()?;
    assert_eq!(fixture.read()?.token()?, initialized);
    fixture.kernel.index()?;

    let first = fixture.read()?;
    let first_token = first.token()?;
    let first_state = first.collection_state()?.context("first state missing")?;
    assert!(first_state.configuration.roots.is_empty());
    drop(first);
    let alias = fixture.directory.path().join("alias");
    assert!(fixture.kernel.add_root("docs", &alias).is_err());
    let after_refusal = fixture.read()?;
    assert_eq!(after_refusal.token()?, first_token);
    assert_eq!(
        after_refusal
            .collection_state()?
            .context("state after refusal missing")?
            .canonical_bytes()?,
        first_state.canonical_bytes()?
    );
    drop(after_refusal);

    std::fs::create_dir(&alias)?;
    fixture.kernel.add_root("docs", &alias)?;
    fixture.kernel.index()?;
    let read = fixture.read()?;
    let state = read.collection_state()?.context("updated state missing")?;
    let expected_roots = std::collections::BTreeMap::from([(
        "docs".to_owned(),
        alias
            .canonicalize()?
            .to_str()
            .context("alias is not UTF-8")?
            .to_owned(),
    )]);
    assert_eq!(state.configuration.roots, expected_roots);
    assert_eq!(
        (
            state.counts.files,
            state.counts.chunks,
            state.counts.source_bytes
        ),
        (2, 2, 9)
    );
    assert!(read.require_token(&first_token).is_err());
    drop(read);
    std::fs::remove_file(fixture.source.join("a.txt"))?;
    fixture.kernel.index()?;
    let state = fixture
        .read()?
        .collection_state()?
        .context("state after deletion missing")?;
    assert_eq!(state.configuration.roots, expected_roots);
    assert_eq!(
        (
            state.counts.files,
            state.counts.chunks,
            state.counts.source_bytes
        ),
        (1, 1, 4)
    );
    Ok(())
}

#[test]
fn changed_configuration_turns_a_path_hint_into_a_full_committed_inventory() -> Result<()> {
    let fixture = PlainFixture::new(&[("a.txt", "alpha"), ("b.txt", "beta")])?;
    fixture.kernel.index()?;
    let read = fixture.read()?;
    let before = read.token()?;
    assert!(
        read.collection_state()?
            .context("initial state missing")?
            .configuration
            .roots
            .is_empty()
    );
    drop(read);

    let alias = fixture.directory.path().join("alias");
    std::fs::create_dir(&alias)?;
    std::fs::write(alias.join("notes.txt"), b"new alias content")?;
    std::fs::write(fixture.source.join("b.txt"), b"changed outside the hint")?;
    fixture.kernel.add_root("docs", &alias)?;

    let report = fixture.kernel.index_paths(&["a.txt".into()])?;
    let after = fixture.read()?;
    let token = after.token()?;
    assert_ne!(token, before);
    assert_eq!(report.generation, token.sequence);
    let state = after.collection_state()?.context("changed state missing")?;
    assert_eq!(
        state.configuration.roots,
        std::collections::BTreeMap::from([(
            "docs".to_owned(),
            alias
                .canonicalize()?
                .to_str()
                .context("fixture alias is not UTF-8")?
                .to_owned(),
        )])
    );
    let expected_paths = ["@docs/notes.txt", "a.txt", "b.txt"];
    let listed = fixture.kernel.list_files("", 10, 8192)?;
    assert_eq!(listed.paths, expected_paths);
    assert_eq!(
        fixture.kernel.read_file("b.txt", 1, 1, 8192)?.hits[0].text,
        "changed outside the hint"
    );
    assert_eq!(
        fixture
            .kernel
            .read_file("@docs/notes.txt", 1, 1, 8192)?
            .hits[0]
            .text,
        "new alias content"
    );
    Ok(())
}
