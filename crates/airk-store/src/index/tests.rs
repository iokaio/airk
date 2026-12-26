// SPDX-License-Identifier: Apache-2.0
use super::*;
use anyhow::Result;
use sha2::{Digest, Sha256};

fn hash(text: &str) -> Sha256Digest {
    Sha256Digest::from_bytes(Sha256::digest(text.as_bytes()).into())
}

fn entry(path: &str, body: &str, language: &str, words: &[&str]) -> Result<FileEntry> {
    Ok(FileEntry {
        path: path.into(),
        source_hash: hash(body),
        language: language.into(),
        record: format!("record:{path}").into_bytes(),
        metadata: format!("metadata:{path}").into_bytes(),
        stat: Some(FileStat {
            size: body.len() as u64,
            modified_ns: 7,
            changed_ns: 8,
            file_id: vec![1, 2],
            rules: hash("rules"),
        }),
        payload: EncodedPayload::encode(body.as_bytes())?,
        chunks: words
            .iter()
            .enumerate()
            .map(|(ordinal, terms)| ChunkEntry {
                stable_id: hash(&format!("{path}#{ordinal}")),
                citation: format!("{path}:{ordinal}").into_bytes(),
                terms: (*terms).into(),
            })
            .collect(),
        selectors: vec![Selector {
            kind: SelectorKind::FactName,
            value: format!("name-of-{language}"),
        }],
        handles: vec![Handle {
            kind: HandleKind::Artifact,
            value: path.as_bytes().to_vec(),
        }],
    })
}

fn upsert(entry: FileEntry) -> FileChange {
    FileChange::Upsert(Box::new(entry))
}

fn terms(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn query(words: &[&str], ranked: bool) -> LexicalQuery {
    LexicalQuery {
        terms: terms(words),
        path_prefix: None,
        paths: None,
        limit: 10,
        ranked,
    }
}

fn two_files(directory: &std::path::Path) -> Result<IndexWriter> {
    let mut writer = IndexWriter::create(directory)?;
    writer.apply(Batch {
        files: vec![
            upsert(entry(
                "src/a.rs",
                "fn alpha() {}",
                "rust",
                &["xalpha xshared", "xbeta"],
            )?),
            upsert(entry(
                "src/b.py",
                "def gamma(): pass",
                "python",
                &["xgamma xshared xshared"],
            )?),
        ],
        ..Default::default()
    })?;
    Ok(writer)
}

#[test]
fn published_files_are_read_back_exactly() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let writer = two_files(directory.path())?;
    assert_eq!(writer.sequence()?, 1);
    let reader = IndexReader::open(directory.path())?;
    assert_eq!((reader.sequence(), reader.file_count()?), (1, 2));
    let file = reader.file("src/a.rs")?.expect("file stored");
    assert_eq!(file.record, b"record:src/a.rs");
    assert_eq!(file.metadata, b"metadata:src/a.rs");
    assert_eq!(file.source_hash, hash("fn alpha() {}"));
    assert_eq!(file.stat.as_ref().map(|stat| stat.size), Some(13));
    assert_eq!(reader.payload(&file.payload)?, b"fn alpha() {}");
    assert!(reader.file("src/missing.rs")?.is_none());
    assert_eq!(
        reader.handle(&Handle {
            kind: HandleKind::Artifact,
            value: b"src/b.py".to_vec()
        })?,
        Some("src/b.py".into())
    );
    assert_eq!(
        reader.chunk("src/a.rs", 1)?.map(|(_, citation)| citation),
        Some(b"src/a.rs:1".to_vec())
    );
    Ok(())
}

#[test]
fn lexical_hits_contain_every_term_and_rank_by_relevance() -> Result<()> {
    let directory = tempfile::tempdir()?;
    two_files(directory.path())?;
    let reader = IndexReader::open(directory.path())?;
    let (hits, more) = reader.lexical(&query(&["xshared"], true))?;
    assert!(!more);
    assert_eq!(
        hits.iter().map(|hit| hit.path.as_str()).collect::<Vec<_>>(),
        ["src/b.py", "src/a.rs"],
        "the chunk with the term twice ranks first"
    );
    assert!(hits[0].rank < hits[1].rank, "lower BM25 values are better");
    let (both, _) = reader.lexical(&query(&["xalpha", "xshared"], true))?;
    assert_eq!(both.len(), 1);
    assert_eq!((both[0].path.as_str(), both[0].ordinal), ("src/a.rs", 0));
    let (none, _) = reader.lexical(&query(&["xalpha", "xgamma"], true))?;
    assert!(none.is_empty(), "terms from different chunks never combine");
    let (unranked, _) = reader.lexical(&query(&["xshared"], false))?;
    let mut ids = unranked.iter().map(|hit| hit.stable_id).collect::<Vec<_>>();
    let sorted = {
        let mut copy = ids.clone();
        copy.sort();
        copy
    };
    assert_eq!(ids, sorted, "unranked results follow stable identity");
    ids.clear();
    let mut filtered = query(&["xshared"], true);
    filtered.path_prefix = Some("src/a".into());
    assert_eq!(reader.lexical(&filtered)?.0.len(), 1);
    filtered.path_prefix = None;
    filtered.paths = Some(vec!["src/b.py".into()]);
    assert_eq!(reader.lexical(&filtered)?.0[0].path, "src/b.py");
    let mut limited = query(&["xshared"], true);
    limited.limit = 1;
    let (one, more) = reader.lexical(&limited)?;
    assert_eq!((one.len(), more), (1, true));
    Ok(())
}

#[test]
fn path_lookups_page_in_byte_order() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut writer = IndexWriter::create(directory.path())?;
    writer.apply(Batch {
        files: ["doc", "doc/a.md", "doc/b.md", "docs.md", "src/x.rs"]
            .iter()
            .map(|path| {
                Ok(upsert(entry(
                    path,
                    path,
                    if path.ends_with(".rs") {
                        "rust"
                    } else {
                        "markdown"
                    },
                    &[],
                )?))
            })
            .collect::<Result<_>>()?,
        ..Default::default()
    })?;
    let reader = IndexReader::open(directory.path())?;
    let first = reader.lookup(&PathLookup::Files, "doc", None, 2)?;
    assert_eq!(
        first.paths,
        ["doc", "doc/a.md"],
        "a path equal to the prefix is listed"
    );
    let rest = reader.lookup(&PathLookup::Files, "doc", first.next_after.as_deref(), 10)?;
    assert_eq!(
        (rest.paths, rest.next_after),
        (vec!["doc/b.md".into(), "docs.md".into()], None)
    );
    let rust = reader.lookup(&PathLookup::Language("rust".into()), "", None, 10)?;
    assert_eq!(rust.paths, ["src/x.rs"]);
    let named = reader.lookup(
        &PathLookup::Selector(Selector {
            kind: SelectorKind::FactName,
            value: "name-of-markdown".into(),
        }),
        "",
        None,
        10,
    )?;
    assert_eq!(named.paths.len(), 4);
    Ok(())
}

