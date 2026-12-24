// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service::{ProjectLease, registry::ServiceRegistry};
use airk_core::identity::Incarnation;

fn project(root: &Path, source: &str, data: &str, collection: &str) -> Result<ProjectRegistration> {
    ProjectRegistration::new(
        root.join(source).to_str().unwrap().into(),
        root.join(data).to_str().unwrap().into(),
        collection.into(),
    )
}

#[test]
fn reserved_primary_and_additional_sources_refuse_without_a_policy() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let base = owner.path().canonicalize()?;
    let runtime = base.join("runtime");
    std::fs::create_dir(&runtime)?;
    let mut registry = ServiceRegistry::open(&runtime, Incarnation::from_bytes([93; 16]))?;
    let ordinary = project(&base, "source", "data", "ordinary")?;
    registry.register(&ordinary)?;
    let reserved = project(&base, ".AiRk/agent-edits/v1/old", "other-data", "reserved")?;
    assert!(
        registry
            .register(&reserved)
            .unwrap_err()
            .is::<SourceBoundary>()
    );
    let additional = base
        .join(".airk/agent-edits/v1/old")
        .to_str()
        .unwrap()
        .to_owned();
    assert!(
        registry
            .preflight_source_isolation(&ordinary, &[additional])
            .unwrap_err()
            .is::<SourceBoundary>()
    );
    assert!(registry.preflight_source_isolation(&ordinary, &[]).is_ok());
    Ok(())
}

#[test]
fn managed_layout_origin_preserves_strict_receipts_namespace_and_payload_isolation() -> Result<()> {
    // Inert receipt-format fixture only: no activation or process qualification.
    let directory = tempfile::tempdir()?;
    let base = directory.path().canonicalize()?;
    for name in [
        "install",
        "state",
        "state/control",
        "logs",
        "payload",
        "other-payload",
    ] {
        std::fs::create_dir(base.join(name))?;
    }
    let control = base.join("state/control");
    let namespace = Incarnation::from_bytes([7; 16]);
    let registry = ServiceRegistry::open(&control, namespace)?;
    let origin = super::super::catalog::genesis::ManagedGenesisOrigin {
        schema: 1,
        install: base.join("install"),
        state: base.join("state"),
        control: control.clone(),
        operation: namespace,
        namespace,
        policy_sha256: airk_core::identity::Sha256Digest::from_bytes([1; 32]),
        policy_version: "1.8.8".into(),
        policy_verification_basis: "organization_digest".into(),
        policy_lifecycle: "user_on_demand".into(),
        source: base.join("payload"),
        runtime_sha256: airk_core::identity::Sha256Digest::from_bytes([2; 32]),
        main_sha256: airk_core::identity::Sha256Digest::from_bytes([3; 32]),
        helper_sha256: Some(airk_core::identity::Sha256Digest::from_bytes([4; 32])),
        installer_identity: airk_core::identity::Sha256Digest::from_bytes([5; 32]),
    };
    let layout = serde_json::json!({"schema":1,"install":origin.install,"state":origin.state,
        "logs":base.join("logs"),"channel":"stable","ready":true,"managed_catalog_origin":origin});
    let install_receipt = base.join("install/runtime-layout.json");
    let state_receipt = base.join("state/airk-state-1.4.owner.json");
    let save = |value: &serde_json::Value| -> Result<()> {
        let bytes = serde_json::to_vec(value)?;
        std::fs::write(&install_receipt, &bytes)?;
        std::fs::write(&state_receipt, &bytes)?;
        Ok(())
    };
    save(&layout)?;
    assert!(private_paths(&registry.connection, &control)?.contains(&base.join("payload")));
    for (source, data) in [
        ("payload/nested", "data"),
        ("source", "payload/derived"),
        ("install", "data"),
    ] {
        assert!(
            validate(
                &registry.connection,
                &control,
                &project(&base, source, data, "refused")?,
                &[]
            )
            .unwrap_err()
            .is::<SourceBoundary>()
        );
    }
    let mut crossed = layout.clone();
    crossed["managed_catalog_origin"]["source"] = serde_json::to_value(base.join("other-payload"))?;
    std::fs::write(&state_receipt, serde_json::to_vec(&crossed)?)?;
    assert!(
        private_paths(&registry.connection, &control).is_err(),
        "mismatched paired origins accepted"
    );
    crossed = layout.clone();
    crossed["managed_catalog_origin"]["namespace"] =
        serde_json::to_value(Incarnation::from_bytes([8; 16]))?;
    crossed["managed_catalog_origin"]["operation"] =
        crossed["managed_catalog_origin"]["namespace"].clone();
    save(&crossed)?;
    assert!(
        private_paths(&registry.connection, &control).is_err(),
        "foreign native namespace accepted"
    );
    crossed = layout.clone();
    crossed["managed_catalog_origin"]["claimed_authority"] = true.into();
    save(&crossed)?;
    assert!(
        private_paths(&registry.connection, &control).is_err(),
        "unknown origin fields accepted"
    );
    save(&layout)?;
    assert!(private_paths(&registry.connection, &control)?.contains(&base.join("payload")));
    assert!(!base.join("source").exists());
    assert!(!base.join("data").exists());
    Ok(())
}

