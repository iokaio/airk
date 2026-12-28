// SPDX-License-Identifier: Apache-2.0
//! Internal native routing for local operator reads and inspection.
use crate::IndexStatusReader;
use airk_core::usage::ClientFamily;
use airk_kernel::Kernel;
use rmcp::model::CallToolResult;

pub use airk_core::native_reads::{NativeRead, SettingsView};

fn scoped_metadata_view(
    view: SettingsView,
) -> Option<airk_kernel::scoped_reads::ScopedIndexMetadataView> {
    use airk_kernel::scoped_reads::ScopedIndexMetadataView as Scoped;
    Some(match view {
        SettingsView::ExtractionPolicy => Scoped::ExtractionPolicy,
        SettingsView::Roots => Scoped::Roots,
        SettingsView::ScanLimits => Scoped::ScanLimits,
        SettingsView::QuotaPolicy | SettingsView::QuotaStatus => return None,
    })
}

/// Let a read that follows a finished refresh start when the service has told
/// this worker about it, so that the reply can date the folder by it. The wait
/// comes before admission and holds nothing. It ends after 3 seconds, at half
/// of the time left for the read, and when the caller goes away. The read then
/// runs as it is and says what it knows.
async fn until_refresh_known(
    known: impl Fn() -> bool,
    deadline: std::time::Instant,
    canceled: Option<&tokio_util::sync::CancellationToken>,
) {
    const PAUSE: std::time::Duration = std::time::Duration::from_millis(50);
    const LIMIT: std::time::Duration = std::time::Duration::from_secs(3);
    let left = deadline.saturating_duration_since(std::time::Instant::now());
    let end = tokio::time::Instant::now() + LIMIT.min(left / 2);
    while !known() {
        let now = tokio::time::Instant::now();
        if now >= end {
            return;
        }
        tokio::select! {
            () = tokio::time::sleep_until(end.min(now + PAUSE)) => {}
            () = async {
                match canceled {
                    Some(canceled) => canceled.cancelled().await,
                    None => std::future::pending().await,
                }
            } => return,
        }
    }
}

pub struct LocalTools {
    kernel: Kernel,
    family: ClientFamily,
    owns_admission: bool,
    responses: std::sync::Arc<crate::response::Session>,
    admission: crate::execution::Admission,
    direct_server: IndexStatusReader,
}

impl LocalTools {
    pub async fn new(kernel: Kernel) -> anyhow::Result<Self> {
        Self::with_client(kernel, ClientFamily::Cli).await
    }

    pub async fn with_client(kernel: Kernel, client: ClientFamily) -> anyhow::Result<Self> {
        let admission = crate::execution::Admission::for_kernel(&kernel);
        Self::with_admission(kernel, client, admission, true).await
    }

    async fn with_admission(
        kernel: Kernel,
        family: ClientFamily,
        admission: crate::execution::Admission,
        owns_admission: bool,
    ) -> anyhow::Result<Self> {
        let mut direct_server = IndexStatusReader::new(kernel.clone());
        direct_server.admission = admission.clone();
        let responses = direct_server.responses.clone();
        Ok(Self {
            kernel,
            family,
            owns_admission,
            responses,
            admission,
            direct_server,
        })
    }

    /// A direct client owns its response observations, while native work still
    /// shares the owning worker's finite admission budget.
    pub async fn session(&self) -> anyhow::Result<Self> {
        self.session_with_client(self.family).await
    }
    pub async fn session_with_client(&self, client: ClientFamily) -> anyhow::Result<Self> {
        Self::with_admission(self.kernel.clone(), client, self.admission.clone(), false).await
    }

