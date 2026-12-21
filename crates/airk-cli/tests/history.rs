// SPDX-License-Identifier: Apache-2.0
//! Native reads of a named revision: the current one answers, a replaced one has expired.
use anyhow::Result;
mod common;
use serde_json::json;
use std::fs;

#[test]
fn a_replaced_revision_expires_and_reads_leave_sources_untouched() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let service = common::Service::reviewed(root.path(), data.path(), "default");
    fs::write(
        root.path().join("original.py"),
        "def original():\n    return 17\n",
    )?;
    fs::write(root.path().join("notes.md"), "# Notes\nFirst wording.\n")?;
    service.index()?;
    let first = service.read_tool("airk_file_info", json!({"path":"original.py"}))?;
    let old = first["read"]["publication"]["token"].as_str().unwrap();
    fs::write(
        root.path().join("original.py"),
        "def original():\n    return 29\n",
    )?;
    fs::write(root.path().join("notes.md"), "# Notes\nSecond wording.\n")?;
    service.index()?;
    let current = service.read_tool("airk_file_info", json!({"path":"original.py"}))?;
    let current = current["read"]["publication"]["token"].as_str().unwrap();
    assert_ne!(current, old);
    fs::write(root.path().join("original.py"), "LIVE_UNINDEXED_SENTINEL\n")?;
    // The generic code covers other faults too, so the message is part of what
    // proves that the named revision expired.
    let expired = json!({
        "code": "read_failed",
        "message": "current revision expired; repeat the request against the current index",
        "retryable": false,
    });
    for (tool, arguments) in [
        (
            "airk_read_file",
            json!({"path":"original.py","start_line":1,"end_line":2}),
        ),
        (
            "airk_read_file",
            json!({"path":"notes.md","start_line":1,"end_line":2}),
        ),
        ("airk_file_info", json!({"path":"notes.md"})),
        ("airk_outline", json!({"path":"notes.md"})),
        ("airk_context", json!({"path":"original.py","line":2})),
        ("airk_file_info", json!({"path":"original.py"})),
        ("airk_outline", json!({"path":"original.py"})),
    ] {
        let mut exact = arguments.clone();
        exact["revision"] = json!(old);
        assert_eq!(service.refused_tool(tool, exact)?, expired, "{arguments}");
        let mut exact = arguments.clone();
        exact["revision"] = json!(current);
        let response = service.read_tool(tool, exact)?;
        assert_eq!(response["read"]["publication"]["token"], current);
        assert_eq!(response["read"]["historical"], false);
        assert!(!response.to_string().contains("LIVE_UNINDEXED"));
        if tool == "airk_read_file" {
            let text = response["hits"][0]["text"].as_str().unwrap_or_default();
            let (now, then) = match arguments["path"].as_str() {
                Some("notes.md") => ("Second wording.", "First wording."),
                _ => ("return 29", "return 17"),
            };
            assert!(text.contains(now) && !text.contains(then), "{response}");
        }
    }
    assert_eq!(
        fs::read_to_string(root.path().join("original.py"))?,
        "LIVE_UNINDEXED_SENTINEL\n"
    );
    Ok(())
}
