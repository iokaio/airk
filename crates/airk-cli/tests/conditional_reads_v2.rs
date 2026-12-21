// SPDX-License-Identifier: Apache-2.0
//! Conditional native reads and revision identity. `airk.cli/1` has no
//! conditional input, so the native tools own this until T15 replaces them.
use anyhow::{Context, Result};
mod common;
use serde_json::json;
use std::fs;

#[test]
fn four_conditional_reads_preserve_exact_identity() -> Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    fs::write(
        root.path().join("weather.py"),
        "def aurora_temperature():\n    return 17\n",
    )?;
    let service = common::Service::reviewed(root.path(), state.path(), "default");
    service.index()?;
    let info = service.read_tool("airk_file_info", json!({"path":"weather.py"}))?;
    let source_hash = info["content_hash"].as_str().context("source hash")?;
    let source_only = service.read_tool(
        "airk_file_info",
        json!({"path":"weather.py","known_hash":source_hash}),
    )?;
    assert_eq!(source_only["read"]["status"], "content");
    let first_line = service.read_tool(
        "airk_read_file",
        json!({"path":"weather.py","start_line":1,"end_line":1}),
    )?;
    let validator = first_line["read"]["validator"]
        .as_str()
        .context("line validator")?;
    let changed_span = service.read_tool(
        "airk_read_file",
        json!({"path":"weather.py","start_line":2,"end_line":2,"if_evidence":validator}),
    )?;
    assert_eq!(changed_span["read"]["status"], "content");
    assert_ne!(changed_span["read"]["validator"], validator);
    for (tool, arguments) in [
        ("airk_file_info", json!({"path":"weather.py"})),
        (
            "airk_read_file",
            json!({"path":"weather.py","start_line":1,"end_line":2}),
        ),
        ("airk_outline", json!({"path":"weather.py"})),
        ("airk_context", json!({"path":"weather.py","line":1})),
    ] {
        let first = service.read_tool(tool, arguments.clone())?;
        assert_eq!(first["read"]["status"], "content");
        let mut conditional = arguments;
        conditional["if_evidence"] = first["read"]["validator"].clone();
        let second = service.read_tool(tool, conditional)?;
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
    let first_service = common::Service::reviewed(root.path(), first_state.path(), "default");
    let second_service = common::Service::reviewed(root.path(), second_state.path(), "default");
    first_service.index()?;
    second_service.index()?;
    let first = first_service.read_tool("airk_file_info", json!({"path":"identity.txt"}))?;
    let second = second_service.read_tool("airk_file_info", json!({"path":"identity.txt"}))?;
    let (first, second) = (
        &first["read"]["publication"],
        &second["read"]["publication"],
    );
    assert_eq!(first["generation"], second["generation"]);
    assert_ne!(first["incarnation"], second["incarnation"]);
    let token = first["token"].as_str().context("token")?;
    for (service, candidate) in [
        (&second_service, token.to_owned()),
        (&first_service, {
            let mut t: airk_core::identity::RevisionToken = token.parse()?;
            t.revision = airk_core::identity::Sha256Digest::from_bytes([0x5a; 32]);
            t.to_string()
        }),
        (&first_service, {
            let mut t: airk_core::identity::RevisionToken = token.parse()?;
            t.generation += 1;
            t.to_string()
        }),
    ] {
        let refused = service.refused_tool(
            "airk_file_info",
            json!({"path":"identity.txt","revision":candidate}),
        )?;
        assert_eq!(
            refused,
            json!({
                "code": "read_failed",
                "message": "current revision expired; repeat the request against the current index",
                "retryable": false,
            })
        );
    }
    // The same request with a service's own revision is answered.
    let own = first_service.read_tool(
        "airk_file_info",
        json!({"path":"identity.txt","revision":token}),
    )?;
    assert_eq!(own["read"]["publication"]["token"], token);
    Ok(())
}
