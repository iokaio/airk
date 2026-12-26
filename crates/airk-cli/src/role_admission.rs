// SPDX-License-Identifier: Apache-2.0
//! Private role admission for `airk` (split plan §5.1; `docs/split/contracts.md`
//! §5.7; step 3.0).
//!
//! A private role is selected before command parsing with
//! `airksvc __airk_role <name> …`. A role starts only after its authority is
//! verified, before any state is opened. A listed role whose step has not
//! landed is refused (`role_not_available`), and a bare or unknown selector is
//! refused (`role_admission_refused`). Phase 7 serves `setup` and
//! `service-login` (`setup_role`).
use airk_core::{
    identity::Incarnation,
    install_record::{MAX_START_REQUEST_BYTES, StartMode, StartRequest},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    ffi::OsString,
    io::Read,
    path::{Path, PathBuf},
};

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub mod starter_job_fixture;

/// The pre-parse selector for private roles.
pub const SELECTOR: &str = "__airk_role";
/// U93: the interim role that reaches the pre-split operations with Phase 7
/// or developer owners; the `airk` binary parses its arguments.
pub const INTERIM: &str = "setup-interim";
/// Roles named by the contract, in the order of `fixtures/split/i4/role_admission.json`.
pub const ROLES: [&str; 11] = [
    "service-detached",
    "service-foreground",
    "observe-runtime-build",
    "setup-interim",
    "service-login",
    "service-login-current",
    "service-login-control",
    "pdf-child",
    "record-error",
    "saved-service-state",
    "setup",
];

/// An admitted role with its verified-syntax inputs.
#[allow(clippy::large_enum_variant, reason = "a process admits one role")]
#[derive(Debug, PartialEq, Eq)]
pub enum RoleRequest {
    ServiceDetached {
        runtime_dir: PathBuf,
        nonce: Incarnation,
    },
    ExtractedService {
        runtime_dir: PathBuf,
        nonce: Incarnation,
    },
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    PortableFixtureDetached {
        runtime_dir: PathBuf,
        nonce: Incarnation,
        root: PathBuf,
    },
    ObserveRuntimeBuild,
    /// Phase 4: the service in the foreground on an explicit control root,
    /// for development, tests and an external supervisor (was `airk serve`).
    /// `idle_exit_seconds` is the idle time of a service that need not keep
    /// running.
    ServiceForeground {
        runtime_dir: PathBuf,
        idle_exit_seconds: Option<u64>,
    },
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    ServiceI4Fixture {
        runtime_dir: PathBuf,
        fixture_root: PathBuf,
        idle_exit_seconds: Option<u64>,
    },
    /// U75: append one client error while the service is down (step 3b.2).
    RecordError {
        runtime_dir: PathBuf,
        operation: String,
    },
    /// Print what a stopped service saved about itself, for `airk mcp test`.
    SavedServiceState {
        runtime_dir: PathBuf,
    },
    /// Phase 7 (U33): run one setup operation file (`setup_role`).
    Setup(crate::setup_role::SetupRequest),
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    PortableFixtureSetup {
        request: crate::setup_role::SetupRequest,
        root: PathBuf,
    },
    /// Phase 7: the login registration's entry (`setup_role::serve_login`).
    ServiceLogin {
        install_id: Incarnation,
    },
    ServiceLoginCurrent,
    ServiceLoginControl {
        install_id: Incarnation,
        action: String,
        operation: PathBuf,
    },
}

/// Classify the process arguments (including the program name). `None` means
/// the arguments do not select a private role.
pub fn parse(arguments: &[OsString]) -> Option<Result<RoleRequest>> {
    if arguments.get(1).map(OsString::as_os_str) != Some(SELECTOR.as_ref()) {
        return None;
    }
    Some(parse_role(&arguments[2..]))
}

