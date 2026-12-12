// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::{FileStore, quota::Quota};
use airk_core::{
    graph_storage::{GraphHead, GraphScope},
    identity::{Incarnation, Sha256Digest},
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs,
    process::{Child, Command, Stdio},
    time::Duration,
};

mod grants_tests;
mod postings_tests;
mod service_publication_tests;

const CAPACITY: u64 = 8 * 1024 * 1024;

#[test]
fn disposed_current_owner_is_read_under_exact_existing_exclusion_without_relocking() -> Result<()> {
    let fixture = Fixture::empty_namespace("collections-1.4")?;
    let writer = fixture.store.lock()?;
    fixture
        .store
        .current_write(&writer, &fixture.quota, &fixture.scope, CAPACITY)?
        .initialize(fixture.head.clone())?;
    let gate = fixture.store.current_deletion_gate(&writer)?;
    assert!(
        fixture.store.current_owned_scope().is_err(),
        "the exclusive gate must remain held"
    );
    assert_eq!(
        fixture.store.current_owned_scope_under_gate(&gate)?,
        Some(fixture.scope.clone())
    );
    // Match physical disposal: payloads are gone while the validated ownership
    // header remains until exact child-grant reconciliation can complete.
    for name in [
        "current.sqlite3",
        "current.sqlite3-journal",
        "current.sqlite3-wal",
        "current.sqlite3-shm",
    ] {
        let path = fixture.store.directory().join(name);
        if path.try_exists()? {
            fs::remove_file(path)?;
        }
    }
    assert_eq!(
        fixture.store.current_owned_scope_under_gate(&gate)?,
        Some(fixture.scope.clone())
    );
    let foreign = Fixture::empty_namespace("collections-1.4")?;
    assert!(foreign.store.current_owned_scope_under_gate(&gate).is_err());
    let owner = fixture.store.directory().join(database::OWNER_FILE);
    fs::write(&owner, b"malformed ownership")?;
    assert!(fixture.store.current_owned_scope_under_gate(&gate).is_err());
    assert_eq!(fs::read(owner)?, b"malformed ownership");
    Ok(())
}

struct Fixture {
    _directory: tempfile::TempDir,
    store: FileStore,
    quota: Quota,
    scope: CurrentScope,
    head: CurrentHead,
}
impl Fixture {
    fn new() -> Result<Self> {
        let fixture = Self::empty()?;
        let lock = fixture.store.lock()?;
        fixture
            .store
            .current_write(&lock, &fixture.quota, &fixture.scope, CAPACITY)?
            .initialize(fixture.head.clone())?;
        drop(lock);
        Ok(fixture)
    }
    fn plain() -> Result<Self> {
        let mut fixture = Self::empty()?;
        plain_tests::initialize(&fixture.store, &fixture.scope)?;
        fixture.head = fixture.store.current_read(&fixture.scope)?.head().clone();
        Ok(fixture)
    }

    fn publish_plain(
        &self,
        path: &str,
        input: Option<&CapturedInput>,
    ) -> Result<plain_writer::PlainCommit> {
        self.publish_plain_with_vectors(path, input, false)
    }

    fn publish_plain_with_vectors(
        &self,
        path: &str,
        input: Option<&CapturedInput>,
        vector_pending: bool,
    ) -> Result<plain_writer::PlainCommit> {
        use plain_writer::{PlainChange, PlainPublication, PlainUpsert};

        let lock = self.store.lock()?;
        let read = self.store.plain_read()?;
        let change = if let Some(input) = input {
            ensure!(
                input.artifact.path == path,
                "fixture publication path differs"
            );
            PlainChange::Upsert(Box::new(PlainUpsert {
                input: input.clone(),
                file: native_projection_tests::inventory(self, input, read.sequence() + 1)?,
                captured: read.captured(&input.artifact)?,
                vector_pending,
            }))
        } else {
            PlainChange::Delete(path.into())
        };
        drop(read);
        self.store.plain_writer(&lock)?.publish(PlainPublication {
            changes: vec![change],
            resources: vec![],
            configuration: None,
            recount: false,
        })
    }

    fn empty() -> Result<Self> {
        Self::empty_namespace("collections-1.2")
    }
    fn empty_namespace(namespace: &str) -> Result<Self> {
        let directory = tempfile::tempdir()?;
        fs::create_dir(directory.path().join("source"))?;
        let quota = if namespace == "collections-1.4" {
            Quota::open_service(directory.path().join("data"))?
        } else {
            Quota::open(directory.path().join("data"))?
        };
        let store = FileStore::new(quota.root().join(namespace).join("project-current"));
        let scope = CurrentScope {
            root: directory
                .path()
                .join("source")
                .to_string_lossy()
                .into_owned(),
            collection: "project-current".into(),
            incarnation: Incarnation::from_bytes([1; 16]),
        };
        let graph_scope = GraphScope {
            root: scope.root.clone(),
            collection: scope.collection.clone(),
            incarnation: scope.incarnation,
            graph_instance: Incarnation::from_bytes([2; 16]),
            specification: Sha256Digest::from_bytes([3; 32]),
            record_bytes: 16,
        };
        let head = CurrentHead {
            version: 2,
            scope: scope.clone(),
            sequence: 0,
            artifact_root: map::empty_root(&scope)?,
            lexical_sequence: 0,
            lexical_commit: Sha256Digest::from_bytes([5; 32]),
            graph_head: GraphHead::empty(graph_scope)?,
        };
        let lock = store.lock()?;
        drop(lock);
        Ok(Self {
            _directory: directory,
            store,
            quota,
            scope,
            head,
        })
    }
}

