// SPDX-License-Identifier: Apache-2.0
//! Window lifecycle and configured agent reads through the protected service pipe.
#![allow(dead_code)]
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    index_catalog::{CatalogRevision, IndexId, QueryProjectId},
    service::{ControlMethod, ControlResponse, WindowLease, WindowScopeSelection},
};
use airk_mcp::remote::{RemoteFuture, RemoteTools};
use anyhow::{Context, Result, bail, ensure};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

/// One open window of this test process, granted a scope.
#[derive(Clone)]
pub struct Window {
    pub window_id: Incarnation,
    pub lease: WindowLease,
    pub service_instance: Incarnation,
    pub selection: WindowScopeSelection,
    /// The current W4 grant's identity and catalog revision.
    pub scope_identity: Sha256Digest,
    pub catalog_revision: CatalogRevision,
    open_ttl_ms: u64,
    last_lease_ack: Arc<Mutex<Instant>>,
}

/// The lease is never printed.
impl std::fmt::Debug for Window {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Window")
            .field("window_id", &self.window_id)
            .field("service_instance", &self.service_instance)
            .field("selection", &self.selection)
            .field("scope_identity", &self.scope_identity)
            .field("catalog_revision", &self.catalog_revision)
            .finish_non_exhaustive()
    }
}

impl Window {
    /// The selection observation a read under the current grant reports.
    pub fn source(&self) -> airk_core::scoped_reads::ScopeSelectionObservation {
        airk_core::scoped_reads::ScopeSelectionObservation {
            owner: airk_core::scoped_reads::SelectionOwnerKind::Window,
            scope_identity: self.scope_identity,
            catalog_revision: self.catalog_revision,
        }
    }
}

pub async fn clock(control: &Path) -> Result<airk_core::service::CatalogClock> {
    let health = super::registry::request(control, ControlMethod::Health)
        .await
        .context("Health request")?;
    let ControlResponse::Health { observation } = health else {
        bail!(
            "service health unavailable: {}",
            serde_json::to_string(&health)?
        );
    };
    observation
        .catalog_clock
        .context("service has no catalog clock")
}

pub async fn open_window(
    control: &Path,
    label: &str,
    index_ids: Vec<IndexId>,
    project_ids: Vec<QueryProjectId>,
) -> Result<Window> {
    let clock = clock(control)
        .await
        .context("window open: reading the service catalog clock (Health)")?;
    open_window_for(
        control,
        label,
        WindowScopeSelection {
            namespace: clock.namespace,
            expected_catalog_revision: clock.revision,
            index_ids,
            project_ids,
        },
    )
    .await
}

pub async fn open_window_for(
    control: &Path,
    label: &str,
    selection: WindowScopeSelection,
) -> Result<Window> {
    let opened = super::registry::request(
        control,
        ControlMethod::WindowOpen {
            label: label.into(),
            owner_pid: std::process::id(),
        },
    )
    .await
    .context("window open: W1 WindowOpen request")?;
    let ControlResponse::WindowOpened {
        window_id,
        lease,
        service_instance,
        ttl_ms,
    } = opened
    else {
        bail!("window did not open: {}", serde_json::to_string(&opened)?);
    };
    let mut window = Window {
        window_id,
        lease,
        service_instance,
        scope_identity: Sha256Digest::from_bytes([0; 32]),
        catalog_revision: selection.expected_catalog_revision,
        selection,
        open_ttl_ms: ttl_ms,
        last_lease_ack: Arc::new(Mutex::new(Instant::now())),
    };
    if let Err(error) = grant(control, &mut window).await {
        close_window(control, &window).await?;
        return Err(
            error.context("window open: W4 WindowScopeGrant at the observed catalog revision")
        );
    }
    Ok(window)
}

/// W4 again at the service's current catalog revision (after a catalog
/// mutation the previous grant no longer reads). A grant already at the
/// current revision is kept, so consecutive reads share one grant. A refused
/// grant leaves the window and its previous grant unchanged, on the service
/// and here.
pub async fn regrant(control: &Path, window: &mut Window) -> Result<()> {
    let clock = clock(control).await?;
    if clock.namespace == window.selection.namespace && clock.revision == window.catalog_revision {
        return Ok(());
    }
    let mut next = window.clone();
    next.selection.namespace = clock.namespace;
    next.selection.expected_catalog_revision = clock.revision;
    grant(control, &mut next).await?;
    *window = next;
    Ok(())
}

