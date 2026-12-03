// SPDX-License-Identifier: Apache-2.0
//! Native feedback review and submission. The console owns the interactive gate.

pub(crate) mod form;
mod gh;
#[cfg(test)]
pub(in crate::cli) mod tests;

use super::{Context, Output, fail, json_line};
use crate::contract::{ErrorLine, ExitClass};
use form::{
    Diagnostics, Draft, FIELD_LIMIT, Kind, NOTICE, PrepareError, Review, TITLE_LIMIT, Tracker,
};
use gh::Outcome;
use std::{
    ffi::OsStr,
    io::{self, IsTerminal, Read},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const AUTHORITY_REQUIRED: &str = "Feedback submission requires the foreground interactive console.";

struct Confirmed<'a> {
    review: &'a Review,
}

fn confirm<'a>(
    review: &'a Review,
    redactions_accepted: bool,
    code: &str,
    answer: &str,
) -> Option<Confirmed<'a>> {
    (answer.strip_prefix("submit ") == Some(code)
        && (review.redactions().is_empty() || redactions_accepted)
        && review.checked_payload().is_some())
    .then_some(Confirmed { review })
}

pub(super) fn interactive_required(cx: &mut Context) -> u8 {
    refuse(cx, "feedback_interactive_required", AUTHORITY_REQUIRED)
}

pub(super) fn run(cx: &mut Context) -> u8 {
    run_in_console(cx, foreground_console, submit)
}

fn run_in_console(
    cx: &mut Context,
    is_foreground: impl Fn() -> bool,
    submit: impl FnOnce(Confirmed<'_>) -> Outcome,
) -> u8 {
    if !is_foreground() {
        return interactive_required(cx);
    }
    let Some(tracker) = Tracker::release() else {
        return refuse(
            cx,
            "feedback_tracker_unconfigured",
            "Feedback tracker is not configured.",
        );
    };

    let result = collect_and_submit(cx, tracker, is_foreground, submit);
    match result {
        Ok(code) => code,
        Err(_) => refuse(
            cx,
            "feedback_console_failed",
            "The interactive feedback console could not complete the request.",
        ),
    }
}

fn collect_and_submit(
    cx: &mut Context,
    tracker: Tracker,
    is_foreground: impl Fn() -> bool,
    submit: impl FnOnce(Confirmed<'_>) -> Outcome,
) -> io::Result<u8> {
    loop {
        let Some(draft) = collect(cx)? else {
            return Ok(ExitClass::Success.code());
        };
        let review = match Review::prepare(tracker, draft) {
            Ok(review) => review,
            Err(PrepareError::Field(label)) => {
                writeln!(
                    cx.io.stderr,
                    "{label} is required or exceeds the text limits. Try again."
                )?;
                continue;
            }
            Err(PrepareError::Body) => {
                writeln!(
                    cx.io.stderr,
                    "The issue text failed validation. Adjust the fields and try again."
                )?;
                continue;
            }
        };
        show_review(cx, &review)?;
        if !review.redactions().is_empty() {
            match prompt(
                cx,
                "Type redact to approve the shown removal, edit to revise, or Enter to cancel: ",
                TITLE_LIMIT,
            )?
            .as_deref()
            {
                Some("redact") => (),
                Some("edit") => continue,
                _ => return Ok(ExitClass::Success.code()),
            }
        }
        let attempt = new_attempt()?;
        let code = &attempt[..8];
        let Some(answer) = prompt(
            cx,
            &format!(
                "Type submit {code} to post this public issue, edit to revise, or Enter to cancel: "
            ),
            TITLE_LIMIT,
        )?
        else {
            return Ok(ExitClass::Success.code());
        };
        if answer == "edit" {
            continue;
        }
        if !is_foreground() {
            return Ok(interactive_required(cx));
        }
        let Some(confirmed) = confirm(&review, true, code, &answer) else {
            return Ok(ExitClass::Success.code());
        };
        let outcome = submit(confirmed);
        let code = report(cx, &review, &attempt, &outcome)?;
        if outcome.offers_handoff() {
            offer_handoff(cx, &review)?;
        }
        return Ok(code);
    }
}

fn collect(cx: &mut Context) -> io::Result<Option<Draft>> {
    let kind = match prompt(
        cx,
        "Report type (bug, feature, feedback) or Enter to cancel: ",
        TITLE_LIMIT,
    )?
    .as_deref()
    {
        Some("bug") => Kind::Bug,
        Some("feature") => Kind::Feature,
        Some("feedback") => Kind::Feedback,
        Some("") | None => return Ok(None),
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "unknown report type",
            ));
        }
    };
    writeln!(
        cx.io.stderr,
        "Use fictional examples. Leave out source or record text, prompts, private paths and secrets."
    )?;
    let Some(title) = prompt(cx, "Issue title: ", TITLE_LIMIT)? else {
        return Ok(None);
    };
    let mut fields = Vec::new();
    for (label, required) in kind.fields() {
        let label = format!("{label}{}: ", if *required { "" } else { " (optional)" });
        let Some(value) = prompt(cx, &label, FIELD_LIMIT)? else {
            return Ok(None);
        };
        fields.push(value);
    }
    let diagnostics = (prompt(
        cx,
        "Include AIRK version, build identity, OS/architecture and client? [y/N]: ",
        TITLE_LIMIT,
    )?
    .as_deref()
        == Some("y"))
    .then(|| Diagnostics {
        version: super::VERSION,
        build: super::own_digest().filter(|digest| !digest.is_empty()),
        platform: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        client: "AIRK CLI",
    });
    Ok(Some(Draft {
        kind,
        title,
        fields,
        diagnostics,
    }))
}

