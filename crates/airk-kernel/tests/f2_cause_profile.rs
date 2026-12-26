// SPDX-License-Identifier: Apache-2.0
//! Ignored profiling harness for `Kernel::apply_source_policy` and its
//! post-publication steps on synthetic partially built indexes.
//!
//! Purpose:
//!   Time each step of applying a subtree exclusion (path lookup, location
//!   resolution, policy classification, resource preparation, plain-writer
//!   preparation, reader exclusion, per-statement SQLite transaction split,
//!   commit, and post-publication maintenance/inspection/audit/verify) with
//!   process CPU and OS read/write counters across corpus shapes and scales.
//!
//! Inputs (optional environment variables):
//!   AIRK_F2_SHAPES=small,large_chunks,equal_payloads,large_payloads
//!   AIRK_F2_SCALES=3000,10000,26000
//!   AIRK_F2_CACHE_KB=65536
//!   AIRK_F2_STEP_LIMIT_SECS=120
//!   AIRK_F2_BENCH_DIR=<temp directory> (defaults to `temp/f2-cause-bench`)
//!   AIRK_F2_FULL_EXPLAIN=1 (optional: print full VDBE EXPLAIN)
//!
//! Output:
//!   Structured stdout lines per shape and scale (wall ms, CPU ms, MB read/
//!   written, WAL size, and per-statement transaction split).
//!
//! Disk use:
//!   Bounded strictly below 4.5 GB (`MAX_DISK_BUDGET_BYTES`); each case and
//!   temporary database copy is deleted on drop, and the bench root is removed
//!   on exit.
//!
//! Command:
//!   cargo test -p airk-kernel --release --test f2_cause_profile -- --ignored --nocapture

use airk_core::{
    identity::Incarnation,
    index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, SourceRootId},
    service::ProjectRegistration,
    source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourcePolicy, SourceRoot},
};
use airk_kernel::{Kernel, RefreshRequest};
use airk_store::{
    FileStore,
    current::postings::Lookup,
    index::IndexWriter,
    service::{ProjectLease, registry::ServiceRegistry},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const MAX_DISK_BUDGET_BYTES: u64 = 4_500_000_000; // < 5 GB strict cap
const DEFAULT_BENCH_DIR: &str = "temp/f2-cause-bench";

#[derive(Clone, Copy, Debug, Default)]
struct ProcCounters {
    cpu_us: u64,
    read_bytes: u64,
    write_bytes: u64,
    read_ops: u64,
}

#[cfg(windows)]
fn sample_proc_counters() -> ProcCounters {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::Threading::{
            GetCurrentProcess, GetProcessIoCounters, GetProcessTimes, IO_COUNTERS,
        },
    };
    fn ft_to_us(ft: FILETIME) -> u64 {
        (((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)) / 10
    }
    let mut out = ProcCounters::default();
    unsafe {
        let handle = GetCurrentProcess();
        let mut creation = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let mut exit = creation;
        let mut kernel = creation;
        let mut user = creation;
        if GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) != 0 {
            out.cpu_us = ft_to_us(kernel).saturating_add(ft_to_us(user));
        }
        let mut io: IO_COUNTERS = std::mem::zeroed();
        if GetProcessIoCounters(handle, &mut io) != 0 {
            out.read_bytes = io.ReadTransferCount;
            out.write_bytes = io.WriteTransferCount;
            out.read_ops = io.ReadOperationCount;
        }
    }
    out
}

#[cfg(not(windows))]
fn sample_proc_counters() -> ProcCounters {
    ProcCounters::default()
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Default)]
struct Sample {
    wall_ms: f64,
    cpu_ms: f64,
    read_mb: f64,
    write_mb: f64,
    read_ops: u64,
    read_mb_s: f64,
}

fn measure<T>(f: impl FnOnce() -> Result<T>) -> Result<(T, Sample)> {
    let c0 = sample_proc_counters();
    let t0 = Instant::now();
    let val = f()?;
    let wall = t0.elapsed();
    let c1 = sample_proc_counters();
    let wall_s = wall.as_secs_f64();
    let read_b = c1.read_bytes.saturating_sub(c0.read_bytes);
    let write_b = c1.write_bytes.saturating_sub(c0.write_bytes);
    let cpu_us = c1.cpu_us.saturating_sub(c0.cpu_us);
    let read_mb = read_b as f64 / (1024.0 * 1024.0);
    let sample = Sample {
        wall_ms: wall_s * 1000.0,
        cpu_ms: cpu_us as f64 / 1000.0,
        read_mb,
        write_mb: write_b as f64 / (1024.0 * 1024.0),
        read_ops: c1.read_ops.saturating_sub(c0.read_ops),
        read_mb_s: if wall_s > 0.0005 {
            read_mb / wall_s
        } else {
            0.0
        },
    };
    Ok((val, sample))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Small,
    LargeChunks,
    EqualPayloads,
    LargePayloads,
}

impl Shape {
    fn as_str(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::LargeChunks => "large_chunks",
            Self::EqualPayloads => "equal_payloads",
            Self::LargePayloads => "large_payloads",
        }
    }
    fn parse(s: &str) -> Result<Self> {
        match s.trim() {
            "small" => Ok(Self::Small),
            "large_chunks" => Ok(Self::LargeChunks),
            "equal_payloads" => Ok(Self::EqualPayloads),
            "large_payloads" => Ok(Self::LargePayloads),
            other => anyhow::bail!("unknown shape: {other}"),
        }
    }
}

/// Deterministic fast PRNG (SplitMix64) for realistic diverse tokens without
/// pulling extra crates.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn pick<'a>(&mut self, items: &'a [&'a str]) -> &'a str {
        items[(self.next() as usize) % items.len()]
    }
}

