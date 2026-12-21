// SPDX-License-Identifier: Apache-2.0

use super::Confirmed;
use airk_process::bounded_command::{Invocation, execute_with_stdout, execute_with_timeout};
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Posted(String),
    Missing,
    SignedOut,
    Unsupported,
    AuthFailed,
    Refused,
    #[cfg(any(test, windows, target_os = "linux", target_os = "macos"))]
    SecretsDetected,
    CustodyUnavailable,
    DuplicateRisk,
    StaleConfirmation,
    RateLimited,
    Rejected,
    Uncertain,
}

impl Outcome {
    pub(crate) fn status(&self) -> &'static str {
        match self {
            Self::Posted(_) => "posted",
            Self::Missing => "gh_missing",
            Self::SignedOut => "gh_signed_out",
            Self::Unsupported => "gh_unsupported",
            Self::AuthFailed => "gh_auth_check_failed",
            Self::Refused => "feedback_refused",
            #[cfg(any(test, windows, target_os = "linux", target_os = "macos"))]
            Self::SecretsDetected => "feedback_secrets_detected",
            Self::CustodyUnavailable => "feedback_custody_unavailable",
            Self::DuplicateRisk => "feedback_duplicate_risk_unconfirmed",
            Self::StaleConfirmation => "feedback_review_stale",
            Self::RateLimited => "feedback_rate_limited",
            Self::Rejected => "feedback_rejected",
            Self::Uncertain => "feedback_outcome_unknown",
        }
    }

    pub(crate) fn description(&self) -> &'static str {
        match self {
            Self::Posted(_) => "The public issue was posted.",
            Self::Missing => "GitHub CLI was not found on PATH.",
            Self::SignedOut => {
                "Sign in yourself with gh auth login --hostname github.com, or post the reviewed text on GitHub."
            }
            Self::Unsupported => {
                "The installed GitHub CLI does not support the required noninteractive sign-in check."
            }
            Self::AuthFailed => {
                "Could not check GitHub sign-in. Check the connection and the active GitHub CLI account."
            }
            Self::Refused => {
                "AIRK could not obtain exclusive submission access or verify the reviewed issue."
            }
            #[cfg(any(test, windows, target_os = "linux", target_os = "macos"))]
            Self::SecretsDetected => "Remove the detected secret and review the issue again.",
            Self::CustodyUnavailable => {
                "AIRK could not verify the private feedback dispatch record."
            }
            Self::DuplicateRisk => super::DUPLICATE_WARNING,
            Self::StaleConfirmation => "Prepare and review the exact feedback text again.",
            Self::RateLimited => "GitHub is rate limiting this request. Wait before trying again.",
            Self::Rejected => {
                "GitHub rejected the issue. Check access to the tracker and whether it accepts issues."
            }
            Self::Uncertain => {
                "The outcome is unknown. Check the tracker for the issue before trying again."
            }
        }
    }

    #[cfg(windows)]
    pub(crate) fn offers_handoff(&self) -> bool {
        matches!(self, Self::Missing | Self::SignedOut)
    }
}

pub(super) fn find(path: &OsStr, workspace: &Path) -> Option<PathBuf> {
    let workspace = workspace.canonicalize().ok()?;
    let filename = if cfg!(windows) { "gh.exe" } else { "gh" };
    std::env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .filter_map(|dir| dir.join(filename).canonicalize().ok())
        .find(|file| {
            if workspace.parent().is_some() && file.starts_with(&workspace) {
                return false;
            }
            let Ok(metadata) = file.metadata() else {
                return false;
            };
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if metadata.permissions().mode() & 0o111 == 0 {
                    return false;
                }
            }
            metadata.is_file()
        })
}

pub(crate) fn deliver(
    confirmation: Confirmed<'_>,
    path: &OsStr,
    workspace: &Path,
    directory: &Path,
    post_timeout: Duration,
    before_post: impl FnOnce() -> Result<(), Outcome>,
) -> Outcome {
    let review = confirmation.review;
    if review.checked_payload().is_none() {
        return Outcome::Refused;
    }
    let Some(program) = find(path, workspace) else {
        return Outcome::Missing;
    };
    let tracker = review.tracker();
    let auth = invocation(
        &program,
        directory,
        &[
            "auth",
            "status",
            "--active",
            "--hostname",
            tracker.host(),
            "--no-refresh",
        ],
    );
    let Ok(status) = execute_with_timeout(&auth, Duration::from_secs(10)) else {
        return Outcome::AuthFailed;
    };
    if !status.success {
        let error = status.text.to_ascii_lowercase();
        return if error.contains("not logged into any github hosts")
            || error.contains("not logged into github.com")
            || error.contains("not logged in to github.com")
        {
            Outcome::SignedOut
        } else if error.contains("unknown flag") {
            Outcome::Unsupported
        } else {
            Outcome::AuthFailed
        };
    }

    let Some((title, body)) = review.checked_payload() else {
        return Outcome::Refused;
    };
    let mut post = invocation(
        &program,
        directory,
        &[
            "issue",
            "create",
            "--repo",
            &tracker.repository(),
            &format!("--title={title}"),
            "--body-file",
            "-",
        ],
    );
    post.input = Some(body.as_bytes().to_vec());
    if let Err(outcome) = before_post() {
        return outcome;
    }
    let Ok(result) = execute_with_stdout(&post, post_timeout) else {
        return Outcome::Uncertain;
    };
    if result.output.success {
        return tracker
            .issue_link(&result.stdout)
            .map_or(Outcome::Uncertain, Outcome::Posted);
    }
    let error = result.output.text.to_ascii_lowercase();
    if error.contains("rate limit") || error.contains("http 429") {
        Outcome::RateLimited
    } else if [
        "http 403",
        "http 404",
        "http 422",
        "could not resolve to a repository",
        "issues are disabled",
    ]
    .iter()
    .any(|known| error.contains(known))
    {
        Outcome::Rejected
    } else {
        Outcome::Uncertain
    }
}

fn invocation(program: &Path, directory: &Path, args: &[&str]) -> Invocation {
    let mut invocation = Invocation::new(program, args);
    invocation.directory = Some(directory.into());
    invocation.remove_env = vec![
        "GH_TOKEN",
        "GITHUB_TOKEN",
        "GH_ENTERPRISE_TOKEN",
        "GITHUB_ENTERPRISE_TOKEN",
        "GH_HOST",
        "GH_REPO",
        "GH_DEBUG",
        "DEBUG",
        "GH_FORCE_TTY",
        "GH_CONFIG_DIR",
    ];
    invocation.env = [
        ("GH_PROMPT_DISABLED", "1"),
        ("GH_NO_UPDATE_NOTIFIER", "1"),
        ("GH_TELEMETRY", "false"),
        ("NO_COLOR", "1"),
    ]
    .into_iter()
    .map(|(name, value)| (name.into(), value.into()))
    .collect();
    invocation
}
