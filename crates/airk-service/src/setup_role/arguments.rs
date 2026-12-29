// SPDX-License-Identifier: Apache-2.0
//! Syntax of the private setup role. Authority checks belong to setup execution.
use super::{ManagedPlacement, ReviewedPlacement, SetupMode, SetupRequest, Transition};
use anyhow::{Context, Result, bail, ensure};
use std::{ffi::OsString, path::PathBuf};

/// Parse the arguments following the private `setup` role name.
pub fn parse_arguments(arguments: &[OsString]) -> Result<(SetupRequest, Option<PathBuf>)> {
    const REVIEW_BASE_FLAGS: [&str; 4] = [
        "--review-data-base",
        "--review-state-base",
        "--review-cache-base",
        "--review-logs-base",
    ];
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    let mut fixture_root = None;
    #[cfg(not(all(windows, debug_assertions, feature = "test-i4-fixture")))]
    let fixture_root: Option<PathBuf> = None;
    let mut operation = None;
    let mut mode = None;
    let mut wrapper_script = None;
    let mut wrapper_silent = false;
    let mut confirm_settings_reset = false;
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
    let mut rest = arguments.iter();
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
                mode = Some(super::SetupMode::RecoveryField(field));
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
                cli_alias = Some(super::CliAliasSelection::Named(name.to_owned()));
            }
            Some("--no-cli-alias") if cli_alias.is_none() => {
                cli_alias = Some(super::CliAliasSelection::None);
            }
            Some("--auto-cli-alias") if cli_alias.is_none() => {
                cli_alias = Some(super::CliAliasSelection::Auto);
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
                mode = Some(super::SetupMode::AliasProbe);
            }
            Some("--confirm-damaged-state-reset") if !confirm_settings_reset => {
                confirm_settings_reset = true;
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
                mode = Some(super::SetupMode::WrapperLease);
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
                mode = Some(super::SetupMode::Plan);
            }
            Some("--retire-predecessor") if mode.is_none() => {
                mode = Some(super::SetupMode::RetirePredecessor);
            }
            Some("--prepare") if mode.is_none() => {
                mode = Some(super::SetupMode::Prepare);
            }
            Some("--restore-settings-folders") if mode.is_none() => {
                mode = Some(super::SetupMode::RestoreSettings);
            }
            Some("--confirm-review") if mode.is_none() => {
                mode = Some(super::SetupMode::ConfirmReview);
            }
            Some("--retire-finished-setup") if mode.is_none() => {
                mode = Some(super::SetupMode::RetireFinishedSetup);
            }
            Some("--report-complete") if mode.is_none() => {
                mode = Some(super::SetupMode::Report { failed: false });
            }
            Some("--report-failure") if mode.is_none() => {
                mode = Some(super::SetupMode::Report { failed: true });
            }
            Some("--seal-inno") if mode.is_none() => {
                mode = Some(super::SetupMode::SealInno);
            }
            Some("--finish-inno-removal") if mode.is_none() => {
                mode = Some(super::SetupMode::FinishInnoRemoval);
            }
            Some("--admit-removal") if mode.is_none() => {
                mode = Some(super::SetupMode::AdmitRemoval);
            }
            _ => bail!("role_admission_refused: unexpected role argument"),
        }
    }
    ensure!(
        !wrapper_silent
            || matches!(
                mode,
                Some(
                    super::SetupMode::WrapperLease
                        | super::SetupMode::Plan
                        | super::SetupMode::ConfirmReview
                        | super::SetupMode::Prepare
                )
            ),
        "role_admission_refused: --wrapper-silent requires wrapper lease script"
    );
    let mode = mode.unwrap_or(super::SetupMode::Complete);
    ensure!(
        wait_until.is_none()
            || matches!(
                mode,
                super::SetupMode::ConfirmReview
                    | super::SetupMode::RetirePredecessor
                    | super::SetupMode::Prepare
            ),
        "role_admission_refused: a wait limit requires a step that admits setup"
    );
    let selects_alias = matches!(
        cli_alias,
        Some(super::CliAliasSelection::Named(_) | super::CliAliasSelection::Auto)
    );
    ensure!(
        selects_alias == cli_alias_search_path.is_some(),
        "role_admission_refused: named or automatic CLI alias requires exactly one search path"
    );
    ensure!(
        cli_alias.is_none()
            || matches!(
                mode,
                super::SetupMode::Prepare
                    | super::SetupMode::AliasProbe
                    | super::SetupMode::WrapperLease
            ),
        "role_admission_refused: CLI alias selection requires prepare, wrapper lease or probe"
    );
    ensure!(
        mode != super::SetupMode::AliasProbe || selects_alias,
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
        let program =
            installed_program.context("role_admission_refused: installed program required")?;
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
                        SetupMode::Prepare | SetupMode::ConfirmReview | SetupMode::WrapperLease
                    )
                    && initial_handoff == review_operation.is_some()
                    && (!initial_handoff || mode == SetupMode::Prepare),
                "role_admission_refused: invalid initial placement arguments"
            );
            let transition =
                review_transition.context("role_admission_refused: review transition required")?;
            let prior_digest =
                review_prior.context("role_admission_refused: prior record identity required")?;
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
    ensure!(
        !confirm_settings_reset
            || matches!(
                mode,
                super::SetupMode::ConfirmReview
                    | super::SetupMode::Prepare
                    | super::SetupMode::WrapperLease
            ),
        "role_admission_refused: confirming damaged settings requires a reviewed setup"
    );
    let request = SetupRequest {
        operation,
        mode,
        wrapper_script,
        wrapper_silent,
        confirm_settings_reset,
        cli_alias,
        cli_alias_search_path,
        managed_placement,
        wait_until,
    };
    if let Some(root) = &fixture_root {
        ensure!(
            root.is_absolute(),
            "role_admission_refused: fixture root must be absolute"
        );
    }
    Ok((request, fixture_root))
}
