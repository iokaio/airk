// SPDX-License-Identifier: Apache-2.0
//! Native indexing reports the stage where plain metadata was refused.
use super::*;
use std::fs;

const ORIGINAL_SOURCE: &[u8] = b"unchanged native diagnostic fixture\n";
const JSON_EOF: &str = "0: EOF while parsing an object at line 1 column 1\n";

fn fixture() -> Result<(tempfile::TempDir, Kernel, airk_store::FileStore)> {
    let fixture = airk_host::test_support::tempdir()?;
    let (kernel, store) = fixture_at(&fixture.path().canonicalize()?)?;
    Ok((fixture, kernel, store))
}

fn fixture_at(base: &std::path::Path) -> Result<(Kernel, airk_store::FileStore)> {
    let source = base.join("source");
    let data = base.join("data");
    fs::create_dir(&source)?;
    fs::create_dir_all(&data)?;
    fs::write(source.join("memo.txt"), ORIGINAL_SOURCE)?;
    let kernel = Kernel::open_service_collection(&source, Some(data.clone()), "fixture")?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    // A vector setting exists, but no model is installed. Metadata must refuse
    // before inference admission or any publication for the new source.
    kernel.configure_vectors(true)?;
    fs::write(source.join("pending.txt"), b"unpublished source\n")?;
    let collection = airk_store::service::collection::Collection::existing(
        &data,
        source.to_str().context("fixture source is not UTF-8")?,
        "fixture",
    )?;
    let store = collection.select()?.store.clone();
    Ok((kernel, store))
}

fn index_failures(kernel: &Kernel) -> [Option<anyhow::Error>; 3] {
    let direct = kernel.index_service_sources().err();
    let [index, reconcile] = [JobKind::Index, JobKind::Reconcile].map(|kind| {
        execute(
            kernel,
            kind,
            airk_core::identity::Sha256Digest::from_bytes([7; 32]),
        )
        .err()
    });
    [direct, index, reconcile]
}

fn assert_index_failures(
    failures: [Option<anyhow::Error>; 3],
    code: &str,
    chain: &str,
) -> Result<()> {
    for failure in failures {
        let error = failure.context("corrupt metadata was accepted by an index path")?;
        assert_eq!(
            airk_kernel::diagnostics::indexing_failure_code(&error).as_deref(),
            Some(code)
        );
        let detail = airk_host::service_logs::FailureDetail::capture(&error);
        assert_eq!(detail.chain, chain);
        assert!(!detail.truncated);
    }
    Ok(())
}

