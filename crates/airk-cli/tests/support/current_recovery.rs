// SPDX-License-Identifier: Apache-2.0
//! Forced process exit followed by installed service recovery and CLI reads.
use super::*;
use airk_kernel::current::{CurrentUpdateStage, CurrentUpdater};
use airk_store::{
    current::{ArtifactChange, CapturedInput, CurrentScope},
    quota::Quota,
};
use anyhow::{Context, Result, ensure};

#[test]
fn crash_child() -> Result<()> {
    let Ok(encoded) = std::env::var("AIRK_RUNTIME_CRASH_CASE") else {
        return Ok(());
    };
    let (data, root, boundary): (std::path::PathBuf, std::path::PathBuf, String) =
        serde_json::from_str(&encoded)?;
    let collection = airk_store::service::collection::Collection::existing(
        &data,
        root.to_str().unwrap(),
        "project-a",
    )?;
    let store = collection.selected_store()?;
    // Preserve the installed fixture's executable-owned model references
    // while constructing the interrupted Current transaction.
    let runtime = std::env::var_os("AIRK_RUNTIME_CRASH_RUNTIME")
        .context("missing owner runtime for interrupted Current update")?;
    #[cfg(feature = "bundled-model")]
    let store = store.with_embedded_service_models(
        std::path::Path::new(&runtime),
        airk_cli::bundled_assets::default_plan()?,
        Arc::new(airk_cli::bundled_assets::EmbeddedAssets),
    )?;
    #[cfg(not(feature = "bundled-model"))]
    let store = store.with_service_models(
        std::path::Path::new(&runtime),
        airk_cli::bundled_assets::default_plan()?,
    )?;
    let owner: Value =
        serde_json::from_slice(&fs::read(store.directory().join("current-owner.json"))?)?;
    let scope: CurrentScope = serde_json::from_value(owner["scope"].clone())?;
    let read = store.current_read(&scope)?;
    let configuration = read.collection_state()?.unwrap().configuration;
    let artifact = read.artifact("captured.txt")?.unwrap();
    drop(read);
    let quota = Quota::for_store(&store)?;
    let reservation = quota.reserve("project-a", 512 << 20)?;
    let writer = store.lock()?;
    CurrentUpdater {
        store: &store,
        quota: &quota,
        scope: &scope,
        writer: &writer,
        reservation: &reservation,
        configuration: Some(&configuration),
    }
    .apply_observed(
        &[ArtifactChange::Upsert(Box::new(CapturedInput::new(
            artifact,
        )))],
        None,
        &mut |stage| {
            if stage
                == if boundary == "applying" {
                    CurrentUpdateStage::Applying
                } else {
                    CurrentUpdateStage::Prepared
                }
            {
                std::process::exit(73);
            }
        },
    )?;
    anyhow::bail!("crash boundary was not reached")
}

