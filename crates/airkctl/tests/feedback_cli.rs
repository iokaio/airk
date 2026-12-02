// SPDX-License-Identifier: Apache-2.0

#[test]
fn feedback_cli_refuses_redirected_invocation() {
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_airkctl"))
        .args(["--output", "json", "feedback"])
        .env_remove("PATH")
        .output()
        .unwrap();
    assert!(!result.status.success());
    let stderr = String::from_utf8(result.stderr).unwrap();
    let stdout = String::from_utf8(result.stdout).unwrap();
    assert!(format!("{stderr}{stdout}").contains("feedback_interactive_required"));
}