#[test]
fn a_reader_keeps_its_snapshot_while_later_batches_commit() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut writer = two_files(directory.path())?;
    let before = IndexReader::open(directory.path())?;
    writer.apply(Batch {
        files: vec![FileChange::Delete("src/a.rs".into())],
        ..Default::default()
    })?;
    assert_eq!(before.sequence(), 1);
    assert!(before.file("src/a.rs")?.is_some());
    assert_eq!(before.lexical(&query(&["xalpha"], true))?.0.len(), 1);
    let after = IndexReader::open(directory.path())?;
    assert_eq!(after.sequence(), 2);
    assert!(after.file("src/a.rs")?.is_none());
    assert!(after.lexical(&query(&["xalpha"], true))?.0.is_empty());
    assert!(
        after
            .handle(&Handle {
                kind: HandleKind::Artifact,
                value: b"src/a.rs".to_vec()
            })?
            .is_none()
    );
    Ok(())
}

#[test]
fn replacing_a_file_removes_its_old_rows_and_unshared_payload() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut writer = two_files(directory.path())?;
    let old = IndexReader::open(directory.path())?
        .file("src/a.rs")?
        .expect("stored")
        .payload;
    // A second file shares the first file's payload; replacing the first keeps it.
    let mut copy = entry("src/c.rs", "fn alpha() {}", "rust", &["xcopy"])?;
    copy.handles.clear();
    writer.apply(Batch {
        files: vec![upsert(copy)],
        ..Default::default()
    })?;
    writer.apply(Batch {
        files: vec![upsert(entry(
            "src/a.rs",
            "fn delta() {}",
            "rust",
            &["xdelta"],
        )?)],
        ..Default::default()
    })?;
    let reader = IndexReader::open(directory.path())?;
    assert!(reader.lexical(&query(&["xalpha"], true))?.0.is_empty());
    assert!(reader.lexical(&query(&["xbeta"], true))?.0.is_empty());
    assert_eq!(reader.lexical(&query(&["xdelta"], true))?.0.len(), 1);
    assert_eq!(
        reader.payload(&old)?,
        b"fn alpha() {}",
        "still used by src/c.rs"
    );
    drop(reader);
    writer.apply(Batch {
        files: vec![FileChange::Delete("src/c.rs".into())],
        ..Default::default()
    })?;
    let reader = IndexReader::open(directory.path())?;
    assert!(
        reader.payload(&old).is_err(),
        "an unreferenced payload is removed"
    );
    drop(reader);
    writer.verify()
}

fn omit_first_fts_row(connection: &rusqlite::Connection) -> Result<()> {
    assert_eq!(
        connection.execute(
            "DELETE FROM fts WHERE rowid=(SELECT min(id) FROM chunks)",
            []
        )?,
        1
    );
    Ok(())
}

#[test]
fn snapshot_verify_rejects_missing_fts_rows() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let writer = two_files(directory.path())?;
    let sequence = writer.sequence()?;
    let reader = IndexReader::open(directory.path())?;
    IndexWriter::verify_snapshot(directory.path(), sequence)?;

    let connection = schema::open_writer(&directory.path().join(DATABASE_FILE))?;
    omit_first_fts_row(&connection)?;
    let error = IndexWriter::verify_snapshot(directory.path(), sequence).unwrap_err();
    assert!(error.is::<crate::current::PrivateIntegrityFailure>());
    assert_eq!(writer.sequence()?, sequence);
    assert!(!reader.lexical(&query(&["xalpha"], true))?.0.is_empty());
    Ok(())
}

#[test]
fn detached_missing_fts_row_repair_is_atomic_and_preserves_snapshots() -> Result<()> {
    use crate::current::lexical;
    use std::cell::Cell;
    use writer::{FtsRestore, FtsWitness};

    const PATH: &str = "src/a.rs";
    const BODY: &str = "fn alpha() {}";
    const CANONICAL_TERMS: &str = "xa xalpha xfn xrs xsrc";
    let directory = tempfile::tempdir()?;
    let mut writer = IndexWriter::create(directory.path())?;
    let target_id = lexical::stable_id(PATH, 0)?;
    let mut target = entry(PATH, BODY, "rust", &[CANONICAL_TERMS])?;
    target.chunks[0].stable_id = target_id;
    writer.apply(Batch {
        files: vec![
            upsert(target),
            upsert(entry(
                "src/b.py",
                "def gamma(): pass",
                "python",
                &["xgamma"],
            )?),
        ],
        ..Default::default()
    })?;
    let sequence = writer.sequence()?;
    let healthy = IndexReader::open(directory.path())?;

    let mut connection = schema::open_writer(&directory.path().join(DATABASE_FILE))?;
    omit_first_fts_row(&connection)?;
    let damaged = IndexReader::open(directory.path())?;
    let target_query = query(&["xalpha", "xfn"], false);
    let healthy_hit = healthy.lexical(&target_query)?;
    assert_eq!(healthy_hit.0.len(), 1);
    assert_eq!(healthy_hit.0[0].citation, b"src/a.rs:0");
    assert_eq!(damaged.lexical(&target_query)?, (Vec::new(), false));

    let proposal = FtsRestore {
        sequence,
        source_hash: hash(BODY),
        payload_digest: hash(BODY),
        canonical_terms: CANONICAL_TERMS,
        missing: FtsWitness {
            path: PATH,
            terms: &["xalpha", "xfn"],
            expected: Some((0, target_id, b"src/a.rs:0")),
        },
        positive: FtsWitness {
            path: "src/b.py",
            terms: &["xgamma"],
            expected: Some((0, hash("src/b.py#0"), b"src/b.py:0")),
        },
        no_match: FtsWitness {
            path: PATH,
            terms: &["xabsent"],
            expected: None,
        },
    };
    let stale = FtsRestore {
        sequence: sequence - 1,
        ..proposal.clone()
    };
    assert!(
        writer
            .restore_missing_fts_row(&stale, || Ok(()))
            .unwrap_err()
            .to_string()
            .contains("stale")
    );
    let wrong_source = FtsRestore {
        source_hash: hash("wrong"),
        payload_digest: hash("wrong"),
        ..proposal.clone()
    };
    assert!(
        writer
            .restore_missing_fts_row(&wrong_source, || Ok(()))
            .unwrap_err()
            .to_string()
            .contains("binding differs")
    );
    let wrong_terms = FtsRestore {
        canonical_terms: "xalpha xfn",
        ..proposal.clone()
    };
    assert!(
        writer
            .restore_missing_fts_row(&wrong_terms, || Ok(()))
            .unwrap_err()
            .to_string()
            .contains("canonical terms differ")
    );
    let broken_control = FtsRestore {
        no_match: FtsWitness {
            terms: &["xfn"],
            ..proposal.no_match
        },
        ..proposal.clone()
    };
    assert!(
        writer
            .restore_missing_fts_row(&broken_control, || Ok(()))
            .unwrap_err()
            .to_string()
            .contains("witness match differs")
    );
    let checks = Cell::new(0);
    assert!(
        writer
            .restore_missing_fts_row(&proposal, || {
                checks.set(checks.get() + 1);
                // Abort after the row and sequence writes, before COMMIT.
                anyhow::ensure!(checks.get() != 4, "job cancelled");
                Ok(())
            })
            .unwrap_err()
            .to_string()
            .contains("cancelled")
    );
    let competing =
        connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let busy = writer
        .restore_missing_fts_row(&proposal, || Ok(()))
        .unwrap_err();
    assert_eq!(
        busy.downcast_ref::<rusqlite::Error>()
            .and_then(rusqlite::Error::sqlite_error_code),
        Some(rusqlite::ErrorCode::DatabaseBusy)
    );
    competing.rollback()?;
    let refused = IndexReader::open(directory.path())?;
    assert_eq!(refused.sequence(), sequence);
    assert_eq!(refused.lexical(&target_query)?, (Vec::new(), false));
    drop(refused);

    assert_eq!(
        writer.restore_missing_fts_row(&proposal, || Ok(()))?,
        sequence + 1
    );
    let repaired = IndexReader::open(directory.path())?;
    assert_eq!(repaired.sequence(), sequence + 1);
    assert_eq!(repaired.lexical(&target_query)?, healthy_hit);
    assert_eq!(damaged.sequence(), sequence);
    assert_eq!(damaged.lexical(&target_query)?, (Vec::new(), false));
    assert_eq!(healthy.lexical(&target_query)?, healthy_hit);
    for control in [query(&["xgamma"], false), query(&["xabsent"], false)] {
        assert_eq!(repaired.lexical(&control)?, damaged.lexical(&control)?);
    }
    let unchanged = repaired.lexical(&query(&["xgamma"], false))?;
    assert_eq!(unchanged.0.len(), 1);
    assert_eq!(unchanged.0[0].citation, b"src/b.py:0");
    assert_eq!(
        repaired.lexical(&query(&["xabsent"], false))?,
        (Vec::new(), false)
    );
    assert_eq!(repaired.file(PATH)?, damaged.file(PATH)?);
    assert_eq!(repaired.file("src/b.py")?, damaged.file("src/b.py")?);
    IndexWriter::verify_snapshot(directory.path(), sequence + 1)?;
    Ok(())
}

