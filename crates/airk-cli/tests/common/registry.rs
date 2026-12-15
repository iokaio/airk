// SPDX-License-Identifier: Apache-2.0
//! Settle fixture requests after the registry accepted the message but lost its reply.

use airk_core::{
    identity::Incarnation,
    service::{ControlMethod as Method, ControlResponse as Response, JobState},
    service_maintenance::PlanPhase,
};
use anyhow::{Context, Result};
use std::{future::Future, path::Path, pin::Pin, time::Duration};
use tokio::time::{Instant, sleep_until, timeout_at};

pub const UNKNOWN: &str = "registry_response_unknown_retry_with_key";

pub fn unknown(response: &Response) -> bool {
    matches!(response, Response::Failure { code } if code == UNKNOWN)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Settlement {
    Observe,
    Keyed,
    Idempotent,
    Status,
    Unknown,
    SessionRead,
    LoginStatus,
    DisclosureStatus,
    OwnerRecords,
    ScoringStatus,
}

/// Source of the Python fixture's settlement table as well. Keep this match
/// exhaustive. Split contracts §§2.2, 2.4 and 2.5 distinguish reads, keys,
/// idempotent operations and receipts. A private grant, streamed Admin reply
/// or hook receipt has no generic replay after an unknown outcome.
fn settlement(method: &Method) -> Settlement {
    match method {
        Method::ObserveUpgradeCheckpoint { .. }
        | Method::UpgradeRecoveryProbe { .. }
        | Method::HttpEndpoint
        | Method::NativeRead { .. }
        | Method::CatalogPage { .. }
        | Method::CatalogDetail { .. }
        | Method::CatalogContext { .. }
        | Method::CatalogHostContext { .. }
        | Method::CatalogLegacyBinding { .. }
        | Method::CatalogSourceMutationDraft { .. }
        | Method::CatalogSourceChangeObservation { .. }
        | Method::CatalogPendingSourceChange { .. }
        | Method::CatalogPolicyStatus { .. }
        | Method::CatalogPolicyResumeReceipt { .. }
        | Method::CatalogIndexRetirementEvidence { .. }
        | Method::CatalogIndexSetupDraft { .. }
        | Method::CatalogIndexSetupReceipt { .. }
        | Method::CatalogPreview { .. }
        | Method::CatalogReceipt { .. }
        | Method::Logs { .. }
        | Method::ScopedLogs { .. }
        | Method::Health
        | Method::Projects { .. }
        | Method::RequestEpoch
        | Method::RequestReceipt { .. }
        | Method::Plan { .. }
        | Method::PlanItems { .. }
        | Method::Events { .. }
        | Method::Maintenance { .. }
        | Method::Watch { .. }
        | Method::Progress { .. }
        | Method::Inspection { .. }
        | Method::ConfigurationResult { .. }
        | Method::Job { .. }
        | Method::Console { .. }
        | Method::InactiveConsole { .. }
        | Method::Workers { .. }
        | Method::Worker { .. }
        | Method::EmbeddingStatus
        | Method::SourceStatus
        | Method::Resources
        | Method::ToolsCatalog { .. }
        | Method::ToolsCall { .. }
        | Method::LifecycleStatus
        | Method::AgentEndpoint {}
        | Method::WorkspaceScopeDefaults {}
        | Method::StorageInventory {}
        | Method::StoragePurgePlan { .. }
        | Method::FolderBrowse { .. }
        | Method::ResolveProject { .. }
        | Method::ClientRequestList {}
        | Method::PlanRegistration { .. }
        | Method::PrepareConfiguration { .. }
        | Method::UsageDocument { .. }
        | Method::ModelCatalog {}
        | Method::AgentHookCapabilities {}
        | Method::AgentHookPromptContext { .. }
        | Method::AgentSettings { .. } => Settlement::Observe,
        Method::PlanCreate { .. }
        | Method::ConfigureProject { .. }
        | Method::Enqueue { .. }
        | Method::Retry { .. }
        | Method::Lifecycle { .. }
        | Method::ClientRequestPrepare { .. }
        | Method::ClientRequestSubmit { .. } => Settlement::Keyed,
        Method::AbandonLifecycle { .. }
        | Method::PrepareStorage { .. }
        | Method::WindowScopeRelease { .. } => Settlement::Idempotent,
        Method::PrepareUpgradeCheckpoint { .. }
        | Method::Register { .. }
        | Method::ReserveProject { .. }
        | Method::Pause { .. }
        | Method::ConfigureWatch { .. }
        | Method::PlanExecute { .. }
        | Method::PlanPause { .. }
        | Method::PlanCancel { .. }
        | Method::Cancel { .. }
        | Method::CancelPending { .. }
        | Method::ConfigureResources { .. }
        | Method::StopEmbedding { .. }
        | Method::CatalogPolicyResume { .. }
        | Method::CatalogSourceChangeResolve { .. }
        | Method::CatalogIndexSetupApply { .. }
        | Method::CatalogApply { .. }
        | Method::AgentSettingsApply { .. }
        | Method::AgentSettingsApplyOwner { .. }
        | Method::WindowClose { .. } => Settlement::Status,
        Method::AdminNativeOpen { .. }
        | Method::AdminNativeCall { .. }
        | Method::AdminNativeRead { .. }
        | Method::AdminNativeCancel { .. }
        | Method::AdminNativeClose { .. }
        | Method::ReleaseUpgradeAdmission { .. }
        | Method::WorkbenchRegisterHelper { .. }
        | Method::Shutdown
        | Method::Connect { .. }
        | Method::RestartProject { .. }
        | Method::StartEmbedding
        | Method::WorkspaceScopeDefault(_)
        | Method::StoragePurge { .. }
        | Method::RecordClientError { .. }
        | Method::ClientRequestForget { .. }
        | Method::AgentHook { .. }
        | Method::AgentHookReceipt { .. }
        | Method::WorkbenchPermissionApply { .. }
        | Method::WindowOpen { .. }
        | Method::WindowRenew { .. }
        | Method::WindowScopeGrant { .. }
        | Method::AdminScopeGrant { .. } => Settlement::Unknown,
        Method::AgentSessions { .. } => Settlement::SessionRead,
        Method::LoginStartup { .. } => Settlement::LoginStatus,
        Method::WorkbenchRecordDisclosure { .. } => Settlement::DisclosureStatus,
        Method::WorkbenchRecordsOwner { .. } => Settlement::OwnerRecords,
        Method::WorkbenchScoring { .. } => Settlement::ScoringStatus,
    }
}

#[derive(Debug)]
pub struct OutcomeUnknown;

impl std::fmt::Display for OutcomeUnknown {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "fixture registry outcome unknown ({UNKNOWN})")
    }
}

