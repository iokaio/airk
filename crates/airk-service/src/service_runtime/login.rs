// SPDX-License-Identifier: Apache-2.0
//! M21 (U101): login startup status, install and uninstall, served on
//! Windows through the setup role's registration (`setup_role::login_*`:
//! the same `ServiceManager::for_installation` identity and effects the
//! installer uses). macOS reuses the bundle-scoped SMAppService adapter; Linux
//! answers `supported: false` on this service-facing management surface. Blocking.
use super::{State, keep_running, native_admin};
use airk_core::service_lifecycle::KeepRunningChange;
use airk_core::startup_settings::{
    STARTUP_REVIEW_MS, StartupChange, StartupCustody, StartupRequest, StartupSetting,
    StartupStatus, startup_review_expiry,
};
use airk_core::{
    service::ControlResponse,
    storage_admin::{LoginStartupAction, LoginStartupStatus, STORAGE_SCHEMA},
};
use airk_https::admin_plane::{NativeDispatchCheck, StartupWrite};
use anyhow::{Result, bail};
use std::{path::Path, sync::Arc};

/// Failure code when an error carries none.
pub(super) const UNAVAILABLE: &str = "login_startup_unavailable";
const UNSUPPORTED: &str = "login_startup_unsupported";
const OWNERSHIP_UNPROVEN: &str = "login_startup_ownership_unproven";

/// Only remedies written here cross I1. Native diagnostics may contain the
/// text of a login manager, which no settings caller needs.
pub(super) fn refusal(error: &anyhow::Error) -> ControlResponse {
    let ownership = error.chain().find_map(|cause| {
        let text = cause.to_string();
        // Setup wraps its registration detail in a fixed outer refusal.
        let message = text.strip_prefix("login_startup_failed: ").unwrap_or(&text);
        let (code, detail) = message.split_once(':')?;
        (code == OWNERSHIP_UNPROVEN).then(|| detail.trim().to_owned())
    });
    let Some(detail) = ownership else {
        return ControlResponse::Failure {
            code: super::storage::failure_code(error, UNAVAILABLE),
        };
    };
    let message = match detail.as_str() {
        "launchd absence unverified" => {
            "launchd absence unverified. Check the AIRK entry in the system sign-in settings before trying again."
        }
        "launchd job remains after unregister" => {
            "launchd job remains after unregister. Check the AIRK entry in the system sign-in settings before trying again."
        }
        "expected the current service image" => {
            "expected the current service image. Open the intended AIRK installation and check its sign-in entry."
        }
        "the saved installation changed" => {
            "the saved installation changed. Open the intended AIRK installation and check its sign-in entry."
        }
        _ if detail.starts_with("OS startup entry ") => {
            "A startup entry exists without this installation's ownership records. Inspect your system sign-in settings before trying again."
        }
        _ if detail.starts_with("Could not prove the original login choice") => {
            "Could not prove the original login choice. Restore the original placement history and receipt, then resume."
        }
        _ => {
            "Could not verify the AIRK sign-in entry. Keep the installation and recovery files. Resume after checking the entry."
        }
    };
    ControlResponse::LoginStartupRefused {
        code: OWNERSHIP_UNPROVEN.into(),
        message: message.into(),
    }
}

/// Pure: the answer on a platform the service cannot manage.
fn unsupported() -> LoginStartupStatus {
    LoginStartupStatus {
        schema: STORAGE_SCHEMA,
        supported: false,
        registered: false,
        command: None,
        detail: Some(
            "AIRK does not manage sign-in startup on Linux. Use --login-startup during a fresh installation."
                .into(),
        ),
    }
}

/// The portable AIRK leaves nothing on the computer outside its folder, so it
/// has no registration to read or change.
pub(super) fn portable(action: LoginStartupAction) -> ControlResponse {
    match action {
        LoginStartupAction::Status => ControlResponse::LoginStartup {
            login: LoginStartupStatus {
                detail: Some("the portable AIRK starts only when you start it".into()),
                ..unsupported()
            },
        },
        LoginStartupAction::Install | LoginStartupAction::Uninstall => ControlResponse::Failure {
            code: UNSUPPORTED.into(),
        },
    }
}

