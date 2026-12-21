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
use common::i4_fixture::{I4Fixture, I4Service, isolated_client};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const NO_WINDOW: u32 = 0x0800_0000;

#[test]
#[ignore = "needs AIRK_ISOLATED_FIXTURE_CLIENT, node and Playwright Chromium in AIRK_BROWSER"]
fn a_person_adds_searches_shares_and_removes_folders_in_the_browser() -> Result<()> {
    let client = isolated_client(std::env::var_os("AIRK_ISOLATED_FIXTURE_CLIENT"))?;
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
    if journey.is_err() {
        // The driver leaves a picture, the text and the last replies of the page that failed.
        eprintln!("The failed page is in {}", sources.keep().display());
    }
    journey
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
        // An agent's search of one folder. The local agent address has no evidence
        // reads until it gets them back, so this asks where it will ask then.
        Some("agent") => {
            let mut arguments = serde_json::Map::new();
            arguments.insert("query".into(), question["query"].clone());
            let answer = running.request(ControlMethod::ToolsCall {
                tool: "airk_find_code".into(),
                arguments,
                selection: serde_json::from_value(
                    json!({"open": {"index_ids": [question["folder"]], "index_set_ids": []}}),
                )?,
                response_mode: airk_core::service::ToolResponseMode::Full,
                usage_client: airk_core::usage::ClientFamily::Unknown,
                read_attempt: None,
            })?;
            let answer = serde_json::to_value(&answer)?;
            json!({
                "answered": answer["result"]["isError"] == false,
                "words": answer.to_string(),
            })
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