#[test]
fn a_failed_batch_leaves_the_previous_publication_untouched() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut writer = two_files(directory.path())?;
    let mut oversized = entry("src/z.rs", "z", "rust", &[])?;
    oversized.chunks = (0..writer::MAX_CHUNKS_PER_FILE + 1)
        .map(|ordinal| ChunkEntry {
            stable_id: hash(&ordinal.to_string()),
            citation: vec![],
            terms: "xz".into(),
        })
        .collect();
    let error = writer.apply(Batch {
        files: vec![
            FileChange::Delete("src/a.rs".into()),
            upsert(entry("src/m.rs", "m", "rust", &["xm"])?),
            upsert(oversized),
        ],
        ..Default::default()
    });
    assert!(error.is_err());
    let reader = IndexReader::open(directory.path())?;
    assert_eq!(reader.sequence(), 1);
    assert!(reader.file("src/a.rs")?.is_some(), "the delete rolled back");
    assert!(
        reader.file("src/m.rs")?.is_none(),
        "the earlier insert rolled back"
    );
    assert!(reader.lexical(&query(&["xm"], true))?.0.is_empty());
    Ok(())
}

#[test]
fn handles_and_payloads_can_move_to_an_earlier_path_in_one_batch() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut writer = IndexWriter::create(directory.path())?;
    let mut original = entry("src/z.rs", "moved", "rust", &["xmoved"])?;
    original.handles = vec![Handle {
        kind: HandleKind::Artifact,
        value: b"id-1".to_vec(),
    }];
    writer.apply(Batch {
        files: vec![upsert(original.clone())],
        ..Default::default()
    })?;
    let mut moved = original;
    moved.path = "src/a.rs".into();
    writer.apply(Batch {
        files: vec![upsert(moved), FileChange::Delete("src/z.rs".into())],
        ..Default::default()
    })?;
    let reader = IndexReader::open(directory.path())?;
    assert_eq!(
        reader.handle(&Handle {
            kind: HandleKind::Artifact,
            value: b"id-1".to_vec()
        })?,
        Some("src/a.rs".into())
    );
    let file = reader.file("src/a.rs")?.expect("moved");
    assert_eq!(reader.payload(&file.payload)?, b"moved");
    Ok(())
}

#[test]
fn stat_refreshes_do_not_publish_and_batches_must_be_sorted() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut writer = two_files(directory.path())?;
    let commit = writer.apply(Batch {
        stats: vec![(
            "src/a.rs".into(),
            Some(FileStat {
                size: 13,
                modified_ns: 99,
                changed_ns: 100,
                file_id: vec![3],
                rules: hash("rules"),
            }),
        )],
        ..Default::default()
    })?;
    assert_eq!(commit.sequence, 1);
    let reader = IndexReader::open(directory.path())?;
    assert_eq!(
        reader
            .file("src/a.rs")?
            .and_then(|file| file.stat)
            .map(|stat| stat.modified_ns),
        Some(99)
    );
    drop(reader);
    let unsorted = writer.apply(Batch {
        files: vec![
            FileChange::Delete("src/b.py".into()),
            FileChange::Delete("src/a.rs".into()),
        ],
        ..Default::default()
    });
    assert!(unsorted.is_err());
    assert!(
        writer
            .apply(Batch {
                files: vec![FileChange::Delete("a\\b".into())],
                ..Default::default()
            })
            .is_err()
    );
    Ok(())
}

#[test]
fn predecessor_plain_index_marker_is_refused_before_reading_evidence() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let database = directory.path().join("index.sqlite3");
    let old = rusqlite::Connection::open(database)?;
    old.execute_batch(
        "PRAGMA application_id = 1095324248;
         PRAGMA user_version = 2;
         CREATE TABLE meta(key TEXT PRIMARY KEY, value NOT NULL);
         INSERT INTO meta VALUES ('format', 'airk-index/1'), ('sequence', 17);",
    )?;
    drop(old);
    for error in [
        IndexReader::open(directory.path())
            .err()
            .expect("predecessor reader must refuse"),
        IndexWriter::open(directory.path())
            .err()
            .expect("predecessor writer must refuse"),
    ] {
        assert!(error.is::<IncompatibleIndex>(), "{error:#}");
    }
    Ok(())
}

#[test]
fn a_database_of_another_format_is_refused() -> Result<()> {
    let directory = tempfile::tempdir()?;
    rusqlite::Connection::open(directory.path().join(DATABASE_FILE))?
        .execute_batch("CREATE TABLE something(x);")?;
    let error = IndexReader::open(directory.path()).err().expect("refused");
    assert!(error.is::<IncompatibleIndex>());
    assert!(
        IndexWriter::open(directory.path())
            .err()
            .expect("refused")
            .is::<IncompatibleIndex>()
    );
    assert!(
        IndexWriter::create(directory.path()).is_err(),
        "never overwrites"
    );
    Ok(())
}

