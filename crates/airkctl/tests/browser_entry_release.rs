// SPDX-License-Identifier: Apache-2.0
//! Shipping-profile exclusion for the Windows browser fixture entry.
#![cfg(all(windows, not(debug_assertions)))]

use std::{fs, process::Command};

#[test]
fn release_client_excludes_browser_fixture_entry() {
    let executable = env!("CARGO_BIN_EXE_airk");
    // A version-only invocation cannot start a browser even if argument parsing regresses.
    let output = Command::new(executable)
        .args(["--test-browser-entry", "--version"])
        .output()
        .expect("run the release client");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    assert!(
        diagnostic.contains("unexpected argument '--test-browser-entry'"),
        "the release client did not reject the fixture option as unknown: {diagnostic}"
    );

    let image = fs::read(executable).expect("read the release client");
    for marker in [
        "--test-browser-entry",
        "enable_fixture_browser_entry",
        "admin_fixture_entry_write_failed",
    ] {
        assert!(
            !image
                .windows(marker.len())
                .any(|bytes| bytes == marker.as_bytes()),
            "the release client contains the fixture marker {marker}"
        );
    }
}