fn unsupported_action(action: LoginStartupAction) -> Result<LoginStartupStatus> {
    match action {
        LoginStartupAction::Status => Ok(unsupported()),
        LoginStartupAction::Install | LoginStartupAction::Uninstall => {
            bail!("{UNSUPPORTED}: AIRK does not manage sign-in startup here")
        }
    }
}

/// Pure: the status after an action, from the observed registration.
fn observed(registered: bool, command: String) -> LoginStartupStatus {
    LoginStartupStatus {
        schema: STORAGE_SCHEMA,
        supported: true,
        registered,
        command: registered.then_some(command),
        detail: None,
    }
}

/// Pure: a service that does not serve an installation has nothing to
/// register; only a status read answers it.
fn not_installed(action: LoginStartupAction) -> Result<LoginStartupStatus> {
    match action {
        LoginStartupAction::Status => Ok(LoginStartupStatus {
            schema: STORAGE_SCHEMA,
            supported: true,
            registered: false,
            command: None,
            detail: Some(
                "this service does not run from an AIRK Service installation's state folder".into(),
            ),
        }),
        LoginStartupAction::Install | LoginStartupAction::Uninstall => bail!(
            "login_startup_not_installed: this service does not run from an AIRK Service installation's state folder"
        ),
    }
}

/// M21 for the service whose control root is `control`. Install and
/// uninstall converge (already registered / absent are successes).
// The admitted I4 fixture must never touch the account's sign-in entry.
// Model only the operating system action; the serving request, review,
// ownership of the fixture and settlement still use the normal paths.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
fn fixture_login(
    control: &Path,
    action: LoginStartupAction,
    check: &dyn Fn() -> Result<()>,
) -> Option<Result<LoginStartupStatus>> {
    use std::sync::atomic::{AtomicBool, Ordering};
    static REGISTERED: AtomicBool = AtomicBool::new(false);
    let root = airk_process::user_folders::i4_fixture_root()?;
    let result = (|| {
        // A runtime fixture keeps its control folder below the state folder.
        let state = root.join("state").canonicalize()?;
        let control = control.canonicalize()?;
        anyhow::ensure!(
            control == state || control == state.join("control"),
            "login_startup_not_installed"
        );
        if action != LoginStartupAction::Status {
            check()?;
            REGISTERED.store(action == LoginStartupAction::Install, Ordering::Release);
        }
        Ok(observed(
            REGISTERED.load(Ordering::Acquire),
            "AIRK fixture sign-in entry".into(),
        ))
    })();
    Some(result)
}

fn login_startup(
    action: LoginStartupAction,
    control: &Path,
    check: &dyn Fn() -> Result<()>,
) -> Result<LoginStartupStatus> {
    if !cfg!(any(windows, target_os = "macos")) {
        return unsupported_action(action);
    }
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if let Some(status) = fixture_login(control, action, check) {
        return status;
    }
    let Some(target) = crate::setup_role::login_target(control)? else {
        return not_installed(action);
    };
    match action {
        LoginStartupAction::Status => {}
        LoginStartupAction::Install => {
            crate::setup_role::login_install(&target, check)?;
        }
        LoginStartupAction::Uninstall => {
            crate::setup_role::login_uninstall(&target, check)?;
        }
    }
    Ok(observed(
        crate::setup_role::login_registered(&target)?,
        target.command(),
    ))
}

