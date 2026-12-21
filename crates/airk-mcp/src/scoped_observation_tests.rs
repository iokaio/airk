// SPDX-License-Identifier: Apache-2.0
//! Canonical authorization observations survive native MCP sessions and plans.
use super::*;
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    index_catalog::*,
    scoped_reads::{ScopeObservation, SourceDescriptor},
    usage::ClientFamily,
};
use anyhow::{Context, Result};
use serde_json::{Value, json};

pub(super) fn authority(
    kernel: &Kernel,
) -> Result<airk_kernel::scoped_reads::SelectionReadAuthority> {
    let project = QueryProjectId::from_identity(Incarnation::from_bytes([1; 16]));
    let index = IndexId::from_identity(Incarnation::from_bytes([2; 16]));
    let source = SourceRootId::from_identity(Incarnation::from_bytes([3; 16]));
    Ok(airk_kernel::scoped_reads::SelectionReadAuthority {
        schema: 2,
        backing: airk_core::service::ProjectRegistration::new(
            kernel.root().to_str().unwrap().into(),
            kernel.data_dir().to_str().unwrap().into(),
            kernel.collection().into(),
        )?
        .binding,
        index_id: index,
        project_ids: vec![project],
        selection: airk_core::scoped_reads::SelectionScopeRef {
            owner: airk_core::scoped_reads::SelectionOwnerKind::Window,
            grant_nonce: airk_core::identity::Incarnation::from_bytes([10; 16]),
            service_instance: airk_core::identity::Incarnation::from_bytes([11; 16]),
            scope_identity: airk_core::identity::Sha256Digest::from_bytes([12; 32]),
            catalog_revision: airk_core::index_catalog::CatalogRevision::try_from(5_u64).unwrap(),
        },
        arms: vec![(
            project,
            airk_core::scoped_reads::ReadArm::below(airk_core::location_selection::Location {
                index_id: index,
                source_root_id: source,
                path: "public".into(),
            }),
        )],
        exclude: Vec::new(),
        withheld: Vec::new(),
        availability_revision: None,
        scope: airk_core::identity::Sha256Digest::from_bytes([13; 32]),
        sources: vec![SourceDescriptor {
            source_root_id: source,
            original_root: kernel.root().to_str().unwrap().into(),
        }],
        membership_revisions: vec![(project, airk_core::index_catalog::CatalogRevision::INITIAL)],
        source_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
        policy_epoch: 0,
        policy_digest: None,
    })
}
fn payload(reply: &CallToolResult) -> Result<Value> {
    serde_json::from_str(
        &reply
            .content
            .first()
            .and_then(|content| content.as_text())
            .context("JSON result missing")?
            .text,
    )
    .map_err(Into::into)
}

