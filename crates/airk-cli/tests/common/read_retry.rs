// SPDX-License-Identifier: Apache-2.0
//! Test clients repeat only the public, typed read-rejection contract.
#![allow(dead_code)]
use anyhow::Result;
use serde_json::{Map, Value};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Retry {
    pub delay: Duration,
    pub fresh_brokerage: bool,
    pub publication: bool,
}

pub fn classify(envelope: &Value) -> Option<Retry> {
    if envelope.get("isError")? != true {
        return None;
    }
    let content = envelope.get("content")?.as_array()?;
    if content.len() != 1 || content[0].get("type")? != "text" {
        return None;
    }
    let hint: Value = serde_json::from_str(content[0].get("text")?.as_str()?).ok()?;
    if envelope
        .get("structuredContent")
        .is_some_and(|structured| structured != &hint)
    {
        return None;
    }
    if hint.get("schema").and_then(Value::as_str) == Some("airk.combined-read/1") {
        let retry = airk_core::combined_reads::read_retry::validated_retry(&hint)?;
        return Some(Retry {
            delay: Duration::from_millis(retry.retry_after_ms),
            fresh_brokerage: retry.fresh_brokerage_required,
            publication: matches!(retry.code.as_str(), "publication_busy" | "selection_busy"),
        });
    }
    let (delay, fresh_brokerage, publication) = if hint.get("status") == Some(&Value::from("retry"))
    {
        if hint.get("retryable")? != true
            || hint.get("action")? != "repeat_same_request"
            || !matches!(
                hint.get("code")?.as_str()?,
                "publication_busy" | "selection_busy"
            )
        {
            return None;
        }
        (hint.get("retry_after_ms")?.as_u64()?, false, true)
    } else {
        let error = hint.get("error")?;
        let fresh = match error.get("code")?.as_str()? {
            "direct_query_admission" => false,
            "direct_query_setup" => true,
            _ => return None,
        };
        if error.get("reason")? != "busy"
            || error.get("query_submitted")? != false
            || error.get("retryable")? != true
            || error.get("fresh_brokerage_required")?.as_bool()? != fresh
        {
            return None;
        }
        (error.get("retry_after_ms")?.as_u64()?, fresh, false)
    };
    (1..=1000).contains(&delay).then_some(Retry {
        delay: Duration::from_millis(delay),
        fresh_brokerage,
        publication,
    })
}

pub fn within(envelope: &Value, deadline: Instant) -> Option<Retry> {
    classify(envelope).filter(|retry| Instant::now() + retry.delay < deadline)
}

/// Wait only when the status publisher explicitly marks this observation retryable.
pub fn within_status(body: &Value, deadline: Instant) -> Option<Retry> {
    let error = body.get("index_error")?;
    if error.get("retryable")? != true || error.get("code")?.as_str()?.is_empty() {
        return None;
    }
    let milliseconds = match error.get("retry_after_ms") {
        Some(hint) => hint.as_u64()?,
        None => 25,
    };
    if !(1..=1000).contains(&milliseconds) {
        return None;
    }
    let delay = Duration::from_millis(milliseconds);
    (Instant::now().checked_add(delay)? < deadline).then_some(Retry {
        delay,
        fresh_brokerage: false,
        publication: false,
    })
}

pub fn within_status_tool(name: &str, envelope: &Value, deadline: Instant) -> Option<Retry> {
    if airk_core::tool_names::operation(name) != "status" || envelope.get("isError")? != false {
        return None;
    }
    let [item] = envelope.get("content")?.as_array()?.as_slice() else {
        return None;
    };
    if item.get("type")? != "text" {
        return None;
    }
    let body: Value = serde_json::from_str(item.get("text")?.as_str()?).ok()?;
    if envelope
        .get("structuredContent")
        .is_some_and(|structured| structured != &body)
    {
        return None;
    }
    within_status(&body, deadline)
}

pub fn within_tool(name: &str, envelope: &Value, deadline: Instant) -> Option<Retry> {
    within(envelope, deadline).or_else(|| within_status_tool(name, envelope, deadline))
}

fn combined_body(envelope: &Value) -> Option<Value> {
    if envelope.get("isError")? != true {
        return None;
    }
    let content = envelope.get("content")?.as_array()?;
    if content.len() != 1 || content[0].get("type")? != "text" {
        return None;
    }
    let body: Value = serde_json::from_str(content[0].get("text")?.as_str()?).ok()?;
    if body.get("schema")?.as_str()? != "airk.combined-read/1"
        || envelope
            .get("structuredContent")
            .is_some_and(|structured| structured != &body)
    {
        return None;
    }
    Some(body)
}

