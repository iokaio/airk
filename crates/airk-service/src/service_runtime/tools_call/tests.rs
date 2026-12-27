// SPDX-License-Identifier: Apache-2.0
use super::*;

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

#[test]
fn failure_messages_keep_the_chain_and_the_cli_bound() {
    let error = anyhow::anyhow!("root cause").context("outer");
    assert_eq!(failure_message(&error), "outer: root cause");
    let long = anyhow::anyhow!("é".repeat(MAX_MESSAGE_CHARS + 10));
    assert_eq!(failure_message(&long).chars().count(), MAX_MESSAGE_CHARS);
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
            airk_core::read_attempt::INDEX_STATUS_OPERATION,
            airk_core::read_attempt::ReadAttemptBudget {
                schema: 1,
                request_id: Incarnation::from_bytes([9; 16]),
                clock: host_clock,
                expires_monotonic_ns: now + seconds * 1_000_000_000,
                remaining_ns: seconds * 1_000_000_000,
                native_retry_expires_monotonic_ns: None,
            },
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
            airk_core::read_attempt::INDEX_STATUS_OPERATION,
            airk_core::read_attempt::ReadAttemptBudget {
                schema: 1,
                request_id: Incarnation::from_bytes([9; 16]),
                clock: host_clock,
                expires_monotonic_ns: now,
                remaining_ns: 2_000_000_000,
                native_retry_expires_monotonic_ns: None,
            },
        )
        .is_err()
    );
}

