// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::catalog_management::{CatalogEntity, CatalogItem};
use airk_core::{identity::Incarnation, index_catalog::QueryProjectId};

fn exact_body_bytes(bytes: usize) -> Value {
    let mut value = json!({"data":""});
    let overhead = serde_json::to_vec(&value).unwrap().len();
    value["data"] = json!("x".repeat(bytes - overhead));
    assert_eq!(serde_json::to_vec(&value).unwrap().len(), bytes);
    value
}

fn with_typed_delivery(mut body: Value) -> Result<Value> {
    let receipt = airk_core::service::CombinedDeliveryReceipt {
        schema: 1,
        service_instance: Incarnation::from_bytes([1; 16]),
        namespace: Incarnation::from_bytes([2; 16]),
        catalog_revision: CatalogRevision::INITIAL,
        scope_identity: Sha256Digest::from_bytes([3; 32]),
        result_digest: framed_digest(
            b"airk/combined-delivery-result/1",
            &[&serde_json::to_vec(&body)?],
        ),
    };
    body["delivery_observation"] =
        json!({"receipt":receipt,"digest_basis":"canonical_body_without_delivery_observation"});
    Ok(body)
}

#[test]
fn public_read_and_plan_budgets_keep_distinct_declared_body_limits() -> Result<()> {
    let ordinary = airk_core::MAX_RESPONSE_BYTES;
    let plan = ReplyBudget::Plan { max_bytes: 262144 };
    let full = native_envelope(exact_body_bytes(131072));
    assert!(check_public_reply(&full).is_err());
    check_public_reply_budget(&full, plan)?;
    let receipt_bytes =
        serde_json::to_vec(&with_typed_delivery(exact_body_bytes(1024))?)?.len() - 1024;
    assert!(receipt_bytes < DELIVERY_OBSERVATION_RESERVE);
    for (budget, maximum) in [(ReplyBudget::Read, ordinary), (plan, 262144)] {
        let before = exact_body_bytes(maximum - receipt_bytes);
        check_public_reply_budget(&native_envelope(before.clone()), budget)?;
        let delivered = with_typed_delivery(before)?;
        assert_eq!(serde_json::to_vec(&delivered)?.len(), maximum);
        check_public_reply_budget(&native_envelope(delivered), budget)?;
        let oversized = with_typed_delivery(exact_body_bytes(maximum - receipt_bytes + 1))?;
        assert_eq!(serde_json::to_vec(&oversized)?.len(), maximum + 1);
        assert!(check_public_reply_budget(&native_envelope(oversized), budget).is_err());
        // A fitting pre-delivery body can still fail the actual final check.
        let full_body = exact_body_bytes(maximum);
        check_public_reply_budget(&native_envelope(full_body.clone()), budget)?;
        assert!(
            check_public_reply_budget(&native_envelope(with_typed_delivery(full_body)?), budget)
                .is_err()
        );
        assert!(
            check_public_reply_budget(&native_envelope(exact_body_bytes(maximum + 1)), budget)
                .is_err()
        );
    }
    for maximum in [0, 1023, 524289, usize::MAX] {
        assert!(
            ReplyBudget::Plan { max_bytes: maximum }
                .body_bytes()
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn escaped_plan_transport_preserves_the_existing_public_envelope_hard_cap() -> Result<()> {
    let budget = ReplyBudget::Plan { max_bytes: 524288 };
    let body = json!({"data":"\0".repeat(85000)});
    assert!(serde_json::to_vec(&body)?.len() <= 524288);
    let reply = native_envelope(body);
    assert!(
        serde_json::to_vec(&reply)?.len()
            > MAX_PUBLIC_TOOL_ENVELOPE_BYTES - PUBLIC_TRANSPORT_RESERVE
    );
    assert!(check_public_reply_budget(&reply, budget).is_err());
    let fitting = native_envelope(json!({"data":"\0".repeat(30000)}));
    check_public_reply_budget(&fitting, budget)?;
    Ok(())
}

fn fixture() -> Backend<SelectionScope> {
    selection_fixture()
}

#[test]
fn omitted_controls_keep_frozen_selection_but_explicit_projects_do_not_inherit_subset() -> Result<()>
{
    let backend = fixture();
    let default = backend.request_selection(&mut Map::new())?;
    assert_eq!(
        default.index_ids,
        Some(backend.selection.window_selection.index_ids.clone())
    );
    let mut explicit = json!({"project_ids":backend.selection.window_selection.project_ids})
        .as_object()
        .unwrap()
        .clone();
    assert!(
        backend
            .request_selection(&mut explicit)?
            .index_ids
            .is_none()
    );
    assert!(explicit.is_empty());
    Ok(())
}

#[test]
fn mixed_null_and_index_only_selectors_are_rejected_before_native_work() {
    let backend = fixture();
    for value in [
        json!({"project":"a".repeat(64)}),
        json!({"project_ids":null}),
        json!({"project_ids":[]}),
        json!({"project_ids":backend.selection.window_selection.project_ids,"index_ids":null}),
        json!({"project_ids":backend.selection.window_selection.project_ids,"index_ids":[]}),
        json!({"index_ids":backend.selection.window_selection.index_ids}),
        json!({"member_availability":"require"}),
    ] {
        assert!(
            backend
                .request_selection(&mut value.as_object().unwrap().clone())
                .is_err(),
            "{value}"
        );
    }
    assert!(backend.children.lock().unwrap().is_empty());
}

#[tokio::test]
async fn internal_projection_callback_is_not_a_public_tool() -> Result<()> {
    let backend = fixture();
    let reply = backend
        .call("__airk_verify_projection".into(), Map::new())
        .await?;
    assert_eq!(
        reply["structuredContent"]["error"]["code"],
        "unknown_combined_tool"
    );
    assert_eq!(
        reply["structuredContent"]["error"]["query_submitted"],
        false
    );
    assert!(backend.children.lock().unwrap().is_empty());
    Ok(())
}

#[tokio::test]
async fn public_discovery_rejects_plural_controls_before_metadata_or_worker_access() -> Result<()> {
    let backend = fixture();
    for args in [
        json!({"view":"projects","project_ids":backend.selection.window_selection.project_ids}),
        json!({"view":"projects","member_availability":"require"}),
        json!({"view":"projects","origin_publication":"invalid"}),
    ] {
        let reply = backend
            .call("airk_query_scope".into(), args.as_object().unwrap().clone())
            .await?;
        assert_eq!(
            reply["structuredContent"]["error"]["code"],
            "invalid_query_scope_arguments"
        );
        assert_eq!(
            reply["structuredContent"]["error"]["query_submitted"],
            false
        );
    }
    assert!(backend.children.lock().unwrap().is_empty());
    Ok(())
}

#[test]
fn vector_interval_retains_cached_native_dates_without_rewriting_them() {
    let body = json!({"observed_unix_ms":100,"cache_age_ms":25,"source_verification":{"observed_from_unix_ms":120,"observed_to_unix_ms":130}});
    let mut from = 125;
    let mut to = 125;
    extend_observation_interval(&body, &mut from, &mut to);
    assert_eq!((from, to), (100, 130));
    assert_eq!(body["observed_unix_ms"], 100);
    assert_eq!(body["cache_age_ms"], 25);
}

#[test]
fn public_transport_duplication_does_not_reduce_the_canonical_body_budget() -> Result<()> {
    let body = json!({"text":"\\\"".repeat(12000)});
    assert!(serde_json::to_vec(&body)?.len() < airk_core::MAX_RESPONSE_BYTES);
    let envelope = native_envelope(body);
    assert!(serde_json::to_vec(&envelope)?.len() > airk_core::MAX_RESPONSE_BYTES);
    check_public_reply(&envelope)?;
    assert!(check_public_reply(&native_envelope(json!({"text":"x".repeat(65536)}))).is_err());
    Ok(())
}

#[tokio::test]
async fn superseded_combined_window_reports_native_scope_refusal_before_read() -> Result<()> {
    use airk_core::scoped_reads::SelectionOwnerKind;

    let custody = airk_host::test_support::tempdir()?;
    let mut backend = selection_fixture();
    backend.control = custody.path().join("control");
    let mut registry = airk_host::catalog_test_fixture::authority_one(
        &backend.control,
        Incarnation::from_bytes([0x0a; 16]),
    )?;
    let original = registry
        .catalog_state()?
        .context("fixture catalog absent")?;
    backend.selection.window_selection.namespace = original.namespace;
    backend.selection.window_selection.expected_catalog_revision = original.revision;
    backend.selection.selection_ref.catalog_revision = original.revision;

    airk_host::catalog_test_fixture::empty_folder(&mut registry, custody.path(), 0x51)?;
    let current = registry
        .catalog_state()?
        .context("advanced catalog absent")?;
    assert_eq!(current.namespace, original.namespace);
    assert_ne!(current.revision, original.revision);
    drop(registry);

    let arguments = json!({
        "project_ids": backend.selection.window_selection.project_ids,
        "index_ids": backend.selection.window_selection.index_ids,
        "member_availability": "report",
    });
    let arguments = arguments.as_object().unwrap();
    for (owner, expected) in [
        (SelectionOwnerKind::Window, "scoped_read_unavailable"),
        (SelectionOwnerKind::Agent, "combined_scope_unavailable"),
    ] {
        backend.selection.selection_ref.owner = owner;
        let reply = backend
            .call("airk_status".into(), arguments.clone())
            .await?;
        let body = canonical_body(&reply);
        assert_eq!(reply["isError"], true);
        assert_eq!(body["error"]["code"], expected);
        assert_eq!(body["error"]["query_submitted"], false);
        assert_eq!(body["error"]["query_replay_safe"], false);
        assert_eq!(body["requested_scope"]["confirmed"], false);
        assert!(body.get("delivery_observation").is_none());
        assert!(backend.children.lock().unwrap().is_empty());
        assert_no_selection_secret(&reply.to_string());
    }
    Ok(())
}

#[tokio::test]
async fn combined_status_observation_has_one_two_second_window_and_unknown_evidence() -> Result<()>
{
    struct SlowStatus {
        selection: airk_mcp::remote::CombinedScope,
        calls: std::sync::atomic::AtomicUsize,
    }
    impl RemoteTools for SlowStatus {
        fn combined_scope(&self) -> Option<airk_mcp::remote::CombinedScope> {
            Some(self.selection.clone())
        }
        fn call(&self, _: String, _: Map<String, Value>) -> RemoteFuture<'_> {
            Box::pin(async move {
                self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                crate::combined_status_timing::mark(
                    "member_grant_started",
                    self.selection
                        .index_ids
                        .as_ref()
                        .and_then(|ids| ids.first().copied()),
                );
                std::future::pending().await
            })
        }
    }
    let owner = Arc::new(SlowStatus {
        selection: fixture().combined_scope().expect("a combined session"),
        calls: std::sync::atomic::AtomicUsize::new(0),
    });
    let logs = airk_host::test_support::tempdir()?;
    let control = logs.path().canonicalize()?.join("control");
    airk_host::service_logs::record_service_error(
        &control,
        "test_setup",
        "diagnostic_ring_seed",
        &anyhow::anyhow!("seed the private timing ring"),
    )?;
    let (log, log_guard) = airk_host::service_logs::Log::start(
        control.clone(),
        airk_core::identity::Incarnation::from_bytes([7; 16]),
    );
    let writer_lock = std::fs::OpenOptions::new().read(true).write(true).open(
        log.log_folder()?
            .join(airk_core::service_logs::RAW_LOG_DIRECTORY)
            .join("writer.lock"),
    )?;
    writer_lock.try_lock()?;
    let backend =
        crate::unified_mcp::with_runtime_readiness(None, control.clone(), owner.clone(), log);
    let context = airk_mcp::read_attempt::ReadAttemptContext::new(
        Instant::now() + Duration::from_secs(5),
        Default::default(),
    );
    let (mut transport, mut client) = tokio::io::duplex(16 * 1024);
    let started = Instant::now();
    let reply = tokio::time::timeout_at(
        tokio::time::Instant::from_std(context.deadline()),
        backend.call_with_read_context("airk_status".into(), Map::new(), 16, context.clone()),
    )
    .await??;
    airk_ipc::endpoint::write_message_limited(
        &mut transport,
        &reply,
        Duration::from_secs(1),
        16 * 1024,
    )
    .await?;
    let elapsed = started.elapsed();
    assert!(
        elapsed <= Duration::from_millis(2_400),
        "timeout reply took {elapsed:?} while the private ring was locked"
    );
    let before_delivery = String::from_utf8(airk_host::service_logs::export_raw(&control)?)?;
    assert!(!before_delivery.contains("combined_status_timing"));

    let completed = Instant::now();
    context.complete_delivery();
    assert!(
        completed.elapsed() <= Duration::from_millis(400),
        "diagnostic enqueue waited on the private ring"
    );
    let result: Value = airk_ipc::endpoint::read_message_limited(
        &mut client,
        Duration::from_millis(400),
        16 * 1024,
    )
    .await?
    .context("missing combined status reply frame")?;
    writer_lock.unlock()?;
    drop(log_guard);
    let body = canonical_body(&result);
    assert_eq!(body["error"]["code"], "combined_status_timeout");
    assert_eq!(body["error"]["query_submitted"], Value::Null);
    assert_eq!(body["health"], "unknown");
    assert_eq!(body["publication"], Value::Null);
    assert_eq!(body["publication_vector"], Value::Null);
    assert_eq!(body["member_observations"]["members"], Value::Null);
    assert_eq!(owner.calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert!(!result.to_string().contains("member_grant_started"));
    let private = String::from_utf8(airk_host::service_logs::export_raw(&control)?)?;
    let trace: Value = serde_json::from_str(
        private
            .lines()
            .find(|line| line.contains("combined_status_timing"))
            .context("status timing record")?,
    )?;
    assert_eq!(trace["operation"], "combined_status_timing");
    assert_eq!(trace["failure"]["code"], "combined_status_timeout");
    let detail = trace["failure"]["detail"]["chain"]
        .as_str()
        .context("status timing detail")?;
    assert!(detail.contains("observation_deadline_us="));
    assert!(detail.contains("frontend_observation_started"));
    assert!(detail.contains("member_grant_started index="));
    assert!(detail.contains("frontend_observation_finished"));
    backend.shutdown().await?;
    Ok(())
}

#[test]
fn verification_timeout_retains_usable_report_evidence_and_require_failure() {
    let original = json!({"hits":[{"citation":{"path":"one.rs"},"text":"preserved"}],"publication":{"token":"original"}});
    let report = canonical_body(&verification_uncertainty(
        &original,
        airk_core::verification::VerificationMode::Report,
    ));
    assert_eq!(report["hits"], original["hits"]);
    assert!(report.get("source_verification").is_none());
    assert!(report.get("error").is_none());
    assert_eq!(
        report["source_verification_observation"]["state"],
        "unavailable"
    );
    let require = verification_uncertainty(
        &original,
        airk_core::verification::VerificationMode::Require,
    );
    assert!(result_failed(&require));
    assert_eq!(canonical_body(&require)["hits"], original["hits"]);
}

#[test]
fn verification_windows_never_replace_zero_or_elapsed_allowances() {
    assert!(verification_window(Instant::now() - Duration::from_millis(1), 2000).is_none());
    assert!(verification_window(Instant::now() + Duration::from_secs(10), 0).is_none());
    let window = verification_window(Instant::now() + Duration::from_secs(10), 3).unwrap();
    assert!(window <= Duration::from_millis(3));
    let original = json!({"hits":[{"citation":{"path":"one.rs"},"text":"retained"}]});
    let report = canonical_body(&verification_not_submitted(
        &original,
        airk_core::verification::VerificationMode::Report,
    ));
    assert_eq!(report["hits"], original["hits"]);
    assert_eq!(
        report["source_verification_observation"]["error"]["query_submitted"],
        false
    );
    assert!(report.get("source_verification").is_none());
    assert!(!result_failed(&report));
    assert!(result_failed(&verification_not_submitted(
        &original,
        airk_core::verification::VerificationMode::Require
    )));
}

type SelectionSnapshot = Snapshot<SelectionReadAuthority, SelectionRequest>;
fn expired_projection_fixture() -> Result<(
    Backend<SelectionScope>,
    QuerySelection,
    SelectionSnapshot,
    Value,
)> {
    use airk_core::{
        combined_reads::GrantedArms,
        identity::RevisionToken,
        index_catalog::{SourceImportState, SourceRootId},
        scoped_reads::{MemberSelection, SourceDescriptor},
        service::ProjectRegistration,
    };
    let backend = fixture();
    let selected = QuerySelection {
        project_ids: backend.selection.window_selection.project_ids.clone(),
        index_ids: None,
        member_availability: MemberAvailability::Report,
    };
    let project_id = selected.project_ids[0];
    let root = std::env::current_dir()?.to_string_lossy().into_owned();
    let memberships = (1..=32)
        .map(|n| GrantedArms {
            project_id,
            index_id: IndexId::from_identity(Incarnation::from_bytes([n; 16])),
            revision: CatalogRevision::INITIAL,
            arms: MemberSelection::whole(
                IndexId::from_identity(Incarnation::from_bytes([n; 16])),
                [SourceRootId::from_identity(Incarnation::from_bytes(
                    [n; 16],
                ))],
            )
            .arms,
            exclude: Vec::new(),
            withheld: Vec::new(),
            source_revision: CatalogRevision::INITIAL,
            policy_epoch: 0,
            policy_digest: None,
        })
        .collect::<Vec<_>>();
    let selection_ref = backend.selection.selection_ref;
    let resolved = selected.resolve_selection(
        &memberships,
        airk_core::scoped_reads::ScopeSelectionObservation {
            owner: selection_ref.owner,
            scope_identity: selection_ref.scope_identity,
            catalog_revision: selection_ref.catalog_revision,
        },
    )?;
    let mut members = Vec::new();
    let mut bodies = Vec::new();
    for member in &resolved.members {
        let backing = ProjectRegistration::new(
            root.clone(),
            root.clone(),
            format!("fixture_{}", members.len()),
        )?;
        let authority = SelectionReadAuthority {
            schema: SelectionReadAuthority::SCHEMA,
            backing: backing.binding,
            index_id: member.index_id,
            project_ids: vec![project_id],
            selection: selection_ref,
            arms: member
                .scope
                .arms
                .iter()
                .map(|arm| (project_id, arm.clone()))
                .collect(),
            exclude: Vec::new(),
            withheld: Vec::new(),
            availability_revision: None,
            scope: Sha256Digest::from_bytes([13; 32]),
            sources: vec![SourceDescriptor {
                source_root_id: member.scope.arms[0].include.at.source_root_id,
                original_root: root.clone(),
            }],
            membership_revisions: vec![(project_id, CatalogRevision::INITIAL)],
            source_revision: CatalogRevision::INITIAL,
            policy_epoch: 0,
            policy_digest: None,
        };
        authority.validate()?;
        members.push(Member {
            index: IndexDefinition {
                id: member.index_id,
                name: "deadline fixture".into(),
                backing,
                definition_revision: CatalogRevision::INITIAL,
                source_revision: CatalogRevision::INITIAL,
                policy: None,
                tombstone: false,
                source_import: SourceImportState::Complete,
                description: None,
                index_data: None,
            },
            authority,
            sources: vec![],
            selection: SelectionRequest {
                selection_ref,
                window_selection: backend.selection.window_selection.clone(),
                index_id: member.index_id,
            },
        });
        let token = RevisionToken {
            incarnation: member.index_id.identity(),
            generation: 1,
            revision: Sha256Digest::from_bytes([8; 32]),
        };
        bodies.push(json!({"index_id":member.index_id,"is_error":false,"result":{"publication":{"token":token},"hits":[{"citation":{"path":"queue.rs","content_hash":"ab".repeat(32)},"text":"retained"}]}}));
    }
    let identity = resolved.identity()?;
    let before = Snapshot {
        namespace: backend.selection.window_selection.namespace,
        revision: CatalogRevision::INITIAL,
        resolved,
        projects: vec![],
        members,
        delivery: DeliveryScope {
            selection: selection_ref,
            namespace: backend.selection.window_selection.namespace,
            identity,
            policies: Arc::from([]),
        },
        cursor_identity: identity,
    };
    let projection =
        json!({"steps":[{"result":{"schema":"airk.combined-read/1","members":bodies}}]});
    Ok((backend, selected, before, projection))
}

#[tokio::test]
async fn exhausted_final_verification_records_all_32_members_without_native_submission()
-> Result<()> {
    for mode in ["report", "require"] {
        let (backend, selected, before, projection) = expired_projection_fixture()?;
        let args=json!({"projection":projection,"remaining_deadline_ms":0,"receipt_bytes_budget":32768,"verification":mode,"project_ids":selected.project_ids}).as_object().unwrap().clone();
        let result = backend
            .verify_final_callback(
                args,
                selected,
                before,
                airk_mcp::read_attempt::ReadAttemptContext::new(
                    std::time::Instant::now() + std::time::Duration::from_secs(30),
                    tokio_util::sync::CancellationToken::new(),
                ),
            )
            .await?;
        assert_eq!(result["partial"], true);
        assert_eq!(result["members"].as_array().unwrap().len(), 32);
        for member in result["members"].as_array().unwrap() {
            assert_eq!(member["outcome"], "unqueried");
            assert_eq!(
                member["result"]["error"]["code"],
                "verification_deadline_exhausted"
            );
            assert_eq!(member["result"]["error"]["query_submitted"], false);
            assert!(member["result"].get("source_verification").is_none());
            assert_eq!(
                member["result"]["steps"][0]["result"]["hits"][0]["text"],
                "retained"
            );
        }
        assert_eq!(
            result.get("error").is_some_and(|error| !error.is_null()),
            mode == "require"
        );
        assert!(
            backend.children.lock().unwrap().is_empty(),
            "no child pool or worker can be admitted after the shared deadline"
        );
    }
    Ok(())
}

/// A two-index window selection (selection authority §3.6) whose nonce and
/// service instance are distinctive, so a leak is visible in any body.
fn selection_fixture() -> Backend<SelectionScope> {
    let selection = json!({
        "namespace": "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a",
        "expected_catalog_revision": 12,
        "index_ids": ["idx_01010101010101010101010101010101",
            "idx_03030303030303030303030303030303"],
        "project_ids": ["prj_02020202020202020202020202020202"],
    });
    let window_selection: WindowScopeSelection = serde_json::from_value(selection).unwrap();
    Backend {
        control: PathBuf::new(),
        selection: SelectionScope {
            log_setup_failure: Arc::new(|_| {}),
            selection_ref: SelectionScopeRef {
                owner: airk_core::scoped_reads::SelectionOwnerKind::Window,
                grant_nonce: Incarnation::from_bytes([0x91; 16]),
                service_instance: Incarnation::from_bytes([0xe1; 16]),
                scope_identity: Sha256Digest::from_bytes([0x5c; 32]),
                catalog_revision: window_selection.expected_catalog_revision,
            },
            window_selection,
            connect: Arc::new(
                |_: SelectionRequest| -> crate::project_client::SelectionGrantFuture {
                    Box::pin(async {
                        Result::<airk_core::service::ConnectionGrant>::Err(anyhow::anyhow!(
                            "unused"
                        ))
                    })
                },
            ),
            issue: Arc::new(
                |_: &SelectionScopeRef,
                 _: Sha256Digest,
                 _: Sha256Digest|
                 -> Result<CombinedDeliveryReceipt> {
                    Err(ScopeReadRefused.into())
                },
            ),
        },
        children: Mutex::new(BTreeMap::new()),
        closed: std::sync::atomic::AtomicBool::new(false),
        client: Mutex::new(airk_core::usage::ClientFamily::Cli),
        service_instance: tokio::sync::OnceCell::new(),
    }
}

fn assert_no_selection_secret(text: &str) {
    for secret in [
        "91".repeat(16),
        "e1".repeat(16),
        "grant_nonce".into(),
        "service_instance".into(),
    ] {
        assert!(!text.contains(&secret), "{secret}: {text}");
    }
}

/// N3 and §3.2 step 5: the combined facade's own refusals under a selection
/// echo the window selection and its scope identity only, through the same
/// dispatch the catalog session uses.
#[tokio::test]
async fn selection_combined_refusals_echo_only_the_selection_and_its_identity() -> Result<()> {
    let backend = selection_fixture();
    let expected_scope = json!({"confirmed": false, "selection": {
        "window_scope_selection": backend.selection.window_selection,
        "scope_identity": "5c".repeat(32)}});
    for (tool, arguments, code) in [
        (
            "airk_search",
            json!({"query": "x", "project": "legacy"}),
            "invalid_combined_selection",
        ),
        (
            "__airk_verify_projection",
            json!({}),
            "unknown_combined_tool",
        ),
        (
            "airk_search",
            json!({"query": "x", "__airk_plan_remaining_ms": 5}),
            "invalid_combined_argument",
        ),
    ] {
        let reply = backend
            .call(tool.into(), arguments.as_object().unwrap().clone())
            .await?;
        assert_no_selection_secret(&reply.to_string());
        let body = canonical_body(&reply);
        assert_eq!(body["error"]["code"], code, "{body}");
        assert_eq!(body["requested_scope"], expected_scope);
        assert_eq!(reply["isError"], true);
    }
    // The facade recognizes the selection as a combined session; its public
    // scope names no nonce.
    let scope = backend.combined_scope().expect("a combined session");
    assert_eq!(
        scope.project_ids,
        backend.selection.window_selection.project_ids
    );
    assert_eq!(
        scope.index_ids.as_ref(),
        Some(&backend.selection.window_selection.index_ids)
    );
    assert_eq!(
        json!({"confirmed": false, "selection": scope.requested}),
        expected_scope
    );
    assert_no_selection_secret(
        &airk_mcp::remote::combined_scope_failure(&scope, "combined_observation_unavailable")
            .to_string(),
    );
    // An unnarrowed call reads the whole selection.
    let defaults = backend.request_selection(&mut Map::new())?;
    assert_eq!(
        defaults.project_ids,
        backend.selection.window_selection.project_ids
    );
    assert_eq!(
        defaults.index_ids,
        Some(backend.selection.window_selection.index_ids.clone())
    );
    // Discovery pages carry no invented grant.
    assert_eq!(
        backend.selection.discovery_grant(),
        ("selected_scope", Value::Null)
    );
    Ok(())
}

fn agent_ref(revision: CatalogRevision) -> SelectionScopeRef {
    SelectionScopeRef {
        owner: airk_core::scoped_reads::SelectionOwnerKind::Agent,
        grant_nonce: Incarnation::from_bytes([0x91; 16]),
        service_instance: Incarnation::from_bytes([0xe1; 16]),
        scope_identity: Sha256Digest::from_bytes([0x6a; 32]),
        catalog_revision: revision,
    }
}

/// A two-index open agent read (U106(d)) with the same distinctive nonce
/// and service instance as the selection fixture.
fn open_fixture() -> Backend<OpenScope> {
    let index_ids = vec![
        IndexId::from_identity(Incarnation::from_bytes([1; 16])),
        IndexId::from_identity(Incarnation::from_bytes([3; 16])),
    ];
    Backend {
        control: PathBuf::new(),
        selection: OpenScope {
            log_setup_failure: Arc::new(|_| {}),
            selection_ref: agent_ref(CatalogRevision::try_from(12_u64).unwrap()),
            namespace: Incarnation::from_bytes([0x0a; 16]),
            scope: airk_core::agent_scope::ResolvedOpenScope {
                direct_index_ids: index_ids.clone(),
                index_ids,
                project_ids: Vec::new(),
            },
            connect_selection: Arc::new(|_| Box::pin(async { Err(ScopeReadRefused.into()) })),
            connect: Arc::new(
                |_: OpenRequest| -> crate::project_client::SelectionGrantFuture {
                    Box::pin(async {
                        Result::<airk_core::service::ConnectionGrant>::Err(anyhow::anyhow!(
                            "unused"
                        ))
                    })
                },
            ),
            issue: Arc::new(
                |_: &SelectionScopeRef,
                 _: Sha256Digest,
                 _: Sha256Digest|
                 -> Result<CombinedDeliveryReceipt> {
                    Err(ScopeReadRefused.into())
                },
            ),
        },
        children: Mutex::new(BTreeMap::new()),
        closed: std::sync::atomic::AtomicBool::new(false),
        client: Mutex::new(airk_core::usage::ClientFamily::Cli),
        service_instance: tokio::sync::OnceCell::new(),
    }
}

/// The open basis reads its named indexes with no Project; a call cannot
/// add Projects or narrow it, and refusals echo only the open scope.
#[tokio::test]
async fn open_combined_session_has_no_project_and_echoes_only_its_scope() -> Result<()> {
    let backend = open_fixture();
    let defaults = backend.request_selection(&mut Map::new())?;
    assert!(defaults.project_ids.is_empty());
    assert_eq!(
        defaults.index_ids,
        Some(backend.selection.scope.index_ids.clone())
    );
    for value in [
        json!({"project_ids":["prj_02020202020202020202020202020202"]}),
        json!({"project_ids":["prj_02020202020202020202020202020202"],
            "index_ids":["idx_01010101010101010101010101010101"]}),
        json!({"index_ids":["idx_01010101010101010101010101010101"]}),
    ] {
        let mut args = value.as_object().unwrap().clone();
        assert!(backend.request_selection(&mut args).is_err(), "{value}");
    }
    let expected = json!({"confirmed": false, "selection": {
        "open_scope": {"namespace": "0a".repeat(16), "catalog_revision": 12,
            "index_ids": backend.selection.scope.index_ids},
        "scope_identity": "6a".repeat(32)}});
    let reply = backend
        .call(
            "airk_search".into(),
            json!({"query": "x", "project": "legacy"})
                .as_object()
                .unwrap()
                .clone(),
        )
        .await?;
    assert_no_selection_secret(&reply.to_string());
    assert_eq!(canonical_body(&reply)["requested_scope"], expected);
    let scope = backend.combined_scope().expect("a combined session");
    assert!(scope.project_ids.is_empty());
    assert_eq!(
        backend.selection.discovery_grant(),
        ("open_scope", Value::Null)
    );
    Ok(())
}

#[test]
fn scoped_watch_reads_the_live_registration_and_refuses_a_changed_catalog() -> Result<()> {
    use airk_core::combined_reads::query_scope::IndexWatchState::*;
    use airk_core::service_watch::{WatchBackend, WatchFailure};
    use airk_store::service::ProjectLease;

    let owner = airk_host::test_support::tempdir()?;
    let base = owner.path().canonicalize()?;
    let control = base.join("control");
    let namespace = Incarnation::from_bytes([44; 16]);
    let project = QueryProjectId::from_identity(Incarnation::from_bytes([60; 16]));
    let mut registry = airk_host::catalog_test_fixture::authority_one(&control, namespace)?;
    let admit = |registry: &mut ServiceRegistry, name: &str, seed: u8| -> Result<_> {
        let root = base.join(name);
        std::fs::create_dir(&root)?;
        let registration = airk_host::service_registration::prepare(
            &root,
            &base.join(format!("{name}-data")),
            name,
        )?;
        airk_host::catalog_test_fixture::reviewed_index(
            registry,
            &registration,
            vec![airk_core::catalog_setup::SetupSource {
                canonical_path: registration.root.clone(),
                aliases: vec![],
                owner: true,
            }],
            seed,
        )?;
        let index = registry
            .catalog_index_for_binding(registration.binding)?
            .context("fixture index")?;
        Ok((registration.binding, index.id))
    };
    let (binding, index) = admit(&mut registry, "contracts", 60)?;
    let revision = registry.catalog_state()?.context("catalog")?.revision;
    let observe = |registry: &ServiceRegistry| {
        registry.catalog_index_watch_states(namespace, revision, project, &[index])
    };

    // Simulate an admitted registration whose observer has not supplied a row.
    let db = rusqlite::Connection::open(control.join("service-1.4.sqlite3"))?;
    assert_eq!(
        db.execute(
            "DELETE FROM service_watch WHERE project=?1",
            [binding.to_string()]
        )?,
        1
    );
    drop(db);
    assert_eq!(observe(&registry)?, [Unavailable]);
    let mut lease = ProjectLease::acquire(&control, binding)?;
    registry.admit_worker(&mut lease)?;
    registry.configure_watch(binding, true)?;
    registry.record_watch_roots(&lease, &[])?;
    assert_eq!(observe(&registry)?, [Watching]);
    // A watcher's start resets the observations without a date: no stop.
    registry.reset_native_watch_observations()?;
    assert_eq!(observe(&registry)?, [Watching]);
    // Native watching stopped until the service restarts.
    registry.record_native_watch_stopped(None, 1)?;
    assert_eq!(observe(&registry)?, [Unavailable]);
    let epoch = registry.watch(binding)?.configuration_epoch;
    registry.record_watch_observation(binding, epoch, 1, WatchBackend::Native, None, 1)?;
    assert_eq!(observe(&registry)?, [Watching]);
    registry.reset_native_watch_observations()?;
    registry.pause(binding, true)?;
    assert_eq!(
        observe(&registry)?,
        [Paused],
        "observed and enabled while paused"
    );
    registry.invalidate_watch_roots(&lease)?;
    let watch = registry.watch(binding)?;
    assert!(watch.observation.enabled && !watch.observation.configuration_observed);
    assert_eq!(
        watch.observation.failure,
        Some(WatchFailure::MetadataUnavailable)
    );
    assert_eq!(
        observe(&registry)?,
        [Unavailable],
        "metadata failure takes precedence over pause"
    );
    registry.pause(binding, false)?;
    registry.record_watch_roots(&lease, &[])?;
    registry.configure_watch(binding, false)?;
    assert_eq!(observe(&registry)?, [NotWatching]);

    let (_, foreign) = admit(&mut registry, "manuscript", 120)?;
    let current = registry
        .catalog_state()?
        .context("changed catalog")?
        .revision;
    assert_ne!(revision, current);
    assert!(observe(&registry).unwrap_err().is::<ScopeReadRefused>());
    assert!(
        registry
            .catalog_index_watch_states(namespace, current, project, &[foreign])
            .unwrap_err()
            .is::<ScopeReadRefused>()
    );
    Ok(())
}

/// Exercise the native page and delivery receipt with a fixed observation time.
/// Record the base once and verify the candidate against the same saved catalog.
#[tokio::test]
#[ignore = "requires the same isolated catalog across the base and candidate builds"]
async fn unflagged_index_page_matches_the_base_bytes() -> Result<()> {
    use std::io::Write;
    let base = PathBuf::from(
        std::env::var_os("AIRK_SCOPE_WIRE_DIR").context("private fixture directory")?,
    )
    .canonicalize()?;
    let record = match std::env::var("AIRK_SCOPE_WIRE_MODE")?.as_str() {
        "record-base" => true,
        "verify-candidate" => false,
        _ => anyhow::bail!("choose record-base or verify-candidate"),
    };
    let control = base.join("control");
    let root = base.join("source");
    let namespace = Incarnation::from_bytes([44; 16]);
    let project = QueryProjectId::from_identity(Incarnation::from_bytes([60; 16]));
    if record {
        std::fs::create_dir(&root)?;
        let mut registry = airk_host::catalog_test_fixture::authority_one(&control, namespace)?;
        let registration =
            airk_host::service_registration::prepare(&root, &base.join("data"), "contracts")?;
        airk_host::catalog_test_fixture::reviewed_index(
            &mut registry,
            &registration,
            vec![airk_core::catalog_setup::SetupSource {
                canonical_path: registration.root.clone(),
                aliases: vec![],
                owner: true,
            }],
            60,
        )?;
    }
    let mut registry = ServiceRegistry::open_saved(&control)?;
    let revision = registry.catalog_state()?.context("catalog")?.revision;
    let detail =
        registry.catalog_detail(&CatalogEntity::Project { id: project }, Some(revision))?;
    let Some(CatalogItem::Project(definition)) = detail.item else {
        anyhow::bail!("fixture Project missing");
    };
    assert_eq!(definition.default_indexes.len(), 1);
    let indexes = definition.default_indexes;
    drop(registry);
    let mut backend = selection_fixture();
    backend.control = control;
    backend.selection.window_selection = WindowScopeSelection {
        namespace,
        expected_catalog_revision: revision,
        project_ids: vec![project],
        index_ids: indexes.clone(),
    };
    backend.selection.selection_ref.catalog_revision = revision;
    backend.selection.issue = Arc::new(move |scope, identity, result_digest| {
        Ok(CombinedDeliveryReceipt {
            schema: 1,
            service_instance: scope.service_instance,
            namespace,
            catalog_revision: scope.catalog_revision,
            scope_identity: identity,
            result_digest,
        })
    });
    let selected = backend.request_selection(&mut Map::new())?;
    let baseline = base.join("unflagged-indexes.native.json");
    for explicit_false in [false, true] {
        if record && explicit_false {
            break;
        }
        let mut args = json!({"view":"indexes","project_id":project,"limit":1});
        if explicit_false {
            args["include_watch"] = json!(false);
        }
        let before = backend
            .selection
            .snapshot(&backend.control, &selected)
            .await?;
        let reply = backend
            .discover(
                args.as_object().unwrap().clone(),
                before,
                Instant::now() + Duration::from_secs(10),
                || 1_800_000_000_000,
            )
            .await?;
        assert_eq!(
            reply["structuredContent"]["items"][0]["index_id"],
            json!(indexes[0])
        );
        assert!(
            reply["structuredContent"]["items"][0]
                .get("watch_state")
                .is_none()
        );
        let bytes = serde_json::to_vec(&reply)?;
        if record {
            std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&baseline)?
                .write_all(&bytes)?;
        } else {
            assert_eq!(std::fs::read(&baseline)?, bytes);
        }
    }
    Ok(())
}

/// Two real catalog indexes: the open snapshot merges both whole, with no
/// Project, under its own identity domain, and a continuation bound to it
/// never resumes under a project selection of the same indexes (or back).
#[test]
fn open_snapshot_merges_whole_indexes_with_its_own_cursor_domain() -> Result<()> {
    let temporary = airk_host::test_support::tempdir()?;
    let base = temporary.path().canonicalize()?;
    let control = base.join("control");
    let namespace = Incarnation::from_bytes([0x44; 16]);
    let mut registrations = Vec::new();
    for name in ["alpha", "beta"] {
        let root = base.join(name);
        std::fs::create_dir_all(root.join("docs"))?;
        registrations.push(airk_host::service_registration::prepare(
            &root,
            &base.join(format!("{name}-data")),
            name,
        )?);
    }
    let mut registry = airk_host::catalog_test_fixture::authority_one(&control, namespace)?;
    for (registration, seed) in registrations.iter().zip([60u8, 120]) {
        airk_host::catalog_test_fixture::reviewed_index(
            &mut registry,
            registration,
            vec![airk_core::catalog_setup::SetupSource {
                canonical_path: registration.root.clone(),
                aliases: Vec::new(),
                owner: true,
            }],
            seed,
        )?;
    }
    let revision = registry.catalog_state()?.context("catalog")?.revision;
    let page = registry.catalog_page(&airk_core::catalog_management::CatalogPageRequest {
        kind: airk_core::catalog_management::CatalogKind::Indexes,
        index_id: None,
        project_id: None,
        after: None,
        expected_catalog_revision: Some(revision),
        limit: 8,
        max_bytes: airk_core::catalog_management::MAX_PAGE_BYTES,
    })?;
    let mut index_ids = page
        .items
        .iter()
        .map(|item| match item {
            CatalogItem::Index(index) => Ok(index.id),
            _ => Err(anyhow::anyhow!("index page")),
        })
        .collect::<Result<Vec<_>>>()?;
    index_ids.sort();
    assert_eq!(index_ids.len(), 2);
    drop(registry);
    let scope = airk_core::agent_scope::ResolvedOpenScope {
        direct_index_ids: index_ids.clone(),
        index_ids: index_ids.clone(),
        project_ids: Vec::new(),
    };
    let selected = QuerySelection {
        project_ids: Vec::new(),
        index_ids: Some(index_ids.clone()),
        member_availability: MemberAvailability::Report,
    };
    let read_open = |at: CatalogRevision| {
        read_open_snapshot(
            &control,
            &agent_ref(at),
            namespace,
            &scope,
            &selected,
            false,
        )
    };
    // An agent reads nothing of a folder until its owner lets agents in.
    assert!(
        read_open(revision)
            .err()
            .context("an agent read folders that no owner made available")?
            .is::<ScopeReadRefused>()
    );
    let catalog = rusqlite::Connection::open(control.join("service-1.4.sqlite3"))?;
    for index in &index_ids {
        airk_store::service::registry::catalog::save_agent_access(&catalog, *index)?;
    }
    drop(catalog);
    let open = read_open(revision)?;
    assert!(open.projects.is_empty() && open.resolved.project_ids.is_empty());
    assert_eq!(
        open.members
            .iter()
            .map(|member| member.index.id)
            .collect::<Vec<_>>(),
        index_ids
    );
    for member in &open.members {
        assert_eq!(member.sources.len(), 1);
        let OpenMemberAuthority::Direct(authority) = &member.authority else {
            panic!("expected a whole-index selection");
        };
        assert_eq!(authority.sources.len(), 1);
        let resolved = open.resolved.member(member.index.id).unwrap();
        assert!(resolved.memberships.is_empty());
        assert_eq!(resolved.scope.arms.len(), 1);
        assert!(resolved.scope.arms[0].include.at.path.is_empty());
    }
    // Stable for the same scope; refused at any other revision.
    assert_eq!(
        read_open(revision)?.delivery.identity,
        open.delivery.identity
    );
    assert!(read_open(revision.next()?).is_err());
    // A window selection of the fixture Projects reads the same two indexes.
    let projects = [60u8, 120]
        .map(|seed| QueryProjectId::from_identity(Incarnation::from_bytes([seed; 16])))
        .to_vec();
    let window_ref = SelectionScopeRef {
        owner: airk_core::scoped_reads::SelectionOwnerKind::Window,
        ..agent_ref(revision)
    };
    let window = WindowScopeSelection {
        namespace,
        expected_catalog_revision: revision,
        index_ids: index_ids.clone(),
        project_ids: projects.clone(),
    };
    let project_selection = QuerySelection {
        project_ids: projects,
        index_ids: None,
        member_availability: MemberAvailability::Report,
    };
    let mut observations = Vec::new();
    let windowed = snapshot::read_selection_snapshot_with(
        &control,
        &window_ref,
        &window,
        &project_selection,
        false,
        |plan, request| {
            observations.push(request.index_id);
            plan.observe_window_member(request)
        },
    )?;
    assert_eq!(
        observations, window.index_ids,
        "each original index is observed once"
    );
    assert_eq!(
        windowed
            .members
            .iter()
            .map(|member| member.index.id)
            .collect::<Vec<_>>(),
        index_ids
    );
    assert_ne!(windowed.delivery.identity, open.delivery.identity);
    let alpha = windowed
        .members
        .iter()
        .find(|m| m.index.name == "alpha")
        .context("fixture alpha")?
        .index
        .id;
    let alpha_project = QueryProjectId::from_identity(Incarnation::from_bytes([60; 16]));
    let narrowed = QuerySelection {
        index_ids: Some(vec![alpha]),
        ..project_selection.clone()
    };
    let selected = read_selection_snapshot(&control, &window_ref, &window, &narrowed, false)?;
    assert_eq!(selected.members.len(), 1);
    assert_eq!(selected.members[0].authority.project_ids, [alpha_project]);
    assert_eq!(selected.resolved.project_ids, project_selection.project_ids);
    let incomplete = WindowScopeSelection {
        project_ids: vec![alpha_project],
        ..window.clone()
    };
    let alpha_only = QuerySelection {
        project_ids: vec![alpha_project],
        ..narrowed.clone()
    };
    assert!(
        read_selection_snapshot(&control, &window_ref, &incomplete, &alpha_only, false)
            .err()
            .context("ungranted original beta must refuse even when only alpha is requested")?
            .is::<ScopeReadRefused>()
    );

    let admin = |nonce, query: &QuerySelection| {
        let reference = SelectionScopeRef {
            owner: airk_core::scoped_reads::SelectionOwnerKind::Admin,
            grant_nonce: Incarnation::from_bytes([nonce; 16]),
            ..window_ref
        };
        read_selection_snapshot(&control, &reference, &window, query, false)
    };
    let one = admin(91, &narrowed)?;
    let two = admin(92, &narrowed)?;
    assert_ne!(one.delivery.identity, two.delivery.identity);
    assert_ne!(
        one.members[0].authority.fingerprint()?,
        two.members[0].authority.fingerprint()?
    );
    // Each Admin grant binds its own pages (the shared Admin cursor domain
    // `airk/scoped-cursor/admin-selection/1` is removed).
    assert_eq!(one.cursor_identity, one.delivery.identity);
    assert_ne!(one.cursor_identity, two.cursor_identity);
    assert_ne!(
        one.cursor_identity,
        admin(93, &project_selection)?.cursor_identity
    );
    // Continuations are bound to the snapshot identity.
    let args = json!({"limit":4}).as_object().unwrap().clone();
    let token = |identity: Sha256Digest| -> Result<String> {
        cursor::Continuation::new(
            "airk_search",
            &args,
            identity,
            airk_core::combined_reads::PublicationVector {
                authority: identity,
                observed_from_unix_ms: 10,
                observed_to_unix_ms: 20,
                members: index_ids
                    .iter()
                    .zip(1u64..)
                    .map(
                        |(index_id, generation)| airk_core::combined_reads::MemberPublication {
                            index_id: *index_id,
                            state: airk_core::combined_reads::PublicationObservation::Published,
                            publication: Some(airk_core::evidence::RevisionEnvelope::new(
                                "fixture".into(),
                                airk_core::identity::RevisionToken {
                                    incarnation: Incarnation::from_bytes([1; 16]),
                                    generation,
                                    revision: Sha256Digest::from_bytes([generation as u8; 32]),
                                },
                            )),
                        },
                    )
                    .collect(),
            },
            index_ids
                .iter()
                .map(|id| (*id, Some("native".to_owned())))
                .collect(),
        )?
        .encode()
    };
    let open_token = token(open.delivery.identity)?;
    cursor::Continuation::decode(
        &open_token,
        "airk_search",
        &args,
        open.delivery.identity,
        &index_ids,
    )?;
    assert!(
        cursor::Continuation::decode(
            &open_token,
            "airk_search",
            &args,
            windowed.delivery.identity,
            &index_ids
        )
        .is_err()
    );
    let window_token = token(windowed.delivery.identity)?;
    assert!(
        cursor::Continuation::decode(
            &window_token,
            "airk_search",
            &args,
            open.delivery.identity,
            &index_ids
        )
        .is_err()
    );
    // An Admin page continues under its own grant and is refused under
    // another one, which the adapter reports as `combined_cursor_expired`.
    let admin_token = token(one.cursor_identity)?;
    cursor::Continuation::decode(
        &admin_token,
        "airk_search",
        &args,
        one.cursor_identity,
        &index_ids,
    )?;
    assert!(
        cursor::Continuation::decode(
            &admin_token,
            "airk_search",
            &args,
            two.cursor_identity,
            &index_ids
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn missing_member_projection_preserves_the_body_and_discloses_no_replay() {
    let search =
        native_envelope(json!({"hits":[{"path":"public/a.rs"}],"publication":{"token":"t"}}));
    let result = source_projection_failure(&search, None);
    assert!(result_failed(&result));
    let body = canonical_body(&result);
    assert_eq!(body["publication"], json!({"token":"t"}));
    assert_eq!(body["hits"], json!([{"path":"public/a.rs"}]));
    assert_eq!(body["error"]["code"], "source_projection_expired");
    assert_eq!(body["error"]["query_replay_safe"], false);
    assert_eq!(
        body["source_projection_observation"]["error"]["code"],
        "source_projection_observation_unavailable"
    );
}

/// Change-log entry 68 part 5: a delivered body crosses the service pipe as
/// JSON text and is parsed again by every client that checks its delivery
/// receipt. Reciprocal-rank scores such as 1/65 must parse back to the same
/// `f64`, or the re-serialised body (and so its digest) moves by one ULP.
/// This needs the workspace `serde_json` `float_roundtrip` feature.
#[test]
fn delivery_digest_survives_the_text_round_trip_of_rank_scores() -> Result<()> {
    let scores: Vec<f64> = (60..=70).map(|rank| 1.0 / f64::from(rank)).collect();
    let body = with_typed_delivery(
        json!({"hits":scores.iter().map(|score| json!({"score":score})).collect::<Vec<_>>()}),
    )?;
    let text = serde_json::to_string(&body)?;
    let parsed: Value = serde_json::from_str(&text)?;
    for (index, score) in scores.iter().enumerate() {
        assert_eq!(
            parsed["hits"][index]["score"].as_f64().map(f64::to_bits),
            Some(score.to_bits()),
            "1/{} changed across the text round trip",
            index + 60
        );
    }
    assert_eq!(serde_json::to_string(&parsed)?, text);
    let receipt: airk_core::service::CombinedDeliveryReceipt =
        serde_json::from_value(parsed["delivery_observation"]["receipt"].clone())?;
    let mut canonical = parsed.clone();
    canonical
        .as_object_mut()
        .context("object body")?
        .remove("delivery_observation");
    assert_eq!(
        receipt.result_digest,
        framed_digest(
            b"airk/combined-delivery-result/1",
            &[&serde_json::to_vec(&canonical)?]
        )
    );
    Ok(())
}

#[cfg(all(debug_assertions, feature = "test-support"))]
#[test]
fn agent_code_clock_requires_i4_admission() -> Result<()> {
    use airk_kernel::agent_code_fixture_clock::{ENV, frozen_now};

    if std::env::var(ENV).as_deref() == Ok("1") {
        assert!(
            frozen_now().is_none(),
            "the opt-in must not admit the fixture"
        );
        return Ok(());
    }

    // Give only the child process the opt-in so parallel tests keep their environment.
    let output = std::process::Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "combined_frontend::tests::agent_code_clock_requires_i4_admission",
        ])
        .env(ENV, "1")
        .output()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    ensure!(
        output.status.success() && stdout.contains("1 passed; 0 failed"),
        "fixture-clock child did not pass its single test: {stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

fn set_memberships(
    project_id: QueryProjectId,
    count: u8,
) -> Vec<airk_core::combined_reads::GrantedArms> {
    use airk_core::{
        combined_reads::GrantedArms, index_catalog::SourceRootId, scoped_reads::MemberSelection,
    };

    (1..=count)
        .map(|n| GrantedArms {
            project_id,
            index_id: IndexId::from_identity(Incarnation::from_bytes([n; 16])),
            revision: CatalogRevision::INITIAL,
            arms: MemberSelection::whole(
                IndexId::from_identity(Incarnation::from_bytes([n; 16])),
                [SourceRootId::from_identity(Incarnation::from_bytes(
                    [n; 16],
                ))],
            )
            .arms,
            exclude: Vec::new(),
            withheld: Vec::new(),
            source_revision: CatalogRevision::INITIAL,
            policy_epoch: 0,
            policy_digest: None,
        })
        .collect()
}

fn open_agent_request(
    member_count: u8,
    limit: usize,
) -> Result<airk_kernel::combined_reads::CompositionRequest> {
    use airk_core::scoped_reads::{ScopeSelectionObservation, SelectionOwnerKind};

    let project_id = QueryProjectId::from_identity(Incarnation::from_bytes([99; 16]));
    let basis = set_memberships(project_id, member_count);
    let observation = ScopeSelectionObservation {
        owner: SelectionOwnerKind::Agent,
        scope_identity: Sha256Digest::from_bytes([42; 32]),
        catalog_revision: CatalogRevision::INITIAL,
    };
    let selection = QuerySelection {
        project_ids: vec![project_id],
        index_ids: None,
        member_availability: MemberAvailability::Report,
    }
    .resolve_selection(&basis, observation)?;
    Ok(airk_kernel::combined_reads::CompositionRequest {
        selection,
        authority: observation.scope_identity,
        observed_from_unix_ms: 1,
        observed_to_unix_ms: 2,
        index_names: Default::default(),
        budgets: SharedBudgets {
            limit,
            max_bytes: 16384,
            deadline_ms: 5000,
            limit_per_index: None,
            verification_max_sources: 8,
            verification_max_bytes: 16777216,
            verification_deadline_ms: 2000,
        },
    })
}

/// Poll the real receiver while its resource is still unavailable. If its timer
/// fires before readiness, retain that result even after the gate opens.
async fn release_at<T>(
    read: impl std::future::Future<Output = T>,
    elapsed: Duration,
    release: impl FnOnce(),
) -> T {
    tokio::pin!(read);
    tokio::select! {
        biased;
        _ = &mut read => panic!("member completed before observing its readiness gate"),
        _ = std::future::ready(()) => {}
    }
    tokio::time::advance(elapsed).await;
    let before_ready = tokio::select! {
        biased;
        value = &mut read => Some(value),
        _ = std::future::ready(()) => None,
    };
    release();
    match before_ready {
        Some(value) => value,
        None => read.await,
    }
}

#[tokio::test]
async fn old_index_refusal_survives_mcp_and_combined_member_delivery() -> Result<()> {
    use airk_core::combined_reads::agent_evidence::AgentCodeOperation;
    use airk_core::readiness::IncompatibleIndex;
    use airk_kernel::combined_reads::{AgentMemberInput, compose_agent};
    let request = open_agent_request(2, 8)?;
    let allocations = request.budgets.allocate(&request.selection)?;
    let refusal = IncompatibleIndex;
    let expected = json!({"error": {
        "schema": "airk.index.refusal/2", "code": "index_old_format",
        "message": "The saved index requires a fresh rebuild.", "retryable": false
    }});
    let wire = serde_json::to_value(airk_mcp::response::error_result(&refusal.into()))?;
    assert_eq!(wire["isError"], true);
    assert_eq!(wire["structuredContent"], expected);
    assert_eq!(
        serde_json::from_str::<Value>(wire["content"][0]["text"].as_str().unwrap())?,
        expected
    );
    assert_eq!(canonical_body(&wire), expected);
    let read = agent::receive_member(
        tokio::time::Instant::now() + Duration::from_secs(5),
        true,
        async { Ok(wire) },
    )
    .await?;
    assert_eq!(read.result, expected);
    let input = AgentMemberInput {
        index_id: allocations[0].index_id,
        read,
        elapsed_ms: None,
    };
    let reply = serde_json::to_value(compose_agent(
        &request,
        AgentCodeOperation::RelatedCode,
        vec![input],
    )?)?;
    assert_eq!(
        reply["members"][0]["index_id"],
        json!(allocations[0].index_id)
    );
    assert_eq!(reply["members"][0]["outcome"], "failed");
    assert_eq!(reply["members"][0]["result"], expected);
    assert_eq!(
        reply["members"][1]["index_id"],
        json!(allocations[1].index_id)
    );
    assert_eq!(reply["members"][1]["outcome"], "unqueried");
    assert_eq!(reply["partial"], true);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn two_open_agent_members_preserve_rank_or_disclose_both_deadlines() -> Result<()> {
    use airk_core::combined_reads::agent_evidence::AgentCodeOperation;
    use airk_core::{evidence::RevisionEnvelope, identity::RevisionToken};
    use airk_kernel::combined_reads::{AgentMemberInput, compose_agent};
    use tokio::time::Instant;

    let request = open_agent_request(2, 8)?;
    let allocations = request.budgets.allocate(&request.selection)?;
    let root = std::env::current_dir()?;
    // Index A has one definition and index B has no match. In each case
    // reading after publication readiness is immediate. The third case
    // spends 3 s waiting for readiness and no time executing the query.
    for ready_ms in [0, 5001, 3000] {
        let held = ready_ms > 5000;
        let started = Instant::now();
        let parent = started + Duration::from_secs(5);
        let read = |position: usize, ready: tokio::sync::oneshot::Receiver<()>| {
            let member = &request.selection.members[position];
            let (run, due) = agent::member_deadline(started, parent, allocations[position]);
            assert!(run);
            let token = RevisionToken {
                incarnation: member.index_id.identity(),
                generation: 1,
                revision: Sha256Digest::from_bytes([7; 32]),
            };
            let range = json!({"start":1,"end":1});
            let (outcome, hits, indexed) = if position == 0 {
                (
                    "found",
                    vec![json!({"path":"probe.rs","range":range,"role":"definition",
                        "file_role":"source","why":"The definition.","basis":"fact","live":"current"})],
                    vec![range],
                )
            } else {
                ("nothing_found", vec![], vec![])
            };
            let reply = json!({
                "result":{"schema":"airk.agent.related/1","purpose":"change",
                    "revision":token.to_string(),"outcome":outcome,"locations":hits,
                    "more":0,"order":"rule","dropped":0},
                "projection":{"publication":RevisionEnvelope::new("probe".into(),token),
                    "scope_fingerprint":request.authority,
                    "sources":[{"source_root_id":member.scope.arms[0].include.at.source_root_id,
                        "original_root":root,"primary":true,"aliases":[]}]},
                "indexed_ranges":indexed,"source_check_limited":false
            });
            agent::receive_member(due, run, async move {
                ready.await?;
                Ok(reply)
            })
        };
        let (open_a, ready_a) = tokio::sync::oneshot::channel();
        let (open_b, ready_b) = tokio::sync::oneshot::channel();
        let reads = async { tokio::try_join!(read(0, ready_a), read(1, ready_b)) };
        let (a, b) = release_at(reads, Duration::from_millis(ready_ms), || {
            let _ = open_a.send(());
            let _ = open_b.send(());
        })
        .await?;
        let inputs = [a, b]
            .into_iter()
            .zip(&allocations)
            .map(|(read, allocation)| AgentMemberInput {
                index_id: allocation.index_id,
                read,
                elapsed_ms: None,
            })
            .collect();
        let body = serde_json::to_value(compose_agent(
            &request,
            AgentCodeOperation::RelatedCode,
            inputs,
        )?)?;
        assert_eq!(
            body["partial"], held,
            "set publications ready at {ready_ms} ms of 5000 ms: coverage {}, continuation {}",
            body["agent_evidence"]["members"], body["agent_evidence"]["continuation"]
        );
        assert_eq!(body["members"].as_array().unwrap().len(), 2);
        for (i, allocation) in allocations.iter().enumerate() {
            assert_eq!(body["members"][i]["index_id"], json!(allocation.index_id));
            assert_eq!(
                body["members"][i]["outcome"],
                if held { "failed" } else { "complete" }
            );
            let evidence = &body["agent_evidence"]["members"][i];
            assert_eq!(
                evidence["coverage"],
                if held { "unavailable" } else { "complete" }
            );
            assert_eq!(
                evidence["reasons"],
                if held { json!(["deadline"]) } else { json!([]) }
            );
            assert_eq!(
                body["publication_vector"]["members"][i]["state"],
                if held { "unobserved" } else { "published" }
            );
        }
        let ranking = body["ranking"].as_array().unwrap();
        if held {
            assert!(ranking.is_empty());
            assert_eq!(
                body["agent_evidence"]["continuation"],
                json!({"state":"unavailable","reason":"incomplete_member_coverage"})
            );
        } else {
            assert_eq!(ranking.len(), 1);
            assert_eq!(
                ranking[0]["origin"]["index_id"],
                json!(allocations[0].index_id)
            );
            assert_eq!(
                ranking[0]["origin"]["project_ids"],
                json!(request.selection.project_ids)
            );
            assert_eq!(
                body["agent_evidence"]["continuation"],
                json!({"state":"complete"})
            );
        }
    }
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn one_runnable_member_among_32_exposes_unused_request_time() -> Result<()> {
    use tokio::time::Instant;

    let (_, _, snapshot, _) = expired_projection_fixture()?;
    let budgets = SharedBudgets {
        limit: 1,
        max_bytes: 16384,
        deadline_ms: 5000,
        limit_per_index: None,
        verification_max_sources: 8,
        verification_max_bytes: 16777216,
        verification_deadline_ms: 2000,
    };
    let allocations = budgets.allocate(&snapshot.resolved)?;
    assert_eq!(allocations.len(), 32);
    assert_eq!(allocations[0].limit, 1);
    assert!(
        allocations[1..]
            .iter()
            .all(|a| !a.admits_read() && a.limit == 0)
    );
    let started = Instant::now();
    let parent = started + Duration::from_secs(5);
    let (run, due) = agent::member_deadline(started, parent, allocations[0]);
    assert!(run);
    assert_eq!(due, parent);
    let short_parent = started + Duration::from_millis(75);
    assert_eq!(
        agent::member_deadline(started, short_parent, allocations[0]),
        (true, short_parent)
    );
    let (release, wait) = tokio::sync::oneshot::channel::<Value>();
    let read = agent::receive_member(due, run, async { Ok(wait.await?) });
    let delivered = json!({"observed":"only runnable index","index_id":allocations[0].index_id});
    let result = release_at(read, Duration::from_millis(200), || {
        let _ = release.send(json!({"result":delivered, "projection":null,
            "indexed_ranges":[], "source_check_limited":false}));
    })
    .await?;
    assert_eq!(
        result.result, delivered,
        "one of 32 runnable, ready at 200 ms of 5000 ms, admitted for {} ms",
        allocations[0].deadline_ms
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn held_agent_member_crosses_the_parent_deadline_without_observing_publication() -> Result<()>
{
    use airk_core::combined_reads::agent_evidence::AgentCodeOperation;
    use airk_kernel::combined_reads::{AgentMemberInput, CompositionRequest, compose_agent};
    use tokio::time::{Instant as TimerInstant, advance};

    let (_, _, snapshot, _) = expired_projection_fixture()?;
    let request = CompositionRequest {
        authority: snapshot.delivery.identity,
        selection: snapshot.resolved,
        observed_from_unix_ms: 1,
        observed_to_unix_ms: 2,
        index_names: Default::default(),
        budgets: SharedBudgets {
            limit: 32,
            max_bytes: 65536,
            deadline_ms: 3200,
            limit_per_index: None,
            verification_max_sources: 0,
            verification_max_bytes: 0,
            verification_deadline_ms: 0,
        },
    };
    let allocation = request.budgets.allocate(&request.selection)?[0];
    assert_eq!(allocation.deadline_ms, 100);
    let started = TimerInstant::now();
    let parent = started + Duration::from_millis(3200);
    let (ran, due) = agent::member_deadline(started, parent, allocation);
    assert!(ran);
    assert_eq!(due, parent);

    let held = agent::receive_member(due, ran, std::future::pending());
    tokio::pin!(held);
    let poll_pending = |_: &airk_core::combined_reads::agent_evidence::AgentCodeMemberRead| {
        panic!("member resolved before the request deadline")
    };
    tokio::select! {
        biased;
        result = &mut held => poll_pending(&result?),
        () = std::future::ready(()) => (),
    }
    advance(Duration::from_millis(3199)).await;
    tokio::select! {
        biased;
        result = &mut held => poll_pending(&result?),
        () = std::future::ready(()) => (),
    }
    advance(Duration::from_millis(1)).await;
    let read = held.await?;
    assert_eq!(read.result["error"]["code"], "member_deadline_exhausted");

    let body = serde_json::to_value(compose_agent(
        &request,
        AgentCodeOperation::RelatedCode,
        vec![AgentMemberInput {
            index_id: allocation.index_id,
            read,
            elapsed_ms: Some(3200),
        }],
    )?)?;
    assert_eq!(body["members"][0]["outcome"], "failed");
    assert_eq!(
        body["agent_evidence"]["members"][0]["reasons"],
        json!(["deadline"])
    );
    assert_eq!(
        body["publication_vector"]["members"][0]["state"],
        "unobserved"
    );
    assert!(body["ranking"].as_array().is_some_and(Vec::is_empty));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn held_member_deadline_keeps_the_publication_unverified_until_observed() -> Result<()> {
    use airk_core::{
        evidence::RevisionEnvelope,
        identity::RevisionToken,
        workbench_admission::{
            PUBLICATION_UNVERIFIED, WorkbenchPublicationBinding, WorkbenchSnapshotWarning,
        },
        workbench_records::SnapshotStatus,
    };
    use airk_kernel::combined_reads::{CompositionRequest, MemberInput, compose};
    let (_, _, snapshot, _) = expired_projection_fixture()?;
    let request = CompositionRequest {
        authority: snapshot.delivery.identity,
        selection: snapshot.resolved,
        observed_from_unix_ms: 1,
        observed_to_unix_ms: 2,
        index_names: Default::default(),
        budgets: SharedBudgets {
            limit: 32,
            max_bytes: 65536,
            deadline_ms: 2000,
            limit_per_index: None,
            verification_max_sources: 0,
            verification_max_bytes: 0,
            verification_deadline_ms: 0,
        },
    };
    let inputs: Vec<_> = request
        .selection
        .members
        .iter()
        .map(|member| {
            let revision = RevisionEnvelope::new(
                "fixture".into(),
                RevisionToken {
                    incarnation: member.index_id.identity(),
                    generation: 3,
                    revision: Sha256Digest::from_bytes([7; 32]),
                },
            );
            MemberInput {
                index_id: member.index_id,
                is_error: false,
                exhausted: false,
                sources: vec![],
                elapsed_ms: None,
                result: json!({"publication":revision,"hits":[]}),
            }
        })
        .collect();
    let first = serde_json::to_value(compose(&request, inputs.clone())?)?;
    let read =
        |body: Value| WorkbenchPublicationBinding::from_snapshot_read(&native_envelope(body));
    let preview = read(first.clone()).expect("Complete native observations");
    let allocation = request.budgets.allocate(&request.selection)?[0];
    let wait = Duration::from_millis(allocation.deadline_ms);
    let held = std::future::pending::<Result<Value>>();
    let delayed = observe_member(wait, held, &json!({})).await;
    assert_eq!(
        delayed["structuredContent"]["error"]["code"],
        "member_deadline_exhausted"
    );
    let mut transient = inputs.clone();
    transient[0].is_error = true;
    transient[0].result = delayed;
    let during = serde_json::to_value(compose(&request, transient)?)?;
    assert_eq!(
        during["publication_vector"]["members"][0]["state"],
        "unobserved"
    );
    assert_eq!(
        preview.snapshot_warnings(&read(during).unwrap()).unwrap(),
        [WorkbenchSnapshotWarning {
            index_id: inputs[0].index_id,
            status: SnapshotStatus::CouldNotVerify
        }]
    );
    let mut required = request.clone();
    required.selection.member_availability = airk_core::combined_reads::MemberAvailability::Require;
    let required_preview =
        read(serde_json::to_value(compose(&required, inputs.clone())?)?).unwrap();
    let index = inputs[0].index_id;
    let mut unavailable = inputs.clone();
    unavailable[0].result = json!({"error":{"code":"read_failed","message":"workspace is not indexed; run airk index refresh first"}});
    let absent = serde_json::to_value(compose(&required, unavailable.clone())?)?;
    assert_eq!(absent["error"]["failed_members"], json!([index]));
    assert_eq!(
        absent["publication_vector"]["members"][0]["state"],
        "unpublished"
    );
    assert_eq!(
        required_preview
            .snapshot_warnings(&read(absent.clone()).unwrap())
            .unwrap(),
        [WorkbenchSnapshotWarning {
            index_id: index,
            status: SnapshotStatus::Changed
        }]
    );
    let mut inconsistent = absent;
    inconsistent["error"]["failed_members"] = json!([]);
    assert_eq!(read(inconsistent), Err(PUBLICATION_UNVERIFIED));
    unavailable[0].result = json!({"error":{"code":"member_deadline_exhausted"}});
    assert_eq!(
        required_preview
            .snapshot_warnings(
                &read(serde_json::to_value(compose(&required, unavailable)?)?).unwrap()
            )
            .unwrap(),
        [WorkbenchSnapshotWarning {
            index_id: index,
            status: SnapshotStatus::CouldNotVerify
        }]
    );
    let mut missing = inputs.clone();
    missing[0].result = json!({"publication":null,"hits":[]});
    let actual = read(serde_json::to_value(compose(&request, missing)?)?).unwrap();
    assert_eq!(
        preview.snapshot_warnings(&actual).unwrap(),
        [WorkbenchSnapshotWarning {
            index_id: index,
            status: SnapshotStatus::Changed
        }]
    );
    let after = serde_json::to_value(compose(&request, inputs)?)?;
    assert_eq!(
        first["publication_vector"]["members"],
        after["publication_vector"]["members"]
    );
    assert!(
        preview
            .snapshot_warnings(&read(after).unwrap())
            .unwrap()
            .is_empty()
    );
    Ok(())
}
