// SPDX-License-Identifier: Apache-2.0
use airk_core::{SearchQuery, readiness::DiscoveryState};
use airk_kernel::Kernel;
use anyhow::Result;

fn unlinked_tempdir() -> Result<tempfile::TempDir> {
    // macOS exposes temporary paths through /var.
    Ok(tempfile::Builder::new().tempdir_in(std::env::temp_dir().canonicalize()?)?)
}

/// Compare independently exposed scalar output with detailed publication-bound observations.
fn assert_summary_parity(kernel: &Kernel) -> Result<()> {
    let status = kernel.status()?;
    let summary = kernel.status_summary()?;
    assert_eq!(summary["schema"], "airk.index.status/3");
    assert_eq!(summary["index_state"], "available");
    assert_eq!(summary["files"], status.files);
    assert_eq!(summary["generation"], status.generation);
    assert_eq!(
        summary["publication"]["token"],
        serde_json::to_value(
            status
                .publication
                .as_ref()
                .expect("published fixture")
                .token
        )?
    );
    assert_eq!(
        summary["discovery_readiness"]["state"],
        serde_json::to_value(status.discovery_readiness.state)?
    );
    Ok(())
}

#[test]
#[ignore = "large repository capacity qualification; run explicitly in release mode"]
fn twelve_thousand_files_publish_reopen_update_and_reclaim() -> Result<()> {
    let root = unlinked_tempdir()?;
    let data = unlinked_tempdir()?;
    for file in 0..12_000 {
        std::fs::write(
            root.path().join(format!("fixture_{file:05}.rs")),
            format!("pub fn fixture_{file:05}() -> usize {{ {file} }}\n"),
        )?;
    }
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    let cold = kernel.index()?;
    assert!(cold.maintenance_error.is_none(), "{cold:?}");
    assert_eq!(kernel.status()?.files, 12_000);
    let current = cold.current.unwrap();
    assert_eq!(current.changed_artifacts, 12_000);
    println!("large repository cold: {current:?}");
    drop(kernel);
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    assert_eq!(kernel.status()?.files, 12_000);
    assert_eq!(kernel.index()?.current.unwrap().changed_artifacts, 0);
    std::fs::write(
        root.path().join("fixture_00000.rs"),
        "pub fn changed_fixture() {}\n",
    )?;
    let changed = kernel.index()?;
    assert!(changed.maintenance_error.is_none());
    assert_eq!(changed.current.unwrap().changed_artifacts, 1);
    let result = kernel.search(&SearchQuery {
        text: "changed_fixture".into(),
        path_prefix: None,
        limit: 10,
        max_bytes: 4096,
    })?;
    assert_eq!(result.hits[0].citation.path, "fixture_00000.rs");
    std::fs::remove_file(root.path().join("fixture_11999.rs"))?;
    let removed = kernel.index()?;
    assert!(removed.maintenance_error.is_none());
    assert_eq!(kernel.status()?.files, 11_999);
    Ok(())
}

/// One publication whose units span several 32-unit embedding batches. Graph
/// insertion of one batch overlaps inference of the next; a unit text repeated
/// across a batch boundary must still share the first batch's graph node.
#[test]
fn public_runtime_indexes_updates_and_reads_current_evidence() -> Result<()> {
    let directory = unlinked_tempdir()?;
    let root = directory.path().join("source");
    std::fs::create_dir(&root)?;
    std::fs::write(root.join("a.txt"), "alpha original\n")?;
    std::fs::write(root.join("b.txt"), "beta retained\n")?;
    let kernel = Kernel::open(&root, Some(directory.path().join("state")))?;
    kernel.index()?;
    let before = kernel.status()?;
    assert_eq!(before.files, 2);
    assert_summary_parity(&kernel)?;
    assert!(
        directory
            .path()
            .join("state/collections-1.2/default/index.sqlite3")
            .is_file()
    );
    assert!(
        !directory
            .path()
            .join("state/collections-1.2/default/current.sqlite3")
            .exists()
    );
    let query = SearchQuery {
        text: "alpha".into(),
        path_prefix: None,
        limit: 10,
        max_bytes: 4096,
    };
    assert_eq!(kernel.search(&query)?.hits[0].text, "alpha original\n");
    kernel.index()?;
    assert_eq!(kernel.status()?.publication, before.publication);
    std::fs::write(root.join("a.txt"), "gamma changed\n")?;
    kernel.index()?;
    assert!(kernel.search(&query)?.hits.is_empty());
    assert_eq!(
        kernel.read_file("b.txt", 1, 1, 4096)?.hits[0].text,
        "beta retained\n"
    );
    std::fs::remove_file(root.join("a.txt"))?;
    kernel.index()?;
    assert_eq!(kernel.list_files("", 10, 4096)?.paths, ["b.txt"]);
    assert_eq!(kernel.status()?.files, 1);
    Ok(())
}

