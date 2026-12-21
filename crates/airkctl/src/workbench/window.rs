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

/// Independent upkeep for a Window or a bound Workbench host. The owner
/// settles this writer before closing its lease and retains failure details
/// for the foreground client.
pub(crate) struct LeaseRenewal {
    wake: std::sync::mpsc::Sender<RenewalWake>,
    thread: Option<std::thread::JoinHandle<()>>,
    #[cfg(any(windows, test))]
    failure: std::sync::Arc<std::sync::Mutex<Option<crate::contract::ErrorLine>>>,
}

enum RenewalWake {
    Stop,
    #[cfg(windows)]
    Observe(std::sync::mpsc::Sender<()>),
    #[cfg(all(test, windows))]
    Tick,
}

impl LeaseRenewal {
    pub(crate) fn window(
        root: &std::path::Path,
        instance: airk_core::identity::Incarnation,
        window_id: airk_core::identity::Incarnation,
        lease: &airk_core::service::WindowLease,
        ttl_ms: u64,
    ) -> Result<Self, crate::contract::ErrorLine> {
        use airk_core::service::{ControlMethod, ControlResponse};
        let root = root.to_owned();
        let lease = lease.clone();
        let interval =
            |ttl: u64| std::time::Duration::from_millis((ttl.clamp(1, 30_000) / 3).max(1));
        Self::schedule(
            "airk-workbench-window",
            interval(ttl_ms),
            |_| None,
            move || {
                let method = ControlMethod::WindowRenew {
                    window_id,
                    lease: lease.clone(),
                    connection_class: None,
                };
                match crate::service::request_fenced(
                    &root,
                    method,
                    env!("CARGO_PKG_VERSION"),
                    Some(instance),
                )? {
                    ControlResponse::WindowRenewed { ttl_ms } => Ok(interval(ttl_ms)),
                    reply => Err(crate::service::refusal(&reply)),
                }
            },
        )
    }

    pub(crate) fn schedule(
        name: &'static str,
        first: std::time::Duration,
        retry: fn(&crate::contract::ErrorLine) -> Option<std::time::Duration>,
        renew: impl Fn() -> Result<std::time::Duration, crate::contract::ErrorLine> + Send + 'static,
    ) -> Result<Self, crate::contract::ErrorLine> {
        use std::sync::{Arc, Mutex, mpsc};
        let (wake, ticks) = mpsc::channel();
        let failure = Arc::new(Mutex::new(None));
        let error = failure.clone();
        let thread = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let mut next_tick = std::time::Instant::now() + first;
                loop {
                    match ticks.recv_timeout(
                        next_tick.saturating_duration_since(std::time::Instant::now()),
                    ) {
                        Ok(RenewalWake::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                        #[cfg(windows)]
                        Ok(RenewalWake::Observe(answer)) => {
                            let _ = answer.send(());
                            continue;
                        }
                        #[cfg(all(test, windows))]
                        Ok(RenewalWake::Tick) => {}
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                    match renew() {
                        Ok(next) => {
                            *error.lock().unwrap_or_else(|e| e.into_inner()) = None;
                            next_tick = std::time::Instant::now() + next;
                        }
                        Err(refusal) => {
                            let next = retry(&refusal);
                            *error.lock().unwrap_or_else(|e| e.into_inner()) = Some(refusal);
                            let Some(next) = next else { return };
                            next_tick = std::time::Instant::now() + next;
                        }
                    }
                }
            })
            .map_err(|_| {
                crate::contract::ErrorLine::new(
                    crate::contract::ExitClass::Refused,
                    "window_plane_unavailable",
                    true,
                    "The lease renewal timer could not start.",
                )
            })?;
        Ok(Self {
            wake,
            thread: Some(thread),
            #[cfg(any(windows, test))]
            failure,
        })
    }

    #[cfg(any(windows, test))]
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

    /// The Case witness must account for a W2 already in progress when
    /// its executable exits. Subsequent W2s still run during final recording.
    #[cfg(windows)]
    pub(crate) fn check_after_pending(&self) -> Result<(), crate::contract::ErrorLine> {
        let (answer, settled) = std::sync::mpsc::channel();
        if self.wake.send(RenewalWake::Observe(answer)).is_err() || settled.recv().is_err() {
            self.check()?;
            return Err(crate::contract::ErrorLine::new(
                crate::contract::ExitClass::Refused,
                "window_plane_unavailable",
                true,
                "The Window renewal worker ended before confirming the lease.",
            ));
        }
        self.check()
    }

    #[cfg(all(test, windows))]
    pub(crate) fn tick_handle(&self) -> impl FnOnce() + Send + 'static {
        let wake = self.wake.clone();
        move || wake.send(RenewalWake::Tick).expect("live Window timer")
    }
}

impl Drop for LeaseRenewal {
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

    #[test]
    fn case_completion_observes_a_pending_renewal_failure_before_recording() {
        use crate::contract::{ErrorLine, ExitClass};
        use std::sync::{Arc, mpsc};
        let wait = Duration::from_secs(5);
        let (admitted, inside) = mpsc::channel();
        let (finish, allow) = mpsc::channel();
        let timer = Arc::new(
            super::LeaseRenewal::schedule(
                "case-renewal-test",
                Duration::from_secs(10),
                |_| None,
                move || {
                    admitted.send(()).unwrap();
                    allow.recv_timeout(wait).unwrap();
                    Err(ErrorLine::new(
                        ExitClass::Refused,
                        "window_unknown",
                        false,
                        "Window closed",
                    ))
                },
            )
            .unwrap(),
        );
        timer.tick_handle()();
        inside.recv_timeout(wait).unwrap();
        let observer = timer.clone();
        let (entered, ready) = mpsc::channel();
        let result = std::thread::spawn(move || {
            entered.send(()).unwrap();
            observer.check_after_pending()
        });
        ready.recv_timeout(wait).unwrap();
        assert!(!result.is_finished());
        finish.send(()).unwrap();
        assert_eq!(result.join().unwrap().unwrap_err().code, "window_unknown");
    }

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