fn bound_retry(retry: airk_core::combined_reads::read_retry::SingleRequiredMemberRetry) -> Retry {
    Retry {
        delay: Duration::from_millis(retry.retry_after_ms),
        fresh_brokerage: retry.fresh_brokerage_required,
        publication: matches!(retry.code.as_str(), "publication_busy" | "selection_busy"),
    }
}

pub fn classify_for_selection_with_arguments(
    envelope: &Value,
    expected: &airk_core::service::WindowScopeSelection,
    source: &airk_core::scoped_reads::ScopeSelectionObservation,
    arguments: &Map<String, Value>,
) -> Option<Retry> {
    if let Some(body) = combined_body(envelope) {
        return airk_core::combined_reads::read_retry::validated_retry_for_selection(
            &body, expected, source, arguments,
        )
        .map(bound_retry);
    }
    if source.catalog_revision != expected.expected_catalog_revision {
        return None;
    }
    classify_for_selection(envelope, expected, source.scope_identity)
}

/// A read under a test window's current W4 grant.
pub fn classify_for_window(
    envelope: &Value,
    window: &super::pipe::Window,
    arguments: &Map<String, Value>,
) -> Option<Retry> {
    classify_for_selection_with_arguments(envelope, &window.selection, &window.source(), arguments)
}

fn evidence_read_tool(name: &str) -> bool {
    matches!(
        name,
        "airk_status"
            | "airk_diagnostics"
            | "airk_capabilities"
            | "airk_search"
            | "airk_list_files"
            | "airk_read_file"
            | "airk_file_info"
            | "airk_symbols"
            | "airk_code_facts"
            | "airk_document_facts"
            | "airk_references"
            | "airk_relationships"
            | "airk_context"
            | "airk_outline"
            | "airk_imports"
            | "airk_query_scope"
            | "airk_recommendations"
            | "airk_help"
    )
}