fn parse_role(arguments: &[OsString]) -> Result<RoleRequest> {
    let name = arguments
        .first()
        .and_then(|name| name.to_str())
        .context("role_admission_refused: a private role name is required")?;
    match name {
        "service-detached" => {
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            let mut fixture_root = None;
            let mut runtime_dir = None;
            let mut nonce = None;
            let mut portable = false;
            let mut rest = arguments[1..].iter();
            while let Some(flag) = rest.next() {
                if flag == "--portable" && !portable {
                    portable = true;
                    continue;
                }
                let value = rest
                    .next()
                    .context("role_admission_refused: missing role argument value")?;
                match flag.to_str() {
                    Some("--runtime-dir") if runtime_dir.is_none() => {
                        runtime_dir = Some(PathBuf::from(value));
                    }
                    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
                    Some("--fixture-i4-root") if fixture_root.is_none() => {
                        fixture_root = Some(PathBuf::from(value));
                    }
                    Some("--start-request") if nonce.is_none() => {
                        let value = value
                            .to_str()
                            .context("role_admission_refused: invalid start request")?;
                        nonce = Some(
                            value
                                .parse::<Incarnation>()
                                .context("role_admission_refused: invalid start request")?,
                        );
                    }
                    _ => bail!("role_admission_refused: unexpected role argument"),
                }
            }
            let runtime_dir =
                runtime_dir.context("role_admission_refused: --runtime-dir is required")?;
            ensure!(
                runtime_dir.is_absolute(),
                "role_admission_refused: --runtime-dir must be absolute"
            );
            let nonce = nonce.context("role_admission_refused: --start-request is required")?;
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            ensure!(
                !portable || fixture_root.is_none(),
                "role_admission_refused: extracted startup cannot select fixture registration"
            );
            if portable {
                return Ok(RoleRequest::ExtractedService { runtime_dir, nonce });
            }
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            if let Some(root) = fixture_root {
                ensure!(
                    root.is_absolute(),
                    "role_admission_refused: fixture root must be absolute"
                );
                return Ok(RoleRequest::PortableFixtureDetached {
                    runtime_dir,
                    nonce,
                    root,
                });
            }
            Ok(RoleRequest::ServiceDetached { runtime_dir, nonce })
        }
        "observe-runtime-build" => {
            ensure!(
                arguments.len() == 1,
                "role_admission_refused: unexpected role argument"
            );
            Ok(RoleRequest::ObserveRuntimeBuild)
        }
        "service-foreground" => {
            let mut runtime_dir = None;
            let mut idle_exit_seconds = None;
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            let mut fixture_root = None;
            let mut rest = arguments[1..].iter();
            while let Some(flag) = rest.next() {
                let value = rest
                    .next()
                    .context("role_admission_refused: missing role argument value")?;
                match flag.to_str() {
                    Some("--runtime-dir") if runtime_dir.is_none() => {
                        runtime_dir = Some(PathBuf::from(value));
                    }
                    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
                    Some("--fixture-i4-root") if fixture_root.is_none() => {
                        fixture_root = Some(PathBuf::from(value));
                    }
                    Some("--idle-exit-seconds") if idle_exit_seconds.is_none() => {
                        let seconds = value
                            .to_str()
                            .and_then(|value| value.parse::<u64>().ok())
                            .filter(|seconds| (1..=3600).contains(seconds))
                            .context("role_admission_refused: invalid --idle-exit-seconds")?;
                        idle_exit_seconds = Some(seconds);
                    }
                    _ => bail!("role_admission_refused: unexpected role argument"),
                }
            }
            let runtime_dir =
                runtime_dir.context("role_admission_refused: --runtime-dir is required")?;
            ensure!(
                runtime_dir.is_absolute(),
                "role_admission_refused: --runtime-dir must be absolute"
            );
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            if let Some(fixture_root) = fixture_root {
                ensure!(
                    fixture_root.is_absolute(),
                    "role_admission_refused: --fixture-i4-root must be absolute"
                );
                return Ok(RoleRequest::ServiceI4Fixture {
                    runtime_dir,
                    fixture_root,
                    idle_exit_seconds,
                });
            }
            Ok(RoleRequest::ServiceForeground {
                runtime_dir,
                idle_exit_seconds,
            })
        }
        "record-error" => {
            let mut runtime_dir = None;
            let mut operation = None;
            let mut rest = arguments[1..].iter();
            while let Some(flag) = rest.next() {
                let value = rest
                    .next()
                    .context("role_admission_refused: missing role argument value")?;
                match flag.to_str() {
                    Some("--runtime-dir") if runtime_dir.is_none() => {
                        runtime_dir = Some(PathBuf::from(value));
                    }
                    Some("--operation") if operation.is_none() => {
                        operation = Some(
                            value
                                .to_str()
                                .context("role_admission_refused: invalid operation")?
                                .to_owned(),
                        );
                    }
                    _ => bail!("role_admission_refused: unexpected role argument"),
                }
            }
            let runtime_dir =
                runtime_dir.context("role_admission_refused: --runtime-dir is required")?;
            ensure!(
                runtime_dir.is_absolute(),
                "role_admission_refused: --runtime-dir must be absolute"
            );
            Ok(RoleRequest::RecordError {
                runtime_dir,
                operation: operation.context("role_admission_refused: --operation is required")?,
            })
        }
        "saved-service-state" => {
            let [_, flag, runtime_dir] = arguments else {
                bail!("role_admission_refused: --runtime-dir is required alone");
            };
            let runtime_dir = PathBuf::from(runtime_dir);
            ensure!(
                flag == "--runtime-dir" && runtime_dir.is_absolute(),
                "role_admission_refused: an absolute --runtime-dir is required"
            );
            Ok(RoleRequest::SavedServiceState { runtime_dir })
        }
        "setup" => {
            use crate::setup_role::{ManagedPlacement, ReviewedPlacement, SetupMode, Transition};
            const REVIEW_BASE_FLAGS: [&str; 4] = [
                "--review-data-base",
                "--review-state-base",
                "--review-cache-base",
                "--review-logs-base",
            ];
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            let mut fixture_root = None;
            let mut operation = None;
            let mut mode = None;
            let mut wrapper_script = None;
            let mut wrapper_silent = false;
            let mut cli_alias = None;
            let mut cli_alias_search_path = None;
            let mut placement_review = false;
            let mut program_explicit = false;
            let mut review_bases: [Option<PathBuf>; 4] = [None, None, None, None];
            let mut unchosen_bases = None;
            let mut review_transition = None;
            let mut review_prior = None;
            let mut review_operation = None;
            let mut initial_handoff = false;
            let mut wait_until = None;
            let mut project_locations = false;
            let mut installed_program = None;
            let mut projection_directory = None;
            let mut rest = arguments[1..].iter();
            while let Some(flag) = rest.next() {
                match flag.to_str() {
                    Some("--operation") if operation.is_none() => {
                        operation = Some(PathBuf::from(
                            rest.next()
                                .context("role_admission_refused: missing role argument value")?,
                        ));
                    }
                    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
                    Some("--fixture-i4-root") if fixture_root.is_none() => {
                        fixture_root = Some(PathBuf::from(
                            rest.next()
                                .context("role_admission_refused: missing fixture root")?,
                        ));
                    }
                    Some("--recovery-field") if mode.is_none() => {
                        let field = rest
                            .next()
                            .and_then(|value| value.to_str())
                            .context("role_admission_refused: recovery field required")?
                            .parse()?;
                        mode = Some(crate::setup_role::SetupMode::RecoveryField(field));
                    }
                    Some("--cli-alias") if cli_alias.is_none() => {
                        let name = rest
                            .next()
                            .and_then(|value| value.to_str())
                            .context("role_admission_refused: CLI alias name required")?;
                        ensure!(
                            !name.is_empty()
                                && name.len() <= 32
                                && name.as_bytes()[0].is_ascii_alphabetic()
                                && name.bytes().all(|byte| byte.is_ascii_alphanumeric()
                                    || matches!(byte, b'_' | b'-')),
                            "role_admission_refused: invalid CLI alias name"
                        );
                        cli_alias =
                            Some(crate::setup_role::CliAliasSelection::Named(name.to_owned()));
                    }
                    Some("--no-cli-alias") if cli_alias.is_none() => {
                        cli_alias = Some(crate::setup_role::CliAliasSelection::None);
                    }
                    Some("--auto-cli-alias") if cli_alias.is_none() => {
                        cli_alias = Some(crate::setup_role::CliAliasSelection::Auto);
                    }
                    Some("--cli-alias-search-path") if cli_alias_search_path.is_none() => {
                        let value = rest
                            .next()
                            .and_then(|value| value.to_str())
                            .context("role_admission_refused: CLI alias search path required")?;
                        ensure!(
                            value.len() <= 32768 && !value.contains('\0'),
                            "role_admission_refused: invalid CLI alias search path"
                        );
                        cli_alias_search_path = Some(value.to_owned());
                    }
                    Some("--probe-cli-alias") if mode.is_none() => {
                        mode = Some(crate::setup_role::SetupMode::AliasProbe);
                    }
                    Some("--wrapper-silent") if !wrapper_silent => {
                        wrapper_silent = true;
                    }
                    Some("--wrapper-lease-script") if mode.is_none() => {
                        let script = PathBuf::from(
                            rest.next()
                                .context("role_admission_refused: wrapper script required")?,
                        );
                        ensure!(
                            script.is_absolute(),
                            "role_admission_refused: wrapper script must be absolute"
                        );
                        wrapper_script = Some(script);
                        mode = Some(crate::setup_role::SetupMode::WrapperLease);
                    }
                    Some("--managed-placement-review") if !placement_review => {
                        placement_review = true;
                    }
                    Some("--review-program-explicit") if !program_explicit => {
                        program_explicit = true;
                    }
                    Some(flag) if REVIEW_BASE_FLAGS.contains(&flag) => {
                        let role = REVIEW_BASE_FLAGS
                            .iter()
                            .position(|name| *name == flag)
                            .unwrap();
                        ensure!(
                            review_bases[role].is_none(),
                            "role_admission_refused: duplicate review base"
                        );
                        let base = PathBuf::from(
                            rest.next()
                                .context("role_admission_refused: missing review base")?,
                        );
                        ensure!(
                            base.is_absolute(),
                            "role_admission_refused: review base must be absolute"
                        );
                        review_bases[role] = Some(base);
                    }
                    // The bases that the page shows and nobody chose, as roles.
                    Some("--review-unchosen-bases") if unchosen_bases.is_none() => {
                        let value = rest
                            .next()
                            .and_then(|arg| arg.to_str())
                            .context("role_admission_refused: missing unchosen review bases")?;
                        let mut unchosen = [false; 4];
                        for name in value.split(',') {
                            let role = ["data", "state", "cache", "logs"]
                                .iter()
                                .position(|role| *role == name)
                                .filter(|role| !unchosen[*role])
                                .context("role_admission_refused: invalid unchosen review base")?;
                            unchosen[role] = true;
                        }
                        unchosen_bases = Some(unchosen);
                    }
                    Some("--review-transition") if review_transition.is_none() => {
                        let value = rest
                            .next()
                            .and_then(|arg| arg.to_str())
                            .context("role_admission_refused: missing review transition")?;
                        review_transition = Some(
                            Transition::parse(value)
                                .context("role_admission_refused: invalid review transition")?,
                        );
                    }
                    Some("--review-prior-record-sha256") if review_prior.is_none() => {
                        let value = rest
                            .next()
                            .and_then(|arg| arg.to_str())
                            .context("role_admission_refused: missing prior record identity")?;
                        review_prior = Some(if value == "none" {
                            None
                        } else {
                            Some(value.parse()?)
                        });
                    }
                    Some("--review-operation-sha256") if review_operation.is_none() => {
                        review_operation = Some(
                            rest.next()
                                .and_then(|arg| arg.to_str())
                                .context("role_admission_refused: missing operation identity")?
                                .parse()?,
                        );
                    }
                    Some("--initial-lease-handoff") if !initial_handoff => {
                        initial_handoff = true;
                    }
                    Some("--wait-until") if wait_until.is_none() => {
                        wait_until = Some(
                            rest.next()
                                .and_then(|arg| arg.to_str())
                                .context("role_admission_refused: missing wait limit")?
                                .parse()
                                .context("role_admission_refused: invalid wait limit")?,
                        );
                    }
                    Some("--project-installed-locations") if !project_locations => {
                        project_locations = true;
                    }
                    Some("--installed-program") if installed_program.is_none() => {
                        installed_program = Some(PathBuf::from(
                            rest.next()
                                .context("role_admission_refused: missing installed program")?,
                        ));
                    }
                    Some("--projection-dir") if projection_directory.is_none() => {
                        projection_directory = Some(PathBuf::from(
                            rest.next()
                                .context("role_admission_refused: missing projection directory")?,
                        ));
                    }
                    Some("--plan") if mode.is_none() => {
                        mode = Some(crate::setup_role::SetupMode::Plan);
                    }
                    Some("--retire-predecessor") if mode.is_none() => {
                        mode = Some(crate::setup_role::SetupMode::RetirePredecessor);
                    }
                    Some("--prepare") if mode.is_none() => {
                        mode = Some(crate::setup_role::SetupMode::Prepare);
                    }
                    Some("--confirm-review") if mode.is_none() => {
                        mode = Some(crate::setup_role::SetupMode::ConfirmReview);
                    }
                    Some("--retire-finished-setup") if mode.is_none() => {
                        mode = Some(crate::setup_role::SetupMode::RetireFinishedSetup);
                    }
                    Some("--report-complete") if mode.is_none() => {
                        mode = Some(crate::setup_role::SetupMode::Report { failed: false });
                    }
                    Some("--report-failure") if mode.is_none() => {
                        mode = Some(crate::setup_role::SetupMode::Report { failed: true });
                    }
                    Some("--seal-inno") if mode.is_none() => {
                        mode = Some(crate::setup_role::SetupMode::SealInno);
                    }
                    Some("--finish-inno-removal") if mode.is_none() => {
                        mode = Some(crate::setup_role::SetupMode::FinishInnoRemoval);
                    }
                    Some("--admit-removal") if mode.is_none() => {
                        mode = Some(crate::setup_role::SetupMode::AdmitRemoval);
                    }
                    _ => bail!("role_admission_refused: unexpected role argument"),
                }
            }
            ensure!(
                !wrapper_silent || mode == Some(crate::setup_role::SetupMode::WrapperLease),
                "role_admission_refused: --wrapper-silent requires wrapper lease script"
            );
            let mode = mode.unwrap_or(crate::setup_role::SetupMode::Complete);
            ensure!(
                wait_until.is_none()
                    || matches!(
                        mode,
                        crate::setup_role::SetupMode::ConfirmReview
                            | crate::setup_role::SetupMode::RetirePredecessor
                            | crate::setup_role::SetupMode::Prepare
                    ),
                "role_admission_refused: a wait limit requires a step that admits setup"
            );
            let selects_alias = matches!(
                cli_alias,
                Some(
                    crate::setup_role::CliAliasSelection::Named(_)
                        | crate::setup_role::CliAliasSelection::Auto
                )
            );
            ensure!(
                selects_alias == cli_alias_search_path.is_some(),
                "role_admission_refused: named or automatic CLI alias requires exactly one search path"
            );
            ensure!(
                cli_alias.is_none()
                    || matches!(
                        mode,
                        crate::setup_role::SetupMode::Prepare
                            | crate::setup_role::SetupMode::AliasProbe
                            | crate::setup_role::SetupMode::WrapperLease
                    ),
                "role_admission_refused: CLI alias selection requires prepare, wrapper lease or probe"
            );
            ensure!(
                mode != crate::setup_role::SetupMode::AliasProbe || selects_alias,
                "role_admission_refused: CLI alias probe requires named or automatic selection"
            );
            let has_review_args = review_transition.is_some()
                || review_prior.is_some()
                || review_operation.is_some()
                || initial_handoff;
            let base_count = review_bases.iter().flatten().count();
            ensure!(
                unchosen_bases.is_none() || base_count == 4,
                "role_admission_refused: unchosen review bases require all four bases"
            );
            let unchosen = unchosen_bases.unwrap_or_default();
            let managed_placement = if mode == SetupMode::RetireFinishedSetup {
                ensure!(
                    !project_locations
                        && installed_program.is_none()
                        && !placement_review
                        && !has_review_args
                        && !program_explicit
                        && base_count == 0,
                    "role_admission_refused: finished setup cleanup takes no placement values"
                );
                if let Some(directory) = projection_directory {
                    ensure!(
                        cfg!(windows) && directory.is_absolute(),
                        "role_admission_refused: cleanup notice directory must be absolute on Windows"
                    );
                    Some(ManagedPlacement::CleanupNotice(directory))
                } else {
                    None
                }
            } else if project_locations {
                ensure!(
                    mode == SetupMode::Complete
                        && !has_review_args
                        && !placement_review
                        && !program_explicit
                        && base_count == 0
                        && cli_alias.is_none(),
                    "role_admission_refused: installed location projection takes only program and directory"
                );
                let program = installed_program
                    .context("role_admission_refused: installed program required")?;
                let directory = projection_directory
                    .context("role_admission_refused: projection directory required")?;
                ensure!(
                    program.is_absolute() && directory.is_absolute(),
                    "role_admission_refused: projection paths must be absolute"
                );
                Some(ManagedPlacement::InstalledLocations { program, directory })
            } else {
                ensure!(
                    installed_program.is_none() && projection_directory.is_none(),
                    "role_admission_refused: installed projection paths require --project-installed-locations"
                );
                if placement_review {
                    ensure!(
                        mode == SetupMode::Plan && !has_review_args,
                        "role_admission_refused: placement review requires Plan without initial placement arguments"
                    );
                    Some(ManagedPlacement::Review {
                        bases: review_bases,
                        unchosen,
                        program_explicit,
                    })
                } else if has_review_args {
                    ensure!(
                        !program_explicit
                            && matches!(
                                mode,
                                SetupMode::Prepare
                                    | SetupMode::ConfirmReview
                                    | SetupMode::WrapperLease
                            )
                            && initial_handoff == review_operation.is_some()
                            && (!initial_handoff || mode == SetupMode::Prepare),
                        "role_admission_refused: invalid initial placement arguments"
                    );
                    let transition = review_transition
                        .context("role_admission_refused: review transition required")?;
                    let prior_digest = review_prior
                        .context("role_admission_refused: prior record identity required")?;
                    ensure!(
                        base_count
                            == if transition == Transition::Retain {
                                0
                            } else {
                                4
                            }
                            && prior_digest.is_none() == (transition == Transition::Fresh),
                        "role_admission_refused: incomplete reviewed placement"
                    );
                    Some(ManagedPlacement::Initial(ReviewedPlacement {
                        bases: review_bases,
                        unchosen,
                        transition,
                        prior_digest,
                        operation_digest: review_operation,
                    }))
                } else {
                    ensure!(
                        mode != SetupMode::ConfirmReview,
                        "role_admission_refused: a review can only be confirmed with its values"
                    );
                    ensure!(
                        !program_explicit && base_count == 0,
                        "role_admission_refused: review values require native placement review"
                    );
                    None
                }
            };
            let operation = operation.context("role_admission_refused: --operation is required")?;
            ensure!(
                operation.is_absolute(),
                "role_admission_refused: --operation must be absolute"
            );
            let request = crate::setup_role::SetupRequest {
                operation,
                mode,
                wrapper_script,
                wrapper_silent,
                cli_alias,
                cli_alias_search_path,
                managed_placement,
                wait_until,
            };
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            if let Some(root) = fixture_root {
                ensure!(
                    root.is_absolute(),
                    "role_admission_refused: fixture root must be absolute"
                );
                return Ok(RoleRequest::PortableFixtureSetup { request, root });
            }
            Ok(RoleRequest::Setup(request))
        }
        "service-login-current" => {
            ensure!(
                arguments.len() == 1,
                "role_admission_refused: static login takes no arguments"
            );
            Ok(RoleRequest::ServiceLoginCurrent)
        }
        "service-login-control" => {
            let (mut id, mut action, mut operation) = (None, None, None);
            let mut rest = arguments[1..].iter();
            while let Some(flag) = rest.next() {
                let value = rest
                    .next()
                    .context("role_admission_refused: missing login control argument")?;
                match flag.to_str() {
                    Some("--install-id") if id.is_none() => {
                        id = Some(
                            value
                                .to_str()
                                .and_then(|value| value.parse::<Incarnation>().ok())
                                .context("role_admission_refused: invalid install ID")?,
                        )
                    }
                    Some("--action") if action.is_none() => {
                        let value = value
                            .to_str()
                            .context("role_admission_refused: invalid action")?;
                        ensure!(
                            matches!(value, "status" | "register" | "unregister"),
                            "role_admission_refused: invalid login action"
                        );
                        action = Some(value.to_owned());
                    }
                    Some("--operation") if operation.is_none() => {
                        let path = PathBuf::from(value);
                        ensure!(
                            path.is_absolute(),
                            "role_admission_refused: operation must be absolute"
                        );
                        operation = Some(path);
                    }
                    _ => bail!("role_admission_refused: unexpected login control argument"),
                }
            }
            Ok(RoleRequest::ServiceLoginControl {
                install_id: id.context("role_admission_refused: install ID required")?,
                action: action.context("role_admission_refused: action required")?,
                operation: operation.context("role_admission_refused: operation required")?,
            })
        }
        "service-login" => {
            let mut install_id = None;
            let mut rest = arguments[1..].iter();
            while let Some(flag) = rest.next() {
                let value = rest
                    .next()
                    .context("role_admission_refused: missing role argument value")?;
                match flag.to_str() {
                    Some("--install-id") if install_id.is_none() => {
                        install_id = Some(
                            value
                                .to_str()
                                .and_then(|value| value.parse::<Incarnation>().ok())
                                .context("role_admission_refused: invalid --install-id")?,
                        );
                    }
                    _ => bail!("role_admission_refused: unexpected role argument"),
                }
            }
            Ok(RoleRequest::ServiceLogin {
                install_id: install_id
                    .context("role_admission_refused: --install-id is required")?,
            })
        }
        // The binary dispatches the interim role before role parsing.
        INTERIM => bail!("role_admission_refused: {INTERIM} is dispatched by the airk binary"),
        name if ROLES.contains(&name) => bail!("role_not_available: {name}"),
        _ => bail!("role_admission_refused: unknown private role"),
    }
}