async fn grant(control: &Path, window: &mut Window) -> Result<()> {
    let granted = super::registry::request_for_instance(
        control,
        ControlMethod::WindowScopeGrant {
            window_id: window.window_id,
            lease: window.lease.clone(),
            selection: window.selection.clone(),
        },
        window.service_instance,
    )
    .await?;
    let ControlResponse::WindowScopeGranted {
        scope_identity,
        catalog_revision,
        ..
    } = granted
    else {
        bail!(
            "window scope was not granted: {}",
            serde_json::to_string(&granted)?
        );
    };
    window.scope_identity = scope_identity;
    window.catalog_revision = catalog_revision;
    *window.last_lease_ack.lock().unwrap() = Instant::now();
    Ok(())
}

/// W2: keep the window alive between reads, as an editor session does.
pub async fn renew(control: &Path, window: &Window) -> Result<()> {
    if let Some(code) = renew_window(control, window, "fixed_reader").await? {
        bail!("window was not renewed: {code}");
    }
    Ok(())
}

/// Keep the exact fixture lease while waiting for external work or comparing
/// two transports. W2 cannot replace a Window or refresh a fenced W4 grant.
pub async fn while_owned<T>(
    control: &Path,
    window: &Window,
    work: impl std::future::Future<Output = Result<T>>,
) -> Result<T> {
    let cadence = std::time::Duration::from_millis((window.open_ttl_ms / 3).max(1));
    renew_during(cadence, work, || async {
        if let Some(code) = renew_window(control, window, "lease_owner").await? {
            bail!("fixture lease owner lost its Window: {code}");
        }
        Ok(())
    })
    .await
}

pub(crate) async fn renew_during<T, R: std::future::Future<Output = Result<()>>>(
    cadence: std::time::Duration,
    work: impl std::future::Future<Output = Result<T>>,
    mut renew: impl FnMut() -> R,
) -> Result<T> {
    let start = tokio::time::Instant::now();
    let mut ticks = tokio::time::interval_at(start + cadence, cadence);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let (done, mut finished) = tokio::sync::oneshot::channel();
    let owned = async {
        loop {
            tokio::select! {
                biased;
                _ = &mut finished => return Ok::<(), anyhow::Error>(()),
                _ = ticks.tick() => renew().await?,
            }
        }
    };
    let foreground = async {
        let result = work.await;
        let _ = done.send(());
        // Keep polling any W2 already submitted before returning its result.
        Ok(result)
    };
    let (result, ()) = tokio::try_join!(foreground, owned)?;
    result
}

/// A session can open a new Window after close, expiry or service replacement.
/// Transport failures and other refusals must reach the caller.
pub async fn renew_if_known(control: &Path, window: &Window) -> Result<bool> {
    Ok(renew_window(control, window, "cached_session")
        .await?
        .is_none())
}