impl std::error::Error for OutcomeUnknown {}

#[derive(Debug)]
pub struct CatalogReceiptRecoveryFailed;

impl std::fmt::Display for CatalogReceiptRecoveryFailed {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("fixture catalog receipt recovery failed")
    }
}

impl std::error::Error for CatalogReceiptRecoveryFailed {}

/// Observations retain their original revision, cursor, scope and read budget.
pub fn observation(method: &Method) -> bool {
    use airk_core::{
        storage_admin::LoginStartupAction,
        workbench_records::{
            DispositionAction, RecipeMutation,
            transfer::owner::{ProjectTransfer, Request as Records},
        },
        workbench_scoring::Request as Scoring,
    };

    match settlement(method) {
        Settlement::Observe => true,
        Settlement::SessionRead => matches!(method, Method::AgentSessions { clear: false, .. }),
        Settlement::LoginStatus => matches!(
            method,
            Method::LoginStartup {
                action: LoginStartupAction::Status
            }
        ),
        Settlement::DisclosureStatus => {
            matches!(
                method,
                Method::WorkbenchRecordDisclosure { full_text: None }
            )
        }
        Settlement::ScoringStatus => {
            let Method::WorkbenchScoring { request } = method else {
                unreachable!("Workbench scoring classification");
            };
            match request {
                Scoring::Status => true,
                // The scoring contract allows one native attempt.
                Scoring::ScoreScreenContext { .. } => false,
            }
        }
        Settlement::OwnerRecords => {
            let Method::WorkbenchRecordsOwner { request } = method else {
                unreachable!("owner records classification");
            };
            match request {
                Records::ReopenImport { .. }
                | Records::TrailSessions { .. }
                | Records::ReopenReport { .. } => true,
                Records::ProjectTransfer { request, .. } => matches!(
                    request.as_ref(),
                    ProjectTransfer::PreviewExport { .. } | ProjectTransfer::ReopenImport { .. }
                ),
                Records::ProjectDisposition { request, .. } => matches!(
                    request.request,
                    DispositionAction::Reopen
                        | DispositionAction::ReadDetail { .. }
                        | DispositionAction::ReopenCase
                        | DispositionAction::ReadCaseDetail { .. }
                        | DispositionAction::ReadCaseRun { .. }
                ),
                Records::Recipe { request, .. } => {
                    matches!(request, RecipeMutation::PreviewRemoval { .. })
                }
                Records::Export { .. }
                | Records::PreviewImport { .. }
                | Records::ApplyImport { .. }
                | Records::RemoveImport { .. }
                | Records::PreviewTrailRemoval { .. }
                | Records::ApplyTrailRemoval { .. }
                | Records::SaveReport { .. } => false,
            }
        }
        Settlement::Keyed | Settlement::Idempotent | Settlement::Status | Settlement::Unknown => {
            false
        }
    }
}

