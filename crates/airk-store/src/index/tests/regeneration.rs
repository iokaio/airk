// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::current::semantic_work::{
    PendingArtifact, RecomputeBoundary, SEMANTIC_WORK_RESOURCE, SemanticWork,
    StaleVectorRegeneration,
};
use airk_core::readiness::{DefaultSearchPolicy, SemanticState};
use std::{collections::BTreeSet, path::Path};

const A: &str = "src/a.rs";
const B: &str = "src/b.py";

fn file(path: &str) -> FileVectors {
    let (source, units) = match path {
        A => ("fn alpha() {}", vec![unit(0, "shared")]),
        B => (
            "def gamma(): pass",
            vec![unit(0, "shared"), unit(1, "east")],
        ),
        _ => unreachable!("unknown fixture file"),
    };
    FileVectors {
        path: path.into(),
        source_hash: hash(source),
        units,
        failed: false,
    }
}

fn vector_batch(files: &[&str], vectors: Vec<(Sha256Digest, Vec<f32>)>) -> VectorBatch {
    VectorBatch {
        setup: setup(),
        files: files.iter().map(|path| file(path)).collect(),
        vectors,
    }
}

fn row_fixture(directory: &Path) -> Result<IndexWriter> {
    let mut writer = two_files(directory)?;
    assert!(writer.configure_vectors(Some(&setup()))?);
    writer.commit_vectors(vector_batch(
        &[A, B],
        vec![
            (hash("shared"), vec![1.0, 0.0]),
            (hash("east"), vec![0.0, 1.0]),
        ],
    ))?;
    Ok(writer)
}

fn resource(work: &SemanticWork) -> Result<ResourceChange> {
    Ok(ResourceChange {
        key: SEMANTIC_WORK_RESOURCE.into(),
        body: Some(work.canonical_bytes()?),
    })
}

fn begin(writer: &mut IndexWriter, job: u8, first_id: u64, paths: &[&str]) -> Result<SemanticWork> {
    let work = SemanticWork {
        version: 1,
        selection_digest: hash("fixture selection"),
        pipeline_digest: setup().pipeline,
        selected_artifacts: paths.len() as u64,
        completed_artifacts: 0,
        selected_units: None,
        completed_units: 0,
        all_units_countable: true,
        force_recompute: true,
        first_ready_unix_ms: 1,
        fully_ready_unix_ms: None,
        pending: paths
            .iter()
            .map(|path| PendingArtifact {
                path: (*path).into(),
                source_hash: file(path).source_hash,
                extraction_object: hash(path),
            })
            .collect(),
        failure: None,
        regeneration_job: Some(Sha256Digest::from_bytes([job; 32])),
        recompute_boundary: Some(RecomputeBoundary::plain(1, first_id)),
    };
    writer.apply(Batch {
        resources: vec![resource(&work)?],
        ..Default::default()
    })?;
    Ok(work)
}

fn finish_files(work: &SemanticWork, paths: &[&str]) -> SemanticWork {
    let mut after = work.clone();
    after
        .pending
        .retain(|item| !paths.contains(&item.path.as_str()));
    after.completed_artifacts += paths.len() as u64;
    after.fully_ready_unix_ms = after.pending.is_empty().then_some(2);
    after
}

fn publish(
    writer: &mut IndexWriter,
    work: &SemanticWork,
    after: &SemanticWork,
    batch: VectorBatch,
) -> Result<VectorCommit> {
    let sequence = writer.sequence()?;
    writer.commit_vectors_with_resources(
        batch,
        &[resource(after)?],
        Some(RegenerationGuard {
            sequence,
            generation: 1,
            work,
        }),
    )
}

