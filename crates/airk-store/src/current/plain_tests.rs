// SPDX-License-Identifier: Apache-2.0
//! End-to-end tests of `CurrentRead` over a plain index built by the mapping
//! contract (index CONTRACT.md, "Mapping of the current index"). The fixture
//! writes rows with `IndexWriter` the way the contract says the writer will;
//! expectations come from the fixture's own inputs, not from the reader.
use super::{
    CurrentRead, CurrentScope, journal::CapturedInput, lexical, map::MapDomain, postings::Lookup,
};
use crate::FileStore;
use crate::index::{
    Batch, ChunkEntry, EncodedPayload, FileChange, FileEntry, Handle, HandleKind,
    IncompatibleIndex, IndexWriter, ResourceChange, Selector, SelectorKind,
};
use airk_core::{
    Artifact, ArtifactRef, Citation, DocumentLocation, FactQuery, RelationshipQuery, SearchQuery,
    changes::{FileStamps, FileState},
    discovery::{DiscoveryOptions, FactDiscoveryOptions},
    extraction::{
        ExtractionPayload, ExtractionProfile, LocalChunk, LocalCodeEvidence, LocalFact, LocalSpan,
        LocalSyntaxId, LocalSyntaxIdentity,
    },
    identity::{ArtifactId, Incarnation, Sha256Digest, framed_digest},
    index_catalog::PathScope,
    index_freshness::ReconciledScan,
    publication::InventoryFile,
    scoped_reads::{CompiledPathAtom, CompiledReadScope},
};
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const COLLECTION: &str = "plain";
const ROOT: &str = "fixture-root";

/// One fixture source file and how it was extracted.
struct Source {
    path: &'static str,
    /// The original bytes (equal to `text` for `utf8`).
    source: Vec<u8>,
    /// The extracted text; one chunk per line.
    text: &'static str,
    language: &'static str,
    method: &'static str,
    facts: Vec<LocalFact>,
}

fn utf8(path: &'static str, text: &'static str, facts: Vec<LocalFact>) -> Source {
    Source {
        path,
        source: text.as_bytes().to_vec(),
        text,
        language: "rust",
        method: "utf8",
        facts,
    }
}

fn document() -> Source {
    Source {
        path: "docs/guide.docx",
        source: b"Office original bytes".to_vec(),
        text: "Guide heading\nalpha notes here",
        language: "docx",
        method: "docx-paragraphs-and-tables",
        facts: vec![fact(10, "Guide", "heading", 0..5, 1, None)],
    }
}

fn fact(
    id: u32,
    name: &str,
    kind: &str,
    span: std::ops::Range<usize>,
    line: usize,
    code: Option<LocalCodeEvidence>,
) -> LocalFact {
    LocalFact {
        id,
        owner: None,
        kind: kind.into(),
        name: name.into(),
        span: LocalSpan {
            start: span.start,
            end: span.end,
        },
        syntax_kind: kind.into(),
        start_line: line,
        end_line: line,
        location: DocumentLocation::Lines {
            start: line,
            end: line,
        },
        document: None,
        code,
        region: None,
        attributes: Default::default(),
    }
}

fn code(syntax: u32, qualified: &str, target: Option<&str>) -> LocalCodeEvidence {
    LocalCodeEvidence {
        fingerprints: None,
        syntax_id: LocalSyntaxId(syntax),
        owner_id: None,
        qualified_name: qualified.into(),
        scope: vec![],
        signature: None,
        span: None,
        signature_span: None,
        parameters: None,
        return_type: None,
        modifiers: vec![],
        documentation: None,
        target: target.map(Into::into),
        basis: airk_core::EvidenceBasis::Syntax,
        producer: "test-native".into(),
        producer_version: "1".into(),
        coverage: "written syntax".into(),
        details_truncated: false,
    }
}

/// The default fixture: a definition, a caller, a long and a short text file
/// and one document whose source is not kept.
fn sources() -> Vec<Source> {
    vec![
        utf8(
            "a/long.rs",
            "alpha one two three four five six seven eight nine ten eleven twelve\nbeta only\n",
            vec![],
        ),
        document(),
        utf8(
            "src/def.rs",
            "struct Widget;\nalpha gamma\n",
            vec![fact(
                1,
                "Widget",
                "definition",
                7..13,
                1,
                Some(code(1, "crate::Widget", None)),
            )],
        ),
        utf8(
            "src/use.rs",
            "fn main() { Widget }\nalpha delta\n",
            vec![fact(
                2,
                "Widget",
                "call",
                12..18,
                1,
                Some(code(2, "Widget", Some("Widget"))),
            )],
        ),
        utf8("z/short.rs", "alpha\n", vec![]),
    ]
}

fn profile(language: &str) -> ExtractionProfile {
    ExtractionProfile {
        contract_version: 1,
        adapter_id: "text".into(),
        adapter_version: "plain-test/1".into(),
        language: language.into(),
        dialect: None,
        grammar_identity: None,
        mapping_version: 1,
        chunk_version: 3,
        options: BTreeMap::new(),
        configuration_inputs: BTreeMap::new(),
    }
}

fn payload(source: &Source) -> ExtractionPayload {
    let mut chunks = Vec::new();
    let mut start = 0;
    for (index, line) in source.text.split_inclusive('\n').enumerate() {
        chunks.push(LocalChunk {
            span: LocalSpan {
                start,
                end: start + line.len(),
            },
            start_line: index + 1,
            end_line: index + 1,
            location: if source.language == "docx" {
                DocumentLocation::Block { number: index + 1 }
            } else {
                DocumentLocation::Lines {
                    start: index + 1,
                    end: index + 1,
                }
            },
            region: None,
        });
        start += line.len();
    }
    ExtractionPayload {
        semantic_projection: Default::default(),
        continuity_coverage: Default::default(),
        contract_version: 1,
        extraction_method: source.method.into(),
        parse_status: "plain".into(),
        provenance: vec![],
        text: source.text.into(),
        syntax_identities: source
            .facts
            .iter()
            .filter_map(|fact| {
                fact.code.as_ref().map(|code| LocalSyntaxIdentity {
                    id: code.syntax_id,
                    span: fact.span.clone(),
                    syntax_kind: fact.syntax_kind.clone(),
                    region: None,
                })
            })
            .collect(),
        facts: source.facts.clone(),
        chunks,
        regions: vec![],
        relationships: vec![],
        continuity: vec![],
        diagnostics: vec![],
        partial: false,
    }
}

fn artifact_id(path: &str) -> ArtifactId {
    let mut id = [0; 16];
    id.copy_from_slice(&Sha256::digest(path.as_bytes())[..16]);
    ArtifactId::from_bytes(id)
}

/// Everything the fixture wrote for one file, for expectations.
struct Written {
    full: Artifact,
    compact: Artifact,
    file: InventoryFile,
}

/// The selectors the contract names: fact name, fact kind, edge source and
/// edge target, with the terminal-call rule (postings version 1).
fn selectors(artifact: &Artifact) -> Vec<Selector> {
    let mut set = BTreeSet::new();
    let mut add = |kind, value: &str| {
        set.insert(Selector {
            kind,
            value: value.into(),
        });
    };
    for fact in &artifact.facts {
        add(SelectorKind::FactName, &fact.name);
        add(SelectorKind::FactKind, &fact.kind);
        if let Some(code) = &fact.code {
            if let Some(name) = airk_core::code::terminal_call_name(code, &fact.kind) {
                add(SelectorKind::FactName, name);
            }
            add(SelectorKind::FactName, &code.qualified_name);
            add(SelectorKind::FactName, &code.symbol_id);
            if let Some(owner) = &code.owner_id {
                add(SelectorKind::EdgeSource, owner);
                add(SelectorKind::EdgeTarget, &code.symbol_id);
            }
            if let Some(target) = &code.target {
                let source = code
                    .owner_id
                    .clone()
                    .unwrap_or_else(|| format!("file:{}", artifact.path));
                add(SelectorKind::EdgeSource, &source);
                add(SelectorKind::EdgeTarget, target);
            }
        }
    }
    set.into_iter().collect()
}

