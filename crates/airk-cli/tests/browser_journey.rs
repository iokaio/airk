// SPDX-License-Identifier: Apache-2.0
//! Owns a private service while `scripts/ui-review/browser-journey.mjs` uses the
//! browser pages against it. The driver asks for a sign-in, a command line, an
//! agent's search or a stop, one JSON line each; this test answers.
#![cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]

mod common;

use airk_core::{
    identity::Incarnation,
    service::{ControlMethod, ControlResponse},
};
use anyhow::{Context, Result, bail, ensure};
use common::{
    http::HttpMcpSession,
    i4_fixture::{I4Fixture, I4Service, isolated_client},
};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const NO_WINDOW: u32 = 0x0800_0000;

/// These journeys run managed owner commands. Use the console that binds its CLI
/// to the disposable I4 record before dispatch, not the normal installed CLI.
fn journey_client() -> Result<PathBuf> {
    const REQUIRED: &str =
        "set AIRK_TEST_I4_CONSOLE to the debug examples/i4_console.exe for this journey";
    let requested = std::env::var_os("AIRK_TEST_I4_CONSOLE")
        .or_else(|| std::env::var_os("AIRK_ISOLATED_FIXTURE_CLIENT"))
        .context(REQUIRED)?;
    let example = isolated_client(Some(requested))?;
    ensure!(
        example
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("i4_console.exe")),
        "{REQUIRED}"
    );
    Ok(example)
}

#[test]
#[ignore = "needs AIRK_TEST_I4_CONSOLE, node and Playwright Chromium in AIRK_BROWSER"]
fn a_person_adds_searches_shares_and_removes_folders_in_the_browser() -> Result<()> {
    let client = journey_client()?;
    let parent = std::env::temp_dir().canonicalize()?;
    let install = I4Fixture::prepare(&parent, &client)?;
    let sources = tempfile::tempdir_in(&parent)?;
    // What setup does on a new installation: an empty folder library.
    drop(airk_host::catalog_test_fixture::authority_one(
        &install.control,
        Incarnation::from_bytes([0x51; 16]),
    )?);
    // The personal folder of this installation. Without it no skill is served.
    airk_ipc::endpoint::prepare_root(&install.root.join("profile"))?;
    airk_ipc::endpoint::prepare_root(&install.root.join("profile/.codex"))?;
    let service = install.start()?;
    wait_for_pages(&service)?;
    let mut service = Some(service);
    let journey = drive(&mut service, sources.path());
    if let Some(service) = service {
        if journey.is_err() {
            let logs = service.installation().root.join("logs");
            for (kept, log) in [
                ("failed-service.jsonl", "logs-1.4"),
                (
                    "failed-errors.jsonl",
                    airk_core::service_logs::RAW_LOG_DIRECTORY,
                ),
            ] {
                let log = logs.join(log).join("current.jsonl");
                if log.try_exists()? {
                    std::fs::copy(log, sources.path().join(kept))?;
                }
            }
        }
        service.shutdown()?;
    }
    if journey.is_ok() && std::env::var_os("AIRK_JOURNEY_AGENT_SETUP").is_some() {
        eprintln!("Agent setup captures are in {}", sources.keep().display());
        return Ok(());
    }
    if journey.is_err() {
        // The driver leaves a picture, the text and the last replies of the page that failed.
        eprintln!("The failed page is in {}", sources.keep().display());
    }
    journey
}

#[test]
#[ignore = "needs the private I4 console, compiled VS Code host and Playwright Chromium"]
fn expression_journey_reads_two_pages_in_the_private_browser_and_editor() -> Result<()> {
    browser_and_editor("expression-live.mjs", "/admin/workbench")
}

#[test]
#[ignore = "needs the private I4 console, compiled VS Code host and Playwright Chromium"]
fn folder_picker_keeps_its_controls_in_the_private_browser_and_editor() -> Result<()> {
    browser_and_editor("folder-picker-live.mjs", "/admin/manage/folders")
}

#[test]
#[ignore = "needs the private I4 console, node and Playwright Chromium"]
fn support_guides_open_in_the_private_browser() -> Result<()> {
    browser_and_editor("help-support-live.mjs", "/admin/help")
}