#[test]
fn current_collection_rejects_a_legacy_database_at_the_plain_path() -> Result<()> {
    use crate::index::{DATABASE_FILE, IncompatibleIndex};

    let fixture = Fixture::empty()?;
    let legacy = fixture.store.directory().join(DATABASE_FILE);
    rusqlite::Connection::open(&legacy)?.execute("CREATE TABLE legacy(x)", [])?;
    let bytes = fs::read(&legacy)?;
    let error = fixture
        .store
        .current_read(&fixture.scope)
        .err()
        .context("old database accepted")?;
    assert!(error.is::<IncompatibleIndex>(), "{error:#}");
    let lock = fixture.store.lock()?;
    let error = fixture
        .store
        .plain_writer(&lock)
        .err()
        .context("old database accepted by writer")?;
    assert!(error.is::<IncompatibleIndex>(), "{error:#}");
    assert_eq!(fs::read(&legacy)?, bytes);
    drop(lock);
    fs::remove_file(legacy)?;
    let token = plain_tests::initialize(&fixture.store, &fixture.scope)?;
    assert_eq!(fixture.store.current_read(&fixture.scope)?.token()?, token);
    Ok(())
}

#[test]
fn gates_pin_one_request_and_new_readers_reject_old_tokens() -> Result<()> {
    let fixture = Fixture::plain()?;
    let read = fixture.store.current_read(&fixture.scope)?;
    let original = read.token()?;
    let writer = fixture.store.lock()?;
    let error = fixture
        .store
        .current_deletion_gate(&writer)
        .err()
        .context("collection deletion bypassed the pinned reader")?;
    assert!(error.is::<CurrentGateContention>());
    drop(writer);

    let input = retained_input(&fixture, "pinned evidence")?;
    let next = fixture.publish_plain("evidence.txt", Some(&input))?.token;
    assert_eq!(read.token()?, original);
    assert!(read.artifact("evidence.txt")?.is_none());
    let fresh = fixture.store.current_read(&fixture.scope)?;
    assert!(fresh.require_token(&original).is_err());
    assert_eq!(fresh.token()?, next);
    assert_eq!(
        fresh
            .captured_input("evidence.txt")?
            .context("missing publication")?
            .bytes()?,
        input.bytes()?
    );
    drop((fresh, read));

    let writer = fixture.store.lock()?;
    let gate = fixture.store.current_deletion_gate(&writer)?;
    let error = fixture
        .store
        .current_read(&fixture.scope)
        .err()
        .context("exclusive slot was readable")?;
    assert!(error.is::<CurrentGateContention>());
    drop(gate);
    assert_eq!(fixture.store.current_read(&fixture.scope)?.token()?, next);
    Ok(())
}

fn retained_input(fixture: &Fixture, text: &str) -> Result<CapturedInput> {
    retained_input_at(fixture, "evidence.txt", text)
}

fn retained_input_at(fixture: &Fixture, path: &str, text: &str) -> Result<CapturedInput> {
    retained_input_with_facts(fixture, path, text, Vec::new())
}

fn retained_input_with_facts(
    fixture: &Fixture,
    path: &str,
    text: &str,
    facts: Vec<airk_core::extraction::LocalFact>,
) -> Result<CapturedInput> {
    retained_input_with_facts_budget(fixture, path, text, facts, 1024 * 1024)
}
fn retained_input_with_facts_budget(
    fixture: &Fixture,
    path: &str,
    text: &str,
    facts: Vec<airk_core::extraction::LocalFact>,
    capture_bytes: u64,
) -> Result<CapturedInput> {
    retained_input_with_facts_language_budget(fixture, path, text, facts, capture_bytes, "text")
}

fn retained_input_with_facts_language_budget(
    fixture: &Fixture,
    path: &str,
    text: &str,
    facts: Vec<airk_core::extraction::LocalFact>,
    capture_bytes: u64,
    language: &str,
) -> Result<CapturedInput> {
    use airk_core::extraction::{ExtractionPayload, ExtractionProfile, LocalChunk, LocalSpan};
    use std::collections::BTreeMap;
    let profile = ExtractionProfile {
        contract_version: 1,
        adapter_id: "text".into(),
        adapter_version: "current-test/1".into(),
        language: language.into(),
        dialect: None,
        grammar_identity: None,
        mapping_version: 1,
        chunk_version: 3,
        options: BTreeMap::new(),
        configuration_inputs: BTreeMap::new(),
    };
    let payload = ExtractionPayload {
        semantic_projection: Default::default(),
        continuity_coverage: Default::default(),
        contract_version: 1,
        extraction_method: "utf8".into(),
        parse_status: "plain".into(),
        provenance: vec![],
        text: text.into(),
        syntax_identities: facts
            .iter()
            .filter_map(|fact| {
                fact.code
                    .as_ref()
                    .map(|code| airk_core::extraction::LocalSyntaxIdentity {
                        id: code.syntax_id,
                        span: fact.span.clone(),
                        syntax_kind: fact.syntax_kind.clone(),
                        region: None,
                    })
            })
            .collect(),
        facts,
        chunks: vec![LocalChunk {
            span: LocalSpan {
                start: 0,
                end: text.len(),
            },
            start_line: 1,
            end_line: 1,
            location: airk_core::DocumentLocation::Lines { start: 1, end: 1 },
            region: None,
        }],
        regions: vec![],
        relationships: vec![],
        continuity: vec![],
        diagnostics: vec![],
        partial: false,
    };
    let artifact = airk_core::binding::bind_payload(
        &payload,
        &profile,
        airk_core::binding::ArtifactBinding {
            path,
            source_hash: Sha256Digest::from_bytes(Sha256::digest(text.as_bytes()).into()),
            source_bytes: text.len(),
        },
    )?;
    let reservation = fixture
        .quota
        .reserve(&fixture.scope.collection, capture_bytes)?;
    let artifact = fixture.store.retain_payload_with_budget(
        &artifact,
        &payload,
        &profile,
        Some(text.as_bytes()),
        Some(&reservation),
    )?;
    Ok(CapturedInput::new(artifact))
}