#[test]
fn a_format_one_database_with_change_history_is_refused_for_rebuild() -> Result<()> {
    let directory = tempfile::tempdir()?;
    drop(two_files(directory.path())?);
    {
        let connection = rusqlite::Connection::open(directory.path().join(DATABASE_FILE))?;
        let tables: i64 = connection.query_row(
            "SELECT count(*) FROM sqlite_master WHERE name='changes'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(tables, 0, "format 2 keeps no change history table");
        connection.pragma_update(None, "user_version", 1)?;
    }
    assert!(
        IndexReader::open(directory.path())
            .err()
            .expect("refused")
            .is::<IncompatibleIndex>()
    );
    assert!(
        IndexWriter::open(directory.path())
            .err()
            .expect("refused")
            .is::<IncompatibleIndex>()
    );
    Ok(())
}

#[test]
fn payload_encoding_round_trips_and_detects_damage() -> Result<()> {
    let text = "repeat ".repeat(1000);
    let payload = EncodedPayload::encode(text.as_bytes())?;
    assert!(
        payload.stored_bytes() < text.len(),
        "repetitive text compresses"
    );
    assert_eq!(
        decode_payload(payload.encoding, payload.raw_bytes, &payload.body)?,
        text.as_bytes()
    );
    let tiny = EncodedPayload::encode(b"ab")?;
    assert_eq!(tiny.encoding, ENCODING_RAW);
    assert!(decode_payload(9, 2, b"ab").is_err());
    assert!(decode_payload(ENCODING_RAW, 3, b"ab").is_err());
    Ok(())
}

#[test]
fn caller_meta_publishes_atomically_and_engine_keys_are_refused() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut writer = IndexWriter::create(directory.path())?;
    let commit = writer.apply(Batch {
        meta: vec![("scope".into(), b"{\"a\":1}".to_vec())],
        ..Default::default()
    })?;
    assert_eq!(commit.sequence, 1, "a meta-only batch publishes");
    let reader = IndexReader::open(directory.path())?;
    assert_eq!(
        reader.meta("scope")?.as_deref(),
        Some(b"{\"a\":1}".as_slice())
    );
    assert_eq!(reader.meta("collection_state")?, None);
    for key in ["sequence", "format", "vector_rows"] {
        assert!(
            writer
                .apply(Batch {
                    meta: vec![(key.into(), b"1".to_vec())],
                    ..Default::default()
                })
                .is_err(),
            "engine key {key} accepted"
        );
    }
    assert_eq!(writer.sequence()?, 1);
    Ok(())
}

#[test]
fn an_annotation_changes_one_caller_value_beside_the_expected_publication() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut writer = two_files(directory.path())?;
    let before = IndexReader::open(directory.path())?;
    let note = |key: &str, value: &[u8]| Recorded {
        meta: vec![(key.into(), value.to_vec())],
        ..Default::default()
    };
    writer.record(1, &note("note", b"first"))?;
    assert_eq!(writer.sequence()?, 1, "an annotation never publishes");
    assert_eq!(before.meta("note")?, None);
    let after = IndexReader::open(directory.path())?;
    assert_eq!((after.sequence(), after.file_count()?), (1, 2));
    assert_eq!(after.meta("note")?.as_deref(), Some(b"first".as_slice()));
    assert!(
        writer.record(2, &note("note", b"moved")).is_err(),
        "the publication it describes is not the committed one"
    );
    for key in ["", "sequence", "format"] {
        assert!(writer.record(1, &note(key, b"1")).is_err(), "key {key:?}");
    }
    let last = IndexReader::open(directory.path())?;
    assert_eq!(last.meta("note")?.as_deref(), Some(b"first".as_slice()));
    Ok(())
}

fn values(size: u64, changed_ns: i64) -> FileStat {
    FileStat {
        size,
        modified_ns: 7,
        changed_ns,
        file_id: vec![9; 24],
        rules: hash("rules"),
    }
}

#[test]
fn file_values_are_stored_cleared_and_listed_without_publishing() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut writer = two_files(directory.path())?;
    let stored = IndexReader::open(directory.path())?.file_stats()?;
    assert_eq!(
        stored.get("src/a.rs").map(|stat| stat.changed_ns),
        Some(8),
        "the change time is a column of its own"
    );
    writer.record(
        1,
        &Recorded {
            stats: vec![
                ("src/a.rs".into(), Some(values(13, 50))),
                ("src/b.py".into(), None),
                ("src/never-stored.rs".into(), Some(values(1, 1))),
            ],
            ..Default::default()
        },
    )?;
    assert_eq!(writer.sequence()?, 1);
    let reader = IndexReader::open(directory.path())?;
    let stats = reader.file_stats()?;
    assert_eq!(
        stats.keys().collect::<Vec<_>>(),
        ["src/a.rs"],
        "a cleared file is left out, and a path without a row creates none"
    );
    assert_eq!(stats["src/a.rs"], values(13, 50));
    assert_eq!(reader.file("src/b.py")?.and_then(|file| file.stat), None);
    assert_eq!(reader.file_count()?, 2);
    for invalid in [
        FileStat {
            file_id: vec![],
            ..values(1, 1)
        },
        FileStat {
            file_id: vec![0; MAX_FILE_ID_BYTES + 1],
            ..values(1, 1)
        },
        values(u64::MAX, 1),
    ] {
        assert!(
            writer
                .apply(Batch {
                    stats: vec![("src/a.rs".into(), Some(invalid))],
                    ..Default::default()
                })
                .is_err()
        );
    }
    Ok(())
}

fn refusal(cause: &str, reason: &str) -> Refusal {
    Refusal {
        cause: cause.into(),
        reason: reason.into(),
        stat: values(4, 4),
    }
}