    /// Separate native session under an in-memory W4/A2 selection's frozen
    /// read authority; shares only admission.
    pub async fn selection_session(
        &self,
        authority: airk_kernel::scoped_reads::SelectionReadAuthority,
    ) -> anyhow::Result<Self> {
        self.selection_session_with_client(authority, self.family)
            .await
    }
    pub async fn selection_session_with_client(
        &self,
        authority: airk_kernel::scoped_reads::SelectionReadAuthority,
        client: ClientFamily,
    ) -> anyhow::Result<Self> {
        let kernel = self.kernel.with_selection_reads(authority)?;
        Self::with_admission(kernel, client, self.admission.clone(), false).await
    }
    /// U105: the same restricted session under an open agent read's
    /// whole-index authority; the observation names the agent selection.
    pub async fn open_session_with_client(
        &self,
        authority: airk_kernel::scoped_reads::OpenReadAuthority,
        client: ClientFamily,
    ) -> anyhow::Result<Self> {
        let kernel = self.kernel.with_open_reads(authority)?;
        Self::with_admission(kernel, client, self.admission.clone(), false).await
    }
    pub fn revoke_scoped_reads(&self) {
        self.kernel.revoke_scoped_reads();
    }
    /// In-process fence handle for the owning native worker; no transport authority.
    pub fn scoped_read_revocation_handle(&self) -> Kernel {
        self.kernel.clone()
    }

    /// Read the worker's index status directly under the original attempt.
    pub async fn index_status(
        &self,
        arguments: serde_json::Map<String, serde_json::Value>,
        context: Option<crate::read_attempt::ReadAttemptContext>,
    ) -> anyhow::Result<CallToolResult> {
        let args = serde_json::from_value(serde_json::Value::Object(arguments))?;
        let mut server = self.direct_server.clone();
        server.read_attempt = context.map(|context| {
            if context.uses_remote_admission() {
                context
            } else {
                context.execution_child()
            }
        });
        let mut result = server.status(args).await;
        // Preserve the existing private worker reply envelope.
        result.result_type = None;
        Ok(result)
    }

    pub async fn read_native(
        &self,
        request: NativeRead,
        project: airk_core::service::ProjectBinding,
    ) -> anyhow::Result<serde_json::Value> {
        self.read_native_inner(request, project, None).await
    }

    pub async fn read_native_with_context(
        &self,
        request: NativeRead,
        project: airk_core::service::ProjectBinding,
        context: crate::read_attempt::ReadAttemptContext,
    ) -> anyhow::Result<serde_json::Value> {
        self.read_native_inner(request, project, Some(context))
            .await
    }

