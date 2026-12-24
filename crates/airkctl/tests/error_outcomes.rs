// SPDX-License-Identifier: Apache-2.0
//! Process environment and exit semantics must run the actual airk executable.
use serde_json::Value;
use std::process::Command;

#[test]
fn real_process_constructs_the_parser_for_offline_commands_and_errors()
-> Result<(), Box<dyn std::error::Error>> {
    for (arguments, expected) in [
        (vec!["--help"], 0),
        (vec!["--version"], 0),
        (vec!["search", "--json"], 2),
        (vec!["service", "health", "--output", "json"], 2),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_airk"))
            .args(&arguments)
            .output()?;
        assert_eq!(
            output.status.code(),
            Some(expected),
            "{arguments:?}: {output:?}"
        );
        if expected == 0 {
            assert!(!output.stdout.is_empty());
            assert!(output.stderr.is_empty());
        } else {
            // A public command answers on stdout, a private one on stderr.
            let outcome: Value = if arguments.contains(&"--json") {
                assert!(output.stderr.is_empty());
                serde_json::from_slice::<Value>(&output.stdout)?["error"].take()
            } else {
                assert!(output.stdout.is_empty());
                serde_json::from_slice(&output.stderr)?
            };
            assert_eq!(outcome["code"], "usage");
        }
    }
    Ok(())
}

#[test]
fn service_refusal_is_backtrace_independent_in_the_real_process()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let missing = directory.path().join("missing-runtime");
    for backtrace in ["0", "1", "full"] {
        for format in ["json", "text"] {
            let output = Command::new(env!("CARGO_BIN_EXE_airk"))
                .arg("--service-runtime-dir")
                .arg(&missing)
                // Health is a nonstarting observation of this exact endpoint.
                // Online tool reads also admit the installed pair before service access.
                .args(["--output", format, "service", "health"])
                .env_remove("AIRK_ERROR_FORMAT")
                .env("RUST_BACKTRACE", backtrace)
                .env("RUST_LIB_BACKTRACE", backtrace)
                .output()?;
            assert_eq!(
                output.status.code(),
                Some(3),
                "{backtrace}/{format}: {output:?}"
            );
            assert!(output.stdout.is_empty(), "{backtrace}/{format}: {output:?}");
            if format == "json" {
                let outcome: Value = serde_json::from_slice(&output.stderr)?;
                assert_eq!(outcome["airkctl_error"], 1);
                assert_eq!(outcome["class"], "service_missing");
                assert_eq!(outcome["code"], "service_unavailable");
                assert_eq!(outcome["retryable"], true);
                assert!(outcome["message"].as_str().unwrap().contains("not running"));
            } else {
                assert!(String::from_utf8_lossy(&output.stderr).starts_with("airk: "));
            }
            assert!(!String::from_utf8_lossy(&output.stderr).contains("stack backtrace"));
            assert!(
                !missing.exists(),
                "missing service must not create runtime state"
            );
        }
    }
    Ok(())
}

#[test]
fn document_read_still_refuses_folder_root_selectors_and_parent_paths()
-> Result<(), Box<dyn std::error::Error>> {
    for path in [".", "Payments:.", "../outside.txt"] {
        let output = Command::new(env!("CARGO_BIN_EXE_airk"))
            .args(["read", path, "--json"])
            .output()?;
        assert_eq!(output.status.code(), Some(2), "{path}: {output:?}");
        assert!(output.stderr.is_empty(), "{path}: {output:?}");
        let outcome: Value = serde_json::from_slice(&output.stdout)?;
        assert_eq!(outcome["command"], "read");
        assert_eq!(outcome["ok"], false);
        assert_eq!(outcome["error"]["code"], "invalid_location");
        assert_eq!(outcome["error"]["retryable"], false);
    }
    Ok(())
}