/// The start-request file for `nonce` under a control root.
pub fn start_request_path(runtime_dir: &Path, nonce: Incarnation) -> PathBuf {
    runtime_dir.join("start").join(format!("{nonce}.json"))
}

/// Atomically take the single-use start request: rename it out of the way so a
/// second consumer finds nothing, check ownership, read it, then delete it.
/// The request is consumed even when it then fails validation.
pub fn consume_start_request(
    runtime_dir: &Path,
    nonce: Incarnation,
    now_unix_ms: u64,
) -> Result<StartMode> {
    let path = start_request_path(runtime_dir, nonce);
    let taken = path.with_extension("json.consumed");
    std::fs::rename(&path, &taken)
        .context("role_admission_refused: start request missing or already consumed")?;
    let result = (|| -> Result<StartMode> {
        require_owner_private(&taken)?;
        let mut bytes = Vec::new();
        std::fs::File::open(&taken)?
            .take(MAX_START_REQUEST_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        let request = StartRequest::decode(&bytes, nonce, now_unix_ms)
            .map_err(|refusal| anyhow::anyhow!("role_admission_refused: {}", refusal.code()))?;
        Ok(request.mode)
    })();
    let removed = std::fs::remove_file(&taken);
    let mode = result?;
    removed.context("role_admission_refused: start request could not be removed")?;
    Ok(mode)
}

/// The platform owner-private file check (`airk-ipc`, U84).
fn require_owner_private(path: &Path) -> Result<()> {
    crate::local_ipc::require_owner_private(path)
        .context("role_admission_refused: start request is not owner-private")
}

fn now_unix_ms() -> Result<u64> {
    Ok(u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis(),
    )?)
}

