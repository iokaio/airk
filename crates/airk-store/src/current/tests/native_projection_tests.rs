// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    changes::{FileStamps, FileState},
    publication::InventoryFile,
};
fn fact(name: &str, id: u32) -> airk_core::extraction::LocalFact {
    airk_core::extraction::LocalFact {
        id,
        owner: None,
        kind: "heading".into(),
        name: name.into(),
        span: airk_core::extraction::LocalSpan { start: 0, end: 4 },
        syntax_kind: "heading".into(),
        start_line: 1,
        end_line: 1,
        location: airk_core::DocumentLocation::Lines { start: 1, end: 1 },
        document: None,
        code: None,
        region: None,
        attributes: Default::default(),
    }
}
pub(super) fn inventory(
    fixture: &Fixture,
    input: &CapturedInput,
    sequence: u64,
) -> Result<InventoryFile> {
    let artifact = &input.artifact;
    let retained = artifact.retained.as_ref().unwrap();
    let digest = Sha256::digest(artifact.path.as_bytes());
    let mut id = [0; 16];
    id.copy_from_slice(&digest[..16]);
    Ok(InventoryFile {
        continuity: Vec::new(),
        continuity_coverage: Default::default(),
        state: FileState {
            artifact_id: airk_core::identity::ArtifactId::from_bytes(id),
            stamps: FileStamps {
                first_generation: 1,
                path_generation: sequence,
                content_generation: sequence,
                evidence_generation: sequence,
            },
            source_hash: artifact.content_hash.parse()?,
            profile_id: retained.profile.as_ref().unwrap().identity()?,
            payload_digest: retained.object.parse()?,
            evidence_digest: Sha256Digest::from_bytes([49; 32]),
            root: fixture.scope.root.clone(),
            path: artifact.path.clone(),
        },
        source_bytes: artifact.bytes,
        payload_bytes: retained.object_bytes,
        extracted_bytes: retained.extracted_bytes,
        chunks: retained.chunks,
        indexed_lines: 1,
        facts: retained.facts,
        raw_source: true,
        language: artifact.language.clone(),
        extraction_method: artifact.extraction_method.clone(),
        parse_status: artifact.parse_status.clone(),
    })
}
#[test]
fn scoped_native_written_code_preserves_complete_fact_payloads() -> Result<()> {
    use airk_core::{
        CodeSpan, EvidenceBasis,
        extraction::{LocalCodeEvidence, LocalSyntaxId},
        index_catalog::PathScope,
        scoped_reads::{CompiledPathAtom, CompiledReadScope, CompiledSourceAtom},
    };
    let fixture = Fixture::plain()?;
    let mut local = fact("call", 0);
    local.kind = "call".into();
    local.syntax_kind = "call".into();
    local.code = Some(LocalCodeEvidence {
        fingerprints: None,
        syntax_id: LocalSyntaxId(1),
        owner_id: None,
        qualified_name: "call".into(),
        scope: vec![],
        signature: None,
        span: Some(CodeSpan {
            start_byte: 0,
            end_byte: 4,
        }),
        signature_span: None,
        parameters: None,
        return_type: None,
        modifiers: vec![],
        documentation: None,
        target: Some("call".into()),
        basis: EvidenceBasis::Syntax,
        producer: "original-native-fixture".into(),
        producer_version: "1".into(),
        coverage: "Written native syntax fixture".into(),
        details_truncated: false,
    });
    let input = retained_input_with_facts(&fixture, "one.txt", "call", vec![local])?;
    let captured = fixture.store.plain_read()?.captured(&input.artifact)?;
    plain_writer::stage_payload(serde_json::to_vec(&captured.payload)?)?;
    let native = captured.artifact;
    fixture.publish_plain("one.txt", Some(&input))?;
    let expected = super::super::discovery::fact_hit(&native, &native.facts[0]);
    let read = fixture.store.current_read(&fixture.scope)?;
    read.attach_read_scope(std::sync::Arc::new(CompiledReadScope {
        exclude: Vec::new(),
        source_exclude: Vec::new(),
        withheld: Vec::new(),
        source_withheld: Vec::new(),
        fingerprint: Sha256Digest::from_bytes([7; 32]),
        atoms: vec![CompiledPathAtom {
            stops: Vec::new(),
            kind: PathScope::Exact,
            path: "one.txt".into(),
        }],
        source_atoms: vec![CompiledSourceAtom {
            stops: Vec::new(),
            original_root: fixture.scope.root.clone(),
            kind: PathScope::Exact,
            path: "one.txt".into(),
        }],
        external_aliases: vec![],
    }))?;
    assert!(read.restricts_paths());
    assert!(
        read.native_fact_projection(&fixture.store, "one.txt")?
            .is_none()
    );
    let query = airk_core::FactQuery {
        path_prefix: "one.txt".into(),
        name: None,
        kind: None,
        language: None,
        exact_name: false,
        limit: 10,
        max_bytes: 65536,
        path_exact: true,
        document_only: false,
    };
    let result = read.native_facts_page(&fixture.store, &query, false, &Default::default())?;
    assert_eq!(
        serde_json::to_value(&result.facts)?,
        serde_json::to_value(vec![expected])?
    );
    Ok(())
}
#[test]
fn source_line_witness_streams_utf8_boundaries_raw_and_compressed_without_source_copy() -> Result<()>
{
    let fixture = Fixture::new()?;
    let text = format!(
        "{}雪\r\n{}\ntail",
        "a".repeat((1 << 20) - 1),
        "β".repeat(1000)
    );
    let input = retained_input_with_facts_budget(&fixture, "utf8.txt", &text, Vec::new(), 8 << 20)?;
    let expected = text.split_inclusive('\n').count();
    assert_eq!(
        fixture
            .store
            .verify_retained_source_utf8_lines(&input.artifact)?,
        expected
    );
    let retrieval = fixture.store.load_retrieval_artifact(&input.artifact)?;
    let reservation = fixture.quota.reserve(&fixture.scope.collection, 8 << 20)?;
    let encoded = fixture.store.retain_payload_encoded(
        &retrieval.artifact,
        &retrieval.payload,
        &retrieval.profile,
        Some(text.as_bytes()),
        Some(&reservation),
        airk_core::compression::CompressionMode::Space,
    )?;
    assert!(encoded.retained.as_ref().unwrap().source_encoding.is_some());
    assert_eq!(
        fixture.store.verify_retained_source_utf8_lines(&encoded)?,
        expected
    );
    let raw = fixture
        .store
        .directory()
        .join("objects/sources")
        .join(&input.artifact.content_hash);
    let mut corrupt = text.as_bytes().to_vec();
    corrupt[0] = 0xff;
    fs::write(&raw, &corrupt)?;
    let error = fixture
        .store
        .verify_retained_source_utf8_lines(&input.artifact)
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("digest mismatch"),
        "UTF-8 error masked failed source identity"
    );
    fs::write(raw, text.as_bytes())?;
    Ok(())
}