fn show_review(cx: &mut Context, review: &Review) -> io::Result<()> {
    let (title, body) = review.checked_payload().ok_or(io::ErrorKind::InvalidData)?;
    writeln!(
        cx.io.stderr,
        "\n{NOTICE}\nDestination: https://{}\nExact title ({} bytes):\n{title}\nExact issue body ({} bytes):\n{body}",
        review.tracker().repository(),
        title.len(),
        body.len()
    )?;
    for item in review.redactions() {
        writeln!(cx.io.stderr, "Redacted {} ({:?})", item.field, item.rule)?;
    }
    cx.io.stderr.flush()
}

fn submit(confirmed: Confirmed<'_>) -> Outcome {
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

fn submit_in(
    confirmed: Confirmed<'_>,
    path: Option<&OsStr>,
    workspace: &Path,
    directory: &Path,
) -> Outcome {
    let Some(_guard) = submit_lock(directory) else {
        return Outcome::Refused;
    };
    match path {
        Some(path) => gh::deliver(
            confirmed,
            path,
            workspace,
            directory,
            Duration::from_secs(30),
        ),
        None => Outcome::Missing,
    }
}

fn submit_lock(directory: &Path) -> Option<std::fs::File> {
    let file = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join(".airk-feedback-submit.lock"))
        .ok()?;
    file.try_lock().ok()?;
    Some(file)
}

#[derive(serde::Serialize)]
struct Receipt<'a> {
    attempt: &'a str,
    observed_unix_seconds: u64,
    entry_point: &'static str,
    kind: &'static str,
    destination: String,
    review_sha256: String,
    title_bytes: usize,
    body_bytes: usize,
    redactions: usize,
    outcome: &'static str,
    issue_url: Option<&'a str>,
}

fn report(cx: &mut Context, review: &Review, attempt: &str, outcome: &Outcome) -> io::Result<u8> {
    let (title, body) = review.checked_payload().ok_or(io::ErrorKind::InvalidData)?;
    let issue_url = match outcome {
        Outcome::Posted(url) => Some(url.as_str()),
        _ => None,
    };
    let receipt = Receipt {
        attempt,
        observed_unix_seconds: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        entry_point: "cli",
        kind: review.kind().title(),
        destination: review.tracker().repository(),
        review_sha256: review.digest(),
        title_bytes: title.len(),
        body_bytes: body.len(),
        redactions: review.redactions().len(),
        outcome: outcome.status(),
        issue_url,
    };
    if cx.output == Output::Json {
        let printed = json_line(cx, &receipt);
        if printed != ExitClass::Success.code() {
            return Ok(printed);
        }
    } else {
        writeln!(
            cx.io.stdout,
            "{} (receipt {attempt})",
            outcome.description()
        )?;
        if let Some(url) = issue_url {
            writeln!(cx.io.stdout, "{url}")?;
        }
    }
    Ok(if issue_url.is_some() || outcome.offers_handoff() {
        ExitClass::Success.code()
    } else {
        ExitClass::Refused.code()
    })
}

fn offer_handoff(cx: &mut Context, review: &Review) -> io::Result<()> {
    let (title, body) = review.checked_payload().ok_or(io::ErrorKind::InvalidData)?;
    let prefill = review.prefill();
    let choices = if prefill.is_some() {
        "Type copy for the reviewed text or link for a prefilled URL. Opening the URL sends the issue text to GitHub and can leave it in browser history. Enter cancels: "
    } else {
        "The text is too long for a prefilled URL. Type copy for the reviewed text and tracker URL, or Enter to cancel: "
    };
    match prompt(cx, choices, TITLE_LIMIT)?.as_deref() {
        Some("copy") => writeln!(
            cx.io.stderr,
            "{}\nTitle:\n{title}\nBody:\n{body}",
            review.tracker().new_issue()
        ),
        Some("link") if prefill.is_some() => {
            writeln!(cx.io.stderr, "{}", prefill.unwrap_or_default())
        }
        _ => Ok(()),
    }
}

fn refuse(cx: &mut Context, code: &str, detail: &str) -> u8 {
    fail(cx, &ErrorLine::new(ExitClass::Refused, code, false, detail))
}

fn new_attempt() -> io::Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes)
        .map_err(|_| io::Error::other("could not create a feedback attempt"))?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}

fn prompt(cx: &mut Context, label: &str, limit: usize) -> io::Result<Option<String>> {
    write!(cx.io.stderr, "{label}")?;
    cx.io.stderr.flush()?;
    read_line(cx.io.stdin, limit)
}

fn read_line(input: &mut dyn Read, limit: usize) -> io::Result<Option<String>> {
    let mut bytes = Vec::new();
    let mut next = [0_u8];
    loop {
        match input.read(&mut next)? {
            0 => return Ok(None),
            _ if next[0] == b'\n' => break,
            _ if bytes.len() <= limit => bytes.push(next[0]),
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "feedback input exceeds its byte limit",
                ));
            }
        }
    }
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    if bytes.len() > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "feedback input exceeds its byte limit",
        ));
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| io::ErrorKind::InvalidData.into())
}

fn foreground_console() -> bool {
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