/// Selection sessions bind setup retries to the exact active epoch.
pub fn classify_for_selection(
    envelope: &Value,
    expected: &airk_core::service::WindowScopeSelection,
    scope_identity: airk_core::identity::Sha256Digest,
) -> Option<Retry> {
    use airk_core::index_catalog::{MAX_SELECTION, unique_bounded};
    let valid = |selection: &airk_core::service::WindowScopeSelection| {
        !selection.index_ids.is_empty()
            && !selection.project_ids.is_empty()
            && unique_bounded(&selection.index_ids, MAX_SELECTION).is_ok()
            && unique_bounded(&selection.project_ids, MAX_SELECTION).is_ok()
    };
    if !valid(expected) {
        return None;
    }
    if combined_body(envelope).is_some() {
        return None;
    }
    if let Some(retry) = classify(envelope) {
        return Some(retry);
    }
    if envelope.get("isError")? != true {
        return None;
    }
    let content = envelope.get("content")?.as_array()?;
    if content.len() != 1 || content[0].get("type")? != "text" {
        return None;
    }
    let body: Value = serde_json::from_str(content[0].get("text")?.as_str()?).ok()?;
    if envelope.get("structuredContent")? != &body
        || body
            .as_object()?
            .keys()
            .any(|key| !matches!(key.as_str(), "error" | "requested_scope"))
    {
        return None;
    }
    let requested = body.get("requested_scope")?;
    if requested
        .as_object()?
        .keys()
        .any(|key| !matches!(key.as_str(), "confirmed" | "selection"))
        || requested.get("confirmed")? != false
    {
        return None;
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Observed {
        window_scope_selection: airk_core::service::WindowScopeSelection,
        scope_identity: airk_core::identity::Sha256Digest,
    }
    let observed: Observed = serde_json::from_value(requested.get("selection")?.clone()).ok()?;
    let mut observed_selection = observed.window_scope_selection;
    if observed.scope_identity != scope_identity || !valid(&observed_selection) {
        return None;
    }
    let mut expected = expected.clone();
    observed_selection.index_ids.sort();
    observed_selection.project_ids.sort();
    expected.index_ids.sort();
    expected.project_ids.sort();
    if observed_selection != expected {
        return None;
    }
    let error = body.get("error")?;
    if error.as_object()?.keys().any(|key| {
        !matches!(
            key.as_str(),
            "code"
                | "retryable"
                | "query_submitted"
                | "retry_after_ms"
                | "fresh_brokerage_required"
                | "query_replay_safe"
        )
    }) || !matches!(
        error.get("code")?.as_str()?,
        "scoped_connection_unavailable" | "scoped_status_prepare_timeout"
    ) || error.get("query_submitted")? != false
        || error.get("retryable")? != true
        || error.get("fresh_brokerage_required")? != true
        || error
            .get("query_replay_safe")
            .is_some_and(|value| value != true)
    {
        return None;
    }
    let delay = error.get("retry_after_ms")?.as_u64()?;
    (1..=1000).contains(&delay).then_some(Retry {
        delay: Duration::from_millis(delay),
        fresh_brokerage: true,
        publication: false,
    })
}

pub fn original_cli_arguments<C: Invocation + ?Sized>(command: &C) -> Option<Map<String, Value>> {
    let values = command.invocation_args();
    match values
        .iter()
        .position(|value| value.to_str() == Some("--args"))
    {
        Some(offset) => serde_json::from_str(values.get(offset + 1)?.to_str()?).ok(),
        None => Some(Map::new()),
    }
}

/// A window-routed `tools call` evidence read (the session route of
/// `common::ctl::Ctl::window`) with no explicit selector of its own.
fn window_evidence_read<C: Invocation + ?Sized>(command: &C) -> bool {
    let Some(arguments) = command
        .invocation_args()
        .into_iter()
        .map(|value| value.to_str())
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    let mut offset = 0;
    let mut runtime = false;
    while offset < arguments.len() && arguments[offset] != "tools" {
        if arguments[offset] != "--service-runtime-dir" || runtime {
            return false;
        }
        runtime = true;
        offset += 1;
        if arguments.get(offset).is_none_or(|value| value.is_empty()) {
            return false;
        }
        offset += 1;
    }
    let Some(suffix) = arguments.get(offset..) else {
        return false;
    };
    if suffix.len() != 3 && suffix.len() != 5 {
        return false;
    }
    if suffix[0] != "tools" || suffix[1] != "call" || !evidence_read_tool(suffix[2]) {
        return false;
    }
    suffix.len() == 3
        || (suffix[3] == "--args"
            && serde_json::from_str::<Value>(suffix[4]).is_ok_and(|value| value.is_object()))
}

pub fn from_output(output: &std::process::Output, deadline: Instant) -> Option<Retry> {
    // Tool rejection exits 1. A killed or otherwise failed process is not a reply.
    if !output.status.success() && output.status.code() != Some(1) {
        return None;
    }
    serde_json::from_slice::<Value>(&output.stdout)
        .ok()
        .and_then(|value| {
            if combined_body(&value).is_some() {
                None
            } else {
                within(&value, deadline)
            }
        })
}

/// One CLI invocation a deadline-bounded read can repeat unchanged: a child
/// process (`std::process::Command`) or, for the split's `airk` reads, the
/// in-process `common::ctl::Ctl` (which implements this trait in its module).
pub trait Invocation {
    /// The arguments after the program name.
    fn invocation_args(&self) -> Vec<&std::ffi::OsStr>;
    /// One run that gives up at `deadline` (`ErrorKind::TimedOut`).
    fn run_until(&self, deadline: Instant) -> std::io::Result<std::process::Output>;
    /// The public selection and grant observation of the window a
    /// session-routed read uses (in-process `airk` only).
    fn window_scope(
        &self,
    ) -> Option<(
        airk_core::service::WindowScopeSelection,
        airk_core::scoped_reads::ScopeSelectionObservation,
    )> {
        None
    }
}

impl Invocation for std::process::Command {
    fn invocation_args(&self) -> Vec<&std::ffi::OsStr> {
        self.get_args().collect()
    }
    fn run_until(&self, deadline: Instant) -> std::io::Result<std::process::Output> {
        process_once_until(self, deadline)
    }
}

pub fn output<C: Invocation + ?Sized>(command: &mut C) -> std::io::Result<std::process::Output> {
    let deadline = Instant::now() + Duration::from_secs(60);
    output_until(command, deadline)
}

pub fn output_until<C: Invocation + ?Sized>(
    command: &mut C,
    deadline: Instant,
) -> std::io::Result<std::process::Output> {
    output_with_retry(command, deadline, false)
}

/// An observation can ask again when the registry explicitly reports it is busy.
pub fn registry_observation<C: Invocation + ?Sized>(
    command: &mut C,
) -> std::io::Result<std::process::Output> {
    output_with_retry(command, Instant::now() + Duration::from_secs(60), true)
}

fn registry_busy_output(output: &std::process::Output, deadline: Instant) -> Option<Retry> {
    use airkctl::contract::{ErrorLine, ExitClass};
    if output.status.code() != Some(i32::from(ExitClass::Refused.code())) {
        return None;
    }
    let line: ErrorLine = serde_json::from_slice(&output.stderr).ok()?;
    line.validate().ok()?;
    if line.class != ExitClass::Refused || !line.retryable || line.code != "registry_busy" {
        return None;
    }
    let native = serde_json::from_value(line.native?).ok()?;
    let delay = super::registry::busy_delay(&native)?;
    if line
        .retry_after_ms
        .is_some_and(|ms| Duration::from_millis(ms) != delay)
    {
        return None;
    }
    (Instant::now().checked_add(delay)? < deadline).then_some(Retry {
        delay,
        fresh_brokerage: false,
        publication: false,
    })
}

fn output_with_retry<C: Invocation + ?Sized>(
    command: &mut C,
    deadline: Instant,
    observe_registry: bool,
) -> std::io::Result<std::process::Output> {
    let window = command
        .window_scope()
        .filter(|_| window_evidence_read(&*command));
    let arguments = original_cli_arguments(&*command);
    let status = command.invocation_args().windows(3).any(|args| {
        args[0] == "tools"
            && args[1] == "call"
            && args[2]
                .to_str()
                .is_some_and(|name| airk_core::tool_names::operation(name) == "status")
    });
    loop {
        let output = once_until(&*command, deadline)?;
        let retry = if let Some((selection, source)) = &window {
            (|| {
                if !output.status.success() && output.status.code() != Some(1) {
                    return None;
                }
                let envelope: Value = serde_json::from_slice(&output.stdout).ok()?;
                classify_for_selection_with_arguments(
                    &envelope,
                    selection,
                    source,
                    arguments.as_ref()?,
                )
                .filter(|retry| Instant::now() + retry.delay < deadline)
            })()
        } else {
            from_output(&output, deadline)
        };
        let retry = retry.or_else(|| {
            if !status || !output.status.success() {
                return None;
            }
            let envelope = serde_json::from_slice(&output.stdout).ok()?;
            within_status_tool("airk_status", &envelope, deadline)
        });
        let retry = retry.or_else(|| {
            observe_registry
                .then(|| registry_busy_output(&output, deadline))
                .flatten()
        });
        let Some(retry) = retry else {
            return Ok(output);
        };
        std::thread::sleep(retry.delay);
    }
}

fn one_shot_refusal(output: &std::process::Output) -> Option<(String, Duration, bool)> {
    use airkctl::contract::{ErrorLine, ExitClass};

    if output.status.code() != Some(i32::from(ExitClass::Refused.code())) {
        return None;
    }
    let line = output
        .stderr
        .rsplit(|byte| *byte == b'\n')
        .find(|line| line.iter().any(|byte| !byte.is_ascii_whitespace()))?;
    let error: ErrorLine = serde_json::from_slice(line).ok()?;
    error.validate().ok()?;
    if error.class != ExitClass::Refused || !error.retryable {
        return None;
    }
    let native = error.native?;
    if native.get("code")?.as_str()? != error.code || native.get("retryable")? != true {
        return None;
    }
    let fresh_brokerage = native.get("fresh_brokerage_required")?.as_bool()?;
    let replay_safe = match native.get("query_replay_safe") {
        Some(value) => value.as_bool()?,
        None => false,
    };
    let unsubmitted = match native.get("query_submitted") {
        Some(Value::Null | Value::Bool(false)) => true,
        Some(Value::Bool(true)) | None => false,
        _ => return None,
    };
    let observation = native.get("stage").and_then(Value::as_str) == Some("observation");
    if !(replay_safe || observation && unsubmitted) {
        return None;
    }
    let delay = error.retry_after_ms.unwrap_or(100);
    (1..=1000).contains(&delay).then_some((
        error.code,
        Duration::from_millis(delay),
        fresh_brokerage,
    ))
}

/// A functional fixture read that expects success from a one-shot CLI command.
/// Each invocation re-enters the CLI's scope resolution and brokerage path.
/// A retained I2 window or direct connection needs its own grant checks.
pub fn one_shot_read(command: &impl Invocation) -> std::io::Result<std::process::Output> {
    assert!(
        command.window_scope().is_none(),
        "expected a one-shot CLI read"
    );
    let deadline = Instant::now() + airk_host::test_support::scaled_wait(Duration::from_secs(60));
    let mut attempt = 1;
    loop {
        let output = once_until(command, deadline)?;
        let Some((code, delay, fresh_brokerage)) = one_shot_refusal(&output) else {
            return Ok(output);
        };
        if delay >= deadline.saturating_duration_since(Instant::now()) {
            return Ok(output);
        }
        attempt += 1;
        eprintln!(
            "one-shot CLI read retry: code={code} attempt={attempt} fresh_brokerage_required={fresh_brokerage}"
        );
        std::thread::sleep(delay);
    }
}

/// One deadline-bounded run of a fixture-owned CLI read (see `Invocation`).
pub fn once_until<C: Invocation + ?Sized>(
    command: &C,
    deadline: Instant,
) -> std::io::Result<std::process::Output> {
    command.run_until(deadline)
}

/// A fixture-owned leaf CLI read, preserving its arguments, explicit environment
/// overrides and working directory (callers do not use env_clear/raw_arg/stdio).
/// Timeout kills and awaits only this client, never its separately owned service.
#[cfg(not(unix))]
fn process_once_until(
    command: &std::process::Command,
    deadline: Instant,
) -> std::io::Result<std::process::Output> {
    if Instant::now() >= deadline {
        return Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "CLI read deadline exhausted",
        ));
    }
    let mut bounded = tokio::process::Command::new(command.get_program());
    bounded.args(command.get_args());
    if let Some(directory) = command.get_current_dir() {
        bounded.current_dir(directory);
    }
    for (key, value) in command.get_envs() {
        if let Some(value) = value {
            bounded.env(key, value);
        } else {
            bounded.env_remove(key);
        }
    }
    #[cfg(windows)]
    bounded.creation_flags(0x08000000); // CREATE_NO_WINDOW, like native_command.
    bounded
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            use tokio::io::AsyncReadExt;
            let mut child = bounded.spawn()?;
            let mut stdout = child.stdout.take().expect("piped stdout");
            let mut stderr = child.stderr.take().expect("piped stderr");
            let mut out = Vec::new();
            let mut err = Vec::new();
            let completed = tokio::time::timeout_at(deadline.into(), async {
                tokio::try_join!(
                    child.wait(),
                    stdout.read_to_end(&mut out),
                    stderr.read_to_end(&mut err)
                )
            })
            .await;
            match completed {
                Ok(result) => {
                    let (status, _, _) = result?;
                    Ok(std::process::Output {
                        status,
                        stdout: out,
                        stderr: err,
                    })
                }
                Err(_) => {
                    child.kill().await?;
                    Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "CLI read deadline exhausted",
                    ))
                }
            }
        })
}

