// SPDX-License-Identifier: Apache-2.0
//! Original CLI fixtures for exact conditional reads and revision identity.
use anyhow::{Context, Result};
mod common;
use serde_json::Value;
use std::{fs, path::Path, process::Output};

fn run(root: &Path, state: &Path, args: &[&str]) -> Result<Output> {
    Ok(common::evidence_command(root, state, "default")
        .args(args)
        .output()?)
}

fn call(root: &Path, state: &Path, args: &[&str]) -> Result<Value> {
    common::call(root, state, "default", args)
}

#[test]
fn four_conditional_reads_preserve_exact_identity() -> Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    fs::write(
        root.path().join("weather.py"),
        "def aurora_temperature():\n    return 17\n",
    )?;
    let _service = common::Service::reviewed(root.path(), state.path(), "default");
    call(root.path(), state.path(), &["index"])?;
    let info = call(root.path(), state.path(), &["info", "weather.py"])?;
    let source_hash = info["content_hash"].as_str().context("source hash")?;
    let source_only = call(
        root.path(),
        state.path(),
        &["info", "weather.py", "--known-hash", source_hash],
    )?;
    assert_eq!(source_only["read"]["status"], "content");
    let first_line = call(
        root.path(),
        state.path(),
        &["read", "weather.py", "--start-line", "1", "--end-line", "1"],
    )?;
    let validator = first_line["read"]["validator"]
        .as_str()
        .context("line validator")?;
    let changed_span = call(
        root.path(),
        state.path(),
        &[
            "read",
            "weather.py",
            "--start-line",
            "2",
            "--end-line",
            "2",
            "--if-evidence",
            validator,
        ],
    )?;
    assert_eq!(changed_span["read"]["status"], "content");
    assert_ne!(changed_span["read"]["validator"], validator);
    for args in [
        vec!["info", "weather.py"],
        vec!["read", "weather.py", "--start-line", "1", "--end-line", "2"],
        vec!["outline", "weather.py"],
        vec!["context", "weather.py", "1"],
    ] {
        let first = call(root.path(), state.path(), &args)?;
        assert_eq!(first["read"]["status"], "content");
        let validator = first["read"]["validator"].as_str().context("validator")?;
        let mut conditional = args.clone();
        conditional.extend(["--if-evidence", validator]);
        let second = call(root.path(), state.path(), &conditional)?;
        assert_eq!(second["read"]["status"], "not_modified");
        assert_eq!(second["read"]["publication"], first["read"]["publication"]);
        assert!(second.get("hits").is_none() && second.get("facts").is_none());
    }
    Ok(())
}

#[test]
fn equal_generation_foreign_and_forked_revisions_are_rejected() -> Result<()> {
    let root = tempfile::tempdir()?;
    let first_state = tempfile::tempdir()?;
    let second_state = tempfile::tempdir()?;
    fs::write(
        root.path().join("identity.txt"),
        "Independent original polar evidence.\n",
    )?;
    let _first = common::Service::reviewed(root.path(), first_state.path(), "default");
    let _second = common::Service::reviewed(root.path(), second_state.path(), "default");
    call(root.path(), first_state.path(), &["index"])?;
    call(root.path(), second_state.path(), &["index"])?;
    let first = call(root.path(), first_state.path(), &["info", "identity.txt"])?;
    let second = call(root.path(), second_state.path(), &["info", "identity.txt"])?;
    let (first, second) = (
        &first["read"]["publication"],
        &second["read"]["publication"],
    );
    assert_eq!(first["generation"], second["generation"]);
    assert_ne!(first["incarnation"], second["incarnation"]);
    let token = first["token"].as_str().context("token")?;
    for (state, candidate) in [
        (second_state.path(), token.to_owned()),
        (first_state.path(), {
            let mut t: airk_core::identity::RevisionToken = token.parse()?;
            t.revision = airk_core::identity::Sha256Digest::from_bytes([0x5a; 32]);
            t.to_string()
        }),
        (first_state.path(), {
            let mut t: airk_core::identity::RevisionToken = token.parse()?;
            t.generation += 1;
            t.to_string()
        }),
    ] {
        assert!(
            !run(
                root.path(),
                state,
                &["info", "identity.txt", "--revision", &candidate]
            )?
            .status
            .success()
        );
    }
    Ok(())
}