#[test]
fn corrupt_plain_scope_keeps_exact_stage_across_index_paths() -> Result<()> {
    let (fixture, kernel, store) = fixture()?;
    let source = kernel.root();
    let publication = kernel.status()?.publication;
    let database = rusqlite::Connection::open_with_flags(
        store.directory().join("index.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
    )?;
    let scope_bytes = || {
        database.query_row("SELECT value FROM meta WHERE key='scope'", [], |row| {
            row.get::<_, Vec<u8>>(0)
        })
    };
    let original = scope_bytes()?;
    assert_eq!(
        database.execute(
            "UPDATE meta SET value=?1 WHERE key='scope'",
            [b"{".as_slice()]
        )?,
        1
    );
    let bare = store
        .current_scope(source.to_str().unwrap(), "fixture")
        .err();
    let settings = kernel.vectors_enabled().err();
    let failures = index_failures(&kernel);
    assert_eq!(
        database.execute("UPDATE meta SET value=?1 WHERE key='scope'", [&original])?,
        1
    );
    let bare = bare.context("corrupt native scope was accepted")?;
    assert_eq!(
        airk_kernel::diagnostics::indexing_failure_code(&bare).as_deref(),
        Some("metadata_incomplete")
    );
    let settings = settings.context("vector policy admitted a corrupt current scope")?;
    assert_eq!(
        airk_kernel::diagnostics::indexing_failure_code(&settings).as_deref(),
        Some("metadata_incomplete")
    );
    assert_eq!(
        airk_host::service_logs::FailureDetail::capture(&settings).chain,
        JSON_EOF
    );
    assert_index_failures(
        failures,
        "index_current_scope_metadata_incomplete",
        "0: current_scope\n1: EOF while parsing an object at line 1 column 1\n",
    )?;
    assert_eq!(scope_bytes()?, original);
    drop(database);
    assert_eq!(fs::read(source.join("memo.txt"))?, ORIGINAL_SOURCE);
    assert_eq!(kernel.status()?.publication, publication);
    kernel
        .refresh_service_snapshot()?
        .require_service_sources()?;
    let offline = fixture.path().canonicalize()?.join("offline");
    fs::rename(source, &offline)?;
    let unavailable = kernel
        .refresh_service_snapshot()
        .and_then(|selected| selected.require_service_sources());
    fs::rename(&offline, source)?;
    assert!(
        unavailable
            .err()
            .context("missing source was admitted")?
            .is::<airk_kernel::service_projects::SourceUnavailable>()
    );
    Ok(())
}

#[test]
fn corrupt_vector_settings_refuse_before_any_plain_publication() -> Result<()> {
    let (_fixture, kernel, store) = fixture()?;
    let publication = kernel.status()?.publication;
    let path = store.directory().join("vector-policy.json");
    let original = fs::read(&path)?;
    fs::write(&path, b"{")?;
    let failures = index_failures(&kernel);
    fs::write(&path, &original)?;
    assert_index_failures(
        failures,
        "index_vector_settings_metadata_incomplete",
        "0: vector_settings\n1: EOF while parsing an object at line 1 column 1\n",
    )?;
    assert_eq!(fs::read(&path)?, original);
    assert_eq!(kernel.status()?.publication, publication);
    assert_eq!(kernel.list_files("", 2, 4096)?.paths, ["memo.txt"]);
    assert_eq!(fs::read(kernel.root().join("memo.txt"))?, ORIGINAL_SOURCE);
    Ok(())
}

#[test]
fn previous_vector_engine_worker_only_builds_an_explicit_registered_job() -> Result<()> {
    use airk_core::{identity::Incarnation, service::RequestKey};
    use airk_store::service::{ProjectLease, registry::ServiceRegistry};
    use sha2::{Digest, Sha256};
    let owner = airk_host::test_support::tempdir()?;
    let base = owner.path().canonicalize()?;
    let data = base.join("data");
    let runtime = base.join("control");
    fs::create_dir(&runtime)?;
    let caller = Incarnation::from_bytes([4; 16]);
    let mut registry = ServiceRegistry::open(&runtime, caller)?;
    airk_store::service::data_scope::bind(&data, &runtime, registry.incarnation()?)?;
    let (kernel, store) = fixture_at(&base)?;
    let project = airk_kernel::service_projects::registration(kernel.root(), &data, "fixture")?;
    registry.register(&project)?;
    let mut lease = ProjectLease::acquire(&runtime, project.binding)?;
    registry.admit_worker(&mut lease)?;
    let database = store.directory().join("index.sqlite3");
    let scope: Vec<u8> = rusqlite::Connection::open(&database)?.query_row(
        "SELECT value FROM meta WHERE key='scope'",
        [],
        |row| row.get(0),
    )?;
    let retained = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/vector-engine-predecessor");
    fs::copy(retained.join("local.sqlite"), &database)?;
    fs::copy(
        retained.join("local.f32"),
        store.directory().join("vectors-1.f32"),
    )?;
    let manifest = fs::read(retained.join("local-manifest.json"))?;
    let objects = store.directory().join("objects/models");
    fs::create_dir_all(&objects)?;
    fs::write(
        objects.join(format!("{:x}", Sha256::digest(&manifest))),
        manifest,
    )?;
    rusqlite::Connection::open(&database)?
        .execute("UPDATE meta SET value=?1 WHERE key='scope'", [scope])?;
    let before = fs::read(&database)?;
    let old = kernel.status_summary()?["index_error"].clone();
    assert_eq!(old["code"], "vector_engine_reindex_required");
    for _ in 0..2 {
        assert!(previous_vector_publication(&kernel)?);
        reconcile_semantic_setup(
            &kernel,
            &mut registry,
            &lease,
            airk_core::identity::Sha256Digest::from_bytes([3; 32]),
        )?;
        assert!(registry.claim_job(&lease)?.is_none());
        assert_eq!(kernel.status_summary()?["index_error"], old);
    }
    assert_eq!(fs::read(&database)?, before);
    let model = data.join("models/local");
    fs::create_dir_all(&model)?;
    let words = br#"{"unchanged":[1.0,0.0],"unpublished":[0.0,1.0]}"#;
    fs::write(model.join("vocabulary.json"), words)?;
    fs::write(
        model.join("model.json"),
        serde_json::to_vec(&serde_json::json!({
            "schema":1, "name":"worker test", "license":"Apache-2.0", "dimensions":2,
            "sha256":format!("{:x}", Sha256::digest(words))
        }))?,
    )?;
    let (namespace, epoch) = registry.request_epoch()?;
    let receipt = registry.enqueue(
        project.binding,
        caller,
        &RequestKey {
            namespace,
            epoch,
            nonce: caller,
        },
        JobKind::Rebuild,
    )?;
    let job = registry
        .claim_job(&lease)?
        .context("registered rebuild was not claimable")?;
    assert_eq!(job.id, receipt.id);
    let outcome = execute(&kernel, job.kind, job.id)?;
    let JobOutcome::Succeeded {
        revision: Some(revision),
    } = outcome
    else {
        anyhow::bail!("replacement failed")
    };
    registry.complete_job(&lease, job.id, outcome)?;
    assert_eq!(
        kernel
            .refresh_service_snapshot()?
            .status()?
            .publication
            .unwrap()
            .token,
        revision
    );
    assert_eq!(fs::read(kernel.root().join("memo.txt"))?, ORIGINAL_SOURCE);
    Ok(())
}