#[test]
fn refusals_are_written_and_forgotten_one_by_one() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut writer = two_files(directory.path())?;
    assert!(IndexReader::open(directory.path())?.refusals()?.is_empty());
    let commit = writer.apply(Batch {
        refusals: vec![
            (
                "art/logo.png".into(),
                Some(refusal("format", "binary data")),
            ),
            ("deck.bin".into(), Some(refusal("format", "binary data"))),
        ],
        ..Default::default()
    })?;
    assert_eq!(commit.sequence, 1, "refusals alone do not publish");
    let first = IndexReader::open(directory.path())?.refusals()?;
    assert_eq!(first.len(), 2);
    assert_eq!(first["deck.bin"], refusal("format", "binary data"));
    writer.record(
        1,
        &Recorded {
            refusals: vec![
                ("art/logo.png".into(), None),
                ("deck.bin".into(), Some(refusal("format", "NUL byte"))),
                ("never-stored.bin".into(), None),
            ],
            ..Default::default()
        },
    )?;
    let second = IndexReader::open(directory.path())?.refusals()?;
    assert_eq!(second.keys().collect::<Vec<_>>(), ["deck.bin"]);
    assert_eq!(second["deck.bin"].reason, "NUL byte");
    writer.apply(Batch::default())?;
    assert_eq!(
        IndexReader::open(directory.path())?.refusals()?.len(),
        1,
        "a batch without refusals keeps them"
    );
    for invalid in [
        vec![
            ("b".to_owned(), Some(refusal("format", "x"))),
            ("a".to_owned(), Some(refusal("format", "x"))),
        ],
        vec![("a".to_owned(), None), ("a".to_owned(), None)],
        vec![("a".to_owned(), Some(refusal("", "x")))],
        vec![("a".to_owned(), Some(refusal(&"c".repeat(33), "x")))],
        vec![(
            "a".to_owned(),
            Some(refusal("format", &"r".repeat(MAX_REFUSAL_REASON_BYTES + 1))),
        )],
        vec![("a\\b".to_owned(), Some(refusal("format", "x")))],
    ] {
        assert!(
            writer
                .apply(Batch {
                    refusals: invalid,
                    ..Default::default()
                })
                .is_err()
        );
    }
    assert_eq!(IndexReader::open(directory.path())?.refusals()?.len(), 1);
    Ok(())
}

/// Rows written through a second connection's triggers, which count every
/// row that the writer actually changes or that fail the transaction.
fn audit(directory: &std::path::Path) -> Result<rusqlite::Connection> {
    let connection = rusqlite::Connection::open(directory.join(DATABASE_FILE))?;
    connection.execute_batch(
        "CREATE TABLE audit(name TEXT NOT NULL);
         CREATE TRIGGER audit_files AFTER UPDATE ON files BEGIN INSERT INTO audit VALUES('files'); END;
         CREATE TRIGGER audit_refusals_insert AFTER INSERT ON refusals BEGIN INSERT INTO audit VALUES('refusals'); END;
         CREATE TRIGGER audit_refusals_update AFTER UPDATE ON refusals BEGIN INSERT INTO audit VALUES('refusals'); END;
         CREATE TRIGGER fail_meta BEFORE INSERT ON meta WHEN NEW.key='fail' BEGIN SELECT RAISE(ABORT,'injected failure'); END;",
    )?;
    Ok(connection)
}

fn audited(connection: &rusqlite::Connection) -> Result<Vec<String>> {
    let mut statement = connection.prepare("SELECT name FROM audit ORDER BY rowid")?;
    let names = statement
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    connection.execute("DELETE FROM audit", [])?;
    Ok(names)
}

#[test]
fn only_values_and_refusals_that_differ_are_written() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut writer = two_files(directory.path())?;
    let connection = audit(directory.path())?;
    let stored = IndexReader::open(directory.path())?.file_stats()?["src/a.rs"].clone();
    let observed = |stat: FileStat, reason: &str| Recorded {
        stats: vec![("src/a.rs".into(), Some(stat))],
        refusals: vec![("deck.bin".into(), Some(refusal("format", reason)))],
        ..Default::default()
    };
    writer.record(1, &observed(stored.clone(), "binary data"))?;
    assert_eq!(audited(&connection)?, ["refusals"], "a new refusal only");
    writer.record(1, &observed(stored.clone(), "binary data"))?;
    assert!(audited(&connection)?.is_empty(), "nothing differs");
    let moved = FileStat {
        rules: hash("other rules"),
        ..stored
    };
    writer.record(1, &observed(moved.clone(), "NUL byte"))?;
    assert_eq!(audited(&connection)?, ["files", "refusals"]);
    assert_eq!(
        IndexReader::open(directory.path())?.file_stats()?["src/a.rs"],
        moved,
        "the rules are part of the stored values"
    );
    Ok(())
}

#[test]
fn a_failed_final_write_keeps_the_stored_values_and_refusals() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut writer = two_files(directory.path())?;
    writer.apply(Batch {
        refusals: vec![("deck.bin".into(), Some(refusal("format", "binary data")))],
        ..Default::default()
    })?;
    let _connection = audit(directory.path())?;
    let before = IndexReader::open(directory.path())?;
    let (stats, refusals) = (before.file_stats()?, before.refusals()?);
    drop(before);
    let stats_change = vec![
        ("src/a.rs".to_owned(), Some(values(99, 99))),
        ("src/b.py".to_owned(), None),
    ];
    let refusals_change = vec![
        ("deck.bin".to_owned(), None),
        ("new.bin".to_owned(), Some(refusal("format", "NUL byte"))),
    ];
    let failing = vec![("fail".to_owned(), b"1".to_vec())];
    assert!(
        writer
            .apply(Batch {
                files: vec![upsert(entry("src/c.rs", "fn c() {}", "rust", &["xc"])?)],
                stats: stats_change.clone(),
                refusals: refusals_change.clone(),
                meta: failing.clone(),
                ..Default::default()
            })
            .is_err(),
        "the final batch failed after writing its values"
    );
    assert!(
        writer
            .record(
                1,
                &Recorded {
                    meta: failing,
                    stats: stats_change,
                    refusals: refusals_change,
                }
            )
            .is_err(),
        "the record failed after writing its values"
    );
    let after = IndexReader::open(directory.path())?;
    assert_eq!(after.sequence(), 1);
    assert_eq!(after.file_count()?, 2);
    assert_eq!(after.file_stats()?, stats);
    assert_eq!(after.refusals()?, refusals);
    Ok(())
}

/// A6: a deadline also ends one long statement, and the connection then
/// serves the next read as before.
#[test]
fn a_long_statement_ends_when_the_caller_stops() -> Result<()> {
    let directory = tempfile::tempdir()?;
    drop(two_files(directory.path())?);
    let reader = IndexReader::open(directory.path())?;
    let count = |reader: &IndexReader, rows: u32| -> Result<u32> {
        Ok(reader.connection.query_row(
            "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < ?1)
             SELECT count(*) FROM n",
            [rows],
            |row| row.get(0),
        )?)
    };
    let looks = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let seen = looks.clone();
    let stopped = move || seen.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= 2;
    let ended = reader.interruptible(stopped, |reader| count(reader, 1_000_000));
    let error = ended.expect_err("the statement was stopped");
    assert_eq!(
        error
            .downcast_ref::<rusqlite::Error>()
            .and_then(rusqlite::Error::sqlite_error_code),
        Some(rusqlite::ErrorCode::OperationInterrupted)
    );
    assert_eq!(looks.load(std::sync::atomic::Ordering::Relaxed), 3);
    assert_eq!(count(&reader, 100_000)?, 100_000);
    assert_eq!(looks.load(std::sync::atomic::Ordering::Relaxed), 3);
    Ok(())
}

