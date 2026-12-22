// SPDX-License-Identifier: Apache-2.0
//! The current reference and context checks carry exact evidence identity.
use anyhow::{Context, Result};
use serde_json::json;
use std::fs;
mod common;

#[test]
fn references_keep_the_original_span_and_refuse_a_changed_publication() -> Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let path = root.path().join("weather.py");
    fs::write(&path, "def aurora_temperature():\n    return 17\n")?;
    let service = common::Service::reviewed(root.path(), state.path(), "default");
    service.watch_off()?;
    service.index()?;
    let first = service.agent_result("read_source", json!({"path":"weather.py","lines":"1:1"}))?;
    let second = service.agent_result("read_source", json!({"path":"weather.py","lines":"2:2"}))?;
    let first = &first["result"]["output"];
    let second = &second["result"]["output"];
    assert_eq!(first["lines"], json!({"start":1,"end":1}), "{first}");
    assert_eq!(second["lines"], json!({"start":2,"end":2}), "{second}");
    assert_eq!(
        first["citation"]["content_hash"],
        second["citation"]["content_hash"]
    );
    assert_eq!(
        first["citation"]["revision"],
        second["citation"]["revision"]
    );
    assert_ne!(first["ref"], second["ref"]);
    let reference = first["ref"].as_str().context("first-line reference")?;
    let from_ref = service.agent_result("read_source", json!({"ref":reference}))?;
    assert_eq!(&from_ref["result"]["output"], first);
    fs::write(&path, "def aurora_temperature():\n    return 29\n")?;
    service.index()?;
    let operation = json!({"op":"read","input":{"ref":reference}});
    let refused = service
        .evidence(operation, None, None)?
        .err()
        .context("an old reference answered")?;
    assert_eq!(refused.code, "reference_changed", "{refused:?}");
    assert!(!refused.retryable);
    service.shutdown_reviewed()?;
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
    let first_service = common::Service::reviewed(root.path(), first_state.path(), "first");
    let second_service = common::Service::reviewed(root.path(), second_state.path(), "second");
    first_service.index()?;
    second_service.index()?;
    let read = json!({"op":"read","input":{"path":"identity.txt","lines":{"start":1,"end":1}}});
    let first = first_service
        .evidence(read.clone(), None, None)?
        .map_err(|error| anyhow::anyhow!("{error:?}"))?
        .context;
    let second = second_service
        .evidence(read.clone(), None, None)?
        .map_err(|error| anyhow::anyhow!("{error:?}"))?
        .context;
    let first_token = first.publications[0]
        .revision
        .context("first publication")?;
    let second_token = second.publications[0]
        .revision
        .context("second publication")?;
    assert_eq!(first_token.generation, second_token.generation);
    assert_ne!(first_token.incarnation, second_token.incarnation);
    for (service, current, candidate) in [
        (&second_service, &second, first_token),
        (
            &first_service,
            &first,
            airk_core::identity::RevisionToken {
                revision: airk_core::identity::Sha256Digest::from_bytes([0x5a; 32]),
                ..first_token
            },
        ),
        (
            &first_service,
            &first,
            airk_core::identity::RevisionToken {
                generation: first_token.generation + 1,
                ..first_token
            },
        ),
    ] {
        let mut requested = current.clone();
        requested.publications[0].revision = Some(candidate);
        let refused = service
            .evidence(read.clone(), Some(&requested), None)?
            .err()
            .context("a foreign publication returned evidence")?;
        assert_eq!(refused.code, "read_context_changed", "{refused:?}");
        assert_eq!(refused.context.as_ref(), Some(current));
        assert!(!refused.retryable);
        let accepted = service
            .evidence(read.clone(), Some(current), None)?
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        assert_eq!(&accepted.context, current);
    }
    first_service.shutdown_reviewed()?;
    second_service.shutdown_reviewed()?;
    Ok(())
}
