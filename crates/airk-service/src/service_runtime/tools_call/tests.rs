// SPDX-License-Identifier: Apache-2.0
use super::*;
use serde_json::json;

#[test]
fn scoped_setup_failure_is_written_to_the_service_log_without_identifiers() -> Result<()> {
    let owner = airk_host::test_support::tempdir()?;
    let root = owner.path().join("private-control");
    airk_host::local_ipc::prepare_root(&root)?;
    let (log, guard) = airk_host::service_logs::Log::start(
        root.clone(),
        airk_core::identity::Incarnation::from_bytes([1; 16]),
    );
    setup_failure_log(log)("scoped_connect_io_not_found_os_2");
    drop(guard);
    let page = airk_host::service_logs::recent(&root, 8)?;
    let [record] = page.records.as_slice() else {
        anyhow::bail!("expected one connection diagnostic")
    };
    assert_eq!(
        record.kind,
        airk_core::service_logs::LogKind::ConnectionFailed
    );
    assert_eq!(
        record.code.as_deref(),
        Some("scoped_connect_io_not_found_os_2")
    );
    assert_eq!((record.project, record.job), (None, None));
    Ok(())
}

fn object(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

#[test]
fn both_wire_modes_map_to_their_mcp_mode() {
    assert_eq!(response_mode(ToolResponseMode::Terse), ResponseMode::Terse);
    assert_eq!(response_mode(ToolResponseMode::Full), ResponseMode::Full);
}

#[test]
fn failure_messages_keep_the_chain_and_the_cli_bound() {
    let error = anyhow::anyhow!("root cause").context("outer");
    assert_eq!(failure_message(&error), "outer: root cause");
    let long = anyhow::anyhow!("é".repeat(MAX_MESSAGE_CHARS + 10));
    assert_eq!(failure_message(&long).chars().count(), MAX_MESSAGE_CHARS);
}

#[tokio::test]
async fn a_selection_that_cannot_resolve_is_a_typed_failure() {
    let missing = airk_host::test_support::tempdir()
        .unwrap()
        .path()
        .join("missing-control");
    let response = response(
        &missing,
        "airk_status".into(),
        Map::new(),
        ToolSelection::Project {
            binding: "ab".repeat(32).parse().unwrap(),
        },
        ToolResponseMode::Full,
        airk_core::usage::ClientFamily::Cli,
        read_context("airk_status", None).unwrap(),
    )
    .await;
    match response {
        ControlResponse::ToolCallFailed { message } => assert!(!message.is_empty()),
        _ => panic!("expected a typed call failure"),
    }
}

#[tokio::test]
async fn without_a_project_only_the_in_process_help_answers() {
    let nowhere = airk_host::test_support::tempdir()
        .unwrap()
        .path()
        .join("no-control");
    let arguments = object(json!({"topic": "workbench"}));
    for tool in ["help", "airk_help"] {
        match response(
            &nowhere,
            tool.into(),
            arguments.clone(),
            ToolSelection::Unselected,
            ToolResponseMode::Terse,
            airk_core::usage::ClientFamily::Cli,
            read_context("airk_status", None).unwrap(),
        )
        .await
        {
            ControlResponse::ToolResult { result } => {
                assert_eq!(result, local_help(arguments.clone()).unwrap())
            }
            _ => panic!("expected the in-process help answer"),
        }
    }
    match response(
        &nowhere,
        "airk_status".into(),
        Map::new(),
        ToolSelection::Unselected,
        ToolResponseMode::Terse,
        airk_core::usage::ClientFamily::Cli,
        read_context("airk_status", None).unwrap(),
    )
    .await
    {
        ControlResponse::ToolCallFailed { message } => {
            assert_eq!(message, "project binding required")
        }
        _ => panic!("expected a typed call failure"),
    }
}

#[test]
fn supplied_short_and_long_parents_are_validated_before_selection() {
    let host_clock = if cfg!(windows) {
        airk_core::read_attempt::ReadClock::WindowsPerformanceCounter
    } else {
        airk_core::read_attempt::ReadClock::UnixMonotonic
    };
    let now = airk_process::monotonic::now_ns().unwrap();
    for seconds in [2u64, 90] {
        let context = read_context(
            "airk_search",
            Some(airk_core::read_attempt::ReadAttemptBudget {
                schema: 1,
                request_id: Incarnation::from_bytes([9; 16]),
                clock: host_clock,
                expires_monotonic_ns: now + seconds * 1_000_000_000,
                remaining_ns: seconds * 1_000_000_000,
                native_retry_expires_monotonic_ns: None,
            }),
        )
        .unwrap();
        let remaining = context
            .deadline()
            .saturating_duration_since(std::time::Instant::now());
        assert!(remaining <= std::time::Duration::from_secs(seconds));
        if seconds == 90 {
            assert!(remaining > std::time::Duration::from_secs(30));
        }
    }
    assert!(
        read_context(
            "airk_search",
            Some(airk_core::read_attempt::ReadAttemptBudget {
                schema: 1,
                request_id: Incarnation::from_bytes([9; 16]),
                clock: host_clock,
                expires_monotonic_ns: now,
                remaining_ns: 2_000_000_000,
                native_retry_expires_monotonic_ns: None
            })
        )
        .is_err()
    );
}

#[test]
fn explicit_subset_controls_use_native_combined_owner_even_for_one_index() {
    for arguments in [
        json!({"project_ids":[]}),
        json!({"exact_path":null}),
        json!({"source_root_id":"invalid"}),
        json!({"mode":"vector"}),
        json!({"mode":"hybrid"}),
        json!({"semantic":false}),
        json!({"index_ids":null}),
        json!({"member_availability":"invalid"}),
        json!({"path":"a","project_ids":["untrusted"],"index_ids":["foreign"]}),
    ] {
        assert!(uses_combined_arguments(
            "airk_search",
            arguments.as_object().unwrap()
        ));
    }
    for arguments in [
        json!({}),
        json!({"query":"q","limit_per_index":2}),
        json!({"path":"a","revision":"original","known_hash":"original"}),
    ] {
        assert!(!uses_combined_arguments(
            "airk_search",
            arguments.as_object().unwrap()
        ));
    }
}

#[test]
fn singleton_watch_discovery_routes_opt_in_and_invalid_requests_to_the_scoped_owner() {
    for (args, combined) in [
        (json!({"view":"indexes"}), false),
        (json!({"view":"indexes","include_watch":false}), false),
        (json!({"view":"indexes","include_watch":true}), true),
        (json!({"view":"indexes","include_watch":null}), true),
        (json!({"view":"indexes","include_watch":"true"}), true),
        (json!({"view":"indexes","include_watch":""}), true),
        (json!({"view":"projects","include_watch":false}), true),
    ] {
        let args = args.as_object().unwrap();
        assert_eq!(uses_combined_arguments("airk_query_scope", args), combined);
        assert!(!uses_combined_arguments("airk_status", args));
    }
}

#[test]
fn ordinary_reads_keep_their_125_second_ceiling() {
    let host_clock = if cfg!(windows) {
        airk_core::read_attempt::ReadClock::WindowsPerformanceCounter
    } else {
        airk_core::read_attempt::ReadClock::UnixMonotonic
    };
    let now = airk_process::monotonic::now_ns().unwrap();
    let parent = |seconds: u64| airk_core::read_attempt::ReadAttemptBudget {
        schema: 1,
        request_id: Incarnation::from_bytes([10; 16]),
        clock: host_clock,
        expires_monotonic_ns: now + seconds * 1_000_000_000,
        remaining_ns: seconds * 1_000_000_000,
        native_retry_expires_monotonic_ns: None,
    };
    let left = |context: ReadAttemptContext| {
        context
            .deadline()
            .saturating_duration_since(std::time::Instant::now())
    };
    let search = read_context("airk_search", Some(parent(120))).unwrap();
    assert!(left(search) > std::time::Duration::from_secs(115));
    assert!(read_context("airk_search", Some(parent(126))).is_err());
    let minted = read_context("airk_search", None).unwrap();
    assert!(left(minted.clone()) <= std::time::Duration::from_secs(125));
    assert_eq!(minted.read_ceiling(), std::time::Duration::from_secs(125));
}

#[test]
fn backing_keeps_busy_replies_and_refuses_unadmitted_indexes() -> anyhow::Result<()> {
    use airk_core::{
        catalog_management::{CatalogDetail, CatalogItem},
        identity::Incarnation,
        index_catalog::{CatalogRevision, IndexDefinition, IndexId, SourceImportState},
        service::ProjectRegistration,
    };

    let namespace = Incarnation::from_bytes([0x11; 16]);
    let other_namespace = Incarnation::from_bytes([0x22; 16]);
    let revision = CatalogRevision::try_from(7)?;
    let other_revision = CatalogRevision::try_from(8)?;
    let id = IndexId::from_identity(Incarnation::from_bytes([0x33; 16]));
    let registration = ProjectRegistration::new(
        "/fixture/source".into(),
        "/fixture/index".into(),
        "selection".into(),
    )?;
    let index = IndexDefinition {
        id,
        name: "Fixture index".into(),
        backing: registration.clone(),
        definition_revision: revision,
        source_revision: revision,
        policy: None,
        tombstone: false,
        source_import: SourceImportState::Complete,
        description: None,
        index_data: None,
    };
    let detail = |namespace, revision, item| ControlResponse::CatalogDetail {
        detail: CatalogDetail {
            namespace,
            revision,
            item,
        },
        capabilities: airk_store::service::registry::catalog::capabilities(),
    };
    let check = |response| checked_selection_backing(response, namespace, revision, id);
    let fail = |response| setup_refusal(check(response).unwrap_err()).into_response();
    for (reply, delay) in [
        (
            ControlResponse::Failure {
                code: "registry_busy".into(),
            },
            100,
        ),
        (
            ControlResponse::Retry(ManagementRetry {
                code: "registry_busy".into(),
                retry_after_ms: std::num::NonZeroU64::new(275).unwrap(),
            }),
            275,
        ),
    ] {
        assert_eq!(
            serde_json::to_value(fail(reply))?,
            serde_json::json!({"status":"retry","code":"registry_busy","retry_after_ms":delay})
        );
    }
    for reply in [
        detail(
            other_namespace,
            revision,
            Some(CatalogItem::Index(index.clone())),
        ),
        detail(
            namespace,
            other_revision,
            Some(CatalogItem::Index(index.clone())),
        ),
        detail(namespace, revision, None),
        detail(
            namespace,
            revision,
            Some(CatalogItem::Index(IndexDefinition {
                id: IndexId::from_identity(Incarnation::from_bytes([0x44; 16])),
                ..index.clone()
            })),
        ),
        detail(
            namespace,
            revision,
            Some(CatalogItem::Index(IndexDefinition {
                tombstone: true,
                ..index.clone()
            })),
        ),
        detail(
            namespace,
            revision,
            Some(CatalogItem::Index(IndexDefinition {
                source_import: SourceImportState::PendingMetadata,
                ..index.clone()
            })),
        ),
        ControlResponse::Failure {
            code: "catalog_clock_pending".into(),
        },
        ControlResponse::Retry(ManagementRetry {
            code: "unrecognized_busy".into(),
            retry_after_ms: std::num::NonZeroU64::new(100).unwrap(),
        }),
    ] {
        assert_eq!(
            serde_json::to_value(fail(reply))?,
            serde_json::json!({"status":"failure","code":"scoped_read_unavailable"})
        );
    }
    assert_eq!(
        check(detail(namespace, revision, Some(CatalogItem::Index(index))))?,
        registration
    );
    Ok(())
}

/// Change-log entry 67: a selection or open backend whose setup failed keeps
/// a typed pre-query transient's own retryable code; everything else is the
/// scope refusal, and untyped text never becomes a code.
#[test]
fn selection_setup_keeps_typed_transients_and_refuses_the_rest() {
    use airk_catalog_control::{
        catalog_admission::CatalogAdmissionPending,
        catalog_coordinator::{CatalogClockPending, CatalogRevisionChanged},
    };
    use airk_supervisor::project_supervisor::ConnectionSetupPending;
    let code = |error: anyhow::Error| match setup_refusal(error.context("selection setup")) {
        SelectionRead::Refused(code) => code,
        SelectionRead::Retry(_) => "retry",
        SelectionRead::Failed(_) => "failed",
    };
    assert_eq!(
        code(anyhow::Error::new(ConnectionSetupPending::Queue)),
        "catalog_connection_busy"
    );
    assert_eq!(
        code(anyhow::Error::new(CatalogRevisionChanged)),
        "catalog_revision_changed"
    );
    assert_eq!(
        code(anyhow::Error::new(CatalogClockPending)),
        "catalog_clock_pending"
    );
    assert_eq!(
        code(anyhow::Error::new(CatalogAdmissionPending)),
        "catalog_connection_busy"
    );
    assert_eq!(
        code(anyhow::Error::new(
            airk_core::scoped_reads::ScopeReadRefused
        )),
        "scoped_read_unavailable"
    );
    assert_eq!(
        code(anyhow::anyhow!("catalog_clock_pending")),
        "scoped_read_unavailable"
    );
}

/// While a folder's exclusions are being applied, its owner is told to try
/// again. An agent's refusal stays the one that says nothing.
#[test]
fn only_an_owner_learns_that_a_folders_policy_is_being_applied() {
    use airk_catalog_control::{
        catalog_admission::CatalogAdmissionPending, catalog_authority::PolicyApplying,
    };
    use airk_core::scoped_reads::ScopeReadRefused;
    let applying = || anyhow::Error::new(ScopeReadRefused).context(PolicyApplying);
    let owner = Some(ReadAudience::Owner);
    assert!(admission_failure(applying(), owner).is::<CatalogAdmissionPending>());
    for audience in [Some(ReadAudience::Agent), None] {
        let refused = admission_failure(applying(), audience);
        assert!(!refused.is::<CatalogAdmissionPending>());
        assert!(refused.is::<ScopeReadRefused>());
        assert_eq!(refused.to_string(), ScopeReadRefused.to_string());
    }
    // Any other refusal is final for the owner too.
    let refused = admission_failure(ScopeReadRefused.into(), owner);
    assert!(!refused.is::<CatalogAdmissionPending>());
}