#[test]
fn index_status_keeps_the_original_125_second_ceiling() {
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
    let status =
        read_context(airk_core::read_attempt::INDEX_STATUS_OPERATION, parent(120)).unwrap();
    assert!(left(status) > std::time::Duration::from_secs(115));
    assert!(read_context(airk_core::read_attempt::INDEX_STATUS_OPERATION, parent(126)).is_err());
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
    assert_eq!(code(anyhow::Error::new(CatalogRevisionChanged)), "retry");
    let revision = setup_refusal(CatalogRevisionChanged.into()).into_response();
    assert!(matches!(revision, ControlResponse::Retry(hint)
        if hint.code == "catalog_revision_changed"));
    for (code, message) in [
        (
            "catalog_revision_changed",
            "The folder list changed. Try again.",
        ),
        (
            "read_interrupted",
            "The read was interrupted. Run a new read.",
        ),
    ] {
        let error = super::super::evidence_read::service_code(code);
        assert_eq!(error.message, message);
        assert!(error.retryable && error.context.is_none() && error.details.is_none());
        assert!(
            matches!(from_evidence(&error).into_response(), ControlResponse::Retry(hint)
            if hint.code == code)
        );
    }
    assert_eq!(code(anyhow::Error::new(CatalogClockPending)), "retry");
    assert_eq!(code(anyhow::Error::new(CatalogAdmissionPending)), "retry");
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

/// Only the owner learns that the last start of a folder gave no answer, and
/// only from the supervisor's typed evidence. What the marker is put on stays
/// readable, so the retries and the log keep their classes.
#[test]
fn only_an_owner_learns_that_a_folder_did_not_start() {
    use airk_core::{scoped_reads::ScopeReadRefused, service_resources::FolderNotStarted};
    use airk_supervisor::project_supervisor::{
        ConnectionSetupPending as Pending, ProjectStartUnanswered, WorkerStartFailed,
    };
    let owner = Some(ReadAudience::Owner);
    type Failure = fn() -> anyhow::Error;
    let states: [(&str, Failure); 3] = [
        ("the failed start", || {
            anyhow::Error::new(std::sync::mpsc::RecvTimeoutError::Timeout)
                .context(WorkerStartFailed)
        }),
        ("its owner has not left", || Pending::Draining.into()),
        ("the wait before the next start", || {
            Pending::RestartBackoff.into()
        }),
    ];
    for (state, error) in states {
        let unanswered = || error().context(ProjectStartUnanswered);
        let named = admission_failure(unanswered(), owner);
        assert!(named.is::<FolderNotStarted>(), "{state}");
        assert_eq!(
            named
                .downcast_ref::<Pending>()
                .map(|pending| pending.code()),
            error()
                .downcast_ref::<Pending>()
                .map(|pending| pending.code()),
            "{state}"
        );
        assert_eq!(
            named.is::<WorkerStartFailed>(),
            error().is::<WorkerStartFailed>()
        );
        for audience in [Some(ReadAudience::Agent), None] {
            let kept = admission_failure(unanswered(), audience);
            assert!(!kept.is::<FolderNotStarted>(), "{state} {audience:?}");
        }
        // The same state without that evidence is an ordinary stop, another
        // failure or a held index.
        assert!(!admission_failure(error(), owner).is::<FolderNotStarted>());
    }
    for other in [
        Pending::RestartExhausted.into(),
        Pending::Queue.into(),
        Pending::ResidentTurn.into(),
        Pending::ResidentCapacity.into(),
        ScopeReadRefused.into(),
        anyhow::anyhow!("project_restart_backoff"),
        anyhow::anyhow!("the last project start gave no answer"),
    ] {
        assert!(!admission_failure(other, owner).is::<FolderNotStarted>());
    }
}

/// The same evidence for the last allowed start is told to the owner alone, as
/// used up starts. The wait for that worker stays readable below it. An applying
/// policy comes first, and an ordinary wait is not marked.
#[test]
fn only_an_owner_learns_that_the_last_start_did_not_answer() {
    use airk_catalog_control::catalog_authority::PolicyApplying;
    use airk_core::{
        catalog_management::FolderSaveReadPending,
        service_resources::{FolderNotStarted, FolderStartsUsedUp},
    };
    use airk_supervisor::project_supervisor::{
        ConnectionSetupPending as Pending, LastStartUnanswered,
    };
    let owner = Some(ReadAudience::Owner);
    let last = || anyhow::Error::new(Pending::Draining).context(LastStartUnanswered);
    let named = admission_failure(last(), owner);
    assert!(named.is::<FolderStartsUsedUp>() && !named.is::<FolderNotStarted>());
    assert!(matches!(named.downcast_ref(), Some(Pending::Draining)));
    for audience in [Some(ReadAudience::Agent), None] {
        let kept = admission_failure(last(), audience);
        assert!(!kept.is::<FolderStartsUsedUp>(), "{audience:?}");
        assert!(matches!(kept.downcast_ref(), Some(Pending::Draining)));
    }
    for other in [Pending::Draining, Pending::RestartExhausted] {
        assert!(!admission_failure(other.into(), owner).is::<FolderStartsUsedUp>());
    }
    let applying = last().context(PolicyApplying);
    let applying = admission_failure(applying, owner);
    assert!(applying.is::<FolderSaveReadPending>() && !applying.is::<FolderStartsUsedUp>());
}

/// While a folder's exclusions are being applied, its owner is told to try
/// again. An already-authorized agent member can become an ordinary gap.
#[test]
fn only_an_owner_learns_that_a_folders_policy_is_being_applied() {
    use airk_catalog_control::catalog_authority::PolicyApplying;
    use airk_core::{catalog_management::FolderSaveReadPending, scoped_reads::ScopeReadRefused};
    let applying = || anyhow::Error::new(ScopeReadRefused).context(PolicyApplying);
    let owner = Some(ReadAudience::Owner);
    let read = setup_refusal(admission_failure(applying(), owner));
    assert!(matches!(read.into_response(), ControlResponse::Retry(retry)
        if retry.code == "policy_applying" && retry.retry_after_ms.get() == 100));
    assert!(admission_failure(applying(), Some(ReadAudience::Agent)).is::<FolderSaveReadPending>());
    let refused = admission_failure(applying(), None);
    assert!(refused.is::<ScopeReadRefused>());
    assert_eq!(refused.to_string(), ScopeReadRefused.to_string());
    // Any other refusal is final for the owner too.
    let refused = admission_failure(ScopeReadRefused.into(), owner);
    assert!(!refused.is::<FolderSaveReadPending>());
}