#[test]
fn semantic_body_preserves_unicode_and_rejects_invalid_or_cross_location_spans() -> Result<()> {
    use airk_core::{
        extraction::LocalSpan,
        vector_evidence::{VectorMemberSpan, materialize},
    };
    let fixture = Fixture::new()?;
    let input = retained_input(&fixture, "alpha\nβeta\nlast")?;
    let mut retained = fixture.store.load_retrieval_artifact(&input.artifact)?;
    let member = VectorMemberSpan {
        chunk_index: 0,
        span: LocalSpan { start: 6, end: 11 },
    };
    let hit = materialize(&retained, std::slice::from_ref(&member))?;
    assert_eq!(hit.text, "βeta");
    assert_eq!((hit.citation.start_line, hit.citation.end_line), (2, 2));
    let mut invalid = member.clone();
    invalid.span.start = 7;
    assert!(materialize(&retained, &[invalid]).is_err());
    assert!(materialize(&retained, &[]).is_err());
    assert!(materialize(&retained, &[member.clone(), member]).is_err());
    let original = retained.artifact.chunks[0].clone();
    let mut first = original.clone();
    first.text = "alpha\n".into();
    let mut second = original;
    second.text = "βeta\nlast".into();
    second.start_line = 2;
    retained.artifact.chunks = vec![first, second];
    let mut local = retained.payload.chunks[0].clone();
    local.span.end = 6;
    let mut next = local.clone();
    next.span = LocalSpan { start: 6, end: 16 };
    retained.payload.chunks = vec![local, next];
    let members = vec![
        VectorMemberSpan {
            chunk_index: 0,
            span: LocalSpan { start: 0, end: 6 },
        },
        VectorMemberSpan {
            chunk_index: 1,
            span: LocalSpan { start: 6, end: 16 },
        },
    ];
    let hit = materialize(&retained, &members)?;
    assert_eq!(hit.text, "alpha\nβeta\nlast");
    assert_eq!((hit.citation.start_line, hit.citation.end_line), (1, 3));
    retained.artifact.chunks[0].location = airk_core::DocumentLocation::Page { number: 1 };
    retained.artifact.chunks[1].location = airk_core::DocumentLocation::Page { number: 2 };
    assert!(materialize(&retained, &members).is_err());
    retained.artifact.chunks[0].location = airk_core::DocumentLocation::Lines { start: 1, end: 1 };
    retained.artifact.chunks[1].location = airk_core::DocumentLocation::Lines { start: 2, end: 3 };
    retained.payload.chunks[1].region = Some(1);
    assert!(materialize(&retained, &members).is_err());
    Ok(())
}

#[test]
fn retained_bytes_are_pinned_and_corruption_never_falls_back_to_live_source() -> Result<()> {
    let fixture = Fixture::plain()?;
    let path = "evidence.txt";
    let source = std::path::Path::new(&fixture.scope.root).join(path);
    fs::write(&source, b"original captured bytes")?;
    let input = retained_input(&fixture, "original captured bytes")?;
    fixture.publish_plain(path, Some(&input))?;
    fs::write(&source, b"later live bytes")?;
    let read = fixture.store.current_read(&fixture.scope)?;
    let compact = read.artifact(path)?.context("fixture artifact missing")?;
    assert_eq!(
        read.read_retained_source(&compact)?,
        b"original captured bytes"
    );
    let lock = fixture.store.lock()?;
    let database =
        rusqlite::Connection::open(fixture.store.directory().join(crate::index::DATABASE_FILE))?;
    assert_eq!(
        database.execute("UPDATE payloads SET body=zeroblob(length(body))", [])?,
        1
    );
    drop(database);
    let fresh = fixture.store.current_read(&fixture.scope)?;
    assert!(fresh.read_retained_source(&compact).is_err());
    assert_eq!(
        read.read_retained_source(&compact)?,
        b"original captured bytes"
    );
    assert_eq!(fs::read(source)?, b"later live bytes");
    drop(lock);
    Ok(())
}

#[test]
fn plain_recent_history_explicitly_reports_unsupported_for_every_baseline() -> Result<()> {
    use airk_core::{changes::CoverageReason, identity::RevisionToken};

    let fixture = Fixture::plain()?;
    let old = fixture.store.current_read(&fixture.scope)?.token()?;
    let input = retained_input_at(&fixture, "changes.txt", "new indexed content")?;
    let next = fixture.publish_plain("changes.txt", Some(&input))?.token;
    let read = fixture.store.current_read(&fixture.scope)?;
    let revision = |token: CurrentToken| RevisionToken {
        incarnation: token.incarnation,
        generation: token.sequence,
        revision: token.digest,
    };
    let foreign = RevisionToken {
        incarnation: Incarnation::from_bytes([113; 16]),
        ..revision(old)
    };
    let mut digest = None;
    assert_ne!(old, next);
    for baseline in [
        None,
        Some(revision(old)),
        Some(revision(next)),
        Some(foreign),
    ] {
        let history = read.recent_changes_since(1234, baseline)?;
        assert!(history.events.is_empty());
        assert!(history.parents.is_empty());
        for floor in [
            history.coverage.files,
            history.coverage.code,
            history.coverage.documents,
            history.coverage.ancestry,
            history.coverage.resolution,
        ] {
            assert_eq!(floor.complete_after, next.sequence);
            assert_eq!(floor.reason, Some(CoverageReason::Unsupported));
        }
        assert_eq!(
            *digest.get_or_insert(history.view_digest),
            history.view_digest
        );
    }
    assert_eq!(read.token()?, next);
    Ok(())
}