pub async fn request(control: &Path, method: Method) -> Result<Response> {
    request_until(
        control,
        None,
        method,
        Instant::now() + Duration::from_secs(60),
    )
    .await
}

pub async fn request_for_instance(
    control: &Path,
    method: Method,
    instance: Incarnation,
) -> Result<Response> {
    request_until(
        control,
        Some(instance),
        method,
        Instant::now() + Duration::from_secs(60),
    )
    .await
}

pub async fn request_until(
    control: &Path,
    instance: Option<Incarnation>,
    method: Method,
    until: Instant,
) -> Result<Response> {
    settle(method, until, |method| async move {
        match instance {
            Some(instance) => {
                airk_cli::service_runtime::request_for_instance(control, method, instance).await
            }
            None => airk_cli::service_runtime::request(control, method).await,
        }
    })
    .await
}

/// The operator CLI submitted this setup before exposing the draft and reply.
pub async fn settle_index_setup_reply(
    control: &Path,
    draft: airk_core::catalog_setup::IndexSetupDraft,
    original: &Response,
    until: Instant,
) -> Result<Response> {
    settle_status(
        Method::CatalogIndexSetupApply { draft },
        until,
        |method| airk_cli::service_runtime::request(control, method),
        original,
    )
    .await?
    .context("setup receipt recovery returned no outcome")
}

async fn send<Fut: Future<Output = Result<Response>>>(
    until: Instant,
    request: &mut impl FnMut(Method) -> Fut,
    method: Method,
) -> Result<Response> {
    let observe = observation(&method);
    loop {
        anyhow::ensure!(
            Instant::now() < until,
            "fixture registry deadline exhausted"
        );
        let response = timeout_at(until, request(method.clone()))
            .await
            .context("fixture registry deadline exhausted")??;
        if !observe {
            return Ok(response);
        }
        let Some(delay) = busy_delay(&response) else {
            return Ok(response);
        };
        if !wait_before(until, delay).await {
            return Ok(response);
        }
    }
}

async fn wait_before(until: Instant, delay: Duration) -> bool {
    let Some(next) = Instant::now()
        .checked_add(delay)
        .filter(|next| *next < until)
    else {
        return false;
    };
    sleep_until(next).await;
    Instant::now() < until
}

async fn next_observation(until: Instant) -> bool {
    wait_before(until, Duration::from_millis(25)).await
}

/// Fixture-only recovery after the typed unknown reply. The transport keeps its
/// own retry policy. Mutations without a key are sent once and observed.
pub fn settle<Fut: Future<Output = Result<Response>>>(
    method: Method,
    until: Instant,
    request: impl FnMut(Method) -> Fut,
) -> Pin<Box<impl Future<Output = Result<Response>>>> {
    // Keep recovery state out of callers' async frames. A native parity
    // test can already hold several pending reads and scoped transports.
    Box::pin(settle_request(method, until, request))
}