/// Unix native owners require SIGCHLD's default disposition. Tokio's process
/// driver installs a process-wide handler, so even a blocking-thread wrapper
/// cannot coexist with GroupChild. Keep this leaf under the same native owner.
#[cfg(unix)]
fn process_once_until(
    command: &std::process::Command,
    deadline: Instant,
) -> std::io::Result<std::process::Output> {
    use std::{
        io::{self, Read},
        process::{Command, Stdio},
        sync::mpsc,
        thread,
    };
    const CLEANUP_ALLOWANCE: Duration = Duration::from_secs(2);
    if Instant::now() >= deadline {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "CLI read deadline exhausted",
        ));
    }
    let mut bounded = Command::new(command.get_program());
    bounded.args(command.get_args());
    if let Some(directory) = command.get_current_dir() {
        bounded.current_dir(directory);
    }
    for (key, value) in command.get_envs() {
        if let Some(value) = value {
            bounded.env(key, value);
        } else {
            bounded.env_remove(key);
        }
    }
    bounded
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = airk_process::GroupChild::spawn(&mut bounded)?;
    let (failed_sender, failed_receiver) = mpsc::channel();
    let mut stdout_reader = None;
    let mut stderr_reader = None;
    let mut reader_failed = false;
    let completed = (|| -> io::Result<()> {
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("piped CLI stdout missing"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| io::Error::other("piped CLI stderr missing"))?;
        let spawn_reader = |mut stream: std::fs::File, name: &str| {
            let failed = failed_sender.clone();
            thread::Builder::new()
                .name(name.into())
                .spawn(move || -> io::Result<Vec<u8>> {
                    let mut bytes = Vec::new();
                    let result = stream.read_to_end(&mut bytes).map(|_| bytes);
                    if result.is_err() {
                        let _ = failed.send(());
                    }
                    result
                })
        };
        stdout_reader = Some(spawn_reader(stdout, "airk-read-stdout")?);
        stderr_reader = Some(spawn_reader(stderr, "airk-read-stderr")?);
        loop {
            if failed_receiver.try_recv().is_ok() {
                reader_failed = true;
                return Err(io::Error::other("CLI output reader failed"));
            }
            if child.try_wait()?.is_some() {
                return Ok(());
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "CLI read deadline exhausted",
                ));
            }
            thread::sleep(Duration::from_millis(5).min(deadline.saturating_duration_since(now)));
        }
    })();
    // A terminal leader does not prove inherited pipes are closed. Drain its
    // exact private group on success, timeout and errors BEFORE joining readers.
    // Cleanup gets its own nonzero allowance after the request deadline. If the
    // native proof fails, return that error without joining blocked readers;
    // GroupChild's existing RAII owner retains/drains the group on drop.
    let status = child.terminate_and_wait(CLEANUP_ALLOWANCE)?;
    let join_reader =
        |reader: Option<thread::JoinHandle<io::Result<Vec<u8>>>>| -> io::Result<Vec<u8>> {
            match reader {
                Some(reader) => reader
                    .join()
                    .map_err(|_| io::Error::other("CLI output reader panicked"))?,
                None => Ok(Vec::new()),
            }
        };
    let stdout = join_reader(stdout_reader);
    let stderr = join_reader(stderr_reader);
    if reader_failed {
        // Preserve the actual read error after the owned group has drained.
        stdout?;
        stderr?;
        return Err(io::Error::other("CLI output reader failed"));
    }
    completed?;
    Ok(std::process::Output {
        status,
        stdout: stdout?,
        stderr: stderr?,
    })
}