async fn run_detached(runtime_dir: &Path, nonce: Incarnation) -> Result<()> {
    let mode = consume_start_request(runtime_dir, nonce, now_unix_ms()?)?;
    // U89: the service uses the installed record's log location.
    crate::service_locations::adopt_for_control(
        runtime_dir,
        crate::setup_role::installed_locations()?,
    )?;
    crate::service_runtime::serve_admitted(runtime_dir, mode).await
}

/// Run an admitted role.
pub async fn run(request: RoleRequest) -> Result<()> {
    match request {
        RoleRequest::ServiceDetached { runtime_dir, nonce } => {
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            {
                crate::service_runtime::admit_required_runtime_fixture(&runtime_dir)?;
                starter_job_fixture::watch_controller()?;
            }
            run_detached(&runtime_dir, nonce).await
        }
        RoleRequest::ExtractedService { runtime_dir, nonce } => {
            let package = airk_ipc::portable::Package::verify(
                &std::env::current_exe()?,
                airk_ipc::portable::Image::Service,
                env!("CARGO_PKG_VERSION"),
            )?;
            ensure!(
                package.existing_control()?.as_deref() == Some(runtime_dir.as_path()),
                "role_admission_refused: extracted service requires its package control directory"
            );
            let start = airk_process::directory::OpenedDirectory::open(&runtime_dir.join("start"))?;
            airk_ipc::endpoint::require_private_directory_handle(start.as_file())?;
            let mode = consume_start_request(&runtime_dir, nonce, now_unix_ms()?)?;
            crate::service_runtime::serve_portable(&package, mode).await
        }
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        RoleRequest::PortableFixtureDetached {
            runtime_dir,
            nonce,
            root,
        } => {
            crate::setup_role::portable_fixture::admit_runtime(&root, &runtime_dir)?;
            run_detached(&runtime_dir, nonce).await
        }
        RoleRequest::ObserveRuntimeBuild => {
            let observation = crate::runtime_metadata::process();
            serde_json::to_writer(std::io::stdout().lock(), &observation)?;
            Ok(())
        }
        RoleRequest::ServiceForeground {
            runtime_dir,
            idle_exit_seconds,
        } => {
            // The single-instance lease and the owner-only control root are
            // the service's own admission, exactly as `airk serve` had them.
            crate::service_runtime::serve_foreground(
                &runtime_dir,
                idle_exit_seconds.map(std::time::Duration::from_secs),
            )
            .await
        }
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        RoleRequest::ServiceI4Fixture {
            runtime_dir,
            fixture_root,
            idle_exit_seconds,
        } => {
            crate::service_runtime::serve_i4_fixture(
                &runtime_dir,
                &fixture_root,
                idle_exit_seconds.map(std::time::Duration::from_secs),
            )
            .await
        }
        RoleRequest::RecordError {
            runtime_dir,
            operation,
        } => {
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            crate::service_runtime::admit_required_runtime_fixture(&runtime_dir)?;
            // The control root must already be this user's owner-only root.
            crate::local_ipc::require_existing_root(&runtime_dir)
                .context("role_admission_refused: control root is not owner-only")?;
            // U89: the error goes to the ring the installed service writes.
            crate::service_locations::adopt_for_control(
                &runtime_dir,
                crate::setup_role::installed_locations()?,
            )?;
            let mut input = Vec::new();
            std::io::stdin()
                .take(airk_core::service::MAX_CLIENT_ERROR_INPUT_BYTES as u64 + 1)
                .read_to_end(&mut input)?;
            ensure!(
                input.len() <= airk_core::service::MAX_CLIENT_ERROR_INPUT_BYTES,
                "client error input exceeds 16 KiB"
            );
            crate::service_logs::record_client_error(&runtime_dir, &operation, &input)
        }
        RoleRequest::SavedServiceState { runtime_dir } => {
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            crate::service_runtime::admit_required_runtime_fixture(&runtime_dir)?;
            crate::local_ipc::require_existing_root(&runtime_dir)
                .context("role_admission_refused: control root is not owner-only")?;
            // Read-only: no lease, no migration and no new file.
            let stopped = airk_store::service::registry::ServiceRegistry::open_saved(&runtime_dir)?
                .service_explicitly_stopped()?;
            println!("{}", serde_json::json!({"explicitly_stopped": stopped}));
            Ok(())
        }
        RoleRequest::Setup(request) => crate::setup_role::run(request).await,
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        RoleRequest::PortableFixtureSetup { request, root } => {
            crate::setup_role::portable_fixture::run(&root, request).await
        }
        RoleRequest::ServiceLoginCurrent => crate::setup_role::serve_login_current().await,
        RoleRequest::ServiceLoginControl {
            install_id,
            action,
            operation,
        } => crate::setup_role::control_login(install_id, &action, &operation),
        RoleRequest::ServiceLogin { install_id } => {
            crate::setup_role::serve_login(install_id).await
        }
    }
}

#[cfg(test)]
mod tests;