#[test]
fn plain_maximum_fact_inventory_preserves_bounded_order_and_exact_counts() -> Result<()> {
    use airk_core::{FactQuery, discovery::DiscoveryOptions};

    let fixture = Fixture::plain()?;
    let facts = (0_u32..10_000)
        .map(|id| fact(&format!("name_{id:04}"), id))
        .collect();
    let input = retained_input_with_facts_budget(&fixture, "max.txt", "body", facts, 32 << 20)?;
    let token = fixture.publish_plain("max.txt", Some(&input))?.token;
    let read = fixture.store.current_read(&fixture.scope)?;
    let totals = read
        .collection_state()?
        .context("fixture collection counts")?
        .counts;
    assert_eq!((totals.files, totals.facts), (1, 10_000));
    let query = FactQuery {
        path_prefix: "max.txt".into(),
        path_exact: true,
        name: None,
        kind: None,
        language: None,
        exact_name: false,
        limit: 100,
        max_bytes: 65_536,
        document_only: false,
    };
    let mut options = DiscoveryOptions {
        compact: true,
        ..Default::default()
    };
    let mut observed = 0;
    let mut pages = 0usize;
    loop {
        let page = read.native_facts_page(&fixture.store, &query, false, &options)?;
        assert_eq!(page.revision, token);
        assert!((1..=100).contains(&page.outline.len()));
        assert!(page.page.record_bytes.context("outline byte charge")? <= query.max_bytes);
        for row in page.outline {
            assert_eq!(row.name, format!("name_{observed:04}"));
            observed += 1;
        }
        pages += 1;
        if let Some(cursor) = page.page.cursor {
            assert!(page.truncated && observed < 10_000);
            assert_ne!(Some(&cursor), options.cursor.as_ref());
            options.cursor = Some(cursor);
        } else {
            assert!(!page.truncated);
            break;
        }
    }
    assert_eq!(observed, 10_000);
    assert_eq!(pages, 10_000_usize.div_ceil(100));
    Ok(())
}