/// A posting's files come in path order from inside one prefix, until the
/// caller has enough.
#[test]
fn a_walk_visits_the_named_files_of_a_prefix_in_order() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut writer = IndexWriter::create(directory.path())?;
    let mut files = Vec::new();
    for (path, language) in [
        ("a.rs", "rust"),
        ("src", "rust"),
        ("src-old/c.rs", "rust"),
        ("src/a.py", "python"),
        ("src/a.rs", "rust"),
        ("src/b.rs", "rust"),
        ("src0/z.rs", "rust"),
    ] {
        files.push(upsert(entry(path, "x", language, &["xone"])?));
    }
    writer.apply(Batch {
        files,
        ..Default::default()
    })?;
    let reader = IndexReader::open(directory.path())?;
    let rust = PathLookup::Selector(Selector {
        kind: SelectorKind::FactName,
        value: "name-of-rust".into(),
    });
    let walked = |lookup: &PathLookup, prefix: &str, most: usize| -> Result<(Vec<_>, bool)> {
        let mut seen = Vec::new();
        let finished = reader.walk(lookup, prefix, |path, language| {
            seen.push(format!("{path} {language}"));
            Ok(seen.len() < most)
        })?;
        Ok((seen, finished))
    };
    let both = ["src/a.rs rust", "src/b.rs rust"]
        .map(str::to_owned)
        .to_vec();
    assert_eq!(walked(&rust, "src/", 9)?, (both.clone(), true));
    assert_eq!(
        walked(&PathLookup::Language("rust".into()), "src/", 9)?,
        (both.clone(), true)
    );
    assert_eq!(
        walked(&PathLookup::Files, "src/", 9)?.0,
        ["src/a.py python", "src/a.rs rust", "src/b.rs rust"]
    );
    // The one that ends the walk is the last one read.
    assert_eq!(walked(&rust, "src/", 1)?, (both[..1].to_vec(), false));
    assert_eq!(walked(&rust, "", 9)?.0.len(), 6);
    assert_eq!(walked(&rust, "none/", 9)?, (vec![], true));
    Ok(())
}

/// A6: the files that hold one name are sorted inside one statement, before
/// the first of them reaches the caller, and time ends that work too.
#[test]
fn time_ends_a_posting_lookup_before_its_first_file() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut writer = IndexWriter::create(directory.path())?;
    let files = (0..1_500)
        .map(|n| {
            Ok(upsert(entry(
                &format!("f{n:04}.rs"),
                "x",
                "rust",
                &["xone"],
            )?))
        })
        .collect::<Result<_>>()?;
    writer.apply(Batch {
        files,
        ..Default::default()
    })?;
    let reader = IndexReader::open(directory.path())?;
    let named = PathLookup::Selector(Selector {
        kind: SelectorKind::FactName,
        value: "name-of-rust".into(),
    });
    let mut visited = 0;
    let ended = reader.interruptible(
        || true,
        |reader| {
            reader.walk(&named, "", |_, _| {
                visited += 1;
                Ok(true)
            })
        },
    );
    let error = ended.expect_err("the statement was stopped");
    assert_eq!(
        error
            .downcast_ref::<rusqlite::Error>()
            .and_then(rusqlite::Error::sqlite_error_code),
        Some(rusqlite::ErrorCode::OperationInterrupted)
    );
    assert_eq!(visited, 0);
    Ok(())
}

/// A unit's length is the number of terms the index stored for it.
#[test]
fn units_are_named_with_their_stored_length() -> Result<()> {
    let directory = tempfile::tempdir()?;
    drop(two_files(directory.path())?);
    let reader = IndexReader::open(directory.path())?;
    let mut files = Vec::new();
    reader.each_file(|file, path, language| {
        let mut lengths = Vec::new();
        reader.file_units(file, |row, length| {
            lengths.push((row, length));
            Ok(())
        })?;
        files.push((path.to_owned(), language.to_owned(), lengths));
        Ok(())
    })?;
    files.sort();
    let lengths = |place: usize| -> Vec<u64> { files[place].2.iter().map(|unit| unit.1).collect() };
    assert_eq!(
        (files[0].0.as_str(), files[0].1.as_str()),
        ("src/a.rs", "rust")
    );
    assert_eq!(lengths(0), [2, 1]);
    assert_eq!(files[1].0, "src/b.py");
    assert_eq!(lengths(1), [3]);
    let mut holding = Vec::new();
    reader.units_holding(&terms(&["xshared"]), |row| {
        holding.push(row);
        Ok(true)
    })?;
    holding.sort_unstable();
    let mut expected = vec![files[0].2[0].0, files[1].2[0].0];
    expected.sort_unstable();
    assert_eq!(holding, expected);
    Ok(())
}

