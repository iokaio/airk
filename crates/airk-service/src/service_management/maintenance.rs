// SPDX-License-Identifier: Apache-2.0
//! The entire mutable registry and catalog travel together for one maintenance turn.
//! The request actor can open a saved observation but cannot mutate these owners
//! until the worker returns them.
use super::{CatalogRuntime, MissingWork};
use airk_store::service::{ServiceLease, registry::ServiceRegistry};
use anyhow::Result;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

pub(super) struct Context {
    pub root: PathBuf,
    pub ownership: Arc<ServiceLease>,
    pub source: airk_supervisor::source_supervisor::SourceWake,
    pub log: airk_host::service_logs::Log,
    pub active: Arc<AtomicUsize>,
    pub missing: Arc<AtomicUsize>,
    pub plans: Arc<AtomicBool>,
}

pub(super) struct RegistryOwner {
    pub registry: Result<ServiceRegistry>,
    pub catalog: Option<CatalogRuntime>,
    pub next_tick: Instant,
    pub missing_work: VecDeque<MissingWork>,
    metadata_failed: bool,
    next_catalog_resume: Instant,
    clean_break: airk_installer::runtime_install::clean_break_background::Continuation,
    clean_break_failed: bool,
}

impl RegistryOwner {
    pub(super) fn new(registry: Result<ServiceRegistry>, catalog: Option<CatalogRuntime>) -> Self {
        let now = Instant::now();
        Self {
            registry,
            catalog,
            next_tick: now,
            missing_work: VecDeque::new(),
            metadata_failed: false,
            next_catalog_resume: now,
            clean_break_failed: false,
            clean_break: airk_installer::runtime_install::clean_break_background::Continuation::new(
                std::env::current_exe().ok(),
                now,
            ),
        }
    }

    fn publish_pending(&self, ctx: &Context, running: Option<bool>) {
        let pending = running.unwrap_or(true)
            || self.clean_break.pending()
            || self
                .catalog
                .as_ref()
                .is_some_and(CatalogRuntime::pending_cleanup);
        ctx.plans.store(pending, Ordering::Release);
    }

    pub(super) fn maintain(&mut self, ctx: &Context) {
        let running = self.registry.as_mut().ok().and_then(|registry| {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?;
            registry
                .advance_maintenance_plans(now.as_millis().try_into().ok()?)
                .ok()
        });
        if running.is_none() && !self.metadata_failed {
            ctx.log.record(
                airk_core::service_logs::LogKind::MetadataUnavailable,
                None,
                None,
            );
        }
        self.metadata_failed = running.is_none();
        // Unknown metadata state retains service ownership until a
        // later bounded turn can establish whether work remains.
        self.next_tick = std::time::Instant::now()
            + Duration::from_millis(if running.is_some() { 250 } else { 1000 });
        if std::time::Instant::now() >= self.next_catalog_resume {
            let progressed = match (self.registry.as_mut(), self.catalog.as_mut()) {
                (Ok(registry), Some(native)) => native
                    .coordinator
                    .resume_pending(registry)
                    .and_then(|progressed| {
                        native.reconcile_policy_completions(registry)?;
                        Ok(progressed)
                    }),
                _ => Ok(None),
            };
            self.next_catalog_resume = std::time::Instant::now()
                + Duration::from_millis(if progressed.is_err() { 1000 } else { 250 });
            if matches!(progressed, Ok(Some(_))) {
                ctx.source.changed();
            }
        }
        if let Some(mut work) = self.missing_work.pop_front() {
            if std::time::Instant::now() < work.next_attempt {
                self.missing_work.push_back(work);
                self.publish_pending(ctx, running);
                return;
            }
            let outcome = match (self.registry.as_mut(), self.catalog.as_mut()) {
                (Ok(registry), Some(native)) => work.advance(registry, &ctx.root, native),
                _ => Err(anyhow::anyhow!("native missing-source owner unavailable")),
            };
            let settled = outcome.is_ok() || (work.draft.is_none() && outcome.as_ref().is_err_and(|error| error.downcast_ref::<airk_catalog_control::catalog_source_change_control::NativeMissingSourceObsolete>().is_some()));
            if settled {
                ctx.active.fetch_sub(1, Ordering::AcqRel);
                ctx.missing.fetch_sub(1, Ordering::AcqRel);
                ctx.source.changed();
            } else {
                // Accepted intent, its key, and its resource
                // charge survive transport cancellation/errors.
                work.next_attempt = std::time::Instant::now() + Duration::from_secs(1);
                self.missing_work.push_back(work);
            }
        }
        // The actor admits this turn through its recovery and checkpoint checks.
        // No registry transaction remains open when clean-break cleanup runs.
        let cleanup = self
            .registry
            .as_ref()
            .map_err(|_| anyhow::anyhow!("clean-break registry owner unavailable"))
            .and_then(|registry| {
                self.clean_break.tick(
                    &ctx.ownership,
                    registry.incarnation()?,
                    std::time::Instant::now(),
                )
            });
        self.publish_pending(ctx, running);
        if cleanup.is_err() && !self.clean_break_failed {
            ctx.log
                .record(airk_core::service_logs::LogKind::ControlFailed, None, None);
        }
        self.clean_break_failed = cleanup.is_err();
    }
}