#[test]
fn plain_refuses_legacy_manifest_and_merkle_index() -> Result<()> {
    let fixture = Fixture::plain()?;
    let input = retained_input_with_facts(&fixture, "literal.txt", "body", vec![fact("fact", 0)])?;
    let token = fixture.publish_plain("literal.txt", Some(&input))?.token;
    let read = fixture.store.current_read(&fixture.scope)?;
    assert_eq!(
        read.lexical_manifest().unwrap_err().to_string(),
        "the plain index has no lexical manifest"
    );
    let error = read
        .map_get(map::MapDomain::Posting, b"literal.txt")
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("are not stored as map values in the plain index")
    );
    assert!(
        read.native_fact_projection(&fixture.store, "literal.txt")?
            .is_none()
    );
    assert!(
        read.native_edge_projection(&fixture.store, "literal.txt")?
            .is_none()
    );
    assert!(
        read.text_range_projection(&fixture.store, "literal.txt")?
            .is_none()
    );
    assert!(
        read.native_line_projection(&fixture.store, "literal.txt")?
            .is_none()
    );
    assert!(read.imported_projection(&fixture.store)?.is_none());
    assert_eq!(read.token()?, token);
    assert_eq!(
        read.artifact("literal.txt")?
            .context("plain artifact missing")?
            .content_hash,
        input.artifact.content_hash
    );
    Ok(())
}

fn stored_totals(directory: &std::path::Path) -> Result<(u64, u64)> {
    let mut files = 0u64;
    let mut bytes = 0u64;
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        let metadata = fs::symlink_metadata(&path)?;
        ensure!(!metadata.file_type().is_symlink(), "linked fixture storage");
        if metadata.is_dir() {
            let (child_files, child_bytes) = stored_totals(&path)?;
            files += child_files;
            bytes += child_bytes;
        } else if metadata.is_file() {
            files += 1;
            bytes += metadata.len();
        }
    }
    Ok((files, bytes))
}
#[test]
fn manifest_bound_covers_one_leaf_per_supported_fact_with_encoded_descriptors() -> Result<()> {
    use super::native_projection::{MAX_MANIFEST_BYTES, NativeFactHeader, NativeFactPageRef};
    let digest = Sha256Digest::from_bytes([255; 32]);
    let resource = resources::ResourceReference {
        digest,
        bytes: resources::MAX_RESOURCE_BYTES,
        encoding: Some(airk_core::compression::EncodedObject {
            version: 1,
            logical_digest: digest.to_string(),
            stored_digest: digest.to_string(),
            stored_bytes: u64::MAX,
            index_digest: digest.to_string(),
        }),
        projection: None,
    };
    // This intentionally overstates valid aggregate byte counters and path escape
    // expansion, while covering the producer's maximum distinct leaf references.
    let manifest = NativeFactHeader {
        version: 1,
        path: "\u{0001}".repeat(8192),
        source: digest,
        payload: digest,
        file_metadata: digest,
        profile: digest,
        facts: 10_000,
        pages: (0..10_000)
            .map(|start| NativeFactPageRef {
                start,
                rows: 1,
                resource: resource.clone(),
            })
            .collect(),
        rank_by_ordinal: (0..10_000).collect(),
        row_encoded_bytes: u64::MAX,
        leaf_encoded_bytes: u64::MAX,
        leaf_stored_bytes: u64::MAX,
    };
    let bytes = serde_json::to_vec(&manifest)?.len();
    assert!(bytes <= MAX_MANIFEST_BYTES, "manifest bytes={bytes}");
    eprintln!("native_projection_manifest_bound: facts=10000 leaves=10000 encoded_bytes={bytes}");
    Ok(())
}

