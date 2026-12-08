// SPDX-License-Identifier: Apache-2.0
//! Canonical Workbench W4 grant matching for the command-line owners.
use airk_core::{
    combined_reads::SelectedScopeObservation, identity::Sha256Digest,
    scoped_reads::SelectionOwnerKind, service::WindowScopeSelection,
};
use std::collections::BTreeSet;

#[derive(Clone)]
pub(crate) struct GrantedScope {
    pub selection: WindowScopeSelection,
    pub identity: Sha256Digest,
}

impl GrantedScope {
    pub(crate) fn matches(&self, observation: &SelectedScopeObservation) -> bool {
        fn same_set<T: Copy + Ord>(a: &[T], b: &[T]) -> bool {
            a.len() == b.len()
                && a.iter().copied().collect::<BTreeSet<_>>() == b.iter().copied().collect()
        }
        observation.selection.owner == SelectionOwnerKind::Window
            && observation.selection.scope_identity == self.identity
            && observation.selection.catalog_revision == self.selection.expected_catalog_revision
            && same_set(&observation.index_ids, &self.selection.index_ids)
            && same_set(&observation.project_ids, &self.selection.project_ids)
    }
}

/// W2 runs on its own connection while the owner can be blocked on M3,
/// the host pipe, or the terminal. Dropping the owner settles this writer
/// before W3. A refusal is retained for the foreground owner to disclose.
pub(crate) struct WindowRenewal {
    wake: std::sync::mpsc::Sender<RenewalWake>,
    thread: Option<std::thread::JoinHandle<()>>,
    failure: std::sync::Arc<std::sync::Mutex<Option<crate::contract::ErrorLine>>>,
}

enum RenewalWake {
    Stop,
    #[cfg(test)]
    Tick,
}

impl WindowRenewal {
    pub(crate) fn start(
        root: &std::path::Path,
        instance: airk_core::identity::Incarnation,
        window_id: airk_core::identity::Incarnation,
        lease: &airk_core::service::WindowLease,
        ttl_ms: u64,
    ) -> Result<Self, crate::contract::ErrorLine> {
        let root = root.to_owned();
        Self::with_request(window_id, lease.clone(), ttl_ms, move |method| {
            crate::service::request_fenced(&root, method, env!("CARGO_PKG_VERSION"), Some(instance))
        })
    }

    fn with_request(
        window_id: airk_core::identity::Incarnation,
        lease: airk_core::service::WindowLease,
        ttl_ms: u64,
        request: impl Fn(
            airk_core::service::ControlMethod,
        )
            -> Result<airk_core::service::ControlResponse, crate::contract::ErrorLine>
        + Send
        + 'static,
    ) -> Result<Self, crate::contract::ErrorLine> {
        use airk_core::service::{ControlMethod, ControlResponse};
        use std::sync::{Arc, Mutex, mpsc};
        let (wake, ticks) = mpsc::channel();
        let failure = Arc::new(Mutex::new(None));
        let error = failure.clone();
        let thread = std::thread::Builder::new()
            .name("airk-workbench-window".into())
            .spawn(move || {
                let mut ttl = ttl_ms;
                loop {
                    let interval =
                        std::time::Duration::from_millis((ttl.clamp(1, 30_000) / 3).max(1));
                    match ticks.recv_timeout(interval) {
                        Ok(RenewalWake::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                        #[cfg(test)]
                        Ok(RenewalWake::Tick) => {}
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                    match request(ControlMethod::WindowRenew {
                        window_id,
                        lease: lease.clone(),
                        connection_class: None,
                    }) {
                        Ok(ControlResponse::WindowRenewed { ttl_ms }) => ttl = ttl_ms,
                        other => {
                            *error.lock().unwrap_or_else(|e| e.into_inner()) = Some(match other {
                                Ok(reply) => crate::service::refusal(&reply),
                                Err(err) => err,
                            });
                            return;
                        }
                    }
                }
            })
            .map_err(|_| {
                crate::contract::ErrorLine::new(
                    crate::contract::ExitClass::Refused,
                    "window_plane_unavailable",
                    true,
                    "The Window renewal timer could not start.",
                )
            })?;
        Ok(Self {
            wake,
            thread: Some(thread),
            failure,
        })
    }

    pub(crate) fn check(&self) -> Result<(), crate::contract::ErrorLine> {
        match self
            .failure
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    #[cfg(test)]
    pub(crate) fn tick_handle(&self) -> impl FnOnce() + Send + 'static {
        let wake = self.wake.clone();
        move || wake.send(RenewalWake::Tick).expect("live Window timer")
    }
}

impl Drop for WindowRenewal {
    fn drop(&mut self) {
        let _ = self.wake.send(RenewalWake::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(all(test, windows))]
pub(crate) mod renewal_test {
    use airk_core::{
        identity::Incarnation,
        service::{ControlMethod, ControlRequest, ControlResponse, ToolSelection},
    };
    use airk_ipc::endpoint::{Listener, endpoint, prepare_root, read_message, write_message};
    use std::time::Duration;

    /// Keep the production client's M3 frame unanswered, then require W2 on a
    /// second connection for the identical instance and Window.
    pub(crate) async fn while_reading(
        root: &std::path::Path,
        tick: impl FnOnce(),
        read: impl FnOnce() -> Result<ControlResponse, crate::contract::ErrorLine> + Send + 'static,
        close: impl FnOnce() + Send + 'static,
    ) -> anyhow::Result<()> {
        let wait = Duration::from_secs(10);
        prepare_root(root)?;
        let mut owner = Listener::bind(&endpoint(root, "control")?)?;
        let call = tokio::task::spawn_blocking(read);
        let exchange = async {
            let mut held = owner.accept().await?;
            let first: ControlRequest =
                read_message(&mut held, wait).await?.expect("original read");
            let ControlMethod::ToolsCall {
                selection: ToolSelection::Window { window_id, lease },
                ..
            } = first.method
            else {
                panic!("expected the real Window read")
            };
            assert_eq!(
                first.expected_instance,
                Some(Incarnation::from_bytes([1; 16]))
            );
            assert_eq!(window_id, Incarnation::from_bytes([2; 16]));
            tick();
            let mut upkeep = owner.accept().await?;
            let renewal: ControlRequest = read_message(&mut upkeep, wait).await?.expect("W2 frame");
            assert_eq!(renewal.expected_instance, first.expected_instance);
            assert!(
                matches!(renewal.method, ControlMethod::WindowRenew { window_id: id, lease: l, connection_class: None }
                if id == window_id && l.as_str() == lease.as_str())
            );
            write_message(
                &mut upkeep,
                &ControlResponse::WindowRenewed { ttl_ms: 30_000 },
                wait,
            )
            .await?;
            assert!(!call.is_finished());
            write_message(
                &mut held,
                &ControlResponse::ToolResult {
                    result: serde_json::json!({"held_read":1}),
                },
                wait,
            )
            .await?;
            anyhow::Ok(())
        };
        tokio::time::timeout(wait, exchange).await??;
        assert!(
            matches!(call.await?.unwrap(), ControlResponse::ToolResult { result } if result["held_read"] == 1)
        );
        let closing = tokio::task::spawn_blocking(close);
        let mut stream = tokio::time::timeout(wait, owner.accept()).await??;
        let close: ControlRequest = read_message(&mut stream, wait).await?.expect("W3 frame");
        assert!(
            matches!(close.method, ControlMethod::WindowClose { window_id, .. } if window_id == Incarnation::from_bytes([2;16]))
        );
        write_message(&mut stream, &ControlResponse::WindowClosed {}, wait).await?;
        closing.await?;
        Ok(())
    }
}
