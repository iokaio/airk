// SPDX-License-Identifier: Apache-2.0
//! Native review, submission and browser confirmation shared by feedback entry points.
#[cfg(windows)]
pub(crate) mod browser;
mod custody;
pub(crate) mod form;
pub(crate) mod gh;

use form::{Diagnostics, Draft, NOTICE, PrepareError, Review, Tracker};
pub(crate) use gh::Outcome;
use std::{
    ffi::OsStr,
    io::{self, IsTerminal},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub(crate) const DUPLICATE_WARNING: &str = "An earlier Submit of this exact feedback may have posted. Check the tracker before posting again.";

pub(crate) struct Confirmed<'a> {
    pub(crate) review: &'a Review,
    pub(crate) duplicate_risk_digest: Option<&'a str>,
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub(crate) struct OwnerSubmission {
    pub(crate) status: &'static str,
    pub(crate) message: &'static str,
    pub(crate) issue_url: Option<String>,
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub(crate) fn prepare_owner(
    draft: crate::contract::workbench_owner::WorkbenchFeedbackDraft,
    client: &'static str,
) -> Result<Review, PrepareError> {
    let tracker = Tracker::release().ok_or(PrepareError::Body)?;
    Review::prepare(
        tracker,
        Draft {
            kind: draft.kind.into(),
            title: draft.title,
            fields: draft.fields,
            diagnostics: draft.include_diagnostics.then(|| Diagnostics {
                version: env!("CARGO_PKG_VERSION"),
                build: crate::own_digest().filter(|digest| !digest.is_empty()),
                platform: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
                client,
            }),
        },
    )
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub(crate) fn submit_owner(
    review: &Review,
    duplicate_risk_digest: Option<&str>,
) -> OwnerSubmission {
    let Ok(confirmed) = confirm_owner(review, duplicate_risk_digest) else {
        return owner_result(Outcome::SecretsDetected);
    };
    owner_result(submit(confirmed))
}

#[cfg(any(test, windows, target_os = "linux", target_os = "macos"))]
pub(crate) fn confirm_owner<'a>(
    review: &'a Review,
    duplicate_risk_digest: Option<&'a str>,
) -> Result<Confirmed<'a>, Outcome> {
    if !review.redactions().is_empty() {
        return Err(Outcome::SecretsDetected);
    }
    Ok(Confirmed {
        review,
        duplicate_risk_digest,
    })
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub(crate) fn owner_result(outcome: Outcome) -> OwnerSubmission {
    OwnerSubmission {
        status: outcome.status(),
        message: outcome.description(),
        issue_url: match outcome {
            Outcome::Posted(url) => Some(url),
            _ => None,
        },
    }
}

pub(crate) fn confirm<'a>(
    review: &'a Review,
    redactions_accepted: bool,
    code: &str,
    answer: &str,
) -> Option<Confirmed<'a>> {
    (answer.strip_prefix("submit ") == Some(code)
        && (review.redactions().is_empty() || redactions_accepted)
        && review.checked_payload().is_some())
    .then_some(Confirmed {
        review,
        duplicate_risk_digest: None,
    })
}

pub(crate) fn show_review(output: &mut dyn io::Write, review: &Review) -> io::Result<()> {
    let (title, body) = review.checked_payload().ok_or(io::ErrorKind::InvalidData)?;
    writeln!(
        output,
        "\n{NOTICE}\nDestination: https://{}\nExact title ({} bytes):\n{title}\nExact issue body ({} bytes):\n{body}",
        review.tracker().repository(),
        title.len(),
        body.len()
    )?;
    for item in review.redactions() {
        writeln!(output, "Redacted {} ({:?})", item.field, item.rule)?;
    }
    output.flush()
}

pub(crate) fn submit(confirmed: Confirmed<'_>) -> Outcome {
    let Ok(directory) = airk_process::user_folders::home() else {
        return Outcome::Refused;
    };
    let Ok(workspace) = std::env::current_dir() else {
        return Outcome::Refused;
    };
    submit_in(
        confirmed,
        std::env::var_os("PATH").as_deref(),
        &workspace,
        &directory,
    )
}

pub(crate) fn submit_in(
    confirmed: Confirmed<'_>,
    path: Option<&OsStr>,
    workspace: &Path,
    directory: &Path,
) -> Outcome {
    submit_with_budget(
        confirmed,
        path,
        workspace,
        directory,
        Duration::from_secs(30),
    )
}

fn now_seconds() -> anyhow::Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

pub(crate) fn submit_with_budget(
    confirmed: Confirmed<'_>,
    path: Option<&OsStr>,
    workspace: &Path,
    directory: &Path,
    timeout: Duration,
) -> Outcome {
    if confirmed.review.checked_payload().is_none() {
        return Outcome::Refused;
    }
    let Some(path) = path else {
        return Outcome::Missing;
    };
    let Some(_guard) = submit_lock(directory) else {
        return Outcome::Refused;
    };
    let digest = confirmed.review.digest();
    let (Ok(mut custody), Ok(now)) = (custody::Custody::open(directory), now_seconds()) else {
        return Outcome::CustodyUnavailable;
    };
    let pending = custody.pending(&digest, now);
    match confirmed.duplicate_risk_digest {
        Some(ack) if ack != digest || !pending => return Outcome::StaleConfirmation,
        None if pending => return Outcome::DuplicateRisk,
        _ => {}
    }
    gh::deliver(confirmed, path, workspace, directory, timeout, || {
        let now = now_seconds().map_err(|_| Outcome::CustodyUnavailable)?;
        custody
            .dispatch(digest, now)
            .map_err(|_| Outcome::CustodyUnavailable)
    })
}

pub(crate) fn submit_lock(directory: &Path) -> Option<std::fs::File> {
    use airk_ipc::{endpoint, private_record};
    let root = airk_process::directory::OpenedDirectory::open(directory).ok()?;
    endpoint::require_protected_parent_handle(root.as_file()).ok()?;
    let path = directory.join(".airk-feedback-submit.lock");
    if path.try_exists().ok()? {
        private_record::require_regular_unlinked(&path).ok()?;
    }
    let mut options = std::fs::File::options();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000);
    }
    let file = options.open(&path).ok()?;
    private_record::require_regular_unlinked(&path).ok()?;
    file.try_lock().ok()?;
    Some(file)
}

pub(crate) fn new_attempt() -> io::Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes)
        .map_err(|_| io::Error::other("could not create a feedback attempt"))?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}

pub(crate) fn foreground_console() -> bool {
    io::stdin().is_terminal()
        && io::stdout().is_terminal()
        && io::stderr().is_terminal()
        && native_console()
}

#[cfg(unix)]
fn native_console() -> bool {
    // SAFETY: the terminal and process-group queries only read this process's OS state.
    unsafe { libc::tcgetpgrp(libc::STDIN_FILENO) == libc::getpgrp() }
}

#[cfg(windows)]
fn native_console() -> bool {
    // SAFETY: the query writes at most one process ID into this live buffer.
    let mut pid = 0;
    unsafe { windows_sys::Win32::System::Console::GetConsoleProcessList(&mut pid, 1) != 0 }
}