async fn settle_request<Fut: Future<Output = Result<Response>>>(
    method: Method,
    until: Instant,
    mut request: impl FnMut(Method) -> Fut,
) -> Result<Response> {
    let usage_report = matches!(
        &method,
        Method::NativeRead {
            request: airk_core::native_reads::NativeRead::UsageReport { .. },
            ..
        }
    );
    // The read can lose its worker binding around an idle exit. Open a fresh
    // connection for the same page under the original observation deadline.
    let rebind = |response: &Response| {
        usage_report
            && matches!(response, Response::Failure { code } if code == "native_administrative_connection_rebind")
    };
    let mut response = send(until, &mut request, method.clone()).await?;
    let catalog_apply = matches!(
        &method,
        Method::CatalogApply { .. } | Method::CatalogIndexSetupApply { .. },
    );
    let catalog_unknown =
        catalog_apply && matches!(&response, Response::CatalogOutcomeUnknown { .. });
    if !unknown(&response) && !rebind(&response) && !catalog_unknown {
        return Ok(response);
    }
    let rule = settlement(&method);
    if observation(&method) || matches!(rule, Settlement::Keyed | Settlement::Idempotent) {
        while next_observation(until).await {
            response = send(until, &mut request, method.clone()).await?;
            if !unknown(&response) && !rebind(&response) {
                return Ok(response);
            }
        }
    } else if rule == Settlement::Status {
        let settled = Box::pin(settle_status(method, until, request, &response)).await;
        let settled = if catalog_apply {
            settled.context(CatalogReceiptRecoveryFailed)?
        } else {
            settled?
        };
        if let Some(response) = settled {
            return Ok(response);
        }
    }
    if rebind(&response) {
        return Ok(response);
    }
    Err(OutcomeUnknown.into())
}

