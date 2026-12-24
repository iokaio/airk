// SPDX-License-Identifier: Apache-2.0
//! Documents and citations used by the isolated evidence fixture.
use super::super::*;

pub(crate) fn write_documents_and_citations(root: &Path) -> Result<()> {
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/workbench-v2/workspace/payments/Payments.xlsx"),
        root.join("api/payments.xlsx"),
    )?;
    fs::write(root.join("api/export.docx"), OFFICE_DOCUMENT)?;
    fs::write(
        root.join("api/relationship.rs"),
        "pub struct EvidenceSession;\nimpl EvidenceSession { pub fn open() -> Self { Self } }\npub fn reviewer() { EvidenceSession::open(); }\n",
    )?;
    fs::write(
        root.join("api/rename-old.md"),
        "# Reconciliation witness\nAn original detailed fixture records eight separate meaningful words for continuity.\n",
    )?;
    for path in ["valid.md", "changed.md", "moved.md", "missing.md"] {
        fs::write(
            root.join("api").join(path),
            format!("# Citation {path}\nThe indexed evidence is here.\n"),
        )?;
    }
    Ok(())
}

pub(crate) fn write_relationship_target(root: &Path) -> Result<()> {
    fs::write(
        root.join("api/relationship.ts"),
        "class Review { run() { ledger.lookup('settlement'); } }\n",
    )?;
    Ok(())
}

const OFFICE_DOCUMENT: &[u8] =
    include_bytes!("../../../../fixtures/split/agent_document/export.docx");
const UNSUPPORTED_PDF: &[u8] =
    include_bytes!("../../../../fixtures/split/agent_document/policy.pdf");

#[test]
fn index_reports_unsupported_pdf_and_retains_office_document_locations() -> Result<()> {
    use airk_core::agent_assist::{document::DocumentRequest, tools::AgentToolError};
    use std::time::{Duration, Instant};

    const CASES: &str = include_str!("../../../../fixtures/split/agent_document/contract.json");
    const PAYMENTS: &[u8] =
        include_bytes!("../../../../fixtures/workbench-v2/workspace/payments/Payments.xlsx");
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    for (name, bytes) in [
        ("export.docx", OFFICE_DOCUMENT),
        ("Payments.xlsx", PAYMENTS),
        ("policy.pdf", UNSUPPORTED_PDF),
    ] {
        fs::write(source.path().join(name), bytes)?;
    }
    let kernel = airk_kernel::Kernel::open(source.path(), Some(data.path().into()))?;
    let report = kernel.index()?;
    let cases: Value = serde_json::from_str(CASES)?;
    assert_eq!(report.indexed, 2);
    assert_eq!(serde_json::to_value(&report.skipped)?, cases["index_skips"]);
    let read = |args: &Value| {
        let request: DocumentRequest = serde_json::from_value(args.clone())?;
        kernel.read_document(
            &request,
            airk_core::identity::Sha256Digest::from_bytes([9; 32]),
            request.max_bytes(),
            Instant::now() + Duration::from_secs(5),
        )
    };
    for case in cases["cases"].as_array().context("document cases")? {
        let Some(locations) = case.get("locations") else {
            continue;
        };
        let result = serde_json::to_value(read(&case["request"])?)?;
        assert_eq!(result["schema"], cases["schema"]);
        assert_eq!(result["outcome"], "found");
        assert_eq!(result["locations"], *locations);
        assert!(
            result["revision"]
                .as_str()
                .is_some_and(|token| token.starts_with("airk-r1:"))
        );
    }
    let refusal = cases["refusals"]
        .as_array()
        .context("document refusals")?
        .iter()
        .find(|case| case["request"]["path"] == "policy.pdf")
        .context("PDF refusal")?;
    let error = read(&refusal["request"])
        .err()
        .context("PDF unexpectedly indexed")?;
    let typed = error
        .downcast_ref::<AgentToolError>()
        .context("untyped PDF refusal")?;
    assert_eq!(typed.code.as_str(), refusal["code"]);
    assert_eq!(
        fs::read(source.path().join("export.docx"))?,
        OFFICE_DOCUMENT
    );
    assert_eq!(fs::read(source.path().join("Payments.xlsx"))?, PAYMENTS);
    assert_eq!(fs::read(source.path().join("policy.pdf"))?, UNSUPPORTED_PDF);
    Ok(())
}
