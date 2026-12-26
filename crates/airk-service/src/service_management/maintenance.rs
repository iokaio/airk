// SPDX-License-Identifier: Apache-2.0
//! The entire mutable registry and catalog travel together for one maintenance turn.
//! The request actor can open a saved observation but cannot mutate these owners
//! until the worker returns them.
use super::{
    CatalogRuntime, MissingWork,
    oversized::{Attempt, OversizedWork, Unadjusted},
};
use airk_core::identity::Incarnation;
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
    /// Work of its own that the last turn found.
    pub plans: Arc<AtomicBool>,
    /// A turn is running, or the last one could not read whether there is work.
    pub unread: Arc<AtomicBool>,
}

#[derive(Clone, Copy)]
enum Step {
    Plans,
    Catalog,
    MissingSource,
    Oversized,
    CleanBreak,
}

pub(super) struct RegistryOwner {
    pub registry: Result<ServiceRegistry>,
    pub catalog: Option<CatalogRuntime>,
    pub next_tick: Instant,
    pub missing_work: VecDeque<MissingWork>,
    pub oversized_work: VecDeque<OversizedWork>,
    unadjusted: Unadjusted,
    service: Incarnation,
    running_plans: Option<bool>,
    step: Step,
    next_catalog_resume: Instant,
    clean_break: airk_installer::runtime_install::clean_break_background::Continuation,
    clean_break_failed: bool,
}

impl RegistryOwner {
    pub(super) fn new(
        registry: Result<ServiceRegistry>,
        catalog: Option<CatalogRuntime>,
        service: Incarnation,
    ) -> Self {
        let now = Instant::now();
        Self {
            registry,
            catalog,
            next_tick: now,
            missing_work: VecDeque::new(),
            oversized_work: VecDeque::new(),
            unadjusted: Unadjusted::new(now),
            service,
            running_plans: Some(true),
            step: Step::Plans,
            next_catalog_resume: now,
            clean_break_failed: false,
            clean_break: airk_installer::runtime_install::clean_break_background::Continuation::new(
                std::env::current_exe().ok(),
                now,
            ),
        }
    }

    pub(super) fn plan_changed(&mut self) {
        self.running_plans = Some(true);
        self.next_tick = Instant::now();
    }

    fn publish_pending(&self, ctx: &Context) {
        let parts = [
            self.running_plans,
            self.clean_break.pending(),
            Some((self.catalog.as_ref()).is_some_and(CatalogRuntime::pending_cleanup)),
        ];
        let unread = parts.contains(&None);
        // Work that was known before ends only when it can be read again.
        if !unread || parts.contains(&Some(true)) {
            ctx.plans
                .store(parts.contains(&Some(true)), Ordering::Release);
        }
        ctx.unread.store(unread, Ordering::Release);
    }

    pub(super) fn maintain(&mut self, ctx: &Context) {
        let now = Instant::now();
        // Give the mailbox a dispatch opportunity after each unit of work.
        // SQLite contention consumes at most one small wait across this unit.
        let lock_deadline = now + Duration::from_millis(100);
        self.next_tick = now;
        self.step = match self.step {
            Step::Plans => {
                self.advance_plans(ctx, lock_deadline);
                Step::Catalog
            }
            Step::Catalog => {
                self.resume_catalog(ctx, now, lock_deadline);
                Step::MissingSource
            }
            Step::MissingSource => {
                self.advance_missing(ctx, now, lock_deadline);
                Step::Oversized
            }
            Step::Oversized => {
                self.advance_oversized(ctx, now, lock_deadline);
                Step::CleanBreak
            }
            Step::CleanBreak => {
                if let Ok(registry) = &self.registry
                    && let Err(error) = registry.checkpoint_wal_pressure()
                {
                    let _ = airk_host::service_logs::record_service_error(
                        &ctx.root,
                        "registry_wal_checkpoint",
                        "registry_wal_checkpoint_failed",
                        &error,
                    );
                }
                self.clean_break(ctx, now);
                self.next_tick = Instant::now()
                    + Duration::from_millis(if self.running_plans.is_some() {
                        250
                    } else {
                        1000
                    });
                Step::Plans
            }
        };
        self.publish_pending(ctx);
    }