#[test]
fn changed_path_retires_only_its_share_of_a_plain_vector() -> Result<()> {
    use crate::index::{FileVectors, IndexReader, UnitEntry, VectorBatch, VectorSetup};
    use airk_core::{
        extraction::LocalSpan,
        index_catalog::PathScope,
        scoped_reads::{CompiledPathAtom, CompiledReadScope, ScopeReadRefused},
        vector_evidence::VectorMemberSpan,
    };
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let a = "a.txt";
    let b = "b.txt";
    let key = Sha256Digest::from_bytes([58; 32]);
    let setup = VectorSetup {
        dimensions: 2,
        pipeline: Sha256Digest::from_bytes([59; 32]),
    };
    let mut fixture = Fixture::empty()?;
    plain_tests::initialize_with_model(
        &fixture.store,
        &fixture.scope,
        Some(plain_tests::word_vector_model(setup.pipeline)),
    )?;
    fixture.head = fixture.store.current_read(&fixture.scope)?.head().clone();
    {
        let lock = fixture.store.lock()?;
        assert!(
            fixture
                .store
                .plain_writer(&lock)?
                .configure_vectors(Some(&setup))?
        );
    }
    let left = retained_input_at(&fixture, a, "shared embedding")?;
    fixture.publish_plain_with_vectors(a, Some(&left), true)?;
    let right = retained_input_at(&fixture, b, "shared embedding")?;
    fixture.publish_plain_with_vectors(b, Some(&right), true)?;
    let lock = fixture.store.lock()?;
    let mut writer = fixture.store.plain_writer(&lock)?;
    let files = [left, right]
        .into_iter()
        .map(|input| -> Result<FileVectors> {
            Ok(FileVectors {
                path: input.artifact.path,
                source_hash: input.artifact.content_hash.parse()?,
                units: vec![UnitEntry {
                    ordinal: 0,
                    embedding_key: key,
                    members: serde_json::to_vec(&[VectorMemberSpan {
                        chunk_index: 0,
                        span: LocalSpan { start: 0, end: 16 },
                    }])?,
                }],
                failed: false,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let commit = writer.commit_vectors(
        VectorBatch {
            setup: setup.clone(),
            files,
            vectors: vec![(key, vec![1.0, 0.0])],
        },
        vec![],
    )?;
    assert_eq!((commit.rows_added, commit.files_done), (1, 2));
    let row = writer
        .vector_row(&key)?
        .context("fixture vector row missing")?;
    let pinned = IndexReader::open(fixture.store.directory())?;
    let paths = |index: &IndexReader| -> Result<Vec<String>> {
        Ok(index
            .units_for_row(row)?
            .into_iter()
            .map(|unit| unit.path)
            .collect())
    };
    assert_eq!(paths(&pinned)?, [a, b]);
    drop(writer);
    drop(lock);

    let rank = |read: &CurrentRead| {
        read.ranked_vector_units(setup.pipeline, &[1.0, 0.0], None, None, 4, 4)
    };
    let current = fixture.store.current_read(&fixture.scope)?;
    let (pointers, incomplete) = rank(&current)?;
    assert!(!incomplete);
    assert_eq!(
        pointers
            .iter()
            .map(|pointer| pointer.path.as_str())
            .collect::<Vec<_>>(),
        [a, b]
    );
    let hit = current.occurrence_hit(&fixture.store, &pointers[0])?;
    assert_eq!(hit.text, "shared embedding");
    assert_eq!(
        hit.citation.content_hash,
        pointers[0].source_hash.to_string()
    );
    let mut forged = pointers[0].clone();
    forged.members[0].span.end -= 1;
    assert!(current.occurrence_hit(&fixture.store, &forged).is_err());
    forged = pointers[0].clone();
    forged.payload_digest = Sha256Digest::from_bytes([99; 32]);
    assert!(current.occurrence_hit(&fixture.store, &forged).is_err());

    let scoped = fixture.store.current_read(&fixture.scope)?;
    let revoked = Arc::new(AtomicBool::new(false));
    scoped.attach_read_scope_fence(
        Arc::new(CompiledReadScope {
            fingerprint: Sha256Digest::from_bytes([87; 32]),
            atoms: vec![CompiledPathAtom {
                path: b.into(),
                kind: PathScope::Exact,
            }],
            source_atoms: Vec::new(),
            external_aliases: Vec::new(),
        }),
        revoked.clone(),
        None,
    )?;
    assert_eq!(rank(&scoped)?.0, [pointers[1].clone()]);
    revoked.store(true, Ordering::Release);
    assert!(rank(&scoped).unwrap_err().is::<ScopeReadRefused>());
    assert_eq!(
        current.graph_candidate_pointers(0).unwrap_err().to_string(),
        "the plain index has no graph candidates"
    );

    let changed = retained_input_at(&fixture, a, "changed embedding")?;
    fixture.publish_plain_with_vectors(a, Some(&changed), true)?;
    let next = IndexReader::open(fixture.store.directory())?;
    assert_eq!(paths(&next)?, [b]);
    assert_eq!(paths(&pinned)?, [a, b]);
    assert_eq!(next.rows_for_paths(&[b.into()])?, [row]);
    let updated = fixture.store.current_read(&fixture.scope)?;
    assert_eq!(rank(&updated)?.0, [pointers[1].clone()]);
    assert!(
        updated
            .occurrence_hit(&fixture.store, &pointers[0])
            .is_err()
    );
    assert_eq!(
        current.occurrence_hit(&fixture.store, &pointers[0])?.text,
        "shared embedding"
    );
    let lock = fixture.store.lock()?;
    let mut writer = fixture.store.plain_writer(&lock)?;
    let stale = writer.commit_vectors(
        VectorBatch {
            setup: setup.clone(),
            files: vec![FileVectors {
                path: a.into(),
                source_hash: pointers[0].source_hash,
                units: vec![],
                failed: false,
            }],
            vectors: vec![],
        },
        vec![],
    )?;
    assert_eq!(
        (stale.files_done, stale.files_stale, stale.rows_added),
        (0, 1, 0)
    );
    drop(writer);
    drop(lock);
    fixture.publish_plain(b, None)?;
    let last = IndexReader::open(fixture.store.directory())?;
    assert!(paths(&last)?.is_empty());
    assert_eq!(paths(&next)?, [b]);
    assert!(
        rank(fixture.store.current_read(&fixture.scope)?.as_ref())?
            .0
            .is_empty()
    );
    Ok(())
}

#[test]
fn lexical_commit_is_bound_to_the_publication_that_changed_lexical_rows() -> Result<()> {
    use plain_writer::{PlainPublication, PlainResource, lexical_commit};

    let fixture = Fixture::plain()?;
    let initial = fixture.store.current_read(&fixture.scope)?;
    assert_eq!(
        initial.head().lexical_commit,
        lexical_commit(&fixture.scope, 0)
    );
    let input = retained_input(&fixture, "Lexical evidence.")?;
    let token = fixture.publish_plain("evidence.txt", Some(&input))?.token;
    let published = fixture.store.current_read(&fixture.scope)?;
    assert_eq!(
        published.head().lexical_commit,
        lexical_commit(&fixture.scope, token.sequence)
    );
    assert_ne!(
        published.head().lexical_commit,
        initial.head().lexical_commit
    );
    let lock = fixture.store.lock()?;
    let updated = fixture
        .store
        .plain_writer(&lock)?
        .publish(PlainPublication {
            changes: vec![],
            resources: vec![PlainResource {
                key: "scan-work".into(),
                body: Some(b"background status".to_vec()),
            }],
            configuration: None,
            recount: false,
        })?;
    let later = fixture.store.current_read(&fixture.scope)?;
    assert_ne!(later.token()?, token);
    assert_eq!(later.token()?, updated.token);
    assert_eq!(later.head().lexical_commit, published.head().lexical_commit);
    Ok(())
}

#[test]
fn changed_artifact_and_fts_share_one_atomic_publication() -> Result<()> {
    use airk_core::SearchQuery;

    let fixture = Fixture::plain()?;
    let path = "evidence.txt";
    let original = retained_input(&fixture, "olderneedle")?;
    let original_token = fixture.publish_plain(path, Some(&original))?.token;
    let original_read = fixture.store.current_read(&fixture.scope)?;
    let query = |text: &str| SearchQuery {
        text: text.into(),
        path_prefix: None,
        limit: 10,
        max_bytes: 4096,
    };
    let first = original_read.lexical_search(&query("olderneedle"))?;
    assert_eq!(first.values.len(), 1);
    assert_eq!(first.values[0].citation.path, path);
    assert_eq!(
        first.values[0].citation.content_hash,
        original.artifact.content_hash
    );

    let updated = retained_input(&fixture, "newerneedle")?;
    let updated_token = fixture.publish_plain(path, Some(&updated))?.token;
    let fresh = fixture.store.current_read(&fixture.scope)?;
    assert_ne!(updated_token, original_token);
    assert_eq!(fresh.token()?, updated_token);
    assert!(
        fresh
            .lexical_search(&query("olderneedle"))?
            .values
            .is_empty()
    );
    let next = fresh.lexical_search(&query("newerneedle"))?;
    assert_eq!(next.values.len(), 1);
    assert_eq!(next.values[0].citation.path, path);
    assert_eq!(
        next.values[0].citation.content_hash,
        updated.artifact.content_hash
    );
    assert_eq!(
        fresh
            .artifact(path)?
            .context("current artifact missing")?
            .content_hash,
        updated.artifact.content_hash
    );
    assert_eq!(original_read.token()?, original_token);
    assert_eq!(
        original_read
            .lexical_search(&query("olderneedle"))?
            .values
            .len(),
        1
    );
    assert!(
        original_read
            .lexical_search(&query("newerneedle"))?
            .values
            .is_empty()
    );
    Ok(())
}

thread_local! {
    static ADMISSION_RELEASE: std::cell::RefCell<Option<std::sync::mpsc::Sender<()>>> = const {
        std::cell::RefCell::new(None)
    };
}

fn release_fixture_lock_when_waiting(waiting: bool) {
    if waiting {
        ADMISSION_RELEASE.with(|release| {
            if let Some(release) = release.borrow_mut().take() {
                release.send(()).expect("fixture lock holder exited");
            }
        });
    }
}

#[test]
fn retained_writer_admission_retries_only_before_transactions() -> Result<()> {
    let fixture = Fixture::new()?;
    let capacity = database::check_owner(fixture.store.directory(), &fixture.scope)?;
    let path = fixture.store.directory().join("current.sqlite3");
    let writer = fixture.store.lock()?;
    let blocker = rusqlite::Connection::open(&path)?;
    blocker.execute_batch("BEGIN EXCLUSIVE")?;
    let error = database::open_writer(&path, capacity, false)
        .err()
        .context("writer unexpectedly admitted")?;
    assert!(error.is::<CurrentOpenContention>(), "{error:#}");
    let (release, wait) = std::sync::mpsc::channel();
    let child = std::thread::spawn(move || -> Result<()> {
        wait.recv_timeout(Duration::from_secs(2))?;
        blocker.execute_batch("ROLLBACK")?;
        Ok(())
    });
    ADMISSION_RELEASE.with(|slot| *slot.borrow_mut() = Some(release));
    let connection = with_work_admission(
        Duration::from_secs(2),
        || Ok(()),
        release_fixture_lock_when_waiting,
        || database::open_writer(&path, capacity, false),
    );
    ADMISSION_RELEASE.with(|slot| slot.borrow_mut().take());
    child.join().unwrap()?;
    drop(connection?);
    assert_eq!(
        fixture
            .store
            .current_write(&writer, &fixture.quota, &fixture.scope, CAPACITY)?
            .head()?,
        fixture.head
    );
    Ok(())
}

#[test]
fn work_read_admission_waits_for_real_lock_without_changing_direct_queries() -> Result<()> {
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        time::{Duration, Instant},
    };
    static CHECKS: AtomicUsize = AtomicUsize::new(0);
    static WAITS: AtomicUsize = AtomicUsize::new(0);
    fn checkpoint() -> Result<()> {
        CHECKS.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    fn waiting(blocked: bool) {
        WAITS.fetch_or(if blocked { 1 } else { 2 }, Ordering::SeqCst);
        release_fixture_lock_when_waiting(blocked);
    }
    let fixture = Fixture::plain()?;
    let token = fixture.store.current_read(&fixture.scope)?.token()?;
    let blocker =
        rusqlite::Connection::open(fixture.store.directory().join(crate::index::DATABASE_FILE))?;
    blocker.execute_batch(
        "PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE; SELECT count(*) FROM meta;",
    )?;
    with_work_admission(Duration::from_millis(40), checkpoint, waiting, || {
        let store = fixture.store.clone();
        let scope = fixture.scope.clone();
        std::thread::spawn(move || -> Result<()> {
            let error = store
                .current_read(&scope)
                .err()
                .context("query unexpectedly waited")?;
            ensure!(
                error.is::<CurrentReadContention>(),
                "direct query lost its retry marker"
            );
            Ok(())
        })
        .join()
        .unwrap()?;
        assert_eq!(
            CHECKS.load(Ordering::SeqCst),
            0,
            "work policy leaked into another query thread"
        );
        let started = Instant::now();
        let error = fixture
            .store
            .current_read(&fixture.scope)
            .err()
            .context("lock did not bound work admission")?;
        assert!(error.is::<CurrentReadContention>());
        assert!(started.elapsed() >= Duration::from_millis(40));
        Ok(())
    })?;
    let checks = CHECKS.load(Ordering::SeqCst);
    assert!(fixture.store.current_read(&fixture.scope).is_err());
    assert_eq!(
        CHECKS.load(Ordering::SeqCst),
        checks,
        "work policy survived its scope"
    );
    let (release, ready) = std::sync::mpsc::channel();
    let child = std::thread::spawn(move || -> Result<()> {
        ready.recv_timeout(Duration::from_secs(2))?;
        blocker.execute_batch("ROLLBACK")?;
        Ok(())
    });
    ADMISSION_RELEASE.with(|slot| *slot.borrow_mut() = Some(release));
    let read = with_work_admission(Duration::from_secs(2), checkpoint, waiting, || {
        fixture.store.current_read(&fixture.scope)
    });
    ADMISSION_RELEASE.with(|slot| slot.borrow_mut().take());
    child.join().unwrap()?;
    let read = read?;
    read.require_token(&token)?;
    assert_eq!(
        WAITS.load(Ordering::SeqCst),
        3,
        "wait observation did not clear"
    );
    Ok(())
}

#[test]
fn temporary_read_lock_is_typed_and_retry_preserves_the_exact_revision() -> Result<()> {
    let fixture = Fixture::plain()?;
    let token = fixture.store.current_read(&fixture.scope)?.token()?;
    let blocker =
        rusqlite::Connection::open(fixture.store.directory().join(crate::index::DATABASE_FILE))?;
    blocker.execute_batch(
        "PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE; SELECT count(*) FROM meta;",
    )?;
    let error = match fixture.store.current_read(&fixture.scope) {
        Ok(_) => anyhow::bail!("exclusive SQLite fixture did not reject the read"),
        Err(error) => error,
    };
    assert!(
        error.downcast_ref::<CurrentReadContention>().is_some(),
        "{error:#}"
    );
    blocker.execute_batch("ROLLBACK;")?;
    drop(blocker);
    let retried = fixture.store.current_read(&fixture.scope)?;
    retried.require_token(&token)?;
    assert_eq!(retried.token()?, token);
    Ok(())
}

#[test]
fn plain_catalog_replacement_keeps_captured_bytes_and_revision_bound() -> Result<()> {
    let fixture = Fixture::plain()?;
    let path = "evidence.txt";
    let source = std::path::Path::new(&fixture.scope.root).join(path);
    fs::write(&source, b"Original evidence.")?;
    let original = retained_input(&fixture, "Original evidence.")?;
    let initial = fixture.store.current_read(&fixture.scope)?.token()?;
    assert!(fixture.publish_plain("wrong.txt", Some(&original)).is_err());
    assert_eq!(
        fixture.store.current_read(&fixture.scope)?.token()?,
        initial
    );

    let first = fixture.publish_plain(path, Some(&original))?.token;
    assert_ne!(first, initial);
    let read = fixture.store.current_read(&fixture.scope)?;
    assert!(read.require_token(&initial).is_err());
    let compact = read.artifact(path)?.context("fixture artifact missing")?;
    assert_eq!(
        serde_json::to_vec(&compact)?,
        serde_json::to_vec(&original.artifact)?
    );
    assert!(read.artifact("missing.txt")?.is_none());
    fs::write(&source, b"Later live edit")?;
    assert_eq!(read.read_retained_source(&compact)?, b"Original evidence.");

    let changed = retained_input(&fixture, "Later live edit")?;
    let second = fixture.publish_plain(path, Some(&changed))?.token;
    let updated = fixture.store.current_read(&fixture.scope)?;
    assert!(updated.require_token(&first).is_err());
    assert_eq!(updated.token()?, second);
    assert_eq!(
        serde_json::to_vec(&updated.artifact(path)?)?,
        serde_json::to_vec(&Some(changed.artifact))?
    );
    assert_eq!(read.read_retained_source(&compact)?, b"Original evidence.");
    let third = fixture.publish_plain(path, None)?.token;
    let fresh = fixture.store.current_read(&fixture.scope)?;
    assert_eq!(fresh.token()?, third);
    assert!(fresh.artifact(path)?.is_none());
    assert!(fresh.terminal_call_postings_complete()?);
    assert_eq!(fs::read(source)?, b"Later live edit");
    Ok(())
}

#[test]
fn corrupt_plain_record_refuses_read_and_deleted_row_fails_integrity() -> Result<()> {
    let fixture = Fixture::plain()?;
    let path = "evidence.txt";
    let input = retained_input(&fixture, "Indexed evidence.")?;
    let token = fixture.publish_plain(path, Some(&input))?.token;
    let pinned = fixture.store.current_read(&fixture.scope)?;
    let lock = fixture.store.lock()?;
    let injected =
        rusqlite::Connection::open(fixture.store.directory().join(crate::index::DATABASE_FILE))?;
    assert_eq!(
        injected.execute(
            "UPDATE files SET record=zeroblob(length(record)) WHERE path=?1",
            [path]
        )?,
        1
    );
    let damaged = fixture.store.current_read(&fixture.scope)?;
    assert!(damaged.artifact(path).is_err());
    assert_eq!(
        pinned
            .artifact(path)?
            .context("pinned artifact missing")?
            .content_hash,
        input.artifact.content_hash
    );
    drop(damaged);
    assert_eq!(
        injected.execute("DELETE FROM files WHERE path=?1", [path])?,
        1
    );
    drop(injected);
    let fresh = fixture.store.current_read(&fixture.scope)?;
    assert_eq!(fresh.token()?, token);
    assert!(fresh.verify_plain_snapshot(&fixture.store, &lock).is_err());
    Ok(())
}

#[test]
fn current_scope_rejects_foreign_roots_collections_and_incarnations() -> Result<()> {
    let fixture = Fixture::empty()?;
    let token = plain_tests::initialize(&fixture.store, &fixture.scope)?;
    assert_eq!(
        fixture
            .store
            .current_scope(&fixture.scope.root, &fixture.scope.collection)?,
        Some(fixture.scope.clone())
    );
    let mut foreign = fixture.scope.clone();
    foreign.root.push_str("/other");
    assert!(
        fixture
            .store
            .current_scope(&foreign.root, &foreign.collection)
            .is_err()
    );
    assert!(
        fixture
            .store
            .current_scope(&fixture.scope.root, "another")
            .is_err()
    );
    assert!(fixture.store.current_read(&foreign).is_err());
    foreign.root.clone_from(&fixture.scope.root);
    foreign.incarnation = Incarnation::from_bytes([2; 16]);
    assert!(fixture.store.current_read(&foreign).is_err());
    assert!(plain_tests::initialize(&fixture.store, &foreign).is_err());
    assert_eq!(
        fixture.store.current_owned_scope()?,
        Some(fixture.scope.clone())
    );
    assert_eq!(fixture.store.current_read(&fixture.scope)?.token()?, token);
    Ok(())
}

#[test]
fn current_scope_discovery_distinguishes_empty_missing_and_corrupt_scope() -> Result<()> {
    use crate::index::DATABASE_FILE;

    let fixture = Fixture::empty()?;
    let scope = &fixture.scope;
    let discover = || fixture.store.current_scope(&scope.root, &scope.collection);
    assert!(discover()?.is_none());
    plain_tests::initialize(&fixture.store, scope)?;
    let _writer = fixture.store.lock()?;
    let connection = rusqlite::Connection::open(fixture.store.directory().join(DATABASE_FILE))?;
    let key = plain_writer::SCOPE_KEY;
    let bytes: Vec<u8> =
        connection.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
            row.get(0)
        })?;
    connection.execute(
        "UPDATE meta SET value = ?1 WHERE key = ?2",
        (&b"malformed"[..], key),
    )?;
    assert!(discover().is_err());
    connection.execute("DELETE FROM meta WHERE key = ?1", [key])?;
    assert!(discover().is_err());
    connection.execute("INSERT INTO meta(key, value) VALUES (?1, ?2)", (key, bytes))?;
    assert_eq!(discover()?, Some(scope.clone()));
    Ok(())
}

#[test]
fn journal_bound_sector_adapter_and_statement_contract_are_enforced() -> Result<()> {
    assert_eq!(journal_bound(0, 512)?, 2048);
    assert_eq!(journal_bound(10, 4096)?, 10 * (4096 + 8 + 8192) + 16384);
    assert!(journal_bound(u64::MAX, 65536).is_err());
    assert!(journal_bound(2, 513).is_err());
    let fixture = Fixture::new()?;
    let mut connection = database::open_writer(
        &fixture.store.directory().join("current.sqlite3"),
        CAPACITY,
        false,
    )?;
    let sector = database::effective_sector(&mut connection)?;
    assert!(sector.is_power_of_two() && (32..=65536).contains(&sector));
    let mode: String = connection.pragma_query_value(None, "journal_mode", |r| r.get(0))?;
    let sync: u32 = connection.pragma_query_value(None, "synchronous", |r| r.get(0))?;
    assert_eq!(mode, "delete");
    assert_eq!(sync, 3);
    database::restrict(&connection)?;
    for sql in [
        "SAVEPOINT forbidden",
        "ATTACH ':memory:' AS other",
        "PRAGMA journal_mode=OFF",
        "CREATE TEMP TABLE forbidden(a)",
        "CREATE TRIGGER forbidden AFTER UPDATE ON current_state BEGIN SELECT 1; END",
    ] {
        assert!(connection.execute_batch(sql).is_err(), "{sql}");
    }
    for sql in [
        "EXPLAIN UPDATE OR ROLLBACK current_state SET phase='applying' WHERE id=1",
        "EXPLAIN INSERT OR ROLLBACK INTO current_pending_inputs(path,metadata) VALUES('test',x'00')",
    ] {
        let mut statement = connection.prepare(sql)?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let opcode: String = row.get(1)?;
            let p1: i64 = row.get(2)?;
            let p2: i64 = row.get(3)?;
            assert!(
                !((opcode == "Halt" || opcode == "HaltIfNull") && p1 != 0 && p2 == 2),
                "statement contains ABORT conflict path"
            );
        }
    }
    connection.execute_batch(
        "BEGIN; UPDATE OR ROLLBACK current_state SET phase='prepared' WHERE id=1;",
    )?;
    assert!(
        connection
            .execute(
                "INSERT OR ROLLBACK INTO current_state(id,phase,head) VALUES(1,'ready',x'00')",
                []
            )
            .is_err()
    );
    assert!(connection.is_autocommit());
    assert_eq!(
        connection.query_row("SELECT phase FROM current_state", [], |r| r
            .get::<_, String>(0))?,
        "ready"
    );
    Ok(())
}

struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn current_child_process() -> Result<()> {
    use std::io::{Read, Write};
    let Some(directory) = std::env::var_os("AIRK_CURRENT_CHILD_DIRECTORY") else {
        return Ok(());
    };
    let scope: CurrentScope = serde_json::from_str(&std::env::var("AIRK_CURRENT_CHILD_SCOPE")?)?;
    let read = FileStore::new(directory).current_read(&scope)?;
    read.token()?;
    println!("airk-current-reader-ready");
    std::io::stdout().flush()?;
    let mut byte = [0u8];
    let _ = std::io::stdin().read(&mut byte)?;
    Ok(())
}

#[test]
fn plain_interrupted_publication_child() -> Result<()> {
    use std::io::{Read, Write};

    let Some(directory) = std::env::var_os("AIRK_PLAIN_INTERRUPTED_PUBLICATION") else {
        return Ok(());
    };
    let store = FileStore::new(directory);
    let _lock = store.lock()?;
    let mut database =
        rusqlite::Connection::open(store.directory().join(crate::index::DATABASE_FILE))?;
    database.execute_batch("PRAGMA cache_size=-128; PRAGMA cache_spill=ON;")?;
    let transaction = database.transaction()?;
    assert_eq!(
        transaction.execute(
            "UPDATE resources SET body=zeroblob(1048576) WHERE key='crash-fixture/initial'",
            []
        )?,
        1
    );
    println!("airk-uncommitted-wal-ready");
    std::io::stdout().flush()?;
    let mut input = [0];
    let _ = std::io::stdin().read(&mut input)?;
    // The parent terminates this test process when the uncommitted WAL is ready.
    anyhow::bail!("interrupt fixture unexpectedly returned from its barrier")
}

#[test]
fn interrupted_plain_wal_rolls_back_and_large_publication_preserves_pinned_snapshot() -> Result<()>
{
    use plain_writer::{PlainPublication, PlainResource};
    use std::io::BufRead;
    const RESOURCE_COUNT: usize = 768;
    const RESOURCE_BYTES: usize = 96 << 10;

    let fixture = Fixture::plain()?;
    let start = {
        let lock = fixture.store.lock()?;
        fixture
            .store
            .plain_writer(&lock)?
            .publish(PlainPublication {
                changes: vec![],
                resources: vec![PlainResource {
                    key: "crash-fixture/initial".into(),
                    body: Some(b"published before crash".to_vec()),
                }],
                configuration: None,
                recount: false,
            })?
            .token
    };
    let pinned = fixture.store.current_read(&fixture.scope)?;
    let mut child = ChildGuard(
        Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "current::tests::plain_interrupted_publication_child",
                "--nocapture",
            ])
            .env(
                "AIRK_PLAIN_INTERRUPTED_PUBLICATION",
                fixture.store.directory(),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?,
    );
    let (ready, wait) = std::sync::mpsc::channel();
    let output = child.0.stdout.take().context("child output missing")?;
    let drain = std::thread::spawn(move || {
        for line in std::io::BufReader::new(output)
            .lines()
            .map_while(std::result::Result::ok)
        {
            if line == "airk-uncommitted-wal-ready" {
                let _ = ready.send(());
            }
        }
    });
    wait.recv_timeout(Duration::from_secs(20))?;
    let wal = fixture
        .store
        .directory()
        .join(format!("{}-wal", crate::index::DATABASE_FILE));
    assert!(
        fs::metadata(&wal)?.len() > 32,
        "child did not spill uncommitted WAL frames"
    );
    assert_eq!(pinned.token()?, start);
    assert_eq!(
        pinned.resource_body("crash-fixture/initial")?.as_deref(),
        Some(b"published before crash".as_slice())
    );
    drop(child);
    drain.join().unwrap();
    let recovered = fixture.store.current_read(&fixture.scope)?;
    assert_eq!(recovered.token()?, start);
    assert_eq!(
        recovered.resource_body("crash-fixture/initial")?.as_deref(),
        Some(b"published before crash".as_slice())
    );
    drop(recovered);

    let resources = (0..RESOURCE_COUNT)
        .map(|n| PlainResource {
            key: format!("crash-fixture/{n:04}"),
            body: Some(vec![(n % 251) as u8; RESOURCE_BYTES]),
        })
        .collect();
    let lock = fixture.store.lock()?;
    let final_token = fixture
        .store
        .plain_writer(&lock)?
        .publish(PlainPublication {
            changes: vec![],
            resources,
            configuration: None,
            recount: false,
        })?
        .token;
    assert_eq!(final_token.sequence, start.sequence + 1);
    assert!(fs::metadata(wal)?.len() > 64 << 20);
    assert_eq!(pinned.token()?, start);
    assert!(pinned.resource_body("crash-fixture/0000")?.is_none());
    let fresh = fixture.store.current_read(&fixture.scope)?;
    assert_eq!(fresh.token()?, final_token);
    for n in 0..RESOURCE_COUNT {
        assert_eq!(
            fresh.resource_body(&format!("crash-fixture/{n:04}"))?,
            Some(vec![(n % 251) as u8; RESOURCE_BYTES])
        );
    }
    Ok(())
}

