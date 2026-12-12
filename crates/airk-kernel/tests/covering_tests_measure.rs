// SPDX-License-Identifier: Apache-2.0
//! Measurement, not a regression: `covering_tests` on a real repository copy
//! (`docs/history/campaigns/arbiter/back-to-rust.md` Phase 1 step 1.7). Ignored by default; run with
//!
//! ```text
//! AIRK_MEASURE_ROOT=<repository copy> AIRK_MEASURE_CASES=<cases.json> AIRK_MEASURE_OUT=<new report.json> \
//!   cargo test -p airk-kernel --no-default-features --test covering_tests_measure -- --ignored --nocapture
//! ```
//!
//! `cases.json` is `[{"id": ..., "targets": ["path", ...]}, ...]`. The copy is indexed into a
//! fresh data folder beside the report, then every target is asked and the replies, with their
//! times, are written to the report. Scoring against the tests that really fail is done by
//! `scripts/arbiter-answer-eval/covering_tests_accuracy.py`.
use airk_core::agent_assist::TestsTarget;
use airk_kernel::Kernel;
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{path::PathBuf, time::Instant};

#[test]
#[ignore = "measurement on a real repository; see the module documentation"]
fn measure_covering_tests_on_a_repository_copy() -> Result<()> {
    let root = PathBuf::from(std::env::var("AIRK_MEASURE_ROOT").context("AIRK_MEASURE_ROOT")?);
    let cases: Vec<Value> = serde_json::from_slice(&std::fs::read(
        std::env::var("AIRK_MEASURE_CASES").context("AIRK_MEASURE_CASES")?,
    )?)?;
    let out = PathBuf::from(std::env::var("AIRK_MEASURE_OUT").context("AIRK_MEASURE_OUT")?);
    anyhow::ensure!(!out.exists(), "the report path already exists");
    let data = out.with_extension("data");
    std::fs::create_dir(&data)?;
    let kernel = Kernel::open(&root, Some(data.clone()))?;
    kernel.configure_vectors(false)?;
    let started = Instant::now();
    kernel.index()?;
    let index_seconds = started.elapsed().as_secs_f64();
    let mut rows = Vec::new();
    for case in &cases {
        for target in case["targets"].as_array().context("targets")? {
            let path = target.as_str().context("target path")?;
            let asked = Instant::now();
            let reply = kernel.covering_tests(&TestsTarget {
                path: path.into(),
                symbol: None,
            });
            let milliseconds = asked.elapsed().as_secs_f64() * 1000.0;
            rows.push(json!({
                "case": case["id"], "target": path, "milliseconds": milliseconds,
                "reply": reply.as_ref().ok(), "error": reply.err().map(|e| format!("{e:#}")),
            }));
        }
    }
    std::fs::write(
        &out,
        serde_json::to_vec_pretty(
            &json!({"root": root, "index_seconds": index_seconds, "rows": rows}),
        )?,
    )?;
    println!("wrote {} rows to {}", rows.len(), out.display());
    Ok(())
}

/// Measurement for Phase 1 step 1.8: how the catalog classifies every indexed file of a public
/// repository copy. `AIRK_MEASURE_ROOT` and `AIRK_MEASURE_OUT` as above; no cases file. The report
/// counts test files per catalog entry, with samples, the frameworks recognized in them and the
/// project files the catalog recognizes, for a reader to compare with the repository's own
/// documentation and CI.
#[test]
#[ignore = "measurement on a real repository; see the module documentation"]
fn measure_test_recognition_on_a_repository_copy() -> Result<()> {
    use airk_core::agent_assist::{FileRole, test_catalog};
    use std::collections::BTreeMap;
    let root = PathBuf::from(std::env::var("AIRK_MEASURE_ROOT").context("AIRK_MEASURE_ROOT")?);
    let out = PathBuf::from(std::env::var("AIRK_MEASURE_OUT").context("AIRK_MEASURE_OUT")?);
    anyhow::ensure!(!out.exists(), "the report path already exists");
    let data = out.with_extension("data");
    std::fs::create_dir(&data)?;
    let kernel = Kernel::open(&root, Some(data))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let catalog = test_catalog::catalog();
    let mut paths = Vec::new();
    let mut cursor = None;
    loop {
        let page = kernel.list_files_page(
            "",
            100,
            65_536,
            &airk_core::discovery::DiscoveryOptions {
                cursor: cursor.clone(),
                compact: false,
                minimal: false,
            },
        )?;
        paths.extend(page.paths);
        cursor = page.page.cursor;
        if cursor.is_none() {
            break;
        }
    }
    let mut entries: BTreeMap<String, Value> = BTreeMap::new();
    for path in &paths {
        let language = kernel.file_info(path)?.language;
        let Some(entry) = catalog.entry_for(&language) else {
            continue;
        };
        let row = entries.entry(entry.id.clone()).or_insert_with(
            || json!({"files": 0, "tests": 0, "test_samples": [], "frameworks": {}, "projects": []}),
        );
        row["files"] = json!(row["files"].as_u64().unwrap_or(0) + 1);
        if entry.is_project_file(path) && row["projects"].as_array().unwrap().len() < 20 {
            row["projects"].as_array_mut().unwrap().push(json!(path));
        }
        if test_catalog::role(path, &language) == FileRole::Test {
            row["tests"] = json!(row["tests"].as_u64().unwrap_or(0) + 1);
            if row["test_samples"].as_array().unwrap().len() < 12 {
                row["test_samples"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!(path));
            }
            let text = std::fs::read_to_string(root.join(path)).unwrap_or_default();
            if let Some(framework) = entry.framework_in(&text) {
                let count = row["frameworks"][&framework.id].as_u64().unwrap_or(0) + 1;
                row["frameworks"][&framework.id] = json!(count);
            }
        }
    }
    // Project files of any entry, wherever their language puts them (a .csproj is msbuild).
    let projects: Vec<&String> = paths
        .iter()
        .filter(|path| {
            catalog
                .entries
                .iter()
                .any(|entry| entry.is_project_file(path))
        })
        .take(40)
        .collect();
    std::fs::write(
        &out,
        serde_json::to_vec_pretty(
            &json!({"root": root, "files": paths.len(), "entries": entries, "project_files": projects}),
        )?,
    )?;
    println!("classified {} files into {}", paths.len(), out.display());
    Ok(())
}
