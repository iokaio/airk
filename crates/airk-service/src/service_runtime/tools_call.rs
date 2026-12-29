// SPDX-License-Identifier: Apache-2.0
//! Fenced worker sessions and the owner-only index status reader.
use airk_core::{
    identity::Incarnation,
    read_scope::ReadAudience,
    service::ProjectBinding,
    service::{ControlResponse, ManagementRetry, REGISTRY_BUSY_RETRY_MS},
};
use airk_mcp::{read_attempt::ReadAttemptContext, remote::RemoteTools};
use anyhow::{Result, ensure};
use serde_json::Value;
use std::{path::Path, sync::Arc};

/// Decode the caller's original parent before any scope or backend work.
pub(super) fn read_context(
    operation: &str,
    attempt: airk_core::read_attempt::ReadAttemptBudget,
) -> Result<ReadAttemptContext> {
    let context =
        airk_host::read_attempt::decode_for_tool(attempt, operation)?.within_operation(operation);
    require_live(&context)?;
    Ok(context)
}
pub(super) fn require_live(context: &ReadAttemptContext) -> Result<()> {
    ensure!(
        !context.cancellation().is_cancelled() && std::time::Instant::now() < context.deadline(),
        "Original canonical read deadline or cancellation before dispatch/delivery"
    );
    Ok(())
}
/// The longest M2/M3 failure message, as the CLI's error line bounded it.
const MAX_MESSAGE_CHARS: usize = 4096;

/// The failure message: the full error chain, bounded as the CLI's error line
/// bounded it.
pub(super) fn failure_message(error: &anyhow::Error) -> String {
    format!("{error:#}")
        .chars()
        .take(MAX_MESSAGE_CHARS)
        .collect()
}

pub(super) fn failed(error: &anyhow::Error) -> ControlResponse {
    ControlResponse::ToolCallFailed {
        message: failure_message(error),
    }
}

/// A one-shot CLI process released its connections by exiting; the service
/// releases them explicitly. A cleanup failure never replaces a result.
pub(super) async fn released<T>(backend: &dyn RemoteTools, result: Result<T>) -> Result<T> {
    backend.close();
    let cleanup = backend.shutdown().await;
    match (result, cleanup) {
        (Err(error), Err(cleanup)) => {
            Err(error.context(format!("tool session cleanup also failed: {cleanup:#}")))
        }
        (result, _) => result,
    }
}

pub(super) struct SelectionGrant {
    pub(super) selection: airk_core::service::WindowScopeSelection,
    pub(super) selection_ref: airk_core::scoped_reads::SelectionScopeRef,
}

/// A selection or open backend that could not be set up before any query
/// was submitted (change-log entry 67). A typed pre-query transient keeps
/// its own retryable code; every other failure is the scope refusal, and no
/// error text is returned.
pub(super) fn setup_refusal(error: anyhow::Error) -> SelectionRead {
    if error.is::<airk_core::catalog_management::FolderSaveReadPending>() {
        return SelectionRead::Retry(ManagementRetry {
            code: airk_core::catalog_management::POLICY_APPLYING_READ_CODE.into(),
            retry_after_ms: REGISTRY_BUSY_RETRY_MS,
        });
    }
    let code = super::connection_failure_code(&error, super::scope_grant::SCOPE_UNAVAILABLE);
    if let Some(read) = ManagementRetry::for_catalog_read(code) {
        return SelectionRead::Retry(read);
    }
    if matches!(code, "registry_busy" | "catalog_clock_pending") {
        let retry_after_ms = error
            .downcast_ref::<RegistrySetupBusy>()
            .map_or(REGISTRY_BUSY_RETRY_MS, |busy| busy.0);
        return SelectionRead::Retry(ManagementRetry {
            code: code.into(),
            retry_after_ms,
        });
    }
    SelectionRead::Refused(code)
}

/// The CatalogDetail request was busy before the query could be submitted.
#[derive(Debug)]
pub(super) struct RegistrySetupBusy(pub(super) std::num::NonZeroU64);