pub fn status_summary(value: &Value) -> Value {
    let runtime = &value["runtime"];
    let work = &value["work"];
    let state = match value["index_state"].as_str() {
        Some("available") => "available",
        Some("unavailable") => "unavailable",
        _ => "invalid",
    };
    let code = match value["index_error"]["code"].as_str() {
        Some("index_status_unavailable") => "index_status_unavailable",
        Some("index_worker_unavailable") => "index_worker_unavailable",
        _ => "unknown",
    };
    serde_json::json!({"index_state":state,"code":code,
        "service_responsive":runtime["service"]["responsive"].as_bool(),
        "service_accepting":runtime["service"]["accepting"].as_bool(),
        "automatic_start_blocked":work["worker"]["automatic_start_blocked"].as_bool(),
        "metadata_samples_complete":work["failed_observations"] == serde_json::json!([])})
}

/// Opaque unavailable codes can conceal permanent causes. Check the complete
/// diagnostic state, under the same deadline, before treating publication as pending.
pub fn publication_pending(value: &Value, collection: &str, project: &str) -> Result<bool> {
    let summary = status_summary(value);
    if value["index_state"] == "available" {
        anyhow::ensure!(
            value["collection"] == collection
                && value["publication"]["collection"] == collection
                && value["publication"]["token"]
                    .as_str()
                    .is_some_and(|token| !token.is_empty())
                && value["files"].is_u64(),
            "invalid published status: {summary}"
        );
        return Ok(false);
    }
    anyhow::ensure!(
        value["index_state"] == "unavailable"
            && ["publication", "files", "chunks"]
                .iter()
                .all(|key| value.get(key) == Some(&Value::Null))
            && value["index_error"]["message"].is_string(),
        "invalid status observation: {summary}"
    );
    let runtime = &value["runtime"];
    let work = &value["work"];
    let identity = &work["worker"]["identity"];
    let scoped = match value["index_error"]["code"].as_str() {
        Some("index_status_unavailable") => value["collection"] == collection,
        Some("index_worker_unavailable") => {
            value["project"] == project
                && runtime["index_worker"].get("process") == Some(&Value::Null)
                && work["serving_worker_unavailable"] == true
        }
        _ => false,
    };
    anyhow::ensure!(
        scoped
            && runtime.get("service_error") == Some(&Value::Null)
            && runtime["service"]["responsive"] == true
            && runtime["service"]["accepting"] == true
            && work["basis"] == "instance_bound_service_metadata"
            && work["failed_observations"] == serde_json::json!([])
            && work["worker"]["automatic_start_blocked"] == false
            && (identity.is_null()
                || (identity["project"] == project
                    && runtime["service"]["instance"].is_string()
                    && identity["service"] == runtime["service"]["instance"])),
        "unhealthy or foreign status observation: {summary}"
    );
    Ok(true)
}