#[test]
fn compressed_resources_refuse_decoded_size_above_the_selected_reference() -> Result<()> {
    let fixture = Fixture::new()?;
    let reservation = fixture.quota.reserve(&fixture.scope.collection, 2 << 20)?;
    let bytes = vec![b'x'; 1 << 20];
    let mut reference = fixture.store.retain_current_resource_encoded_counted(
        &bytes,
        &reservation,
        airk_core::compression::CompressionMode::Space,
        None,
    )?;
    assert!(reference.encoding.is_some());
    reference.bytes = 1;
    let error = fixture.store.read_current_resource(&reference).unwrap_err();
    assert!(
        format!("{error:#}").contains("decoded bound mismatch"),
        "{error:#}"
    );
    Ok(())
}

#[test]
fn optional_text_metadata_refusal_preserves_valid_overlapping_authoritative_chunks() -> Result<()> {
    let fixture = Fixture::new()?;
    let seed = retained_input_at(&fixture, "overlap.txt", "body")?;
    let mut retrieval = fixture.store.load_retrieval_artifact(&seed.artifact)?;
    retrieval.payload.chunks = vec![retrieval.payload.chunks[0].clone(); 100_000];
    retrieval.payload.validate()?;
    let artifact = airk_core::binding::bind_payload(
        &retrieval.payload,
        &retrieval.profile,
        airk_core::binding::ArtifactBinding {
            path: "overlap.txt",
            source_hash: seed.artifact.content_hash.parse()?,
            source_bytes: 4,
        },
    )?;
    let reservation = fixture.quota.reserve(&fixture.scope.collection, 64 << 20)?;
    let compact = fixture.store.retain_payload_with_budget(
        &artifact,
        &retrieval.payload,
        &retrieval.profile,
        Some(b"body"),
        Some(&reservation),
    )?;
    let full = fixture.store.load_projection_artifact(&compact)?;
    let before = stored_totals(fixture.store.directory())?;
    let error = fixture
        .store
        .prepare_text_ranges(&full, airk_core::compression::CompressionMode::Off)
        .err()
        .context("optional text metadata did not decline oversized representation")?;
    assert!(error.is::<native_projection::ProjectionPreparationLimit>());
    assert_eq!(
        stored_totals(fixture.store.directory())?,
        before,
        "optional preparation wrote resources before admission"
    );
    assert_eq!(fixture.store.load_retained(&compact)?.chunks.len(), 100_000);
    assert_eq!(fixture.store.read_retained_source(&compact)?, b"body");
    Ok(())
}