const WORDS: &[&str] = &[
    "chapter",
    "paragraph",
    "binding",
    "chapter_index",
    "footnote",
    "citation",
    "manifest",
    "catalog",
    "edition",
    "section",
    "heading",
    "appendix",
    "glossary",
    "layout",
    "render",
    "typography",
    "margin",
    "pagination",
    "header",
    "footer",
    "table",
    "figure",
    "caption",
    "reference",
    "crossref",
    "bibliography",
    "colophon",
    "preface",
    "prologue",
    "epilogue",
    "manuscript",
    "draft",
    "revision",
    "snapshot",
    "archive",
    "bundle",
    "artifact",
    "fixture",
    "golden",
    "expected",
    "actual",
    "parser",
    "lexer",
    "token",
    "stream",
    "buffer",
    "encoder",
    "decoder",
    "validator",
    "schema",
    "record",
    "metadata",
    "summary",
    "outline",
    "toc",
    "stylesheet",
    "template",
    "fragment",
    "document",
    "volume",
    "folio",
    "quarto",
    "octavo",
    "imprint",
    "publisher",
    "author",
    "editor",
    "translator",
    "reviewer",
    "annotator",
    "comment",
    "margin_note",
    "callout",
    "admonition",
    "sidebar",
    "blockquote",
    "codeblock",
    "inline",
    "hyperlink",
    "anchor",
    "bookmark",
    "index_term",
    "entry",
    "subentry",
    "locator",
    "range",
    "span",
    "marker",
    "counter",
    "numbering",
    "roman",
    "arabic",
    "alpha",
    "decimal",
    "prefix",
    "suffix",
    "delimiter",
    "separator",
    "whitespace",
    "newline",
    "indent",
    "dedent",
    "alignment",
];

fn generate_rs_content(file_idx: usize, funcs: usize) -> String {
    let mut rng = Rng((file_idx as u64).wrapping_mul(0x517C_C1B7_2722_0A95) ^ 0xA5A5_1234);
    let mut out = String::with_capacity(funcs * 260);
    out.push_str(&format!(
        "// Synthetic fixture module_{file_idx:05}\nuse std::collections::BTreeMap;\n\n"
    ));
    for f in 0..funcs {
        let w1 = rng.pick(WORDS);
        let w2 = rng.pick(WORDS);
        let w3 = rng.pick(WORDS);
        let w4 = rng.pick(WORDS);
        let uid = (rng.next() & 0xFFFF_FFFF) as u32;
        out.push_str(&format!(
            "/// Documentation for {w1}_{w2}_{file_idx}_{f}: handles {w3} and {w4} (tag_{uid:08x}).\n\
             pub fn fn_{w1}_{file_idx}_{f}(input_{w2}: &str, count_{w3}: usize) -> usize {{\n\
             \x20   let label = \"{w1} {w2} {w3} {w4} tok_{uid:08x}\";\n\
             \x20   let mut acc = input_{w2}.len().saturating_add(count_{w3});\n\
             \x20   for part in label.split_whitespace() {{\n\
             \x20       acc = acc.wrapping_add(part.len());\n\
             \x20   }}\n\
             \x20   acc\n\
             }}\n\n"
        ));
    }
    out
}

fn generate_md_content(file_idx: usize, sections: usize) -> String {
    let mut rng = Rng((file_idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x55AA_9876);
    let mut out = String::with_capacity(sections * 480);
    out.push_str(&format!("# Fixture Document {file_idx:05}\n\n"));
    for s in 0..sections {
        let h1 = rng.pick(WORDS);
        let h2 = rng.pick(WORDS);
        let uid = (rng.next() & 0xFFFF_FFFF) as u32;
        out.push_str(&format!("## Section {s}: {h1} {h2} ({uid:08x})\n\n"));
        for _ in 0..4 {
            let a = rng.pick(WORDS);
            let b = rng.pick(WORDS);
            let c = rng.pick(WORDS);
            let d = rng.pick(WORDS);
            let e = rng.pick(WORDS);
            let t = (rng.next() & 0xFFFFF) as u32;
            out.push_str(&format!(
                "The {a} links to {b} while preserving {c}, {d}, and {e} reference_{t:05x} in file_{file_idx:05}.\n"
            ));
        }
        out.push('\n');
    }
    out
}

fn generate_high_entropy_doc(file_idx: usize, target_bytes: usize) -> String {
    let mut rng = Rng((file_idx as u64).wrapping_mul(0xD1B5_4A32_D192_ED03) ^ 0x1357_2468);
    let mut out = String::with_capacity(target_bytes + 128);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut line = 0usize;
    while out.len() < target_bytes {
        let mut buf = [0u8; 72];
        let mut pos = 0usize;
        while pos + 9 <= buf.len() {
            let v = rng.next();
            for shift in (0..8).rev() {
                buf[pos] = HEX[((v >> (shift * 4)) & 0xF) as usize];
                pos += 1;
            }
            buf[pos] = b' ';
            pos += 1;
        }
        buf[pos - 1] = b'\n';
        out.push_str(std::str::from_utf8(&buf[..pos]).unwrap());
        line += 1;
        if line.is_multiple_of(40) {
            out.push('\n');
        }
    }
    out
}

fn dir_size_bytes(path: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                if let Ok(md) = entry.metadata() {
                    if md.is_dir() {
                        stack.push(entry.path());
                    } else {
                        total = total.saturating_add(md.len());
                    }
                }
            }
        }
    }
    total
}

fn copy_index_files(src_index_dir: &Path, dst_dir: &Path) -> Result<()> {
    fs::create_dir_all(dst_dir)?;
    for name in ["index.sqlite3", "index.sqlite3-wal", "index.sqlite3-shm"] {
        let src = src_index_dir.join(name);
        if src.is_file() {
            fs::copy(&src, dst_dir.join(name))?;
        }
    }
    Ok(())
}

fn find_index_dir(data_root: &Path) -> Result<PathBuf> {
    let mut stack = vec![data_root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if dir.join("index.sqlite3").is_file() {
            return Ok(dir);
        }
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                stack.push(entry.path());
            }
        }
    }
    anyhow::bail!("index.sqlite3 not found under {}", data_root.display())
}

fn canonical_str(path: &Path) -> Result<String> {
    Ok(path
        .canonicalize()?
        .to_str()
        .context("non-UTF-8 canonical path")?
        .to_owned())
}

fn build_policy(
    source_dir: &Path,
    data_dir: &Path,
    collection: &str,
    deny_dir: &str,
) -> Result<SourcePolicy> {
    let root_canonical = canonical_str(source_dir)?;
    let data_canonical = canonical_str(data_dir)?;
    let binding = ProjectRegistration::new(
        root_canonical.clone(),
        data_canonical,
        collection.to_owned(),
    )?
    .binding;
    let root_id = SourceRootId::from_identity(Incarnation::from_bytes([11; 16]));
    Ok(SourcePolicy {
        schema: POLICY_SCHEMA.into(),
        index_id: IndexId::from_identity(Incarnation::from_bytes([12; 16])),
        owner_binding: binding,
        namespace: "collections-1.4".into(),
        collection: collection.to_owned(),
        epoch: CatalogRevision::INITIAL,
        roots: vec![SourceRoot {
            id: root_id,
            canonical_path: root_canonical,
            aliases: vec![],
            owner: true,
        }],
        positive_includes: None,
        denies: vec![DenyRule {
            source_root_id: root_id,
            kind: PathScope::Subtree,
            path: deny_dir.into(),
            rule_id: DenyId::from_identity(Incarnation::from_bytes([13; 16])),
            reason: DenyReason::Trim,
            created_epoch: CatalogRevision::INITIAL,
            size: None,
        }],
        generated_files: None,
    })
}

