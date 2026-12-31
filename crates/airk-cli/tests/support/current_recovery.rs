// SPDX-License-Identifier: Apache-2.0
//! Forced process exit followed by installed service recovery and native reads.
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
fn owner_and_agent_reads_recover_captured_updates_and_refuse_changed_citations() -> Result<()> {
    for boundary in ["prepared", "applying"] {
        let root = tempfile::tempdir()?;
        let data = tempfile::tempdir()?;
        fs::write(
            root.path().join("captured.txt"),
            "captured original source\n",
        )?;
        let result = (|| -> Result<()> {
            let service = common::Service::reviewed(root.path(), data.path(), "project-a");
            service.settle_reviewed_index(std::time::Instant::now() + Duration::from_secs(90))?;

            super::source_runtime::pause_and_wait(&service)?;
            let ready = service.published_status()?;
            let old: airk_core::identity::RevisionToken = ready["publication"]["token"]
                .as_str()
                .context("missing recovery baseline publication")?
                .parse()?;
            let crash = || -> Result<()> {
                let mut child = std::process::Command::new(std::env::current_exe()?);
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
            let folder = service.folder();
            let read = || service.ask(&["read", "captured.txt", "--lines", "1:1", "--in", &folder]);
            let args = json!({"path":"captured.txt","lines":"1:1"});
            let owner = read()?;
            let reference = owner["ref"].as_str().context("recovered citation")?;
            let mut agent = connect(&service)?;
            let opened = call(&mut agent, 2, "read_source", args.clone())?;
            let passage = &opened["result"]["output"];
            // Neither the owner's read nor the agent's read may replay the interrupted work.
            for reply in [&owner, passage] {
                assert_eq!(
                    reply["text"], "captured original source",
                    "{boundary}: {reply}"
                );
                assert_eq!(
                    reply["citation"]["revision"],
                    json!(old),
                    "{boundary}: {reply}"
                );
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
            assert_eq!(read()?["citation"]["revision"], json!(old));
            service.index()?;
            let current = read()?;
            let token: airk_core::identity::RevisionToken =
                serde_json::from_value(current["citation"]["revision"].clone())?;
            assert_eq!(token.generation, old.generation + 1, "{boundary}");
            assert_eq!(current["text"], "LIVE_UNINDEXED_SENTINEL", "{boundary}");
            let command = service
                .cli()
                .args(["read", "--ref", reference, "--in", &folder, "--json"])
                .output()?;
            let (exit, error, _) = common::ctl::error(&command)?;
            assert_eq!(exit, 1);
            assert_eq!(error["code"], "reference_changed");
            // The agent may read this file, so it is told that the file
            // changed, as the owner is.
            let refusal = call(&mut agent, 3, "read_source", json!({"ref":reference}))?;
            assert_eq!(refusal["error"]["code"], "reference_changed");
            let refreshed = call(&mut agent, 4, "read_source", args)?;
            assert_eq!(
                refreshed["result"]["output"]["citation"]["revision"],
                json!(token)
            );
            assert_eq!(
                refreshed["result"]["output"]["text"],
                "LIVE_UNINDEXED_SENTINEL"
            );
            agent.close()?;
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
