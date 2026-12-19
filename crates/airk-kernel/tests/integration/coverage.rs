// SPDX-License-Identifier: Apache-2.0
use airk_ingest::inventory::InventoryLimits;
use airk_kernel::Kernel;
use std::{fs, time::Duration};

#[test]
fn coverage_tracks_disk_hashes_removals_and_unknown_cache_without_indexing() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    fs::write(root.path().join("a.custom"), "first fixture")?;
    let kernel = Kernel::open(root.path(), Some(state.path().into()))?;
    assert!(kernel.coverage(false)?.percent.is_none());
    let unindexed = kernel.coverage(true)?;
    assert!(!unindexed.indexed);
    assert_eq!(
        (unindexed.eligible, unindexed.missing, unindexed.current),
        (1, 1, 0)
    );
    kernel.index()?;
    assert!(
        !kernel.coverage(false)?.scan_complete,
        "Publication invalidates prior-generation coverage"
    );
    let indexed = kernel.coverage(true)?;
    assert_eq!(indexed.percent, Some(100));
    assert_eq!(
        kernel.coverage(false)?.inventory_revision,
        indexed.inventory_revision
    );
    fs::write(root.path().join("a.custom"), "second fixture")?;
    fs::write(root.path().join("b.rs"), "fn new_fixture() {}")?;
    let changed = kernel.coverage(true)?;
    assert_eq!((changed.stale, changed.missing, changed.current), (1, 1, 0));
    fs::remove_file(root.path().join("a.custom"))?;
    assert_eq!(kernel.coverage(true)?.pending_removals, 1);
    kernel.index()?;
    assert_eq!(kernel.coverage(true)?.percent, Some(100));
    Ok(())
}

#[test]
fn eligibility_respects_shared_ignores_limits_documents_and_binary_fallback() -> anyhow::Result<()>
{
    let root = tempfile::tempdir()?;
    let state = root.path().join("separate-index-state");
    fs::write(root.path().join(".airkignore"), "ignored/\n.airkignore\n")?;
    fs::create_dir(root.path().join("ignored"))?;
    fs::write(root.path().join("ignored/private.txt"), "private fixture")?;
    fs::write(root.path().join(".env"), "secret fixture")?;
    fs::write(root.path().join("fallback.strange"), "searchable fixture")?;
    fs::write(
        root.path().join("drawing.svg"),
        "<svg><title>fixture</title></svg>",
    )?;
    fs::write(root.path().join("binary.dat"), [0, 255, 159])?;
    for filename in ["broken.pdf", "broken.docx", "broken.pptx", "broken.xlsx"] {
        fs::write(root.path().join(filename), [0, 255, 159])?;
    }
    fs::File::create(root.path().join("huge.txt"))?
        .set_len((airk_ingest::MAX_FILE_BYTES + 1) as u64)?;
    let kernel = Kernel::open(root.path(), Some(state))?;
    kernel.index()?;
    // Exercise the fresh inventory, a refresh with reusable classifications,
    // and the stored report for the same publication.
    for refresh in [true, true, false] {
        let report = kernel.coverage(refresh)?;
        assert!(report.scan_complete);
        assert_eq!(report.eligible, 5);
        assert_eq!(report.current, 2);
        assert_eq!(report.extraction_failed, 3);
        assert_eq!(report.unsupported, 2);
        assert_eq!(report.excluded, 1);
        assert_eq!(report.percent, Some(40));
    }
    Ok(())
}

