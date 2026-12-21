// SPDX-License-Identifier: Apache-2.0
//! Native clients refuse unavailable services without opening legacy storage.
use airk_kernel::Kernel;
use airk_store::{FileStore, current::CurrentScope, quota::Quota};
use anyhow::Result;
use serde_json::Value;
use std::fs;
mod common;

/// A well-formed folder ID. No service answers, so nothing resolves it.
const FOLDER: &str = "idx_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[test]
fn cli_service_refusal_preserves_locked_legacy_storage() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    fs::write(root.path().join("fixture.txt"), "gate contention fixture\n")?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let store = FileStore::new(data.path().join("collections-1.2/default"));
    let owner: Value =
        serde_json::from_slice(&fs::read(store.directory().join("current-owner.json"))?)?;
    let scope: CurrentScope = serde_json::from_value(owner["scope"].clone())?;
    let quota = Quota::open(data.path())?;
    let writer = store.lock()?;
    let capacity = store.current_database_capacity(&scope)?;
    let current = store.current_write(&writer, &quota, &scope, capacity)?;
    let before = fs::read(store.directory().join("current-owner.json"))?;
    // Backtrace environment/exit coverage lives in airkctl/tests/error_outcomes.rs,
    // where the actual executable receives the environment in a child process.
    let run = |arguments: &[&str]| {
        common::ctl::Ctl::new()
            .without_installation()
            .arg("--service-runtime-dir")
            .arg(data.path().join("missing-runtime"))
            .args(arguments)
            .args(["--in", FOLDER])
            .output()
    };
    let refused = |arguments: &[&str]| -> Result<()> {
        let output = run(&[arguments, &["--json"]].concat())?;
        let (exit, error, data) = common::ctl::error(&output)?;
        // A missing service is exit 3 and retryable; airk starts and opens
        // nothing to answer.
        assert_eq!(exit, 3, "{arguments:?}: {output:?}");
        assert!(data.is_null(), "{arguments:?}: {data}");
        assert_eq!(
            error["code"], "service_unavailable",
            "{arguments:?}: {error}"
        );
        assert_eq!(error["retryable"], true);
        let message = error["message"].as_str().unwrap();
        assert!(message.contains("not running"), "{message}");
        assert!(!message.contains("stack backtrace"), "{message}");
        Ok(())
    };
    for arguments in [
        &["index", "status"][..],
        &["index", "refresh"],
        &["read", "fixture.txt", "--lines", "1:1"],
    ] {
        refused(arguments)?;
    }
    assert_eq!(
        fs::read(store.directory().join("current-owner.json"))?,
        before
    );
    assert!(!data.path().join("missing-runtime").exists());
    drop(current);
    drop(writer);
    // Invalid durable ownership is an operational error, never a busy result.
    fs::write(
        store.directory().join("current-owner.json"),
        "invalid owner",
    )?;
    // airk never opens project storage, so an invalid owner file cannot
    // become a busy or storage result: the answer is the missing service.
    refused(&["index", "status"])?;
    let output = run(&["index", "status"])?;
    assert_eq!(output.status.code(), Some(3), "text refusal: {output:?}");
    assert!(output.stdout.is_empty(), "text refusal: {output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).starts_with("airk: "));
    Ok(())
}
