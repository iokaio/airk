// SPDX-License-Identifier: Apache-2.0
//! Offline stand-in for the native terminal's Ctrl+C review journey.
use std::env;
use std::fs::OpenOptions;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

fn field<'a>(line: &'a str, key: &str) -> io::Result<&'a str> {
    line.split_once(&format!("\"{key}\":"))
        .and_then(|(_, value)| value.trim_start().strip_prefix('"'))
        .and_then(|value| value.split_once('"'))
        .map(|(value, _)| value)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, format!("Missing {key}")))
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let profile = env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::new(io::ErrorKind::PermissionDenied, "Expected fixture profile"))?
        .canonicalize()?;
    let expected = env::temp_dir()
        .canonicalize()?
        .join("airk-workbench-known-folders-stop/profile");
    let executable = env::current_exe()?.canonicalize()?;
    if profile != expected || executable != expected.join(".local/bin/claude.exe") {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Expected the fake executable under the private fixture profile",
        ));
    }
    if args == ["--safe-mode", "auth", "status", "--json"] {
        println!(r#"{{"loggedIn":true,"authMethod":"claude.ai"}}"#);
        return Ok(());
    }
    if args == ["--version"] {
        println!("0.0.0");
        return Ok(());
    }
    if !args.starts_with(&["-p".into(), "--input-format".into(), "stream-json".into()]) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected fixture turn",
        ));
    }

    let mut lines = io::stdin().lock().lines();
    let mut output = io::stdout().lock();
    let initialize = lines.next().transpose()?.unwrap_or_default();
    assert_eq!(field(&initialize, "subtype")?, "initialize");
    let request = field(&initialize, "request_id")?;
    writeln!(
        output,
        r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"{request}","response":{{"current_permission_mode":"plan","account":{{"loggedIn":true}}}}}}}}"#
    )?;
    output.flush()?;

    let prompt = lines.next().transpose()?.unwrap_or_default();
    assert_eq!(field(&prompt, "type")?, "user");
    let prompt_id = field(&prompt, "uuid")?;
    let mut receipt = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(profile.join("held-claude-events.txt"))?;
    writeln!(receipt, "prompt received")?;
    writeln!(
        output,
        r#"{{"type":"system","subtype":"init","session_id":"offline-fixture","permissionMode":"plan","mcp_servers":[{{"name":"airk-workbench","status":"connected"}}]}}"#
    )?;
    writeln!(
        output,
        r#"{{"type":"user","isReplay":true,"uuid":"{prompt_id}","session_id":"offline-fixture"}}"#
    )?;
    output.flush()?;

    let stop = lines.next().transpose()?.unwrap_or_default();
    assert_eq!(field(&stop, "subtype")?, "interrupt");
    let interrupt = field(&stop, "request_id")?;
    assert_eq!(interrupt, format!("airk-interrupt-{prompt_id}"));
    writeln!(receipt, "interrupt received")?;
    writeln!(
        output,
        r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"{interrupt}"}}}}"#
    )?;
    output.flush()?;
    // Stay alive until the owner closes the stream so a vendor exit cannot
    // win the race with its accepted interrupt.
    for line in lines {
        assert_ne!(field(&line?, "subtype").ok(), Some("interrupt"));
    }
    Ok(())
}