/// Return the closed Window's native code so a fixed reader can report it
/// while a session can acquire a new Window on the current service.
async fn renew_window(control: &Path, window: &Window, purpose: &str) -> Result<Option<String>> {
    let started = Instant::now();
    let last_ack = *window.last_lease_ack.lock().unwrap();
    let renewed = super::registry::request_for_instance(
        control,
        ControlMethod::WindowRenew {
            connection_class: None,
            window_id: window.window_id,
            lease: window.lease.clone(),
        },
        window.service_instance,
    )
    .await;
    let reason = match &renewed {
        Ok(ControlResponse::WindowRenewed { .. }) => {
            *window.last_lease_ack.lock().unwrap() = Instant::now();
            return Ok(None);
        }
        Ok(reply @ (ControlResponse::Failure { .. } | ControlResponse::Retry(_))) => {
            serde_json::to_value(reply)?
        }
        Ok(reply) => serde_json::json!({"status":"unexpected_response",
            "response_status":serde_json::to_value(reply)?["status"]}),
        Err(error) => serde_json::json!({"status":"transport_error",
            "detail":format!("{error:#}").replace(window.lease.as_str(), "[redacted]")}),
    };
    let request_elapsed_ms = started.elapsed().as_millis();
    // A new service has no record of the old service's Windows. Observe the
    // answering installation once, after W2, without changing the W2 result.
    let mut receipt = serde_json::json!({
        "window_id":window.window_id, "service_instance_at_open":window.service_instance,
        "catalog_revision":window.catalog_revision, "pid":std::process::id(),
        "test_thread":std::thread::current().name(),
        "observed_unix_ms":SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis(),
        "open_ttl_ms":window.open_ttl_ms, "renewal_purpose":purpose,
        "ms_since_fixture_lease_ack_at_start":started.saturating_duration_since(last_ack).as_millis(),
        "request_elapsed_ms":request_elapsed_ms, "reason":reason
    });
    if matches!(&renewed, Ok(ControlResponse::Failure { code }) if matches!(code.as_str(), "window_unknown" | "service_instance_changed"))
    {
        receipt["service_instance_after_refusal"] =
            match super::registry::request(control, ControlMethod::Health).await {
                Ok(ControlResponse::Health { observation }) => {
                    serde_json::json!(observation.instance)
                }
                _ => serde_json::Value::Null,
            };
    }
    let path = renewal_receipt_directory(window)?.join(format!(
        "{}.json",
        airk_kernel::service_broker::new_instance_id()?
    ));
    std::fs::create_dir_all(path.parent().context("renewal receipt directory missing")?)
        .and_then(|()| std::fs::write(&path, receipt.to_string()))
        .with_context(|| {
            format!(
                "could not save failed Window renewal {reason} to {}",
                path.display()
            )
        })?;
    eprintln!("Window renewal {reason} (receipt {})", path.display());
    match renewed {
        Ok(ControlResponse::Failure { code })
            if matches!(code.as_str(), "window_unknown" | "service_instance_changed") =>
        {
            Ok(Some(code))
        }
        Err(error) => Err(error),
        _ => bail!("window was not renewed: {reason}"),
    }
}

/// Failure receipts survive private installation and source fixture teardown.
pub fn renewal_receipt_directory(window: &Window) -> Result<PathBuf> {
    Ok(super::combined_read_output_root()?
        .join("window-renewals")
        .join(window.window_id.to_string()))
}

pub async fn close_window(control: &Path, window: &Window) -> Result<()> {
    let closed = super::registry::request_for_instance(
        control,
        ControlMethod::WindowClose {
            window_id: window.window_id,
            lease: window.lease.clone(),
        },
        window.service_instance,
    )
    .await?;
    ensure!(
        matches!(closed, ControlResponse::WindowClosed {}),
        "window was not closed: {}",
        serde_json::to_string(&closed)?
    );
    Ok(())
}

pub struct PipeTools {
    control: PathBuf,
    scope: IndexId,
}

impl PipeTools {
    pub fn open(control: &Path, scope: IndexId) -> Arc<Self> {
        Arc::new(Self {
            control: control.into(),
            scope,
        })
    }

    async fn forward(
        &self,
        tool: String,
        arguments: serde_json::Map<String, serde_json::Value>,
    ) -> Result<serde_json::Value> {
        let response = super::registry::request(
            &self.control,
            ControlMethod::AgentTool {
                read_attempt: super::registry::read_attempt(
                    Instant::now() + airk_core::read_attempt::read_budget_for_tool(&tool),
                )?,
                name: tool,
                arguments,
                scope: Some(self.scope.to_string()),
                workspace: None,
                usage_client: airk_core::usage::ClientFamily::Unknown,
            },
        )
        .await?;
        match response {
            ControlResponse::ToolResult { result } => Ok(result),
            other => bail!(
                "pipe read refused before a result: {}",
                serde_json::to_string(&other)?
            ),
        }
    }
}
impl RemoteTools for PipeTools {
    fn call(
        &self,
        tool: String,
        arguments: serde_json::Map<String, serde_json::Value>,
    ) -> RemoteFuture<'_> {
        // No caller read allowance, so the
        // service owns the read's lifetime and retry credit.
        Box::pin(self.forward(tool, arguments))
    }
    fn close(&self) {}
}
