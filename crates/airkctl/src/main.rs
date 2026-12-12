// SPDX-License-Identifier: Apache-2.0
//! `airk`: the AIRK command-line client (split plan §6). The command line
//! lives in `airkctl::cli`; this entry point runs it over the process streams.
use std::process::ExitCode;

fn main() -> ExitCode {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use airk_process::child_job::posix::{REAPER_ROLE, serve_reaper};
        let mut args = std::env::args_os().skip(1);
        if args.next().as_deref() == Some(std::ffi::OsStr::new(REAPER_ROLE)) {
            return ExitCode::from(if serve_reaper(args).is_ok() { 0 } else { 1 });
        }
    }
    // Match the pre-split CLI and session request threads. Clap constructs the
    // complete command tree even for a small command; its debug derives exceed
    // the Windows main thread's default stack before parsing finishes.
    match std::thread::Builder::new()
        .name("airkctl-command".into())
        .stack_size(8 << 20)
        .spawn(command_main)
    {
        Ok(thread) => thread
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
        Err(error) => {
            let mut stderr = std::io::stderr().lock();
            ExitCode::from(airkctl::cli::startup_failure(
                &std::env::args_os().collect::<Vec<_>>(),
                &mut stderr,
                &format!("could not start command thread: {error}"),
            ))
        }
    }
}

fn command_main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().collect();
    #[cfg(all(windows, debug_assertions, feature = "test-support"))]
    let arguments = match fixture_arguments(arguments) {
        Ok(arguments) => arguments,
        Err(code) => return code,
    };
    let stdout = std::io::stdout();
    let stderr = std::io::stderr();
    let mut stdin = std::io::stdin();
    let mut io = airkctl::cli::Io {
        read_attempt: None,
        stdin: &mut stdin,
        stdout: &mut stdout.lock(),
        stderr: &mut stderr.lock(),
        full_responses: std::env::var("AIRK_MCP_RESPONSE_MODE").as_deref() == Ok("full"),
        window: None,
    };
    ExitCode::from(airkctl::cli::run(arguments, &mut io))
}

// Copilot security review: this entry point must be absent from release clients.
#[cfg(all(windows, debug_assertions, feature = "test-support"))]
fn fixture_arguments(
    mut arguments: Vec<std::ffi::OsString>,
) -> Result<Vec<std::ffi::OsString>, ExitCode> {
    if !arguments
        .get(1)
        .is_some_and(|arg| arg == "--test-browser-entry")
    {
        return Ok(arguments);
    }
    let command = &arguments[2..];
    let workbench_project = matches!(command, [command, web, project, id, runtime @ ..]
    if command == "workbench" && web == "--web" && project == "--project"
        && id.to_str().is_some_and(|value| value.parse::<airk_core::index_catalog::QueryProjectId>().is_ok())
        && match runtime {
            [] => true,
            [flag, path] => flag == "--service-runtime-dir" && std::path::Path::new(path).is_absolute(),
            _ => false,
        });
    let allowed = command == ["open", "--page", "overview"]
        || command == ["workbench", "--web"]
        || workbench_project;
    if !allowed || !airkctl::admin::enable_fixture_browser_entry() {
        eprintln!("Browser fixture entry requires a supported open command and piped stdout.");
        return Err(ExitCode::from(2));
    }
    arguments.remove(1);
    Ok(arguments)
}