fn populate_corpus(source: &Path, shape: Shape, total_files: usize) -> Result<(usize, usize, u64)> {
    let excluded_count = (total_files * 8) / 10;
    let kept_count = total_files - excluded_count;
    let buckets = 32usize;
    for b in 0..buckets {
        fs::create_dir_all(source.join(format!("testdata/b{b:02}")))?;
        fs::create_dir_all(source.join(format!("src/b{b:02}")))?;
    }

    let equal_pool: Vec<String> = if shape == Shape::EqualPayloads {
        (0..20)
            .map(|k| generate_md_content(900_000 + k, 24))
            .collect()
    } else {
        Vec::new()
    };

    // For LargeChunks: ~3% of excluded files are large (~260 sections -> ~100-256 chunks each).
    // For LargePayloads: ~20% of excluded files have large high-entropy text payloads (~120 KB raw,
    // high zstd entropy so stored payload bodies spill across many 8 KiB SQLite overflow pages,
    // making index.sqlite3 several times larger than SQLite's 64 MiB cache_size).
    let large_every = if shape == Shape::LargeChunks { 33 } else { 0 };
    let big_payload_every = if shape == Shape::LargePayloads { 5 } else { 0 };

    let mut total_bytes = 0u64;
    for i in 0..kept_count {
        let bucket = i % buckets;
        let (path, content) = match shape {
            Shape::Small => {
                if i.is_multiple_of(2) {
                    (
                        source.join(format!("src/b{bucket:02}/mod_{i:05}.rs")),
                        generate_rs_content(i, 6),
                    )
                } else {
                    (
                        source.join(format!("src/b{bucket:02}/doc_{i:05}.md")),
                        generate_md_content(i, 4),
                    )
                }
            }
            Shape::LargeChunks => {
                if i.is_multiple_of(100) {
                    (
                        source.join(format!("src/b{bucket:02}/big_{i:05}.md")),
                        generate_md_content(i, 260),
                    )
                } else {
                    (
                        source.join(format!("src/b{bucket:02}/mod_{i:05}.rs")),
                        generate_rs_content(i, 6),
                    )
                }
            }
            Shape::EqualPayloads => {
                // Half share pool[0..10] with testdata/, half are unique.
                if i.is_multiple_of(2) {
                    (
                        source.join(format!("src/b{bucket:02}/shared_{i:05}.md")),
                        equal_pool[i % 10].clone(),
                    )
                } else {
                    (
                        source.join(format!("src/b{bucket:02}/uniq_{i:05}.rs")),
                        generate_rs_content(i, 5),
                    )
                }
            }
            Shape::LargePayloads => {
                if i.is_multiple_of(20) {
                    (
                        source.join(format!("src/b{bucket:02}/big_{i:05}.md")),
                        generate_high_entropy_doc(i, 120_000),
                    )
                } else {
                    (
                        source.join(format!("src/b{bucket:02}/mod_{i:05}.rs")),
                        generate_rs_content(i, 6),
                    )
                }
            }
        };
        total_bytes += content.len() as u64;
        fs::write(&path, content)?;
    }

    for j in 0..excluded_count {
        let idx = kept_count + j;
        let bucket = j % buckets;
        let (path, content) = match shape {
            Shape::Small => {
                if j.is_multiple_of(2) {
                    (
                        source.join(format!("testdata/b{bucket:02}/case_{j:05}.rs")),
                        generate_rs_content(idx, 6),
                    )
                } else {
                    (
                        source.join(format!("testdata/b{bucket:02}/case_{j:05}.md")),
                        generate_md_content(idx, 4),
                    )
                }
            }
            Shape::LargeChunks => {
                if large_every > 0 && j % large_every == 0 {
                    // ~260 sections (~130 KB) -> ~200-256 chunks per file.
                    (
                        source.join(format!("testdata/b{bucket:02}/large_{j:05}.md")),
                        generate_md_content(idx, 260),
                    )
                } else if j.is_multiple_of(2) {
                    (
                        source.join(format!("testdata/b{bucket:02}/case_{j:05}.rs")),
                        generate_rs_content(idx, 6),
                    )
                } else {
                    (
                        source.join(format!("testdata/b{bucket:02}/case_{j:05}.md")),
                        generate_md_content(idx, 5),
                    )
                }
            }
            Shape::EqualPayloads => {
                // Uses all 20 payloads: 0..10 also referenced in src/, 10..20 only in testdata/.
                (
                    source.join(format!("testdata/b{bucket:02}/dup_{j:05}.md")),
                    equal_pool[j % 20].clone(),
                )
            }
            Shape::LargePayloads => {
                if big_payload_every > 0 && j % big_payload_every == 0 {
                    // ~120 KB high-entropy text -> ~60-90 KB compressed blob -> ~8-12 overflow pages per payload.
                    (
                        source.join(format!("testdata/b{bucket:02}/blob_{j:05}.txt")),
                        generate_high_entropy_doc(idx, 120_000),
                    )
                } else {
                    (
                        source.join(format!("testdata/b{bucket:02}/case_{j:05}.txt")),
                        generate_high_entropy_doc(idx, 24_000),
                    )
                }
            }
        };
        total_bytes += content.len() as u64;
        fs::write(&path, content)?;
    }

    Ok((kept_count, excluded_count, total_bytes))
}

#[allow(dead_code)]
struct DbStats {
    files: i64,
    chunks: i64,
    max_chunks_per_file: i64,
    selectors: i64,
    handles: i64,
    payloads: i64,
    fts_data_bytes: i64,
    db_bytes: u64,
    wal_bytes: u64,
}

