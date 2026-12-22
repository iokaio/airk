// SPDX-License-Identifier: Apache-2.0
//! Continuations advance to the next directory, outline entry or definition.
use airk_core::evidence_read::{EvidenceResult, ReadOutput};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::fs;
mod common;

#[test]
fn tree_outline_and_definition_pages_resume_at_their_cursor() -> Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    for directory in ["alpha", "beta"] {
        fs::create_dir(root.path().join(directory))?;
        fs::write(
            root.path().join(directory).join("record.txt"),
            "Original discovery fixture.\n",
        )?;
    }
    let source = (0..102)
        .map(|n| format!("pub fn alpha_{n:03}() {{}}\n"))
        .collect::<String>();
    fs::write(root.path().join("many.rs"), &source)?;
    for directory in ["alpha", "beta"] {
        fs::write(
            root.path().join(directory).join("probe.rs"),
            "pub fn shared_probe() {}\n",
        )?;
    }
    let service = common::Service::reviewed(root.path(), state.path(), "default");
    service.index()?;
    let folder = service.folder();
    let mut token: Option<String> = None;
    for path in [".", "alpha", "beta"] {
        let mut command = vec!["folder", "tree", "--in", &folder, "--limit", "1"];
        if let Some(token) = token.as_deref() {
            command.extend(["--continue", token]);
        }
        let page = service.ask(&command)?;
        let rows = page["rows"].as_array().context("tree rows")?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["path"], path);
        token = page
            .get("continuation")
            .and_then(Value::as_str)
            .map(str::to_owned);
        assert_eq!(token.is_some(), path != "beta", "{page}");
    }

    let answer = |operation: Value, token| {
        service
            .evidence(operation, None, token)?
            .map_err(|error| anyhow::anyhow!("{error:?}"))
    };
    let outline = json!({"op":"read","input":{"path":"many.rs","outline":true}});
    let first = answer(outline.clone(), None)?;
    let next = first
        .continuation
        .as_deref()
        .context("second outline page")?;
    let second = answer(outline, Some(next))?;
    let names = |result| -> Result<Vec<String>> {
        match result {
            EvidenceResult::Read(read) => match *read {
                ReadOutput::Outline(outline) => Ok(outline
                    .entries
                    .into_iter()
                    .map(|entry| entry.name)
                    .collect()),
                _ => anyhow::bail!("outline returned another read kind"),
            },
            _ => anyhow::bail!("outline returned another operation"),
        }
    };
    assert_eq!(
        names(first.result)?,
        (0..100)
            .map(|n| format!("alpha_{n:03}"))
            .collect::<Vec<_>>()
    );
    assert_eq!(names(second.result)?, ["alpha_100", "alpha_101"]);
    assert_eq!(second.continuation, None);

    let search = json!({"op":"search","input":{"query":"shared_probe","match":"exact","kind":"definition","limit":1,"order":"path"}});
    let first = answer(search.clone(), None)?;
    let next = first
        .continuation
        .as_deref()
        .context("second definition page")?;
    let second = answer(search, Some(next))?;
    for (page, path) in [(first, "alpha/probe.rs"), (second, "beta/probe.rs")] {
        let EvidenceResult::Search(search) = page.result else {
            anyhow::bail!("expected definitions")
        };
        assert_eq!(search.results.len(), 1);
        let hit = &search.results[0];
        let definition = hit.definition.as_ref().context("definition in result")?;
        assert_eq!(
            (&*definition.name, definition.start_line),
            ("shared_probe", 1)
        );
        assert_eq!(hit.path, path);
    }
    service.shutdown_reviewed()?;
    Ok(())
}