pub(crate) trait ReadRetry {
    async fn read_retry(&mut self, name: String, arguments: Map<String, Value>) -> Result<Value>;
}
impl ReadRetry for airk_cli::project_client::Connection {
    async fn read_retry(&mut self, name: String, arguments: Map<String, Value>) -> Result<Value> {
        direct(
            self,
            &name,
            &arguments,
            Instant::now() + Duration::from_secs(5),
            |_| {},
        )
        .await
    }
}

impl ReadRetry for std::sync::Arc<super::pipe::PipeTools> {
    async fn read_retry(&mut self, name: String, arguments: Map<String, Value>) -> Result<Value> {
        backend(
            self.as_ref(),
            &name,
            &arguments,
            Instant::now() + Duration::from_secs(5),
            |_| {},
        )
        .await
    }
}

pub async fn direct(
    connection: &mut airk_cli::project_client::Connection,
    name: &str,
    arguments: &Map<String, Value>,
    deadline: Instant,
    mut rejected: impl FnMut(&Value),
) -> Result<Value> {
    loop {
        let receipt = connection.status_receipt();
        let call = connection.call(name.into(), arguments.clone());
        let reply = if airk_core::tool_names::operation(name) == "status" {
            tokio::time::timeout_at(deadline.into(), call).await??
        } else {
            call.await?
        };
        let Some(retry) = within_tool(name, &reply, deadline) else {
            return Ok(reply);
        };
        // A raw connection cannot satisfy a request for fresh brokerage.
        if retry.fresh_brokerage {
            return Ok(reply);
        }
        if retry.publication {
            assert_eq!(
                connection.status_receipt(),
                receipt,
                "rejected publication read changed the client's observation receipt"
            );
        }
        rejected(&reply);
        tokio::time::sleep(retry.delay).await;
    }
}