#[test]
fn plain_retained_document_chunks_preserve_overlap_and_original_locations() -> Result<()> {
    use airk_core::{
        DocumentLocation as L,
        extraction::{LocalChunk, LocalSpan},
        location::{ByteSpan, RegionLocation},
    };
    let locations = [
        L::Block { number: 2 },
        L::Slide { number: 3 },
        L::TableRow { table: 4, row: 5 },
        L::WorksheetRow {
            sheet: "Original sheet".into(),
            row: 6,
        },
        L::Mapped {
            region: RegionLocation::Embedded {
                region_id: "decoded-region".into(),
                local_span: ByteSpan { start: 0, end: 4 },
                original_spans: vec![ByteSpan { start: 1, end: 5 }],
            },
        },
    ];
    for location in locations {
        let fixture = Fixture::plain()?;
        let text = "first\nshared\nlast🦀\nnext\n";
        let seed = retained_input_at(&fixture, "document.txt", text)?;
        let plain = fixture.store.plain_read()?;
        let captured = plain.captured(&seed.artifact)?;
        drop(plain);
        let mut retrieval = captured;
        let profile = seed
            .artifact
            .retained
            .as_ref()
            .and_then(|retained| retained.profile.as_ref())
            .context("fixture extraction profile missing")?;
        retrieval.payload.extraction_method = "document-range-fixture".into();
        retrieval.payload.chunks = vec![
            LocalChunk {
                span: LocalSpan { start: 0, end: 13 },
                start_line: 1,
                end_line: 2,
                location: location.clone(),
                region: None,
            },
            LocalChunk {
                span: LocalSpan { start: 6, end: 22 },
                start_line: 2,
                end_line: 3,
                location: location.clone(),
                region: None,
            },
            LocalChunk {
                span: LocalSpan {
                    start: 22,
                    end: text.len(),
                },
                start_line: 4,
                end_line: 4,
                location: L::Slide { number: 99 },
                region: None,
            },
        ];
        let artifact = airk_core::binding::bind_payload(
            &retrieval.payload,
            profile,
            airk_core::binding::ArtifactBinding {
                path: "document.txt",
                source_hash: seed.artifact.content_hash.parse()?,
                source_bytes: text.len(),
            },
        )?;
        let reservation = fixture.quota.reserve(&fixture.scope.collection, 2 << 20)?;
        let compact = fixture.store.retain_payload_with_budget(
            &artifact,
            &retrieval.payload,
            profile,
            None,
            Some(&reservation),
        )?;
        let input = CapturedInput::new(compact);
        fixture.publish_plain("document.txt", Some(&input))?;
        let read = fixture.store.current_read(&fixture.scope)?;
        let compact = read
            .artifact("document.txt")?
            .context("indexed document missing")?;
        let bound = read.load_retained(&compact)?;
        assert_eq!(bound.chunks.len(), 3);
        assert_eq!(bound.chunks[0].text, "first\nshared\n");
        assert_eq!(bound.chunks[1].text, "shared\nlast🦀\n");
        assert_eq!(bound.chunks[2].text, "next\n");
        assert_eq!(bound.chunks[0].location, location);
        assert_eq!(bound.chunks[1].location, location);
        assert_eq!(bound.chunks[2].location, L::Slide { number: 99 });
        assert_eq!(
            (bound.chunks[0].start_line, bound.chunks[0].end_line),
            (1, 2)
        );
        assert_eq!(
            (bound.chunks[1].start_line, bound.chunks[1].end_line),
            (2, 3)
        );
        assert_eq!(
            (bound.chunks[2].start_line, bound.chunks[2].end_line),
            (4, 4)
        );
        assert!(!read.retained_source_available(&compact));
        assert!(
            read.text_range_projection(&fixture.store, "document.txt")?
                .is_none()
        );
        drop(read);
        let digest: Sha256Digest = compact
            .retained
            .context("document payload missing")?
            .object
            .parse()?;
        let db = rusqlite::Connection::open(
            fixture.store.directory().join(crate::index::DATABASE_FILE),
        )?;
        assert_eq!(
            db.execute(
                "UPDATE payloads SET body=zeroblob(length(body)) WHERE digest=?1",
                [digest.as_bytes().as_slice()]
            )?,
            1
        );
        let read = fixture.store.current_read(&fixture.scope)?;
        assert!(
            read.load_retained(
                &read
                    .artifact("document.txt")?
                    .context("damaged document record absent")?
            )
            .is_err()
        );
    }
    Ok(())
}

#[test]
fn audit_retry_witness_expires_on_publication_or_policy_change() -> Result<()> {
    let fixture = Fixture::plain()?;
    let one = retained_input_at(&fixture, "one.txt", "body")?;
    fixture.publish_plain("one.txt", Some(&one))?;
    let policy = Sha256Digest::from_bytes([83; 32]);
    let read = fixture.store.current_read(&fixture.scope)?;
    let file = read.file_audit_witness("one.txt", policy, 64 << 20)?;
    let imports = read.import_audit_witness(policy, 64 << 20)?;
    assert!(serde_json::to_vec(&file)?.len() < 1024);
    assert!(!read.audit_inputs_changed(&file, policy, 64 << 20)?);
    let two = retained_input_at(&fixture, "two.txt", "unrelated")?;
    fixture.publish_plain("two.txt", Some(&two))?;
    assert!(!read.audit_inputs_changed(&file, policy, 64 << 20)?);
    assert!(!read.audit_inputs_changed(&imports, policy, 64 << 20)?);
    let read = fixture.store.current_read(&fixture.scope)?;
    assert!(read.audit_inputs_changed(&file, policy, 64 << 20)?);
    assert!(read.audit_inputs_changed(&imports, policy, 64 << 20)?);
    assert!(read.audit_inputs_changed(&file, policy, 128 << 20)?);
    assert!(read.audit_inputs_changed(&file, Sha256Digest::from_bytes([84; 32]), 64 << 20)?);
    drop(read);
    let changed = retained_input_at(&fixture, "one.txt", "changed")?;
    fixture.publish_plain("one.txt", Some(&changed))?;
    let read = fixture.store.current_read(&fixture.scope)?;
    assert!(read.audit_inputs_changed(&file, policy, 64 << 20)?);
    assert!(read.audit_inputs_changed(&imports, policy, 64 << 20)?);
    Ok(())
}

