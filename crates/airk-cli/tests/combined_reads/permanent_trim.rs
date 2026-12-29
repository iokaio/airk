// SPDX-License-Identifier: Apache-2.0
//! Real native policy admission and evidence transport regression. Reuses the
//! enclosing isolated process owner; no installed runtime or source is modified.
use super::*;
use airk_core::{
    catalog_management::CatalogOperation,
    catalog_source_draft::{
        SourceMutationDraft, SourceMutationDraftSelection, SourceMutationSelection,
    },
    index_catalog::{CatalogRevision, PathScope},
    service::{JobOutcome, RequestKey},
};

#[path = "deleted_source_recovery.rs"]
pub(super) mod deleted_source_recovery;

pub(super) async fn policy_key(f: &Fixture, nonce: u8) -> Result<RequestKey> {
    let response =
        crate::common::registry::request(&f.control, ControlMethod::RequestEpoch).await?;
    let ControlResponse::RequestEpoch { namespace, epoch } = response else {
        anyhow::bail!(
            "policy request epoch refused: {}",
            serde_json::to_string(&response)?
        );
    };
    Ok(RequestKey {
        namespace,
        epoch,
        nonce: Incarnation::from_bytes([nonce; 16]),
    })
}

pub(super) fn policy_revision(f: &Fixture) -> Result<CatalogRevision> {
    Ok(ServiceRegistry::open_saved(&f.control)?
        .catalog_state()?
        .context("policy catalog missing")?
        .revision)
}

