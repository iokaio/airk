// SPDX-License-Identifier: Apache-2.0
//! Explicit picker account observations. The caller gets a fixed label, never raw CLI output.

use super::native::ChildJob;
use super::{claims::Refusal, claude};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{self, Read},
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub(super) const NOT_SIGNED_IN: Refusal = "workbench_client_not_signed_in";
pub(super) const AUTH_UNAVAILABLE: Refusal = "workbench_client_auth_unavailable";
const TIME_LIMIT: Duration = Duration::from_secs(3);
const OUTPUT_LIMIT: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Status {
    SignedIn(&'static str),
    SignedOut,
    Unavailable,
}

pub(super) fn login_command(id: &str) -> &'static str {
    match id {
        "claude" => "claude auth login",
        "codex" => "codex login",
        "copilot" => "copilot login",
        "grok" => "grok login",
        "agy" => "agy acp --login",
        _ => unreachable!("unknown picker adapter"),
    }
}

fn status_arguments(id: &str) -> Option<&'static [&'static str]> {
    match id {
        "claude" => Some(&["--safe-mode", "auth", "status", "--json"]),
        "codex" => Some(&["login", "status"]),
        // The other vendors offer interactive login or session discovery.
        _ => None,
    }
}

fn profile() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        super::client_folders::folder_path(airk_process::user_folders::KnownFolder::Profile)
    }
    #[cfg(not(windows))]
    airk_process::user_folders::home().ok()
}

pub(super) fn check(id: &str, executable: &Path) -> Status {
    observe(id, |args| {
        let directory = profile()?;
        let environment = claude::client_environment(id).ok()?;
        capture(executable, args, &directory, &environment, TIME_LIMIT)
    })
}

/// Publish only a bounded numeric release, never arbitrary CLI diagnostics.
pub(super) fn version(id: &str, executable: &Path) -> Option<String> {
    let directory = profile()?;
    let output = capture(
        executable,
        &["--version"],
        &directory,
        &claude::client_environment(id).ok()?,
        TIME_LIMIT,
    )?;
    if !output.success {
        return None;
    }
    reported_version(id, &output.stdout)
}

fn reported_version(id: &str, stdout: &str) -> Option<String> {
    let copilot_banner_version = if id == "copilot" {
        stdout
            .lines()
            .find_map(|line| line.strip_prefix("GitHub Copilot CLI ")?.strip_suffix('.'))
    } else {
        None
    };
    copilot_banner_version
        .into_iter()
        .chain(stdout.split_ascii_whitespace())
        .find_map(|word| {
            let version = word.strip_prefix('v').unwrap_or(word);
            let mut parts = version.split('.');
            let mut digits = || {
                parts.next().is_some_and(|p| {
                    !p.is_empty() && p.len() <= 8 && p.bytes().all(|b| b.is_ascii_digit())
                })
            };
            (digits() && digits() && digits() && parts.next().is_none()).then(|| version.to_owned())
        })
}

fn observe(id: &str, run: impl FnOnce(&[&str]) -> Option<Captured>) -> Status {
    let Some(output) = status_arguments(id).and_then(run) else {
        return Status::Unavailable;
    };
    if id == "claude" {
        return classify_claude(output.success, &output.stdout);
    }
    classify_codex(output.success, &output.stdout, &output.stderr)
}

fn classify_claude(success: bool, text: &str) -> Status {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return Status::Unavailable;
    };
    match value["loggedIn"].as_bool() {
        Some(false) => Status::SignedOut,
        Some(true) if success => Status::SignedIn(match value["authMethod"].as_str() {
            Some("claude.ai") => "Claude subscription",
            Some("api_key") => "Anthropic API key",
            Some("api_key_helper") => "Anthropic API key helper",
            Some("oauth_token") => "Anthropic OAuth token",
            Some("third_party") => match value["apiProvider"].as_str() {
                Some("bedrock") => "Amazon Bedrock",
                Some("vertex") => "Google Vertex AI",
                Some("foundry") => "Microsoft Foundry",
                _ => "Third-party provider",
            },
            _ => "Billing route unreported",
        }),
        _ => Status::Unavailable,
    }
}

fn classify_codex(success: bool, stdout: &str, stderr: &str) -> Status {
    let mut routes = stdout.lines().chain(stderr.lines()).map(str::trim);
    if !success {
        return if routes.any(|line| line == "Not logged in") {
            Status::SignedOut
        } else {
            Status::Unavailable
        };
    }
    let mut routes = routes.filter_map(|line| line.strip_prefix("Logged in using "));
    let Some(route) = routes.next().filter(|route| !route.is_empty()) else {
        return Status::Unavailable;
    };
    if routes.any(|candidate| candidate != route) {
        return Status::Unavailable;
    }
    Status::SignedIn(match route {
        "ChatGPT" => "ChatGPT subscription",
        "an API key" | "an OpenAI API key" => "OpenAI API key",
        _ => "Billing route unreported",
    })
}

struct Captured {
    success: bool,
    stdout: String,
    stderr: String,
}

