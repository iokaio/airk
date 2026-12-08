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

/// Observations retain their arguments, including any revision, cursor or scope.
/// RequestEpoch produces a key input, before the fixture saves any intent.
pub fn observation(method: &Method) -> bool {
    matches!(
        method,
        Method::CatalogPage { .. }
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
            | Method::RequestEpoch
            | Method::Job { .. }
            | Method::RequestReceipt { .. }
            | Method::ConfigurationResult { .. }
            | Method::Plan { .. }
            | Method::PlanItems { .. }
            | Method::Projects { .. }
            | Method::Events { .. }
            | Method::Maintenance { .. }
            | Method::Watch { .. }
            | Method::Progress { .. }
            | Method::Inspection { .. }
            | Method::Console { .. }
            | Method::InactiveConsole { .. }
            | Method::Logs { .. }
            | Method::Health
            | Method::NativeRead { .. }
            | Method::WorkbenchScoring { .. }
            | Method::AgentSettings { .. }
            | Method::EmbeddingStatus
            | Method::Resources
            | Method::WorkspaceScopeDefaults {}
            | Method::AssistanceWindows {}
            | Method::ToolsCall { .. }
            | Method::ClientRequestList {}
    )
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

async fn send<Fut: Future<Output = Result<Response>>>(
    until: Instant,
    request: &mut impl FnMut(Method) -> Fut,
    method: Method,
) -> Result<Response> {
    anyhow::ensure!(
        Instant::now() < until,
        "fixture registry deadline exhausted"
    );
    timeout_at(until, request(method))
        .await
        .context("fixture registry deadline exhausted")?
}

async fn next_observation(until: Instant) -> bool {
    let next = Instant::now() + Duration::from_millis(25);
    if next >= until {
        return false;
    }
    sleep_until(next).await;
    Instant::now() < until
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
    let mut response = send(until, &mut request, method.clone()).await?;
    if observation(&method)
        || matches!(
            method,
            Method::Enqueue { .. }
                | Method::ConfigureProject { .. }
                | Method::PlanCreate { .. }
                | Method::Retry { .. }
                | Method::ClientRequestPrepare { .. }
                | Method::ClientRequestSubmit { .. }
                // Split contracts §2.5 W4b specifies an idempotent release.
                | Method::WindowScopeRelease { .. }
        )
    {
        // Retain the complete observation, saved key or nonce, or exact W4b
        // lease. Split contracts §§2.2, 2.4 and 2.5 define these replays.
        while unknown(&response) && next_observation(until).await {
            response = send(until, &mut request, method.clone()).await?;
        }
        anyhow::ensure!(
            !unknown(&response),
            "fixture registry outcome unknown ({UNKNOWN}) at the settlement deadline"
        );
        return Ok(response);
    }
    if !unknown(&response) {
        return Ok(response);
    }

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
                        return Ok(Response::Registered { project });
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
        return Ok(response);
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
        while next_observation(until).await {
            let observed = send(until, &mut request, receipt_method.clone()).await?;
            if transient_observation(&observed) {
                continue;
            }
            let Response::CatalogReceipt { receipt, fence } = observed else {
                break;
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
                "crossed fixture catalog receipt"
            );
            let fenced_receipt = match fence {
                Some(airk_core::catalog_fences::FenceObservation::Applied(fence)) => {
                    fence.validate()?;
                    anyhow::ensure!(
                        fence.request == *saved && fence.preview_digest == *preview_digest,
                        "crossed fixture catalog fence"
                    );
                    Some(fence)
                }
                _ if receipt.authority_fence_required => continue,
                _ => None,
            };
            return Ok(Response::CatalogApplied {
                receipt,
                fenced_receipt,
            });
        }
        return Ok(response);
    }

    if let Method::CatalogIndexSetupApply { draft } = &method {
        let saved = &draft.request;
        let receipt_method = Method::CatalogIndexSetupReceipt {
            caller: saved.caller,
            key: saved.key.clone(),
        };
        let digest = saved.identity()?;
        while next_observation(until).await {
            let observed = send(until, &mut request, receipt_method.clone()).await?;
            match observed {
                Response::CatalogIndexSetupReceipt {
                    receipt: Some(receipt),
                } => {
                    receipt.validate()?;
                    anyhow::ensure!(
                        receipt.request == *saved && receipt.request_digest == digest,
                        "crossed fixture setup receipt"
                    );
                    if receipt.stage == airk_core::catalog_setup::SetupStage::Ready {
                        return Ok(Response::CatalogIndexSetupApplied { receipt });
                    }
                }
                Response::CatalogIndexSetupReceipt { receipt: None } => {}
                ref retry if transient_observation(retry) => {}
                _ => break,
            }
        }
        return Ok(response);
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
                return Ok(Response::CatalogPolicyResumed {
                    index_id: *index_id,
                    accepted_job_id: receipt.job.id,
                    status_basis: airk_core::service::PolicyStatusBasis::CurrentPolicy,
                    snapshot,
                    job,
                });
            }
            break;
        }
        return Ok(response);
    }

    // The settings revision check, resource status and window roster can
    // establish the requested state. None is a license to resend the write.
    let status = match &method {
        Method::AgentSettingsApplyOwner { request }
            if !request.restore_all && !request.remove_section && !request.changes.is_empty() =>
        {
            Method::AgentSettings {
                section: request.section.clone(),
            }
        }
        Method::ConfigureResources { .. } => Method::Resources,
        Method::StopEmbedding { .. } => Method::EmbeddingStatus,
        Method::WindowClose { .. } => Method::AssistanceWindows {},
        Method::AgentSettingsApplyOwner { .. } => return outcome_unknown("agent settings apply"),
        // M8 exposes whether the nonce existed before forget. A list can
        // establish current absence, but cannot recover that original answer.
        Method::ClientRequestForget { .. } => return outcome_unknown("client request forget"),
        // These have no key or equivalent status for their original reply.
        // In particular W5 omits leases, renewal deadlines and grant identity.
        Method::WindowOpen { .. } => return outcome_unknown("window open"),
        Method::WindowRenew { .. } => return outcome_unknown("window renew"),
        Method::WindowScopeGrant { .. } => return outcome_unknown("window scope grant"),
        Method::AgentHook { .. } => return outcome_unknown("agent hook"),
        // The owning process can observe exit, but the pipe has no stop receipt.
        Method::Shutdown => return outcome_unknown("shutdown"),
        _ => return settle_existing_status(method, until, request, response).await,
    };
    while next_observation(until).await {
        let current = send(until, &mut request, status.clone()).await?;
        if transient_observation(&current) {
            continue;
        }
        match (&method, &current) {
            (Method::AgentSettingsApplyOwner { request }, Response::AgentSettings { document })
                if document.section == request.section =>
            {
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
                    return Ok(current);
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
                    return Ok(current);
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
            ) => return Ok(Response::EmbeddingStopped { worker: *worker }),
            (
                Method::StopEmbedding { worker, .. },
                Response::EmbeddingStatus {
                    worker: Some(current),
                    ..
                },
            ) if worker == current => {}
            (Method::StopEmbedding { .. }, Response::Failure { code })
                if code == "embedding_observation_busy" => {}
            (Method::WindowClose { window_id, .. }, Response::AssistanceWindows { windows }) => {
                if windows.iter().all(|window| window.window_id != *window_id) {
                    return Ok(Response::WindowClosed {});
                }
            }
            _ => break,
        }
    }
    outcome_unknown(match status {
        Method::AgentSettings { .. } => "agent settings apply",
        Method::Resources => "resource configuration",
        Method::EmbeddingStatus => "embedding stop",
        Method::AssistanceWindows {} => "window close",
        _ => unreachable!("unexpected fixture settlement observation"),
    })
}

