// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::current::postings::Lookup;

fn checked_lookup_fixture() -> Result<(Fixture, Vec<String>)> {
    let fixture = Fixture::plain()?;
    let paths: Vec<_> = ["checkpoint-a.txt", "checkpoint-b.txt", "checkpoint-c.txt"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    for path in &paths {
        let input =
            retained_input_with_facts(&fixture, path, "body", vec![fact("Budget", "heading")])?;
        fixture.publish_plain(path, Some(&input))?;
    }
    Ok((fixture, paths))
}

fn lookup_interrupted() -> anyhow::Error {
    std::io::Error::new(
        std::io::ErrorKind::Interrupted,
        "posting checkpoint stopped",
    )
    .into()
}

#[test]
fn checked_path_lookup_stops_rejected_candidates_and_preserves_scope() -> Result<()> {
    let (fixture, paths) = checked_lookup_fixture()?;
    let read = fixture.store.current_read(&fixture.scope)?;
    let token = read.token()?;
    let selected = std::cell::Cell::new(0usize);
    let stopped = read
        .lookup_paths_filtered_checked(
            Lookup::Files,
            "",
            None,
            1,
            |_| {
                selected.set(selected.get() + 1);
                Ok(false)
            },
            || {
                if selected.get() > 0 {
                    Err(lookup_interrupted())
                } else {
                    Ok(())
                }
            },
        )
        .err()
        .context("rejected candidates bypassed checkpoint")?;
    assert_eq!(
        stopped
            .downcast_ref::<std::io::Error>()
            .map(std::io::Error::kind),
        Some(std::io::ErrorKind::Interrupted)
    );
    assert_eq!(
        selected.get(),
        1,
        "must stop before visiting the next candidate from the same page"
    );
    assert_eq!(read.token()?, token);
    let ordinary = read.lookup_paths_filtered(Lookup::Files, "", None, 1, |_| Ok(true))?;
    let checked =
        read.lookup_paths_filtered_checked(Lookup::Files, "", None, 1, |_| Ok(true), || Ok(()))?;
    assert_eq!(checked.paths, ordinary.paths);
    assert_eq!(checked.next_after, ordinary.next_after);
    read.attach_read_scope(std::sync::Arc::new(
        airk_core::scoped_reads::CompiledReadScope {
            exclude: Vec::new(),
            source_exclude: Vec::new(),
            withheld: Vec::new(),
            source_withheld: Vec::new(),
            fingerprint: Sha256Digest::from_bytes([93; 32]),
            atoms: vec![airk_core::scoped_reads::CompiledPathAtom {
                stops: Vec::new(),
                kind: airk_core::index_catalog::PathScope::Exact,
                path: paths[0].clone(),
            }],
            source_atoms: vec![],
            external_aliases: vec![],
        },
    ))?;
    let mut observed = Vec::new();
    let page = read.lookup_paths_filtered_checked(
        Lookup::Files,
        "",
        None,
        1,
        |path| {
            observed.push(path.to_owned());
            Ok(false)
        },
        || Ok(()),
    )?;
    assert!(page.paths.is_empty());
    assert_eq!(
        observed,
        [paths[0].clone()],
        "selection must not observe paths outside existing authority"
    );
    let excluded = fixture.store.current_read(&fixture.scope)?;
    excluded.attach_read_scope(std::sync::Arc::new(
        airk_core::scoped_reads::CompiledReadScope {
            exclude: Vec::new(),
            source_exclude: Vec::new(),
            withheld: Vec::new(),
            source_withheld: Vec::new(),
            fingerprint: Sha256Digest::from_bytes([94; 32]),
            atoms: vec![airk_core::scoped_reads::CompiledPathAtom {
                stops: Vec::new(),
                kind: airk_core::index_catalog::PathScope::Exact,
                path: "unselected.txt".into(),
            }],
            source_atoms: vec![],
            external_aliases: vec![],
        },
    ))?;
    let checks = std::cell::Cell::new(0usize);
    let selected = std::cell::Cell::new(0usize);
    // After the lookup starts, both scope-rejected candidates still reach a work check.
    let rejected_checkpoint = 3;
    let error = excluded
        .lookup_paths_filtered_checked(
            Lookup::Files,
            "",
            None,
            1,
            |_| {
                selected.set(selected.get() + 1);
                Ok(false)
            },
            || {
                checks.set(checks.get() + 1);
                if checks.get() == rejected_checkpoint {
                    Err(lookup_interrupted())
                } else {
                    Ok(())
                }
            },
        )
        .err()
        .context("scope-rejected lookup bypassed work checkpoint")?;
    assert_eq!(
        error
            .downcast_ref::<std::io::Error>()
            .map(std::io::Error::kind),
        Some(std::io::ErrorKind::Interrupted)
    );
    assert_eq!(selected.get(), 0);
    assert_eq!(checks.get(), rejected_checkpoint);
    Ok(())
}

#[test]
fn checked_path_lookup_checks_empty_and_final_validation() -> Result<()> {
    let empty = Fixture::plain()?;
    let read = empty.store.current_read(&empty.scope)?;
    let selected = std::cell::Cell::new(0usize);
    let error = read
        .lookup_paths_filtered_checked(
            Lookup::Files,
            "",
            None,
            1,
            |_| {
                selected.set(selected.get() + 1);
                Ok(true)
            },
            || Err(lookup_interrupted()),
        )
        .err()
        .context("already canceled empty lookup reported absence")?;
    assert_eq!(
        error
            .downcast_ref::<std::io::Error>()
            .map(std::io::Error::kind),
        Some(std::io::ErrorKind::Interrupted)
    );
    assert_eq!(selected.get(), 0);
    assert!(
        read.lookup_paths(Lookup::Files, "", None, 1)?
            .paths
            .is_empty()
    );
    drop(read);
    let (fixture, paths) = checked_lookup_fixture()?;
    let read = fixture.store.current_read(&fixture.scope)?;
    let selected = std::cell::Cell::new(0usize);
    // Cancellation becomes visible only after the final candidate is selected.
    let error = read
        .lookup_paths_filtered_checked(
            Lookup::Files,
            "",
            None,
            3,
            |_| {
                selected.set(selected.get() + 1);
                Ok(true)
            },
            || {
                if selected.get() == paths.len() {
                    Err(lookup_interrupted())
                } else {
                    Ok(())
                }
            },
        )
        .err()
        .context("final result validation ignored cancellation")?;
    assert_eq!(
        error
            .downcast_ref::<std::io::Error>()
            .map(std::io::Error::kind),
        Some(std::io::ErrorKind::Interrupted)
    );
    assert_eq!(selected.get(), paths.len());
    assert_eq!(
        read.lookup_paths(Lookup::Files, "", None, 8)?.paths.len(),
        paths.len()
    );
    Ok(())
}

fn fact(name: &str, kind: &str) -> airk_core::extraction::LocalFact {
    airk_core::extraction::LocalFact {
        id: 0,
        owner: None,
        kind: kind.into(),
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

pub(super) fn written_call(target: &str) -> airk_core::extraction::LocalFact {
    let mut value = fact(target, "call");
    value.code = Some(airk_core::extraction::LocalCodeEvidence {
        fingerprints: None,
        syntax_id: airk_core::extraction::LocalSyntaxId(0),
        owner_id: None,
        qualified_name: target.into(),
        scope: vec![],
        signature: None,
        span: None,
        signature_span: None,
        parameters: None,
        return_type: None,
        modifiers: vec![],
        documentation: None,
        target: Some(target.into()),
        basis: airk_core::EvidenceBasis::Syntax,
        producer: "test-native".into(),
        producer_version: "1".into(),
        coverage: "written syntax".into(),
        details_truncated: false,
    });
    value
}

#[test]
fn terminal_call_postings_preserve_exact_candidates_across_replacement() -> Result<()> {
    let fixture = Fixture::plain()?;
    let path = "one.txt";
    let first = retained_input_with_facts(
        &fixture,
        path,
        "body",
        vec![written_call("x.reclaim_objects")],
    )?;
    let token = fixture.publish_plain(path, Some(&first))?.token;
    let read = fixture.store.current_read(&fixture.scope)?;
    assert!(read.terminal_call_postings_complete()?);
    assert_eq!(
        read.lookup_paths(Lookup::FactName("reclaim_objects"), "", None, 10)?
            .paths,
        [path]
    );
    let mut q = query();
    q.exact_name = true;
    q.kind = Some("call".into());
    q.name = Some("reclaim_objects".into());
    let found = read.native_facts_page(&fixture.store, &q, true, &Default::default())?;
    assert_eq!(found.revision, token);
    assert_eq!(found.facts.len(), 1);
    assert_eq!(found.facts[0].name, "x.reclaim_objects");
    assert!(found.facts[0].candidate);
    q.name = Some("Reclaim_objects".into());
    assert!(
        read.native_facts_page(&fixture.store, &q, true, &Default::default())?
            .facts
            .is_empty()
    );

    let replacement = retained_input_with_facts(
        &fixture,
        path,
        "next",
        vec![written_call("factory().release_objects")],
    )?;
    let replacement_token = fixture.publish_plain(path, Some(&replacement))?.token;
    let next = fixture.store.current_read(&fixture.scope)?;
    assert!(next.require_token(&token).is_err());
    next.require_token(&replacement_token)?;
    assert!(
        next.lookup_paths(Lookup::FactName("reclaim_objects"), "", None, 10)?
            .paths
            .is_empty()
    );
    q.name = Some("release_objects".into());
    let found = next.native_facts_page(&fixture.store, &q, true, &Default::default())?;
    assert_eq!(found.facts.len(), 1);
    assert_eq!(found.facts[0].name, "factory().release_objects");
    assert!(next.terminal_call_postings_complete()?);
    fixture.publish_plain(path, None)?;
    let deleted = fixture.store.current_read(&fixture.scope)?;
    assert!(
        deleted
            .lookup_paths(Lookup::FactName("release_objects"), "", None, 10)?
            .paths
            .is_empty()
    );
    Ok(())
}

#[test]
fn corrupt_prior_extraction_is_not_treated_as_missing_during_retirement() -> Result<()> {
    let fixture = Fixture::new()?;
    let input = retained_input_with_facts(
        &fixture,
        "evidence.txt",
        "body",
        vec![fact("Alpha", "heading")],
    )?;
    let writer = fixture.store.lock()?;
    let mut current =
        fixture
            .store
            .current_write(&writer, &fixture.quota, &fixture.scope, CAPACITY)?;
    let committed =
        current.commit_artifact(&fixture.head.token()?, &input.artifact.path, Some(&input))?;
    let object = fixture
        .store
        .directory()
        .join("objects/artifacts")
        .join(&input.artifact.retained.as_ref().unwrap().object);
    fs::write(&object, "corrupt derived fixture")?;
    let error = current
        .commit_artifact(&committed.token, &input.artifact.path, None)
        .unwrap_err();
    assert!(
        error
            .downcast_ref::<crate::blobs::MissingRetainedObject>()
            .is_none()
    );
    assert_eq!(current.head()?.token()?, committed.token);
    assert!(current.pending()?.is_none());
    assert_eq!(fs::read(object)?, b"corrupt derived fixture");
    Ok(())
}

#[test]
fn catalog_postings_follow_replacement_deletion_and_exact_case() -> Result<()> {
    let fixture = Fixture::plain()?;
    let first = retained_input_with_facts(
        &fixture,
        "src/a.txt",
        "body",
        vec![fact("Alpha", "heading")],
    )?;
    let second = retained_input_with_facts(
        &fixture,
        "src/b.txt",
        "body",
        vec![fact("Alpha", "heading")],
    )?;
    let changed =
        retained_input_with_facts(&fixture, "src/a.txt", "body", vec![fact("Beta", "label")])?;
    fixture.publish_plain(&first.artifact.path, Some(&first))?;
    let both = fixture.publish_plain(&second.artifact.path, Some(&second))?;
    let read = fixture.store.current_read(&fixture.scope)?;
    assert_eq!(
        read.lookup_paths(Lookup::FactName("Alpha"), "", None, 10)?
            .paths,
        ["src/a.txt", "src/b.txt"]
    );
    assert!(
        read.lookup_paths(Lookup::FactName("alpha"), "", None, 10)?
            .paths
            .is_empty()
    );
    assert_eq!(
        read.lookup_paths(Lookup::Language("text"), "src/b", None, 1)?
            .paths,
        ["src/b.txt"]
    );
    let selected =
        read.lookup_paths_filtered(Lookup::Files, "", None, 1, |path| Ok(path == "src/b.txt"))?;
    assert_eq!(selected.paths, ["src/b.txt"]);
    assert!(selected.next_after.is_none());
    assert!(
        read.lookup_paths_filtered(Lookup::Files, "", None, 1, |_| Ok(false))?
            .paths
            .is_empty()
    );
    assert!(
        read.lookup_paths_filtered(Lookup::Files, "", None, 1, |_| anyhow::bail!(
            "candidate projection refused"
        ))
        .is_err()
    );
    let page = read.lookup_paths(Lookup::Files, "", None, 1)?;
    assert_eq!(page.paths, ["src/a.txt"]);
    assert_eq!(page.next_after.as_deref(), Some("src/a.txt"));
    let last = read.lookup_paths(Lookup::Files, "", page.next_after.as_deref(), 1)?;
    assert_eq!(last.paths, ["src/b.txt"]);
    assert!(last.next_after.is_none());
    assert!(read.lookup_paths(Lookup::Files, "", None, 0).is_err());
    assert!(
        read.lookup_paths(Lookup::Files, "", Some("../x"), 1)
            .is_err()
    );
    read.attach_read_scope(std::sync::Arc::new(
        airk_core::scoped_reads::CompiledReadScope {
            exclude: Vec::new(),
            source_exclude: Vec::new(),
            withheld: Vec::new(),
            source_withheld: Vec::new(),
            fingerprint: airk_core::identity::Sha256Digest::from_bytes([90; 32]),
            atoms: vec![airk_core::scoped_reads::CompiledPathAtom {
                stops: Vec::new(),
                kind: airk_core::index_catalog::PathScope::Exact,
                path: "src/a.txt".into(),
            }],
            source_atoms: vec![],
            external_aliases: vec![],
        },
    ))?;
    let mut examined = Vec::new();
    assert!(
        read.lookup_paths_filtered(Lookup::Files, "", None, 1, |path| {
            examined.push(path.to_owned());
            Ok(path == "src/b.txt")
        })?
        .paths
        .is_empty()
    );
    assert_eq!(
        examined,
        ["src/a.txt"],
        "existing read scope must run before candidate selection"
    );
    drop(read);
    fixture.publish_plain(&changed.artifact.path, Some(&changed))?;
    let read = fixture.store.current_read(&fixture.scope)?;
    assert!(read.require_token(&both.token).is_err());
    for lookup in [Lookup::FactName("Alpha"), Lookup::FactKind("heading")] {
        assert_eq!(
            read.lookup_paths(lookup, "", None, 10)?.paths,
            ["src/b.txt"]
        );
    }
    for lookup in [Lookup::FactName("Beta"), Lookup::FactKind("label")] {
        assert_eq!(
            read.lookup_paths(lookup, "", None, 10)?.paths,
            ["src/a.txt"]
        );
    }
    drop(read);
    fixture.publish_plain(&second.artifact.path, None)?;
    fixture.publish_plain(&changed.artifact.path, None)?;
    let read = fixture.store.current_read(&fixture.scope)?;
    assert!(
        read.lookup_paths(Lookup::Files, "", None, 10)?
            .paths
            .is_empty()
    );
    assert!(
        read.lookup_paths(Lookup::FactName("Alpha"), "", None, 10)?
            .paths
            .is_empty()
    );
    assert!(
        read.lookup_paths(Lookup::FactName("Beta"), "", None, 10)?
            .paths
            .is_empty()
    );
    assert!(read.terminal_call_postings_complete()?);
    let connection =
        rusqlite::Connection::open(fixture.store.directory().join(crate::index::DATABASE_FILE))?;
    let remaining: (i64, i64, i64) = connection.query_row(
        "SELECT (SELECT count(*) FROM selectors), (SELECT count(*) FROM files), (SELECT count(*) FROM payloads)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(remaining, (0, 0, 0));
    Ok(())
}

#[test]
fn many_damaged_extractions_retire_shared_selectors_in_one_plain_publication() -> Result<()> {
    use plain_writer::{PlainChange, PlainPublication, PlainResource, PlainUpsert};
    const DAMAGED: usize = 32;
    let fixture = Fixture::plain()?;
    let paths: Vec<_> = (0..=DAMAGED).map(|n| format!("src/{n:05}.txt")).collect();
    let inputs = paths
        .iter()
        .enumerate()
        .map(|(n, path)| {
            retained_input_with_facts(
                &fixture,
                path,
                &format!("body {n}"),
                vec![fact("Alpha", "heading")],
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let mut replacements = Vec::new();

    let writer = fixture.store.lock()?;
    let mut publisher = fixture.store.plain_writer(&writer)?;
    let prepare = |input: &CapturedInput, sequence| -> Result<PlainChange> {
        let read = fixture.store.plain_read()?;
        Ok(PlainChange::Upsert(Box::new(PlainUpsert {
            input: input.clone(),
            file: super::native_projection_tests::inventory(&fixture, input, sequence)?,
            captured: read.captured(&input.artifact)?,
        })))
    };
    // A real resource whose body looks like selector metadata. It does not
    // belong to any file, so the retirement must leave it alone.
    let foreign = br#"{"selector":"unrelated metadata","shard":"also unrelated"}"#;
    let first = publisher.publish(PlainPublication {
        changes: inputs
            .iter()
            .map(|input| prepare(input, 1))
            .collect::<Result<_>>()?,
        resources: vec![PlainResource {
            key: "scan-work".into(),
            body: Some(foreign.to_vec()),
        }],
        configuration: None,
        recount: false,
    })?;
    let pinned = fixture.store.current_read(&fixture.scope)?;
    let database =
        rusqlite::Connection::open(fixture.store.directory().join(crate::index::DATABASE_FILE))?;
    for input in &inputs[..DAMAGED] {
        let digest: Sha256Digest = input
            .artifact
            .retained
            .as_ref()
            .context("fixture payload")?
            .object
            .parse()?;
        assert_eq!(
            database.execute(
                "UPDATE payloads SET body=zeroblob(length(body)) WHERE digest=?1",
                [digest.as_bytes().as_slice()]
            )?,
            1
        );
    }
    drop(database);
    let changes = paths[..DAMAGED]
        .iter()
        .enumerate()
        .map(|(n, path)| {
            if n % 2 == 0 {
                let replacement = retained_input_with_facts(
                    &fixture,
                    path,
                    "replacement body",
                    vec![fact("Beta", "label")],
                )?;
                let change = prepare(&replacement, first.token.sequence + 1)?;
                replacements.push(replacement);
                Ok(change)
            } else {
                Ok(PlainChange::Delete(path.clone()))
            }
        })
        .collect::<Result<_>>()?;
    let published = publisher.publish(PlainPublication {
        changes,
        resources: vec![],
        configuration: None,
        recount: false,
    })?;
    drop(publisher);
    drop(writer);

    let read = fixture.store.current_read(&fixture.scope)?;
    assert_eq!(read.token()?, published.token);
    assert_eq!(published.token.sequence, first.token.sequence + 1);
    assert_eq!(pinned.token()?, first.token);
    assert_eq!(
        pinned
            .lookup_paths(Lookup::FactName("Alpha"), "", None, DAMAGED + 1)?
            .paths,
        paths
    );
    for lookup in [Lookup::FactName("Alpha"), Lookup::FactKind("heading")] {
        assert_eq!(
            read.lookup_paths(lookup, "", None, 10)?.paths,
            [paths[DAMAGED].clone()]
        );
    }
    assert_eq!(
        read.lookup_paths(Lookup::FactName("Beta"), "", None, DAMAGED + 1)?
            .paths,
        paths[..DAMAGED]
            .iter()
            .step_by(2)
            .cloned()
            .collect::<Vec<_>>()
    );
    assert_eq!(
        read.lookup_paths(Lookup::Files, "", None, DAMAGED + 1)?
            .paths,
        paths.iter().step_by(2).cloned().collect::<Vec<_>>()
    );
    for (n, path) in paths[..DAMAGED].iter().enumerate() {
        if n % 2 == 0 {
            let artifact = read.artifact(path)?.context("replacement is missing")?;
            assert_eq!(
                artifact.content_hash,
                replacements[n / 2].artifact.content_hash
            );
            assert_eq!(
                read.load_retained(&artifact)?.chunks[0].text,
                "replacement body"
            );
        } else {
            assert!(read.artifact(path)?.is_none());
        }
    }
    let untouched = read
        .artifact(&paths[DAMAGED])?
        .context("untouched input is missing")?;
    assert_eq!(
        read.load_retained(&untouched)?.chunks[0].text,
        format!("body {DAMAGED}")
    );
    assert_eq!(
        read.resource_body("scan-work")?.as_deref(),
        Some(foreign.as_slice())
    );
    Ok(())
}

#[test]
fn postings_and_artifact_remain_unchanged_on_failed_plain_publication() -> Result<()> {
    let fixture = Fixture::plain()?;
    let path = "one.txt";
    let original =
        retained_input_with_facts(&fixture, path, "body", vec![fact("Alpha", "heading")])?;
    let initial = fixture.publish_plain(path, Some(&original))?.token;
    let database =
        rusqlite::Connection::open(fixture.store.directory().join(crate::index::DATABASE_FILE))?;
    database.execute_batch(
        "CREATE TRIGGER refuse_selector BEFORE INSERT ON selectors
         WHEN NEW.value = 'Beta' BEGIN SELECT RAISE(ABORT, 'fixture refused selector'); END",
    )?;
    let replacement =
        retained_input_with_facts(&fixture, path, "next", vec![fact("Beta", "label")])?;
    let error = fixture.publish_plain(path, Some(&replacement)).unwrap_err();
    assert!(format!("{error:#}").contains("fixture refused selector"));
    let read = fixture.store.current_read(&fixture.scope)?;
    assert_eq!(read.token()?, initial);
    assert_eq!(
        read.captured_input(path)?
            .context("fixture artifact missing")?
            .bytes()?,
        original.bytes()?
    );
    assert_eq!(
        read.lookup_paths(Lookup::FactName("Alpha"), "", None, 10)?
            .paths,
        [path]
    );
    assert!(
        read.lookup_paths(Lookup::FactName("Beta"), "", None, 10)?
            .paths
            .is_empty()
    );
    database.execute_batch("DROP TRIGGER refuse_selector")?;
    let next = retained_input_with_facts(&fixture, path, "next", vec![fact("Beta", "label")])?;
    assert_eq!(next.bytes()?, replacement.bytes()?);
    let committed = fixture.publish_plain(path, Some(&next))?.token;
    let fresh = fixture.store.current_read(&fixture.scope)?;
    assert_eq!(fresh.token()?, committed);
    assert_ne!(fresh.token()?, initial);
    assert_eq!(
        fresh
            .captured_input(path)?
            .context("updated fixture artifact missing")?
            .bytes()?,
        next.bytes()?
    );
    assert!(
        fresh
            .lookup_paths(Lookup::FactName("Alpha"), "", None, 10)?
            .paths
            .is_empty()
    );
    assert_eq!(
        fresh
            .lookup_paths(Lookup::FactName("Beta"), "", None, 10)?
            .paths,
        [path]
    );
    Ok(())
}

fn query() -> airk_core::FactQuery {
    airk_core::FactQuery {
        path_prefix: String::new(),
        name: None,
        kind: None,
        language: None,
        exact_name: false,
        limit: 1,
        max_bytes: 16_384,
        path_exact: false,
        document_only: false,
    }
}

#[test]
fn fact_pages_bind_filters_revision_and_retained_evidence() -> Result<()> {
    use airk_core::discovery::DiscoveryOptions;
    let fixture = Fixture::plain()?;
    let mut facts = vec![
        fact("Zulu", "heading"),
        fact("Alpha", "heading"),
        fact("Beta", "label"),
    ];
    for (id, fact) in facts.iter_mut().enumerate() {
        fact.id = id as u32;
    }
    let input = retained_input_with_facts(&fixture, "evidence.txt", "body", facts)?;
    let committed = fixture.publish_plain(&input.artifact.path, Some(&input))?;
    let read = fixture.store.current_read(&fixture.scope)?;
    let mut q = query();
    let first = read.native_facts_page(&fixture.store, &q, false, &Default::default())?;
    assert_eq!(first.revision, committed.token);
    assert_eq!(first.facts[0].name, "Alpha");
    assert!(first.truncated);
    let options = DiscoveryOptions {
        minimal: false,
        cursor: first.page.cursor,
        compact: false,
    };
    let second = read.native_facts_page(&fixture.store, &q, false, &options)?;
    assert_eq!(second.facts[0].name, "Zulu");
    let third = read.native_facts_page(
        &fixture.store,
        &q,
        false,
        &DiscoveryOptions {
            minimal: false,
            cursor: second.page.cursor,
            compact: false,
        },
    )?;
    assert_eq!(third.facts[0].name, "Beta");
    assert!(!third.truncated);
    q.name = Some("lP".into());
    assert!(
        read.native_facts_page(&fixture.store, &q, false, &options)
            .is_err()
    );
    assert_eq!(
        read.native_facts_page(&fixture.store, &q, false, &Default::default())?
            .facts[0]
            .name,
        "Alpha"
    );
    q.exact_name = true;
    assert!(
        read.native_facts_page(&fixture.store, &q, false, &Default::default())?
            .facts
            .is_empty()
    );
    q.name = Some("Alpha".into());
    assert_eq!(
        read.native_facts_page(&fixture.store, &q, false, &Default::default())?
            .facts
            .len(),
        1
    );
    q = query();
    q.max_bytes = 1;
    let small = read.native_facts_page(&fixture.store, &q, false, &Default::default())?;
    assert!(small.truncated && small.facts.is_empty());
    assert!(small.page.required_record_bytes.unwrap() > 1);
    q = query();
    q.path_exact = true;
    q.path_prefix = "evidence.txt".into();
    let compact = read.native_facts_page(
        &fixture.store,
        &q,
        false,
        &DiscoveryOptions {
            minimal: false,
            cursor: None,
            compact: true,
        },
    )?;
    assert_eq!(compact.outline[0].name, "Alpha");
    assert!(compact.facts.is_empty());
    assert!(
        read.native_facts_page(&fixture.store, &q, true, &Default::default())?
            .facts
            .is_empty()
    );
    drop(read);
    fixture.publish_plain(&input.artifact.path, None)?;
    let read = fixture.store.current_read(&fixture.scope)?;
    assert!(
        read.native_facts_page(&fixture.store, &query(), false, &options)
            .is_err()
    );
    Ok(())
}

#[test]
fn minimal_fact_pages_charge_bindings_and_keep_cursor_evidence_identity() -> Result<()> {
    use airk_core::discovery::DiscoveryOptions;
    let fixture = Fixture::plain()?;
    let mut facts = vec![fact("Alpha", "heading"), fact("Beta", "label")];
    facts[1].id = 1;
    let input = retained_input_with_facts(&fixture, "evidence.txt", "body", facts)?;
    fixture.publish_plain(&input.artifact.path, Some(&input))?;
    let read = fixture.store.current_read(&fixture.scope)?;
    let options = DiscoveryOptions {
        minimal: true,
        ..Default::default()
    };
    let mut q = query();
    q.limit = 100;
    let all = read.native_facts_page(&fixture.store, &q, false, &options)?;
    let page = all.minimal.as_ref().unwrap();
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.files.len(), 1);
    assert_eq!(page.provenance.len(), 1);
    assert_eq!(page.files[0].content_hash, input.artifact.content_hash);
    assert_eq!(page.items[1].file, Some(0));
    let charged = page
        .items
        .iter()
        .map(serde_json::to_vec)
        .collect::<Result<Vec<_>, _>>()?
        .iter()
        .map(Vec::len)
        .sum::<usize>()
        + serde_json::to_vec(&page.files[0])?.len()
        + serde_json::to_vec(&page.provenance[0])?.len();
    assert_eq!(all.page.record_bytes, Some(charged));
    q.max_bytes = 1;
    let empty = read.native_facts_page(&fixture.store, &q, false, &options)?;
    let page = empty.minimal.unwrap();
    assert!(page.items.is_empty() && page.files.is_empty() && page.provenance.is_empty());
    let required = empty.page.required_record_bytes.unwrap();
    q.max_bytes = required;
    let first = read.native_facts_page(&fixture.store, &q, false, &options)?;
    assert_eq!(first.minimal.as_ref().unwrap().items.len(), 1);
    assert_eq!(first.page.record_bytes, Some(required));
    let cursor = first.page.cursor.unwrap();
    q.max_bytes = 16_384;
    let next = DiscoveryOptions {
        cursor: Some(cursor.clone()),
        ..options
    };
    let second = read.native_facts_page(&fixture.store, &q, false, &next)?;
    assert_eq!(second.minimal.unwrap().items[0].name, "Beta");
    assert!(!second.truncated);
    assert!(
        read.native_facts_page(
            &fixture.store,
            &q,
            false,
            &DiscoveryOptions {
                cursor: Some(cursor),
                ..Default::default()
            }
        )
        .is_err()
    );
    q.path_exact = true;
    q.path_prefix = "evidence.txt".into();
    let exact = read.native_facts_page(
        &fixture.store,
        &q,
        false,
        &DiscoveryOptions {
            minimal: true,
            ..Default::default()
        },
    )?;
    assert!(
        exact
            .minimal
            .unwrap()
            .items
            .iter()
            .all(|row| row.file.is_none())
    );
    Ok(())
}

#[test]
fn bounded_plain_fact_page_does_not_read_a_later_damaged_payload() -> Result<()> {
    use airk_core::discovery::DiscoveryOptions;

    let fixture = Fixture::plain()?;
    let mut beta = fact("Beta", "label");
    beta.id = 1;
    let mut delta = fact("Delta", "label");
    delta.id = 2;
    let first = retained_input_with_facts(
        &fixture,
        "a.txt",
        "first source",
        vec![fact("Alpha", "heading"), beta, delta],
    )?;
    fixture.publish_plain("a.txt", Some(&first))?;
    let second = retained_input_with_facts(
        &fixture,
        "z.txt",
        "different later source",
        vec![fact("Gamma", "heading")],
    )?;
    fixture.publish_plain("z.txt", Some(&second))?;
    let digest: Sha256Digest = second
        .artifact
        .retained
        .context("retained file")?
        .object
        .parse()?;
    let database =
        rusqlite::Connection::open(fixture.store.directory().join(crate::index::DATABASE_FILE))?;
    assert_eq!(
        database.execute(
            "UPDATE payloads SET body=zeroblob(length(body)) WHERE digest=?1",
            [digest.as_bytes().as_slice()]
        )?,
        1
    );
    drop(database);

    let read = fixture.store.current_read(&fixture.scope)?;
    let q = query();
    let first_page = read.native_facts_page(&fixture.store, &q, false, &Default::default())?;
    assert_eq!(first_page.facts[0].name, "Alpha");
    let next_page = read.native_facts_page(
        &fixture.store,
        &q,
        false,
        &DiscoveryOptions {
            cursor: first_page.page.cursor,
            ..Default::default()
        },
    )?;
    assert_eq!(next_page.facts[0].name, "Beta");
    assert!(next_page.truncated);
    let error = read
        .native_facts_page(
            &fixture.store,
            &q,
            false,
            &DiscoveryOptions {
                cursor: next_page.page.cursor,
                ..Default::default()
            },
        )
        .unwrap_err();
    assert!(format!("{error:#}").contains("z.txt"), "{error:#}");
    let mut exact = q;
    exact.path_prefix = "a.txt".into();
    exact.path_exact = true;
    exact.limit = 3;
    let hits = read.native_facts_page(&fixture.store, &exact, false, &Default::default())?;
    assert_eq!(
        hits.facts
            .iter()
            .map(|hit| hit.name.as_str())
            .collect::<Vec<_>>(),
        ["Alpha", "Beta", "Delta"]
    );
    assert!(!hits.truncated);
    Ok(())
}

#[test]
fn native_fact_page_rejects_retained_payload_corruption_without_live_fallback() -> Result<()> {
    let fixture = Fixture::plain()?;
    let input = retained_input_with_facts(
        &fixture,
        "evidence.txt",
        "body",
        vec![fact("Alpha", "heading")],
    )?;
    fixture.publish_plain(&input.artifact.path, Some(&input))?;
    fs::write(
        std::path::Path::new(&fixture.scope.root).join("evidence.txt"),
        b"body",
    )?;
    let stored = fixture.store.directory().join(crate::index::DATABASE_FILE);
    let sqlite = rusqlite::Connection::open(stored)?;
    assert_eq!(
        sqlite.execute("UPDATE payloads SET body = zeroblob(length(body))", [])?,
        1
    );
    drop(sqlite);
    let read = fixture.store.current_read(&fixture.scope)?;
    assert!(
        read.native_facts_page(&fixture.store, &query(), false, &Default::default())
            .is_err()
    );
    Ok(())
}

#[test]
fn qualified_names_ids_and_relationships_share_current_native_bindings() -> Result<()> {
    use airk_core::extraction::{LocalCodeEvidence, LocalSyntaxId};
    let fixture = Fixture::plain()?;
    let mut caller = fact("caller", "definition");
    caller.code = Some(LocalCodeEvidence {
        fingerprints: None,
        syntax_id: LocalSyntaxId(0),
        owner_id: None,
        qualified_name: "module.caller".into(),
        scope: vec!["module".into()],
        signature: None,
        span: None,
        signature_span: None,
        parameters: None,
        return_type: None,
        modifiers: Vec::new(),
        documentation: None,
        target: None,
        basis: airk_core::EvidenceBasis::Syntax,
        producer: "test-native".into(),
        producer_version: "1".into(),
        coverage: "written syntax".into(),
        details_truncated: false,
    });
    let mut call = caller.clone();
    call.id = 1;
    call.name = "callee".into();
    call.kind = "call".into();
    call.syntax_kind = "call".into();
    let code = call.code.as_mut().unwrap();
    code.syntax_id = LocalSyntaxId(1);
    code.owner_id = Some(LocalSyntaxId(0));
    code.target = Some("callee".into());
    code.qualified_name = "module.caller.callee".into();
    let input = retained_input_with_facts(&fixture, "src/a.txt", "body", vec![caller, call])?;
    fixture.publish_plain(&input.artifact.path, Some(&input))?;
    let read = fixture.store.current_read(&fixture.scope)?;
    let mut q = query();
    q.name = Some("module.caller".into());
    q.exact_name = true;
    let found = read.native_facts_page(&fixture.store, &q, true, &Default::default())?;
    let symbol = found.facts[0].code.as_ref().unwrap().symbol_id.clone();
    q.name = Some(symbol.clone());
    assert_eq!(
        read.native_facts_page(&fixture.store, &q, true, &Default::default())?
            .facts[0]
            .name,
        "caller"
    );
    let mut q = airk_core::RelationshipQuery {
        symbol,
        direction: "outgoing".into(),
        kind: None,
        path_prefix: "src/".into(),
        hops: 1,
        limit: 10,
        max_bytes: 16_384,
    };
    let outgoing = read.native_relationships(&fixture.store, &q)?;
    assert_eq!(outgoing.relationships.len(), 2);
    assert!(!outgoing.truncated);
    assert!(
        outgoing
            .relationships
            .iter()
            .any(|edge| edge.kind == "contains")
    );
    assert!(
        outgoing
            .relationships
            .iter()
            .any(|edge| edge.kind == "call" && edge.target == "callee")
    );
    q.kind = Some("call".into());
    q.symbol = "callee".into();
    q.direction = "incoming".into();
    let incoming = read.native_relationships(&fixture.store, &q)?;
    assert_eq!(incoming.relationships.len(), 1);
    assert_eq!(incoming.relationships[0].citation.path, "src/a.txt");
    q.max_bytes = 1;
    let limited = read.native_relationships(&fixture.store, &q)?;
    assert!(limited.relationships.is_empty() && limited.truncated);
    q.direction = "invalid".into();
    assert!(read.native_relationships(&fixture.store, &q).is_err());
    Ok(())
}

#[test]
fn empty_fact_pages_make_bounded_progress_without_skipping_later_matches() -> Result<()> {
    let fixture = Fixture::plain()?;
    for index in 0..258 {
        let path = format!("src/{index:03}.txt");
        let facts = if index == 257 {
            vec![fact("last", "heading")]
        } else {
            vec![]
        };
        let input = retained_input_with_facts(&fixture, &path, "body", facts)?;
        fixture.publish_plain(&path, Some(&input))?;
    }
    let read = fixture.store.current_read(&fixture.scope)?;
    let first = read.native_facts_page(&fixture.store, &query(), false, &Default::default())?;
    assert!(first.facts.is_empty() && first.truncated);
    assert!(first.page.cursor.is_some());
    let last = read.native_facts_page(
        &fixture.store,
        &query(),
        false,
        &airk_core::discovery::DiscoveryOptions {
            minimal: false,
            cursor: first.page.cursor,
            compact: false,
        },
    )?;
    assert_eq!(last.facts[0].name, "last");
    assert_eq!(last.facts[0].citation.path, "src/257.txt");
    assert!(!last.truncated && last.page.cursor.is_none());
    Ok(())
}

#[test]
fn open_fact_filters_report_absence_and_preserve_retained_custom_labels() -> Result<()> {
    let fixture = Fixture::plain()?;
    let input = retained_input_with_facts_language_budget(
        &fixture,
        "custom.txt",
        "body",
        vec![fact("Custom", "producer_marker")],
        1024 * 1024,
        "producer_language",
    )?;
    fixture.publish_plain(&input.artifact.path, Some(&input))?;
    let read = fixture.store.current_read(&fixture.scope)?;
    let mut q = query();
    q.limit = 10;
    q.kind = Some("producer_marker".into());
    q.language = Some("producer_language".into());
    let valid = read.native_facts_page(&fixture.store, &q, false, &Default::default())?;
    assert_eq!(valid.facts.len(), 1);
    assert!(valid.page.filter_observations.is_empty());
    for (kind, language, field) in [
        (Some("bogus_kind"), Some("producer_language"), "kind"),
        (Some("definition"), Some("klingon"), "language"),
        (Some("definition"), None, "kind"),
    ] {
        q.kind = kind.map(str::to_owned);
        q.language = language.map(str::to_owned);
        let empty = read.native_facts_page(&fixture.store, &q, false, &Default::default())?;
        assert!(empty.facts.is_empty() && !empty.truncated && empty.page.cursor.is_none());
        assert!(
            empty
                .page
                .filter_observations
                .iter()
                .any(|item| item.field == field && item.state == "not_observed_in_selected_query")
        );
        assert!(
            empty
                .page
                .filter_observations
                .iter()
                .all(|item| item.message.contains("not globally unsupported"))
        );
    }
    let database =
        rusqlite::Connection::open(fixture.store.directory().join(crate::index::DATABASE_FILE))?;
    assert_eq!(
        database.execute("UPDATE payloads SET body=zeroblob(length(body))", [])?,
        1
    );
    drop(database);
    let read = fixture.store.current_read(&fixture.scope)?;
    q.kind = Some("producer_marker".into());
    q.language = Some("klingon".into());
    let absent = read.native_facts_page(&fixture.store, &q, false, &Default::default())?;
    assert!(absent.facts.is_empty() && absent.page.cursor.is_none() && !absent.truncated);
    q.language = Some("producer_language".into());
    assert!(
        read.native_facts_page(&fixture.store, &q, false, &Default::default())
            .is_err(),
        "matching sources must retain integrity checks"
    );
    Ok(())
}

#[test]
fn native_relationships_report_actual_result_and_record_budgets() -> Result<()> {
    use airk_core::code::RelationshipTruncationReason as Stop;
    let fixture = Fixture::plain()?;
    for path in ["one.txt", "two.txt"] {
        let input =
            retained_input_with_facts(&fixture, path, "body", vec![written_call("target")])?;
        fixture.publish_plain(path, Some(&input))?;
    }
    let read = fixture.store.current_read(&fixture.scope)?;
    let mut q = airk_core::RelationshipQuery {
        symbol: "target".into(),
        direction: "incoming".into(),
        kind: Some("call".into()),
        path_prefix: String::new(),
        hops: 1,
        limit: 1,
        max_bytes: 65536,
    };
    let limited = read.native_relationships(&fixture.store, &q)?;
    assert!(limited.truncated);
    assert_eq!(limited.relationships.len(), 1);
    assert!(limited.truncation_reasons.contains(&Stop::ResultLimit));
    assert_eq!(limited.bounds.max_results, 1);
    assert_eq!(limited.bounds.max_candidate_files, Some(256));
    q.limit = 8;
    q.max_bytes = 1;
    let bytes = read.native_relationships(&fixture.store, &q)?;
    assert!(bytes.truncated && bytes.relationships.is_empty());
    assert!(bytes.truncation_reasons.contains(&Stop::ReplyBytes));
    assert!(!bytes.truncation_reasons.contains(&Stop::ResultLimit));
    q.direction = "sideways".into();
    let error = read.native_relationships(&fixture.store, &q).unwrap_err();
    assert_eq!(
        error
            .downcast_ref::<airk_core::read_arguments::ReadArgumentError>()
            .unwrap()
            .field,
        "direction"
    );
    Ok(())
}