#[test]
fn registry_rejects_control_and_cross_project_data_in_both_registration_orders() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let base = owner.path().canonicalize()?;
    let runtime = base.join("runtime");
    std::fs::create_dir(&runtime)?;
    let mut registry = ServiceRegistry::open(&runtime, Incarnation::from_bytes([1; 16]))?;
    for (source, data) in [
        ("runtime", "data"),
        ("runtime/child", "data"),
        (".", "data"),
        ("source", "runtime"),
        ("source", "source/derived"),
        ("source/nested", "source"),
    ] {
        let candidate = project(&base, source, data, "refused")?;
        assert!(
            registry
                .register(&candidate)
                .err()
                .unwrap()
                .is::<SourceBoundary>()
        );
    }
    let first = project(&base, "source-one", "shared-data", "one")?;
    registry.register(&first)?;
    let second = project(&base, "source-two", "shared-data", "two")?;
    registry.register(&second)?;
    for (source, data) in [
        ("shared-data/collections-1.4/one", "other-data"),
        ("shared-data", "other-data"),
        ("source-three", "source-one/cache"),
        ("source-three", "source-one"),
    ] {
        let candidate = project(&base, source, data, "refused")?;
        assert!(
            registry
                .register(&candidate)
                .err()
                .unwrap()
                .is::<SourceBoundary>()
        );
    }
    assert_eq!(registry.list(None, None, 32)?.projects.len(), 2);
    assert!(
        !base.join("source-one").exists(),
        "metadata validation opened or created a source"
    );
    assert!(!base.join("shared-data").exists());
    Ok(())
}

#[test]
fn additional_roots_and_retained_unknown_roots_protect_future_data_registration() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let base = owner.path().canonicalize()?;
    let runtime = base.join("runtime");
    std::fs::create_dir(&runtime)?;
    let mut registry = ServiceRegistry::open(&runtime, Incarnation::from_bytes([2; 16]))?;
    let first = project(&base, "source-one", "data-one", "one")?;
    let second = project(&base, "source-two", "data-two", "two")?;
    registry.register(&first)?;
    registry.register(&second)?;
    let mut lease = ProjectLease::acquire(&runtime, first.binding)?;
    registry.admit_worker(&mut lease)?;
    let extra = base.join("additional").to_str().unwrap().to_owned();
    registry.record_watch_roots(&lease, std::slice::from_ref(&extra))?;
    let before = registry.watch(first.binding)?;
    for root in [
        base.join("data-two"),
        base.join("data-two/nested"),
        runtime.clone(),
        base.clone(),
    ] {
        assert!(
            registry
                .record_watch_roots(&lease, &[root.to_str().unwrap().into()])
                .err()
                .unwrap()
                .is::<SourceBoundary>()
        );
        assert_eq!(
            registry.watch(first.binding)?.configuration_epoch,
            before.configuration_epoch
        );
        assert_eq!(
            registry.watch(first.binding)?.additional_roots,
            vec![extra.clone()]
        );
    }
    registry.invalidate_watch_roots(&lease)?;
    let candidate = project(&base, "source-three", "additional/derived", "three")?;
    assert!(
        registry
            .register(&candidate)
            .err()
            .unwrap()
            .is::<SourceBoundary>()
    );
    assert_eq!(registry.list(None, None, 32)?.projects.len(), 2);
    Ok(())
}