pub(super) async fn policy_rpc_cli(f: &Fixture, method: ControlMethod) -> Result<Value> {
    let request = tempfile::NamedTempFile::new_in(f.owner.path())?;
    fs::write(request.path(), serde_json::to_vec(&method)?)?;
    let mut command = Ctl::new();
    command
        .args(["service", "rpc", "--runtime-dir"])
        .arg(&f.control)
        .arg("--request-file")
        .arg(request.path());
    ensure!(
        crate::common::registry::observation(&method),
        "policy CLI fixture requires an observation"
    );
    tokio::task::spawn_blocking(move || {
        let _request = request;
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            let output = read_retry::once_until(&command, until)?;
            ensure!(
                output.status.success(),
                "native metadata CLI failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let response: Value = serde_json::from_slice(&output.stdout)
                .context("native metadata CLI omitted complete response")?;
            if response["status"] != "failure"
                || response["code"] != crate::common::registry::UNKNOWN
            {
                return Ok(response);
            }
            ensure!(
                Instant::now() + Duration::from_millis(25) < until,
                "policy CLI observation did not settle"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    })
    .await?
}

pub(super) async fn policy_draft(
    f: &Fixture,
    nonce: u8,
    change: SourceMutationSelection,
) -> Result<SourceMutationDraft> {
    let selection = SourceMutationDraftSelection {
        key: policy_key(f, nonce).await?,
        expected_catalog_revision: policy_revision(f)?,
        index_id: f.indexes[2],
        change,
    };
    let deadline = Instant::now() + Duration::from_secs(90);
    let response = loop {
        let response = crate::common::registry::request(
            &f.control,
            ControlMethod::CatalogSourceMutationDraft {
                selection: selection.clone(),
            },
        )
        .await?;
        let delay = if matches!(response, ControlResponse::SourceChangeBusy { .. }) {
            Some(Duration::from_millis(25))
        } else {
            crate::common::registry::busy_delay(&response)
        };
        if let Some(delay) = delay
            && Instant::now() + delay < deadline
        {
            // Read-only preparation may wait for accepted setup work. Never
            // replay or bypass a mutating admission.
            tokio::time::sleep(delay).await;
            continue;
        }
        break response;
    };
    let ControlResponse::CatalogSourceMutationDraft { draft, .. } = response else {
        anyhow::bail!(
            "native policy draft refused: {}; fixture diagnostics: {}",
            serde_json::to_string(&response)?,
            fs::read_to_string(f.owner.path().join("service.log")).unwrap_or_default()
        );
    };
    draft.validate()?;
    Ok(draft)
}

pub(super) async fn apply_policy(f: &Fixture, draft: &SourceMutationDraft) -> Result<()> {
    // Mutating IPC is submitted once. Its saved request/preview are retained for
    // exact receipt recovery; transport uncertainty does not allocate another key.
    let mut response = crate::common::registry::request(
        &f.control,
        ControlMethod::CatalogApply {
            request: draft.request.clone(),
            preview_digest: draft.preview_digest,
        },
    )
    .await?;
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        match &response {
            ControlResponse::CatalogApplied { .. } => break,
            ControlResponse::CatalogReceipt {
                receipt: Some(receipt),
                fence: Some(airk_core::catalog_fences::FenceObservation::Applied(fenced)),
            } => {
                response = ControlResponse::CatalogApplied {
                    receipt: receipt.clone(),
                    fenced_receipt: Some(fenced.clone()),
                };
                break;
            }
            ControlResponse::CatalogOutcomeUnknown {
                caller,
                key,
                request_digest,
                ..
            } => {
                ensure!(
                    *caller == draft.request.caller
                        && *key == draft.request.key
                        && *request_digest == draft.request.identity()?,
                    "unknown policy outcome changed request identity"
                );
            }
            ControlResponse::CatalogReceipt {
                receipt: None,
                fence: Some(airk_core::catalog_fences::FenceObservation::Pending(_)),
            } => (),
            _ => anyhow::bail!(
                "native policy application refused: {}",
                serde_json::to_string(&response)?
            ),
        }
        ensure!(
            Instant::now() < deadline,
            "policy fence did not settle: {}",
            serde_json::to_string(&response)?
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
        // Observe the same accepted request; never resubmit CatalogApply.
        response = crate::common::registry::request(
            &f.control,
            ControlMethod::CatalogReceipt {
                caller: draft.request.caller,
                key: draft.request.key.clone(),
            },
        )
        .await?;
    }
    let ControlResponse::CatalogApplied {
        receipt,
        fenced_receipt,
    } = response
    else {
        anyhow::bail!(
            "native policy application refused: {}",
            serde_json::to_string(&response)?
        );
    };
    assert_eq!(receipt.request_digest, draft.request.identity()?);
    let fenced = fenced_receipt.context("policy application omitted native worker fence")?;
    fenced.validate()?;
    Ok(())
}

/// The reviewed purge of removed folder 2. Its removal alone must have kept the
/// index files and their storage record; only the purge deletes both.
pub(super) async fn purge_retained_index(f: &Fixture, nonce: u8) -> Result<()> {
    use airk_core::{
        catalog_management::{CatalogEntity, CatalogItem, CatalogRequest},
        index_catalog::RemovedIndexData,
    };
    let id = f.indexes[2];
    let mut registry = ServiceRegistry::open_saved(&f.control)?;
    ensure!(
        !registry.project_was_removed(f.registrations[2].binding)?,
        "the removal deleted the index files without a purge"
    );
    let detail = registry.catalog_detail(&CatalogEntity::Index { id }, None)?;
    drop(registry);
    let Some(CatalogItem::Index(index)) = detail.item else {
        anyhow::bail!("the removed folder lost its definition before the purge");
    };
    assert!(index.tombstone, "{index:?}");
    assert_eq!(index.index_data, Some(RemovedIndexData::Retained));

    let request = CatalogRequest {
        caller: Incarnation::from_bytes([nonce; 16]),
        key: policy_key(f, nonce).await?,
        expected_catalog_revision: detail.revision,
        operation: CatalogOperation::PurgeIndex {
            id,
            expected_definition_revision: index.definition_revision,
        },
    };
    let review = crate::common::registry::request(
        &f.control,
        ControlMethod::CatalogPreview {
            request: request.clone(),
        },
    )
    .await?;
    let ControlResponse::CatalogPreview {
        preview,
        preview_digest,
    } = review
    else {
        anyhow::bail!("purge review refused: {}", serde_json::to_string(&review)?);
    };
    let kept: Vec<_> = preview
        .retained_index
        .iter()
        .map(|kept| (&kept.data_root, &kept.collection))
        .collect();
    let registration = &f.registrations[2];
    assert_eq!(kept, [(&registration.data_root, &registration.collection)]);
    let applied = crate::common::registry::request(
        &f.control,
        ControlMethod::CatalogApply {
            request,
            preview_digest,
        },
    )
    .await?;
    ensure!(
        matches!(applied, ControlResponse::CatalogApplied { .. }),
        "purge refused: {}",
        serde_json::to_string(&applied)?
    );
    Ok(())
}

fn policy_parity(label: &str, left: &Value, right: &Value) -> Result<()> {
    // Authenticate each actual transport body before normalizing its documented
    // request/timing identities. Source text and complete logical data stay literal.
    assert_parity(label, &body(left)?, &body(right)?)
}

async fn policy_agent_reply(
    f: &Fixture,
    session: &mut McpSession,
    id: u64,
    tool: &str,
    arguments: &Value,
) -> Result<Value> {
    let wire = session.call_mcp(id, tool, arguments.clone())?;
    ensure!(
        wire.get("error").is_none(),
        "MCP RPC refused {tool}: {wire}"
    );
    let piped = session.pipe(f, tool, arguments).await?;
    let received = agent_parity_body(&wire["result"])?;
    assert_eq!(agent_parity_body(&piped)?, received, "{tool}");
    Ok(received)
}

async fn policy_index_status(f: &Fixture) -> Result<Value> {
    let method = ControlMethod::IndexStatus {
        project: f.registrations[2].binding,
        read_attempt: crate::common::registry::read_attempt(
            Instant::now() + Duration::from_secs(5),
        )?,
    };
    let ControlResponse::ToolResult { result } =
        crate::common::registry::request(&f.control, method).await?
    else {
        anyhow::bail!("owner status refused the policy folder");
    };
    common::native::body(&result)
}
pub(super) async fn wait_policy(f: &Fixture) -> Result<airk_core::catalog_policy::PolicySnapshot> {
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        let response = crate::common::registry::request(
            &f.control,
            ControlMethod::CatalogPolicyStatus {
                index_id: f.indexes[2],
            },
        )
        .await?;
        let ControlResponse::CatalogPolicyStatus {
            snapshot: Some(snapshot),
            ..
        } = response
        else {
            anyhow::bail!(
                "native policy observation omitted durable intent: {}",
                serde_json::to_string(&response)?
            );
        };
        snapshot.validate()?;
        let response =
            crate::common::registry::request(&f.control, ControlMethod::Job { id: snapshot.job })
                .await?;
        let ControlResponse::Job { job } = response else {
            anyhow::bail!(
                "native policy job observation refused: {}",
                serde_json::to_string(&response)?
            );
        };
        if let Some(outcome) = job.outcome {
            ensure!(
                matches!(outcome, JobOutcome::Succeeded { .. }),
                "native policy job failed: {outcome:?}; policy: {snapshot:?}"
            );
            if snapshot.application.is_some() {
                return Ok(snapshot);
            }
        }
        ensure!(
            Instant::now() < deadline,
            "native policy removal remained pending: {snapshot:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// Read the policy Index (Project 2, Index 2) after a policy change. Reads go
/// through a window granted at the service's current catalog revision, so the
/// session names only the membership atoms.
pub(super) fn trim_selector() -> SourceMutationSelection {
    SourceMutationSelection::TrimPath {
        source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([52; 16])),
        kind: PathScope::Subtree,
        path: "private".into(),
    }
}

fn forbid_trimmed_bytes(value: &Value) -> Result<()> {
    ensure!(
        !serde_json::to_string(value)?.contains("P9_BLOCKED_SENTINEL"),
        "blocked retained source escaped: {value}"
    );
    fn visit(value: &Value) -> Result<()> {
        match value {
            Value::Array(values) => {
                for value in values {
                    visit(value)?;
                }
            }
            Value::Object(object) => {
                ensure!(
                    object.get("status") != Some(&json!("not_modified")),
                    "blocked representation validator was renewed: {value}"
                );
                if let Some(paths) = object.get("paths").and_then(Value::as_array) {
                    ensure!(
                        !paths.iter().any(|path| path
                            .as_str()
                            .is_some_and(|path| path.starts_with("private/"))),
                        "blocked path escaped inventory: {value}"
                    );
                }
                if object.contains_key("source_hash")
                    || object.contains_key("content_hash")
                    || object.contains_key("start_line")
                {
                    ensure!(
                        !object
                            .get("path")
                            .and_then(Value::as_str)
                            .is_some_and(|path| path.starts_with("private/")),
                        "blocked retained location escaped: {value}"
                    );
                }
                for value in object.values() {
                    visit(value)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    visit(value)?;
    if let Ok(logical) = body(value) {
        visit(&logical)?;
    }
    Ok(())
}

async fn retire_policy_index(
    f: &Fixture,
    nonce: u8,
    expected: &airk_core::catalog_policy::PolicySnapshot,
) -> Result<()> {
    let draft = policy_draft(f, nonce, SourceMutationSelection::RetireIndex).await?;
    apply_policy(f, &draft).await?;
    purge_retained_index(f, !nonce).await?;
    let registration = &f.registrations[2];
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        if ServiceRegistry::open_saved(&f.control)?.project_was_removed(registration.binding)? {
            break;
        }
        ensure!(
            Instant::now() < deadline,
            "retired policy cleanup did not complete; diagnostics: {}",
            fs::read_to_string(f.owner.path().join("service.log")).unwrap_or_default()
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let method = ControlMethod::CatalogPolicyStatus {
        index_id: f.indexes[2],
    };
    let response = crate::common::registry::request(&f.control, method.clone()).await?;
    assert_eq!(
        policy_rpc_cli(f, method).await?,
        serde_json::to_value(&response)?,
        "retired policy status lost canonical fields"
    );
    let ControlResponse::CatalogPolicyStatus {
        snapshot: Some(snapshot),
        job: Some(job),
        ..
    } = response
    else {
        anyhow::bail!(
            "retirement lost permanent policy status: {}",
            serde_json::to_string(&response)?
        );
    };
    assert_eq!(snapshot.policy, expected.policy);
    assert_eq!(snapshot.job, expected.job);
    assert_eq!(job.id, expected.job);
    assert!(
        matches!(
            job.state,
            airk_core::service::JobState::Succeeded
                | airk_core::service::JobState::Failed
                | airk_core::service::JobState::Canceled
        ),
        "retirement left active policy work: {job:?}"
    );
    let capsule = airk_store::current::policy_capsule::PolicyCapsule::load(
        &Path::new(&registration.data_root)
            .join("collections-1.4")
            .join(&registration.collection),
    )?
    .context("retirement lost enforcement copy")?;
    assert_eq!(capsule.policy, expected.policy);
    let registry = ServiceRegistry::open_saved(&f.control)?;
    assert!(
        !registry
            .pending_project_removals(None, 32)?
            .iter()
            .any(|item| item.binding == registration.binding)
    );
    drop(registry);
    let response = crate::common::registry::request(
        &f.control,
        ControlMethod::Register {
            project: registration.clone(),
        },
    )
    .await;
    if matches!(&response, Err(error) if error.is::<crate::common::registry::OutcomeUnknown>()) {
        let roster = crate::common::registry::request(
            &f.control,
            ControlMethod::Projects {
                after: None,
                revision: None,
                limit: 32,
            },
        )
        .await?;
        let ControlResponse::Projects { page } = roster else {
            anyhow::bail!("retired registration status unavailable");
        };
        assert!(
            page.after.is_none()
                && page
                    .projects
                    .iter()
                    .all(|row| row.registration.binding != registration.binding)
        );
    } else {
        assert!(
            matches!(response?, ControlResponse::Failure { .. }),
            "registration bypassed retired policy"
        );
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires source-bound pre-policy Store helper in AIRK_PRE_POLICY_STORE_HELPER; run serially"]
async fn permanent_trim_rejects_actual_pre_policy_store_handlers_after_retirement() -> Result<()> {
    let helper = PathBuf::from(
        std::env::var_os("AIRK_PRE_POLICY_STORE_HELPER")
            .context("select the independently built entry-revision Store test helper")?,
    )
    .canonicalize()?;
    ensure!(helper.is_file(), "pre-policy test helper is unavailable");
    let f = Fixture::new(true)?;
    let _service = f.start().await?;
    let registration = &f.registrations[2];
    let probe = |expect: &str| {
        let mut command = Command::new(&helper);
        command
            .args([
                "--exact",
                "p9_pre_policy_probe::p9_pre_policy_owner_probe",
                "--test-threads=1",
                "--nocapture",
            ])
            .env("AIRK_PRE_POLICY_ROOT", &registration.root)
            .env("AIRK_PRE_POLICY_DATA", &registration.data_root)
            .env("AIRK_PRE_POLICY_COLLECTION", &registration.collection)
            .env("AIRK_PRE_POLICY_CONTROL", &f.control)
            .env("AIRK_PRE_POLICY_EXPECT", expect)
            .stdin(Stdio::null());
        let output = command.output()?;
        ensure!(
            output.status.success(),
            "entry-revision native {expect} probe failed: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        ensure!(
            String::from_utf8_lossy(&output.stdout).contains("1 passed; 0 failed"),
            "entry-revision helper did not execute its exact native probe"
        );
        Ok::<_, anyhow::Error>(())
    };
    probe("read_works")?;
    let draft = policy_draft(&f, 101, trim_selector()).await?;
    apply_policy(&f, &draft).await?;
    let snapshot = wait_policy(&f).await?;
    retire_policy_index(&f, 102, &snapshot).await?;
    let directory = Path::new(&registration.data_root)
        .join("collections-1.4")
        .join(&registration.collection);
    let before_owner = fs::read(directory.join("service-owner.json"))?;
    let before_capsule = fs::read(directory.join("source-policy.json"))?;
    probe("read_refused")?;
    probe("purge_refused")?;
    assert_eq!(
        fs::read(directory.join("service-owner.json"))?,
        before_owner
    );
    assert_eq!(
        fs::read(directory.join("source-policy.json"))?,
        before_capsule
    );
    f.assert_sources_unchanged()?;
    Ok(())
}

#[tokio::test]
async fn permanent_trim_fences_retained_grants_and_preserves_native_cli_mcp_results() -> Result<()>
{
    let f = Fixture::new(true)?;
    let registration = f.registrations[2].clone();
    let blocked = Path::new(&registration.root).join("private/hidden.rs");
    let allowed = Path::new(&registration.root).join("api/types.rs");
    let blocked_source =
        "// P9_BLOCKED_SENTINEL\npub struct HiddenTrimEvidence;\npub fn hiddenneedle() {}\n";
    let allowed_source =
        "// SPDX-License-Identifier: Apache-2.0\npub struct AllowedTrimEvidence;\n";
    fs::write(&blocked, blocked_source)?;
    fs::write(&allowed, allowed_source)?;
    airk_kernel::Kernel::open_service_collection(
        &registration.root,
        Some(registration.data_root.clone().into()),
        &registration.collection,
    )?
    .index()?;
    let service = f.start().await?;
    let folder = f.indexes[2].to_string();
    let mut old_mcp = McpSession::start_scope(&f, http::Scope::indexes([f.indexes[2]]))?;
    let search = json!({"op":"search","input":{"query":"hiddenneedle","limit":16}});
    let read_blocked =
        json!({"op":"read","input":{"path":"private/hidden.rs","lines":{"start":1,"end":3}}});
    let blocked_agent = json!({"path":"private/hidden.rs","lines":"1:3"});
    let before =
        common::native::owner_evidence(&f.control, &folder, read_blocked.clone(), None, None)
            .await?
            .map_err(|error| anyhow::anyhow!("pre-trim owner read refused: {error:?}"))?;
    let before_value = serde_json::to_value(&before)?;
    assert_eq!(
        before_value["result"]["output"]["text"],
        blocked_source.trim_end()
    );
    let old_reference = before_value["result"]["output"]["ref"]
        .as_str()
        .context("pre-trim source reference")?;
    let mcp_before =
        policy_agent_reply(&f, &mut old_mcp, 10, "read_source", &blocked_agent).await?;
    assert_eq!(mcp_before["result"], before_value["result"]);
    let draft = policy_draft(&f, 81, trim_selector()).await?;
    assert!(matches!(
        draft.request.operation,
        CatalogOperation::ChangeIndexPolicy { .. }
    ));
    apply_policy(&f, &draft).await?;
    let snapshot = wait_policy(&f).await?;
    assert_eq!(snapshot.policy.denies.len(), 1);
    assert_eq!(snapshot.policy.denies[0].path, "private");
    let applied = snapshot
        .application
        .as_ref()
        .context("policy application absent")?;
    assert!(applied.removal_publication.is_some());
    assert!(!applied.no_index);
    assert!(applied.removed_artifacts >= 2);
    let method = ControlMethod::CatalogPolicyStatus {
        index_id: f.indexes[2],
    };
    let native_status = crate::common::registry::request(&f.control, method.clone()).await?;
    assert_eq!(
        policy_rpc_cli(&f, method).await?,
        serde_json::to_value(native_status)?,
        "CLI policy status dropped canonical fields"
    );
    assert!(
        ServiceRegistry::open_saved(&f.control)?
            .get(registration.binding)?
            .paused,
        "explicit retained removal changed the user's pause setting"
    );

    let stale = common::native::owner_evidence(
        &f.control,
        &folder,
        read_blocked.clone(),
        Some(&before.context),
        None,
    )
    .await?
    .err()
    .context("old policy context answered after trim")?;
    assert_eq!(stale.code, "read_context_changed", "{stale:?}");
    assert!(!stale.retryable);
    forbid_trimmed_bytes(&serde_json::to_value(&*stale)?)?;
    let old = policy_agent_reply(
        &f,
        &mut old_mcp,
        40,
        "read_source",
        &json!({"ref":old_reference}),
    )
    .await?;
    assert_eq!(old["error"]["code"], "scoped_read_unavailable", "{old}");
    forbid_trimmed_bytes(&old)?;
    drop(old_mcp);

    let mut mcp = McpSession::start_scope(&f, http::Scope::indexes([f.indexes[2]]))?;
    wait_at_rest(&f, 2, "reconciliation_pending").await?;
    let native = common::native::owner_evidence(
        &f.control,
        &folder,
        json!({"op":"read","input":{"path":"api/types.rs","lines":{"start":1,"end":2}}}),
        None,
        None,
    )
    .await?
    .map_err(|error| anyhow::anyhow!("allowed evidence refused: {error:?}"))?;
    let shown = policy_agent_reply(
        &f,
        &mut mcp,
        50,
        "read_source",
        &json!({"path":"api/types.rs","lines":"1:2"}),
    )
    .await?;
    assert_eq!(shown["result"], serde_json::to_value(&native.result)?);
    assert_eq!(shown["result"]["output"]["text"], allowed_source.trim_end());
    assert_eq!(shown["result"]["output"]["verification"], "matched");
    assert_eq!(
        shown["result"]["output"]["at"],
        place(&f, 2, "api/types.rs")
    );
    let pin_method = |path: &Path| ControlMethod::NativeRead {
        project: registration.binding,
        request: airk_core::native_reads::NativeRead::PrepareInputFile {
            path: path.to_str().unwrap().into(),
            max_source_bytes: 1 << 20,
        },
        usage_client: airk_core::usage::ClientFamily::Unknown,
    };
    let allowed_pin = crate::common::registry::request(&f.control, pin_method(&allowed)).await?;
    let ControlResponse::NativeRead { result } = allowed_pin else {
        anyhow::bail!(
            "allowed native source pin refused: {}",
            serde_json::to_string(&allowed_pin)?
        );
    };
    let input: airk_core::service_configuration::InputFile = serde_json::from_value(result)?;
    input.validate()?;
    {
        use sha2::{Digest, Sha256};
        assert_eq!(
            input.sha256.to_string(),
            format!("{:x}", Sha256::digest(allowed_source.as_bytes()))
        );
    }
    // native read: a blocked native management pin must refuse before hashing.
    let blocked_pin = crate::common::registry::request(&f.control, pin_method(&blocked)).await?;
    let ControlResponse::NativeRead { result } = blocked_pin else {
        anyhow::bail!(
            "blocked native pin returned no read result: {}",
            serde_json::to_string(&blocked_pin)?
        );
    };
    assert_eq!(
        result["error"]["code"], "source_policy_unavailable",
        "blocked native pin did not preserve its typed refusal: {result}"
    );
    assert!(result.get("sha256").is_none());
    forbid_trimmed_bytes(&result)?;

    let cases = [
        (
            "search",
            json!({"query":"hiddenneedle","kind":"definition"}),
        ),
        ("read_source", blocked_agent.clone()),
        (
            "read_source",
            json!({"path":"private/hidden.rs","outline":true}),
        ),
        ("read_source", json!({"ref":old_reference})),
        (
            "related_code",
            json!({"target":"private/hidden.rs","focus":"dependencies"}),
        ),
        ("map_change", json!({"target":"private/hidden.rs"})),
        ("project_overview", json!({"brief":true})),
    ];
    for (offset, (tool, args)) in cases.into_iter().enumerate() {
        let answer = policy_agent_reply(&f, &mut mcp, 100 + offset as u64, tool, &args).await?;
        forbid_trimmed_bytes(&answer)?;
    }
    let denied = common::native::owner_evidence(&f.control, &folder, read_blocked, None, None)
        .await?
        .err()
        .context("owner read a trimmed source")?;
    assert_eq!(denied.code, "location_not_found", "{denied:?}");
    assert!(!denied.retryable);
    let status = policy_index_status(&f).await?;
    assert_eq!(
        status["source_policy"]["control_dependencies"],
        serde_json::to_value(airk_ingest::permanent_policy::control_dependencies())?
    );
    forbid_trimmed_bytes(&status)?;
    http::assert_open_read_refused(&mcp.call_mcp(190, "airk_status", json!({}))?)?;
    drop(mcp);
    drop(service);
    let kernel = airk_kernel::Kernel::open_service_collection(
        &registration.root,
        Some(registration.data_root.clone().into()),
        &registration.collection,
    )?;
    kernel.index()?;
    assert!(
        !kernel
            .list_files("private/", 16, 8192)?
            .paths
            .iter()
            .any(|path| path.starts_with("private/")),
        "native rebuild resurrected denied source"
    );
    drop(kernel);
    let restarted = f.start().await?;
    let result = common::native::owner_evidence(&f.control, &folder, search.clone(), None, None)
        .await?
        .map_err(|error| anyhow::anyhow!("search after restart refused: {error:?}"))?;
    let result = serde_json::to_value(&result)?;
    forbid_trimmed_bytes(&result)?;
    assert_eq!(result["result"]["output"]["results"], json!([]));
    let unblock = policy_draft(
        &f,
        83,
        SourceMutationSelection::UnblockPath {
            rule_id: snapshot.policy.denies[0].rule_id,
        },
    )
    .await?;
    apply_policy(&f, &unblock).await?;
    let unblocked = wait_policy(&f).await?;
    assert!(unblocked.policy.denies.is_empty());
    assert!(unblocked.policy.epoch > snapshot.policy.epoch);
    let before_reindex =
        common::native::owner_evidence(&f.control, &folder, search.clone(), None, None)
            .await?
            .map_err(|error| anyhow::anyhow!("search after unblock refused: {error:?}"))?;
    let before_reindex = serde_json::to_value(&before_reindex)?;
    forbid_trimmed_bytes(&before_reindex)?;
    assert_eq!(before_reindex["result"]["output"]["results"], json!([]));
    let status = policy_index_status(&f).await?;
    assert_eq!(status["source_policy"]["blocked"], false, "{status}");
    assert_eq!(status["source_policy"]["removal_pending"], false);
    wait_at_rest(&f, 2, "reconciliation_pending").await?;
    drop(restarted);
    let kernel = airk_kernel::Kernel::open_service_collection(
        &registration.root,
        Some(registration.data_root.clone().into()),
        &registration.collection,
    )?;
    kernel.index()?;
    assert!(
        kernel
            .list_files("private/", 16, 8192)?
            .paths
            .iter()
            .any(|path| path == "private/hidden.rs"),
        "explicit indexing after reviewed Unblock did not restore eligible evidence"
    );
    drop(kernel);
    let _reopened = f.start().await?;
    let restored = common::native::owner_evidence(&f.control, &folder, search, None, None)
        .await?
        .map_err(|error| anyhow::anyhow!("search after reindex refused: {error:?}"))?;
    let restored = serde_json::to_value(&restored)?;
    let rows = restored["result"]["output"]["results"]
        .as_array()
        .context("restored results")?;
    assert!(
        rows.iter().any(|row| row["path"] == "private/hidden.rs"
            && row["text"]
                .as_str()
                .is_some_and(|line| line.contains("hiddenneedle"))),
        "{restored}"
    );
    let retrim = policy_draft(&f, 85, trim_selector()).await?;
    apply_policy(&f, &retrim).await?;
    let retrimmed = wait_policy(&f).await?;
    retire_policy_index(&f, 86, &retrimmed).await?;
    f.assert_sources_unchanged()?;
    assert_eq!(fs::read_to_string(blocked)?, blocked_source);
    assert_eq!(fs::read_to_string(allowed)?, allowed_source);
    Ok(())
}

#[tokio::test]
async fn permanent_trim_quota_failure_preserves_evidence_during_retirement() -> Result<()> {
    let mut f = Fixture::new(true)?;
    f.session.project_ids = vec![f.projects[2]];
    f.session.index_ids = Some(vec![f.indexes[2]]);
    let registration = &f.registrations[2];
    let quota = airk_store::quota::Quota::open_service(Path::new(&registration.data_root))?;
    let status = quota.status()?;
    let original = quota.policy()?;
    let mut limited = original.clone();
    limited.collections.insert(
        registration.collection.clone(),
        status.collections[&registration.collection].used_bytes
            + status.collections[&registration.collection].reserved_bytes
            + 131_072,
    );
    quota.configure(limited)?;
    let _service = f.start().await?;
    let draft = policy_draft(&f, 91, trim_selector()).await?;
    apply_policy(&f, &draft).await?;
    let deadline = Instant::now() + Duration::from_secs(90);
    let failed = loop {
        let response = crate::common::registry::request(
            &f.control,
            ControlMethod::CatalogPolicyStatus {
                index_id: f.indexes[2],
            },
        )
        .await?;
        let ControlResponse::CatalogPolicyStatus {
            snapshot: Some(snapshot),
            job: Some(job),
            ..
        } = response
        else {
            anyhow::bail!(
                "failed policy status was unavailable: {}",
                serde_json::to_string(&response)?
            );
        };
        if matches!(
            job.state,
            airk_core::service::JobState::Failed
                | airk_core::service::JobState::Canceled
                | airk_core::service::JobState::Succeeded
        ) {
            assert_eq!(
                job.state,
                airk_core::service::JobState::Failed,
                "quota fixture did not fail native admission: {job:?}"
            );
            assert!(snapshot.application.is_none());
            break snapshot;
        }
        ensure!(
            Instant::now() < deadline,
            "quota-failed trim did not settle: {job:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    };
    let directory = Path::new(&registration.data_root)
        .join("collections-1.4")
        .join(&registration.collection);
    assert!(
        airk_store::current::policy_capsule::PolicyCapsule::load(&directory)?.is_none(),
        "fixture must fail before capsule write"
    );
    retire_policy_index(&f, 92, &failed).await?;
    let retained = airk_store::current::policy_capsule::PolicyCapsule::load(&directory)?
        .context("failed trim lost its enforcement copy during retirement")?;
    assert!(
        retained.application.is_none(),
        "retirement fabricated a native removal publication"
    );
    f.assert_sources_unchanged()?;
    Ok(())
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
#[tokio::test]
async fn an_agent_gets_no_evidence_when_the_applied_source_policy_is_unavailable() -> Result<()> {
    let fixture = Fixture::new(true)?;
    let mut service = fixture.start().await?;
    let registration = &fixture.registrations[2];
    let query = json!({"path":"api/policy.md"});
    let draft = policy_draft(&fixture, 84, trim_selector()).await?;
    apply_policy(&fixture, &draft).await?;
    let policy = wait_policy(&fixture).await?;
    assert!(policy.application.is_some());
    let mut before = McpSession::start_scope(&fixture, http::Scope::indexes([fixture.indexes[2]]))?;
    let available = policy_agent_reply(&fixture, &mut before, 31, "read_source", &query).await?;
    drop(before);
    assert!(
        available["result"]["output"]["locations"][0]["text"]
            .as_str()
            .is_some_and(|text| text.contains("boundaryneedle 2 api")),
        "{available}"
    );

    let stopping = common::registry::request(&fixture.control, ControlMethod::Shutdown).await?;
    assert!(matches!(stopping, ControlResponse::Stopping));
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(status) = service.child.try_wait()? {
            assert!(status.success(), "{status}");
            break;
        }
        ensure!(Instant::now() < deadline, "policy fixture did not stop");
        tokio::task::yield_now().await;
    }
    drop(service);
    let directory = Path::new(&registration.data_root)
        .join("collections-1.4")
        .join(&registration.collection);
    let capsule = directory.join("source-policy.json");
    let held = fixture.owner.path().join("retained-policy-capsule.json");
    assert!(capsule.is_file());
    fs::rename(&capsule, &held)?;
    let _service = fixture.start().await?;
    let owner = policy_index_status(&fixture).await?;
    assert_eq!(
        owner["index_error"]["code"], "source_policy_unavailable",
        "{owner}"
    );
    assert!(owner["publication"].is_null(), "{owner}");
    let mut after = McpSession::start_scope(&fixture, http::Scope::indexes([fixture.indexes[2]]))?;
    let refused = policy_agent_reply(&fixture, &mut after, 32, "read_source", &query).await?;
    assert_eq!(
        refused.as_object().context("agent refusal object")?.len(),
        1,
        "{refused}"
    );
    let error = refused["error"]
        .as_object()
        .context("agent refusal error")?;
    assert_eq!(error.len(), 3, "{refused}");
    assert_eq!(error["code"], "scoped_read_unavailable", "{refused}");
    assert_eq!(error["retryable"], false, "{refused}");
    assert!(error["message"].is_string());
    assert!(held.is_file());
    Ok(())
}

#[tokio::test]
async fn t07_permanent_restriction_hides_whether_unsupported_inputs_exist() -> Result<()> {
    let run = async |with_pdf: bool| -> Result<Value> {
        let f = Fixture::new(true)?;
        let registration = &f.registrations[2];
        let root = Path::new(&registration.root);
        fs::write(
            root.join("api/t07_permitted.md"),
            "# t07unsupportedcontrol\n",
        )?;
        fs::write(
            root.join("private/t07_hidden.md"),
            "# t07unsupportedcontrol\n",
        )?;
        if with_pdf {
            fs::write(root.join("private/t07_hidden.pdf"), "%PDF-1.4\n")?;
        }
        airk_kernel::Kernel::open_service_collection(
            root,
            Some(PathBuf::from(&registration.data_root)),
            &registration.collection,
        )?
        .index()?;
        let _service = f.start().await?;
        let draft = policy_draft(&f, 71, trim_selector()).await?;
        apply_policy(&f, &draft).await?;
        let settled = wait_policy(&f).await?;
        settled.validate()?;
        let folder = f.indexes[2].to_string();
        let reply = read_envelope(
            &f,
            open_selection(&[&folder], &[]),
            "search",
            &json!({"query":"t07unsupportedcontrol","kind":"text"}),
        )
        .await?;
        let page = &reply["structuredContent"];
        let results = page["result"]["output"]["results"]
            .as_array()
            .with_context(|| format!("restricted search did not answer: {reply}"))?;
        assert_eq!(results.len(), 1, "{page}");
        assert_eq!(results[0]["path"], "api/t07_permitted.md", "{page}");
        let gaps = page["status"]["coverage_gaps"]
            .as_array()
            .context("missing coverage gaps")?;
        let unsupported: Vec<_> = gaps
            .iter()
            .filter(|gap| gap["reason"] == "unsupported_format")
            .collect();
        let [unsupported] = unsupported.as_slice() else {
            anyhow::bail!(
                "a permanently restricted agent must have one unsupported-format gap: {gaps:?}"
            );
        };
        assert!(unsupported.get("files").is_none(), "{gaps:?}");
        Ok(json!({
            "path":results[0]["path"],
            "total":page["result"]["output"]["total"],
            "coverage":page["status"]["coverage"],
            "gaps":gaps.iter().map(|gap| gap["reason"].clone()).collect::<Vec<_>>(),
        }))
    };
    assert_eq!(run(false).await?, run(true).await?);
    Ok(())
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
#[tokio::test]
async fn an_exclusion_retries_after_a_retained_reader_drains() -> Result<()> {
    let f = Fixture::new(true)?;
    let registration = &f.registrations[2];
    let root = Path::new(&registration.root);
    let folder = f.indexes[2].to_string();
    let blocked = root.join("private/hidden.rs");
    fs::write(
        &blocked,
        "// P9_BLOCKED_SENTINEL\npub fn hiddenneedle() {}\n",
    )?;
    airk_kernel::Kernel::open_service_collection(
        root,
        Some(registration.data_root.clone().into()),
        &registration.collection,
    )?
    .index()?;

    let service = f.start().await?;
    let read =
        json!({"op":"read","input":{"path":"private/hidden.rs","lines":{"start":1,"end":2}}});
    let before = common::native::owner_evidence(&f.control, &folder, read.clone(), None, None)
        .await?
        .map_err(|error| anyhow::anyhow!("unexcluded source unavailable: {error:?}"))?;
    assert!(serde_json::to_string(&before)?.contains("P9_BLOCKED_SENTINEL"));
    let draft = policy_draft(&f, 81, trim_selector()).await?;
    let selected = airk_store::service::collection::Collection::existing(
        Path::new(&registration.data_root),
        &registration.root,
        &registration.collection,
    )?
    .select()?;
    let current = selected
        .store
        .current_scope(&registration.root, &registration.collection)?
        .context("fixture publication")?;
    let retained = selected.store.current_read(&current)?;
    drop(selected);
    apply_policy(&f, &draft).await?;

    use airk_core::service::JobState;
    let deadline = Instant::now() + Duration::from_secs(15);
    let (policy, first_attempt) = loop {
        let registry = ServiceRegistry::open_saved(&f.control)?;
        let policy = registry
            .catalog_policy_status(f.indexes[2])?
            .context("accepted policy receipt")?;
        let job = registry.job(policy.job)?;
        if job.attempts > 0 && job.state != JobState::Running {
            break (policy, job);
        }
        ensure!(
            Instant::now() < deadline,
            "the exclusion was never attempted: {job:?}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    drop(retained);

    assert_eq!(
        first_attempt.state,
        JobState::Pending,
        "transient publication contention ended the exclusion instead of deferring the same job"
    );
    let applied = wait_policy(&f).await?;
    assert_eq!(applied.job, first_attempt.id);
    assert_eq!(applied.operation_id, policy.operation_id);
    assert_eq!(applied.policy, policy.policy);
    assert!(applied.application.is_some());
    assert!(blocked.is_file());
    drop(service);
    Ok(())
}