#[test]
fn per_file_delete_and_update_statements_never_scan_tables_or_flush_fts_per_file() -> Result<()> {
    let directory = tempfile::tempdir()?;
    drop(two_files(directory.path())?);
    let connection = rusqlite::Connection::open(directory.path().join(DATABASE_FILE))?;
    let explain = |sql: &str, params: &[&dyn rusqlite::ToSql]| -> Result<Vec<String>> {
        let mut stmt = connection.prepare(&format!("EXPLAIN QUERY PLAN {sql}"))?;
        let plans = stmt
            .query_map(params, |row| row.get::<_, String>(3))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(plans)
    };
    let vdbe_opcodes = |sql: &str, params: &[&dyn rusqlite::ToSql]| -> Result<Vec<String>> {
        let mut stmt = connection.prepare(&format!("EXPLAIN {sql}"))?;
        let ops = stmt
            .query_map(params, |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(ops)
    };

    // Exact rowid delete on FTS5 (using the exact SQL constant prepared by
    // `writer::remove_file`) must be a single-row delete (`VFilter` -> `Close`
    // -> `VUpdate`, `usesStmtJournal=0`) with no `LIST SUBQUERY` or
    // `OpenEphemeral`/`RowSetAdd`/`VNext` multi-write loop. A multi-row
    // `WHERE rowid IN (SELECT ...)` delete opens a statement savepoint and
    // flushes FTS5 to disk for every removed file.
    let fts_plan = explain(writer::SQL_DELETE_FTS_BY_ROWID, &[&1i64])?;
    assert_eq!(
        fts_plan,
        vec!["SCAN fts VIRTUAL TABLE INDEX 0:=".to_string()],
        "FTS delete `{}` must delete by exact rowid with no subquery (avoids per-file FTS5 savepoint flushes)",
        writer::SQL_DELETE_FTS_BY_ROWID
    );
    let fts_ops = vdbe_opcodes(writer::SQL_DELETE_FTS_BY_ROWID, &[&1i64])?;
    assert!(
        fts_ops.iter().any(|op| op == "VFilter")
            && fts_ops.iter().any(|op| op == "Close")
            && fts_ops.iter().any(|op| op == "VUpdate"),
        "FTS delete `{}` must compile to single-row VFilter/Close/VUpdate: {fts_ops:?}",
        writer::SQL_DELETE_FTS_BY_ROWID
    );
    assert!(
        !fts_ops
            .iter()
            .any(|op| matches!(op.as_str(), "OpenEphemeral" | "RowSetAdd" | "VNext")),
        "FTS delete `{}` must not use a multi-row loop that triggers per-file FTS5 savepoint flushes: {fts_ops:?}",
        writer::SQL_DELETE_FTS_BY_ROWID
    );
    // Counter-check: the legacy multi-row subquery statement emits the multi-write
    // loop (OpenEphemeral/RowSetAdd/VNext) that triggers per-file savepoint flushes.
    let legacy_ops = vdbe_opcodes(
        "DELETE FROM fts WHERE rowid IN (SELECT id FROM chunks WHERE file_id=?1)",
        &[&1i64],
    )?;
    assert!(
        legacy_ops
            .iter()
            .any(|op| matches!(op.as_str(), "OpenEphemeral" | "RowSetAdd" | "VNext")),
        "expected legacy subquery FTS delete to emit multi-row VDBE loop: {legacy_ops:?}"
    );

    // Audit every per-file delete/update/upsert statement used by `remove_file`,
    // `write_observed`, and payload reclamation in `writer.rs` via their shared
    // constants: every plan must use an index SEARCH, never a full table SCAN.
    let digest = [0u8; 32];
    let file_id_bytes = [1u8; 8];
    let cause = "too_large";
    let reason = "exceeds limit";
    for (name, sql, params) in [
        (
            "SQL_FIND_FILE_FOR_REMOVAL",
            writer::SQL_FIND_FILE_FOR_REMOVAL,
            &[&"src/a.rs" as &dyn rusqlite::ToSql][..],
        ),
        (
            "SQL_SELECT_FILE_CHUNK_IDS",
            writer::SQL_SELECT_FILE_CHUNK_IDS,
            &[&1i64],
        ),
        (
            "SQL_DELETE_CHUNKS_BY_FILE",
            writer::SQL_DELETE_CHUNKS_BY_FILE,
            &[&1i64],
        ),
        (
            "SQL_DELETE_SELECTORS_BY_FILE",
            writer::SQL_DELETE_SELECTORS_BY_FILE,
            &[&1i64],
        ),
        (
            "SQL_DELETE_HANDLES_BY_FILE",
            writer::SQL_DELETE_HANDLES_BY_FILE,
            &[&1i64],
        ),
        (
            "SQL_DELETE_FILE_BY_ID",
            writer::SQL_DELETE_FILE_BY_ID,
            &[&1i64],
        ),
        (
            "SQL_DELETE_UNREFERENCED_PAYLOAD",
            writer::SQL_DELETE_UNREFERENCED_PAYLOAD,
            &[&digest.as_slice()],
        ),
        (
            "SQL_UPDATE_FILE_STATS",
            writer::SQL_UPDATE_FILE_STATS,
            &[
                &"src/a.rs",
                &1i64,
                &2i64,
                &3i64,
                &file_id_bytes.as_slice(),
                &digest.as_slice(),
            ],
        ),
        (
            "SQL_DELETE_REFUSAL",
            writer::SQL_DELETE_REFUSAL,
            &[&"src/a.rs"],
        ),
        (
            "SQL_UPSERT_REFUSAL",
            writer::SQL_UPSERT_REFUSAL,
            &[
                &"src/a.rs",
                &cause,
                &reason,
                &1i64,
                &2i64,
                &3i64,
                &file_id_bytes.as_slice(),
                &digest.as_slice(),
            ],
        ),
    ] {
        let plan = explain(sql, params)?;
        assert!(
            !plan.iter().any(|line| line.starts_with("SCAN ")),
            "statement {name} (`{sql}`) performed a full table scan: {plan:?}"
        );
    }
    Ok(())
}

#[test]
fn payload_reclamation_reports_every_32_payloads_and_rolls_back_on_error() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut writer = IndexWriter::create(directory.path())?;
    let mut files = Vec::new();
    for i in 0..40 {
        let path = format!("drop/file_{i:03}.rs");
        let body = format!("pub fn unique_payload_{i}() -> u32 {{ {i} }}\n");
        files.push(upsert(entry(&path, &body, "rust", &["xdrop"])?));
    }
    // Add 4 extra files sharing the same payload as file_000 to verify dedup.
    let shared_body = "pub fn unique_payload_0() -> u32 { 0 }\n";
    for i in 40..44 {
        let path = format!("drop/file_{i:03}.rs");
        files.push(upsert(entry(&path, shared_body, "rust", &["xdrop"])?));
    }
    files.push(upsert(entry(
        "keep/stay.rs",
        "pub fn stay() {}\n",
        "rust",
        &["xstay"],
    )?));
    files.sort_by(|a, b| a.path().cmp(b.path()));
    writer.apply(Batch {
        files,
        ..Default::default()
    })?;

    let deletes: Vec<FileChange> = (0..44)
        .map(|i| FileChange::Delete(format!("drop/file_{i:03}.rs")))
        .collect();

    // Aborting inside the payload reclamation callback rolls back everything
    // (files, chunks, FTS, and payloads).
    let mut saw_payload_before_abort = false;
    let aborted = writer.apply_with_progress(
        Batch {
            files: deletes.clone(),
            ..Default::default()
        },
        |event| match event {
            BatchProgress::FilesRemoved(_) => Ok(()),
            BatchProgress::PayloadsChecked(delta) => {
                assert_eq!(delta, 32);
                saw_payload_before_abort = true;
                anyhow::bail!("canceled mid-payload-check")
            }
        },
    );
    assert!(
        saw_payload_before_abort,
        "expected PayloadsChecked(32) callback before abort"
    );
    assert!(aborted.is_err());
    let reader = IndexReader::open(directory.path())?;
    assert_eq!(reader.sequence(), 1);
    assert_eq!(reader.file_count()?, 45);
    assert!(reader.file("drop/file_000.rs")?.is_some());
    drop(reader);

    // Committing reports exact 44 removed files (32 + 12) and 40 deduplicated
    // payloads (32 + 8), without double-counting files.
    let mut file_batches = Vec::new();
    let mut payload_batches = Vec::new();
    writer.apply_with_progress(
        Batch {
            files: deletes,
            ..Default::default()
        },
        |event| {
            match event {
                BatchProgress::FilesRemoved(d) => file_batches.push(d),
                BatchProgress::PayloadsChecked(d) => payload_batches.push(d),
            }
            Ok(())
        },
    )?;
    assert_eq!(file_batches, vec![32, 12]);
    assert_eq!(payload_batches, vec![32, 8]);
    writer.verify()?;
    let reader = IndexReader::open(directory.path())?;
    assert_eq!(reader.sequence(), 2);
    assert_eq!(reader.file_count()?, 1);
    Ok(())
}