#[test]
fn racing_data_registration_and_root_update_cannot_both_commit() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let base = owner.path().canonicalize()?;
    let runtime = base.join("runtime");
    std::fs::create_dir(&runtime)?;
    let instance = Incarnation::from_bytes([3; 16]);
    let mut registry = ServiceRegistry::open(&runtime, instance)?;
    let first = project(&base, "source-one", "data-one", "one")?;
    registry.register(&first)?;
    let mut lease = ProjectLease::acquire(&runtime, first.binding)?;
    registry.admit_worker(&mut lease)?;
    let mut competitor = ServiceRegistry::open(&runtime, instance)?;
    let candidate = project(&base, "source-two", "contested", "two")?;
    let extra = base.join("contested/nested").to_str().unwrap().to_owned();
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let other = barrier.clone();
    let writer = std::thread::spawn(move || {
        other.wait();
        registry.record_watch_roots(&lease, &[extra]).map(|_| ())
    });
    barrier.wait();
    let registered = competitor.register(&candidate);
    let recorded = writer.join().unwrap();
    assert_ne!(registered.is_ok(), recorded.is_ok());
    assert!(
        registered
            .err()
            .or_else(|| recorded.err())
            .unwrap()
            .is::<SourceBoundary>()
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_unicode_case_aliases_cannot_cross_the_data_boundary() -> Result<()> {
    assert!(!component_equal(
        std::ffi::OsStr::new("café"),
        std::ffi::OsStr::new("cafe")
    )?);
    assert!(component_equal(
        std::ffi::OsStr::new("CAFÉ"),
        std::ffi::OsStr::new("café")
    )?);
    assert!(
        disjoint(
            Path::new(r"C:\PRIVATE\CAFÉ"),
            Path::new(r"c:\private\café\collection")
        )
        .is_err()
    );
    assert!(
        disjoint(
            Path::new(r"C:\private\data"),
            Path::new(r"C:\private\database")
        )
        .is_ok()
    );
    Ok(())
}

/// Every installed folder with a source at it, inside it and around it, as the
/// primary folder and as an added one, when reviewed and when committed. Index
/// storage is outside the installation, so only these rows protect the folders.
#[test]
fn a_source_never_overlaps_an_installed_location() -> Result<()> {
    use crate::service::ServiceLease;
    let owner = tempfile::tempdir()?;
    let base = owner.path().canonicalize()?;
    let runtime = base.join("home/state");
    std::fs::create_dir_all(&runtime)?;
    let lease = ServiceLease::acquire(&runtime)?;
    let mut registry = ServiceRegistry::open(&runtime, Incarnation::from_bytes([94; 16]))?;
    let names = ["program", "data", "state", "cache", "logs"];
    // Each location has its own parent, so that a source around it meets no
    // other location.
    let installed = names.map(|name| match name {
        "state" => runtime.clone(),
        _ => base.join(format!("{name}-parent")).join(name),
    });
    registry.record_installed_locations(&lease, installed.each_ref().map(|path| path.as_path()))?;
    drop(lease);
    let ordinary = project(&base, "source", "custom/ordinary", "ordinary")?;
    registry.register(&ordinary)?;
    let mut worker = ProjectLease::acquire(&runtime, ordinary.binding)?;
    registry.admit_worker(&mut worker)?;
    let refused = |result: Result<()>| result.unwrap_err().is::<SourceBoundary>();
    // First while the locations other than state do not exist yet, so the
    // nearest existing directory places them, then once they all exist.
    for exists in [false, true] {
        if exists {
            for location in &installed {
                std::fs::create_dir_all(location)?;
            }
        }
        for (name, location) in names.into_iter().zip(&installed) {
            let mut sources = vec![
                location.clone(),
                location.join("below"),
                location.parent().unwrap().to_path_buf(),
            ];
            // Another spelling of the location names it where case does not
            // count.
            let cased = base.join(
                location
                    .strip_prefix(&base)?
                    .to_str()
                    .unwrap()
                    .to_uppercase(),
            );
            if cfg!(any(windows, target_os = "macos")) {
                sources.extend([cased.clone(), cased.join("below")]);
            }
            #[cfg(target_os = "linux")]
            if exists {
                // Existing objects can prove whether the two spellings alias,
                // even on a filesystem that can fold case.
                use std::os::unix::fs::MetadataExt;
                std::fs::create_dir_all(&cased)?;
                let installed = std::fs::metadata(location)?;
                let candidate = std::fs::metadata(&cased)?;
                if (installed.dev(), installed.ino()) == (candidate.dev(), candidate.ino()) {
                    sources.extend([cased.clone(), cased.join("below")]);
                } else {
                    registry.preflight_source_isolation(
                        &ordinary,
                        &[cased.join("below").to_str().unwrap().to_owned()],
                    )?;
                }
            }
            #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
            registry.preflight_source_isolation(
                &ordinary,
                &[cased.join("below").to_str().unwrap().to_owned()],
            )?;
            // A link to the folder above the location.
            #[cfg(unix)]
            {
                let alias = base.join(format!("alias-{name}-{exists}"));
                std::os::unix::fs::symlink(location.parent().unwrap(), &alias)?;
                sources.extend([alias.join(name), alias.join(name).join("below")]);
            }
            for source in sources {
                let text = source.to_str().unwrap().to_owned();
                let primary = ProjectRegistration::new(
                    text.clone(),
                    base.join("custom/other").to_str().unwrap().into(),
                    "other".into(),
                )?;
                assert!(
                    refused(registry.preflight_source_isolation(&primary, &[])),
                    "{name}: {text}"
                );
                assert!(refused(registry.register(&primary)), "{name}: {text}");
                assert!(
                    refused(
                        registry.preflight_source_isolation(&ordinary, std::slice::from_ref(&text))
                    ),
                    "{name}: {text}"
                );
                assert!(
                    refused(
                        registry
                            .record_watch_roots(&worker, std::slice::from_ref(&text))
                            .map(drop)
                    ),
                    "{name}: {text}"
                );
            }
            let beside = location.with_file_name(format!("{name}-2"));
            registry
                .preflight_source_isolation(&ordinary, &[beside.to_str().unwrap().to_owned()])?;
        }
    }
    Ok(())
}

/// A relation is observed again when the change commits, so a link made after
/// the review is refused.
#[cfg(unix)]
#[test]
fn a_link_into_the_installation_made_after_the_review_is_refused_at_commit() -> Result<()> {
    use crate::service::ServiceLease;
    let owner = tempfile::tempdir()?;
    let base = owner.path().canonicalize()?;
    let runtime = base.join("state");
    std::fs::create_dir(&runtime)?;
    let lease = ServiceLease::acquire(&runtime)?;
    let mut registry = ServiceRegistry::open(&runtime, Incarnation::from_bytes([96; 16]))?;
    let installed = ["program", "data", "state", "cache", "logs"].map(|name| base.join(name));
    for location in &installed {
        std::fs::create_dir_all(location)?;
    }
    registry.record_installed_locations(&lease, installed.each_ref().map(|path| path.as_path()))?;
    drop(lease);
    let ordinary = project(&base, "source", "custom/ordinary", "ordinary")?;
    registry.register(&ordinary)?;
    let mut worker = ProjectLease::acquire(&runtime, ordinary.binding)?;
    registry.admit_worker(&mut worker)?;
    let later = base.join("later/notes").to_str().unwrap().to_owned();
    registry.preflight_source_isolation(&ordinary, std::slice::from_ref(&later))?;
    std::os::unix::fs::symlink(base.join("program"), base.join("later"))?;
    assert!(
        registry
            .record_watch_roots(&worker, &[later])
            .unwrap_err()
            .is::<SourceBoundary>()
    );
    Ok(())
}

/// The default index storage lies in the installed data folder.
#[test]
fn index_storage_may_lie_in_the_installed_data_folder() -> Result<()> {
    use crate::service::ServiceLease;
    let owner = tempfile::tempdir()?;
    let base = owner.path().canonicalize()?;
    let runtime = base.join("state");
    std::fs::create_dir(&runtime)?;
    let lease = ServiceLease::acquire(&runtime)?;
    let mut registry = ServiceRegistry::open(&runtime, Incarnation::from_bytes([95; 16]))?;
    let installed = ["program", "data", "state", "cache", "logs"].map(|name| base.join(name));
    registry.record_installed_locations(&lease, installed.each_ref().map(|path| path.as_path()))?;
    registry.register(&project(&base, "source", "data/indexes/docs", "docs")?)?;
    // A later installation replaces the record as a whole.
    let moved = ["program", "data-2", "state", "cache", "logs"].map(|name| base.join(name));
    registry.record_installed_locations(&lease, moved.each_ref().map(|path| path.as_path()))?;
    let saved: i64 = registry.connection.query_row(
        "SELECT count(*) FROM service_installed_locations",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(saved, 5);
    let inside = project(&base, "data-2/notes", "other", "notes")?;
    assert!(
        registry
            .register(&inside)
            .unwrap_err()
            .is::<SourceBoundary>()
    );
    Ok(())
}