fn inspect_db(index_dir: &Path) -> Result<DbStats> {
    let db_path = index_dir.join("index.sqlite3");
    let wal_path = index_dir.join("index.sqlite3-wal");
    let db_bytes = fs::metadata(&db_path).map_or(0, |m| m.len());
    let wal_bytes = fs::metadata(&wal_path).map_or(0, |m| m.len());
    let conn = Connection::open_with_flags(
        &db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let files: i64 = conn.query_row("SELECT count(*) FROM files", [], |r| r.get(0))?;
    let chunks: i64 = conn.query_row("SELECT count(*) FROM chunks", [], |r| r.get(0))?;
    let max_chunks_per_file: i64 = conn.query_row(
        "SELECT COALESCE(MAX(cnt), 0) FROM (SELECT count(*) AS cnt FROM chunks GROUP BY file_id)",
        [],
        |r| r.get(0),
    )?;
    let selectors: i64 = conn.query_row("SELECT count(*) FROM selectors", [], |r| r.get(0))?;
    let handles: i64 = conn.query_row("SELECT count(*) FROM handles", [], |r| r.get(0))?;
    let payloads: i64 = conn.query_row("SELECT count(*) FROM payloads", [], |r| r.get(0))?;
    let fts_data_bytes: i64 = conn.query_row(
        "SELECT COALESCE(SUM(length(block)), 0) FROM fts_data",
        [],
        |r| r.get(0),
    )?;
    Ok(DbStats {
        files,
        chunks,
        max_chunks_per_file,
        selectors,
        handles,
        payloads,
        fts_data_bytes,
        db_bytes,
        wal_bytes,
    })
}

fn explain_plan(conn: &Connection, sql: &str) -> Result<String> {
    let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}"))?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(3))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.join(" | "))
}

