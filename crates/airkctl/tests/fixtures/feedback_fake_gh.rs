// SPDX-License-Identifier: Apache-2.0
//! Offline stand-in for GitHub CLI, compiled only in the feedback fixture.

use std::{
    fs,
    io::{self, Read, Write},
    process::ExitCode,
};

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let verb = &args[0];
    fs::write(format!("{verb}.argv"), args.join("\0")).unwrap();
    let mut events = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("events")
        .unwrap();
    writeln!(events, "{verb}").unwrap();
    if ["GH_TOKEN", "GITHUB_TOKEN", "GH_REPO", "GH_HOST", "GH_DEBUG"]
        .iter()
        .any(|key| std::env::var_os(key).is_some())
    {
        fs::write("unexpected-env", b"inherited override").unwrap();
        return ExitCode::FAILURE;
    }
    let mode = fs::read_to_string("behavior").unwrap();
    if verb == "auth" {
        if mode == "signed-out" {
            eprintln!("You are not logged into any GitHub hosts.");
            return ExitCode::FAILURE;
        }
        if mode == "auth-failed" {
            eprintln!("connection unavailable");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }
    if verb != "issue" || args[1] != "create" {
        return ExitCode::FAILURE;
    }
    let mut bytes = Vec::new();
    io::stdin().read_to_end(&mut bytes).unwrap();
    fs::write("issue.stdin", bytes).unwrap();
    fs::write("issue.pid", std::process::id().to_string()).unwrap();
    match mode.as_str() {
        "wrong-repo" => println!("https://github.com/iokaio/airk/issues/17"),
        "wrong-stream" => eprintln!("https://github.com/iokaio/airk-feedback/issues/17"),
        "rate-limit" => {
            eprintln!("HTTP 429");
            return ExitCode::FAILURE;
        }
        "close-then-post" => {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(36);
            while !std::path::Path::new("release-issue").exists() {
                assert!(
                    std::time::Instant::now() < deadline,
                    "fixture release absent"
                );
                std::thread::park_timeout(std::time::Duration::from_millis(10));
            }
            println!("https://github.com/iokaio/airk-feedback/issues/17");
        }
        "timeout" => loop {
            std::thread::park();
        },
        _ => println!("https://github.com/iokaio/airk-feedback/issues/17"),
    }
    ExitCode::SUCCESS
}