fn entry(source: &Source, sequence: u64) -> Result<(FileEntry, Written)> {
    let payload = payload(source);
    let profile = profile(source.language);
    let content_hash = Sha256Digest::from_bytes(Sha256::digest(&source.source).into());
    let full = airk_core::binding::bind_payload(
        &payload,
        &profile,
        airk_core::binding::ArtifactBinding {
            path: source.path,
            source_hash: content_hash,
            source_bytes: source.source.len(),
        },
    )?;
    let payload_bytes = serde_json::to_vec(&payload)?;
    let encoded = EncodedPayload::encode(&payload_bytes)?;
    let mut compact = full.clone();
    compact.retained = Some(ArtifactRef {
        legacy_origin: None,
        source_encoding: None,
        payload_encoding: None,
        object: encoded.digest.to_string(),
        object_bytes: payload_bytes.len(),
        // Today's `CapturedInput::bytes` requires it; the plain reader ignores it.
        raw_source: true,
        chunks: full.chunks.len(),
        extracted_bytes: full.extracted_bytes(),
        facts: full.facts.len(),
        profile: Some(profile.clone()),
        older_extractor: false,
    });
    compact.chunks.clear();
    compact.facts.clear();
    let file = InventoryFile {
        continuity: Vec::new(),
        continuity_coverage: Default::default(),
        state: FileState {
            artifact_id: artifact_id(source.path),
            stamps: FileStamps {
                first_generation: 1,
                path_generation: sequence,
                content_generation: sequence,
                evidence_generation: sequence,
            },
            source_hash: content_hash,
            profile_id: profile.identity()?,
            payload_digest: encoded.digest,
            evidence_digest: Sha256Digest::from_bytes([7; 32]),
            root: ROOT.into(),
            path: source.path.into(),
        },
        source_bytes: source.source.len(),
        payload_bytes: payload_bytes.len(),
        extracted_bytes: full.extracted_bytes(),
        chunks: full.chunks.len(),
        indexed_lines: full.chunks.len(),
        facts: full.facts.len(),
        raw_source: source.method == "utf8",
        language: source.language.into(),
        extraction_method: source.method.into(),
        parse_status: "plain".into(),
    };
    let chunks = full
        .chunks
        .iter()
        .enumerate()
        .map(|(ordinal, chunk)| -> Result<ChunkEntry> {
            Ok(ChunkEntry {
                stable_id: lexical::stable_id(source.path, ordinal as u64)?,
                citation: serde_json::to_vec(&Citation {
                    path: source.path.into(),
                    content_hash: full.content_hash.clone(),
                    start_line: chunk.start_line,
                    end_line: chunk.end_line,
                    location: chunk.location.clone(),
                })?,
                terms: lexical::chunk_terms(source.path, &chunk.text),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let entry = FileEntry {
        path: source.path.into(),
        source_hash: content_hash,
        language: full.language.clone(),
        record: CapturedInput::new(compact.clone()).bytes()?,
        metadata: serde_json::to_vec(&file)?,
        stat: None,
        payload: encoded,
        chunks,
        selectors: selectors(&full),
        handles: vec![Handle {
            kind: HandleKind::Artifact,
            value: file.state.artifact_id.as_bytes().to_vec(),
        }],
    };
    Ok((
        entry,
        Written {
            full,
            compact,
            file,
        },
    ))
}

fn state(roots: BTreeMap<String, String>) -> super::collection::CollectionState {
    super::collection::CollectionState {
        version: 2,
        configuration: super::collection::CollectionConfiguration {
            retained_profile: None,
            source_policy_digest: None,
            generated_files_digest: None,
            roots,
            extractor_version: "plain-test/1".into(),
            extraction_policy_digest: Sha256Digest::from_bytes([4; 32]),
            index_detail: airk_core::extraction::IndexDetail::Balanced,
            vector_selection: Default::default(),
            model: None,
        },
        counts: Default::default(),
    }
}

/// Create a collection through the same writer that prepares a new plain index.
pub(crate) fn initialize(store: &FileStore, scope: &CurrentScope) -> Result<super::CurrentToken> {
    let lock = store.lock()?;
    let mut configuration = state(BTreeMap::new()).configuration;
    configuration.index_detail = airk_core::extraction::IndexDetail::Detailed;
    store.plain_create(&lock, scope, &configuration)?;
    Ok(store.plain_read()?.token())
}

fn fixture_collection_state(roots: &BTreeMap<String, String>) -> Result<Vec<u8>> {
    Ok(format!(
        r#"{{"version":"airk.index.collection/3","configuration":{{"roots":{},"extractor_version":"plain-test/1","extraction_policy_digest":"{}","index_detail":"balanced"}},"counts":{{"files":0,"chunks":0,"facts":0,"source_bytes":0,"extracted_bytes":0}}}}"#,
        serde_json::to_string(roots)?,
        "04".repeat(32),
    ).into_bytes())
}

struct Fixture {
    _directory: tempfile::TempDir,
    store: FileStore,
    scope: CurrentScope,
    writer: IndexWriter,
    written: BTreeMap<String, Written>,
}

impl Fixture {
    fn new() -> Result<Self> {
        Self::with(sources(), BTreeMap::new())
    }
    fn with(sources: Vec<Source>, roots: BTreeMap<String, String>) -> Result<Self> {
        let directory = tempfile::tempdir()?;
        let store = FileStore::new(directory.path().join("collections-1.2").join(COLLECTION));
        drop(store.lock()?);
        let scope = CurrentScope {
            root: ROOT.into(),
            collection: COLLECTION.into(),
            incarnation: Incarnation::from_bytes([1; 16]),
        };
        let mut writer = IndexWriter::create(store.directory())?;
        let mut sources = sources;
        sources.sort_by_key(|source| source.path);
        let mut batch = Batch::default();
        let mut written = BTreeMap::new();
        for source in &sources {
            let (entry, files) = entry(source, 1)?;
            batch.files.push(FileChange::Upsert(Box::new(entry)));
            written.insert(source.path.to_owned(), files);
        }
        batch.resources.push(ResourceChange {
            key: "scan-work".into(),
            body: Some(br#"{"policy":"fixture"}"#.to_vec()),
        });
        let commit = writer.apply(batch)?;
        assert_eq!(commit.sequence, 1);
        // The engine leaves caller meta keys to the caller (contract "meta keys").
        let connection = rusqlite::Connection::open(store.directory().join("index.sqlite3"))?;
        for (key, value) in [
            ("scope", serde_json::to_vec(&scope)?),
            ("collection_state", fixture_collection_state(&roots)?),
            (
                "lexical_commit",
                super::plain::lexical_commit(&scope, 1).as_bytes().to_vec(),
            ),
        ] {
            connection.execute(
                "INSERT INTO meta(key,value) VALUES(?1,?2)",
                rusqlite::params![key, value],
            )?;
        }
        Ok(Self {
            _directory: directory,
            store,
            scope,
            writer,
            written,
        })
    }
    fn read(&self) -> Result<Arc<CurrentRead>> {
        self.store.current_read(&self.scope)
    }
    fn compact(&self, path: &str) -> &Artifact {
        &self.written[path].compact
    }
}

fn query(text: &str, limit: usize) -> SearchQuery {
    SearchQuery {
        text: text.into(),
        path_prefix: None,
        limit,
        max_bytes: 4096,
    }
}

#[test]
fn current_missing_fts_restore_publishes_once_and_preserves_pinned_readers() -> Result<()> {
    use super::plain_writer::{CapturedPayload, PlainChange, PlainPublication, PlainUpsert};
    use crate::index::{FtsRestore, FtsWitness};

    const TARGET: &str = "src/a.rs";
    const CONTROL: &str = "src/b.rs";
    let directory = tempfile::tempdir()?;
    let store = FileStore::new(directory.path().join("collections-1.2").join(COLLECTION));
    let scope = CurrentScope {
        root: ROOT.into(),
        collection: COLLECTION.into(),
        incarnation: Incarnation::from_bytes([3; 16]),
    };
    let lock = store.lock()?;
    let mut configuration = state(BTreeMap::new()).configuration;
    // This fixture's retained profile has no legacy detail option.
    configuration.index_detail = airk_core::extraction::IndexDetail::Detailed;
    store.plain_create(&lock, &scope, &configuration)?;
    let mut writer = store.plain_writer(&lock)?;
    let sources = [
        utf8(TARGET, "firstline\nrepairneedle\n", vec![]),
        utf8(CONTROL, "controlneedle\n", vec![]),
    ];
    let mut changes = Vec::new();
    let mut expected = Vec::new();
    for source in &sources {
        let (_, written) = entry(source, 2)?;
        let (compact, captured) =
            CapturedPayload::capture(&written.full, &payload(source), &profile(source.language))?;
        let file = written.file.clone();
        expected.push(written);
        changes.push(PlainChange::Upsert(Box::new(PlainUpsert {
            input: CapturedInput::new(compact),
            file,
            captured,
        })));
    }
    let normal = writer.publish(PlainPublication {
        changes,
        resources: vec![],
        configuration: None,
        recount: false,
    })?;
    assert_eq!((normal.files_changed, normal.chunks_added), (2, 3));
    let stale = store.capture_current_fts_permit(&lock)?;
    writer.publish(PlainPublication {
        changes: vec![],
        resources: vec![super::plain_writer::PlainResource {
            key: "scan-work".into(),
            body: Some(b"present".to_vec()),
        }],
        configuration: None,
        recount: false,
    })?;
    let healthy = store.current_read(&scope)?;
    let previous = healthy.token()?;
    let target_query = query("repairneedle", 5);
    let positive_query = query("controlneedle", 5);
    let no_match_query = query("unmatchedneedle", 5);
    let target = healthy.lexical_search(&target_query)?;
    assert_eq!(hit_paths(&target), [(TARGET.to_owned(), 1)]);
    let positive = healthy.lexical_search(&positive_query)?;
    assert_eq!(hit_paths(&positive), [(CONTROL.to_owned(), 0)]);
    assert!(healthy.lexical_search(&no_match_query)?.values.is_empty());
    let expected_citation = Citation {
        path: TARGET.into(),
        content_hash: expected[0].file.state.source_hash.to_string(),
        start_line: 2,
        end_line: 2,
        location: DocumentLocation::Lines { start: 2, end: 2 },
    };
    let target_citation = serde_json::to_vec(&expected_citation)?;
    let positive_citation = serde_json::to_vec(&positive.values[0].citation)?;
    assert_eq!(
        serde_json::to_vec(&target.values[0].citation)?,
        target_citation
    );
    assert_ne!(
        expected[0].file.state.source_hash,
        expected[0].file.state.payload_digest
    );

    let injection =
        rusqlite::Connection::open(store.directory().join(crate::index::DATABASE_FILE))?;
    assert_eq!(
        injection.execute(
            "DELETE FROM fts WHERE rowid=(SELECT id FROM chunks WHERE stable_id=?1)",
            [target.values[0].stable_id.as_bytes().as_slice()],
        )?,
        1
    );
    drop(injection);
    let damaged = store.current_read(&scope)?;
    let pinned = store.plain_read()?;
    assert_eq!(damaged.token()?, previous);
    assert!(damaged.lexical_search(&target_query)?.values.is_empty());
    let permit = store.capture_current_fts_permit(&lock)?;
    let proposal = FtsRestore {
        sequence: previous.sequence,
        source_hash: expected[0].file.state.source_hash,
        payload_digest: expected[0].file.state.payload_digest,
        canonical_terms: "xa xrepairneedle xrs xsrc",
        missing: FtsWitness {
            path: TARGET,
            terms: &["xrepairneedle"],
            expected: Some((1, target.values[0].stable_id, &target_citation)),
        },
        positive: FtsWitness {
            path: CONTROL,
            terms: &["xcontrolneedle"],
            expected: Some((0, positive.values[0].stable_id, &positive_citation)),
        },
        no_match: FtsWitness {
            path: TARGET,
            terms: &["xunmatchedneedle"],
            expected: None,
        },
    };
    let stale_proposal = FtsRestore {
        sequence: normal.token.sequence,
        ..proposal.clone()
    };
    let wrong_source = FtsRestore {
        source_hash: Sha256Digest::from_bytes([13; 32]),
        ..proposal.clone()
    };
    let wrong_payload = FtsRestore {
        payload_digest: Sha256Digest::from_bytes([14; 32]),
        ..proposal.clone()
    };
    let wrong_positive = FtsRestore {
        positive: FtsWitness {
            expected: Some((0, positive.values[0].stable_id, b"wrong citation")),
            ..proposal.positive
        },
        ..proposal.clone()
    };
    let wrong_negative = FtsRestore {
        no_match: FtsWitness {
            terms: &["xrepairneedle"],
            ..proposal.no_match
        },
        ..proposal.clone()
    };
    for (permit, proposal, message) in [
        (&stale, &stale_proposal, "publication is stale"),
        (&permit, &wrong_source, "binding differs"),
        (&permit, &wrong_payload, "binding differs"),
        (&permit, &wrong_positive, "witness evidence differs"),
        (&permit, &wrong_negative, "witness match differs"),
    ] {
        let error = writer
            .restore_missing_fts_row(&store, &lock, permit, proposal, || Ok(()))
            .unwrap_err();
        assert!(error.to_string().contains(message), "{error:#}");
    }
    // Saving a native roots setting is independently visible to the writer
    // permit even when the applied publication and its token stay unchanged.
    let settings = crate::service::collection::settings_digest_with_writer(&store, ROOT, &lock)?;
    let settings_path = store.directory().join("roots.json");
    assert!(!settings_path.try_exists()?);
    crate::roots::RootConfig::load(store.directory(), ROOT)?.save(store.directory())?;
    let error = writer
        .restore_missing_fts_row(&store, &lock, &permit, &proposal, || Ok(()))
        .unwrap_err();
    assert!(
        error.to_string().contains("saved settings changed"),
        "{error:#}"
    );
    let refused = store.current_read(&scope)?;
    assert_eq!(refused.token()?, previous);
    assert_eq!(refused.head().lexical_commit, damaged.head().lexical_commit);
    assert!(refused.lexical_search(&target_query)?.values.is_empty());

    std::fs::remove_file(settings_path)?;
    assert_eq!(
        crate::service::collection::settings_digest_with_writer(&store, ROOT, &lock)?,
        settings
    );
    let mut changed_configuration = configuration;
    changed_configuration.extractor_version.push_str("/next");
    let drift = writer.publish(PlainPublication {
        changes: vec![],
        resources: vec![],
        configuration: Some(&changed_configuration),
        recount: false,
    })?;
    let drifted = store.current_read(&scope)?;
    assert_eq!(drifted.token()?, drift.token);
    assert_eq!(drifted.head().lexical_commit, target.manifest_digest);
    assert_eq!(
        drifted
            .collection_state()?
            .expect("applied configuration")
            .configuration
            .extractor_version,
        changed_configuration.extractor_version
    );
    assert!(drifted.lexical_search(&target_query)?.values.is_empty());
    let error = writer
        .restore_missing_fts_row(&store, &lock, &permit, &proposal, || Ok(()))
        .unwrap_err();
    assert!(
        error.to_string().contains("publication is stale"),
        "{error:#}"
    );

    let proposal = FtsRestore {
        sequence: drift.token.sequence,
        ..proposal
    };
    let permit = store.capture_current_fts_permit(&lock)?;
    let committed = writer.restore_missing_fts_row(&store, &lock, &permit, &proposal, || Ok(()))?;
    let reused = writer
        .restore_missing_fts_row(&store, &lock, &permit, &proposal, || Ok(()))
        .unwrap_err();
    assert!(
        reused.to_string().contains("publication is stale"),
        "{reused:#}"
    );
    let repaired = store.current_read(&scope)?;
    assert_eq!(committed, repaired.token()?);
    assert_eq!(committed.sequence, drift.token.sequence + 1);
    let replay = repaired.lexical_search(&target_query)?;
    assert_eq!(hit_paths(&replay), [(TARGET.to_owned(), 1)]);
    assert!(!replay.incomplete);
    assert_eq!(replay.values[0].stable_id, target.values[0].stable_id);
    assert_eq!(
        serde_json::to_vec(&replay.values[0].citation)?,
        target_citation
    );
    assert_eq!(
        replay.manifest_digest,
        framed_digest(
            b"airk-index/lexical/1",
            &[
                scope.incarnation.as_bytes(),
                &committed.sequence.to_be_bytes()
            ]
        )
    );
    assert_eq!(replay.manifest_digest, repaired.head().lexical_commit);
    let compact = repaired.artifact(TARGET)?.expect("compact record");
    let retained =
        repaired.load_retained_bounded(&compact, crate::index::FTS_RESTORE_MAX_BYTES as u64)?;
    assert_eq!(retained.chunks[1].text, "repairneedle\n");
    assert_eq!(damaged.token()?, previous);
    assert_eq!(damaged.head().lexical_commit, target.manifest_digest);
    assert!(damaged.lexical_search(&target_query)?.values.is_empty());
    assert_eq!(
        hit_paths(&healthy.lexical_search(&target_query)?),
        [(TARGET.to_owned(), 1)]
    );
    assert_eq!(
        hit_paths(&repaired.lexical_search(&positive_query)?),
        [(CONTROL.to_owned(), 0)]
    );
    assert!(repaired.lexical_search(&no_match_query)?.values.is_empty());
    let after = store.plain_read()?;
    assert_eq!(after.sequence(), committed.sequence);
    assert_eq!(after.reader().file(TARGET)?, pinned.reader().file(TARGET)?);
    assert_eq!(
        after.reader().file(CONTROL)?,
        pinned.reader().file(CONTROL)?
    );
    assert_eq!(after.resource("scan-work")?, Some(b"present".to_vec()));
    Ok(())
}

fn hit_paths(candidates: &lexical::CurrentLexicalCandidates) -> Vec<(String, u64)> {
    candidates
        .values
        .iter()
        .map(|value| (value.citation.path.clone(), value.local))
        .collect()
}

fn exact_scope(path: &str) -> Arc<CompiledReadScope> {
    Arc::new(CompiledReadScope {
        exclude: Vec::new(),
        source_exclude: Vec::new(),
        withheld: Vec::new(),
        source_withheld: Vec::new(),
        fingerprint: Sha256Digest::from_bytes([8; 32]),
        atoms: vec![CompiledPathAtom {
            stops: Vec::new(),
            kind: PathScope::Exact,
            path: path.into(),
        }],
        source_atoms: vec![],
        external_aliases: vec![],
    })
}

#[test]
fn head_token_counts_and_collection_state_come_from_the_index() -> Result<()> {
    let fixture = Fixture::new()?;
    let read = fixture.read()?;
    let head = read.head();
    assert_eq!(head.scope, fixture.scope);
    assert_eq!(head.sequence, 1);
    assert_eq!(head.lexical_sequence, 1);
    assert_eq!(
        head.lexical_commit,
        framed_digest(b"airk-index/lexical/1", &[&[1; 16], &1u64.to_be_bytes()])
    );
    assert_eq!(
        head.artifact_root,
        framed_digest(b"airk-index/root/1", &[&[1; 16], &1u64.to_be_bytes()])
    );
    assert_eq!(head.graph_head.allocated_count, 0);
    assert_eq!(head.graph_head.live_nodes, 0);
    assert_eq!(
        head.graph_head.scope.specification,
        framed_digest(b"current-lexical-only/1", &[])
    );
    let token = read.token()?;
    assert_eq!(token.sequence, 1);
    assert_eq!(
        token.digest,
        framed_digest(
            b"current-index-head/3",
            &[&[1; 16], &1u64.to_be_bytes(), b"airk-index/2"]
        )
    );
    read.require_token(&token)?;
    assert_eq!(read.indexed_file_count()?, 5);
    assert_eq!(
        read.collection_state()?.unwrap().bytes()?,
        state(BTreeMap::new()).bytes()?
    );
    assert!(!read.private_query_eligible()?);
    assert!(read.query_projection_version()?.is_none());
    assert!(!read.has_prepared_update()?);
    assert!(read.terminal_call_postings_complete()?);
    Ok(())
}

#[test]
fn ranked_lexical_search_applies_prefix_paths_and_scope_before_the_limit() -> Result<()> {
    let fixture = Fixture::new()?;
    let read = fixture.read()?;
    let all = read.lexical_search(&query("alpha", 10))?;
    assert!(!all.incomplete);
    assert_eq!(all.manifest_digest, read.head().lexical_commit);
    let mut found = hit_paths(&all);
    found.sort();
    assert_eq!(
        found,
        vec![
            ("a/long.rs".into(), 0),
            ("docs/guide.docx".into(), 1),
            ("src/def.rs".into(), 1),
            ("src/use.rs".into(), 1),
            ("z/short.rs".into(), 0),
        ]
    );
    // BM25: the one-word chunk ranks above the long one; path order is reverse.
    let position = |path: &str| {
        all.values
            .iter()
            .position(|value| value.citation.path == path)
            .unwrap()
    };
    assert!(position("z/short.rs") < position("a/long.rs"));
    // Every term is required.
    assert_eq!(
        hit_paths(&read.lexical_search(&query("alpha gamma", 10))?),
        vec![("src/def.rs".into(), 1)]
    );
    let mut prefixed = query("alpha", 10);
    prefixed.path_prefix = Some("src/".into());
    assert_eq!(read.lexical_search(&prefixed)?.values.len(), 2);
    let selected = BTreeSet::from(["src/use.rs".to_owned(), "z/short.rs".to_owned()]);
    let mut paths = hit_paths(&read.lexical_search_paths(&query("alpha", 10), Some(&selected))?);
    paths.sort();
    assert_eq!(
        paths,
        vec![("src/use.rs".into(), 1), ("z/short.rs".into(), 0)]
    );
    let limited = read.lexical_search(&query("alpha", 2))?;
    assert_eq!(limited.values.len(), 2);
    assert!(limited.incomplete);
    // The path term is indexed with the chunk.
    assert_eq!(read.lexical_search(&query("short", 10))?.values.len(), 1);
    // A read scope filters before the limit: the only allowed path is found
    // even though other chunks rank above it.
    let scoped = fixture.read()?;
    scoped.attach_read_scope(exact_scope("a/long.rs"))?;
    let result = scoped.lexical_search(&query("alpha", 1))?;
    assert_eq!(hit_paths(&result), vec![("a/long.rs".into(), 0)]);
    assert!(!result.incomplete);
    assert!(scoped.artifact("src/def.rs").is_err());
    Ok(())
}

/// The selected corpus with `outside` and `filtered` files left out.
fn selected(
    read: &CurrentRead,
    outside: &[&str],
    filtered: &[&str],
) -> Result<lexical::SelectedCorpus> {
    use lexical::FileEligibility::{Admitted, Filtered, Outside};
    read.selected_corpus(
        &mut |path, _| {
            if outside.contains(&path) {
                Outside
            } else if filtered.contains(&path) {
                Filtered
            } else {
                Admitted
            }
        },
        || false,
    )
}

fn matched(
    read: &CurrentRead,
    corpus: &lexical::SelectedCorpus,
    text: &str,
    matches: usize,
    filtered: usize,
) -> Result<lexical::SelectedMatches> {
    let bounds = lexical::MatchBounds { matches, filtered };
    read.selected_matches(corpus, text, true, bounds, || false)
}

/// Each match as its path, passage and length, in path order.
fn units(found: &lexical::SelectedMatches) -> Vec<(&str, u64, u64)> {
    let mut units: Vec<_> = found
        .matches
        .iter()
        .map(|unit| {
            let candidate = &unit.candidate;
            (
                candidate.citation.path.as_str(),
                candidate.local,
                unit.length,
            )
        })
        .collect();
    units.sort();
    units
}

/// B3: hidden evidence changes no count, bound or statistic. The lengths are
/// the distinct terms of each passage and its path, counted by hand.
#[test]
fn selected_matches_count_only_eligible_evidence() -> Result<()> {
    let fixture = Fixture::new()?;
    let read = fixture.read()?;
    let all = selected(&read, &[], &[])?;
    // Two passages in four files and one in `z/short.rs`: 16 + 5, 4 + 6,
    // 5 + 5, 6 + 5 and 4 terms.
    assert_eq!((all.chunks, all.length), (9, 56));
    let found = matched(&read, &all, "alpha", 100, 100)?;
    assert!(found.complete && found.filtered.is_empty());
    assert_eq!(
        units(&found),
        [
            ("a/long.rs", 0, 16),
            ("docs/guide.docx", 1, 6),
            ("src/def.rs", 1, 5),
            ("src/use.rs", 1, 5),
            ("z/short.rs", 0, 4),
        ]
    );
    assert_eq!(found.term_chunks, [("alpha".to_owned(), 5)]);

    let gone = ["docs/guide.docx", "src/def.rs"];
    let left = [
        ("a/long.rs", 0, 16),
        ("src/use.rs", 1, 5),
        ("z/short.rs", 0, 4),
    ];
    // Outside the selection a match leaves no trace at all.
    let some = selected(&read, &gone, &[])?;
    assert_eq!((some.chunks, some.length), (5, 36));
    let found = matched(&read, &some, "alpha", 100, 100)?;
    assert!(found.complete && found.filtered.is_empty());
    assert_eq!(units(&found), left);
    assert_eq!(found.term_chunks, [("alpha".to_owned(), 3)]);
    // Behind a filter it is known only as a candidate for the filter notice.
    let some = selected(&read, &[], &gone)?;
    assert_eq!((some.chunks, some.length), (5, 36));
    let found = matched(&read, &some, "alpha", 100, 100)?;
    assert!(found.complete);
    assert_eq!(units(&found), left);
    assert_eq!(found.term_chunks, [("alpha".to_owned(), 3)]);
    let mut filtered: Vec<_> = found
        .filtered
        .iter()
        .map(|unit| unit.citation.path.as_str())
        .collect();
    filtered.sort_unstable();
    assert_eq!(filtered, gone);
    Ok(())
}

/// A6: each bound counts what it bounds, and neither hidden nor filtered
/// matches use up the one on matches.
#[test]
fn selected_match_bounds_hold_at_and_one_past() -> Result<()> {
    let fixture = Fixture::new()?;
    let read = fixture.read()?;
    let all = selected(&read, &[], &[])?;
    let at = matched(&read, &all, "alpha", 5, 5)?;
    assert_eq!((at.matches.len(), at.complete), (5, true));
    let past = matched(&read, &all, "alpha", 4, 5)?;
    assert_eq!((past.matches.len(), past.complete), (4, false));

    let others = ["a/long.rs", "docs/guide.docx", "src/def.rs", "src/use.rs"];
    for (outside, filtered, kept) in [(&others[..], &[][..], 0), (&[][..], &others[..], 2)] {
        let one = selected(&read, outside, filtered)?;
        let found = matched(&read, &one, "alpha", 1, 2)?;
        assert_eq!(units(&found), [("z/short.rs", 0, 4)]);
        assert!(found.complete, "four matches left out are no cut");
        assert_eq!(found.filtered.len(), kept);
    }

    // Every term is required, so a passage with one of two is no match.
    let both = matched(&read, &all, "alpha gamma", 1, 1)?;
    assert_eq!(units(&both), [("src/def.rs", 1, 5)]);
    assert!(both.complete);
    assert_eq!(
        both.term_chunks,
        [("alpha".to_owned(), 5), ("gamma".to_owned(), 1)]
    );
    Ok(())
}

/// A6: too many terms are refused before any lookup, and a read out of time
/// does no more work.
#[test]
fn a_selected_query_ends_at_its_term_bound_and_deadline() -> Result<()> {
    let fixture = Fixture::new()?;
    let read = fixture.read()?;
    let all = selected(&read, &[], &[])?;
    let words = |count: usize| -> String { (0..count).map(|n| format!("w{n} ")).collect() };
    assert!(matched(&read, &all, &words(256), 1, 1)?.complete);
    assert!(matched(&read, &all, &words(257), 1, 1).is_err());
    assert!(matched(&read, &all, "", 1, 1).is_err());

    let mut classified = 0;
    let spent = read.selected_corpus(
        &mut |_, _| {
            classified += 1;
            lexical::FileEligibility::Admitted
        },
        || true,
    );
    assert!(spent.is_err());
    assert_eq!(classified, 0);
    let bounds = lexical::MatchBounds {
        matches: 1,
        filtered: 1,
    };
    assert!(
        read.selected_matches(&all, "alpha", true, bounds, || true)
            .is_err()
    );
    Ok(())
}

#[test]
fn reference_pages_continue_in_path_and_stable_order() -> Result<()> {
    let fixture = Fixture::new()?;
    let read = fixture.read()?;
    let mut expected = vec![
        ("a/long.rs".to_owned(), 0u64),
        ("docs/guide.docx".into(), 1),
        ("src/def.rs".into(), 1),
        ("src/use.rs".into(), 1),
        ("z/short.rs".into(), 0),
    ];
    for path_order in [true, false] {
        if !path_order {
            expected.sort_by_key(|(path, local)| lexical::stable_id(path, *local).unwrap());
        }
        let mut seen = Vec::new();
        let mut after = None;
        loop {
            let page = read.lexical_reference_page(
                &query("alpha", 2),
                after.as_ref(),
                false,
                path_order,
                None,
            )?;
            seen.extend(hit_paths(&page));
            if !page.incomplete {
                break;
            }
            after = page
                .values
                .last()
                .map(lexical::LexicalReferencePosition::from);
        }
        assert_eq!(seen, expected, "path order {path_order}");
        // An inclusive continuation repeats its own position.
        let first =
            read.lexical_reference_page(&query("alpha", 1), None, false, path_order, None)?;
        let again = read.lexical_reference_page(
            &query("alpha", 1),
            Some(&lexical::LexicalReferencePosition::from(&first.values[0])),
            true,
            path_order,
            None,
        )?;
        assert_eq!(hit_paths(&first), hit_paths(&again));
    }
    Ok(())
}

#[test]
fn path_lookups_page_by_files_language_and_selectors() -> Result<()> {
    let fixture = Fixture::new()?;
    let read = fixture.read()?;
    let files = read.lookup_paths(Lookup::Files, "", None, 100)?;
    assert_eq!(
        files.paths,
        vec![
            "a/long.rs",
            "docs/guide.docx",
            "src/def.rs",
            "src/use.rs",
            "z/short.rs"
        ]
    );
    assert!(files.next_after.is_none());
    let first = read.lookup_paths(Lookup::Files, "src/", None, 1)?;
    assert_eq!(first.paths, vec!["src/def.rs"]);
    assert_eq!(first.next_after.as_deref(), Some("src/def.rs"));
    let second = read.lookup_paths(Lookup::Files, "src/", first.next_after.as_deref(), 1)?;
    assert_eq!(second.paths, vec!["src/use.rs"]);
    assert!(second.next_after.is_none());
    assert_eq!(
        read.lookup_paths(Lookup::Language("docx"), "", None, 10)?
            .paths,
        vec!["docs/guide.docx"]
    );
    assert_eq!(
        read.lookup_paths(Lookup::FactName("Widget"), "", None, 10)?
            .paths,
        vec!["src/def.rs", "src/use.rs"]
    );
    assert_eq!(
        read.lookup_paths(Lookup::FactKind("definition"), "", None, 10)?
            .paths,
        vec!["src/def.rs"]
    );
    assert_eq!(
        read.lookup_paths(Lookup::EdgeTarget("Widget"), "", None, 10)?
            .paths,
        vec!["src/use.rs"]
    );
    let filtered =
        read.lookup_paths_filtered(
            Lookup::Files,
            "",
            None,
            10,
            |path| Ok(path.ends_with(".rs")),
        )?;
    assert_eq!(filtered.paths.len(), 4);
    Ok(())
}

#[test]
fn symbols_and_outline_come_from_the_stored_payload() -> Result<()> {
    let fixture = Fixture::new()?;
    let read = fixture.read()?;
    let symbols = read.native_facts_page_with_options(
        &fixture.store,
        &FactQuery {
            path_prefix: String::new(),
            name: Some("Widget".into()),
            kind: Some("definition".into()),
            language: None,
            exact_name: true,
            limit: 10,
            max_bytes: 65_536,
            path_exact: false,
            document_only: false,
        },
        true,
        &DiscoveryOptions::default(),
        &FactDiscoveryOptions::default(),
    )?;
    assert_eq!(symbols.facts.len(), 1);
    let hit = &symbols.facts[0];
    let expected = &fixture.written["src/def.rs"].full.facts[0];
    assert_eq!(hit.citation.path, "src/def.rs");
    assert_eq!(hit.name, expected.name);
    assert_eq!(
        hit.code.as_ref().unwrap().symbol_id,
        expected.code.as_ref().unwrap().symbol_id
    );
    assert!(!symbols.truncated);
    let outline = read.native_facts_page(
        &fixture.store,
        &FactQuery {
            path_prefix: "docs/guide.docx".into(),
            name: None,
            kind: None,
            language: None,
            exact_name: false,
            limit: 10,
            max_bytes: 65_536,
            path_exact: true,
            document_only: false,
        },
        false,
        &DiscoveryOptions {
            compact: true,
            ..Default::default()
        },
    )?;
    assert_eq!(outline.outline.len(), 1);
    assert_eq!(outline.outline[0].name, "Guide");
    Ok(())
}

#[test]
fn reopened_office_citation_preserves_the_original_block_and_source_identity() -> Result<()> {
    let fixture = Fixture::new()?;
    let saved_revision = fixture.read()?.token()?;
    let Fixture {
        _directory,
        store,
        scope,
        writer,
        ..
    } = fixture;
    drop(writer);

    let read = store.current_read(&scope)?;
    read.require_token(&saved_revision)?;
    let candidates = read.lexical_search(&query("notes", 1))?;
    assert!(!candidates.incomplete);
    assert_eq!(candidates.manifest_digest, read.head().lexical_commit);
    assert_eq!(candidates.values.len(), 1);
    let citation = &candidates.values[0].citation;
    let path = "docs/guide.docx";
    let original_hash = "c563b55c567b17efec66f0e473bb0618d16a334dd37b5e8a1d411b5b915d2a32";
    assert_eq!(citation.path, path);
    assert_eq!(citation.content_hash, original_hash);
    assert_eq!((citation.start_line, citation.end_line), (2, 2));
    assert_eq!(citation.location, DocumentLocation::Block { number: 2 });

    let compact = read.artifact(path)?.expect("saved Office artifact");
    let retained = read.load_retained(&compact)?;
    assert_eq!(retained.content_hash, original_hash);
    assert_eq!(
        retained.chunks[1].location,
        DocumentLocation::Block { number: 2 }
    );
    assert_eq!(retained.chunks[1].text, "alpha notes here");
    Ok(())
}

#[test]
fn utf8_source_is_the_payload_text_and_documents_have_none() -> Result<()> {
    let fixture = Fixture::new()?;
    let read = fixture.read()?;
    let compact = read.artifact("src/def.rs")?.unwrap();
    assert_eq!(
        serde_json::to_vec(&compact)?,
        serde_json::to_vec(fixture.compact("src/def.rs"))?
    );
    let full = read.load_retained(&compact)?;
    assert_eq!(
        serde_json::to_vec(&full)?,
        serde_json::to_vec(&fixture.written["src/def.rs"].full)?
    );
    assert_eq!(
        read.read_retained_source(&compact)?,
        b"struct Widget;\nalpha gamma\n"
    );
    read.verify_retained_source(&compact)?;
    let retrieval = read.load_retrieval_artifact(&compact)?;
    assert_eq!(retrieval.payload.text, "struct Widget;\nalpha gamma\n");
    let (artifact, source) = read.load_retained_and_source(&compact)?;
    assert_eq!(serde_json::to_vec(&artifact)?, serde_json::to_vec(&full)?);
    assert_eq!(
        source.as_deref(),
        Some(b"struct Widget;\nalpha gamma\n".as_slice())
    );
    let document = read.artifact("docs/guide.docx")?.unwrap();
    assert!(!read.retained_source_available(&document));
    assert!(read.read_retained_source(&document).is_err());
    read.verify_retained_source(&document)?;
    let (office, source) = read.load_retained_and_source(&document)?;
    assert!(source.is_none());
    assert_eq!(office.chunks.len(), 2);
    assert_eq!(
        serde_json::to_vec(&office)?,
        serde_json::to_vec(&read.load_retained(&document)?)?,
    );
    let mut changed = document.clone();
    changed.content_hash = Sha256Digest::from_bytes([3; 32]).to_string();
    assert!(read.verify_retained_source(&changed).is_err());
    assert!(read.load_retained(&changed).is_err());
    assert_eq!(
        read.load_retained_and_source(&changed)
            .unwrap_err()
            .to_string(),
        read.load_retained(&changed).unwrap_err().to_string(),
    );
    assert!(read.artifact("missing.rs")?.is_none());
    Ok(())
}

#[test]
fn combined_retained_read_rejects_unbound_utf8_source() -> Result<()> {
    let mut bad_hash = utf8("src/bad_hash.rs", "good text\n", vec![]);
    bad_hash.source = b"bad bytes\n".to_vec();
    let mut bad_length = utf8("src/bad_length.rs", "good text\n", vec![]);
    bad_length.source = b"longer original bytes\n".to_vec();
    let fixture = Fixture::with(vec![bad_hash, bad_length], BTreeMap::new())?;
    let read = fixture.read()?;
    for path in ["src/bad_hash.rs", "src/bad_length.rs"] {
        let compact = read.artifact(path)?.unwrap();
        read.load_retained(&compact)?;
        let expected =
            format!("stored source of {path:?} does not match its content hash; rebuild the index");
        assert_eq!(
            read.read_retained_source(&compact).unwrap_err().to_string(),
            expected
        );
        assert_eq!(
            read.load_retained_and_source(&compact)
                .unwrap_err()
                .to_string(),
            expected,
        );
    }
    Ok(())
}

#[test]
fn file_metadata_handles_resources_and_measurements() -> Result<()> {
    let fixture = Fixture::new()?;
    let read = fixture.read()?;
    let file = read.file_metadata(&fixture.store, "src/use.rs")?.unwrap();
    assert_eq!(
        serde_json::to_vec(&file)?,
        serde_json::to_vec(&fixture.written["src/use.rs"].file)?
    );
    assert_eq!(
        read.file_metadata_bytes("src/use.rs")?,
        serde_json::to_vec(&fixture.written["src/use.rs"].file)?.len()
    );
    assert_eq!(
        read.artifact_path(&fixture.store, artifact_id("src/use.rs"))?
            .as_deref(),
        Some("src/use.rs")
    );
    assert!(
        read.artifact_path(&fixture.store, artifact_id("absent.rs"))?
            .is_none()
    );
    assert_eq!(
        read.resource(&fixture.store, "scan-work")?.as_deref(),
        Some(br#"{"policy":"fixture"}"#.as_slice())
    );
    let reference = read.resource_reference("scan-work")?.unwrap();
    assert_eq!(reference.bytes, br#"{"policy":"fixture"}"#.len());
    assert!(read.resource(&fixture.store, "analysis")?.is_none());
    assert!(read.analysis(&fixture.store)?.is_none());
    assert!(read.resource_reference("analysis-projection")?.is_none());
    assert!(read.resource_reference("not-a-key").is_err());
    assert!(
        read.map_get(MapDomain::FileMetadata, b"src/use.rs")
            .is_err()
    );
    let recent = read.recent_changes(0)?;
    assert!(recent.events.is_empty());
    assert_eq!(
        recent.view_digest,
        framed_digest(b"recent-change-view/1", &[b"absent"])
    );
    Ok(())
}

#[test]
fn relationships_follow_stored_edge_selectors() -> Result<()> {
    let fixture = Fixture::new()?;
    let read = fixture.read()?;
    let incoming = read.native_relationships(
        &fixture.store,
        &RelationshipQuery {
            symbol: "Widget".into(),
            direction: "incoming".into(),
            kind: None,
            path_prefix: String::new(),
            hops: 1,
            limit: 10,
            max_bytes: 65_536,
        },
    )?;
    assert_eq!(incoming.relationships.len(), 1);
    let edge = &incoming.relationships[0];
    assert_eq!(edge.source, "file:src/use.rs");
    assert_eq!(edge.target, "Widget");
    assert_eq!(edge.citation.path, "src/use.rs");
    Ok(())
}

#[test]
fn a_reader_keeps_its_snapshot_across_a_commit() -> Result<()> {
    let mut fixture = Fixture::new()?;
    let before = fixture.read()?;
    fixture.writer.apply(Batch {
        files: vec![FileChange::Delete("z/short.rs".into())],
        ..Default::default()
    })?;
    assert!(before.artifact("z/short.rs")?.is_some());
    assert_eq!(before.head().sequence, 1);
    let after = fixture.read()?;
    assert_eq!(after.head().sequence, 2);
    assert!(after.artifact("z/short.rs")?.is_none());
    assert_ne!(before.token()?, after.token()?);
    Ok(())
}

/// The record commits with the batch it covers, and a scan that changed nothing
/// moves only the record.
#[test]
fn a_reconciliation_record_names_exactly_one_publication() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let store = FileStore::new(directory.path().join("collections-1.2").join(COLLECTION));
    let scope = CurrentScope {
        root: ROOT.into(),
        collection: COLLECTION.into(),
        incarnation: Incarnation::from_bytes([5; 16]),
    };
    let created = initialize(&store, &scope)?;
    let lock = store.lock()?;
    let mut writer = store.plain_writer(&lock)?;
    let batch = |body: &[u8]| super::plain_writer::PlainPublication {
        changes: vec![],
        resources: vec![super::plain_writer::PlainResource {
            key: "scan-work".into(),
            body: Some(body.to_vec()),
        }],
        configuration: None,
        recount: false,
    };
    let scan = |started_unix_ms| ReconciledScan {
        sources: Sha256Digest::from_bytes([9; 32]),
        roots: None,
        watch: None,
        refresh: None,
        started_unix_ms,
        completed_unix_ms: started_unix_ms + 50,
        in_use_files: 0,
    };
    let dated = || -> Result<Option<(u64, u64)>> {
        Ok(store
            .current_read(&scope)?
            .reconciliation()?
            .map(|record| (record.publication.generation, record.completed_unix_ms)))
    };
    assert_eq!(dated()?, None);
    writer.publish(batch(b"partial"))?;
    assert_eq!(dated()?, None, "an ordinary batch claims nothing");

    let none = super::file_checks::ObservedFiles::default();
    let last = writer.publish_final(batch(b"complete"), Some(scan(1_000)), &none)?;
    assert_eq!(last.token.sequence, created.sequence + 2);
    assert_eq!(dated()?, Some((last.token.sequence, 1_050)));

    let open = store.current_read(&scope)?;
    let unchanged = writer.record_reconciliation(scan(2_000), &none)?;
    assert_eq!(
        (
            unchanged.publication.generation,
            unchanged.completed_unix_ms
        ),
        (last.token.sequence, 2_050),
        "no publication was created"
    );
    assert_eq!(dated()?, Some((last.token.sequence, 2_050)));
    assert_eq!(
        open.reconciliation()?
            .map(|record| record.completed_unix_ms),
        Some(1_050),
        "an open reader keeps its snapshot"
    );

    let next = writer.publish(batch(b"partial again"))?;
    assert_eq!(next.token.sequence, last.token.sequence + 1);
    assert_eq!(
        dated()?,
        Some((last.token.sequence, 2_050)),
        "a later publication does not inherit the check"
    );
    Ok(())
}

/// One resource batch, as the scan's working state is published.
fn scan_work(body: &[u8]) -> super::plain_writer::PlainPublication<'static> {
    super::plain_writer::PlainPublication {
        changes: vec![],
        resources: vec![super::plain_writer::PlainResource {
            key: "scan-work".into(),
            body: Some(body.to_vec()),
        }],
        configuration: None,
        recount: false,
    }
}

fn complete_scan(completed_unix_ms: u64) -> ReconciledScan {
    ReconciledScan {
        sources: Sha256Digest::from_bytes([9; 32]),
        roots: None,
        watch: None,
        refresh: None,
        started_unix_ms: 1,
        completed_unix_ms,
        in_use_files: 0,
    }
}

#[test]
fn a_staged_publication_is_invisible_until_its_one_commit() -> Result<()> {
    let fixture = Fixture::with(
        vec![
            utf8("a.md", "alpha\n", vec![]),
            utf8("b.md", "beta\n", vec![]),
        ],
        BTreeMap::new(),
    )?;
    let store = &fixture.store;
    let lock = store.lock()?;
    let first = store
        .plain_writer(&lock)?
        .publish_final(
            // The fixture wrote its files without counting them.
            super::plain_writer::PlainPublication {
                recount: true,
                ..scan_work(b"first")
            },
            Some(complete_scan(1_000)),
            &Default::default(),
        )?
        .token;
    // What a reader that opens now selects: publication, check and files.
    type Selected = (u64, Option<u64>, Option<Vec<u8>>, bool);
    let selected = || -> Result<Selected> {
        let read = store.plain_read()?;
        Ok((
            read.sequence(),
            read.reconciliation()?.map(|proof| proof.completed_unix_ms),
            read.resource("scan-work")?,
            read.input("a.md")?.is_some(),
        ))
    };
    let before = (first.sequence, Some(1_000), Some(b"first".to_vec()), true);
    assert_eq!(selected()?, before);

    let remove = || super::plain_writer::PlainPublication {
        changes: vec![super::plain_writer::PlainChange::Delete("a.md".into())],
        ..scan_work(b"second")
    };
    for (case, last) in [("after one batch", false), ("at the final batch", true)] {
        let mut stage = store.plain_stage(&lock)?;
        assert_eq!(selected()?, before);
        stage.publish(remove(), None, &Default::default())?;
        assert!(stage.read().input("a.md")?.is_none(), "{case}");
        if last {
            stage.publish(
                scan_work(b"third"),
                Some(complete_scan(2_000)),
                &Default::default(),
            )?;
        }
        assert_eq!(selected()?, before, "{case}");
        // A canceled, failed or killed refresh never reaches the commit.
        drop(stage);
        assert_eq!(selected()?, before, "{case}");
    }

    let held = store.plain_read()?;
    let mut stage = store.plain_stage(&lock)?;
    let staged = stage.publish(remove(), None, &Default::default())?.token;
    assert_eq!(
        stage
            .publish(
                scan_work(b"third"),
                Some(complete_scan(2_000)),
                &Default::default()
            )?
            .token,
        staged
    );
    assert_eq!(stage.commit()?, staged);
    // Two batches, one publication, with the check that covers it.
    assert_eq!(staged.sequence, first.sequence + 1);
    assert_eq!(
        selected()?,
        (staged.sequence, Some(2_000), Some(b"third".to_vec()), false)
    );
    let proof = store.plain_read()?.reconciliation()?.unwrap();
    assert_eq!(proof.publication.generation, staged.sequence);
    assert_eq!(proof.publication.revision, staged.digest);
    assert_eq!(held.sequence(), first.sequence);
    assert!(held.input("a.md")?.is_some());
    Ok(())
}

#[test]
fn a_stage_keeps_buffered_growth_admitted_until_rollback() -> Result<()> {
    use crate::quota::{PressureScope, Quota, QuotaPressure};

    const BATCH_BYTES: usize = 16 << 10;
    const GRANT_BYTES: u64 = 24 << 10;

    let fixture = Fixture::new()?;
    let store = &fixture.store;
    let lock = store.lock()?;
    let quota = Quota::for_store(store)?;
    let original = store
        .plain_writer(&lock)?
        .publish_final(
            scan_work(b"selected"),
            Some(complete_scan(1_000)),
            &Default::default(),
        )?
        .token;
    let before = quota.status()?.reserved_bytes;
    let mut stage = store.plain_stage(&lock)?;
    let first = quota.reserve(COLLECTION, GRANT_BYTES)?;
    stage.publish_reserved(
        scan_work(&vec![1; BATCH_BYTES]),
        None,
        &Default::default(),
        &first,
    )?;
    drop(first);
    assert_eq!(quota.status()?.reserved_bytes, before + GRANT_BYTES);

    let second = quota.reserve(COLLECTION, GRANT_BYTES)?;
    let batch = super::plain_writer::PlainPublication {
        resources: vec![super::plain_writer::PlainResource {
            key: "semantic-work".into(),
            body: Some(vec![2; BATCH_BYTES]),
        }],
        ..scan_work(b"")
    };
    let error = stage
        .publish_reserved(
            batch,
            Some(complete_scan(2_000)),
            &Default::default(),
            &second,
        )
        .expect_err("both buffered batches cannot fit in the new grant");
    let pressure = error
        .downcast_ref::<QuotaPressure>()
        .expect("typed pressure");
    assert!(matches!(pressure.scope, PressureScope::Reservation));
    assert!(pressure.required_bytes > GRANT_BYTES);
    assert_eq!(second.charged(), 0);
    drop(second);
    drop(stage);

    let retained = store.plain_read()?;
    assert_eq!(retained.token(), original);
    assert_eq!(retained.reconciliation()?.unwrap().completed_unix_ms, 1_000);
    assert_eq!(
        retained.resource("scan-work")?.as_deref(),
        Some(&b"selected"[..])
    );
    assert!(retained.resource("semantic-work")?.is_none());
    assert_eq!(quota.status()?.reserved_bytes, before);
    Ok(())
}

#[test]
fn an_oversized_mistyped_or_future_check_is_refused_by_the_public_reader() -> Result<()> {
    let fixture = Fixture::new()?;
    let lock = fixture.store.lock()?;
    let current = fixture
        .store
        .plain_writer(&lock)?
        .publish_final(
            scan_work(b"first"),
            Some(complete_scan(1_000)),
            &Default::default(),
        )?
        .token;
    drop(lock);
    let open = || fixture.store.current_read(&fixture.scope);
    let stored = open()?.reconciliation()?.expect("stored check");
    assert_eq!(stored.publication.generation, current.sequence);
    let database = rusqlite::Connection::open(fixture.store.directory().join("index.sqlite3"))?;
    let held = open()?;
    let good = stored.encode()?;
    let future = String::from_utf8(good.clone())?.replacen("\"version\":1", "\"version\":2", 1);
    assert_ne!(future.as_bytes(), good);
    let cases: [(&str, rusqlite::types::Value); 4] = [
        ("future version", future.into_bytes().into()),
        ("over 1,024 bytes", vec![b' '; 1_025].into()),
        ("64 MiB", vec![0u8; 64 << 20].into()),
        ("text", String::from_utf8(good.clone())?.into()),
    ];
    for (case, value) in cases {
        database.execute(
            "UPDATE meta SET value=?1 WHERE key='reconciliation'",
            [value],
        )?;
        let read = open()?;
        assert!(read.reconciliation().is_err(), "{case}");
        // Only the claim is refused. The index itself stays readable.
        assert_eq!(read.token()?.sequence, current.sequence, "{case}");
    }
    assert_eq!(held.reconciliation()?, Some(stored));
    Ok(())
}

#[test]
fn source_examinations_belong_to_the_pinned_publication() -> Result<()> {
    use super::source_examination::{
        boundaries_key, encode_boundaries, encode_omitted, omitted_key,
    };
    use airk_core::{
        index_catalog::SourceRootId,
        omitted_files::{OmittedFiles, OmittedFormat},
        repository_boundaries::{
            BoundaryLimit, RepositoryBoundary, RepositoryEvidence, SourceBoundaries,
        },
    };
    let root = |byte| SourceRootId::from_identity(Incarnation::from_bytes([byte; 16]));
    let (first, second, broken) = (root(0x0a), root(0xff), root(0x0b));
    assert_eq!(
        boundaries_key(first),
        "repository-boundaries/src_0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a"
    );
    assert_eq!(
        omitted_key(first),
        "omitted-files/src_0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a"
    );
    let found = SourceBoundaries {
        repositories: vec![RepositoryBoundary {
            path: "apps/payments".into(),
            evidence: RepositoryEvidence::GitMarkerFile,
        }],
        ..Default::default()
    };
    let capped = SourceBoundaries {
        unlocalized: Some(BoundaryLimit::Repositories),
        ..Default::default()
    };
    let left_out = OmittedFiles {
        formats: vec![OmittedFormat {
            extension: "pdf".into(),
            files: 3,
            paths: vec!["policies/travel.pdf".into()],
        }],
    };
    let found_bytes =
        br#"{"repositories":[{"path":"apps/payments","evidence":"git_marker_file"}]}"#;
    let capped_bytes = br#"{"repositories":[],"unlocalized":"repositories"}"#;
    let omitted_bytes =
        br#"{"formats":[{"extension":"pdf","files":3,"paths":["policies/travel.pdf"]}]}"#;
    assert_eq!(encode_boundaries(&found)?, found_bytes);
    assert_eq!(encode_boundaries(&capped)?, capped_bytes);
    assert_eq!(encode_omitted(&left_out)?, omitted_bytes);

    let mut fixture = Fixture::new()?;
    let before = fixture.read()?;
    let resource = |key: String, body: &[u8]| ResourceChange {
        key,
        body: Some(body.to_vec()),
    };
    fixture.writer.apply(Batch {
        resources: vec![
            resource(boundaries_key(first), found_bytes),
            resource(boundaries_key(second), capped_bytes),
            resource(omitted_key(second), omitted_bytes),
        ],
        ..Default::default()
    })?;
    assert!(before.source_boundaries()?.is_empty());
    assert!(before.omitted_files()?.is_empty());
    let after = fixture.read()?;
    assert_eq!(
        after.source_boundaries()?,
        BTreeMap::from([(first, found), (second, capped)])
    );
    // `first` was never examined for omitted files, which is not an empty report.
    assert_eq!(after.omitted_files()?, BTreeMap::from([(second, left_out)]));

    for body in [
        &b"{}"[..],
        br#"{ "repositories":[]}"#,
        // One path as a repository and as a gap.
        br#"{"repositories":[{"path":"a","evidence":"git_directory"}],"gaps":[{"path":"a","reason":"marker_invalid"}]}"#,
    ] {
        fixture.writer.apply(Batch {
            resources: vec![resource(boundaries_key(broken), body)],
            ..Default::default()
        })?;
        assert!(fixture.read()?.source_boundaries().is_err());
    }
    Ok(())
}

/// The real writer: both families commit with the check that covers them, and
/// no other publication can write or delete them.
#[test]
fn only_a_complete_check_changes_source_examinations() -> Result<()> {
    use super::plain_writer::{PlainPublication, PlainResource};
    use airk_core::index_catalog::SourceRootId;
    let directory = tempfile::tempdir()?;
    let store = FileStore::new(directory.path().join("collections-1.2").join(COLLECTION));
    let scope = CurrentScope {
        root: ROOT.into(),
        collection: COLLECTION.into(),
        incarnation: Incarnation::from_bytes([5; 16]),
    };
    initialize(&store, &scope)?;
    let lock = store.lock()?;
    let mut writer = store.plain_writer(&lock)?;
    let configuration = state(BTreeMap::new()).configuration;
    let check = |completed_unix_ms| ReconciledScan {
        sources: configuration.source_identity(),
        ..complete_scan(completed_unix_ms)
    };
    let batch = |key: &str, body: Option<&str>| PlainPublication {
        changes: vec![],
        resources: vec![PlainResource {
            key: key.into(),
            body: body.map(|body| body.as_bytes().to_vec()),
        }],
        configuration: None,
        recount: false,
    };
    const ROSTER: &str = "repository-boundaries/src_0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a";
    const REPORT: &str = "omitted-files/src_0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a";
    const FOUND: &str = r#"{"repositories":[{"path":"apps/payments","evidence":"git_directory"}]}"#;
    const NOTHING: &str = r#"{"formats":[]}"#;
    let root = SourceRootId::from_identity(Incarnation::from_bytes([0x0a; 16]));
    let examined = || -> Result<(u64, Vec<SourceRootId>, Vec<SourceRootId>)> {
        let read = store.current_read(&scope)?;
        Ok((
            read.token()?.sequence,
            read.source_boundaries()?.into_keys().collect(),
            read.omitted_files()?.into_keys().collect(),
        ))
    };
    let created = examined()?.0;

    for (case, refused) in [
        ("no check", writer.publish(batch(ROSTER, Some(FOUND)))),
        ("no check", writer.publish(batch(REPORT, Some(NOTHING)))),
    ] {
        let error = refused.expect_err(case);
        assert!(error.to_string().contains("complete"), "{error:#}");
    }
    for (key, body) in [
        // Each family reads only its own form, spelled its own way.
        (ROSTER, NOTHING),
        (REPORT, FOUND),
        (ROSTER, r#"{ "repositories":[]}"#),
        (
            ROSTER,
            r#"{"repositories":[{"path":"../up","evidence":"git_directory"}]}"#,
        ),
        ("repository-boundaries/", FOUND),
        ("repository-boundaries/docs", FOUND),
        (
            "repository-boundaries/src_0A0A0A0A0A0A0A0A0A0A0A0A0A0A0A0A",
            FOUND,
        ),
        (
            "repository-boundaries/src_0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a/x",
            FOUND,
        ),
        ("something-else/src_0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a", FOUND),
    ] {
        assert!(
            writer
                .publish_final(
                    batch(key, Some(body)),
                    Some(check(1_000)),
                    &Default::default()
                )
                .is_err(),
            "{key} {body}"
        );
    }
    assert_eq!(
        examined()?,
        (created, vec![], vec![]),
        "nothing was written"
    );

    let mut both = batch(ROSTER, Some(FOUND));
    both.resources.push(PlainResource {
        key: REPORT.into(),
        body: Some(NOTHING.as_bytes().to_vec()),
    });
    writer.publish_final(both, Some(check(1_000)), &Default::default())?;
    assert_eq!(examined()?, (created + 1, vec![root], vec![root]));
    assert_eq!(
        store.plain_read()?.stored_examinations()?,
        BTreeMap::from([
            (REPORT.to_owned(), NOTHING.as_bytes().to_vec()),
            (ROSTER.to_owned(), FOUND.as_bytes().to_vec()),
        ])
    );

    assert!(writer.publish(batch(ROSTER, None)).is_err());
    writer.publish(scan_work(b"a narrower pass"))?;
    assert_eq!(examined()?, (created + 2, vec![root], vec![root]));
    writer.publish_final(batch(ROSTER, None), Some(check(2_000)), &Default::default())?;
    assert_eq!(examined()?, (created + 3, vec![], vec![root]));
    Ok(())
}

/// The sources can change before the next complete scan. Until then no stored
/// path may be shown, because the new policy can exclude it.
#[test]
fn a_stored_examination_is_not_read_for_other_sources() -> Result<()> {
    use super::plain_writer::{PlainPublication, PlainResource};
    let directory = tempfile::tempdir()?;
    let store = FileStore::new(directory.path().join("collections-1.2").join(COLLECTION));
    let scope = CurrentScope {
        root: ROOT.into(),
        collection: COLLECTION.into(),
        incarnation: Incarnation::from_bytes([5; 16]),
    };
    initialize(&store, &scope)?;
    let lock = store.lock()?;
    let mut writer = store.plain_writer(&lock)?;
    let mut configuration = state(BTreeMap::new()).configuration;
    configuration.index_detail = airk_core::extraction::IndexDetail::Detailed;
    let publish = |body: &str, configuration| PlainPublication {
        changes: vec![],
        resources: vec![PlainResource {
            key: "omitted-files/src_0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a".into(),
            body: Some(body.as_bytes().to_vec()),
        }],
        configuration,
        recount: false,
    };
    let check = |configuration: &super::collection::CollectionConfiguration| ReconciledScan {
        sources: configuration.source_identity(),
        ..complete_scan(1_000)
    };
    let roots = || -> Result<usize> { Ok(store.current_read(&scope)?.omitted_files()?.len()) };
    const ONE: &str = r#"{"formats":[{"extension":"pdf","files":1,"paths":["private/a.pdf"]}]}"#;
    writer.publish_final(
        publish(ONE, None),
        Some(check(&configuration)),
        &Default::default(),
    )?;
    assert_eq!(roots()?, 1);

    // A policy that is applied without a scan.
    configuration.source_policy_digest = Some(Sha256Digest::from_bytes([7; 32]));
    writer.publish(PlainPublication {
        configuration: Some(&configuration),
        ..scan_work(b"policy applied")
    })?;
    assert_eq!(roots()?, 0);
    assert_eq!(
        store.plain_read()?.stored_examinations()?.len(),
        1,
        "the next complete scan sees it and replaces or deletes it"
    );
    writer.record_reconciliation(check(&configuration), &Default::default())?;
    assert_eq!(roots()?, 1, "a complete scan found it still true");

    // So can the folders themselves.
    configuration
        .roots
        .insert("docs".into(), "fixture-docs".into());
    writer.publish(PlainPublication {
        configuration: Some(&configuration),
        ..scan_work(b"another folder")
    })?;
    assert_eq!(roots()?, 0);
    writer.record_reconciliation(check(&configuration), &Default::default())?;
    assert_eq!(roots()?, 1);

    // A check that cannot be read vouches for nothing, and is no error.
    rusqlite::Connection::open(store.directory().join("index.sqlite3"))?.execute(
        "UPDATE meta SET value=?1 WHERE key='reconciliation'",
        [&b"damaged"[..]],
    )?;
    assert_eq!(roots()?, 0);
    Ok(())
}

#[test]
fn a_complete_scan_writes_only_what_differs_and_deletes_what_is_gone() -> Result<()> {
    use super::source_examination::{Examined, changes};
    use airk_core::{
        index_catalog::SourceRootId,
        omitted_files::OmittedFiles,
        repository_boundaries::{RepositoryBoundary, RepositoryEvidence, SourceBoundaries},
    };
    let kept = SourceRootId::from_identity(Incarnation::from_bytes([0x0a; 16]));
    let (none, omitted) = (SourceBoundaries::default(), OmittedFiles::default());
    let one = SourceBoundaries {
        repositories: vec![RepositoryBoundary {
            path: "".into(),
            evidence: RepositoryEvidence::GitMarkerFile,
        }],
        ..Default::default()
    };
    let examined = |boundaries| {
        BTreeMap::from([(
            kept,
            Examined {
                boundaries,
                omitted: &omitted,
                in_use: None,
                skipped_links: None,
                generated_files: None,
            },
        )])
    };
    let key = |family: &str, byte: &str| format!("{family}/src_{}", byte.repeat(16));
    let body = |text: &str| Some(text.as_bytes().to_vec());

    // The first empty result of a root is a fact of its own.
    let first = changes(&BTreeMap::new(), &examined(&none))?;
    assert_eq!(
        first,
        BTreeMap::from([
            (key("omitted-files", "0a"), body(r#"{"formats":[]}"#)),
            (
                key("repository-boundaries", "0a"),
                body(r#"{"repositories":[]}"#)
            ),
        ])
    );
    let mut stored = first
        .into_iter()
        .map(|(key, body)| (key, body.unwrap()))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(changes(&stored, &examined(&none))?, BTreeMap::new());
    assert_eq!(
        changes(&stored, &examined(&one))?,
        BTreeMap::from([(
            key("repository-boundaries", "0a"),
            body(r#"{"repositories":[{"path":"","evidence":"git_marker_file"}]}"#)
        )])
    );

    // A root that is gone, and a body that is damaged.
    stored.insert(key("omitted-files", "0b"), br#"{"formats":[]}"#.to_vec());
    stored.insert(key("repository-boundaries", "0b"), b"{}".to_vec());
    stored.insert(key("omitted-files", "0a"), b"damaged".to_vec());
    assert_eq!(
        changes(&stored, &examined(&none))?,
        BTreeMap::from([
            (key("omitted-files", "0a"), body(r#"{"formats":[]}"#)),
            (key("omitted-files", "0b"), None),
            (key("repository-boundaries", "0b"), None),
        ])
    );
    Ok(())
}

/// 256 paths of 4,096 bytes are 1,048,576 bytes, which is the whole bound. The
/// last path is a gap, so the bound covers both lists.
#[test]
fn a_roster_holds_its_path_bound_exactly_and_not_one_byte_more() -> Result<()> {
    use super::source_examination::{boundaries_key, encode_boundaries};
    use airk_core::{
        index_catalog::SourceRootId,
        repository_boundaries::{
            BoundaryGap, BoundaryGapReason, RepositoryBoundary, RepositoryEvidence,
            SourceBoundaries,
        },
    };
    let path = |number: usize| format!("{number:03}/{}", "p".repeat(4092));
    assert_eq!(path(255).len(), 4096);
    let body = |repositories: &[String], gap: &str| {
        let rows: Vec<_> = repositories
            .iter()
            .map(|path| format!(r#"{{"path":"{path}","evidence":"git_directory"}}"#))
            .collect();
        format!(
            r#"{{"repositories":[{}],"gaps":[{{"path":"{gap}","reason":"marker_invalid"}}]}}"#,
            rows.join(",")
        )
    };
    let roster = |repositories: &[String], gap: &str| SourceBoundaries {
        repositories: repositories
            .iter()
            .map(|path| RepositoryBoundary {
                path: path.clone(),
                evidence: RepositoryEvidence::GitDirectory,
            })
            .collect(),
        gaps: vec![BoundaryGap {
            path: gap.into(),
            reason: BoundaryGapReason::MarkerInvalid,
        }],
        unlocalized: None,
    };
    let exact: Vec<_> = (0..255).map(path).collect();
    let mut beyond = exact.clone();
    beyond.push("z".into());

    let root = SourceRootId::from_identity(Incarnation::from_bytes([0x0a; 16]));
    let mut fixture = Fixture::new()?;
    let mut store = |body: String| {
        fixture.writer.apply(Batch {
            resources: vec![ResourceChange {
                key: boundaries_key(root),
                body: Some(body.into_bytes()),
            }],
            ..Default::default()
        })?;
        fixture.read()
    };
    let full = roster(&exact, &path(255));
    assert_eq!(
        encode_boundaries(&full)?,
        body(&exact, &path(255)).into_bytes()
    );
    assert_eq!(
        store(body(&exact, &path(255)))?.source_boundaries()?,
        BTreeMap::from([(root, full)])
    );

    let error = encode_boundaries(&roster(&beyond, &path(255)))
        .expect_err("one more byte is refused before it is stored");
    assert!(error.to_string().contains("path bytes"), "{error:#}");
    assert!(
        store(body(&beyond, &path(255)))?
            .source_boundaries()
            .is_err()
    );
    // The same path in both lists is refused before it is stored, too.
    let twice = ["a".to_owned()];
    assert!(encode_boundaries(&roster(&twice, "a")).is_err());
    Ok(())
}

#[test]
fn old_and_foreign_directories_are_refused() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let store = FileStore::new(directory.path().join("collections-1.2").join(COLLECTION));
    drop(store.lock()?);
    let scope = CurrentScope {
        root: ROOT.into(),
        collection: COLLECTION.into(),
        incarnation: Incarnation::from_bytes([1; 16]),
    };
    std::fs::write(store.directory().join("current.sqlite3"), b"old")?;
    assert!(store.current_scope(ROOT, COLLECTION)?.is_none());
    let error = store.current_read(&scope).err().expect("old index refused");
    assert!(
        error.downcast_ref::<IncompatibleIndex>().is_some(),
        "{error:#}"
    );
    std::fs::remove_file(store.directory().join("current.sqlite3"))?;
    // An SQLite file without the plain-index format marks.
    rusqlite::Connection::open(store.directory().join("index.sqlite3"))?
        .execute_batch("CREATE TABLE old(x);")?;
    let error = store
        .current_read(&scope)
        .err()
        .expect("foreign format refused");
    assert!(
        error.downcast_ref::<IncompatibleIndex>().is_some(),
        "{error:#}"
    );
    assert!(store.current_scope(ROOT, COLLECTION).is_err());
    // A plain index of another root is not this collection's.
    let fixture = Fixture::new()?;
    let read = fixture.read()?;
    assert!(read.lexical_manifest().is_err());
    assert!(!read.has_prepared_update()?);
    assert!(
        fixture
            .store
            .current_scope("another-root", COLLECTION)
            .is_err()
    );
    assert_eq!(
        fixture.store.current_scope(ROOT, COLLECTION)?,
        Some(fixture.scope.clone())
    );
    Ok(())
}

#[test]
fn published_aliases_freeze_into_the_reader_sources() -> Result<()> {
    let fixture = Fixture::with(
        vec![
            utf8("@docs/a.md", "alpha\n", vec![]),
            utf8("b.rs", "alpha\n", vec![]),
        ],
        BTreeMap::from([("docs".to_owned(), "/other/documents".to_owned())]),
    )?;
    let read = fixture.read()?;
    assert!(read.accepts_path("@docs/a.md"));
    assert_eq!(read.lexical_search(&query("alpha", 10))?.values.len(), 2);
    let reserved = Fixture::with(
        vec![utf8("@docs/a.md", "alpha\n", vec![])],
        BTreeMap::from([(
            "docs".to_owned(),
            "/other/.airk/agent-edits/v1/old".to_owned(),
        )]),
    )?;
    assert!(
        reserved.read().is_err()
            || reserved
                .read()?
                .lexical_search(&query("alpha", 10))
                .is_err()
    );
    Ok(())
}

#[test]
fn in_use_files_examination_round_trips_and_ignores_stale_entries_after_1_10_2_return() -> Result<()>
{
    use super::plain_writer::{PlainPublication, PlainResource};
    use super::source_examination::{Examined, changes};
    use airk_core::{
        in_use_files::InUseFiles, index_catalog::SourceRootId, omitted_files::OmittedFiles,
        repository_boundaries::SourceBoundaries,
    };
    let directory = tempfile::tempdir()?;
    let store = FileStore::new(directory.path().join("collections-1.2").join(COLLECTION));
    let scope = CurrentScope {
        root: ROOT.into(),
        collection: COLLECTION.into(),
        incarnation: Incarnation::from_bytes([9; 16]),
    };
    initialize(&store, &scope)?;
    let lock = store.lock()?;
    let mut writer = store.plain_writer(&lock)?;
    let configuration = state(BTreeMap::new()).configuration;
    let root = SourceRootId::from_identity(Incarnation::from_bytes([0x0b; 16]));
    let boundaries = SourceBoundaries::default();
    let omitted = OmittedFiles::default();
    let mut held = InUseFiles::default();
    held.record("budget.xlsx", true);
    held.record("new.docx", false);

    let examined = BTreeMap::from([(
        root,
        Examined {
            boundaries: &boundaries,
            omitted: &omitted,
            in_use: Some(&held),
            skipped_links: None,
            generated_files: None,
        },
    )]);
    let initial_changes = changes(&BTreeMap::new(), &examined)?;
    assert!(initial_changes.contains_key("in-use-files/src_0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b"));
    let resources: Vec<PlainResource> = initial_changes
        .iter()
        .map(|(key, body)| PlainResource {
            key: key.clone(),
            body: body.clone(),
        })
        .collect();
    let scan_held = ReconciledScan {
        sources: configuration.source_identity(),
        in_use_files: 2,
        ..complete_scan(1_000)
    };
    writer.publish_final(
        PlainPublication {
            changes: vec![],
            resources,
            configuration: None,
            recount: false,
        },
        Some(scan_held),
        &Default::default(),
    )?;
    let read = store.current_read(&scope)?;
    assert_eq!(read.in_use_files_in(root)?, Some(held.clone()));
    assert!(!read.has_file_stat("budget.xlsx")?);

    // Repeating with the exact same held files produces no examination changes.
    let stored = store.plain_read()?.stored_examinations()?;
    assert!(changes(&stored, &examined)?.is_empty());

    // Simulate a 1.10.2 return: Reconciliation has in_use_files == 0 while the
    // old in-use-files/ resource was left untouched in SQLite. 1.10.3 must
    // ignore the stale resource.
    let scan_clean = ReconciledScan {
        sources: configuration.source_identity(),
        in_use_files: 0,
        ..complete_scan(2_000)
    };
    writer.record_reconciliation(scan_clean, &Default::default())?;
    let read_after = store.current_read(&scope)?;
    assert!(read_after.in_use_files()?.is_empty());
    assert_eq!(read_after.in_use_files_in(root)?, None);

    // Clearing held files in 1.10.3 deletes the in-use-files/ resource.
    let empty_held = InUseFiles::default();
    let cleared = BTreeMap::from([(
        root,
        Examined {
            boundaries: &boundaries,
            omitted: &omitted,
            in_use: Some(&empty_held),
            skipped_links: None,
            generated_files: None,
        },
    )]);
    let delete_changes = changes(&stored, &cleared)?;
    assert_eq!(
        delete_changes.get("in-use-files/src_0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b"),
        Some(&None)
    );
    Ok(())
}

/// Only a failure that is not about the bytes leaves open whether an index still
/// has the content of a file. SQLite's code 11 is a damaged database and 26 is
/// no database.
#[test]
fn a_failed_read_leaves_content_unknown_only_without_a_sign_of_damage() {
    use super::{PrivateIntegrityFailure, plain_writer::leaves_content_unknown};
    use rusqlite::ffi;
    let sqlite = |code| {
        let error = rusqlite::Error::SqliteFailure(ffi::Error::new(code), None);
        anyhow::Error::new(error).context("read the file")
    };
    for code in [
        ffi::SQLITE_BUSY,
        ffi::SQLITE_LOCKED,
        ffi::SQLITE_IOERR,
        ffi::SQLITE_PERM,
        ffi::SQLITE_CANTOPEN,
        ffi::SQLITE_NOMEM,
    ] {
        assert!(leaves_content_unknown(&sqlite(code)), "{code}");
    }
    let refused = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
    assert!(leaves_content_unknown(&anyhow::Error::new(refused)));

    for damaged in [
        sqlite(ffi::SQLITE_CORRUPT),
        sqlite(ffi::SQLITE_NOTADB),
        anyhow::Error::new(std::io::Error::from(std::io::ErrorKind::InvalidData))
            .context(PrivateIntegrityFailure),
        serde_json::from_slice::<u8>(b"{").unwrap_err().into(),
        anyhow::anyhow!("noncanonical plain index file record"),
    ] {
        assert!(!leaves_content_unknown(&damaged), "{damaged:#}");
    }
}

#[test]
fn the_result_for_generated_files_is_written_kept_and_removed_with_its_scan() -> Result<()> {
    use super::source_examination::{Examined, changes};
    use airk_core::{
        generated_files::{FolderReason, JudgedFiles, JudgedFolder},
        index_catalog::SourceRootId,
        omitted_files::OmittedFiles,
        repository_boundaries::SourceBoundaries,
    };
    const KEY: &str = "generated-files/src_0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a";
    const SUGGESTION: &str = concat!(
        r#"{"rule":1,"total_folders":1,"files":60,"source_bytes":600,"folders":["#,
        r#"{"path":"runs/log","reason":"generated_files","files":60,"source_bytes":600}]}"#
    );
    let root = SourceRootId::from_identity(Incarnation::from_bytes([0x0a; 16]));
    let judged = |left_out_by| {
        let folder = JudgedFolder {
            path: "runs/log".into(),
            reason: FolderReason::GeneratedFiles,
            files: 60,
            source_bytes: 600,
        };
        JudgedFiles::of(left_out_by, vec![folder]).unwrap()
    };
    let (boundaries, omitted) = (SourceBoundaries::default(), OmittedFiles::default());
    let examined = |generated_files| {
        BTreeMap::from([(
            root,
            Examined {
                boundaries: &boundaries,
                omitted: &omitted,
                in_use: None,
                skipped_links: None,
                generated_files,
            },
        )])
    };
    let suggestion = judged(None);
    let first = changes(&BTreeMap::new(), &examined(Some(&suggestion)))?;
    assert_eq!(first[KEY], Some(SUGGESTION.as_bytes().to_vec()));
    let stored = first
        .into_iter()
        .map(|(key, body)| (key, body.unwrap()))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(
        changes(&stored, &examined(Some(&suggestion)))?,
        BTreeMap::new()
    );
    // The same files left out are another result than the suggestion.
    let left_out = judged(Some(Sha256Digest::from_bytes([7; 32])));
    assert_eq!(changes(&stored, &examined(Some(&left_out)))?.len(), 1);
    assert_eq!(
        changes(&stored, &examined(None))?,
        BTreeMap::from([(KEY.to_owned(), None)])
    );
    // The source folder left the index.
    assert_eq!(changes(&stored, &BTreeMap::new())?.get(KEY), Some(&None));

    let mut fixture = Fixture::new()?;
    let mut store = |body: &str| {
        fixture.writer.apply(Batch {
            resources: vec![ResourceChange {
                key: KEY.into(),
                body: Some(body.as_bytes().to_vec()),
            }],
            ..Default::default()
        })?;
        fixture.read()
    };
    assert_eq!(
        store(SUGGESTION)?.generated_files()?,
        BTreeMap::from([(root, suggestion)])
    );
    for damaged in [
        "{}",
        &SUGGESTION.replace("\"rule\":1", "\"rule\":2"),
        &SUGGESTION.replacen("\"files\":60", "\"files\":61", 1),
    ] {
        let read = store(damaged);
        assert!(read.and_then(|read| read.generated_files()).is_err());
    }
    Ok(())
}

#[test]
fn a_configuration_names_the_setting_for_generated_files_only_if_somebody_chose() -> Result<()> {
    let mut state = state(BTreeMap::new());
    let older = state.plain_bytes()?;
    assert!(!String::from_utf8(older.clone())?.contains("generated"));
    let digest = Sha256Digest::from_bytes([7; 32]);
    state.configuration.generated_files_digest = Some(digest);
    let named = state.plain_bytes()?;
    assert_ne!(named, older);
    let read = super::collection::CollectionState::decode_plain(&named)?;
    assert_eq!(read.configuration.generated_files_digest, Some(digest));
    assert!(
        super::collection::CollectionState::decode_plain(&older)?
            .configuration
            .generated_files_digest
            .is_none()
    );
    Ok(())
}