/// Backend calls can obtain fresh brokerage; the same strict receipt classifier
/// still authorizes only a bounded repetition of the unchanged read.
pub async fn backend(
    backend: &dyn airk_mcp::remote::RemoteTools,
    name: &str,
    arguments: &Map<String, Value>,
    deadline: Instant,
    mut rejected: impl FnMut(&Value),
) -> Result<Value> {
    loop {
        let call = backend.call(name.into(), arguments.clone());
        let reply = if airk_core::tool_names::operation(name) == "status" {
            tokio::time::timeout_at(deadline.into(), call).await??
        } else {
            call.await?
        };
        let retry = if !evidence_read_tool(name) {
            None
        } else if combined_body(&reply).is_some() {
            // A combined retry binds to its original authority; a generic
            // backend supplies none (see `backend_for_selection`).
            None
        } else {
            within(&reply, deadline)
        };
        let Some(retry) = retry.or_else(|| within_status_tool(name, &reply, deadline)) else {
            return Ok(reply);
        };
        rejected(&reply);
        tokio::time::sleep(retry.delay).await;
    }
}

/// Window-selection callers may repeat a known pre-query setup refusal bound
/// to the window's current grant; an uncertain exchange or a crossed or
/// released scope remains terminal.
pub async fn backend_for_selection(
    backend: &dyn airk_mcp::remote::RemoteTools,
    name: &str,
    arguments: &Map<String, Value>,
    expected: &airk_core::service::WindowScopeSelection,
    source: &airk_core::scoped_reads::ScopeSelectionObservation,
    deadline: Instant,
    mut rejected: impl FnMut(&Value),
) -> Result<Value> {
    loop {
        anyhow::ensure!(
            Instant::now() < deadline,
            "window read retry deadline exhausted"
        );
        let reply = tokio::time::timeout_at(
            deadline.into(),
            backend.call(name.into(), arguments.clone()),
        )
        .await??;
        let retry = evidence_read_tool(name)
            .then(|| {
                classify_for_selection_with_arguments(&reply, expected, source, arguments)
                    .filter(|retry| Instant::now() + retry.delay < deadline)
            })
            .flatten()
            .or_else(|| within_status_tool(name, &reply, deadline));
        let Some(retry) = retry else {
            return Ok(reply);
        };
        rejected(&reply);
        tokio::time::sleep(retry.delay).await;
    }
}