#[test]
fn b6_shared_payloads_report_checked_keep_retained_data_and_rollback_on_abort() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut writer = IndexWriter::create(directory.path())?;
    let mut files = Vec::new();
    // 32 distinct payload bodies, each shared across an excluded file and a retained file.
    for i in 0..32 {
        let body = format!(
            "pub fn shared_boundary_body_{i:02}() -> u32 {{ {} }}\n",
            i + 100
        );
        files.push(upsert(entry(
            &format!("drop/f_{i:02}.rs"),
            &body,
            "rust",
            &["xshared"],
        )?));
        files.push(upsert(entry(
            &format!("keep/f_{i:02}.rs"),
            &body,
            "rust",
            &["xshared"],
        )?));
    }
    files.sort_by(|a, b| a.path().cmp(b.path()));
    writer.apply(Batch {
        files,
        ..Default::default()
    })?;

    let payload_count = || -> Result<i64> {
        let conn = rusqlite::Connection::open(directory.path().join("index.sqlite3"))?;
        Ok(conn.query_row("SELECT count(*) FROM payloads", [], |r| r.get(0))?)
    };
    assert_eq!(payload_count()?, 32);

    let deletes: Vec<FileChange> = (0..32)
        .map(|i| FileChange::Delete(format!("drop/f_{i:02}.rs")))
        .collect();

    // Abort at PayloadsChecked(32) -> full rollback (all 64 files & 32 payloads intact, sequence 1).
    let mut checked_before_abort = 0u64;
    let aborted = writer.apply_with_progress(
        Batch {
            files: deletes.clone(),
            ..Default::default()
        },
        |event| match event {
            BatchProgress::FilesRemoved(_) => Ok(()),
            BatchProgress::PayloadsChecked(delta) => {
                checked_before_abort += delta;
                anyhow::bail!("abort at payload check 32")
            }
        },
    );
    assert!(aborted.is_err());
    assert_eq!(checked_before_abort, 32);
    assert_eq!(payload_count()?, 32);
    let reader = IndexReader::open(directory.path())?;
    assert_eq!(reader.sequence(), 1);
    assert_eq!(reader.file_count()?, 64);
    assert!(reader.file("drop/f_00.rs")?.is_some());
    assert!(reader.file("keep/f_00.rs")?.is_some());
    drop(reader);

    // Commit -> 32 checked, 0 payloads deleted because every payload is still referenced by keep/*.
    let mut checked_batches = Vec::new();
    writer.apply_with_progress(
        Batch {
            files: deletes,
            ..Default::default()
        },
        |event| {
            if let BatchProgress::PayloadsChecked(delta) = event {
                checked_batches.push(delta);
            }
            Ok(())
        },
    )?;
    assert_eq!(checked_batches, vec![32]);
    assert_eq!(
        payload_count()?,
        32,
        "B6: zero shared payloads may be deleted"
    );
    writer.verify()?;
    let reader = IndexReader::open(directory.path())?;
    assert_eq!(reader.sequence(), 2);
    assert_eq!(reader.file_count()?, 32);
    for i in 0..32 {
        assert!(reader.file(&format!("drop/f_{i:02}.rs"))?.is_none());
        let kept = reader
            .file(&format!("keep/f_{i:02}.rs"))?
            .expect("retained file must survive");
        let bytes = reader.payload(&kept.payload)?;
        let text = std::str::from_utf8(&bytes)?;
        assert!(
            text.contains(&format!("shared_boundary_body_{i:02}")),
            "retained body corrupted for {i}"
        );
    }
    Ok(())
}

#[test]
fn removing_files_by_chunk_rowid_leaves_exact_surviving_index_and_rolls_back_on_error() -> Result<()>
{
    let directory = tempfile::tempdir()?;
    let mut writer = IndexWriter::create(directory.path())?;
    let shared_body = "shared payload text";
    let mut keep_shared = entry("keep/shared.rs", shared_body, "rust", &["xkeep", "xboth"])?;
    keep_shared.selectors.push(Selector {
        kind: SelectorKind::FactName,
        value: "keep_sym".into(),
    });
    let mut drop_shared = entry("drop/shared.rs", shared_body, "rust", &["xdrop", "xboth"])?;
    drop_shared.selectors.push(Selector {
        kind: SelectorKind::FactName,
        value: "drop_sym".into(),
    });
    let mut drop_unique = entry(
        "drop/unique.rs",
        "unique dropped body",
        "rust",
        &["xonlydrop"],
    )?;
    drop_unique.selectors.push(Selector {
        kind: SelectorKind::FactName,
        value: "only_drop_sym".into(),
    });
    writer.apply(Batch {
        files: vec![
            upsert(drop_shared),
            upsert(drop_unique),
            upsert(keep_shared.clone()),
        ],
        ..Default::default()
    })?;

    // Aborting inside on_removed rolls back the open transaction completely.
    let aborted = writer.apply_with_progress(
        Batch {
            files: vec![
                FileChange::Delete("drop/shared.rs".into()),
                FileChange::Delete("drop/unique.rs".into()),
            ],
            ..Default::default()
        },
        |_| anyhow::bail!("canceled mid-removal"),
    );
    assert!(aborted.is_err());
    let reader = IndexReader::open(directory.path())?;
    assert_eq!(reader.sequence(), 1);
    assert!(reader.file("drop/shared.rs")?.is_some());
    assert!(reader.file("drop/unique.rs")?.is_some());
    drop(reader);

    // Committing the deletes reports exact removed count and preserves surviving content.
    let mut reported = 0u64;
    writer.apply_with_progress(
        Batch {
            files: vec![
                FileChange::Delete("drop/shared.rs".into()),
                FileChange::Delete("drop/unique.rs".into()),
            ],
            ..Default::default()
        },
        |event| {
            if let BatchProgress::FilesRemoved(delta) = event {
                reported += delta;
            }
            Ok(())
        },
    )?;
    assert_eq!(reported, 2);
    writer.verify()?;

    let reader = IndexReader::open(directory.path())?;
    assert_eq!(reader.sequence(), 2);
    assert!(reader.file("drop/shared.rs")?.is_none());
    assert!(reader.file("drop/unique.rs")?.is_none());
    assert!(reader.file("keep/shared.rs")?.is_some());
    assert_eq!(
        reader.payload(&keep_shared.payload.digest)?,
        shared_body.as_bytes()
    );
    let dropped_hits = reader.lexical(&LexicalQuery {
        terms: terms(&["xdrop"]),
        path_prefix: None,
        paths: None,
        limit: 10,
        ranked: false,
    })?;
    assert!(dropped_hits.0.is_empty());
    let surviving_hits = reader.lexical(&LexicalQuery {
        terms: terms(&["xboth"]),
        path_prefix: None,
        paths: None,
        limit: 10,
        ranked: false,
    })?;
    assert_eq!(surviving_hits.0.len(), 1);
    assert_eq!(surviving_hits.0[0].path, "keep/shared.rs");
    assert!(
        reader
            .lookup(
                &PathLookup::Selector(Selector {
                    kind: SelectorKind::FactName,
                    value: "drop_sym".into(),
                }),
                "",
                None,
                10,
            )?
            .paths
            .is_empty()
    );
    assert_eq!(
        reader
            .lookup(
                &PathLookup::Selector(Selector {
                    kind: SelectorKind::FactName,
                    value: "keep_sym".into(),
                }),
                "",
                None,
                10,
            )?
            .paths,
        ["keep/shared.rs"]
    );
    Ok(())
}
