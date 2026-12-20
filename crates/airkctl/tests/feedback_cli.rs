// SPDX-License-Identifier: Apache-2.0

#[test]
fn feedback_cli_refuses_redirected_invocation() {
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_airk"))
        .args(["--output", "json", "feedback"])
        .env_remove("PATH")
        .output()
        .unwrap();
    assert!(!result.status.success());
    let stderr = String::from_utf8(result.stderr).unwrap();
    let stdout = String::from_utf8(result.stdout).unwrap();
    assert!(format!("{stderr}{stdout}").contains("feedback_interactive_required"));
}

#[test]
fn retired_workbench_console_refuses_redirected_invocation() {
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_airk"))
        .args(["workbench", "--console", "--output", "json"])
        .env_remove("PATH")
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    let error: serde_json::Value = serde_json::from_slice(&result.stderr).unwrap();
    assert_eq!(error["code"], "workbench_terminal_owner_unavailable");
    assert_eq!(error["retryable"], false);
}
