// SPDX-License-Identifier: Apache-2.0
//! When the service ends without a Stop: the user has turned keep running off,
//! and for [`IDLE_LIMIT`] nothing needed it. The choice is saved beside the
//! saved Stop and is another setting: it never starts AIRK and never clears a
//! Stop.
use super::{State, native_admin};
use airk_core::{
    service::ControlResponse,
    service_lifecycle::{KeepRunningChange, ServiceNeed},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// Three minutes, so that an agent that asks one question after the other
/// keeps its connection.
pub(super) const IDLE_LIMIT: Duration = Duration::from_secs(180);

/// What needs the service now. `own` requests ask this question and are no need.
fn needs(state: &State, own: usize) -> Vec<ServiceNeed> {
    let watching = state.sources.watched_folders() != 0;
    let working = state.checkpoint.active_requests() > own
        // Keep the service available for installer settlement until its fence expires.
        || state.checkpoint.admission_closed().unwrap_or(true)
        || !state.management.can_idle_exit()
        || !state.supervisor.can_idle_exit()
        // Until the watcher has read the saved choices, it is still starting.
        || (!watching && !state.sources.can_idle_exit());
    [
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
    .collect()
}

/// Whether the service ends now. Called once a second; the idle time starts
/// again whenever something needs the service. After `true` no request and no
/// connection is admitted any more. `connected` is a native connection: the
/// caller accepts them itself, so none can come in between.
pub(super) fn idle_ended(state: &State, connected: bool, limit: Duration) -> bool {
    if state.keep_running.lock().map_or(true, |keep| *keep) {
        return false;
    }
    state.checkpoint.end_when(|| {
        let needed = connected || !needs(state, 0).is_empty();
        let Ok(mut activity) = state.last_client_activity.lock() else {
            return false;
        };
        ended(&mut activity, Instant::now(), needed, limit)
    })
}

fn ended(activity: &mut Instant, now: Instant, needed: bool, limit: Duration) -> bool {
    if needed {
        *activity = now;
    }
    now.saturating_duration_since(*activity) >= limit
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
            needed_by: needs(state, 1),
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
        let mut activity = start;
        assert!(!ended(&mut activity, at(179), false, limit));
        assert!(!ended(&mut activity, at(200), true, limit));
        assert!(!ended(&mut activity, at(379), false, limit));
        assert!(ended(&mut activity, at(380), false, limit));
    }
}