async fn settle_status<Fut: Future<Output = Result<Response>>>(
    method: Method,
    until: Instant,
    mut request: impl FnMut(Method) -> Fut,
    original: &Response,
) -> Result<Option<Response>> {
    if matches!(
        method,
        Method::Register { .. } | Method::ReserveProject { .. } | Method::Pause { .. }
    ) {
        let mut after = None;
        let mut revision = None;
        while next_observation(until).await {
            let current = send(
                until,
                &mut request,
                Method::Projects {
                    after,
                    revision,
                    limit: 32,
                },
            )
            .await?;
            match current {
                Response::Projects { page } => {
                    let saved = page.projects.into_iter().find(|row| match &method {
                        Method::Register { project } | Method::ReserveProject { project, .. } => {
                            row.registration == *project
                        }
                        Method::Pause { project, paused } => {
                            row.registration.binding == *project && row.paused == *paused
                        }
                        _ => unreachable!("non-registration method"),
                    });
                    if let Some(project) = saved {
                        if let Method::ReserveProject {
                            setup_watch: Some(setup_watch),
                            ..
                        } = method
                        {
                            let binding = project.registration.binding;
                            let status = loop {
                                let status =
                                    send(until, &mut request, Method::Watch { project: binding })
                                        .await?;
                                if !transient_observation(&status) || !next_observation(until).await
                                {
                                    break status;
                                }
                            };
                            if !matches!(status, Response::Watch { project, observation } if project == binding && observation.enabled == setup_watch)
                            {
                                break;
                            }
                        }
                        return Ok(Some(Response::Registered { project }));
                    }
                    after = page.after;
                    revision = Some(page.revision);
                    if after.is_none() {
                        break;
                    }
                }
                ref retry if transient_observation(retry) => {}
                _ => break,
            }
        }
        return Ok(None);
    }

    if let Method::CatalogApply {
        request: saved,
        preview_digest,
    } = &method
    {
        let receipt_method = Method::CatalogReceipt {
            caller: saved.caller,
            key: saved.key.clone(),
        };
        let digest = saved.identity()?;
        check_catalog_unknown(original, saved.caller, &saved.key, digest)?;
        let mut last = String::new();
        while next_observation(until).await {
            let observed = match send(until, &mut request, receipt_method.clone()).await {
                Ok(observed) => observed,
                Err(error) => {
                    last = format!("{error:#}");
                    continue;
                }
            };
            last = serde_json::to_string(&observed)?;
            check_catalog_unknown(&observed, saved.caller, &saved.key, digest)?;
            if let Response::CatalogReceiptUnprepared {
                request,
                request_digest,
                ..
            } = &observed
            {
                anyhow::ensure!(
                    request == saved && *request_digest == digest,
                    "crossed unprepared fixture catalog receipt: {last}"
                );
                return Ok(Some(observed));
            }
            let Response::CatalogReceipt { receipt, fence } = observed else {
                continue;
            };
            let Some(receipt) = receipt else {
                continue;
            };
            anyhow::ensure!(
                receipt.operation_id
                    == airk_core::catalog_management::catalog_operation_id(
                        saved.caller,
                        &saved.key
                    )?
                    && receipt.caller == saved.caller
                    && receipt.key == saved.key
                    && receipt.request_digest == digest
                    && receipt.catalog_revision == saved.expected_catalog_revision.next()?,
                "crossed fixture catalog receipt: {last}"
            );
            let fenced_receipt = match fence {
                Some(airk_core::catalog_fences::FenceObservation::Applied(fence)) => {
                    fence.validate()?;
                    anyhow::ensure!(
                        fence.request == *saved && fence.preview_digest == *preview_digest,
                        "crossed fixture catalog fence: {last}"
                    );
                    Some(fence)
                }
                _ if receipt.authority_fence_required => continue,
                _ => None,
            };
            return Ok(Some(Response::CatalogApplied {
                receipt,
                fenced_receipt,
            }));
        }
        anyhow::bail!(
            "fixture catalog apply did not settle: {}; last receipt read: {last}",
            serde_json::to_string(original)?
        );
    }

    if let Method::CatalogIndexSetupApply { draft } = &method {
        let saved = &draft.request;
        let receipt_method = Method::CatalogIndexSetupReceipt {
            caller: saved.caller,
            key: saved.key.clone(),
        };
        let digest = saved.identity()?;
        check_catalog_unknown(original, saved.caller, &saved.key, digest)?;
        let mut last = String::new();
        while next_observation(until).await {
            let observed = match send(until, &mut request, receipt_method.clone()).await {
                Ok(observed) => observed,
                Err(error) => {
                    last = format!("{error:#}");
                    continue;
                }
            };
            last = serde_json::to_string(&observed)?;
            check_catalog_unknown(&observed, saved.caller, &saved.key, digest)?;
            if let Response::CatalogIndexSetupReceipt {
                receipt: Some(receipt),
            } = observed
            {
                receipt.validate()?;
                anyhow::ensure!(
                    receipt.request == *saved && receipt.request_digest == digest,
                    "crossed fixture setup receipt: {last}"
                );
                if receipt.stage == airk_core::catalog_setup::SetupStage::Ready {
                    return Ok(Some(Response::CatalogIndexSetupApplied { receipt }));
                }
            }
        }
        anyhow::bail!(
            "fixture index setup did not settle: {}; last receipt read: {last}",
            serde_json::to_string(original)?
        );
    }

    if let Method::CatalogPolicyResume {
        index_id,
        operation_id,
        caller,
        key,
    } = &method
    {
        let receipt_method = Method::CatalogPolicyResumeReceipt {
            index_id: *index_id,
            operation_id: *operation_id,
            caller: *caller,
            key: key.clone(),
        };
        while next_observation(until).await {
            let observed = send(until, &mut request, receipt_method.clone()).await?;
            if transient_observation(&observed) {
                continue;
            }
            let Response::CatalogPolicyResumeReceipt {
                index_id: received_index,
                operation_id: received_operation,
                caller: received_caller,
                key: received_key,
                receipt: Some(receipt),
                expired: false,
            } = observed
            else {
                break;
            };
            anyhow::ensure!(
                (
                    received_index,
                    received_operation,
                    received_caller,
                    &received_key
                ) == (*index_id, *operation_id, *caller, key),
                "crossed fixture policy resume receipt"
            );
            let status = send(
                until,
                &mut request,
                Method::CatalogPolicyStatus {
                    index_id: *index_id,
                },
            )
            .await?;
            if transient_observation(&status) {
                continue;
            }
            if let Response::CatalogPolicyStatus {
                index_id: current_index,
                snapshot: Some(snapshot),
                job: Some(job),
            } = status
            {
                anyhow::ensure!(
                    current_index == *index_id
                        && snapshot.operation_id == *operation_id
                        && snapshot.policy.owner_binding == receipt.job.project
                        && snapshot.job == job.id,
                    "crossed fixture policy status"
                );
                return Ok(Some(Response::CatalogPolicyResumed {
                    index_id: *index_id,
                    accepted_job_id: receipt.job.id,
                    status_basis: airk_core::service::PolicyStatusBasis::CurrentPolicy,
                    snapshot,
                    job,
                }));
            }
            break;
        }
        return Ok(None);
    }

    // The settings revision check, resource status and window roster can
    // establish the requested state. None is a license to resend the write.
    let status = match &method {
        Method::AgentSettingsApply { request } | Method::AgentSettingsApplyOwner { request }
            if !request.restore_all && !request.remove_section && !request.changes.is_empty() =>
        {
            Method::AgentSettings {
                section: request.section.clone(),
            }
        }
        Method::PrepareUpgradeCheckpoint { operation_id, .. } => Method::ObserveUpgradeCheckpoint {
            operation_id: *operation_id,
        },
        Method::ConfigureResources { .. } => Method::Resources,
        Method::StopEmbedding { .. } => Method::EmbeddingStatus,
        Method::WindowClose { window_id, lease } => {
            // An incorrect lease observes whether this window exists without renewing it.
            let byte = if lease.as_str().starts_with('0') {
                0xff
            } else {
                0
            };
            Method::WindowRenew {
                window_id: *window_id,
                lease: airk_core::service::WindowLease::from_bytes([byte; 32]),
                connection_class: None,
            }
        }
        Method::AgentSettingsApply { .. } | Method::AgentSettingsApplyOwner { .. } => {
            return Ok(None);
        }
        _ => return settle_existing_status(method, until, request).await,
    };
    while next_observation(until).await {
        let current = send(until, &mut request, status.clone()).await?;
        if transient_observation(&current) {
            continue;
        }
        match (&method, &current) {
            (
                Method::PrepareUpgradeCheckpoint {
                    operation_id,
                    candidate_execution_sha256,
                },
                Response::UpgradeCheckpoint { observation },
            ) => {
                observation.validate()?;
                anyhow::ensure!(
                    observation.operation_id == *operation_id
                        && observation.candidate_execution_sha256 == *candidate_execution_sha256,
                    "crossed fixture upgrade checkpoint"
                );
                return Ok(Some(current));
            }
            (
                Method::AgentSettingsApply { request }
                | Method::AgentSettingsApplyOwner { request },
                Response::AgentSettings { document },
            ) if document.section == request.section => {
                if document.revision != request.expected_revision
                    && document.problems.is_empty()
                    && request.changes.iter().all(|change| {
                        document.entries.iter().any(|entry| {
                            entry.key == change.key
                                && match &change.value {
                                    // The settings owner removes explicit defaults.
                                    // In a profile, clearing can reveal an inherited value.
                                    Some(value) if *value != entry.default => {
                                        entry.stored && entry.value == *value
                                    }
                                    _ => !entry.stored,
                                }
                        })
                    })
                {
                    return Ok(Some(current));
                }
            }
            (
                Method::ConfigureResources { configuration },
                Response::Resources {
                    observation,
                    configuration_error: false,
                    ..
                },
            ) => {
                if observation.configuration == *configuration {
                    return Ok(Some(current));
                }
            }
            (
                Method::StopEmbedding { worker, .. },
                Response::EmbeddingStatus {
                    available: false,
                    process_id: None,
                    worker: None,
                    provider: None,
                    ..
                },
            ) => return Ok(Some(Response::EmbeddingStopped { worker: *worker })),
            (
                Method::StopEmbedding { worker, .. },
                Response::EmbeddingStatus {
                    worker: Some(current),
                    ..
                },
            ) if worker == current => {}
            (Method::StopEmbedding { .. }, Response::Failure { code })
                if code == "embedding_observation_busy" => {}
            (Method::WindowClose { .. }, Response::Failure { code })
                if code == "window_unknown" =>
            {
                return Ok(Some(Response::WindowClosed {}));
            }
            (Method::WindowClose { .. }, Response::Failure { code })
                if code == "window_lease_invalid" => {}
            _ => break,
        }
    }
    Ok(None)
}

