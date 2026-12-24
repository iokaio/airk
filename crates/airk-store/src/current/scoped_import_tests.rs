// SPDX-License-Identifier: Apache-2.0
//! Imported references cannot prove authority over their own symbol origin.
use super::{
    CurrentRead, CurrentScope,
    analysis::AnalysisEvidence,
    plain_tests,
    plain_writer::{PlainPublication, PlainResource},
};
use crate::FileStore;
use airk_core::{
    AnalysisManifest, Citation, CodeEvidence, DocumentLocation, EvidenceBasis, FactHit,
    RelationshipHit,
    identity::{Incarnation, Sha256Digest},
    index_catalog::PathScope,
    scoped_reads::{CompiledPathAtom, CompiledReadScope, CompiledSourceAtom, ScopeReadRefused},
};
use anyhow::{Context, Result};
use std::{collections::BTreeMap, sync::Arc};

struct Fixture {
    read: Arc<CurrentRead>,
    store: FileStore,
    evidence: AnalysisEvidence,
    symbol: String,
    _directory: tempfile::TempDir,
}

fn fact(path: &str, kind: &str, symbol: &str, basis: EvidenceBasis) -> FactHit {
    FactHit {
        candidate: false,
        continuity_key: None,
        name: if kind == "definition" {
            "secret"
        } else {
            "secret-use"
        }
        .into(),
        kind: kind.into(),
        syntax_kind: kind.into(),
        language: "rust".into(),
        citation: Citation {
            path: path.into(),
            content_hash: Sha256Digest::from_bytes([4; 32]).to_string(),
            start_line: 1,
            end_line: 1,
            location: DocumentLocation::Lines { start: 1, end: 1 },
        },
        document: None,
        code: Some(CodeEvidence {
            fingerprints: None,
            symbol_id: symbol.into(),
            qualified_name: "fixture::secret".into(),
            scope: vec![],
            owner_id: None,
            signature: None,
            span: None,
            signature_span: None,
            parameters: None,
            return_type: None,
            modifiers: vec![],
            documentation: None,
            target: None,
            basis,
            producer: "scoped-origin-fixture".into(),
            producer_version: "1".into(),
            coverage: "Original bounded fixture".into(),
            details_truncated: false,
        }),
    }
}

impl Fixture {
    fn new(private_definition: bool) -> Result<Self> {
        Self::with_basis(private_definition, EvidenceBasis::Imported)
    }
    fn with_basis(private_definition: bool, basis: EvidenceBasis) -> Result<Self> {
        Self::with_reference(private_definition, basis, true)
    }

    fn with_reference(
        private_definition: bool,
        basis: EvidenceBasis,
        include_reference: bool,
    ) -> Result<Self> {
        let directory = tempfile::tempdir()?;
        let source = directory.path().join("source");
        std::fs::create_dir(&source)?;
        let store = FileStore::new(directory.path().join("data/collections-1.2/import-origin"));
        let scope = CurrentScope {
            root: source.to_string_lossy().into_owned(),
            collection: "import-origin".into(),
            incarnation: Incarnation::from_bytes([1; 16]),
        };
        let definition_path = if private_definition {
            "private/secret.rs"
        } else {
            "public/secret.rs"
        };
        let symbol = format!("lsp:fixture:{definition_path}:10:20");
        let owner = "lsp:fixture:public/use.rs:1:2";
        let definition = fact(
            definition_path,
            "definition",
            &symbol,
            EvidenceBasis::Imported,
        );
        let reference = fact("public/use.rs", "reference", &symbol, basis);
        let owner_definition = fact(
            "public/use.rs",
            "definition",
            owner,
            EvidenceBasis::Imported,
        );
        let edge = RelationshipHit {
            source: owner.into(),
            target: symbol.clone(),
            kind: "reference".into(),
            resolution: "provider_asserted".into(),
            basis: EvidenceBasis::Imported,
            producer: "scoped-origin-fixture".into(),
            producer_version: "1".into(),
            citation: reference.citation.clone(),
        };
        let evidence = AnalysisEvidence {
            manifest: AnalysisManifest {
                version: 1,
                root: scope.root.clone(),
                collection: scope.collection.clone(),
                extractor_version: "fixture".into(),
                source_hashes: BTreeMap::from([
                    (
                        definition_path.into(),
                        definition.citation.content_hash.clone(),
                    ),
                    (
                        "public/use.rs".into(),
                        reference.citation.content_hash.clone(),
                    ),
                ]),
                build_inputs: BTreeMap::new(),
                producer: "scoped-origin-fixture".into(),
                producer_version: "1".into(),
                index_sha256: None,
            },
            facts: {
                let mut facts = vec![definition];
                if include_reference {
                    facts.push(reference);
                }
                facts.push(owner_definition);
                facts
            },
            relationships: vec![edge],
        };
        plain_tests::initialize(&store, &scope)?;
        {
            let lock = store.lock()?;
            store.plain_writer(&lock)?.publish(PlainPublication {
                changes: vec![],
                resources: vec![PlainResource {
                    key: "analysis".into(),
                    body: Some(evidence.canonical_bytes()?),
                }],
                configuration: None,
                recount: false,
            })?;
        }
        let read = store.current_read(&scope)?;
        read.attach_read_scope(Arc::new(CompiledReadScope {
            exclude: Vec::new(),
            source_exclude: Vec::new(),
            withheld: Vec::new(),
            source_withheld: Vec::new(),
            fingerprint: Sha256Digest::from_bytes([7; 32]),
            atoms: vec![CompiledPathAtom {
                stops: Vec::new(),
                kind: PathScope::Subtree,
                path: "public".into(),
            }],
            source_atoms: vec![CompiledSourceAtom {
                stops: Vec::new(),
                original_root: scope.root,
                kind: PathScope::Subtree,
                path: "public".into(),
            }],
            external_aliases: vec![],
        }))?;
        Ok(Self {
            _directory: directory,
            store,
            read,
            evidence,
            symbol,
        })
    }
}