#[tokio::test]
async fn scope_observation_survives_actual_sessions_terse_errors_and_workbench_copies() -> Result<()>
{
    let temporary = tempfile::tempdir()?;
    let root = temporary.path().join("source");
    std::fs::create_dir_all(root.join("public"))?;
    std::fs::create_dir(root.join("private"))?;
    std::fs::write(root.join("public/a.rs"), "pub struct Public;\n")?;
    std::fs::write(root.join("private/secret.rs"), "pub struct Secret;\n")?;
    let kernel = Kernel::open(&root, Some(temporary.path().join("data")))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let authority = authority(&kernel)?;
    let native = kernel.with_selection_reads(authority.clone())?;
    let expected = serde_json::to_value(native.scope_observation())?;
    let mut owner = local::LocalTools::new(kernel.clone()).await?;
    let mut scoped = owner
        .selection_session_with_client(authority, ClientFamily::Cli)
        .await?;
    let fence = scoped.scoped_read_revocation_handle();
    for mode in ["full", "terse", "terse"] {
        let reply=scoped.call("airk_list_files".into(),json!({"prefix":"","limit":10,"max_bytes":4096,"verification":"off","response_mode":mode}).as_object().unwrap().clone()).await?;
        assert_ne!(reply.is_error, Some(true), "{reply:?}");
        let value = payload(&reply)?;
        assert_eq!(value["paths"], json!(["public/a.rs"]));
        assert_eq!(value["scope_observation"], expected);
        let typed: ScopeObservation = serde_json::from_value(value["scope_observation"].clone())?;
        typed.validate()?;
        assert!(!serde_json::to_string(&typed)?.contains(root.to_str().unwrap()));
    }
    for args in [
        json!({"view":"projects"}),
        json!({"view":"indexes","project_id":native.scope_observation().unwrap().members[0].memberships[0].project_id}),
        json!({"view":"sources","project_id":native.scope_observation().unwrap().members[0].memberships[0].project_id,
            "index_id":native.scope_observation().unwrap().members[0].index_id}),
        json!({"view":"recommendations"}),
    ] {
        let canonical = native.query_scope(&serde_json::from_value(args.clone())?)?;
        let queried = scoped
            .call("airk_query_scope".into(), args.as_object().unwrap().clone())
            .await?;
        assert_eq!(payload(&queried)?, canonical);
        assert_eq!(canonical["grant"], expected["grant"]);
        let plan = json!({"schema":"airk.parse.request/1","mode":"execute","verification":"off",
            "plan":{"steps":[{"id":"scope","tool":"query_scope","args":args}]},"output":{"view":"raw","max_bytes":32768}});
        let direct = native.evidence_plan(serde_json::from_value(plan.clone())?)?;
        assert_eq!(direct.steps[0].result.as_ref().unwrap(), &canonical);
        let parsed = scoped
            .call("airk_parse".into(), plan.as_object().unwrap().clone())
            .await?;
        assert_eq!(payload(&parsed)?["steps"][0]["result"], canonical);
    }
    let denied = scoped
        .call(
            "airk_status".into(),
            json!({"response_mode":"full"}).as_object().unwrap().clone(),
        )
        .await?;
    assert_eq!(denied.is_error, Some(true));
    assert_eq!(
        payload(&denied)?["error"]["code"],
        "scoped_read_unavailable"
    );
    assert_eq!(payload(&denied)?["scope_observation"], expected);
    let relationship_args =
        json!({"symbol":"file:public/a.rs","direction":"outgoing","limit":4,"max_bytes":4096});
    let mut wire_args = relationship_args.as_object().unwrap().clone();
    wire_args.insert("verification".into(), json!("off"));
    wire_args.insert("response_mode".into(), json!("full"));
    let actual = scoped.call("airk_relationships".into(), wire_args).await?;
    let relationship_body = payload(&actual)?;
    assert!(
        relationship_body["bounds"].is_object(),
        "{relationship_body}"
    );
    let plan = json!({"schema":"airk.parse.request/1","mode":"execute","verification":"off",
        "plan":{"steps":[{"id":"edges","tool":"relationships","args":relationship_args}]},"output":{"view":"raw","max_bytes":32768}});
    let plan = native.evidence_plan(serde_json::from_value(plan)?)?;
    assert_eq!(
        plan.steps[0].result.as_ref().unwrap()["bounds"],
        relationship_body["bounds"]
    );
    assert_eq!(
        plan.steps[0].result.as_ref().unwrap()["truncation_reasons"],
        relationship_body["truncation_reasons"]
    );
    let binding = airk_core::service::ProjectRegistration::new(
        kernel.root().to_str().unwrap().into(),
        kernel.data_dir().to_str().unwrap().into(),
        kernel.collection().into(),
    )?
    .binding;
    let native_error = scoped
        .read_native(
            local::NativeRead::Settings {
                view: airk_core::native_reads::SettingsView::QuotaPolicy,
                cursor: None,
                max_bytes: 20 << 10,
            },
            binding,
        )
        .await
        .unwrap_err();
    assert_eq!(
        payload(&response::error_result(&native_error))?["scope_observation"],
        expected
    );
    let request = json!({"schema":"airk.parse.request/1","mode":"execute","verification":"off","plan":{"steps":[{"id":"files","tool":"list_files","args":{"prefix":"","limit":10,"max_bytes":4096}}]},"output":{"view":"raw","max_bytes":32768}});
    let direct = native.evidence_plan(serde_json::from_value(request.clone())?)?;
    assert_eq!(serde_json::to_value(&direct.scope_observation)?, expected);
    assert_eq!(
        direct.steps[0].result.as_ref().unwrap()["scope_observation"],
        expected
    );
    let copy: airk_core::workbench::ResultEnvelope =
        serde_json::from_value(serde_json::to_value(&direct)?)?;
    assert_eq!(copy.scope_observation, direct.scope_observation);
    let parsed = scoped
        .call("airk_parse".into(), request.as_object().unwrap().clone())
        .await?;
    assert_ne!(parsed.is_error, Some(true), "{parsed:?}");
    assert_eq!(payload(&parsed)?["scope_observation"], expected);
    assert_eq!(
        payload(&parsed)?["steps"][0]["result"]["scope_observation"],
        expected
    );
    for (tool, args) in [
        ("symbols", json!({"language":"klingon"})),
        ("code_facts", json!({"kind":"bogus_kind"})),
        ("document_facts", json!({"kind":"bogus_kind"})),
    ] {
        let mut wire_args = args.as_object().unwrap().clone();
        wire_args.insert("verification".into(), json!("off"));
        wire_args.insert("response_mode".into(), json!("full"));
        let actual = scoped.call(format!("airk_{tool}"), wire_args).await?;
        let body = payload(&actual)?;
        assert_ne!(actual.is_error, Some(true), "{body}");
        assert!(
            body["filter_observations"]
                .as_array()
                .is_some_and(|rows| !rows.is_empty()),
            "{body}"
        );
        assert!(body.get("cursor").is_none());
        let plan = json!({"schema":"airk.parse.request/1","mode":"execute","verification":"off",
            "plan":{"steps":[{"id":"filtered","tool":tool,"args":args}]},"output":{"view":"raw","max_bytes":32768}});
        let direct = native.evidence_plan(serde_json::from_value(plan)?)?;
        assert_eq!(
            direct.steps[0].result.as_ref().unwrap()["filter_observations"],
            body["filter_observations"]
        );
    }
    let help = scoped
        .call(
            "airk_help".into(),
            json!({"max_bytes":1024}).as_object().unwrap().clone(),
        )
        .await?;
    assert_eq!(payload(&help)?["scope_observation"], expected);
    let legacy = owner
        .call(
            "airk_list_files".into(),
            json!({"verification":"off","response_mode":"full"})
                .as_object()
                .unwrap()
                .clone(),
        )
        .await?;
    assert!(payload(&legacy)?.get("scope_observation").is_none());
    fence.revoke_scoped_reads();
    let scope_refused = scoped
        .call(
            "airk_query_scope".into(),
            json!({"view":"projects"}).as_object().unwrap().clone(),
        )
        .await?;
    assert_eq!(scope_refused.is_error, Some(true));
    assert_eq!(payload(&scope_refused)?["scope_observation"], expected);
    let revoked = scoped
        .call(
            "airk_list_files".into(),
            json!({"verification":"off"}).as_object().unwrap().clone(),
        )
        .await?;
    assert_eq!(revoked.is_error, Some(true));
    assert_eq!(payload(&revoked)?["scope_observation"], expected);
    scoped.close().await?;
    owner.close().await?;
    Ok(())
}