#[test]
fn regeneration_refuses_stale_generation_superseded_manifest_and_changed_ready_source() -> Result<()>
{
    let directory = tempfile::tempdir()?;
    let mut writer = row_fixture(directory.path())?;
    // Ordinary submissions still cannot change the vector of a ready file.
    let ordinary =
        writer.commit_vectors(vector_batch(&[A], vec![(hash("shared"), vec![0.0, -1.0])]))?;
    assert_eq!((ordinary.files_stale, ordinary.rows_added), (1, 0));
    let work = begin(&mut writer, 11, 2, &[A, B])?;
    let sequence = writer.sequence()?;
    let raw = directory.path().join("vectors-1.f32");
    let before = std::fs::read(&raw)?;
    let after = finish_files(&work, &[A]);
    let replacement = vector_batch(&[A], vec![(hash("shared"), vec![0.0, -1.0])]);
    for (expected, generation) in [(sequence - 1, 1), (sequence, 2)] {
        let error = writer
            .commit_vectors_with_resources(
                replacement.clone(),
                &[resource(&after)?],
                Some(RegenerationGuard {
                    sequence: expected,
                    generation,
                    work: &work,
                }),
            )
            .unwrap_err();
        assert!(error.is::<StaleVectorRegeneration>(), "{error:#}");
        assert_eq!(
            crate::diagnostics::failure_code(&error).as_deref(),
            Some("vector_regeneration_stale")
        );
        assert_eq!(writer.sequence()?, sequence);
        assert_eq!(std::fs::read(&raw)?, before);
    }
    let new_job = begin(&mut writer, 12, 2, &[A, B])?;
    let superseded = writer.sequence()?;
    let error = publish(&mut writer, &work, &after, replacement.clone()).unwrap_err();
    assert!(error.is::<StaleVectorRegeneration>(), "{error:#}");
    assert_eq!(writer.sequence()?, superseded);
    assert_eq!(std::fs::read(&raw)?, before);

    let changed = "fn replaced() {}";
    writer.apply(Batch {
        files: vec![upsert(entry(A, changed, "rust", &["xreplaced"])?)],
        ..Default::default()
    })?;
    let mut current = file(A);
    current.source_hash = hash(changed);
    writer.commit_vectors(VectorBatch {
        setup: setup(),
        files: vec![current],
        vectors: vec![],
    })?;
    let edited = writer.sequence()?;
    let after = finish_files(&new_job, &[A]);
    let error = publish(&mut writer, &new_job, &after, replacement).unwrap_err();
    assert!(error.is::<StaleVectorRegeneration>(), "{error:#}");
    assert_eq!(writer.sequence()?, edited);
    assert_eq!(std::fs::read(&raw)?, before);
    let observed = IndexReader::open(directory.path())?;
    assert_eq!(observed.file(A)?.unwrap().source_hash, hash(changed));
    assert_eq!(observed.file(A)?.unwrap().vector_state, VectorState::Done);
    assert_eq!(observed.rows_for_paths(&[A.into(), B.into()])?, [0, 1]);
    Ok(())
}