#[test]
fn scheduled_cold_scan_commits_bounded_batches_and_closes_discovery() -> Result<()> {
    let root = unlinked_tempdir()?;
    let data = unlinked_tempdir()?;
    for file in 0..40 {
        std::fs::write(
            root.path().join(format!("fixture_{file:02}.txt")),
            format!("distinct fixture {file:02}\n"),
        )?;
    }
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    let report = kernel.scheduled_index(false, false)?;
    assert_eq!(report.current.unwrap().changed_artifacts, 40);
    assert!(report.generation >= 3);
    assert!(report.first_ready_us.is_some());
    let status = kernel.status()?;
    assert_eq!(status.files, 40);
    assert_eq!(status.discovery_readiness.state, DiscoveryState::Ready);
    assert_eq!(status.discovery_readiness.total_artifacts, Some(40));
    assert_eq!(status.discovery_readiness.committed_artifacts, 40);
    let query = SearchQuery {
        text: "distinct fixture 39".into(),
        path_prefix: Some("fixture_39.txt".into()),
        limit: 10,
        max_bytes: 4096,
    };
    assert_eq!(
        kernel.search(&query)?.hits[0].citation.path,
        "fixture_39.txt"
    );
    drop(kernel);
    let reopened = Kernel::open(root.path(), Some(data.path().into()))?;
    assert_eq!(
        reopened.status()?.discovery_readiness.state,
        DiscoveryState::Ready
    );
    assert_eq!(reopened.index()?.current.unwrap().changed_artifacts, 0);
    Ok(())
}

#[test]
fn old_namespace_is_untouched_and_exact_tokens_and_cursors_expire() -> Result<()> {
    use airk_core::{discovery::DiscoveryOptions, evidence::EvidenceReadOptions};
    let root = unlinked_tempdir()?;
    let data = unlinked_tempdir()?;
    let old = data.path().join("collections/default");
    std::fs::create_dir_all(&old)?;
    std::fs::write(old.join("index.sqlite3"), "old index sentinel")?;
    std::fs::write(old.join("vector-policy.json"), "old policy sentinel")?;
    std::fs::write(root.path().join("a.txt"), "alpha\n")?;
    std::fs::write(root.path().join("b.txt"), "beta\n")?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.index()?;
    let first = kernel.read_file_conditional("a.txt", 1, 1, 4096, &Default::default())?;
    assert!(
        kernel
            .read_file_conditional(
                "a.txt",
                1,
                1,
                4096,
                &EvidenceReadOptions {
                    known_hash: Some("00".repeat(32).parse()?),
                    ..Default::default()
                }
            )
            .unwrap_err()
            .to_string()
            .contains("known_hash does not match")
    );
    let revision = first.read.publication.unwrap().token;
    let page = kernel.list_files_page("", 1, 4096, &Default::default())?;
    let cursor = page.page.cursor;
    std::fs::write(root.path().join("b.txt"), "gamma\n")?;
    kernel.index()?;
    assert!(
        kernel
            .read_file_conditional(
                "a.txt",
                1,
                1,
                4096,
                &EvidenceReadOptions {
                    revision: Some(revision),
                    ..Default::default()
                }
            )
            .is_err()
    );
    assert!(
        kernel
            .list_files_page(
                "",
                1,
                4096,
                &DiscoveryOptions {
                    minimal: false,
                    cursor,
                    ..Default::default()
                }
            )
            .is_err()
    );
    let unchanged = kernel.read_file_conditional(
        "a.txt",
        1,
        1,
        4096,
        &EvidenceReadOptions {
            if_evidence: first.read.validator,
            ..Default::default()
        },
    )?;
    assert!(unchanged.content.is_none());
    assert_eq!(
        std::fs::read_to_string(old.join("index.sqlite3"))?,
        "old index sentinel"
    );
    assert_eq!(
        std::fs::read_to_string(old.join("vector-policy.json"))?,
        "old policy sentinel"
    );
    assert!(
        kernel
            .history_availability(&airk_kernel::HistoryAvailabilityRequest {
                revision: None,
                cursor: None,
                limit: 1,
                max_bytes: 4096
            })
            .is_err()
    );
    assert!(kernel.checkpoints().is_err());
    Ok(())
}