/// Two agents read the same file through real MCP sessions while the folder
/// works. One may read the whole folder and one only `public`.
#[tokio::test]
async fn a_limited_agent_learns_nothing_of_the_folders_work_from_a_read() -> Result<()> {
    use airk_core::{
        index_freshness::{
            AttemptOutcome, FailureCode, RefreshAttempt, RefreshJob, SourceAttempt,
            SourceObservation, WatchEvidence,
        },
        service::{ProjectRegistration, WorkerIdentity},
    };
    let temporary = tempfile::tempdir()?;
    let root = temporary.path().join("source");
    let data = temporary.path().join("data");
    std::fs::create_dir_all(root.join("public"))?;
    std::fs::create_dir(&data)?;
    std::fs::write(root.join("public/a.rs"), "pub struct Public;\n")?;
    std::fs::write(root.join("secret.rs"), "pub struct Secret;\n")?;
    let (root, data) = (root.canonicalize()?, data.canonicalize()?);
    let identity = WorkerIdentity {
        service: Incarnation::from_bytes([1; 16]),
        worker: Incarnation::from_bytes([2; 16]),
        project: ProjectRegistration::new(
            root.to_str().context("root")?.into(),
            data.to_str().context("data")?.into(),
            "paired".into(),
        )?
        .binding,
        fencing_generation: 1,
    };
    let kernel = Kernel::open_service_collection(&root, Some(data), "paired")?
        .with_service_freshness(identity, std::sync::Arc::new(|| None))?;
    let (_, receipt) = kernel.refresh_service_sources(airk_kernel::RefreshRequest {
        refresh: Some(RefreshAttempt {
            job_id: Sha256Digest::from_bytes([1; 32]),
            attempt: 1,
        }),
        explicit: true,
        watch: None,
    })?;
    let checked = receipt.proof.completed_unix_ms;

    let part = authority(&kernel)?;
    let mut whole = part.clone();
    whole.arms[0].1.include.at.path = String::new();
    let mut owner = local::LocalTools::new(kernel.clone()).await?;
    let mut whole = owner
        .selection_session_with_client(whole, ClientFamily::Cli)
        .await?;
    let mut part = owner
        .selection_session_with_client(part, ClientFamily::Cli)
        .await?;
    let read = async |session: &local::LocalTools| -> Result<Value> {
        let reply = session
            .call(
                "airk_list_files".into(),
                json!({"prefix":"public","limit":10,"max_bytes":4096,"verification":"off",
                    "response_mode":"full"})
                .as_object()
                .unwrap()
                .clone(),
            )
            .await?;
        let body = payload(&reply)?;
        assert_eq!(body["paths"], json!(["public/a.rs"]), "{body}");
        Ok(body)
    };

    // A job that runs over files outside `public`, after an attempt that failed.
    let running = "0303030303030303030303030303030303030303030303030303030303030303";
    let idle = SourceObservation {
        observed_unix_ms: 1,
        watch: WatchEvidence::Off,
        configuration_epoch: 1,
        reading: None,
        pending: false,
        paused: false,
        active: None,
        attempt: Some(SourceAttempt {
            job: Some(Sha256Digest::from_bytes([2; 32])),
            attempt: Some(1),
            outcome: AttemptOutcome::Failed,
            publication: None,
            failure: Some(FailureCode::StorageFull),
        }),
    };
    let working = SourceObservation {
        pending: true,
        active: Some(RefreshJob {
            job_id: Sha256Digest::from_bytes([3; 32]),
            processed: 4,
            total: Some(9),
        }),
        ..idle.clone()
    };
    for (sample, state, reason, job) in [
        (
            working,
            "refreshing",
            Value::Null,
            json!({"job_id":running,"processed":4,"total":9}),
        ),
        (idle, "unknown", json!("reconciliation_failed"), Value::Null),
    ] {
        kernel.observe_service_freshness(identity, Some(sample))?;
        let full = read(&whole).await?["freshness"].clone();
        assert_eq!(full["describes"], "folder", "{full}");
        assert_eq!(full["state"], state, "{full}");
        assert_eq!(full["reason"], reason, "{full}");
        assert_eq!(full["job"], job, "{full}");
        // The failure code belongs to the folder's status, not to a read.
        assert!(full.get("failure").is_none(), "{full}");
        assert_eq!(full["last_reconciled_unix_ms"], checked, "{full}");

        let reply = read(&part).await?;
        let mut limited = reply["freshness"].clone();
        let observed = limited
            .as_object_mut()
            .and_then(|fields| fields.remove("checked_unix_ms"))
            .context("a dated answer")?;
        assert!(observed.as_u64().is_some_and(|at| at >= checked));
        assert_eq!(
            limited,
            json!({"index_id":"idx_02020202020202020202020202020202","describes":"selection",
                "state":"unknown","reason":"evidence_unavailable"})
        );
        // No other field of the reply says what this one leaves out.
        let text = reply.to_string();
        for private in [
            running,
            "\"processed\"",
            "storage_full",
            "reconciliation_failed",
        ] {
            assert!(!text.contains(private), "{private}: {text}");
        }
    }
    whole.close().await?;
    part.close().await?;
    owner.close().await?;
    Ok(())
}