#[test]
fn regeneration_defers_uncovered_shared_row_and_resumes_a_later_full_repair() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut writer = row_fixture(directory.path())?;
    let old_reader = IndexReader::open(directory.path())?;
    let subset = begin(&mut writer, 21, 2, &[A])?;
    let mut after = finish_files(&subset, &[A]);
    assert!(!writer.regeneration_key_is_covered(&hash("shared"), &subset)?);
    let denied = writer.sequence()?;
    let error = publish(
        &mut writer,
        &subset,
        &after,
        vector_batch(&[A], vec![(hash("shared"), vec![0.0, -1.0])]),
    )
    .unwrap_err();
    assert!(error.is::<StaleVectorRegeneration>(), "{error:#}");
    assert_eq!(writer.sequence()?, denied);
    assert_eq!(writer.vector_row(&hash("shared"))?, Some(0));
    let eligible = BTreeSet::from([A.to_owned()]);
    assert_eq!(writer.unreplaced_rows(2, &eligible, &[])?, 1);
    after.failure =
        Some("repair incomplete for 1 shared items outside the current selection".into());
    assert_eq!(
        publish(&mut writer, &subset, &after, vector_batch(&[A], vec![]))?.rows_added,
        0
    );
    let deferred = IndexReader::open(directory.path())?;
    let work = SemanticWork::from_bytes(&deferred.resource(SEMANTIC_WORK_RESOURCE)?.unwrap())?;
    let status = work.readiness(DefaultSearchPolicy::default());
    assert_eq!(status.state, SemanticState::Failed);
    assert_eq!(
        status.failure.as_deref(),
        Some("repair incomplete for 1 shared items outside the current selection")
    );
    assert_eq!(deferred.rows_for_paths(&[A.into()])?, [0]);
    assert_eq!(deferred.rows_for_paths(&[B.into()])?, [0, 1]);

    let full = begin(&mut writer, 22, 2, &[A, B])?;
    assert!(writer.regeneration_key_is_covered(&hash("shared"), &full)?);
    let partial = finish_files(&full, &[A]);
    let committed = publish(
        &mut writer,
        &full,
        &partial,
        vector_batch(&[A], vec![(hash("shared"), vec![0.0, -1.0])]),
    )?;
    assert_eq!((committed.rows_added, committed.files_done), (1, 1));
    assert_eq!(writer.vector_row(&hash("shared"))?, Some(2));
    IndexWriter::verify_snapshot(directory.path(), committed.sequence)?;
    assert_eq!(old_reader.rows_for_paths(&[A.into()])?, [0]);
    assert_eq!(
        old_reader.load_vectors()?.unwrap().row(0),
        Some([1.0, 0.0].as_slice())
    );

    // An interrupted next batch can leave an unswapped tail row in the file.
    drop(writer);
    {
        let mut interrupted = vectors::VectorFile::open_append(directory.path(), 1, &setup(), 3)?;
        interrupted.write_rows(3, [[-1.0, 0.0].as_slice()].into_iter())?;
        interrupted.sync()?;
    }
    let reopened = IndexReader::open(directory.path())?;
    assert_eq!(reopened.load_vectors()?.unwrap().rows(), 3);
    let resumed = SemanticWork::from_bytes(&reopened.resource(SEMANTIC_WORK_RESOURCE)?.unwrap())?;
    assert_eq!(resumed.pending.len(), 1);
    assert_eq!(resumed.pending[0].path, B);
    assert_eq!(reopened.rows_for_paths(&[B.into()])?, [1, 2]);
    assert_eq!(
        reopened.load_vectors()?.unwrap().row(1),
        Some([0.0, 1.0].as_slice())
    );
    let mut writer = IndexWriter::open(directory.path())?;
    let done = finish_files(&resumed, &[B]);
    let new_vectors = vec![(hash("east"), vec![1.0, 0.0])];
    assert_eq!(
        writer.unreplaced_rows(
            2,
            &BTreeSet::from([A.to_owned(), B.to_owned()]),
            &new_vectors
        )?,
        0
    );
    assert_eq!(
        publish(
            &mut writer,
            &resumed,
            &done,
            vector_batch(&[B], new_vectors)
        )?
        .rows_added,
        1
    );
    let current = IndexReader::open(directory.path())?;
    let work = SemanticWork::from_bytes(&current.resource(SEMANTIC_WORK_RESOURCE)?.unwrap())?;
    let status = work.readiness(DefaultSearchPolicy::default());
    assert_eq!(status.state, SemanticState::Ready);
    assert!(status.failure.is_none());
    assert_eq!(current.rows_for_paths(&[A.into()])?, [2]);
    assert_eq!(current.rows_for_paths(&[B.into()])?, [2, 3]);
    let matrix = current.load_vectors()?.unwrap();
    assert_eq!(matrix.row(2), Some([0.0, -1.0].as_slice()));
    assert_eq!(matrix.row(3), Some([1.0, 0.0].as_slice()));
    assert_eq!(writer.vector_row(&hash("shared"))?, Some(2));
    assert_eq!(current.units(B)?[0].embedding_key, hash("shared"));
    let sequence = writer.sequence()?;
    IndexWriter::verify_snapshot(directory.path(), sequence)?;
    let expected = br#"{"version":1,"generation":1,"slots":[0,1]}"#;
    assert_eq!(
        current.resource("vector-retired-slots")?.as_deref(),
        Some(expected.as_slice())
    );
    let corrupted = schema::open_writer(&directory.path().join(DATABASE_FILE))?;
    for body in [
        br#"{"version":1,"generation":1,"slots":[0]}"#.as_slice(),
        br#"{"version":1,"generation":1,"slots":[0,2]}"#.as_slice(),
        br#"{"version":1,"generation":1,"slots":[0,4]}"#.as_slice(),
    ] {
        corrupted.execute(
            "UPDATE resources SET body=?1 WHERE key='vector-retired-slots'",
            [body],
        )?;
        let error = IndexWriter::verify_snapshot(directory.path(), sequence).unwrap_err();
        assert!(
            error.is::<crate::current::PrivateIntegrityFailure>(),
            "{error:#}"
        );
    }
    corrupted.execute(
        "UPDATE resources SET body=?1 WHERE key='vector-retired-slots'",
        [expected.as_slice()],
    )?;
    drop(corrupted);
    drop(current);
    drop(reopened);
    drop(deferred);
    drop(old_reader);
    drop(writer);
    let sweep = IndexWriter::reclaim_vector_slots(directory.path(), |_| Ok(()))?;
    assert_eq!(
        (sweep.removed_files, sweep.removed_bytes, sweep.pending),
        (1, 16, false)
    );
    IndexWriter::verify_snapshot(directory.path(), sequence + 1)?;
    let compact = IndexReader::open(directory.path())?;
    assert_eq!(
        compact
            .vector_setup()?
            .map(|(_, generation, rows)| (generation, rows)),
        Some((2, 2))
    );
    assert!(compact.resource("vector-retired-slots")?.is_none());
    assert_eq!(compact.rows_for_paths(&[A.into()])?, [0]);
    assert_eq!(compact.rows_for_paths(&[B.into()])?, [0, 1]);
    assert_eq!(
        compact.load_vectors()?.unwrap().row(1),
        Some([1.0, 0.0].as_slice())
    );
    Ok(())
}

