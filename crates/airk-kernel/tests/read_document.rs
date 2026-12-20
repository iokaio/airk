// SPDX-License-Identifier: Apache-2.0
//! The exact-document contract against real Word and Excel index inputs.
use airk_core::agent_assist::{
    document::{DocumentReply, TIME_LIMIT},
    tools::AgentToolError,
};
use airk_kernel::Kernel;
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{
    fs,
    time::{Duration, Instant},
};

const CASES: &str = include_str!("../../../fixtures/split/agent_document/contract.json");
const DOCX: &[u8] = include_bytes!("../../../fixtures/split/agent_document/export.docx");
const PDF: &[u8] = include_bytes!("../../../fixtures/split/agent_document/policy.pdf");
const XLSX: &[u8] =
    include_bytes!("../../../fixtures/workbench-v2/workspace/payments/Payments.xlsx");

fn read(kernel: &Kernel, request: Value) -> Result<DocumentReply> {
    kernel.read_document(
        &serde_json::from_value(request)?,
        Instant::now() + TIME_LIMIT,
    )
}

fn expect_code(kernel: &Kernel, request: Value, code: &str) -> Result<()> {
    let error = read(kernel, request).expect_err("document must be refused");
    assert_eq!(
        error
            .downcast_ref::<AgentToolError>()
            .context("typed document refusal")?
            .code
            .as_str(),
        code
    );
    Ok(())
}

#[test]
fn read_document_real_locators_phrase_and_refusals() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    for (path, bytes) in [
        ("export.docx", DOCX),
        ("policy.pdf", PDF),
        ("Payments.xlsx", XLSX),
        ("src.rs", b"fn main() {}\n" as &[u8]),
        ("legacy.doc", b"\x00legacy\x00" as &[u8]),
    ] {
        fs::write(root.path().join(path), bytes)?;
    }
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.configure_vectors(false)?;
    let report = kernel.index()?;

    let cases: Value = serde_json::from_str(CASES)?;
    for expected in cases["index_skips"].as_array().context("index skips")? {
        let skipped = report
            .skipped
            .iter()
            .find(|skip| expected["path"] == skip.path.as_str())
            .context("missing ordinary indexing refusal")?;
        assert_eq!(serde_json::to_value(skipped)?, *expected);
    }
    for case in cases["cases"].as_array().context("success cases")? {
        let reply = read(&kernel, case["request"].clone())
            .with_context(|| format!("document request: {}", case["request"]))?;
        let observed = serde_json::to_value(reply)?;
        assert_eq!(observed["schema"], cases["schema"]);
        assert!(
            observed["revision"]
                .as_str()
                .is_some_and(|revision| revision.starts_with("airk-r1:"))
        );
        assert_eq!(observed["truncated"], false);
        assert_eq!(
            observed["outcome"],
            case.get("outcome").cloned().unwrap_or(json!("found")),
            "request: {}, reply: {observed}",
            case["request"]
        );
        if let Some(expected) = case.get("locations") {
            assert_eq!(
                &observed["locations"], expected,
                "input: {}",
                case["request"]
            );
        }
        if let Some(expected) = case.get("locators") {
            let locators: Vec<_> = observed["locations"]
                .as_array()
                .context("locations")?
                .iter()
                .map(|row| row["location"].clone())
                .collect();
            assert_eq!(json!(locators), *expected);
        }
    }
    for case in cases["refusals"].as_array().context("refusals")? {
        expect_code(
            &kernel,
            case["request"].clone(),
            case["code"].as_str().context("code")?,
        )?;
    }
    fs::write(root.path().join("export.docx"), b"changed")?;
    expect_code(&kernel, json!({"path":"export.docx"}), "stale")?;
    Ok(())
}

#[test]
fn read_document_refuses_unavailable_publication_and_expired_deadline_without_text() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    fs::write(root.path().join("export.docx"), DOCX)?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.configure_vectors(false)?;
    let arguments = json!({"path": "export.docx"});

    expect_code(&kernel, arguments.clone(), "index_unavailable")?;
    kernel.index()?;
    assert!(
        read(&kernel, arguments.clone())?
            .locations
            .iter()
            .any(|location| !location.text.is_empty())
    );

    let request = serde_json::from_value(arguments)?;
    let expired = Instant::now() - Duration::from_secs(1);
    let error = kernel
        .read_document(&request, expired)
        .expect_err("an expired read must return no document reply");
    let refusal = error
        .downcast_ref::<AgentToolError>()
        .context("typed deadline refusal")?;
    assert_eq!(
        refusal.body(),
        json!({"error": {
            "code": "source_unverified",
            "message": "Could not verify the live document within the read budget."
        }})
    );
    Ok(())
}

#[test]
fn read_document_resumes_utf8_without_skipping_text_or_exceeding_budget() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let source = format!(
        "# Long text\n\n{}",
        "A cited paragraph with em dashes — and quotes \".\n".repeat(1800)
    );
    fs::write(root.path().join("long.md"), &source)?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let cases: Value = serde_json::from_str(CASES)?;
    let mut request = cases["pagination"]["request"].clone();
    let reply = read(&kernel, request.clone())?;
    assert_eq!(
        reply.truncated,
        cases["pagination"]["continuation_required"]
    );
    assert!(serde_json::to_vec(&reply)?.len() <= 12 * 1024);
    let revision = reply.revision;
    let mut reconstructed = String::new();
    let consume = |reply: &DocumentReply, text: &mut String| {
        for location in &reply.locations {
            text.push_str(&location.text);
        }
    };
    consume(&reply, &mut reconstructed);
    let mut next = reply.continuation.context("first page continuation")?;
    let mut stale = request.clone();
    stale["phrase"] = json!("cited paragraph");
    stale["continuation"] = json!(next);
    expect_code(&kernel, stale, "stale")?;
    for _ in 0..32 {
        request["continuation"] = json!(next);
        let reply = read(&kernel, request.clone())?;
        assert_eq!(reply.revision, revision);
        assert!(!reply.locations.is_empty(), "continuation did not advance");
        assert!(serde_json::to_vec(&reply)?.len() <= 12 * 1024);
        consume(&reply, &mut reconstructed);
        let Some(continuation) = reply.continuation else {
            assert!(!reply.truncated);
            assert_eq!(reconstructed, source);
            return Ok(());
        };
        assert_ne!(continuation, next);
        next = continuation;
    }
    anyhow::bail!("document did not reach its end");
}