#[tokio::test]
async fn preserved_read_failure_retains_current_scope_fence_and_rejects_foreign_observation()
-> Result<()> {
    let temporary = tempfile::tempdir()?;
    let root = temporary.path().join("source");
    std::fs::create_dir_all(root.join("public"))?;
    std::fs::write(root.join("public/a.rs"), "pub struct Public;\n")?;
    let kernel = Kernel::open(&root, Some(temporary.path().join("data")))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let frozen = authority(&kernel)?;
    let native = kernel.with_selection_reads(frozen)?;
    let first = native.scope_observation().unwrap().clone();
    let typed = anyhow::anyhow!("native publication admission")
        .context(airk_kernel::CurrentGateContention::Applying)
        .context(airk_core::scoped_reads::ScopeErrorObservation {
            observation: first.clone(),
            message: "first native owner".into(),
        });
    let preserved = response::PreservedReadFailure::from_error(&typed).unwrap();
    let same = typed.context(preserved);
    assert_eq!(
        payload(&response::error_result(&same))?["scope_observation"],
        serde_json::to_value(&first)?
    );
    let mut current = first.clone();
    current.fingerprint = Sha256Digest::from_bytes([98; 32]);
    current.selection.catalog_revision = CatalogRevision::INITIAL.next()?;
    let changed = same.context(airk_core::scoped_reads::ScopeErrorObservation {
        observation: current.clone(),
        message: "replacement native owner".into(),
    });
    let reply = response::error_result(&changed);
    let body = payload(&reply)?;
    assert_eq!(body["scope_observation"], serde_json::to_value(current)?);
    assert_eq!(body["error"]["code"], "scoped_read_unavailable");
    assert_eq!(body["error"]["retryable"], false);
    assert_eq!(reply.is_error, Some(true));
    Ok(())
}