#[test]
fn maximum_source_and_payload_fit_separate_existing_recovery_component_allowance() {
    use super::super::native_projection::{MAX_MANIFEST_BYTES, MAX_PHYSICAL_AUDIT_TURN_BYTES};
    // Format maxima, not allocated giant fixtures or a timing qualification.
    // A combined valid input can exceed the existing API ceiling; each staged
    // source/payload component must still fit it without reducing valid inputs.
    let maximum = MAX_PHYSICAL_AUDIT_TURN_BYTES;
    let source = airk_core::extraction::MAX_SOURCE_BYTES as u64
        + super::super::native_range::MAX_LINE_INDEX_BYTES as u64;
    let payload = airk_core::extraction::MAX_PAYLOAD_BYTES as u64
        + super::super::metadata::MAX_METADATA_BYTES as u64
        + MAX_MANIFEST_BYTES as u64
        + (1 << 20) // native edge root header
        + (64 << 20) // existing edge metadata summary maximum
        + super::super::text_range::MAX_HEADER as u64;
    assert!(source <= maximum);
    assert!(payload <= maximum);
    assert!(source + payload > maximum);
}

#[test]
fn retained_legacy_saved_chunks_are_preserved_and_refused_as_current() -> Result<()> {
    for source_available in [true, false] {
        let mut fixture = Fixture::empty()?;
        let lexical = lexical::LexicalManifest::empty()?;
        fixture.head.lexical_commit = lexical.digest()?;
        let writer = fixture.store.lock()?;
        let mut current =
            fixture
                .store
                .current_write(&writer, &fixture.quota, &fixture.scope, CAPACITY)?;
        current.initialize(fixture.head.clone())?;
        current.install_initial_lexical_manifest(
            &fixture.head.token()?,
            &lexical.canonical_bytes()?,
        )?;
        drop(current);
        drop(writer);
        let source = b"historical cobalt evidence";
        let artifact = airk_core::Artifact {
            path: "old.txt".into(),
            content_hash: format!("{:x}", Sha256::digest(source)),
            bytes: source.len(),
            chunks: vec![airk_core::Chunk {
                start_line: 1,
                end_line: 1,
                text: std::str::from_utf8(source)?.into(),
                location: airk_core::DocumentLocation::Lines { start: 1, end: 1 },
            }],
            language: "text".into(),
            extraction_method: "utf8".into(),
            parse_status: "original".into(),
            facts: vec![],
            retained: None,
        };
        let profile = airk_core::extraction::ExtractionProfile {
            contract_version: 1,
            adapter_id: "text".into(),
            adapter_version: "native-facts/7".into(),
            language: "text".into(),
            dialect: None,
            grammar_identity: None,
            mapping_version: 1,
            chunk_version: 1,
            options: Default::default(),
            configuration_inputs: Default::default(),
        };
        let origin = airk_core::legacy_adoption::LegacySavedOrigin {
            schema: 1,
            archive_inventory_sha256: Sha256Digest::from_bytes([82; 32]),
            original_root_sha256: Sha256Digest::from_bytes([83; 32]),
            original_path: artifact.path.clone(),
            source_available,
            profile_available: true,
        };
        let reservation = fixture.quota.reserve(&fixture.scope.collection, 1 << 20)?;
        let writer = fixture.store.lock()?;
        let compact = fixture.store.retain_legacy_artifact_owned(
            &writer,
            &artifact,
            source_available.then_some(source.as_slice()),
            Some(&profile),
            origin.clone(),
            &reservation,
        )?;
        drop(writer);
        assert!(
            fixture.store.load_retrieval_artifact(&compact).is_err(),
            "ordinary semantic reader must still refuse historical payloads"
        );
        let error = fixture
            .store
            .current_read(&fixture.scope)
            .err()
            .context("legacy Current format was admitted")?;
        assert!(error.is::<crate::index::IncompatibleIndex>(), "{error:#}");
        assert_eq!(
            serde_json::to_value(fixture.store.load_legacy_saved_artifact(&compact)?)?,
            serde_json::to_value(&artifact)?
        );
    }
    Ok(())
}