#[test]
fn one_file_publication_work_does_not_expand_with_unchanged_corpus() -> Result<()> {
    for count in [8, 64] {
        let root = unlinked_tempdir()?;
        let data = unlinked_tempdir()?;
        for file in 0..count {
            std::fs::write(
                root.path().join(format!("original-{file:03}.txt")),
                format!("original stable fixture {file}\n"),
            )?;
        }
        let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
        let cold = kernel.index()?;
        assert_eq!(cold.current.unwrap().changed_artifacts, count);
        assert!(cold.maintenance_error.is_none());
        assert_eq!(kernel.index()?.current.unwrap().changed_artifacts, 0);
        std::fs::write(
            root.path().join("original-000.txt"),
            "replacement exact fixture\n",
        )?;
        let edit = kernel.index()?;
        assert_eq!(edit.indexed, 1);
        assert_eq!(edit.reused, count - 1);
        let work = edit.current.unwrap();
        assert_eq!(
            (
                work.changed_artifacts,
                work.lexical_documents,
                work.graph_records
            ),
            (1, 1, 0)
        );
        assert!(edit.maintenance_error.is_none());
        let directory = data.path().join("collections-1.2/default");
        let db = rusqlite::Connection::open_with_flags(
            directory.join("index.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let rows: (i64, i64) = db.query_row(
            "SELECT (SELECT count(*) FROM files), (SELECT count(*) FROM payloads)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let expected_rows = i64::try_from(count)?;
        assert_eq!(rows, (expected_rows, expected_rows));
        assert!(!directory.join("objects/sources").exists());
        assert_eq!(kernel.maintain_current()?.removed_files, 0);
    }
    Ok(())
}

#[test]
fn delayed_progressive_publication_keeps_captures_through_reopen() -> Result<()> {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let root = unlinked_tempdir()?;
    let data = unlinked_tempdir()?;
    for file in 0..65 {
        std::fs::write(
            root.path().join(format!("file_{file:02}.txt")),
            format!("authenticate original capture {file}\n").repeat(100),
        )?;
    }
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.configure_compression(airk_core::compression::CompressionMode::Automatic)?;
    let delayed = Arc::new(AtomicBool::new(false));
    let signal = delayed.clone();
    let observed = kernel.clone().with_index_progress(move |event| {
        if event.phase == "base_committed" && !signal.swap(true, Ordering::AcqRel) {
            // Retained inputs survive a delayed publication, compression and reopen. Unit tests force the time/size boundaries.
            std::thread::sleep(std::time::Duration::from_millis(2100));
        }
    });
    let report = observed.scheduled_index(false, false)?;
    assert!(delayed.load(Ordering::Acquire));
    assert!(report.maintenance_error.is_none(), "{report:?}");
    assert_eq!(
        kernel.status()?.discovery_readiness.state,
        DiscoveryState::Ready
    );
    drop(observed);
    drop(kernel);
    let reopened = Kernel::open(root.path(), Some(data.path().into()))?;
    let status = reopened.status()?;
    assert_eq!(status.files, 65);
    for file in 0..65 {
        let read = reopened.read_file(&format!("file_{file:02}.txt"), 1, 1, 4096)?;
        assert!(
            read.hits[0]
                .text
                .contains(&format!("original capture {file}\n"))
        );
    }
    let query = SearchQuery {
        text: "authenticate".into(),
        path_prefix: Some("file_64.txt".into()),
        limit: 1,
        max_bytes: 4096,
    };
    assert_eq!(
        reopened.search(&query)?.hits[0].citation.path,
        "file_64.txt"
    );
    assert_eq!(reopened.scheduled_index(false, false)?.reused, 65);
    assert!(!reopened.maintain_current()?.pending);
    Ok(())
}
