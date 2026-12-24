// SPDX-License-Identifier: Apache-2.0
//! When the service ends without a Stop: the user has turned keep running off,
//! and for [`IDLE_LIMIT`] nothing needed it. The choice is saved beside the
//! saved Stop and is another setting: it never starts AIRK and never clears a
//! Stop.
use super::{State, native_admin};
use airk_core::{
    service::{ControlMethod, ControlResponse},
    service_lifecycle::{KeepRunningChange, ServiceNeed},
    startup_settings::StartupRequest,
    storage_admin::LoginStartupAction,
};
use airk_supervisor::activity::Activity;
use std::{
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

/// Three minutes, so that an agent that asks one question after the other
/// keeps its connection.
pub(super) const IDLE_LIMIT: Duration = Duration::from_secs(180);

/// What needs the service now.
struct Needs {
    needed_by: Vec<ServiceNeed>,
    /// Whether something keeps the service only until it can tell more.
    unknown: bool,
}

impl Needs {
    /// `own` requests ask this question and are no need.
    fn of(state: &State, own: usize) -> Self {
        let requests = state.checkpoint.active_requests();
        // Read after the requests: a settings read is counted here for a shorter
        // time than there, so it never hides another request.
        let settings = state.settings_reads.load(Ordering::Acquire).max(own);
        let watching = state.sources.watched_folders() != 0;
        let mut activity = state.management.activity().max(state.supervisor.activity());
        if !watching {
            // Until the watcher has read the saved choices, it is still starting.
            activity = activity.max(state.sources.activity());
        }
        let working = requests > settings
            // Keep the service available for installer settlement until its fence expires.
            || state.checkpoint.admission_closed().unwrap_or(true)
            || activity == Activity::Working;
        let needed_by = [
            (watching, ServiceNeed::WatchedFolders),
            (working, ServiceNeed::Work),
            (
                state.checkpoint.open_connections() != 0,
                ServiceNeed::Connection,
            ),
            (state.admin.signed_in(), ServiceNeed::BrowserSession),
        ]
        .into_iter()
        .filter_map(|(needed, need)| needed.then_some(need))
        .collect();
        Self {
            needed_by,
            unknown: requests != 0 || activity == Activity::Unknown,
        }
    }

    fn activity(&self) -> Activity {
        if !self.needed_by.is_empty() {
            Activity::Working
        } else if self.unknown {
            Activity::Unknown
        } else {
            Activity::Idle
        }
    }
}

/// A question about AIRK's health or settings. It does not use the service.
pub(super) fn is_question(method: &ControlMethod) -> bool {
    matches!(method, ControlMethod::Health) || is_settings_read(method)
}

fn is_settings_read(method: &ControlMethod) -> bool {
    matches!(
        method,
        ControlMethod::KeepRunning { change: None }
            | ControlMethod::LoginStartup {
                action: LoginStartupAction::Status
            }
            | ControlMethod::StartupSettings {
                request: StartupRequest::Status {}
            }
    )
}

/// An admitted settings read. It must end before its admission does.
pub(super) struct SettingsRead(Arc<State>);
impl SettingsRead {
    pub(super) fn of(state: &Arc<State>, method: &ControlMethod) -> Option<Self> {
        is_settings_read(method).then(|| {
            state.settings_reads.fetch_add(1, Ordering::AcqRel);
            Self(state.clone())
        })
    }
}
impl Drop for SettingsRead {
    fn drop(&mut self) {
        self.0.settings_reads.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Whether the service ends now. Called once a second; the idle time starts
/// again whenever something needs the service. After `true` no request and no
/// connection is admitted any more. `connected` is a native connection: the
/// caller accepts them itself, so none can come in between. A connection whose
/// request is not a question restarted the time when the request was read.
pub(super) fn idle_ended(state: &State, connected: bool, limit: Duration) -> bool {
    if state.keep_running.lock().map_or(true, |keep| *keep) {
        return false;
    }
    state.checkpoint.end_when(|| {
        let mut now = Needs::of(state, 0).activity();
        if connected {
            now = now.max(Activity::Unknown);
        }
        let Ok(mut last) = state.last_client_activity.lock() else {
            return false;
        };
        ended(&mut last, Instant::now(), now, limit)
    })
}

/// Only what needs the service starts the time again. What is not known at this
/// moment holds the end back until the next look.
fn ended(last: &mut Instant, now: Instant, activity: Activity, limit: Duration) -> bool {
    if activity == Activity::Working {
        *last = now;
    }
    activity == Activity::Idle && now.saturating_duration_since(*last) >= limit
}

/// The answer to `KeepRunning`. A change is saved first and holds from then on.
pub(super) async fn answer(
    state: &Arc<State>,
    change: Option<KeepRunningChange>,
    effect_check: Option<airk_https::admin_plane::NativeDispatchCheck>,
) -> ControlResponse {
    if let Some(change) = change {
        let state = state.clone();
        let saved = tokio::task::spawn_blocking(move || {
            // Held across the write, so that two changes apply in their order.
            let mut keep = state
                .keep_running
                .lock()
                .map_err(|_| anyhow::anyhow!("settings_unavailable"))?;
            super::lifecycle::set_keep_running(&state.control_root, change, || {
                native_admin::check_effect(effect_check.as_ref())
            })?;
            *keep = change.to;
            anyhow::Ok(())
        })
        .await;
        let refused = match saved {
            Ok(Ok(())) => None,
            Ok(Err(error)) => Some(super::lifecycle::failure_code(&error)),
            Err(_) => Some("settings_unavailable".into()),
        };
        if let Some(code) = refused {
            return ControlResponse::Failure { code };
        }
    }
    match state.keep_running.lock() {
        Ok(keep) => ControlResponse::KeepRunning {
            keep_running: *keep,
            needed_by: Needs::of(state, 1).needed_by,
        },
        Err(_) => ControlResponse::Failure {
            code: "settings_unavailable".into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_idle_time_starts_again_whenever_the_service_is_needed() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let limit = Duration::from_secs(180);
        let mut last = start;
        assert!(!ended(&mut last, at(179), Activity::Idle, limit));
        assert!(!ended(&mut last, at(200), Activity::Working, limit));
        assert!(!ended(&mut last, at(379), Activity::Idle, limit));
        assert!(ended(&mut last, at(380), Activity::Idle, limit));
    }

    #[test]
    fn a_moment_without_an_answer_delays_the_end_and_restarts_nothing() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let limit = Duration::from_secs(180);
        let mut last = start;
        // As in a real service: every 13th look meets a maintenance turn.
        for second in 1..180 {
            let now = if second % 13 == 0 {
                Activity::Unknown
            } else {
                Activity::Idle
            };
            assert!(!ended(&mut last, at(second), now, limit));
        }
        assert!(!ended(&mut last, at(180), Activity::Unknown, limit));
        assert!(!ended(&mut last, at(181), Activity::Unknown, limit));
        assert!(ended(&mut last, at(182), Activity::Idle, limit));
    }
}