async fn settle_existing_status<Fut: Future<Output = Result<Response>>>(
    method: Method,
    until: Instant,
    mut request: impl FnMut(Method) -> Fut,
) -> Result<Option<Response>> {
    let status = match method {
        Method::ConfigureWatch { project, .. } => Method::Watch { project },
        Method::CatalogSourceChangeResolve { begin_operation } => {
            Method::CatalogSourceChangeObservation { begin_operation }
        }
        Method::PlanExecute { id, .. }
        | Method::PlanPause { id, .. }
        | Method::PlanCancel { id } => Method::Plan { id },
        Method::Cancel { id } | Method::CancelPending { id } => Method::Job { id },
        _ => return Ok(None),
    };
    while next_observation(until).await {
        let current = send(until, &mut request, status.clone()).await?;
        if transient_observation(&current) {
            continue;
        }
        let settled = match (&method, &current) {
            (
                Method::ConfigureWatch { project, enabled },
                Response::Watch {
                    project: binding,
                    observation,
                },
            ) => binding == project && observation.enabled == *enabled,
            (Method::PlanExecute { id, preview, .. }, Response::Plan { plan }) => {
                plan.id == *id
                    && plan.preview_digest == Some(*preview)
                    && matches!(plan.phase, PlanPhase::Running | PlanPhase::Finished)
            }
            (Method::PlanPause { id, paused }, Response::Plan { plan }) => {
                plan.id == *id && plan.paused == *paused
            }
            (Method::PlanCancel { id }, Response::Plan { plan }) => {
                plan.id == *id
                    && (plan.phase == PlanPhase::Canceling
                        || plan.outcome
                            == Some(airk_core::service_maintenance::PlanOutcome::Canceled))
            }
            (Method::Cancel { id } | Method::CancelPending { id }, Response::Job { job }) => {
                job.id == *id && job.state == JobState::Canceled
            }
            _ => false,
        };
        if settled {
            return Ok(Some(current));
        }
        if let Method::CatalogSourceChangeResolve { begin_operation } = method
            && let Response::CatalogSourceChangeObservation { observation } = current
        {
            anyhow::ensure!(
                observation.begin.metadata.operation_id == begin_operation,
                "crossed fixture source change status"
            );
            if observation.completion.is_some() {
                return Ok(Some(Response::CatalogSourceChangeResolved { observation }));
            }
            break;
        }
        if !matches!((&method, current), (Method::Cancel { id }, Response::Job { job }) if job.id == *id && job.state == JobState::Running)
        {
            break;
        }
    }
    Ok(None)
}

pub fn busy_delay(response: &Response) -> Option<Duration> {
    match response {
        Response::Retry(retry) if retry.code == "registry_busy" => {
            Some(Duration::from_millis(retry.retry_after_ms.get()))
        }
        Response::Failure { code } if code == "registry_busy" => Some(Duration::from_millis(25)),
        _ => None,
    }
}

fn check_catalog_unknown(
    response: &Response,
    caller: Incarnation,
    key: &airk_core::service::RequestKey,
    digest: airk_core::identity::Sha256Digest,
) -> Result<()> {
    if let Response::CatalogOutcomeUnknown {
        caller: actual_caller,
        key: actual_key,
        request_digest,
        ..
    } = response
    {
        anyhow::ensure!(
            *actual_caller == caller && actual_key == key && *request_digest == digest,
            "crossed unknown fixture catalog outcome: {}",
            serde_json::to_string(response)?
        );
    }
    Ok(())
}

fn transient_observation(response: &Response) -> bool {
    unknown(response) || busy_delay(response).is_some()
}