#[test]
fn repair_refuses_aliased_generation_without_a_public_path_or_write() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut writer = row_fixture(directory.path())?;
    let work = begin(&mut writer, 31, 2, &[A, B])?;
    let generation = directory.path().join("vectors-1.f32");
    let alias = directory.path().join("unrelated-owner-file");
    std::fs::hard_link(&generation, &alias)?;
    let sequence = writer.sequence()?;
    let before = std::fs::read(&alias)?;
    let error = publish(
        &mut writer,
        &work,
        &finish_files(&work, &[A, B]),
        vector_batch(&[A, B], vec![(hash("shared"), vec![0.0, -1.0])]),
    )
    .unwrap_err();
    assert!(error.is::<crate::current::PrivateIntegrityFailure>());
    let code = crate::diagnostics::failure_code(&error);
    assert_eq!(code.as_deref(), Some("index_retained_evidence_damaged"));
    assert!(!serde_json::to_string(&code)?.contains("vectors-1.f32"));
    assert!(format!("{error:#}").contains(generation.to_str().unwrap()));
    assert_eq!(writer.sequence()?, sequence);
    let reader = IndexReader::open(directory.path())?;
    assert_eq!(
        reader.resource(SEMANTIC_WORK_RESOURCE)?,
        Some(work.canonical_bytes()?)
    );
    assert_eq!(std::fs::read(&alias)?, before);
    assert_eq!(std::fs::read(&generation)?, before);
    assert!(IndexWriter::verify_snapshot(directory.path(), sequence).is_err());
    assert!(reader.load_vectors().is_err());
    Ok(())
}

#[test]
fn verify_reports_uncommitted_tail_and_sweep_reclaims_it_without_republishing() -> Result<()> {
    use std::io::Write;

    let directory = tempfile::tempdir()?;
    let writer = row_fixture(directory.path())?;
    let sequence = writer.sequence()?;
    let generation = directory.path().join("vectors-1.f32");
    let before = std::fs::read(&generation)?;
    let mut file = std::fs::OpenOptions::new().append(true).open(&generation)?;
    file.write_all(&[0; 13])?;
    file.sync_all()?;
    drop(file);
    assert_eq!(
        IndexWriter::verify_snapshot(directory.path(), sequence)?,
        13
    );

    let sweep = IndexWriter::reclaim_vector_slots(directory.path(), |_| -> Result<()> {
        anyhow::bail!("tail truncation must not allocate a new generation")
    })?;
    assert_eq!(sweep.removed_bytes, 13);
    assert_eq!(sweep.removed_files, 0);
    assert!(!sweep.pending);
    assert_eq!(std::fs::read(&generation)?, before);
    assert_eq!(IndexWriter::verify_snapshot(directory.path(), sequence)?, 0);
    Ok(())
}