fn explain_vdbe_summary(conn: &Connection, sql: &str) -> Result<String> {
    let mut stmt = conn.prepare(&format!("EXPLAIN {sql}"))?;
    let ops = stmt
        .query_map([], |r| {
            let p4 = r
                .get_ref(4)
                .ok()
                .and_then(|v| v.as_str().ok())
                .unwrap_or("")
                .to_owned();
            Ok(format!(
                "{}:{}({})",
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                p4
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(ops
        .into_iter()
        .filter(|s| {
            s.contains("VFilter")
                || s.contains("VNext")
                || s.contains("VUpdate")
                || s.contains("OpenEphemeral")
                || s.contains("Rewind")
                || s.contains("SeekGE")
                || s.contains("IdxGE")
        })
        .collect::<Vec<_>>()
        .join(" -> "))
}

fn print_full_vdbe(conn: &Connection, label: &str, sql: &str) -> Result<()> {
    println!("--- FULL EXPLAIN {label}: {sql}");
    let mut stmt = conn.prepare(&format!("EXPLAIN {sql}"))?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let addr: i64 = r.get(0)?;
        let opcode: String = r.get(1)?;
        let p1: i64 = r.get(2)?;
        let p2: i64 = r.get(3)?;
        let p3: i64 = r.get(4)?;
        let p4 = r
            .get_ref(5)
            .ok()
            .and_then(|v| v.as_str().ok())
            .unwrap_or("")
            .to_owned();
        let p5: i64 = r.get(6)?;
        println!("  {addr:3} {opcode:<16} p1={p1:<4} p2={p2:<4} p3={p3:<4} p4={p4:?} p5={p5}");
    }
    Ok(())
}

#[derive(Default)]
struct TxBreakdown {
    find_file_ms: f64,
    select_chunks_ms: f64,
    delete_fts_ms: f64,
    delete_chunks_ms: f64,
    delete_selectors_ms: f64,
    delete_handles_ms: f64,
    delete_file_ms: f64,
    delete_payloads_ms: f64,
    rest_ms: f64,
    commit_ms: f64,
    find_file_read_b: u64,
    select_chunks_read_b: u64,
    delete_fts_read_b: u64,
    delete_chunks_read_b: u64,
    delete_selectors_read_b: u64,
    delete_handles_read_b: u64,
    delete_file_read_b: u64,
    delete_payloads_read_b: u64,
    commit_read_b: u64,
    total: Sample,
    removed_files: usize,
    removed_chunks: usize,
    retired_payloads_checked: usize,
    wal_after_bytes: u64,
    fts_data_rows_after: i64,
    fts_data_mb_after: f64,
    aborted_at_file: Option<usize>,
}

fn open_airk_writer_conn_with_cache(db_path: &Path, cache_kib: i64) -> Result<Connection> {
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.execute_batch(&format!(
        "PRAGMA synchronous=FULL; PRAGMA temp_store=MEMORY; PRAGMA cache_size=-{cache_kib}; PRAGMA foreign_keys=OFF;"
    ))?;
    Ok(conn)
}

fn open_airk_writer_conn(db_path: &Path) -> Result<Connection> {
    open_airk_writer_conn_with_cache(db_path, 65536)
}

fn profile_tx_split(
    index_dir: &Path,
    excluded_paths: &[String],
    use_old_fts_subquery: bool,
    cache_kib: i64,
    step_limit: Duration,
) -> Result<TxBreakdown> {
    let db_path = index_dir.join("index.sqlite3");
    let wal_path = index_dir.join("index.sqlite3-wal");
    let mut conn = open_airk_writer_conn_with_cache(&db_path, cache_kib)?;

    let mut out = TxBreakdown::default();
    let (_, total_sample) = measure(|| -> Result<()> {
        let started = Instant::now();
        let tx = conn.transaction()?;

        let mut retired: Vec<Vec<u8>> = Vec::with_capacity(excluded_paths.len());
        {
            let mut find_file = tx.prepare_cached("SELECT id,payload FROM files WHERE path=?1")?;
            let mut select_chunks = tx.prepare_cached("SELECT id FROM chunks WHERE file_id=?1")?;
            let mut del_fts_rowid = tx.prepare_cached("DELETE FROM fts WHERE rowid=?1")?;
            let mut del_fts_subquery = tx.prepare_cached(
                "DELETE FROM fts WHERE rowid IN (SELECT id FROM chunks WHERE file_id=?1)",
            )?;
            let mut del_chunks = tx.prepare_cached("DELETE FROM chunks WHERE file_id=?1")?;
            let mut del_selectors = tx.prepare_cached("DELETE FROM selectors WHERE file_id=?1")?;
            let mut del_handles = tx.prepare_cached("DELETE FROM handles WHERE file_id=?1")?;
            let mut del_file = tx.prepare_cached("DELETE FROM files WHERE id=?1")?;

            let mut chunk_ids: Vec<i64> = Vec::new();
            for (idx, path) in excluded_paths.iter().enumerate() {
                if idx.is_multiple_of(64) && started.elapsed() >= step_limit {
                    out.aborted_at_file = Some(idx);
                    break;
                }

                let r0 = sample_proc_counters().read_bytes;
                let t = Instant::now();
                let row: Option<(i64, Vec<u8>)> = find_file
                    .query_row([path], |r| Ok((r.get(0)?, r.get(1)?)))
                    .optional()?;
                out.find_file_ms += t.elapsed().as_secs_f64() * 1000.0;
                out.find_file_read_b += sample_proc_counters().read_bytes.saturating_sub(r0);

                let Some((id, payload)) = row else {
                    continue;
                };

                if use_old_fts_subquery {
                    let r0 = sample_proc_counters().read_bytes;
                    let t = Instant::now();
                    let n = del_fts_subquery.execute([id])?;
                    out.delete_fts_ms += t.elapsed().as_secs_f64() * 1000.0;
                    out.delete_fts_read_b += sample_proc_counters().read_bytes.saturating_sub(r0);
                    out.removed_chunks += n;
                } else {
                    chunk_ids.clear();
                    let r0 = sample_proc_counters().read_bytes;
                    let t = Instant::now();
                    {
                        let mut rows = select_chunks.query([id])?;
                        while let Some(r) = rows.next()? {
                            chunk_ids.push(r.get::<_, i64>(0)?);
                        }
                    }
                    out.select_chunks_ms += t.elapsed().as_secs_f64() * 1000.0;
                    out.select_chunks_read_b +=
                        sample_proc_counters().read_bytes.saturating_sub(r0);

                    let r0 = sample_proc_counters().read_bytes;
                    let t = Instant::now();
                    for &cid in &chunk_ids {
                        del_fts_rowid.execute([cid])?;
                    }
                    out.delete_fts_ms += t.elapsed().as_secs_f64() * 1000.0;
                    out.delete_fts_read_b += sample_proc_counters().read_bytes.saturating_sub(r0);
                    out.removed_chunks += chunk_ids.len();
                }

                let r0 = sample_proc_counters().read_bytes;
                let t = Instant::now();
                del_chunks.execute([id])?;
                out.delete_chunks_ms += t.elapsed().as_secs_f64() * 1000.0;
                out.delete_chunks_read_b += sample_proc_counters().read_bytes.saturating_sub(r0);

                let r0 = sample_proc_counters().read_bytes;
                let t = Instant::now();
                del_selectors.execute([id])?;
                out.delete_selectors_ms += t.elapsed().as_secs_f64() * 1000.0;
                out.delete_selectors_read_b += sample_proc_counters().read_bytes.saturating_sub(r0);

                let r0 = sample_proc_counters().read_bytes;
                let t = Instant::now();
                del_handles.execute([id])?;
                out.delete_handles_ms += t.elapsed().as_secs_f64() * 1000.0;
                out.delete_handles_read_b += sample_proc_counters().read_bytes.saturating_sub(r0);

                let r0 = sample_proc_counters().read_bytes;
                let t = Instant::now();
                del_file.execute([id])?;
                out.delete_file_ms += t.elapsed().as_secs_f64() * 1000.0;
                out.delete_file_read_b += sample_proc_counters().read_bytes.saturating_sub(r0);

                retired.push(payload);
                out.removed_files += 1;
            }
        }

        if out.aborted_at_file.is_some() {
            tx.rollback()?;
            return Ok(());
        }

        {
            let r0 = sample_proc_counters().read_bytes;
            let t = Instant::now();
            let mut del_payload = tx.prepare_cached(
                "DELETE FROM payloads WHERE digest=?1 AND NOT EXISTS (SELECT 1 FROM files WHERE payload=?1)",
            )?;
            for (idx, digest) in retired.iter().enumerate() {
                if idx.is_multiple_of(256) && started.elapsed() >= step_limit {
                    out.aborted_at_file = Some(excluded_paths.len() + idx);
                    break;
                }
                del_payload.execute([digest.as_slice()])?;
                out.retired_payloads_checked += 1;
            }
            out.delete_payloads_ms = t.elapsed().as_secs_f64() * 1000.0;
            out.delete_payloads_read_b = sample_proc_counters().read_bytes.saturating_sub(r0);
        }
        if out.aborted_at_file.is_some() {
            tx.rollback()?;
            return Ok(());
        }

        {
            let t = Instant::now();
            tx.execute("DELETE FROM resources WHERE key=?1", ["analysis"])?;
            let seq: i64 =
                tx.query_row("SELECT value FROM meta WHERE key='sequence'", [], |r| {
                    r.get(0)
                })?;
            tx.execute(
                "INSERT INTO meta(key,value) VALUES('sequence',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![seq + 1],
            )?;
            out.rest_ms = t.elapsed().as_secs_f64() * 1000.0;
        }

        let r0 = sample_proc_counters().read_bytes;
        let t = Instant::now();
        tx.commit()?;
        out.commit_ms = t.elapsed().as_secs_f64() * 1000.0;
        out.commit_read_b = sample_proc_counters().read_bytes.saturating_sub(r0);
        Ok(())
    })?;
    out.total = total_sample;
    out.wal_after_bytes = fs::metadata(&wal_path).map_or(0, |m| m.len());
    out.fts_data_rows_after = conn
        .query_row("SELECT count(*) FROM fts_data", [], |r| r.get(0))
        .unwrap_or(0);
    out.fts_data_mb_after = conn
        .query_row(
            "SELECT COALESCE(SUM(length(block)), 0) FROM fts_data",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0) as f64
        / (1024.0 * 1024.0);
    Ok(out)
}

struct CleanupGuard(PathBuf);
impl Drop for CleanupGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run_case(
    bench_root: &Path,
    shape: Shape,
    total_files: usize,
    step_limit: Duration,
) -> Result<()> {
    let case_dir = bench_root.join(format!("{}_{}", shape.as_str(), total_files));
    if case_dir.exists() {
        fs::remove_dir_all(&case_dir)?;
    }
    fs::create_dir_all(&case_dir)?;
    let _cleanup = CleanupGuard(case_dir.clone());

    let source_dir = case_dir.join("source");
    let data_base = case_dir.join("data_base");
    let runtime_dir = case_dir.join("runtime");
    fs::create_dir_all(&source_dir)?;
    fs::create_dir_all(&data_base)?;
    fs::create_dir_all(&runtime_dir)?;

    let service_id = Incarnation::from_bytes([77; 16]);
    let mut registry = ServiceRegistry::open(&runtime_dir, service_id)?;
    let _bound =
        airk_store::service::data_scope::bind(&data_base, &runtime_dir, registry.incarnation()?)?;
    let registration = ProjectRegistration::new(
        canonical_str(&source_dir)?,
        canonical_str(&data_base)?,
        "f2bench".into(),
    )?;
    registry.register(&registration)?;
    let mut lease = ProjectLease::acquire(&runtime_dir, registration.binding)?;
    let _epoch = registry.admit_worker(&mut lease)?;

    println!("\n======================================================================");
    println!(
        "CASE: shape={} files={} (step_limit={}s)",
        shape.as_str(),
        total_files,
        step_limit.as_secs()
    );
    println!("======================================================================");

    let generate_files = total_files.saturating_add(1600);
    let ((kept, excluded, source_bytes), pop_s) =
        measure(|| populate_corpus(&source_dir, shape, generate_files))?;
    println!(
        "populate: target={} generated={} kept={} excluded={} source_mb={:.1} wall_ms={:.1}",
        total_files,
        generate_files,
        kept,
        excluded,
        source_bytes as f64 / (1024.0 * 1024.0),
        pop_s.wall_ms
    );

    // Add a 2 MiB sentinel so discovery trips `corpus_bytes` after committing
    // the preceding progressive batches (~target files, ~80% under testdata/).
    let overflow_size: usize = 2 * 1024 * 1024;
    let overflow_bytes = vec![b'x'; overflow_size];
    fs::write(source_dir.join("zzz_overflow_trigger.txt"), &overflow_bytes)?;

    let (kernel_build, _) = measure(|| -> Result<Kernel> {
        let k = Kernel::open_service_collection(&source_dir, Some(data_base.clone()), "f2bench")?;
        k.configure_vectors(false)?;
        let mut limits = k.scan_limits()?;
        limits.corpus_bytes = (source_bytes as usize).saturating_add(256 * 1024);
        limits.files = generate_files.saturating_add(100);
        k.configure_scan_limits(limits)?;
        Ok(k)
    })?;

    let (index_err, idx_s) = measure(|| -> Result<Option<String>> {
        match kernel_build.refresh_service_sources(RefreshRequest {
            explicit: true,
            ..RefreshRequest::default()
        }) {
            Ok(_) => Ok(None),
            Err(err) => Ok(Some(format!("{err:#}"))),
        }
    })?;
    let status_before = kernel_build.status()?;
    let index_dir_base = find_index_dir(&data_base)?;
    let stats = inspect_db(&index_dir_base)?;
    let disk_used = dir_size_bytes(bench_root);
    println!(
        "build_partial: wall_ms={:.1} indexed_files={} readiness={:?} err={} db_mb={:.1} wal_mb={:.1} fts_data_mb={:.1} chunks={} max_chunks_per_file={} selectors={} handles={} payloads={} bench_disk_mb={:.1}",
        idx_s.wall_ms,
        status_before.files,
        status_before.discovery_readiness.state,
        index_err
            .as_deref()
            .map(|e| e.chars().take(90).collect::<String>())
            .unwrap_or_else(|| "NONE".into()),
        stats.db_bytes as f64 / (1024.0 * 1024.0),
        stats.wal_bytes as f64 / (1024.0 * 1024.0),
        stats.fts_data_bytes as f64 / (1024.0 * 1024.0),
        stats.chunks,
        stats.max_chunks_per_file,
        stats.selectors,
        stats.handles,
        stats.payloads,
        disk_used as f64 / (1024.0 * 1024.0)
    );
    ensure!(
        disk_used < MAX_DISK_BUDGET_BYTES,
        "disk budget exceeded before copies: {disk_used}"
    );

    let policy = build_policy(&source_dir, &data_base, "f2bench", "testdata")?;
    let root_id = canonical_str(&source_dir)?;
    drop(kernel_build);

    // ------------------------------------------------------------------
    // 1) Profile pre-transaction steps directly against `data_base`
    // ------------------------------------------------------------------
    let store = FileStore::new(&index_dir_base);
    let writer = store.lock()?;
    let scope = store
        .current_scope(&root_id, "f2bench")?
        .context("current scope missing")?;
    let read = store.current_build_read(&scope, &writer)?;
    let state = read
        .collection_state()?
        .context("collection_state missing")?;

    let (paths_page, s_lookup) = measure(|| read.lookup_paths(Lookup::Files, "", None, 100_000))?;
    let all_paths = paths_page.paths;

    let (locations, s_loc) = measure(|| -> Result<Vec<airk_store::roots::SourceLocation>> {
        let mut locs = Vec::with_capacity(all_paths.len());
        for p in &all_paths {
            locs.push(airk_store::roots::source_location(
                &root_id,
                &state.configuration.roots,
                p,
            )?);
        }
        Ok(locs)
    })?;

    let (excluded_paths, s_allows) = measure(|| -> Result<Vec<String>> {
        let mut out = Vec::new();
        for (p, loc) in all_paths.iter().zip(&locations) {
            if !airk_ingest::permanent_policy::allows_checked(
                &policy,
                &loc.root,
                &loc.relative_path,
                false,
            )? {
                out.push(p.clone());
            }
        }
        Ok(out)
    })?;

    let (_, s_res) = measure(|| -> Result<()> {
        let _ = policy.identity()?;
        let _ = read.resource_reference("analysis")?;
        if let Some(raw) = read.resource(&store, "scan-work")? {
            let mut v: serde_json::Value = serde_json::from_slice(&raw)?;
            let _ = serde_json::to_vec(&v)?;
            v["committed_artifacts"] = serde_json::json!(
                state
                    .counts
                    .files
                    .saturating_sub(excluded_paths.len() as u64)
            );
            let _ = serde_json::to_vec(&v)?;
        }
        Ok(())
    })?;
    drop(read);

    // PlainWriter::prepare work: PlainRead::open + read.input(path) for every deleted path
    let (_, s_pw_prepare) = measure(|| -> Result<usize> {
        let plain_read = store.plain_read()?;
        let mut decoded = 0usize;
        for p in &excluded_paths {
            if plain_read.input(p)?.is_some() {
                decoded += 1;
            }
        }
        Ok(decoded)
    })?;

    let (_, s_excl) = measure(|| store.with_current_reader_exclusion(&writer, || Ok(())))?;
    drop(writer);

    println!(
        "step.lookup_paths:         wall_ms={:8.2} cpu_ms={:8.2} read_mb={:7.2} read_mb_s={:7.2} count={}",
        s_lookup.wall_ms,
        s_lookup.cpu_ms,
        s_lookup.read_mb,
        s_lookup.read_mb_s,
        all_paths.len()
    );
    println!(
        "step.source_location:      wall_ms={:8.2} cpu_ms={:8.2} read_mb={:7.2} count={}",
        s_loc.wall_ms,
        s_loc.cpu_ms,
        s_loc.read_mb,
        locations.len()
    );
    println!(
        "step.allows_checked:       wall_ms={:8.2} cpu_ms={:8.2} read_mb={:7.2} excluded={}",
        s_allows.wall_ms,
        s_allows.cpu_ms,
        s_allows.read_mb,
        excluded_paths.len()
    );
    println!(
        "step.prepare_resources:    wall_ms={:8.2} cpu_ms={:8.2} read_mb={:7.2}",
        s_res.wall_ms, s_res.cpu_ms, s_res.read_mb
    );
    println!(
        "step.plain_writer_prepare: wall_ms={:8.2} cpu_ms={:8.2} read_mb={:7.2} read_mb_s={:7.2}",
        s_pw_prepare.wall_ms, s_pw_prepare.cpu_ms, s_pw_prepare.read_mb, s_pw_prepare.read_mb_s
    );
    println!(
        "step.reader_exclusion:     wall_ms={:8.2} cpu_ms={:8.2}",
        s_excl.wall_ms, s_excl.cpu_ms
    );

    // Explain query plans and VDBE bytecode on the real populated database
    {
        let conn = open_airk_writer_conn(&index_dir_base.join("index.sqlite3"))?;
        println!(
            "plan.fts_rowid:    {}",
            explain_plan(&conn, "DELETE FROM fts WHERE rowid=1")?
        );
        println!(
            "vdbe.fts_rowid:    {}",
            explain_vdbe_summary(&conn, "DELETE FROM fts WHERE rowid=1")?
        );
        println!(
            "plan.fts_subquery: {}",
            explain_plan(
                &conn,
                "DELETE FROM fts WHERE rowid IN (SELECT id FROM chunks WHERE file_id=1)"
            )?
        );
        println!(
            "vdbe.fts_subquery: {}",
            explain_vdbe_summary(
                &conn,
                "DELETE FROM fts WHERE rowid IN (SELECT id FROM chunks WHERE file_id=1)"
            )?
        );
        if std::env::var("AIRK_F2_FULL_EXPLAIN").is_ok() {
            print_full_vdbe(&conn, "fts_rowid", "DELETE FROM fts WHERE rowid=1")?;
            print_full_vdbe(
                &conn,
                "fts_subquery",
                "DELETE FROM fts WHERE rowid IN (SELECT id FROM chunks WHERE file_id=1)",
            )?;
        }
        println!(
            "plan.payload_del:  {}",
            explain_plan(
                &conn,
                "DELETE FROM payloads WHERE digest=zeroblob(32) AND NOT EXISTS (SELECT 1 FROM files WHERE payload=zeroblob(32))"
            )?
        );
    }

    // Check pre-exclusion SQLite verify time (for reference vs background verify)
    let (_, s_pre_verify) = measure(|| -> Result<()> {
        let iw = IndexWriter::open(&index_dir_base)?;
        iw.verify()?;
        Ok(())
    })?;
    println!(
        "step.pre_verify_sqlite:    wall_ms={:8.2} cpu_ms={:8.2} read_mb={:7.2} read_mb_s={:7.2}",
        s_pre_verify.wall_ms, s_pre_verify.cpu_ms, s_pre_verify.read_mb, s_pre_verify.read_mb_s
    );

    let cache_kib: i64 = std::env::var("AIRK_F2_CACHE_KB")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(65536);

    let mb = |b: u64| b as f64 / (1024.0 * 1024.0);

    // ------------------------------------------------------------------
    // 2) Transaction split (1.10.3 SQL: rowid=?1) on a fresh DB copy
    // ------------------------------------------------------------------
    {
        let copy_new = case_dir.join("db_tx_new");
        copy_index_files(&index_dir_base, &copy_new)?;
        let _drop_copy = CleanupGuard(copy_new.clone());
        ensure!(
            dir_size_bytes(bench_root) < MAX_DISK_BUDGET_BYTES,
            "disk budget exceeded on db_tx_new"
        );
        let tx = profile_tx_split(&copy_new, &excluded_paths, false, cache_kib, step_limit)?;
        println!(
            "step.tx_new (rowid=?1, cache={}KiB): total_ms={:8.2} cpu_ms={:8.2} read_mb={:7.2} read_mb_s={:7.2} write_mb={:7.2} wal_mb={:.1} fts_rows={} fts_mb={:.1} removed_files={} removed_chunks={} aborted={:?}",
            cache_kib,
            tx.total.wall_ms,
            tx.total.cpu_ms,
            tx.total.read_mb,
            tx.total.read_mb_s,
            tx.total.write_mb,
            tx.wal_after_bytes as f64 / (1024.0 * 1024.0),
            tx.fts_data_rows_after,
            tx.fts_data_mb_after,
            tx.removed_files,
            tx.removed_chunks,
            tx.aborted_at_file
        );
        println!(
            "  tx_new.ms:   find_file={:.1} select_chunks={:.1} del_fts={:.1} del_chunks={:.1} del_selectors={:.1} del_handles={:.1} del_file={:.1} del_payloads={:.1} rest={:.1} commit={:.1}",
            tx.find_file_ms,
            tx.select_chunks_ms,
            tx.delete_fts_ms,
            tx.delete_chunks_ms,
            tx.delete_selectors_ms,
            tx.delete_handles_ms,
            tx.delete_file_ms,
            tx.delete_payloads_ms,
            tx.rest_ms,
            tx.commit_ms
        );
        println!(
            "  tx_new.read: find_file={:.1}MB select_chunks={:.1}MB del_fts={:.1}MB del_chunks={:.1}MB del_selectors={:.1}MB del_handles={:.1}MB del_file={:.1}MB del_payloads={:.1}MB commit={:.1}MB",
            mb(tx.find_file_read_b),
            mb(tx.select_chunks_read_b),
            mb(tx.delete_fts_read_b),
            mb(tx.delete_chunks_read_b),
            mb(tx.delete_selectors_read_b),
            mb(tx.delete_handles_read_b),
            mb(tx.delete_file_read_b),
            mb(tx.delete_payloads_read_b),
            mb(tx.commit_read_b),
        );
    }

    // ------------------------------------------------------------------
    // 3) Transaction split (1.10.2 SQL: rowid IN (subquery)) on a fresh DB copy
    // ------------------------------------------------------------------
    {
        let copy_old = case_dir.join("db_tx_old");
        copy_index_files(&index_dir_base, &copy_old)?;
        let _drop_copy = CleanupGuard(copy_old.clone());
        ensure!(
            dir_size_bytes(bench_root) < MAX_DISK_BUDGET_BYTES,
            "disk budget exceeded on db_tx_old"
        );
        let tx = profile_tx_split(&copy_old, &excluded_paths, true, cache_kib, step_limit)?;
        println!(
            "step.tx_old (IN subq, cache={}KiB):  total_ms={:8.2} cpu_ms={:8.2} read_mb={:7.2} read_mb_s={:7.2} write_mb={:7.2} wal_mb={:.1} fts_rows={} fts_mb={:.1} removed_files={} removed_chunks={} aborted={:?}",
            cache_kib,
            tx.total.wall_ms,
            tx.total.cpu_ms,
            tx.total.read_mb,
            tx.total.read_mb_s,
            tx.total.write_mb,
            tx.wal_after_bytes as f64 / (1024.0 * 1024.0),
            tx.fts_data_rows_after,
            tx.fts_data_mb_after,
            tx.removed_files,
            tx.removed_chunks,
            tx.aborted_at_file
        );
        println!(
            "  tx_old.ms:   find_file={:.1} del_fts_subq={:.1} del_chunks={:.1} del_selectors={:.1} del_handles={:.1} del_file={:.1} del_payloads={:.1} rest={:.1} commit={:.1}",
            tx.find_file_ms,
            tx.delete_fts_ms,
            tx.delete_chunks_ms,
            tx.delete_selectors_ms,
            tx.delete_handles_ms,
            tx.delete_file_ms,
            tx.delete_payloads_ms,
            tx.rest_ms,
            tx.commit_ms
        );
        println!(
            "  tx_old.read: find_file={:.1}MB del_fts_subq={:.1}MB del_chunks={:.1}MB del_selectors={:.1}MB del_handles={:.1}MB del_file={:.1}MB del_payloads={:.1}MB commit={:.1}MB",
            mb(tx.find_file_read_b),
            mb(tx.delete_fts_read_b),
            mb(tx.delete_chunks_read_b),
            mb(tx.delete_selectors_read_b),
            mb(tx.delete_handles_read_b),
            mb(tx.delete_file_read_b),
            mb(tx.delete_payloads_read_b),
            mb(tx.commit_read_b),
        );
    }

    // ------------------------------------------------------------------
    // 4) Real end-to-end Kernel::apply_source_policy + post-publication steps
    //    directly on the untouched `data_base` service collection
    // ------------------------------------------------------------------
    {
        let policy_e2e = build_policy(&source_dir, &data_base, "f2bench", "testdata")?;
        let kernel =
            Kernel::open_service_collection(&source_dir, Some(data_base.clone()), "f2bench")?
                .with_expected_source_policy(Some(policy_e2e.clone()))?;

        let (report, s_e2e) =
            measure(|| kernel.apply_source_policy(&policy_e2e, Incarnation::from_bytes([99; 16])))?;
        println!(
            "step.apply_source_policy:  wall_ms={:8.2} cpu_ms={:8.2} read_mb={:7.2} read_mb_s={:7.2} write_mb={:7.2} removed={} pending_cleanup={} reclaimed={} err={:?}",
            s_e2e.wall_ms,
            s_e2e.cpu_ms,
            s_e2e.read_mb,
            s_e2e.read_mb_s,
            s_e2e.write_mb,
            report.removed_artifacts,
            report.physical_cleanup_pending,
            report.reclaimed_files,
            report.cleanup_error
        );

        // Post-publication 1: maintain_service_collection
        let (maint, s_maint) = measure(|| kernel.maintain_service_collection())?;
        println!(
            "post.maintain_collection:  wall_ms={:8.2} cpu_ms={:8.2} read_mb={:7.2} pending={} pending_obj={} removed={}",
            s_maint.wall_ms,
            s_maint.cpu_ms,
            s_maint.read_mb,
            maint.pending,
            maint.pending_objects,
            maint.removed_files
        );

        // Post-publication 2: inspect_service (runs right after Configure in project_worker)
        let (_, s_inspect) = measure(|| kernel.inspect_service(policy_e2e.owner_binding))?;
        println!(
            "post.inspect_service:      wall_ms={:8.2} cpu_ms={:8.2} read_mb={:7.2}",
            s_inspect.wall_ms, s_inspect.cpu_ms, s_inspect.read_mb
        );

        // Post-publication 3: observe_service_audit_index (runs after complete_job)
        let (_, s_audit_obs) =
            measure(|| kernel.observe_service_audit_index(&mut registry, &lease))?;
        println!(
            "post.observe_audit_index:  wall_ms={:8.2} cpu_ms={:8.2} read_mb={:7.2}",
            s_audit_obs.wall_ms, s_audit_obs.cpu_ms, s_audit_obs.read_mb
        );

        // Post-publication 4: SQLite verify on post-exclusion DB
        let (_, s_post_verify) = measure(|| -> Result<()> {
            let iw = IndexWriter::open(&index_dir_base)?;
            iw.verify()?;
            Ok(())
        })?;
        println!(
            "post.verify_sqlite:        wall_ms={:8.2} cpu_ms={:8.2} read_mb={:7.2} read_mb_s={:7.2}",
            s_post_verify.wall_ms,
            s_post_verify.cpu_ms,
            s_post_verify.read_mb,
            s_post_verify.read_mb_s
        );
    }

    Ok(())
}

#[test]
#[ignore = "manual F2 performance profiling harness; run with --release -- --ignored --nocapture"]
fn f2_cause_profile_scaling() -> Result<()> {
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let cpus = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(0);
    let bench_root = std::env::var("AIRK_F2_BENCH_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(DEFAULT_BENCH_DIR));
    let step_limit = Duration::from_secs(
        std::env::var("AIRK_F2_STEP_LIMIT_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(120),
    );
    let shapes: Vec<Shape> = std::env::var("AIRK_F2_SHAPES")
        .unwrap_or_else(|_| "small,large_chunks,equal_payloads".into())
        .split(',')
        .filter(|s| !s.trim().is_empty())
        .map(Shape::parse)
        .collect::<Result<_>>()?;
    let scales: Vec<usize> = std::env::var("AIRK_F2_SCALES")
        .unwrap_or_else(|_| "3000,10000,26000".into())
        .split(',')
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().parse::<usize>().context("invalid scale"))
        .collect::<Result<_>>()?;

    println!("=== F2 CAUSE PROFILER ===");
    println!(
        "build_profile={} sqlite_version={} cpus={} bench_root={}",
        profile,
        rusqlite::version(),
        cpus,
        bench_root.display()
    );

    if bench_root.exists() {
        fs::remove_dir_all(&bench_root)?;
    }
    fs::create_dir_all(&bench_root)?;
    let _cleanup_all = CleanupGuard(bench_root.clone());

    for &shape in &shapes {
        for &scale in &scales {
            run_case(&bench_root, shape, scale, step_limit)?;
        }
    }
    Ok(())
}