#[test]
fn scoped_and_open_cli_recover_captured_updates_after_process_exit_and_expire_old_tokens()
-> Result<()> {
    for boundary in ["prepared", "applying"] {
        let root = tempfile::tempdir()?;
        let data = tempfile::tempdir()?;
        fs::write(
            root.path().join("captured.txt"),
            "captured original source\n",
        )?;
        let result = (|| -> Result<()> {
            let service = common::Service::reviewed(root.path(), data.path(), "project-a");
            service.settle_reviewed_index(
                root.path(),
                data.path(),
                std::time::Instant::now() + Duration::from_secs(90),
            )?;
            service.configure(airk_cli::service_configuration::Draft::Vectors { enabled: false });
            service.job(airk_core::service::JobKind::Index);
            service.settle_reviewed_index(
                root.path(),
                data.path(),
                std::time::Instant::now() + Duration::from_secs(90),
            )?;
            super::source_runtime::pause_and_wait(&service)?;
            let ready = common::published_status(root.path(), data.path(), "project-a")?;
            let old: airk_core::identity::RevisionToken = ready["publication"]["token"]
                .as_str()
                .context("missing recovery baseline publication")?
                .parse()?;
            let crash = || -> Result<()> {
                let mut child = Command::new(std::env::current_exe()?);
                child
                    .args(["--exact", "current_recovery::crash_child", "--nocapture"])
                    .env(
                        "AIRK_RUNTIME_CRASH_CASE",
                        serde_json::to_string(&(
                            data.path(),
                            root.path().canonicalize()?,
                            boundary,
                        ))?,
                    );
                child.env("AIRK_RUNTIME_CRASH_RUNTIME", &service.control);
                let output = child.output()?;
                ensure!(
                    output.status.code() == Some(73),
                    "crash child: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                // The interrupted transaction captures the original bytes;
                // change live source only after that exact process has exited.
                fs::write(
                    root.path().join("captured.txt"),
                    "LIVE_UNINDEXED_SENTINEL\n",
                )?;
                Ok(())
            };
            // Keep the fixture's original publication and restart the same
            // catalog owner after the exact crash child exits.
            service.with_stopped_owner(|project| {
                ensure!(project == &service.project, "recovery project changed");
                crash()
            })?;
            // Worker startup queues recovery as durable service work. Hold its
            // admission while checking what an ordinary read may observe.
            ensure!(
                matches!(
                    service.request(airk_core::service::ControlMethod::Pause {
                        project: service.project.binding,
                        paused: true,
                    }),
                    airk_core::service::ControlResponse::Registered { project } if project.paused
                ),
                "recovery fixture did not pause"
            );
            let recovered = common::call(
                root.path(),
                data.path(),
                "project-a",
                &[
                    "read",
                    "captured.txt",
                    "--start-line",
                    "1",
                    "--end-line",
                    "1",
                ],
            )?;
            let arguments = json!({"path":"captured.txt","start_line":1,"end_line":1});
            let open = native_payload(&open_call(
                root.path(),
                data.path(),
                "project-a",
                "airk_read_file",
                &arguments,
            )?)?;
            // Opening a read-only connection cannot authorize prepared replay.
            for (transport, reply) in [("scoped", recovered), ("open", open)] {
                assert!(
                    reply.to_string().contains("captured original source"),
                    "{transport}: {reply}"
                );
                assert!(
                    !reply.to_string().contains("LIVE_UNINDEXED_SENTINEL"),
                    "{transport}: {reply}"
                );
                let observed: airk_core::identity::RevisionToken =
                    reply["read"]["publication"]["token"]
                        .as_str()
                        .context("recovered publication")?
                        .parse()?;
                assert_eq!(observed, old, "{boundary}, {transport}");
            }
            ensure!(
                matches!(
                    service.request(airk_core::service::ControlMethod::Pause {
                        project: service.project.binding,
                        paused: false,
                    }),
                    airk_core::service::ControlResponse::Registered { project } if !project.paused
                ),
                "recovery fixture did not resume"
            );
            use airk_core::service::{JobKind, JobOutcome};
            let recovered = service.job(JobKind::Recover);
            assert!(
                matches!(recovered.outcome, Some(JobOutcome::Succeeded { revision: Some(token) }) if token == old),
                "plain SQLite recovery must retain the committed publication after {boundary}: {recovered:?}"
            );
            let still_indexed = common::call(
                root.path(),
                data.path(),
                "project-a",
                &["info", "captured.txt", "--revision", &old.to_string()],
            )?;
            assert_eq!(
                still_indexed["read"]["publication"]["token"],
                old.to_string()
            );
            service.job(JobKind::Index);
            let recovered = common::call(
                root.path(),
                data.path(),
                "project-a",
                &["info", "captured.txt"],
            )?;
            let current: airk_core::identity::RevisionToken =
                recovered["read"]["publication"]["token"]
                    .as_str()
                    .unwrap()
                    .parse()?;
            assert_eq!(current.generation, old.generation + 1, "{boundary}");
            let new_text = common::call(
                root.path(),
                data.path(),
                "project-a",
                &[
                    "read",
                    "captured.txt",
                    "--start-line",
                    "1",
                    "--end-line",
                    "1",
                ],
            )?;
            assert!(
                new_text.to_string().contains("LIVE_UNINDEXED_SENTINEL"),
                "{boundary}: {new_text}"
            );
            let previous = common::call(
                root.path(),
                data.path(),
                "project-a",
                &["info", "captured.txt", "--revision", &old.to_string()],
            );
            assert!(previous.is_err());
            let second = common::call(
                root.path(),
                data.path(),
                "project-a",
                &["info", "captured.txt"],
            )?;
            assert_eq!(second["read"]["publication"]["token"], current.to_string());
            assert_eq!(
                fs::read_to_string(root.path().join("captured.txt"))?,
                "LIVE_UNINDEXED_SENTINEL\n"
            );
            Ok(())
        })();
        if let Err(error) = result {
            let retained_source = root.keep();
            let retained_data = data.keep();
            return Err(error).with_context(|| {
                format!(
                    "Current recovery boundary={boundary}; retained source={}, data={}",
                    retained_source.display(),
                    retained_data.display()
                )
            });
        }
    }
    Ok(())
}
