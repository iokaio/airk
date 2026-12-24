// SPDX-License-Identifier: Apache-2.0
//! An owner read pins an indexed publication and refuses a replaced context.
use airk_core::evidence_read::{EvidenceResult, ReadOutput};
use anyhow::{Context, Result};
use serde_json::json;
use std::fs;
mod common;

#[test]
fn a_replaced_revision_expires_and_reads_leave_sources_untouched() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let code = root.path().join("original.py");
    let notes = root.path().join("notes.md");
    fs::write(&code, "def original():\n    return 17\n")?;
    fs::write(&notes, "# Notes\nFirst wording.\n")?;
    let service = common::Service::reviewed(root.path(), data.path(), "default");
    service.watch_off()?;
    service.index()?;
    let operations = [
        (
            json!({"op":"read","input":{"path":"original.py","lines":{"start":1,"end":2}}}),
            "return 29",
        ),
        (
            json!({"op":"read","input":{"path":"notes.md","lines":{"start":1,"end":2}}}),
            "Second wording.",
        ),
        (
            json!({"op":"read","input":{"path":"original.py","outline":true}}),
            "original",
        ),
        (
            json!({"op":"read","input":{"path":"notes.md","outline":true}}),
            "Notes",
        ),
    ];
    let answer = |operation, context| {
        service
            .evidence(operation, context, None)?
            .map_err(|error| anyhow::anyhow!("evidence refused: {error:?}"))
    };
    let old = answer(operations[0].0.clone(), None)?.context;
    fs::write(&code, "def original():\n    return 29\n")?;
    fs::write(&notes, "# Notes\nSecond wording.\n")?;
    service.index()?;
    let current = answer(operations[0].0.clone(), None)?.context;
    assert_ne!(current.publications, old.publications);
    fs::write(&code, "LIVE_UNINDEXED_SENTINEL\n")?;
    for (operation, expected) in operations {
        let refused = service
            .evidence(operation.clone(), Some(&old), None)?
            .err()
            .context("a replaced context returned evidence")?;
        assert_eq!(refused.code, "read_context_changed", "{refused:?}");
        assert_eq!(refused.context.as_ref(), Some(&current));
        assert!(!refused.retryable);
        let reply = answer(operation, Some(&current))?;
        assert_eq!(reply.context, current);
        let EvidenceResult::Read(result) = reply.result else {
            anyhow::bail!("a read returned another operation");
        };
        match *result {
            ReadOutput::Code(lines) => {
                assert!(lines.text.contains(expected), "{lines:?}");
                assert!(!lines.text.contains("LIVE_UNINDEXED_SENTINEL"));
                assert!(
                    !lines.text.contains("return 17") && !lines.text.contains("First wording.")
                );
                assert_eq!(
                    Some(lines.citation.revision),
                    current.publications[0].revision
                );
            }
            ReadOutput::Outline(outline) => {
                assert_eq!(outline.entries[0].name, expected);
                assert_eq!(Some(outline.revision), current.publications[0].revision);
            }
            ReadOutput::Document(document) => {
                let output = serde_json::to_string(&document)?;
                assert!(
                    output.contains(expected) && !output.contains("First wording."),
                    "{output}"
                );
            }
        }
    }
    assert_eq!(fs::read_to_string(&code)?, "LIVE_UNINDEXED_SENTINEL\n");
    assert_eq!(fs::read_to_string(&notes)?, "# Notes\nSecond wording.\n");
    service.shutdown_reviewed()?;
    Ok(())
}