#[test]
fn over_budget_documents_are_reported_without_blocking_other_sources() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let attributes = (0..1025)
        .map(|index| format!(" a{index}=\"v\""))
        .collect::<String>();
    fs::write(
        root.path().join("wide.svg"),
        format!("<svg{attributes}><title>wide</title></svg>"),
    )?;
    fs::write(root.path().join("broken.xml"), "<root><open></root>")?;
    fs::write(
        root.path().join("notes.md"),
        "# Zircon harbor\nZircon harbor notes.\n",
    )?;
    fs::write(
        root.path().join("drawing.svg"),
        "<svg><title>zircon drawing</title></svg>",
    )?;
    let kernel = Kernel::open(root.path(), Some(state.path().into()))?;
    for attempt in 0..2 {
        let started = std::time::Instant::now();
        let report = kernel.index()?;
        let codes = report
            .skipped
            .iter()
            .map(|file| (file.path.as_str(), file.code.as_deref()))
            .collect::<Vec<_>>();
        assert!(
            codes.contains(&("wide.svg", Some("extraction_budget_exceeded"))),
            "attempt {attempt}: {codes:?}"
        );
        assert!(
            codes.contains(&("broken.xml", Some("extraction_failed"))),
            "attempt {attempt}: {codes:?}"
        );
        // Rejection is prompt and repeatable; it never relies on the service watchdog.
        assert!(started.elapsed() < Duration::from_secs(60));
        let hits = kernel.search(&airk_core::SearchQuery {
            text: "zircon".into(),
            path_prefix: None,
            limit: 10,
            max_bytes: 8192,
        })?;
        let paths = hits
            .hits
            .iter()
            .map(|hit| hit.citation.path.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        assert!(paths.contains("notes.md") && paths.contains("drawing.svg"));
    }
    let coverage = kernel.coverage(true)?;
    assert_eq!(coverage.extraction_failed, 2);
    assert_eq!(coverage.extraction_budget_exceeded, 1);
    assert_eq!(coverage.current, 2);
    Ok(())
}

#[test]
fn empty_incomplete_and_capacity_limited_inventories_never_claim_full_coverage()
-> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let kernel = Kernel::open(root.path(), Some(state.path().into()))?;
    kernel.index()?;
    let empty = kernel.coverage(true)?;
    assert!(empty.scan_complete);
    assert_eq!((empty.eligible, empty.percent), (0, None));
    fs::write(root.path().join("one.txt"), "fixture")?;
    let partial = kernel.coverage_with_limits(
        true,
        InventoryLimits {
            candidates: 0,
            read_bytes: 1024,
            duration: Duration::from_secs(1),
        },
    )?;
    assert!(!partial.scan_complete);
    assert!(partial.budget_exhausted);
    assert_eq!(partial.percent, None);
    // Thirty-two 1 KiB inputs meet the documented first-batch threshold.
    // The 33rd crosses the configured corpus limit before it can publish.
    fs::remove_file(root.path().join("one.txt"))?;
    kernel.configure_scan_limits(airk_ingest::ScanLimits {
        corpus_bytes: 32 * 1024,
        ..kernel.scan_limits()?
    })?;
    let bytes = b"cedar granite evidence\n".repeat(64);
    let bytes = &bytes[..1024];
    for index in 0..33 {
        fs::write(root.path().join(format!("{index:02}.txt")), bytes)?;
    }
    let error = kernel.index().unwrap_err();
    assert!(format!("{error:#}").contains("33792 > 32768 eligible source bytes"));
    let blocked = kernel.coverage_with_limits(
        true,
        InventoryLimits {
            duration: Duration::from_secs(120),
            ..InventoryLimits::default()
        },
    )?;
    assert!(blocked.scan_complete);
    assert_eq!(blocked.eligible, 33);
    assert!((1..=32).contains(&blocked.current), "{blocked:?}");
    assert_eq!(blocked.capacity_blocked, 33 - blocked.current);
    assert_eq!(blocked.percent, Some((blocked.current * 100 / 33) as u8));
    assert_eq!(kernel.status()?.files as usize, blocked.current);
    Ok(())
}

#[test]
fn coverage_cache_is_bound_to_root_collection_and_tolerates_torn_data() -> anyhow::Result<()> {
    let first = tempfile::tempdir()?;
    let second = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    fs::write(first.path().join("one.txt"), "fixture")?;
    let kernel = Kernel::open(first.path(), Some(state.path().into()))?;
    kernel.coverage(true)?;
    let other = Kernel::open(second.path(), Some(state.path().into()))?;
    assert_eq!(other.coverage(false)?.inventory_revision, 0);
    fs::write(
        state.path().join("collections-1.2/default/coverage.json"),
        "{torn",
    )?;
    assert_eq!(kernel.coverage(false)?.percent, None);
    assert!(kernel.coverage(true)?.scan_complete);
    Ok(())
}