    async fn read_native_inner(
        &self,
        request: NativeRead,
        project: airk_core::service::ProjectBinding,
        context: Option<crate::read_attempt::ReadAttemptContext>,
    ) -> anyhow::Result<serde_json::Value> {
        let native_deadline = context
            .as_ref()
            .and_then(|context| context.native_retry_deadline())
            .unwrap_or_else(|| std::time::Instant::now() + std::time::Duration::from_secs(5));
        let lifetime_guard = context
            .as_ref()
            .and_then(|context| context.lifetime_guard());
        // Every read below ends its short waits with this attempt.
        let reader =
            crate::read_attempt::ReadAttemptContext::waiting(context.as_ref(), &self.kernel);
        let scoped = self
            .kernel
            .scoped_read_fingerprint()
            .map_err(|error| self.kernel.observe_scoped_error(error))?
            .is_some();
        if let NativeRead::EvidenceRead(member) = request {
            if !scoped {
                return Err(airk_core::scoped_reads::ScopeReadRefused.into());
            }
            let deadline = context
                .as_ref()
                .map_or(native_deadline, |context| context.deadline());
            if let Some(refresh) = &member.refresh {
                let job = refresh.job_id;
                until_refresh_known(
                    || match self.kernel.scoped_read_fingerprint() {
                        Ok(_) => self.kernel.knows_refresh(job),
                        // Access is lost. The read itself says so.
                        Err(_) => true,
                    },
                    deadline,
                    context.as_ref().map(|context| context.cancellation()),
                )
                .await;
            }
            let permit = self
                .admission
                .admit_read(true, context.as_ref())
                .await
                .map_err(|_| {
                    self.kernel
                        .observe_scoped_error(anyhow::anyhow!("native read admission unavailable"))
                })?;
            let kernel = self.kernel.clone();
            let result = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                let _lifetime_guard = lifetime_guard;
                let settings = crate::assist_scope(&kernel);
                let reply = airk_kernel::with_assist(settings, || {
                    reader.scoped_evidence_member(project, &member, deadline)
                })?;
                Ok::<_, anyhow::Error>(serde_json::to_value(reply)?)
            })
            .await
            .map_err(|error| self.kernel.observe_scoped_error(error.into()))?
            .map_err(|error| self.kernel.observe_scoped_error(error))?;
            self.kernel
                .scoped_read_fingerprint()
                .map_err(|error| self.kernel.observe_scoped_error(error))?;
            return Ok(result);
        }
        if let NativeRead::LocationTree(member) = request {
            if !scoped {
                return Err(airk_core::scoped_reads::ScopeReadRefused.into());
            }
            let permit = self
                .admission
                .admit_read(true, context.as_ref())
                .await
                .map_err(|_| {
                    self.kernel
                        .observe_scoped_error(anyhow::anyhow!("native read admission unavailable"))
                })?;
            let deadline = context
                .as_ref()
                .map_or(native_deadline, |context| context.deadline());
            let result = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                let _lifetime_guard = lifetime_guard;
                let reply = reader.scoped_location_tree(project, &member, deadline)?;
                Ok::<_, anyhow::Error>(serde_json::to_value(reply)?)
            })
            .await
            .map_err(|error| self.kernel.observe_scoped_error(error.into()))?
            .map_err(|error| self.kernel.observe_scoped_error(error))?;
            self.kernel
                .scoped_read_fingerprint()
                .map_err(|error| self.kernel.observe_scoped_error(error))?;
            return Ok(result);
        }
        if let NativeRead::SourceProjection { publication } = &request {
            if !scoped {
                return Err(airk_core::scoped_reads::ScopeReadRefused.into());
            }
            let permit = self
                .admission
                .admit_read(true, context.as_ref())
                .await
                .map_err(|_| {
                    self.kernel
                        .observe_scoped_error(anyhow::anyhow!("native read admission unavailable"))
                })?;
            let publication = *publication;
            // One exact retained publication observation. This does not probe
            // current source roots, reread configuration or repeat evidence.
            let result = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                let _lifetime_guard = lifetime_guard;
                serde_json::to_value(reader.scoped_source_projection(project, publication)?)
                    .map_err(anyhow::Error::from)
            })
            .await
            .map_err(|error| self.kernel.observe_scoped_error(error.into()))?
            .map_err(|error| self.kernel.observe_scoped_error(error))?;
            self.kernel
                .scoped_read_fingerprint()
                .map_err(|error| self.kernel.observe_scoped_error(error))?;
            return Ok(result);
        }
        if let NativeRead::VerifyProjection {
            value,
            controls,
            allocation,
            receipt_bytes_budget,
        } = &request
        {
            if !scoped {
                return Err(airk_core::scoped_reads::ScopeReadRefused.into());
            }
            // Source checking is one dispatched observation. In particular,
            // never replay it through the settings reader's contention loop.
            let permit = self
                .admission
                .admit_read(true, context.as_ref())
                .await
                .map_err(|_| {
                    self.kernel
                        .observe_scoped_error(anyhow::anyhow!("native read admission unavailable"))
                })?;
            let value = value.clone();
            let controls = *controls;
            let mut allocation = *allocation;
            let request_deadline = if allocation.is_some_and(|share| {
                share.deadline_ms
                    == airk_core::verification::VerificationAllocation::REQUEST_DEADLINE
            }) {
                let context = context
                    .as_ref()
                    .ok_or(airk_core::scoped_reads::ScopeReadRefused)?;
                Some(context.deadline())
            } else {
                if let (Some(context), Some(allocation)) = (&context, &mut allocation) {
                    allocation.deadline_ms = allocation.deadline_ms.min(
                        context
                            .deadline()
                            .saturating_duration_since(std::time::Instant::now())
                            .as_millis() as u64,
                    );
                }
                None
            };
            let receipt_bytes_budget = *receipt_bytes_budget;
            let result = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                let _lifetime_guard = lifetime_guard;
                reader.verify_scoped_projection_budgeted(
                    project,
                    value,
                    controls,
                    allocation,
                    receipt_bytes_budget,
                    request_deadline,
                )
            })
            .await
            .map_err(|error| self.kernel.observe_scoped_error(error.into()))?
            .map_err(|error| self.kernel.observe_scoped_error(error))?;
            self.kernel
                .scoped_read_fingerprint()
                .map_err(|error| self.kernel.observe_scoped_error(error))?;
            return Ok(result);
        }
        if scoped {
            // InputFile validation opens caller-selected paths and quota is shared
            // across collections. Current-index grants cover neither operation.
            if !matches!(&request,NativeRead::Settings {view,..} if scoped_metadata_view(*view).is_some())
            {
                return Err(self
                    .kernel
                    .observe_scoped_error(airk_core::scoped_reads::ScopeReadRefused.into()));
            }
        }
        let permit = self
            .admission
            .admit_read(true, context.as_ref())
            .await
            .map_err(|_| {
                self.kernel
                    .observe_scoped_error(anyhow::anyhow!("native read admission unavailable"))
            })?;
        let permit = std::sync::Arc::new(permit);
        let selected_once = context.is_some();
        let deadline = context.as_ref().map_or(native_deadline, |context| {
            native_deadline.min(context.deadline())
        });
        let kernel = match &context {
            Some(context) => {
                crate::execution::select_read_snapshot(&self.kernel, permit.clone(), Some(context))
                    .await
                    .map_err(|error| self.kernel.observe_scoped_error(error))?
            }
            None => self.kernel.clone(),
        };
        if let Some(context) = &context {
            context.mark_handler_started();
        }
        let result = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let _lifetime_guard = lifetime_guard;
            retry_native_read(deadline, !selected_once, || {
                let kernel = if selected_once {
                    kernel.clone()
                } else {
                    kernel.refresh_service_snapshot()?
                };
                if kernel.scoped_read_fingerprint()?.is_some() {
                    let NativeRead::Settings {
                        view,
                        cursor,
                        max_bytes,
                    } = request.clone()
                    else {
                        return Err(airk_core::scoped_reads::ScopeReadRefused.into());
                    };
                    let metadata = kernel.scoped_index_metadata(
                        project,
                        scoped_metadata_view(view)
                            .ok_or(airk_core::scoped_reads::ScopeReadRefused)?,
                    )?;
                    return Ok(serde_json::to_value(airk_kernel::usage_page::scoped_page(
                        kernel.attach_rebuild_observation(
                            serde_json::json!({"project":project,"value":metadata.value}),
                        )?,
                        cursor.as_deref(),
                        max_bytes,
                        metadata.observation,
                        metadata.publication,
                    )?)?);
                }
                match kernel.prepare_native_read(request.clone())? {
                    NativeRead::PrepareInputFile {
                        path,
                        max_source_bytes,
                    } => Ok(serde_json::to_value(kernel.prepare_source_input(
                        std::path::Path::new(&path),
                        max_source_bytes,
                    )?)?),
                    NativeRead::LocationTree(_)
                    | NativeRead::EvidenceRead(_)
                    | NativeRead::VerifyProjection { .. }
                    | NativeRead::SourceProjection { .. } => {
                        anyhow::bail!("verification requires its scoped single-dispatch owner")
                    }
                    NativeRead::ValidateSettingsFile { .. } => {
                        anyhow::bail!("native file intent was not prepared")
                    }
                    NativeRead::ValidateSettings {
                        view,
                        input,
                        cursor,
                        max_bytes,
                    } => {
                        let value = match view {
                            SettingsView::ExtractionPolicy => {
                                let policy = serde_json::from_slice(
                                    &airk_kernel::service_configuration::verified_input(
                                        &input,
                                        131_072,
                                        &kernel.remembered_folders(),
                                    )?,
                                )?;
                                serde_json::to_value(kernel.validate_extraction_policy(&policy)?)?
                            }
                            SettingsView::ScanLimits => {
                                let limits: airk_kernel::limits::ScanLimits =
                                    serde_json::from_slice(
                                        &airk_kernel::service_configuration::verified_input(
                                            &input,
                                            65_536,
                                            &kernel.remembered_folders(),
                                        )?,
                                    )?;
                                limits.validate()?;
                                serde_json::to_value(limits)?
                            }
                            SettingsView::QuotaPolicy => {
                                let policy: airk_kernel::storage::QuotaPolicy =
                                    serde_json::from_slice(
                                        &airk_kernel::service_configuration::verified_input(
                                            &input,
                                            16_384,
                                            &kernel.remembered_folders(),
                                        )?,
                                    )?;
                                policy.validate()?;
                                serde_json::to_value(policy)?
                            }
                            _ => {
                                anyhow::bail!("settings view does not accept validation input")
                            }
                        };
                        Ok(serde_json::to_value(airk_kernel::usage_page::page(
                            kernel.attach_rebuild_observation(
                                serde_json::json!({"project":project,"value":value}),
                            )?,
                            cursor.as_deref(),
                            max_bytes,
                        )?)?)
                    }
                    NativeRead::RetentionMigrationPreview { target } => Ok(serde_json::to_value(
                        kernel.preview_retained_migration(target)?,
                    )?),
                    NativeRead::Settings {
                        view,
                        cursor,
                        max_bytes,
                    } => {
                        let value = match view {
                            SettingsView::ExtractionPolicy => {
                                serde_json::to_value(kernel.extraction_policy()?)?
                            }
                            SettingsView::Roots => serde_json::to_value(kernel.roots()?)?,
                            SettingsView::ScanLimits => {
                                serde_json::to_value(kernel.describe_scan_limits()?)?
                            }
                            SettingsView::QuotaPolicy => {
                                serde_json::to_value(kernel.quota_policy()?)?
                            }
                            SettingsView::QuotaStatus => {
                                serde_json::to_value(kernel.quota_status()?)?
                            }
                        };
                        Ok(serde_json::to_value(airk_kernel::usage_page::page(
                            kernel.attach_rebuild_observation(
                                serde_json::json!({"project":project,"value":value}),
                            )?,
                            cursor.as_deref(),
                            max_bytes,
                        )?)?)
                    }
                }
            })
        })
        .await
        .map_err(|error| self.kernel.observe_scoped_error(error.into()))?
        .map_err(|error| self.kernel.observe_scoped_error(error))?;
        self.kernel
            .scoped_read_fingerprint()
            .map_err(|error| self.kernel.observe_scoped_error(error))?;
        Ok(result)
    }

    pub fn status_receipt(&self) -> crate::response::StatusReceipt {
        self.responses.receipt()
    }

    pub fn restore_status_receipt(&self, receipt: crate::response::StatusReceipt) {
        self.responses.restore(receipt);
    }

    pub async fn close(&mut self) -> anyhow::Result<()> {
        // The project owner drains global admission after all client sessions;
        // closing one client must not close admission for independent clients.
        if self.owns_admission {
            self.admission.shutdown().await;
        }
        Ok(())
    }
}