#[test]
fn private_imported_definition_cannot_be_authorized_by_its_public_reference() -> Result<()> {
    let fixture = Fixture::new(true)?;
    assert!(fixture.read.restricts_paths());
    assert!(
        !fixture
            .read
            .accepts_endpoint(&fixture.store, &fixture.symbol)?
    );
    let error = fixture.read.analysis(&fixture.store).unwrap_err();
    assert!(error.is::<ScopeReadRefused>());
    assert!(!error.to_string().contains("private/secret.rs"));
    Ok(())
}

#[test]
fn imported_resource_cannot_claim_native_basis_to_disclose_private_origin() -> Result<()> {
    for basis in [EvidenceBasis::Syntax, EvidenceBasis::StructuralRule] {
        let fixture = Fixture::with_basis(true, basis)?;
        assert!(
            !fixture
                .read
                .accepts_endpoint(&fixture.store, &fixture.symbol)?
        );
        let error = fixture.read.analysis(&fixture.store).unwrap_err();
        assert!(error.is::<ScopeReadRefused>());
        assert!(!error.to_string().contains("private/secret.rs"));
    }
    Ok(())
}

#[test]
fn imported_owner_and_target_require_allowed_definition_origins() -> Result<()> {
    let fixture = Fixture::new(true)?;
    let original = fixture
        .evidence
        .facts
        .iter()
        .find(|hit| hit.kind == "definition" && hit.citation.path == "public/use.rs")
        .context("public owner definition missing")?;
    for owner in [true, false] {
        let mut hit = original.clone();
        hit.kind = "reference".into();
        let code = hit.code.as_mut().context("fixture code missing")?;
        if owner {
            code.owner_id = Some(fixture.symbol.clone());
        } else {
            code.target = Some(fixture.symbol.clone());
        }
        let error = fixture
            .read
            .require_imported_fact(&fixture.store, &hit)
            .unwrap_err();
        assert!(error.is::<ScopeReadRefused>());
        assert!(!error.to_string().contains("private/secret.rs"));
    }
    Ok(())
}

#[test]
fn scoped_imported_relationship_cannot_authorize_its_private_target() -> Result<()> {
    let fixture = Fixture::with_reference(true, EvidenceBasis::Imported, false)?;
    let analysis = fixture
        .read
        .analysis(&fixture.store)?
        .context("fixture analysis missing")?;
    assert_eq!(fixture.evidence.relationships.len(), 1);
    assert!(analysis.relationships.is_empty());
    assert_eq!(analysis.facts.len(), 1);
    assert_eq!(analysis.facts[0].citation.path, "public/use.rs");
    assert_eq!(
        analysis
            .manifest
            .source_hashes
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        vec!["public/use.rs"]
    );
    Ok(())
}

#[test]
fn allowed_imported_definition_preserves_exact_fact_and_edge_payloads() -> Result<()> {
    let fixture = Fixture::new(false)?;
    assert!(
        fixture
            .read
            .accepts_endpoint(&fixture.store, &fixture.symbol)?
    );
    let analysis = fixture
        .read
        .analysis(&fixture.store)?
        .context("fixture analysis missing")?;
    assert_eq!(
        serde_json::to_value(&analysis.facts)?,
        serde_json::to_value(&fixture.evidence.facts)?
    );
    assert_eq!(
        serde_json::to_value(&analysis.relationships)?,
        serde_json::to_value(&fixture.evidence.relationships)?
    );
    assert_eq!(
        analysis.canonical_bytes()?,
        fixture.evidence.canonical_bytes()?
    );
    assert!(fixture.read.imported_projection(&fixture.store)?.is_none());
    Ok(())
}