impl std::fmt::Display for RegistrySetupBusy {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("registry busy during read setup")
    }
}
impl std::error::Error for RegistrySetupBusy {}

pub(super) enum SelectionRead {
    Refused(&'static str),
    Retry(ManagementRetry),
    Failed(anyhow::Error),
}
impl SelectionRead {
    pub(super) fn into_response(self) -> ControlResponse {
        match self {
            Self::Refused(code) => ControlResponse::Failure { code: code.into() },
            Self::Retry(retry) => ControlResponse::Retry(retry),
            Self::Failed(error) => failed(&error),
        }
    }
}

/// One call through a selection or open backend and the canonical
/// handlers, then the backend's release (a cleanup failure never replaces
/// a result).
async fn read_status(
    backend: Arc<dyn RemoteTools>,
    control: &Path,
    binding: ProjectBinding,
    context: ReadAttemptContext,
) -> std::result::Result<Value, SelectionRead> {
    require_live(&context).map_err(SelectionRead::Failed)?;
    let result = airk_mcp::unified::observe_index_status(backend.clone(), binding, context.clone())
        .await
        .and_then(|result| {
            ensure!(
                result.is_object() && result["content"].is_array(),
                "invalid native status response"
            );
            Ok(result)
        });
    let result = released(backend.as_ref(), result)
        .await
        .map_err(SelectionRead::Failed);
    require_live(&context).map_err(SelectionRead::Failed)?;
    let result = result?;
    use super::evidence_read::Envelope;
    let envelope = super::evidence_read::envelope(&result);
    let can_pass = matches!(
        envelope,
        Envelope::Retry(..) | Envelope::NotStarted(Some(_))
    );
    if let Envelope::Retry(retry, _) = envelope
        && (ManagementRetry::for_catalog_read(&retry.code).is_some()
            || retry.code == "catalog_clock_pending")
    {
        return Err(SelectionRead::Retry(retry));
    }
    if can_pass
        || result
            .pointer("/structuredContent/index_state")
            .and_then(Value::as_str)
            == Some("available")
    {
        return Ok(result);
    }
    let root = control.to_path_buf();
    let deadline = context
        .deadline()
        .min(std::time::Instant::now() + std::time::Duration::from_millis(100));
    let saved = tokio::time::timeout_at(
        deadline.into(),
        tokio::task::spawn_blocking(move || {
            airk_store::service::registry::ServiceRegistry::open_saved_before(
                &root,
                Some(deadline),
            )?
            .rebuild_status_reason(binding)
        }),
    )
    .await;
    require_live(&context).map_err(SelectionRead::Failed)?;
    let Ok(Ok(Ok(Some((code, waiting))))) = saved else {
        return Ok(result);
    };
    let message = if waiting {
        "The source folder is unavailable. AIRK is waiting for it to return.".to_owned()
    } else if let Some(message) = airk_core::service::rebuild_failure_message(&code) {
        message
    } else {
        return Ok(result);
    };
    let mut status = result
        .get("structuredContent")
        .cloned()
        .filter(|body| body.get("index_state").is_some())
        .unwrap_or_else(|| {
            serde_json::json!({
                "schema":"airk.index.status/3", "version":env!("CARGO_PKG_VERSION"),
                "index_state":"unavailable", "health":"needs_attention",
                "publication":null,"files":null,"chunks":null,
            })
        });
    status["index_error"] =
        serde_json::json!({"code": code, "message": message, "retryable": waiting});
    Ok(
        serde_json::json!({"isError":false,"content":[{"type":"text","text":status.to_string()}],
        "structuredContent":status}),
    )
}

fn setup_failure_log(
    log: airk_host::service_logs::Log,
) -> airk_frontend::project_client::SetupFailureLog {
    Arc::new(move |code| {
        log.record_code(
            airk_core::service_logs::LogKind::ConnectionFailed,
            None,
            None,
            Some(code),
        );
    })
}

/// For indexes.status only, borrow the existing whole-index reader under an
/// independent, request-local lease. The original Admin grant still guards
/// the HTTP delivery and is never used to authorize a different read. The
/// folder is resolved for its owner, because a person sees the status of a
/// folder whether or not agents may read it.
pub(super) async fn admin_index_status(
    state: &Arc<super::State>,
    grant: &SelectionGrant,
    context: ReadAttemptContext,
) -> std::result::Result<Value, SelectionRead> {
    use airk_core::scoped_reads::{ScopeReadRefused, SelectionOwnerKind, SelectionScopeRef};

    let [index] = grant.selection.index_ids.as_slice() else {
        return Err(setup_refusal(ScopeReadRefused.into()));
    };
    if grant.selection_ref.owner != SelectionOwnerKind::Admin
        || !grant.selection.project_ids.is_empty()
    {
        return Err(setup_refusal(ScopeReadRefused.into()));
    }
    super::source_delivery::retain_selection(
        state,
        &context,
        grant.selection.namespace,
        grant.selection_ref,
    )
    .map_err(setup_refusal)?;
    let namespace = grant.selection.namespace;
    let revision = grant.selection_ref.catalog_revision;
    let listing = super::open_reads::listing_before_query(state, ReadAudience::Owner).await?;
    if listing.namespace != namespace {
        return Err(setup_refusal(ScopeReadRefused.into()));
    }
    if listing.revision != Some(revision) {
        return Err(setup_refusal(
            airk_catalog_control::catalog_coordinator::CatalogRevisionChanged.into(),
        ));
    }
    let member = owner_folder(&listing, *index)?;
    let identity = super::agent_plane::open_scope_identity(namespace, revision, &[*index])
        .map_err(SelectionRead::Failed)?;
    let reference = SelectionScopeRef {
        owner: SelectionOwnerKind::Agent,
        grant_nonce: airk_kernel::service_broker::new_instance_id()
            .map_err(|error| SelectionRead::Failed(error.into()))?,
        scope_identity: identity,
        ..grant.selection_ref
    };
    let gate = state
        .catalog_gate
        .as_ref()
        .ok_or_else(|| setup_refusal(ScopeReadRefused.into()))?;
    register_admin_status_reader(gate, &reference, &grant.selection_ref)?;
    context
        .retain_lifetime_guard(Arc::new(IndexStatusLease {
            state: Arc::clone(state),
            nonce: reference.grant_nonce,
        }))
        .map_err(SelectionRead::Failed)?;
    let (backend, registration) = open_folder_session(
        state,
        reference,
        namespace,
        *index,
        Some((member, ReadAudience::Owner)),
        airk_core::usage::ClientFamily::Unknown,
    )
    .await?;
    read_status(backend, &state.control_root, registration.binding, context).await
}

fn register_admin_status_reader(
    gate: &airk_catalog_control::catalog_admission::NativeCatalogAdmission,
    reference: &airk_core::scoped_reads::SelectionScopeRef,
    owner: &airk_core::scoped_reads::SelectionScopeRef,
) -> std::result::Result<(), SelectionRead> {
    gate.register_owner_read(reference, owner).map_err(|error| {
        if error.is::<airk_catalog_control::catalog_admission::SelectionLeaseFull>() {
            from_evidence(&super::evidence_read::owner_lease_refusal(&error))
        } else {
            setup_refusal(error)
        }
    })
}

#[cfg(test)]
#[test]
fn admin_status_reader_is_revoked_with_its_grant() -> Result<()> {
    use airk_catalog_control::catalog_admission::NativeCatalogAdmission;
    use airk_core::{
        identity::Sha256Digest,
        index_catalog::CatalogRevision,
        scoped_reads::{SelectionOwnerKind, SelectionScopeRef},
    };

    let instance = Incarnation::from_bytes([20; 16]);
    let namespace = Incarnation::from_bytes([21; 16]);
    let revision = CatalogRevision::INITIAL;
    let gate = NativeCatalogAdmission::new(instance, namespace, revision, 1)?;
    let grant = SelectionScopeRef {
        owner: SelectionOwnerKind::Admin,
        grant_nonce: Incarnation::from_bytes([22; 16]),
        service_instance: instance,
        scope_identity: Sha256Digest::from_bytes([23; 32]),
        catalog_revision: revision,
    };
    let reader = SelectionScopeRef {
        owner: SelectionOwnerKind::Agent,
        grant_nonce: Incarnation::from_bytes([24; 16]),
        ..grant
    };
    gate.register_selection(&grant)?;
    assert!(register_admin_status_reader(&gate, &reader, &grant).is_ok());
    let issue = gate.begin_issue(namespace, revision)?;
    gate.with_live_selection(issue, &reader, || ())?;
    assert!(gate.revoke_selection(&[grant.grant_nonce])?.is_empty());
    assert!(gate.with_live_selection(issue, &reader, || ()).is_err());
    Ok(())
}

/// The protected pipe reads the same complete status document as Admin.
pub(super) async fn index_status(
    state: &Arc<super::State>,
    project: airk_core::service::ProjectBinding,
    context: ReadAttemptContext,
) -> ControlResponse {
    match project_index_status(state, project, context).await {
        Ok(result) => ControlResponse::ToolResult { result },
        Err(error) => error.into_response(),
    }
}

/// The owner's index status of one registered folder, with the same custody
/// and refusal behavior whether the index is shared with agents or private.
async fn project_index_status(
    state: &Arc<super::State>,
    binding: airk_core::service::ProjectBinding,
    context: ReadAttemptContext,
) -> std::result::Result<Value, SelectionRead> {
    // An admitted pre-catalog owner can read its saved registration. A catalog
    // lookup that refuses must never fall through to the pre-catalog route.
    if state.catalog_gate.is_none() && state.legacy_connections {
        return registered_index_status(&state.control_root, binding, context).await;
    }
    let listing = super::evidence_read::listing_for_custody(state, &context, ReadAudience::Owner)
        .await
        .map_err(|error| from_evidence(&error))?;
    let (Some(index), Some(revision)) = (listing.folder_of(binding), listing.revision) else {
        return registered_index_status(&state.control_root, binding, context).await;
    };
    let member = owner_folder(&listing, index)?;
    let owner = super::evidence_read::custody(
        state,
        &context,
        None,
        ReadAudience::Owner,
        listing.namespace,
        revision,
    )
    .map_err(|error| from_evidence(&error))?;
    let identity = super::agent_plane::open_scope_identity(listing.namespace, revision, &[index])
        .map_err(SelectionRead::Failed)?;
    let (reader, _reading) = owner
        .reader(state, identity)
        .map_err(|error| from_evidence(&error))?;
    let (backend, registration) = open_folder_session(
        state,
        reader,
        listing.namespace,
        index,
        Some((member, ReadAudience::Owner)),
        airk_core::usage::ClientFamily::Cli,
    )
    .await?;
    read_status(backend, &state.control_root, registration.binding, context).await
}

/// The evidence executor's custody refusal in this module's form.
fn from_evidence(error: &airk_core::evidence_read::EvidenceReadError) -> SelectionRead {
    if let Some(retry_after_ms) = error.retry_after_ms.and_then(std::num::NonZeroU64::new) {
        SelectionRead::Retry(ManagementRetry {
            code: error.code.clone(),
            retry_after_ms,
        })
    } else if let Some(read) = ManagementRetry::for_catalog_read(&error.code) {
        SelectionRead::Retry(read)
    } else {
        setup_refusal(airk_core::scoped_reads::ScopeReadRefused.into())
    }
}

/// A resolved selection of one folder and the digest of the read's scope.
type Member = (
    airk_core::scoped_reads::MemberSelection,
    airk_core::identity::Sha256Digest,
);

/// One whole folder as its owner reads it.
fn owner_folder(
    listing: &airk_core::agent_scope::CatalogListing,
    index: airk_core::index_catalog::IndexId,
) -> std::result::Result<Member, SelectionRead> {
    use airk_kernel::location_resolution::{
        BaseChoice, Proofs, ReadSelection, Step, Target, Within,
    };
    let refused = || setup_refusal(airk_core::scoped_reads::ScopeReadRefused.into());
    let selection = ReadSelection {
        listing,
        base: &BaseChoice {
            folders: vec![index],
            groups: Vec::new(),
        },
        within: Within::default(),
        audience: ReadAudience::Owner,
        availability: None,
        request: &airk_core::location_selection::LocationRequest::default(),
        target: Target::Selection,
    };
    // Without a typed location nothing has to be proved.
    let Ok(Step::Done(resolution)) = selection.step(&Proofs::default()) else {
        return Err(refused());
    };
    let scope = resolution.scope.digest().map_err(SelectionRead::Failed)?;
    resolution
        .member(index)
        .map(|read| (read.base.clone(), scope))
        .ok_or_else(refused)
}

struct IndexStatusLease {
    state: Arc<super::State>,
    nonce: Incarnation,
}

impl Drop for IndexStatusLease {
    fn drop(&mut self) {
        super::revoke_scopes(
            &self.state,
            super::revoke_nonces_in_gate(self.state.catalog_gate.as_ref(), vec![self.nonce]),
        );
    }
}

/// An applying policy makes an authorized member temporarily unavailable.
/// The evidence executor only exposes the cause to the owner. A folder whose
/// last start gave no answer is named for the owner alone, already here: an
/// agent and a session without an audience keep the general refusal.
fn admission_failure(error: anyhow::Error, audience: Option<ReadAudience>) -> anyhow::Error {
    use airk_catalog_control::catalog_authority::PolicyApplying;
    use airk_core::service_resources::{FolderNotStarted, FolderStartsUsedUp};
    use airk_supervisor::project_supervisor::{LastStartUnanswered, ProjectStartUnanswered};
    if audience.is_some() && error.is::<PolicyApplying>() {
        return error.context(airk_core::catalog_management::FolderSaveReadPending);
    }
    if audience != Some(ReadAudience::Owner) {
        return error;
    }
    if error.is::<LastStartUnanswered>() {
        return error.context(FolderStartsUsedUp);
    }
    if error.is::<ProjectStartUnanswered>() {
        return error.context(FolderNotStarted);
    }
    error
}

/// The session itself, for a typed native read that is no MCP tool. `member`
/// is the executor's resolved selection of this folder with its scope digest,
/// and whom it was resolved for; without it the session reads every enabled
/// root less the agent denials.
pub(super) async fn open_folder_session(
    state: &Arc<super::State>,
    selection_ref: airk_core::scoped_reads::SelectionScopeRef,
    namespace: airk_core::identity::Incarnation,
    index_id: airk_core::index_catalog::IndexId,
    member: Option<(Member, ReadAudience)>,
    client: airk_core::usage::ClientFamily,
) -> std::result::Result<
    (
        Arc<airk_frontend::project_client::Backend>,
        airk_core::service::ProjectRegistration,
    ),
    SelectionRead,
> {
    let registration = selection_backing(
        &state.control_root,
        namespace,
        selection_ref.catalog_revision,
        index_id,
    )
    .await
    .map_err(setup_refusal)?;
    let (member, audience) = member.unzip();
    let request = airk_catalog_control::catalog_authority::OpenConnectRequest {
        selection_ref,
        namespace,
        index_id,
        member,
    };
    let owner = Arc::clone(state);
    let connect: airk_frontend::project_client::SelectionConnector = Arc::new(
        move |demand| -> airk_frontend::project_client::SelectionGrantFuture {
            let owner = Arc::clone(&owner);
            let request = request.clone();
            Box::pin(async move {
                #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
                super::evidence_read::delivery_gate::trace(format_args!(
                    "broker grant started {index_id}"
                ));
                let delivery = owner.management.connect_open(request, demand.clone()).await;
                use airk_supervisor::project_supervisor::ConnectionSetupPending as Pending;
                if let Err(error) = &delivery
                    && !matches!(
                        error.downcast_ref(),
                        Some(
                            Pending::ResidentCap { .. }
                                | Pending::ResidentTurn
                                | Pending::ResidentMemoryBudget
                                | Pending::ResidentMemoryReclaim
                        )
                    )
                {
                    demand.withdraw();
                }
                #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
                super::evidence_read::delivery_gate::trace(format_args!(
                    "broker grant returned {index_id} granted={}",
                    delivery.is_ok()
                ));
                delivery
                    .map_err(|error| admission_failure(error, audience))?
                    .take_in_process()
            })
        },
    );
    let inner = airk_frontend::project_client::selection_tools(
        state.control_root.clone(),
        registration.binding,
        airk_frontend::project_client::SelectionSession {
            log_setup_failure: setup_failure_log(state.log.clone()),
            window_selection: airk_core::service::WindowScopeSelection {
                namespace,
                expected_catalog_revision: selection_ref.catalog_revision,
                index_ids: vec![index_id],
                project_ids: Vec::new(),
            },
            scope_identity: selection_ref.scope_identity,
            index_id,
            connect,
        },
    )
    .map_err(SelectionRead::Failed)?;
    inner.client(client);
    Ok((inner, registration))
}

async fn selection_backing(
    control: &Path,
    namespace: airk_core::identity::Incarnation,
    catalog_revision: airk_core::index_catalog::CatalogRevision,
    index_id: airk_core::index_catalog::IndexId,
) -> Result<airk_core::service::ProjectRegistration> {
    use airk_core::{catalog_management::CatalogEntity, service::ControlMethod};
    let response = super::request(
        control,
        ControlMethod::CatalogDetail {
            entity: CatalogEntity::Index { id: index_id },
            expected_catalog_revision: Some(catalog_revision),
        },
    )
    .await?;
    checked_selection_backing(response, namespace, catalog_revision, index_id)
}

fn checked_selection_backing(
    response: ControlResponse,
    namespace: airk_core::identity::Incarnation,
    catalog_revision: airk_core::index_catalog::CatalogRevision,
    index_id: airk_core::index_catalog::IndexId,
) -> Result<airk_core::service::ProjectRegistration> {
    use airk_core::{
        catalog_management::CatalogItem, index_catalog::SourceImportState,
        scoped_reads::ScopeReadRefused,
    };
    let detail = match response {
        ControlResponse::CatalogDetail { detail, .. } => detail,
        ControlResponse::Retry(retry) if retry.code == "registry_busy" => {
            return Err(RegistrySetupBusy(retry.retry_after_ms).into());
        }
        ControlResponse::Failure { code } if code == "registry_busy" => {
            return Err(RegistrySetupBusy(REGISTRY_BUSY_RETRY_MS).into());
        }
        ControlResponse::Retry(retry)
            if retry.code == airk_core::catalog_management::CATALOG_SAVE_READ_CODE =>
        {
            return Err(airk_catalog_control::catalog_admission::CatalogAdmissionPending.into());
        }
        ControlResponse::Failure { code }
        | ControlResponse::Retry(ManagementRetry { code, .. })
            if code == airk_core::catalog_management::CatalogRevisionChanged::CODE =>
        {
            return Err(airk_catalog_control::catalog_coordinator::CatalogRevisionChanged.into());
        }
        _ => return Err(ScopeReadRefused.into()),
    };
    ensure!(
        detail.namespace == namespace && detail.revision == catalog_revision,
        ScopeReadRefused
    );
    let Some(CatalogItem::Index(index)) = detail.item else {
        return Err(ScopeReadRefused.into());
    };
    index.validate()?;
    ensure!(
        index.id == index_id
            && !index.tombstone
            && index.source_import == SourceImportState::Complete,
        ScopeReadRefused
    );
    Ok(index.backing)
}

/// Before a registration enters the catalog, status uses the saved project.
async fn registered_index_status(
    control: &Path,
    binding: airk_core::service::ProjectBinding,
    context: ReadAttemptContext,
) -> std::result::Result<Value, SelectionRead> {
    require_live(&context).map_err(SelectionRead::Failed)?;
    let project = airk_frontend::service_frontend::resolve_control(control, binding)
        .await
        .map_err(SelectionRead::Failed)?;
    let registration = project.registration;
    let client = airk_frontend::project_client::tools(project.control, registration.binding);
    client.client(airk_core::usage::ClientFamily::Cli);
    read_status(client, control, registration.binding, context).await
}

#[cfg(test)]
mod tests;