fn outcome_unknown(operation: &str) -> Result<Response> {
    anyhow::bail!("fixture {operation} outcome unknown ({UNKNOWN})")
}

async fn settle_existing_status<Fut: Future<Output = Result<Response>>>(
    method: Method,
    until: Instant,
    mut request: impl FnMut(Method) -> Fut,
    response: Response,
) -> Result<Response> {
    let status = match method {
        Method::ConfigureWatch { project, .. } => Method::Watch { project },
        Method::CatalogSourceChangeResolve { begin_operation } => {
            Method::CatalogSourceChangeObservation { begin_operation }
        }
        Method::PlanExecute { id, .. }
        | Method::PlanPause { id, .. }
        | Method::PlanCancel { id } => Method::Plan { id },
        Method::Cancel { id } | Method::CancelPending { id } => Method::Job { id },
        _ => return Ok(response),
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
            return Ok(current);
        }
        if let Method::CatalogSourceChangeResolve { begin_operation } = method
            && let Response::CatalogSourceChangeObservation { observation } = current
        {
            anyhow::ensure!(
                observation.begin.metadata.operation_id == begin_operation,
                "crossed fixture source change status"
            );
            if observation.completion.is_some() {
                return Ok(Response::CatalogSourceChangeResolved { observation });
            }
            break;
        }
        if !matches!((&method, current), (Method::Cancel { id }, Response::Job { job }) if job.id == *id && job.state == JobState::Running)
        {
            break;
        }
    }
    Ok(response)
}

fn transient_observation(response: &Response) -> bool {
    unknown(response) || matches!(response, Response::Failure { code } if code == "registry_busy")
}
