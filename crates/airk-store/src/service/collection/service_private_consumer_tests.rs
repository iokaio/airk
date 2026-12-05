// SPDX-License-Identifier: Apache-2.0
//! Bounded evidence reads and request deadlines on an actual plain snapshot.
use super::*;

#[test]
fn interleaved_plain_fact_paths_authenticate_authoritative_analysis_once_per_request() -> Result<()>
{
    use crate::current::analysis::{AnalysisEvidence, analysis_read_count};
    use airk_core::{FactQuery, discovery::DiscoveryOptions};
    let (_temporary, _collection, _registry, _bound, _lease, store, scope) = integrity_fixture()?;
    let lock = store.lock()?;
    let seed = projection_fixture_artifact(&store, &scope, Vec::new())?;
    let mut sources = std::collections::BTreeMap::new();
    for index in 0..8 {
        let mut compact = seed.clone();
        compact.path = format!("path{index}.txt");
        sources.insert(compact.path.clone(), compact.content_hash.clone());
        publish_audit_input(
            &store,
            &lock,
            &scope,
            crate::current::CapturedInput::new(compact),
        )?;
    }
    let read = store.current_read(&scope)?;
    let configuration = read.collection_state()?.context("configuration missing")?;
    drop(read);
    let evidence = AnalysisEvidence {
        manifest: airk_core::AnalysisManifest {
            version: 1,
            root: scope.root.clone(),
            collection: scope.collection.clone(),
            extractor_version: configuration.configuration.extractor_version,
            source_hashes: sources.clone(),
            build_inputs: Default::default(),
            producer: "interleaved-fixture".into(),
            producer_version: "1".into(),
            index_sha256: None,
        },
        facts: (0..600)
            .map(|ordinal| {
                let path = format!("path{}.txt", ordinal % 8);
                airk_core::FactHit {
                    candidate: false,
                    continuity_key: None,
                    name: format!("imported_{ordinal:04}"),
                    kind: "heading".into(),
                    syntax_kind: "heading".into(),
                    language: "text".into(),
                    citation: airk_core::Citation {
                        content_hash: sources[&path].clone(),
                        path,
                        start_line: 1,
                        end_line: 1,
                        location: airk_core::DocumentLocation::Lines { start: 1, end: 1 },
                    },
                    document: None,
                    code: None,
                }
            })
            .collect(),
        relationships: (0..3)
            .map(|n| {
                let path = format!("path{n}.txt");
                airk_core::RelationshipHit {
                    source: format!("node{n}"),
                    target: format!("node{}", n + 1),
                    kind: "reference".into(),
                    resolution: "provider_asserted".into(),
                    basis: airk_core::EvidenceBasis::Imported,
                    producer: "interleaved-fixture".into(),
                    producer_version: "1".into(),
                    citation: airk_core::Citation {
                        content_hash: sources[&path].clone(),
                        path,
                        start_line: 1,
                        end_line: 1,
                        location: airk_core::DocumentLocation::Lines { start: 1, end: 1 },
                    },
                }
            })
            .collect(),
    };
    store.plain_writer(&lock)?.publish(PlainPublication {
        changes: vec![],
        resources: vec![PlainResource {
            key: "analysis".into(),
            body: Some(evidence.canonical_bytes()?),
        }],
        configuration: None,
        recount: false,
    })?;
    drop(lock);

    let clock = crate::current::clock::ManualClock::new();
    for (compact, minimal, max_bytes) in [
        (false, false, 65_536),
        (true, false, 1_700),
        (false, true, 3_500),
    ] {
        let read = store.current_read_with_clock(&scope, clock.clone())?;
        assert!(!read.private_query_eligible()?);
        let query = FactQuery {
            path_prefix: "path".into(),
            path_exact: false,
            limit: 100,
            max_bytes,
            name: None,
            kind: None,
            language: None,
            exact_name: false,
            document_only: false,
        };
        let mut options = DiscoveryOptions {
            compact,
            minimal,
            cursor: None,
        };
        let mut names = Vec::new();
        let mut cursors = std::collections::HashSet::new();
        loop {
            let before = analysis_read_count();
            let page = read.native_facts_page(&store, &query, false, &options)?;
            assert_eq!(analysis_read_count() - before, 1);
            assert!(page.page.record_bytes.context("fact output byte count")? <= max_bytes);
            let items: Vec<_> = if let Some(page) = page.minimal {
                page.items.into_iter().map(|row| row.name).collect()
            } else if compact {
                page.outline.into_iter().map(|row| row.name).collect()
            } else {
                for row in &page.facts {
                    assert_eq!(row.citation.content_hash, sources[&row.citation.path]);
                }
                page.facts.into_iter().map(|row| row.name).collect()
            };
            assert!(!items.is_empty() && items.len() <= 100);
            names.extend(items);
            let Some(next) = page.page.cursor else {
                assert!(!page.truncated);
                break;
            };
            assert!(page.truncated && cursors.insert(next.clone()));
            assert!(names.len() < 600);
            options.cursor = Some(next);
        }
        let expected: Vec<_> = (0..8)
            .flat_map(|path| (path..600).step_by(8))
            .map(|ordinal| format!("imported_{ordinal:04}"))
            .collect();
        assert_eq!(names, expected);
    }
    let read = store.current_read_with_clock(&scope, clock)?;
    let mut query = airk_core::RelationshipQuery {
        symbol: "node0".into(),
        direction: "outgoing".into(),
        kind: Some("reference".into()),
        path_prefix: String::new(),
        hops: 3,
        limit: 17,
        max_bytes: 65_536,
    };
    let chain = read.native_relationships(&store, &query)?;
    assert_eq!(
        serde_json::to_value(&chain.relationships)?,
        serde_json::to_value(&evidence.relationships)?
    );
    query.hops = 1;
    assert_eq!(
        serde_json::to_value(read.native_relationships(&store, &query)?.relationships)?,
        serde_json::to_value(&evidence.relationships[..1])?
    );
    query.hops = 3;
    query.direction = "incoming".into();
    query.symbol = "node3".into();
    let reverse: Vec<_> = evidence.relationships.iter().rev().collect();
    assert_eq!(
        serde_json::to_value(read.native_relationships(&store, &query)?.relationships)?,
        serde_json::to_value(reverse)?
    );
    query.path_prefix = "other/".into();
    assert!(
        read.native_relationships(&store, &query)?
            .relationships
            .is_empty()
    );
    query.path_prefix.clear();
    query.max_bytes = 1;
    let refused = read.native_relationships(&store, &query)?;
    assert!(refused.truncated && refused.relationships.is_empty());
    assert!(
        refused
            .truncation_reasons
            .contains(&airk_core::code::RelationshipTruncationReason::ReplyBytes)
    );
    Ok(())
}

#[test]
fn request_deadline_follows_the_injected_clock() -> Result<()> {
    let (_temporary, _collection, registry, _bound, lease, store, scope) = integrity_fixture()?;
    let clock = crate::current::clock::ManualClock::new();
    let read = store.current_read_with_clock(&scope, clock.clone())?;
    let revision = read.token()?;
    read.query_projection_version()?;
    clock.advance(std::time::Duration::from_secs(119));
    read.query_projection_version()?;
    clock.advance(std::time::Duration::from_secs(1));
    let error = read
        .query_projection_version()
        .expect_err("a reader past its 120 s request deadline must refuse");
    assert!(
        error
            .downcast_ref::<crate::current::CurrentRequestExpired>()
            .is_some(),
        "{error:#}"
    );
    assert!(
        read.token()
            .unwrap_err()
            .is::<crate::current::CurrentRequestExpired>()
    );
    let next = store.current_read_with_clock(&scope, clock)?;
    assert_eq!(next.token()?, revision);
    next.query_projection_version()?;
    assert!(registry.recorded_integrity_damage(&lease)?.is_empty());
    Ok(())
}