    fn advance_plans(&mut self, ctx: &Context, deadline: Instant) {
        let running = self.registry.as_mut().ok().and_then(|registry| {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?;
            let now = now.as_millis().try_into().ok()?;
            registry
                .with_busy_deadline(deadline, |registry| registry.advance_maintenance_plans(now))
                .ok()
        });
        if running.is_none() && self.running_plans.is_some() {
            ctx.log.record(
                airk_core::service_logs::LogKind::MetadataUnavailable,
                None,
                None,
            );
        }
        self.running_plans = running;
    }

    fn resume_catalog(&mut self, ctx: &Context, now: Instant, deadline: Instant) {
        if now < self.next_catalog_resume {
            return;
        }
        let progressed = match (self.registry.as_mut(), self.catalog.as_mut()) {
            (Ok(registry), Some(native)) => registry.with_busy_deadline(deadline, |registry| {
                let progressed = native.coordinator.resume_pending(registry)?;
                native.reconcile_policy_completions(registry)?;
                Ok(progressed)
            }),
            _ => Ok(None),
        };
        self.next_catalog_resume =
            Instant::now() + Duration::from_millis(if progressed.is_err() { 1000 } else { 250 });
        if matches!(progressed, Ok(Some(_))) {
            ctx.source.changed();
        }
    }

    fn advance_missing(&mut self, ctx: &Context, now: Instant, deadline: Instant) {
        let Some(mut work) = self.missing_work.pop_front() else {
            return;
        };
        if now < work.next_attempt {
            self.missing_work.push_back(work);
            return;
        }
        let outcome = match (self.registry.as_mut(), self.catalog.as_mut()) {
            (Ok(registry), Some(native)) => registry.with_busy_deadline(deadline, |registry| {
                work.advance(registry, &ctx.root, native)
            }),
            _ => Err(anyhow::anyhow!("native missing-source owner unavailable")),
        };
        let settled = outcome.is_ok() || (work.draft.is_none() && outcome.as_ref().is_err_and(|error| error.downcast_ref::<airk_catalog_control::catalog_source_change_control::NativeMissingSourceObsolete>().is_some()));
        if settled {
            ctx.active.fetch_sub(1, Ordering::AcqRel);
            ctx.missing.fetch_sub(1, Ordering::AcqRel);
            ctx.source.changed();
        } else {
            // Keep the charge and key of the accepted intent while waiting for retry.
            work.next_attempt = Instant::now() + Duration::from_secs(1);
            self.missing_work.push_back(work);
        }
    }

    /// Leave out what a failed scan measured, one folder in a turn.
    fn advance_oversized(&mut self, ctx: &Context, now: Instant, deadline: Instant) {
        if let (Ok(registry), Some(_)) = (&mut self.registry, &self.catalog) {
            // A folder that cannot be looked at now is looked at in the next turn.
            let _ = registry.with_busy_deadline(deadline, |registry| {
                self.unadjusted.advance(registry, self.service, now)
            });
        }
        let Some(mut work) = self.oversized_work.pop_front() else {
            return;
        };
        if now < work.next_attempt {
            self.oversized_work.push_back(work);
            return;
        }
        let outcome = match (self.registry.as_mut(), self.catalog.as_mut()) {
            (Ok(registry), Some(native)) => registry.with_busy_deadline(deadline, |registry| {
                work.advance(registry, &ctx.root, native)
            }),
            _ => Err(anyhow::anyhow!("registry of the folder unavailable")),
        };
        match work.judge(&outcome, Instant::now()) {
            Attempt::Wait(_) => self.oversized_work.push_back(work),
            Attempt::LeftOut | Attempt::Obsolete => ctx.source.changed(),
            Attempt::GivenUp => {
                if let Err(error) = &outcome {
                    let _ = airk_host::service_logs::record_service_error(
                        &ctx.root,
                        "oversized_folder",
                        "oversized_folder_not_adjusted",
                        error,
                    );
                }
            }
        }
    }

    fn clean_break(&mut self, ctx: &Context, now: Instant) {
        // The actor admitted this turn through its recovery and checkpoint checks.
        // No registry transaction remains open during clean-break cleanup.
        let cleanup = self
            .registry
            .as_ref()
            .map_err(|_| anyhow::anyhow!("clean-break registry owner unavailable"))
            .and_then(|registry| {
                self.clean_break
                    .tick(&ctx.ownership, registry.incarnation()?, now)
            });
        if cleanup.is_err() && !self.clean_break_failed {
            ctx.log
                .record(airk_core::service_logs::LogKind::ControlFailed, None, None);
        }
        self.clean_break_failed = cleanup.is_err();
    }
}
