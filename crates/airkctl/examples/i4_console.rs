// SPDX-License-Identifier: Apache-2.0
//! Run the regular CLI and its attested owner inside a disposable debug I4 installation.
#[cfg(all(windows, debug_assertions))]
mod i4_console_fixture;

#[cfg(all(windows, debug_assertions))]
const HOLD_INTERRUPT: &str = "hold-console-interrupt";

#[cfg(all(windows, debug_assertions))]
fn main() -> anyhow::Result<std::process::ExitCode> {
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(run)?
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

#[cfg(all(windows, debug_assertions))]
fn run() -> anyhow::Result<std::process::ExitCode> {
    use airkctl::install::{Discovery, read, with_fixture_discovery};
    use anyhow::{Context, ensure};
    use std::path::Path;

    let exe = std::env::current_exe()?.canonicalize()?;
    let root = airkctl::install::i4_console_fixture_root(&exe)
        .context("expected the installed I4 client")?;
    let temporary = std::env::temp_dir().canonicalize()?;
    ensure!(
        (root.starts_with(&temporary) || temporary == root.join("tmp")) && root.ends_with("i4"),
        "the console fixture requires a disposable I4 installation under the test TEMP"
    );
    let real_turn = std::env::var_os("AIRK_VERIFY_I4_REAL_VENDOR").as_deref() == Some("1".as_ref());
    if real_turn {
        let private = root.join("gate-profile");
        for profile in [
            "USERPROFILE",
            "LOCALAPPDATA",
            "APPDATA",
            "CODEX_HOME",
            "CLAUDE_CONFIG_DIR",
            "COPILOT_HOME",
        ] {
            let path = std::env::var_os(profile).with_context(|| format!("missing {profile}"))?;
            let path = Path::new(&path).canonicalize()?;
            ensure!(
                path.starts_with(&private),
                "{profile} is outside the disposable vendor profile"
            );
            airk_ipc::endpoint::require_existing_root(&path)?;
        }
    }
    let live_acp = if real_turn {
        None
    } else {
        airkctl::capture_i4_console_live_acp()?
    };
    let root = airk_process::user_folders::select_i4_fixture_root(root, |root| {
        let pointer = root.join("install-pointer/current.json");
        let Discovery::Verified(pair) = read(&pointer, |signing, images| {
            airk_ipc::install_reader::verify_i4_fixture_images(root, signing, images)
                .map_err(|err| ("installation_unverified".into(), err.to_string()))
        }) else {
            anyhow::bail!("invalid I4 runtime pair")
        };
        ensure!(
            pair.airkctl.canonicalize()? == exe
                && Path::new(&pair.record.locations.state).canonicalize()?
                    == root.join("state").canonicalize()?,
            "client and scope must belong to this installation"
        );
        Ok(root.to_owned())
    })?;
    let profile = root.join("tmp").canonicalize()?;
    let mut argv: Vec<_> = std::env::args_os().collect();
    if real_turn && argv.get(1).is_some_and(|arg| arg == "--test-browser-entry") {
        ensure!(
            matches!(&argv[2..], [command, web, project, _, runtime, state]
                if command == "workbench" && web == "--web" && project == "--project"
                    && runtime == "--service-runtime-dir" && Path::new(state).canonicalize().ok().as_ref() == Some(&root.join("state").canonicalize()?)),
            "the real browser turn requires the verified fixture control"
        );
        ensure!(
            airkctl::admin::enable_fixture_browser_entry(),
            "the private browser entry requires a pipe"
        );
        argv.remove(1);
    }
    let held = argv
        .get(1)
        .is_some_and(|arg| arg == "--fixture-hold-interrupt");
    if held {
        argv.remove(1);
        ensure!(
            live_acp.is_none()
                && matches!(
                    &argv[1..],
                    [command, console, project, _, adapter, claude, mode, read_only, output, json]
                        if command == "workbench" && console == "--console"
                            && project == "--project" && adapter == "--adapter"
                            && claude == "claude" && mode == "--edit-mode"
                            && read_only == "read-only" && output == "--output" && json == "json"
                ),
            "--fixture-hold-interrupt requires the offline console, a project, Claude, read-only mode and JSON output"
        );
    }
    let args = &argv[1..];
    if let Some(peer) = i4_console_fixture::Peer::arguments(args)
        && root.join("console-role-folders.json").try_exists()?
    {
        i4_console_fixture::Peer::verify_profile(&root)?;
        peer.run(&root)?;
        return Ok(std::process::ExitCode::SUCCESS);
    }
    if args == ["--safe-mode", "auth", "status", "--json"] {
        ensure!(temporary == profile, "expected the isolated vendor profile");
        println!(
            "{}",
            serde_json::json!({"loggedIn": true, "authMethod":"claude.ai"})
        );
        return Ok(std::process::ExitCode::SUCCESS);
    }
    if args.starts_with(&["-p".into(), "--input-format".into(), "stream-json".into()]) {
        ensure!(temporary == profile, "expected the isolated vendor profile");
        observe_attachment(&profile, args)?;
        return Ok(std::process::ExitCode::SUCCESS);
    }
    let _hold_marker = if held {
        airk_ipc::private_record::write_private(&profile, HOLD_INTERRUPT, b"hold", 4, false)?;
        Some(HoldMarker(profile.join(HOLD_INTERRUPT)))
    } else {
        None
    };
    with_fixture_discovery(
        move || {
            read(
                &root.join("install-pointer/current.json"),
                |signing, images| {
                    airk_ipc::install_reader::verify_i4_fixture_images(&root, signing, images)
                        .map_err(|err| ("installation_unverified".into(), err.to_string()))
                },
            )
        },
        || -> anyhow::Result<std::process::ExitCode> {
            if !real_turn {
                airkctl::bind_i4_console_fixture_vendor(live_acp)?;
            }
            let mut io = airkctl::cli::Io {
                stdin: &mut std::io::stdin(),
                stdout: &mut std::io::stdout().lock(),
                stderr: &mut std::io::stderr().lock(),
                read_attempt: None,
                full_responses: false,
                window: None,
            };
            Ok(std::process::ExitCode::from(airkctl::cli::run(
                argv, &mut io,
            )))
        },
    )
}

#[cfg(all(windows, debug_assertions))]
struct HoldMarker(std::path::PathBuf);

#[cfg(all(windows, debug_assertions))]
impl Drop for HoldMarker {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(all(windows, debug_assertions))]
fn observe_attachment(
    profile: &std::path::Path,
    args: &[std::ffi::OsString],
) -> anyhow::Result<()> {
    use anyhow::{Context, ensure};
    use serde_json::{Value, json};
    use std::io::{BufRead, Write};

    // Claude Code safe mode keeps only in-process SDK servers. Report the
    // per-turn AIRK server connected only when the host offered it that way.
    let server = "airk-workbench";
    let offered = args
        .iter()
        .position(|arg| arg == "--mcp-config")
        .and_then(|flag| args.get(flag + 1))
        .and_then(|config| config.to_str())
        .and_then(|config| serde_json::from_str::<Value>(config).ok())
        .is_some_and(|config| config["mcpServers"][server]["type"] == "sdk");
    let mcp_servers = if offered {
        json!([{"name": server, "status": "connected"}])
    } else {
        json!([])
    };

    let held = airk_ipc::private_record::read_private(profile, HOLD_INTERRUPT, 4)?
        .is_some_and(|mode| mode == b"hold");
    let permission_mode = if held { "plan" } else { "default" };
    let mut input = std::io::stdin().lock().lines();
    let mut output = std::io::stdout().lock();
    let initialize: Value = serde_json::from_str(&input.next().context("missing initialize")??)?;
    ensure!(
        initialize["request"]["subtype"] == "initialize",
        "wrong handshake"
    );
    writeln!(
        output,
        "{}",
        json!({"type":"control_response","response":{
            "subtype":"success","request_id":initialize["request_id"],"response":{
                "current_permission_mode":permission_mode,"account":{"loggedIn":true}
            }
        }})
    )?;
    output.flush()?;

    let prompt: Value = serde_json::from_str(&input.next().context("missing prompt")??)?;
    ensure!(prompt["type"] == "user", "wrong prompt envelope");
    let attachment = prompt
        .pointer("/message/content/1/text")
        .and_then(Value::as_str)
        .context("missing outgoing attachment")?;
    let mut observed = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(profile.join("send-attachment-observed"))?;
    observed.write_all(attachment.as_bytes())?;
    let session = "i4-console-test";
    writeln!(
        output,
        "{}",
        json!({"type":"system","subtype":"init","session_id":session,"permissionMode":permission_mode,
               "mcp_servers":mcp_servers})
    )?;
    if held {
        // Hold the prompt replay so Stop takes the SDK initialization interrupt route.
        output.flush()?;
        ensure!(
            offered,
            "held Claude fixture did not receive the private tools connection"
        );
        let prompt_id = prompt["uuid"].as_str().context("missing prompt UUID")?;
        drop(input);
        hold_for_interrupt(profile, prompt_id, &mut output)?;
    } else {
        writeln!(
            output,
            "{}",
            json!({"type":"user","isReplay":true,"uuid":prompt["uuid"],"session_id":session})
        )?;
        writeln!(
            output,
            "{}",
            json!({"type":"result","session_id":session,"is_error":false})
        )?;
        output.flush()?;
    }
    Ok(())
}

#[cfg(all(windows, debug_assertions))]
fn hold_for_interrupt(
    profile: &std::path::Path,
    prompt_id: &str,
    output: &mut impl std::io::Write,
) -> anyhow::Result<()> {
    use anyhow::{Context, ensure};
    use serde_json::{Value, json};
    use std::io::BufRead;
    use std::time::{Duration, Instant};

    airk_ipc::private_record::write_private(
        profile,
        "held-console-agent.json",
        &serde_json::to_vec(&json!({"process_id":std::process::id()}))?,
        128,
        false,
    )?;
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("fixture-interrupt-reader".into())
        .spawn(move || {
            for line in std::io::stdin().lock().lines() {
                if send.send(line).is_err() {
                    return;
                }
            }
        })?;

    let expected = format!("airk-interrupt-{prompt_id}");
    // This bounds the driver's time to press Stop. The product's interrupt
    // acknowledgement deadline starts only after it sends the interrupt.
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .context("held Claude fixture never received its matching interrupt")?;
        let line = receive
            .recv_timeout(remaining)
            .context("held Claude fixture never received its matching interrupt")??;
        let frame: Value = serde_json::from_str(&line)?;
        if frame["request"]["subtype"] != "interrupt" {
            continue;
        }
        ensure!(
            frame["request_id"] == expected,
            "held Claude fixture received an unrelated interrupt"
        );
        break;
    }
    airk_ipc::private_record::write_private(
        profile,
        "held-console-interrupt-received",
        b"one matching interrupt",
        32,
        false,
    )?;
    writeln!(
        output,
        "{}",
        json!({"type":"control_response","response":{"subtype":"success","request_id":expected}})
    )?;
    output.flush()?;

    let teardown = Instant::now() + Duration::from_secs(5);
    loop {
        let remaining = teardown
            .checked_duration_since(Instant::now())
            .context("held Claude fixture's owner did not close its input after Stop")?;
        match receive.recv_timeout(remaining) {
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                anyhow::bail!("held Claude fixture's owner did not close its input after Stop")
            }
            Ok(line) => {
                let frame: Value = serde_json::from_str(&line?)?;
                ensure!(
                    frame["request"]["subtype"] != "interrupt",
                    "held Claude fixture received a second interrupt"
                );
            }
        }
    }
}

#[cfg(not(all(windows, debug_assertions)))]
fn main() -> std::process::ExitCode {
    std::process::ExitCode::FAILURE
}