#[cfg(test)]
mod native_scoped_settings_tests;

/// Native settings/report reads use the same typed contention contract as MCP
/// evidence reads. Keep the original request/cursor and one bounded deadline.
fn retry_native_read<T>(
    deadline: std::time::Instant,
    retry_selection: bool,
    mut read: impl FnMut() -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    loop {
        match read() {
            Err(error) => {
                if !retry_selection
                    && error.is::<airk_kernel::retrieval_retry::SelectionReadAdmissionContention>()
                {
                    return Err(error);
                }
                let Some(hint) = airk_kernel::retrieval_retry::read_retry_hint(&error) else {
                    return Err(error);
                };
                let delay = std::time::Duration::from_millis(u64::from(hint.retry_after_ms));
                if std::time::Instant::now() + delay >= deadline {
                    return Err(error);
                }
                std::thread::sleep(delay);
            }
            result => return result,
        }
    }
}

#[cfg(test)]
mod rebuild_parity_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// How often the wait asked, and how long it took.
    async fn waited(
        known_after: usize,
        time: std::time::Duration,
        canceled: Option<&tokio_util::sync::CancellationToken>,
    ) -> (usize, std::time::Duration) {
        let asked = std::cell::Cell::new(0);
        let start = tokio::time::Instant::now();
        let known = || {
            asked.set(asked.get() + 1);
            asked.get() > known_after
        };
        until_refresh_known(known, std::time::Instant::now() + time, canceled).await;
        (asked.get(), start.elapsed())
    }

    #[tokio::test(start_paused = true)]
    async fn a_read_after_a_refresh_waits_only_until_the_worker_knows_it() {
        use std::time::Duration;
        let minute = Duration::from_secs(60);
        assert_eq!(waited(0, minute, None).await, (1, Duration::ZERO));
        assert_eq!(
            waited(2, minute, None).await,
            (3, Duration::from_millis(100))
        );
        // No sample arrives: the read runs with most of its time left.
        assert_eq!(
            waited(usize::MAX, minute, None).await.1,
            Duration::from_secs(3)
        );
        assert!(waited(usize::MAX, Duration::from_secs(2), None).await.1 <= Duration::from_secs(1));
        assert_eq!(
            waited(usize::MAX, Duration::ZERO, None).await.1,
            Duration::ZERO
        );
        // Less than one pause is left: the wait ends with its allowance.
        let short = waited(usize::MAX, Duration::from_millis(20), None).await;
        assert!(short.1 <= Duration::from_millis(10), "{short:?}");
        let rest = waited(usize::MAX, Duration::from_millis(140), None).await;
        assert!(rest.1 <= Duration::from_millis(70), "{rest:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn the_wait_for_a_refresh_ends_with_its_caller() {
        let canceled = tokio_util::sync::CancellationToken::new();
        let caller = canceled.clone();
        let minute = std::time::Duration::from_secs(60);
        let gone = std::time::Duration::from_millis(120);
        let (wait, ()) = tokio::join!(waited(usize::MAX, minute, Some(&canceled)), async {
            tokio::time::sleep(gone).await;
            caller.cancel();
        });
        assert_eq!(wait.1, gone);
        // Also within the last, shorter pause.
        let canceled = tokio_util::sync::CancellationToken::new();
        let (wait, ()) = tokio::join!(
            waited(
                usize::MAX,
                std::time::Duration::from_millis(60),
                Some(&canceled)
            ),
            async {
                tokio::time::sleep(std::time::Duration::from_millis(4)).await;
                canceled.cancel();
            }
        );
        assert_eq!(wait.1, std::time::Duration::from_millis(4));
    }

    #[test]
    fn native_read_retries_only_typed_contention_with_one_deadline() {
        use std::time::{Duration, Instant};
        let mut attempts = 0;
        let value = retry_native_read(Instant::now() + Duration::from_secs(1), true, || {
            attempts += 1;
            if attempts == 1 {
                Err(anyhow::anyhow!("publication applying")
                    .context(airk_kernel::CurrentGateContention::Applying))
            } else {
                Ok(42)
            }
        })
        .unwrap();
        assert_eq!((value, attempts), (42, 2));
        attempts = 0;
        let result: anyhow::Result<()> =
            retry_native_read(Instant::now() + Duration::from_secs(1), true, || {
                attempts += 1;
                anyhow::bail!("invalid retained evidence")
            });
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("invalid retained evidence")
        );
        assert_eq!(attempts, 1);
        attempts = 0;
        let result: anyhow::Result<()> = retry_native_read(Instant::now(), true, || {
            attempts += 1;
            Err(anyhow::anyhow!("publication applying")
                .context(airk_kernel::CurrentGateContention::Applying))
        });
        assert!(result.is_err());
        assert_eq!(attempts, 1);
    }
}