#[test]
#[ignore = "needs the private I4 console, compiled VS Code webview and Playwright Chromium"]
fn release_screenshots_use_the_private_browser_and_editor() -> Result<()> {
    browser_and_editor(
        "../release-screenshots/capture-private.mjs",
        "/admin/manage/folders",
    )
}
fn browser_and_editor(driver: &str, page: &str) -> Result<()> {
    let client = journey_client()?;
    let parent = std::env::temp_dir().canonicalize()?;
    let install = I4Fixture::prepare(&parent, &client)?;
    let sources = tempfile::tempdir_in(&parent)?;
    drop(airk_host::catalog_test_fixture::authority_one(
        &install.control,
        Incarnation::from_bytes([0x55; 16]),
    )?);
    let service = install.start()?;
    let result = (|| -> Result<()> {
        wait_for_pages(&service)?;
        let install = service.installation();
        let address = airkctl::admin::browser_entry_for_fixture(
            &install.control,
            env!("CARGO_PKG_VERSION"),
            page,
        )
        .map_err(|error| anyhow::anyhow!("browser sign-in refused: {}", error.code))?;
        let sources = sources.path().to_str().context("invalid source path")?;
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut child = Command::new("node")
            .creation_flags(NO_WINDOW)
            .current_dir(root)
            .arg(format!("scripts/ui-review/{driver}"))
            .arg(&install.root)
            .arg(&install.airkctl)
            .arg(&install.control)
            .arg(sources.trim_start_matches(r"\\?\"))
            .stdin(Stdio::piped())
            .spawn()?;
        let mut input = child.stdin.take().context("browser driver input")?;
        let handed_off = serde_json::to_writer(&mut input, &address);
        drop(input);
        let status = child.wait()?;
        handed_off?;
        ensure!(status.success(), "the private journey {driver} failed");
        Ok(())
    })();
    service.shutdown()?;
    result
}

/// The same owner commands that the VS Code Management host uses, against
/// the private real CLI, with test folders and sign-in registration isolated.
#[test]
#[ignore = "needs the private I4 client and compiled VS Code host"]
fn the_editor_agent_setup_runs_the_reviewed_owner_commands() -> Result<()> {
    let client = journey_client()?;
    let parent = std::env::temp_dir().canonicalize()?;
    let install = I4Fixture::prepare(&parent, &client)?;
    drop(airk_host::catalog_test_fixture::authority_one(
        &install.control,
        Incarnation::from_bytes([0x54; 16]),
    )?);
    let service = install.start()?;
    let result = (|| -> Result<()> {
        wait_for_pages(&service)?;
        let install = service.installation();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let status = Command::new("node")
            .creation_flags(NO_WINDOW)
            .current_dir(&root)
            .arg("packages/vscode/src/test/agentSetup.live.mjs")
            .arg(&install.root)
            .arg(&install.airkctl)
            .stdin(Stdio::null())
            .status()?;
        ensure!(
            status.success(),
            "VS Code Agent setup journey ended with {status}"
        );

        let mut mcp = HttpMcpSession::start_configured(&install.control, "Specs")?;
        mcp.request(
            1,
            "initialize",
            json!({
                "protocolVersion":"2025-11-25", "capabilities": {},
                "clientInfo":{"name":"agent-setup-test","version":"1"}
            }),
        )?;
        mcp.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        let reply = mcp.request(
            2,
            "tools/call",
            json!({"name":"startup_settings","arguments":{}}),
        )?;
        common::http::assert_open_read_refused(&reply)?;
        mcp.close()?;
        Ok(())
    })();
    service.shutdown()?;
    result
}

/// The pages of a window whose Admin session the service ended, as it does
/// after 30 minutes without an Admin call. The real session process and the
/// compiled VS Code host answer them. With `AIRK_LIVE_ADMIN_IDLE_MS` the
/// window instead stays idle for that long and the session ends by itself.
#[test]
#[ignore = "needs the private I4 client and compiled VS Code host"]
fn the_editor_opens_another_admin_session_after_the_service_ended_one() -> Result<()> {
    let client = journey_client()?;
    let parent = std::env::temp_dir().canonicalize()?;
    let install = I4Fixture::prepare(&parent, &client)?;
    drop(airk_host::catalog_test_fixture::authority_one(
        &install.control,
        Incarnation::from_bytes([0x56; 16]),
    )?);
    let service = install.start()?;
    let result = (|| -> Result<()> {
        wait_for_pages(&service)?;
        let install = service.installation();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut child = Command::new("node")
            .creation_flags(NO_WINDOW)
            .current_dir(&root)
            .arg("packages/vscode/src/test/adminSession.live.mjs")
            .arg(&install.root)
            .arg(&install.airkctl)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut input = child.stdin.take().context("editor journey input")?;
        let output = BufReader::new(child.stdout.take().context("editor journey output")?);
        let mut recovered = false;
        for line in output.lines() {
            let line = line?;
            if line == "end the session" {
                // The service keeps this many sessions. One more takes the place of
                // the oldest one, which is the window's.
                for _ in 0..airk_endpoint::admin_contract::MAX_SESSIONS {
                    let deadline_ns = airk_process::monotonic::now_ns()?
                        .checked_add(30_000_000_000)
                        .context("Admin deadline")?;
                    ensure!(
                        matches!(
                            service.request(ControlMethod::AdminNativeOpen { deadline_ns })?,
                            ControlResponse::AdminNativeOpened { .. }
                        ),
                        "the private service opened no further Admin session"
                    );
                }
                writeln!(input, "ended")?;
            } else {
                recovered =
                    serde_json::from_str::<Value>(&line)? == json!({"ok": true, "launches": 2});
            }
        }
        drop(input);
        let status = child.wait()?;
        ensure!(
            status.success() && recovered,
            "VS Code Admin session journey ended with {status}"
        );
        Ok(())
    })();
    service.shutdown()?;
    result
}

/// The service answers its control pipe before its loopback listener is up.
fn wait_for_pages(service: &I4Service) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let ControlResponse::HttpEndpoint { endpoint: Some(_) } =
            service.request(ControlMethod::HttpEndpoint)?
        {
            return Ok(());
        }
        ensure!(Instant::now() < deadline, "the browser pages never started");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn drive(service: &mut Option<I4Service>, sources: &Path) -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let skipped = std::env::var("AIRK_JOURNEY_SKIP").unwrap_or_default();
    // Node takes no verbatim path.
    let sources = sources.to_str().context("sources path is not UTF-8")?;
    let mut driver = Command::new("node")
        .creation_flags(NO_WINDOW)
        .current_dir(&root)
        .arg("scripts/ui-review/browser-journey.mjs")
        .arg(sources.trim_start_matches(r"\\?\"))
        .args(
            skipped
                .split(';')
                .filter(|name| !name.is_empty())
                .flat_map(|name| ["--skip", name]),
        )
        .args(std::env::var_os("AIRK_JOURNEY_AGENT_SETUP").map(|_| "--agent-setup"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .context("start the browser driver")?;
    let mut answers = driver.stdin.take().context("driver input")?;
    let questions = BufReader::new(driver.stdout.take().context("driver output")?);
    let answered = (|| -> Result<()> {
        for question in questions.lines() {
            let question: Value = serde_json::from_str(&question?)?;
            let answer = answer(service, &question)?;
            writeln!(answers, "{answer}")?;
        }
        Ok(())
    })();
    drop(answers);
    let status = driver.wait()?;
    answered?;
    ensure!(status.success(), "the browser journey ended with {status}");
    Ok(())
}

fn answer(service: &mut Option<I4Service>, question: &Value) -> Result<Value> {
    let running = service.as_ref().context("the service has stopped")?;
    let install = running.installation();
    Ok(match question["need"].as_str() {
        Some("sign_in") => {
            let address = airkctl::admin::browser_entry_for_fixture(
                &install.control,
                env!("CARGO_PKG_VERSION"),
                "/admin/",
            )
            .map_err(|error| anyhow::anyhow!("browser sign-in refused: {}", error.code))?;
            json!({ "address": address })
        }
        Some("command") => {
            let arguments: Vec<String> = serde_json::from_value(question["arguments"].clone())?;
            let output = Command::new(&install.airkctl)
                .creation_flags(NO_WINDOW)
                .args(arguments)
                // The console names a private profile of its own.
                .env_remove("CLAUDE_CONFIG_DIR")
                .env_remove("CODEX_HOME")
                .env_remove("COPILOT_HOME")
                .stdin(Stdio::null())
                .output()?;
            json!({
                "code": output.status.code(),
                "stdout": String::from_utf8(output.stdout)?,
                "stderr": String::from_utf8(output.stderr)?,
            })
        }
        // An agent's search at the local address. Its configuration names one folder.
        Some("agent") => {
            let folder = question["folder"].as_str().context("folder")?;
            let mut agent = HttpMcpSession::start_configured(&install.control, folder)?;
            agent.request(
                1,
                "initialize",
                json!({"protocolVersion": "2025-11-25", "capabilities": {},
                    "clientInfo": {"name": "journey", "version": "1"}}),
            )?;
            agent.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))?;
            let answer = agent.request(
                2,
                "tools/call",
                json!({"name": "search", "arguments": {"query": question["query"]}}),
            )?;
            agent.close()?;
            json!({
                "answered": answer["result"]["isError"] == false,
                "words": answer.to_string(),
            })
        }
        Some("client_file") => {
            let file = install.root.join("profile/.codex/config.toml");
            ensure!(
                file.parent().context("settings parent")?.canonicalize()?
                    == install.root.canonicalize()?.join("profile/.codex"),
                "client settings parent is outside the private fixture"
            );
            json!({ "file": file })
        }
        Some("stop") => {
            service
                .take()
                .context("the service has stopped")?
                .shutdown()?;
            json!({})
        }
        _ => bail!("the browser driver asked for something unknown"),
    })
}