/// Independently observed readiness may be unavailable after an otherwise complete
/// read. Validate that precise fixture state and each original reply's derived
/// receipt allocation before comparing their unchanged evidence and work budgets.
pub fn normalize_dated_readiness_pair(
    a: &mut Value,
    b: &mut Value,
    expected_artifacts: u64,
) -> Result<()> {
    use airk_core::readiness::{
        DefaultSearchPolicy, DiscoveryReadiness, DiscoveryState, SemanticReadiness, SemanticState,
    };
    use anyhow::ensure;
    if (a["discovery_observation"] == "unavailable_after_read")
        == (b["discovery_observation"] == "unavailable_after_read")
    {
        return Ok(());
    }
    // Validate both projections before mutating either of them.
    for value in [&*a, &*b] {
        if value["discovery_observation"] == "unavailable_after_read" {
            ensure!(value.get("discovery_readiness").is_none());
            ensure!(value.get("semantic_readiness").is_none());
        } else {
            ensure!(value.get("discovery_observation").is_none());
            let discovery: DiscoveryReadiness =
                serde_json::from_value(value["discovery_readiness"].clone())?;
            let semantic: SemanticReadiness =
                serde_json::from_value(value["semantic_readiness"].clone())?;
            ensure!(serde_json::to_value(&discovery)? == value["discovery_readiness"]);
            ensure!(serde_json::to_value(&semantic)? == value["semantic_readiness"]);
            ensure!(
                discovery.version == 1
                    && discovery.state == DiscoveryState::Ready
                    && discovery.epoch.is_some()
                    && discovery.processed_artifacts == expected_artifacts
                    && discovery.committed_artifacts == expected_artifacts
                    && discovery.total_artifacts == Some(expected_artifacts)
                    && discovery.failure.is_none()
            );
            ensure!(
                semantic.version == 1
                    && semantic.state == SemanticState::Disabled
                    && semantic.default_search_policy == DefaultSearchPolicy::PartialHybrid
                    && semantic.selected_artifacts == 0
                    && semantic.completed_artifacts == 0
                    && semantic.selected_units.is_none()
                    && semantic.completed_units == 0
                    && semantic.first_ready_unix_ms.is_none()
                    && semantic.fully_ready_unix_ms.is_none()
                    && semantic.selection_digest
                        == Some(
                            airk_core::vector_selection::VectorSelectionPolicy::default()
                                .digest()?
                        )
                    && semantic.pipeline_digest.is_none()
                    && semantic.failure.is_none()
            );
        }
        if let Some(receipt) = value.get("source_verification") {
            let _: airk_core::verification::VerificationReceipt =
                serde_json::from_value(receipt.clone())?;
            let mut projection = value.clone();
            projection
                .as_object_mut()
                .unwrap()
                .remove("source_verification");
            let expected = airk_core::verification::receipt_budget_for_reply(&projection)?;
            ensure!(receipt["limits"]["receipt_bytes_budget"] == expected);
        }
    }
    for value in [a, b] {
        if let Some(receipt) = value.get_mut("source_verification") {
            receipt["limits"]["receipt_bytes_budget"] = 0.into();
        }
        let fields = value.as_object_mut().unwrap();
        fields.remove("discovery_readiness");
        fields.remove("semantic_readiness");
        fields.remove("discovery_observation");
    }
    Ok(())
}

pub fn evidence_for_comparison(value: &mut Value) -> Result<()> {
    let Some(fields) = value.as_object_mut() else {
        anyhow::bail!("expected evidence object")
    };
    fields.remove("request_id");
    if let Some(freshness) = fields.get("freshness").cloned() {
        let observation: airk_core::changes::FreshnessObservation =
            serde_json::from_value(freshness)?;
        assert!(observation.observed_unix_ms > 0);
        assert!(!observation.live_source_verified);
        if observation.state == airk_core::changes::FreshnessState::Unavailable {
            assert!(observation.error.is_some());
        }
        // Preserve states, watermarks, failure and work identity. Only the
        // transport observation time varies between equivalent complete reads.
        fields
            .get_mut("freshness")
            .and_then(Value::as_object_mut)
            .unwrap()
            .remove("observed_unix_ms");
    }
    if let Some(readiness) = fields.get("semantic_readiness").cloned() {
        let _: airk_core::readiness::SemanticReadiness = serde_json::from_value(readiness)?;
    }
    if let Some(readiness) = fields.get("discovery_readiness").cloned() {
        let _: airk_core::readiness::DiscoveryReadiness = serde_json::from_value(readiness)?;
    }
    if let Some(observation) = fields.get("discovery_observation") {
        assert_eq!(observation, "unavailable_after_read");
    }
    if let Some(receipt) = fields.get_mut("source_verification") {
        let typed: airk_core::verification::VerificationReceipt =
            serde_json::from_value(receipt.clone())?;
        assert!(typed.observed_from_unix_ms > 0);
        assert!(typed.observed_to_unix_ms >= typed.observed_from_unix_ms);
        // Normalize only dated observations; keep all source identities,
        // associations, budgets, failures and denominators in parity checks.
        let fields = receipt.as_object_mut().expect("typed receipt");
        fields.remove("observed_from_unix_ms");
        fields.remove("observed_to_unix_ms");
        for source in fields
            .get_mut("sources")
            .and_then(Value::as_array_mut)
            .expect("typed source rows")
        {
            let fields = source.as_object_mut().expect("typed source");
            fields.remove("observed_from_unix_ms");
            fields.remove("observed_to_unix_ms");
        }
    }
    Ok(())
}