fn capture(
    executable: &Path,
    args: &[&str],
    directory: &Path,
    environment: &BTreeMap<String, String>,
    timeout: Duration,
) -> Option<Captured> {
    let deadline = Instant::now() + timeout;
    let job = ChildJob::unassigned().ok()?;
    let args = args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
    let mut child = job
        .spawn_guarded_command(executable, &args, directory, environment)
        .ok()?;
    if !child.assigned_to(&job).ok()? {
        return None;
    }
    drop(child.stdin.take());
    let stdout = capture_pipe(child.stdout.take()?)?;
    let stderr = capture_pipe(child.stderr.take()?)?;
    let result = (|| {
        let read = |pipe: mpsc::Receiver<io::Result<String>>| {
            pipe.recv_timeout(deadline.checked_duration_since(Instant::now())?)
                .ok()?
                .ok()
        };
        let stdout = read(stdout)?;
        let stderr = read(stderr)?;
        let status = loop {
            if let Some(status) = child.try_wait().ok()? {
                break status;
            }
            let remaining = deadline.checked_duration_since(Instant::now())?;
            thread::park_timeout(remaining.min(Duration::from_millis(10)));
        };
        Some(Captured {
            success: status.success(),
            stdout,
            stderr,
        })
    })();
    job.terminate_and_wait(Duration::from_millis(250)).ok()?;
    result
}

fn capture_pipe(input: impl Read + Send + 'static) -> Option<mpsc::Receiver<io::Result<String>>> {
    let (send, receive) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("workbench-picker-status".into())
        .spawn(move || {
            let mut bytes = Vec::new();
            let output = input
                .take((OUTPUT_LIMIT + 1) as u64)
                .read_to_end(&mut bytes)
                .and_then(|_| {
                    if bytes.len() > OUTPUT_LIMIT {
                        return Err(io::Error::other("client status exceeded the output limit"));
                    }
                    String::from_utf8(bytes).map_err(io::Error::other)
                });
            let _ = send.send(output);
        })
        .ok()?;
    Some(receive)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workbench_picker_passes_only_fixed_non_model_status_arguments() {
        for (id, expected) in [
            ("claude", &["--safe-mode", "auth", "status", "--json"][..]),
            ("codex", &["login", "status"][..]),
        ] {
            let mut calls = 0;
            observe(id, |args| {
                calls += 1;
                assert_eq!(args, expected);
                None
            });
            assert_eq!(calls, 1);
        }
        for id in ["copilot", "grok", "agy"] {
            assert_eq!(
                observe(id, |_| panic!("unexpected status subprocess")),
                Status::Unavailable
            );
        }
    }

    #[test]
    fn workbench_picker_accepts_the_copilot_version_banner_period() {
        for (id, stdout, expected) in [
            (
                "copilot",
                "GitHub Copilot CLI 1.0.121.\nRun 'copilot update' to check for updates.\n",
                Some("1.0.121"),
            ),
            ("copilot", "GitHub Copilot CLI 1.0.119\n", Some("1.0.119")),
            ("grok", "grok 1.0.100 (stable)\n", Some("1.0.100")),
            ("copilot", "GitHub Copilot CLI 1.0.121-preview.\n", None),
            ("copilot", "Unexpected diagnostic 1.0.121.\n", None),
        ] {
            assert_eq!(reported_version(id, stdout).as_deref(), expected);
        }
    }

    #[test]
    fn workbench_picker_reports_subscription_api_key_and_missing_sign_in() {
        for (success, line, expected) in [
            (
                true,
                "Logged in using ChatGPT",
                Status::SignedIn("ChatGPT subscription"),
            ),
            (
                true,
                "Logged in using an API key",
                Status::SignedIn("OpenAI API key"),
            ),
            (
                true,
                "Logged in using another method",
                Status::SignedIn("Billing route unreported"),
            ),
            (false, "Not logged in", Status::SignedOut),
            (false, "network error", Status::Unavailable),
        ] {
            assert_eq!(classify_codex(success, "", line), expected);
        }
        for (success, text, expected) in [
            (
                true,
                r#"{"loggedIn":true,"authMethod":"claude.ai"}"#,
                Status::SignedIn("Claude subscription"),
            ),
            (
                true,
                r#"{"loggedIn":true,"authMethod":"api_key"}"#,
                Status::SignedIn("Anthropic API key"),
            ),
            (
                true,
                r#"{"loggedIn":true,"authMethod":"future"}"#,
                Status::SignedIn("Billing route unreported"),
            ),
            (false, r#"{"loggedIn":false}"#, Status::SignedOut),
            (false, "error", Status::Unavailable),
        ] {
            assert_eq!(classify_claude(success, text), expected);
        }
    }

    // POSIX runs this through the real CLI in tests/workbench_posix.rs so
    // its reaper role is available. Windows launches directly into a job.
    #[cfg(windows)]
    #[test]
    fn workbench_picker_status_job_supplies_eof_on_stdin() {
        let python = std::env::var_os("AIRK_WORKBENCH_PROBE_PYTHON")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("PATH")
                    .into_iter()
                    .flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
                    .filter_map(|path| path.join("python.exe").canonicalize().ok())
                    .find(|path| path.is_file())
            })
            .expect("Python fixture executable");
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scripts/dev/workbench-probes/fake_client.py")
            .canonicalize()
            .unwrap();
        let cwd = tempfile::tempdir().unwrap();
        let result = capture(
            &python,
            &["-B", fixture.to_str().unwrap(), "--status-fixture"],
            cwd.path(),
            &claude::client_environment("codex").unwrap(),
            TIME_LIMIT,
        )
        .unwrap();
        assert!(result.success);
        assert_eq!(
            classify_codex(true, &result.stdout, &result.stderr),
            Status::SignedIn("OpenAI API key")
        );
    }
}