pub(super) async fn answer(
    state: &Arc<State>,
    action: LoginStartupAction,
    expected: Option<LoginStartupStatus>,
    permitted: Option<NativeDispatchCheck>,
) -> ControlResponse {
    if state.portable_locations.is_some() {
        return portable(action);
    }
    let state = state.clone();
    let result = tokio::task::spawn_blocking(move || {
        // CLI and browser share this lock. The browser's last observed
        // registration is checked under the same lock as the OS action.
        let _turn = state
            .login_startup
            .lock()
            .map_err(|_| anyhow::anyhow!(UNAVAILABLE))?;
        if let Some(expected) = expected {
            let current =
                login_startup(LoginStartupAction::Status, &state.control_root, &|| Ok(()))?;
            if current != expected {
                bail!("review_changed: sign-in startup changed before save");
            }
        }
        login_startup(action, &state.control_root, &|| {
            native_admin::check_effect(permitted.as_ref())
        })
    })
    .await;
    match result {
        Ok(Ok(login)) => ControlResponse::LoginStartup { login },
        Ok(Err(error)) => refusal(&error),
        Err(_) => failure("service_request_outcome_unknown"),
    }
}

/// Owner pipe entry. The browser enters the same compare-and-save through its
/// session-verified review. Neither entry starts the runtime or clears Stop.
pub(super) async fn owner_startup(
    state: Arc<State>,
    request: StartupRequest,
    allowed: Option<NativeDispatchCheck>,
) -> ControlResponse {
    let allowed = allowed.unwrap_or_else(|| Arc::new(|| Ok(())));
    match owner_settings(&state, request, allowed).await {
        Ok(status) => ControlResponse::StartupSettings {
            settings: Box::new(status),
        },
        Err(response) => *response,
    }
}

async fn owner_settings(
    state: &Arc<State>,
    request: StartupRequest,
    allowed: NativeDispatchCheck,
) -> Result<StartupStatus, Box<ControlResponse>> {
    reviewed_startup(request, state.instance, super::unix_ms, |write| {
        // The request is admitted already. A second admission would name it as
        // work that keeps AIRK running.
        settings(Arc::clone(state), write, Arc::clone(&allowed))
    })
    .await
}

async fn reviewed_startup<F>(
    request: StartupRequest,
    instance: airk_core::identity::Incarnation,
    clock: impl FnOnce() -> u64,
    mut settings: impl FnMut(Option<StartupWrite>) -> F,
) -> Result<StartupStatus, Box<ControlResponse>>
where
    F: Future<Output = Result<StartupStatus, Box<ControlResponse>>> + Send,
{
    use airk_core::startup_settings::StartupReviewRefusal;

    let status = settings(None).await?;
    let now = clock();
    let result = |code| Box::new(failure(code));
    let rejected = |error: StartupReviewRefusal| match error {
        StartupReviewRefusal::Unsupported(_) => Box::new(ControlResponse::LoginStartupRefused {
            code: error.code().into(),
            message: error.message().into(),
        }),
        _ => result(error.code()),
    };
    match request {
        StartupRequest::Status {} => Ok(status),
        StartupRequest::Preview { setting, to } => {
            let mut status = status;
            let review = status
                .review(
                    StartupChange { setting, to },
                    now.saturating_add(STARTUP_REVIEW_MS),
                    instance,
                    StartupCustody::Owner,
                )
                .map_err(rejected)?;
            status.review = Some(review);
            Ok(status)
        }
        StartupRequest::Apply {
            setting,
            to,
            request_id,
        } => {
            let expiry = startup_review_expiry(&request_id).map_err(rejected)?;
            if now >= expiry {
                return Err(result("review_expired"));
            }
            let change = StartupChange { setting, to };
            let review = status
                .review(change, expiry, instance, StartupCustody::Owner)
                .map_err(rejected)?;
            if review.request_id != request_id || review.from == to {
                return Err(result("review_changed"));
            }
            let write = StartupWrite {
                change,
                login: status.login,
                keep_running: status.keep_running,
            };
            settings(Some(write)).await
        }
    }
}

fn failure(code: &str) -> ControlResponse {
    ControlResponse::Failure { code: code.into() }
}

/// The browser's entry, whose request is not admitted before.
pub(super) async fn startup_settings(
    state: Option<Arc<State>>,
    write: Option<StartupWrite>,
    allowed: NativeDispatchCheck,
) -> Result<StartupStatus, Box<ControlResponse>> {
    let state = state.ok_or_else(|| Box::new(failure("service_draining")))?;
    let _request = state
        .checkpoint
        .admit()
        .map_err(|_| Box::new(failure("runtime_upgrade_in_progress")))?;
    settings(state, write, allowed).await
}