#[test]
fn process_death_releases_plain_reader_gate_without_changing_publication() -> Result<()> {
    use std::io::BufRead;
    let fixture = Fixture::plain()?;
    let token = fixture.store.current_read(&fixture.scope)?.token()?;
    let mut child = ChildGuard(
        Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "current::tests::current_child_process",
                "--nocapture",
            ])
            .env("AIRK_CURRENT_CHILD_DIRECTORY", fixture.store.directory())
            .env(
                "AIRK_CURRENT_CHILD_SCOPE",
                serde_json::to_string(&fixture.scope)?,
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?,
    );
    let (ready, wait) = std::sync::mpsc::channel();
    let output = child.0.stdout.take().context("child output missing")?;
    let drain = std::thread::spawn(move || {
        for line in std::io::BufReader::new(output)
            .lines()
            .map_while(std::result::Result::ok)
        {
            if line == "airk-current-reader-ready" {
                let _ = ready.send(());
            }
        }
    });
    wait.recv_timeout(Duration::from_secs(20))?;
    let lock = fixture.store.lock()?;
    let error = fixture
        .store
        .current_deletion_gate(&lock)
        .err()
        .context("live reader did not pin its collection")?;
    assert!(error.is::<CurrentGateContention>());
    drop(child);
    drain.join().unwrap();
    drop(fixture.store.current_deletion_gate(&lock)?);
    assert_eq!(fixture.store.current_read(&fixture.scope)?.token()?, token);
    Ok(())
}

#[test]
fn oversized_recovery_journal_is_rejected_before_database_open() -> Result<()> {
    let fixture = Fixture::new()?;
    let writer = fixture.store.lock()?;
    let _grant = fixture.quota.reserve_current(
        &writer,
        crate::quota::CurrentGrantScope {
            collection: fixture.scope.collection.clone(),
            incarnation: fixture.scope.incarnation,
            transaction: Sha256Digest::from_bytes([99; 32]),
        },
        1024,
    )?;
    let before = fs::read(fixture.store.directory().join("current.sqlite3"))?;
    fs::write(
        fixture.store.directory().join("current.sqlite3-journal"),
        vec![0u8; 1025],
    )?;
    let error = fixture
        .store
        .current_write(&writer, &fixture.quota, &fixture.scope, CAPACITY)
        .err()
        .context("expected recovery capacity failure")?;
    assert!(
        error
            .to_string()
            .contains("journal exceeds durable allowance")
    );
    assert_eq!(
        before,
        fs::read(fixture.store.directory().join("current.sqlite3"))?
    );
    Ok(())
}

mod native_projection_tests;

mod query_projection_tests;