#[tokio::test]
async fn scoped_parse_reply_follows_its_plan_output_allowance_not_the_read_frame() -> Result<()> {
    let temporary = tempfile::tempdir()?;
    let root = temporary.path().join("source");
    std::fs::create_dir_all(root.join("public"))?;
    let text: String = (1..=1200)
        .map(|line| {
            format!(
                "Line {line:04}: the scoped plan reply keeps its own declared output allowance.\n"
            )
        })
        .collect();
    std::fs::write(root.join("public/large.txt"), text)?;
    let kernel = Kernel::open(&root, Some(temporary.path().join("data")))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let authority = authority(&kernel)?;
    let owner = local::LocalTools::new(kernel.clone()).await?;
    let scoped = owner
        .selection_session_with_client(authority, ClientFamily::Cli)
        .await?;
    let plan = |output: usize| {
        let steps = [(1, 380), (381, 760), (761, 1140)]
            .iter()
            .enumerate()
            .map(|(index, (start, end))| json!({"id":format!("r{index}"),"tool":"read_file",
                "args":{"path":"public/large.txt","start_line":start,"end_line":end,"max_bytes":32768}}))
            .collect::<Vec<_>>();
        json!({"schema":"airk.parse.request/1","mode":"execute","verification":"off",
            "plan":{"steps":steps},"output":{"view":"raw","max_bytes":output}})
    };
    let wide = scoped
        .call(
            "airk_parse".into(),
            plan(262_144).as_object().unwrap().clone(),
        )
        .await?;
    let wide_bytes = serde_json::to_vec(&wide)?.len();
    assert_ne!(wide.is_error, Some(true), "{wide:?}");
    let body = payload(&wide)?;
    assert!(body["scope_observation"].is_object());
    assert_eq!(body["plan"]["output"]["max_bytes"], 262_144);
    assert!(
        body["steps"]
            .as_array()
            .unwrap()
            .iter()
            .all(|step| step["status"] == "complete" && step["result"].is_object()),
        "{body}"
    );
    // The complete reply is larger than the ordinary 64 KiB read frame.
    assert!(wide_bytes > airk_core::MAX_RESPONSE_BYTES, "{wide_bytes}");
    assert!(wide_bytes <= 262_144);
    // A plan declaring the ordinary allowance keeps the ordinary bound.
    let narrow = scoped
        .call(
            "airk_parse".into(),
            plan(65_536).as_object().unwrap().clone(),
        )
        .await?;
    assert!(serde_json::to_vec(&narrow)?.len() <= airk_core::MAX_RESPONSE_BYTES);
    Ok(())
}