async fn settings(
    state: Arc<State>,
    write: Option<StartupWrite>,
    allowed: NativeDispatchCheck,
) -> Result<StartupStatus, Box<ControlResponse>> {
    let changed = if let Some(write) = write {
        let to = write.change.to;
        let result = match write.change.setting {
            StartupSetting::Login if write.login.registered != to => {
                let action = if to {
                    LoginStartupAction::Install
                } else {
                    LoginStartupAction::Uninstall
                };
                Some(answer(&state, action, Some(write.login), Some(allowed)).await)
            }
            StartupSetting::KeepRunning if write.keep_running != to => {
                let change = KeepRunningChange {
                    from: write.keep_running,
                    to,
                };
                Some(keep_running::answer(&state, Some(change), Some(allowed)).await)
            }
            _ => None,
        };
        match result {
            Some(ControlResponse::LoginStartup { .. } | ControlResponse::KeepRunning { .. }) => {
                true
            }
            Some(ControlResponse::Failure { code }) if code == "settings_changed" => {
                return Err(Box::new(failure("review_changed")));
            }
            Some(refused) => return Err(Box::new(refused)),
            None => false,
        }
    } else {
        false
    };
    let after = |refused| {
        if changed {
            failure("service_request_outcome_unknown")
        } else {
            refused
        }
    };
    let login = match answer(&state, LoginStartupAction::Status, None, None).await {
        ControlResponse::LoginStartup { login } => login,
        refused => return Err(Box::new(after(refused))),
    };
    let (keep_running, needed_by) = match keep_running::answer(&state, None, None).await {
        ControlResponse::KeepRunning {
            keep_running,
            needed_by,
        } => (keep_running, needed_by),
        refused => return Err(Box::new(after(refused))),
    };
    let control = state.control_root.clone();
    let explicitly_stopped = tokio::task::spawn_blocking(move || {
        airk_store::service::registry::ServiceRegistry::open_saved(&control)?
            .service_explicitly_stopped()
    })
    .await
    .ok()
    .and_then(Result::ok)
    .ok_or_else(|| Box::new(after(failure("settings_unavailable"))))?;
    Ok(StartupStatus {
        login,
        keep_running,
        explicitly_stopped,
        needed_by,
        review: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_in_ownership_refusal_follows_a_fixed_remedy_without_os_diagnostics() {
        let error = anyhow::anyhow!(
            "login_startup_failed: login_startup_ownership_unproven: OS startup entry AIRK exists without ownership records. Foreign diagnostic."
        );
        let ControlResponse::LoginStartupRefused { code, message } = refusal(&error) else {
            panic!("the ownership refusal lost its type");
        };
        assert_eq!(code, "login_startup_ownership_unproven");
        assert!(message.ends_with("Inspect your system sign-in settings before trying again."));
        assert!(!message.contains("Foreign diagnostic"));
    }

    #[test]
    fn statuses_keep_the_contract_shape() -> Result<()> {
        let off = unsupported();
        assert!(!off.supported && !off.registered && off.command.is_none());
        assert!(off.detail.is_some());
        let on = observed(true, "\"C:/AIRK/service/airk.exe\" __airk_role".into());
        assert!(on.supported && on.registered);
        assert_eq!(
            on.command.as_deref(),
            Some("\"C:/AIRK/service/airk.exe\" __airk_role")
        );
        let none = observed(false, "ignored".into());
        assert!(none.supported && !none.registered && none.command.is_none());
        let status = not_installed(LoginStartupAction::Status)?;
        assert!(status.supported && !status.registered);
        for action in [LoginStartupAction::Install, LoginStartupAction::Uninstall] {
            let error = not_installed(action).unwrap_err();
            assert_eq!(
                super::super::storage::failure_code(&error, UNAVAILABLE),
                "login_startup_not_installed"
            );
        }
        for shape in [off, on, none, status] {
            let text = serde_json::to_string(&shape)?;
            assert_eq!(serde_json::from_str::<LoginStartupStatus>(&text)?, shape);
        }
        Ok(())
    }

    #[test]
    fn uninstall_never_ends_the_serving_instance() {
        assert!(!crate::setup_role::login_uninstall_allowed(Some(true)));
        assert!(crate::setup_role::login_uninstall_allowed(Some(false)));
        assert!(crate::setup_role::login_uninstall_allowed(None));
    }

    #[test]
    fn unsupported_hosts_only_answer_status() -> Result<()> {
        assert_eq!(
            unsupported_action(LoginStartupAction::Status)?,
            unsupported()
        );
        assert!(matches!(
            portable(LoginStartupAction::Status),
            ControlResponse::LoginStartup { login } if !login.supported
        ));
        for action in [LoginStartupAction::Install, LoginStartupAction::Uninstall] {
            let error = unsupported_action(action).unwrap_err();
            assert_eq!(
                super::super::storage::failure_code(&error, UNAVAILABLE),
                UNSUPPORTED
            );
            assert!(matches!(
                portable(action),
                ControlResponse::Failure { code } if code == UNSUPPORTED
            ));
        }
        Ok(())
    }

    struct StartupDesk {
        root: tempfile::TempDir,
        instance: airk_core::identity::Incarnation,
        login: LoginStartupStatus,
        writes: std::cell::Cell<usize>,
    }

    impl StartupDesk {
        fn new() -> Self {
            use airk_store::service::registry::ServiceRegistry;
            let root = tempfile::tempdir().unwrap();
            let instance = airk_core::identity::Incarnation::from_bytes([1; 16]);
            ServiceRegistry::open(root.path(), instance).unwrap();
            Self {
                root,
                instance,
                login: observed(false, "fixture".into()),
                writes: std::cell::Cell::new(0),
            }
        }

        fn stop(&self) {
            use super::super::lifecycle::{accept, finish_drain};
            use airk_core::{
                identity::Incarnation, service::RequestKey, service_lifecycle::LifecycleAction,
            };
            use airk_store::service::registry::ServiceRegistry;
            let saved = ServiceRegistry::open_saved(self.root.path()).unwrap();
            let (namespace, epoch) = saved.saved_request_epoch().unwrap();
            drop(saved);
            let record = accept(
                self.root.path(),
                self.instance,
                &"04".repeat(32),
                LifecycleAction::Stop,
                Incarnation::from_bytes([2; 16]),
                RequestKey {
                    namespace,
                    epoch,
                    nonce: Incarnation::from_bytes([3; 16]),
                },
            )
            .unwrap();
            finish_drain(self.root.path(), &record).unwrap();
        }

        async fn run(
            &self,
            request: StartupRequest,
            now: u64,
        ) -> Result<StartupStatus, Box<ControlResponse>> {
            use airk_store::service::registry::ServiceRegistry;
            reviewed_startup(
                request,
                self.instance,
                || now,
                |write| {
                    if let Some(write) = write {
                        assert_eq!(write.change.setting, StartupSetting::KeepRunning);
                        self.writes.set(self.writes.get() + 1);
                        super::super::lifecycle::set_keep_running(
                            self.root.path(),
                            KeepRunningChange {
                                from: write.keep_running,
                                to: write.change.to,
                            },
                            || Ok(()),
                        )
                        .unwrap();
                    }
                    let registry = ServiceRegistry::open_saved(self.root.path()).unwrap();
                    std::future::ready(Ok(StartupStatus {
                        login: self.login.clone(),
                        keep_running: registry.keep_running().unwrap(),
                        explicitly_stopped: registry.service_explicitly_stopped().unwrap(),
                        needed_by: Vec::new(),
                        review: None,
                    }))
                },
            )
            .await
        }

        async fn preview(&self, to: bool) -> airk_core::startup_settings::StartupReview {
            accepted(
                self.run(
                    StartupRequest::Preview {
                        setting: StartupSetting::KeepRunning,
                        to,
                    },
                    1,
                )
                .await,
            )
            .review
            .unwrap()
        }
    }

    fn accepted(result: Result<StartupStatus, Box<ControlResponse>>) -> StartupStatus {
        result.unwrap_or_else(|response| {
            panic!(
                "unexpected startup refusal: {}",
                serde_json::to_value(response).unwrap()
            )
        })
    }

    fn apply(review: &airk_core::startup_settings::StartupReview) -> StartupRequest {
        StartupRequest::Apply {
            setting: review.change.setting,
            to: review.change.to,
            request_id: review.request_id.clone(),
        }
    }

    #[tokio::test]
    async fn owner_startup_save_keeps_a_saved_stop() {
        let desk = StartupDesk::new();
        desk.stop();
        let review = desk.preview(false).await;
        assert!(review.from);
        let saved = accepted(desk.run(apply(&review), 2).await);
        assert!(saved.explicitly_stopped);
        assert!(!saved.keep_running);
        assert_eq!(desk.writes.get(), 1);
        let read = accepted(desk.run(StartupRequest::Status {}, 3).await);
        assert!(read.explicitly_stopped);
        assert!(!read.keep_running);
    }

    #[tokio::test]
    async fn owner_startup_a_new_stop_invalidates_the_review() {
        let desk = StartupDesk::new();
        let review = desk.preview(false).await;
        desk.stop();
        let refused = desk.run(apply(&review), 2).await.unwrap_err();
        assert!(matches!(*refused, ControlResponse::Failure { code } if code == "review_changed"));
        assert_eq!(desk.writes.get(), 0);
        assert!(accepted(desk.run(StartupRequest::Status {}, 3).await).explicitly_stopped);
    }

    #[tokio::test]
    async fn owner_startup_refuses_an_expired_review() {
        let desk = StartupDesk::new();
        let review = desk.preview(false).await;
        let refused = desk
            .run(apply(&review), review.expires_at_unix_ms)
            .await
            .unwrap_err();
        assert!(matches!(*refused, ControlResponse::Failure { code } if code == "review_expired"));
        assert_eq!(desk.writes.get(), 0);
    }

    #[tokio::test]
    async fn owner_startup_refuses_a_replayed_review() {
        let desk = StartupDesk::new();
        let review = desk.preview(false).await;
        accepted(desk.run(apply(&review), 2).await);
        let refused = desk.run(apply(&review), 3).await.unwrap_err();
        assert!(matches!(*refused, ControlResponse::Failure { code } if code == "review_changed"));
        assert_eq!(desk.writes.get(), 1);
    }

    #[tokio::test]
    async fn owner_startup_refuses_an_unchanged_setting() {
        let desk = StartupDesk::new();
        let review = desk.preview(true).await;
        assert!(review.from && review.change.to);
        let refused = desk.run(apply(&review), 2).await.unwrap_err();
        assert!(matches!(*refused, ControlResponse::Failure { code } if code == "review_changed"));
        assert_eq!(desk.writes.get(), 0);
    }

    #[tokio::test]
    async fn owner_startup_unsupported_keeps_platform_and_portable_detail() {
        let mut desk = StartupDesk::new();
        let ControlResponse::LoginStartup { login: portable } =
            portable(LoginStartupAction::Status)
        else {
            panic!("portable service status is unavailable");
        };
        for (status, expected) in [
            (
                unsupported(),
                "AIRK does not manage sign-in startup on Linux. Use --login-startup during a fresh installation.",
            ),
            (portable, "the portable AIRK starts only when you start it"),
        ] {
            desk.login = status;
            let refused = desk
                .run(
                    StartupRequest::Preview {
                        setting: StartupSetting::Login,
                        to: true,
                    },
                    1,
                )
                .await
                .unwrap_err();
            assert!(
                matches!(*refused, ControlResponse::LoginStartupRefused { code, message }
                if code == "login_startup_unsupported" && message == expected)
            );
        }
        assert_eq!(desk.writes.get(), 0);
    }
}
