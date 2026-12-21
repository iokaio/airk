// SPDX-License-Identifier: Apache-2.0
//! A discovery cursor resumes the exact next item on every compact page.
use anyhow::Result;
use serde_json::{Value, json};
use std::fs;
mod common;

#[test]
fn compact_file_outline_and_fact_pages_resume_at_their_cursor() -> Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    fs::write(
        root.path().join("many.rs"),
        "pub fn alpha() {}\npub fn beta() {}\n",
    )?;
    fs::write(
        root.path().join("other.txt"),
        "Original discovery fixture.\n",
    )?;
    let service = common::Service::reviewed(root.path(), state.path(), "default");
    service.index()?;
    let tool = |name: &str, arguments: Value| service.read_tool(name, arguments);
    let first = tool("airk_list_files", json!({"limit":1}))?;
    let next = tool(
        "airk_list_files",
        json!({"limit":1,"cursor":first["cursor"]}),
    )?;
    assert_eq!(first["paths"], json!(["many.rs"]));
    assert_eq!(next["paths"], json!(["other.txt"]));
    assert_eq!(next["truncated"], false);

    let first = tool(
        "airk_outline",
        json!({"path":"many.rs","compact":true,"limit":1}),
    )?;
    let next = tool(
        "airk_outline",
        json!({"path":"many.rs","compact":true,"limit":1,"cursor":first["cursor"]}),
    )?;
    assert_eq!(first["items"][0]["name"], "alpha");
    assert_eq!(next["items"][0]["name"], "beta");
    assert!(next.get("facts").is_none());
    assert_eq!(next["truncated"], false);
    let first = tool("airk_code_facts", json!({"kind":"definition","limit":1}))?;
    let next = tool(
        "airk_code_facts",
        json!({"kind":"definition","limit":1,"cursor":first["cursor"]}),
    )?;
    assert_eq!(first["items"][0]["name"], "alpha");
    assert_eq!(next["items"][0]["name"], "beta");
    assert_eq!(next["truncated"], false);
    Ok(())
}
