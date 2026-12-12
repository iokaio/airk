// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service_runtime::agent_hooks::budget::StopToken;
use airk_core::agent_assist::hook::{PromptDetector, extract_prompt_with_detectors, line_sha256};
use std::sync::atomic::AtomicBool;

const DOC: &str = "docs/perf.md";
const OTHER: &str = "docs/other.md";
const CANARY: &str = "SECRET_N25_CANARY";

// A current table measured on one day with one toolchain, and an older appendix run with
// another toolchain, period and runtime spelling. The names are synthetic.
const PERF: &str = "# Speed

Intro sentence with one flush per message.

## Current numbers

Measured with BenchmarkDotNet 0.20.1 on the same day: Intel Xeon W-3375, .NET SDK 11.0.100. Means are **microseconds per call**.

### Steady state

| Benchmark | .NET 10 3.1.4 | .NET 10 3.2.0 | .NET 9 3.1.4 | .NET 9 3.2.0 |
|---|---:|---:|---:|---:|
| AlphaCall | 19.5 | 9.75 | 19.5 | 10.25 |
| AlphaCallJson | 19.25 | 9.5 | 19.5 | 10.5 |
| BetaCall | 40.5 | 33.25 | 41.75 | 34.5 |
| BetaCallJson | 40.25 | 33.5 | 41.75 | 34.25 |

### Connection setup, warm, built and torn down per operation

| Benchmark | .NET 9 3.1.4 | .NET 9 3.2.0 |
|---|---:|---:|
| GammaOpen | 210 | 260 |
| SECRET_N25_CANARY | 99 | 98 |

## Appendix: the March 2025 3.x run

```text
BenchmarkDotNet v0.19.0, Linux
Intel Xeon W-3375 56-Cores
.NET SDK 10.0.300
Host SECRET_N25_CANARY sk_live_0000. Means are microseconds per call.

| Type | Method | Runtime | Mean |
|----- |------- |-------- |-----:|
| CallBenchmarks | AlphaCall | .NET 9.0 | 11.25 us |
| CallBenchmarks | BetaCall | .NET 9.0 | 30.5 us |
```
";

const PUBLIC: &str = "The `AlphaCall` row on .NET 9 read 11.25 \u{b5}s in the March 2025 run, but the 3.1.4 column now shows 19.5 \u{b5}s on .NET 9. `BetaCall` went from 30.5 \u{b5}s to 41.75 \u{b5}s. Did 3.1.4 regress per-call performance, and by how much?";

const PAIR_ONE: &str = "Pair 1: 11.25 us at `docs/perf.md:35` (column 4) and 19.5 us at `docs/perf.md:13` (column 4); difference +8.25 us (+73.33%).
  Same: unit us; denominator per call; hardware Intel Xeon W-3375.
  Differs: period March 2025 (line 25) / same day (line 7); revision 3.x (line 25) / 3.1.4 (line 11); toolchain .NET SDK 10.0.300, BenchmarkDotNet 0.19.0 / .NET SDK 11.0.100, BenchmarkDotNet 0.20.1.
  Not established as the same: runtime .NET 9.0 (line 35) / .NET 9 (line 11).
  Not stated on both sides: cache state; a warm or cold comparison cannot be established.
  These conditions differ or are not established, so the difference does not establish a regression or an improvement.
";

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn observed(path: &str, text: &str, first: u32, last: u32) -> Observation {
    Observation {
        path: path.into(),
        first_line: Some(first),
        last_line: Some(last),
        line_sha256: text
            .split('\n')
            .skip((first - 1) as usize)
            .take((last - first + 1) as usize)
            .map(line_sha256)
            .collect(),
    }
}

fn scope(prompt: &str) -> MeasureScope {
    extract_prompt_with_detectors(prompt, &[PromptDetector::Benchmark])
        .1
        .measure_scope()
        .unwrap()
}

fn tree() -> tempfile::TempDir {
    let root = airk_host::test_support::tempdir().unwrap();
    put(root.path(), DOC, PERF);
    put(
        root.path(),
        OTHER,
        "# Other\n\n| Benchmark | Mean |\n|---|---:|\n| AlphaCall | 1.5 us |\n",
    );
    root
}

fn limits() -> ScanLimits {
    ScanLimits {
        matches: MAX_WORK,
        bytes: MAX_TOTAL_BYTES as usize,
    }
}

fn compare_with(
    root: &Path,
    scope: &MeasureScope,
    read: &[Observation],
    max: usize,
    limits: ScanLimits,
) -> Option<String> {
    let cancel = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&cancel, None), limits);
    let mut evidence = Evidence::open(root, budget.token(), read_limits()).ok()?;
    let results = resolve(&mut evidence, scope, read, &budget)?;
    let pairs = results.iter().filter(|r| r.located.is_some()).count();
    let text = (1..=pairs)
        .rev()
        .find_map(|shown| render(&results, max, false, shown))?;
    Some(text.finish(evidence.verify_cited(root)?)?.into_text())
}

fn compare(root: &Path, scope: &MeasureScope, read: &[Observation], max: usize) -> Option<String> {
    compare_with(root, scope, read, max, limits())
}

fn whole() -> Vec<Observation> {
    vec![observed(DOC, PERF, 1, 38)]
}

#[test]
fn measures_public_positive_pairs_differ_without_a_cause_and_cache_is_never_assumed() {
    let root = tree();
    let text = compare(root.path(), &scope(PUBLIC), &whole(), 1_600).unwrap();
    assert!(
        text.starts_with("Benchmark comparison (completed read)\n"),
        "{text}"
    );
    assert!(text.contains(PAIR_ONE), "{text}");
    assert!(
        text.contains("Pair 2: 30.5 us at `docs/perf.md:36` (column 4) and 41.75 us at `docs/perf.md:15` (column 4); difference +11.25 us (+36.89%).\n"),
        "{text}"
    );
    assert!(text.ends_with("no cause is attributed."), "{text}");
    assert!(!text.contains("match apart from the revision"), "{text}");
    // No row label is rendered as a heading or label.
    for forbidden in [CANARY, "sk_live", "AlphaCall", "BetaCall", "because"] {
        assert!(!text.contains(forbidden), "{forbidden}\n{text}");
    }
}

#[test]
fn measures_matched_pair_differs_only_by_revision_when_cache_is_stated_on_both_sides() {
    let root = tree();
    let text = compare(
        root.path(),
        &scope("Compare the `GammaOpen` 210 us and 260 us connection benchmark results."),
        &whole(),
        1_600,
    )
    .unwrap();
    for line in [
        "Pair 1: 210 us at `docs/perf.md:22` (column 2) and 260 us at `docs/perf.md:22` (column 3); difference +50 us (+23.81%).\n",
        "  Same: unit us; denominator per operation; period same day; runtime .NET 9; hardware Intel Xeon W-3375; toolchain .NET SDK 11.0.100, BenchmarkDotNet 0.20.1; cache state warm.\n",
        "  Differs: revision 3.1.4 (line 20) / 3.2.0 (line 20).\n",
        "  The stated conditions match apart from the revision; the document does not state a cause.\n",
    ] {
        assert!(text.contains(line), "{line}\n---\n{text}");
    }
}

#[test]
fn measures_unstated_cache_is_not_the_same_even_when_everything_else_matches() {
    let root = tree();
    let unstated = PERF.replace("### Connection setup, warm,", "### Connection setup,");
    put(root.path(), DOC, &unstated);
    let text = compare(
        root.path(),
        &scope("Compare the `GammaOpen` 210 us and 260 us connection benchmark results."),
        &[observed(DOC, &unstated, 1, 38)],
        1_600,
    )
    .unwrap();
    assert!(
        text.contains("  Not stated on both sides: cache state; a warm or cold comparison cannot be established.\n"),
        "{text}"
    );
    assert!(!text.contains("cache state warm"), "{text}");
    assert!(!text.contains("match apart from the revision"), "{text}");
}

#[test]
fn measures_cells_need_the_named_row_and_the_prompt_unit() {
    let root = tree();
    // The value 41.75 is only in the BetaCall rows, so it is not paired with an AlphaCall value.
    let wrong_row = scope("Compare the `AlphaCall` 11.25 us and 41.75 us benchmark results.");
    assert_eq!(compare(root.path(), &wrong_row, &whole(), 1_600), None);
    // The table states microseconds, so a millisecond value does not match its cells.
    let wrong_unit =
        scope("Compare the `GammaOpen` 210 ms and 260 ms connection benchmark results.");
    assert_eq!(compare(root.path(), &wrong_unit, &whole(), 1_600), None);
    // Mixed units in one pair are not compared.
    let mixed = scope("Compare the `GammaOpen` 210 us and 260 ms connection benchmark results.");
    assert_eq!(compare(root.path(), &mixed, &whole(), 1_600), None);
}

#[test]
fn measures_require_the_identity_and_value_columns() {
    let root = tree();
    let request = scope("Compare the `Probe` 10 ms and 20 ms benchmark results.");
    for table in [
        "| Benchmark | Compared with | Mean | Mean |\n|---|---|---|---|\n| Other | Probe | 10 ms | 20 ms |",
        "| Benchmark | Mean | Error | StdDev |\n|---|---|---|---|\n| Probe | 15 ms | 10 ms | 20 ms |",
        "| Benchmark | .NET 8.0.11 | .NET 8.0.12 |\n|---|---|---|\n| Probe | 10 ms | 20 ms |",
        "| Benchmark | Mean |\n|---|---|\n| Probe | 1,0 ms |\n| Probe | 20 ms |",
    ] {
        let view = format!("# Timings\n\n{table}\n");
        put(root.path(), DOC, &view);
        let read = observed(DOC, &view, 1, view.lines().count() as u32);
        assert!(
            compare(root.path(), &request, &[read], 1_600).is_none(),
            "{view}"
        );
    }
}

#[test]
fn measures_refuse_inert_tables_and_uncertain_front_matter() {
    let root = tree();
    let request = scope("Compare the `Probe` 10 ms and 20 ms benchmark results.");
    let table = "| Benchmark | Mean |\n|---|---|\n| Probe | 10 ms |\n| Probe | 20 ms |";
    for view in [
        format!("# Timings\n\n<!--\n{table}\n-->\n"),
        format!("# Timings\n\n```md\n{table}\n```\n"),
        format!("---\naudience: \"internal\"\n---\n\n{table}\n"),
    ] {
        put(root.path(), DOC, &view);
        let read = observed(DOC, &view, 1, view.lines().count() as u32);
        assert!(
            compare(root.path(), &request, &[read], 1_600).is_none(),
            "{view}"
        );
    }
}

#[test]
fn measures_do_not_infer_a_denominator_or_quote_unrecognized_hardware() {
    let root = tree();
    let view = "# Notes\n\n## Results\n\n```text\nBenchmarkDotNet v0.19.0\nAMD internal run code 42\n| Method | Mean |\n|---|---|\n| Probe | 10 ms |\n| Probe | 20 ms |\n```\n";
    put(root.path(), DOC, view);
    let read = observed(DOC, view, 1, 12);
    let request = scope("Compare the `Probe` 10 ms and 20 ms benchmark results.");
    let result = compare(root.path(), &request, &[read], 1_600).unwrap();
    assert!(
        result.contains("Not stated on both sides: denominator"),
        "{result}"
    );
    assert!(!result.contains("internal run code"), "{result}");
}

#[test]
fn measures_do_not_use_a_shared_scope_to_hide_conflicting_cache_states() {
    let root = tree();
    let view = PERF
        .replace(
            "| GammaOpen | 210 | 260 |",
            "| GammaOpen | 210 | 260 |\n| GammaOpen | 225 | 275 |",
        )
        .replace(
            "| Benchmark | .NET 9 3.1.4 | .NET 9 3.2.0 |",
            "| Benchmark | .NET 9 3.1.4 cold | .NET 9 3.2.0 warm |",
        );
    put(root.path(), DOC, &view);
    let read = observed(DOC, &view, 1, view.lines().count() as u32);
    let request = scope("Compare the `GammaOpen` 210 us and 260 us benchmark results.");
    assert!(compare(root.path(), &request, &[read], 1_600).is_none());
}

#[test]
fn same_day_conditions_are_scoped_to_the_verified_file() {
    let root = tree();
    let left = "# Notes\n\n## Benchmarks\n\nBoth variants ran the same day. Means are milliseconds per call.\n\n### Warm\n\n| Benchmark | .NET 8 1.0.0 |\n|---|---|\n| Probe | 10 |\n";
    let right = left.replace("1.0.0", "2.0.0").replace("| 10 |", "| 20 |");
    put(root.path(), DOC, left);
    put(root.path(), OTHER, &right);
    let read = [observed(DOC, left, 1, 11), observed(OTHER, &right, 1, 11)];
    let request = scope("Compare the `Probe` 10 ms and 20 ms benchmark results.");
    let result = compare(root.path(), &request, &read, 1_600).unwrap();
    assert!(
        result.contains("period same day (line 5) / same day (line 5)"),
        "{result}"
    );
    assert!(!result.contains("period same day;"), "{result}");
}

#[test]
fn measures_refuse_inherited_context_past_the_scan_limit() {
    let root = tree();
    let view = format!(
        "## Benchmarks\n{}| Benchmark | .NET 8 1.0.0 | .NET 8 2.0.0 |\n|---|---|---|\n| Probe | 10 | 20 |\n",
        "Means are milliseconds per call.\n".repeat(MAX_CONTEXT_LINES + 1),
    );
    put(root.path(), DOC, &view);
    let read = observed(DOC, &view, 1, view.lines().count() as u32);
    let request = scope("Compare the `Probe` 10 ms and 20 ms benchmark results.");
    assert!(compare(root.path(), &request, &[read], 1_600).is_none());
}

#[test]
fn measures_public_control_adds_nothing_without_the_values_or_the_read() {
    let root = tree();
    let public = scope(PUBLIC);
    let other = std::fs::read_to_string(root.path().join(OTHER)).unwrap();
    assert_eq!(
        compare(
            root.path(),
            &public,
            &[observed(OTHER, &other, 1, 5)],
            1_600
        ),
        None
    );
    assert_eq!(
        compare(root.path(), &public, &[observed(DOC, PERF, 1, 12)], 1_600),
        None
    );
    let (_, statement) = extract_prompt_with_detectors(
        "`AlphaCall` went from 11.25 us to 19.5 us.",
        &[PromptDetector::Benchmark],
    );
    assert_eq!(statement.measure_scope(), None);
}

#[test]
fn measures_disabled_switch_and_detector_off_add_nothing() {
    let mut settings = AssistSettings::default();
    assert!(!settings.fact_measure_denominators);
    assert!(!eligible(&settings, &whole()));
    settings.fact_measure_denominators = true;
    assert!(eligible(&settings, &whole()));
    assert!(!eligible(
        &settings,
        &[observed("src/bench.rs", "x\n", 1, 1)]
    ));
    let (_, off) = extract_prompt_with_detectors(PUBLIC, &[]);
    assert_eq!(off.measure_scope(), None);
}

#[test]
fn measures_fail_open_on_stale_ambiguous_or_cancelled_reads() {
    let root = tree();
    let public = scope(PUBLIC);
    let stale = observed(DOC, &PERF.replace("Speed", "Pace"), 1, 38);
    assert_eq!(compare(root.path(), &public, &[stale], 1_600), None);
    // Without context numbers, 19.5 is in two columns of the AlphaCall row.
    let ambiguous = scope("Did `AlphaCall` regress from 11.25 us to 19.5 us?");
    let text = compare(root.path(), &ambiguous, &whole(), 1_600);
    assert_eq!(text, None);
    let cancel = AtomicBool::new(true);
    let budget = ScanBudget::new(StopToken::new(&cancel, None), limits());
    let mut evidence = Evidence::open(root.path(), budget.token(), read_limits()).unwrap();
    assert!(resolve(&mut evidence, &public, &whole(), &budget).is_none());
    std::fs::remove_file(root.path().join(DOC)).unwrap();
    assert_eq!(compare(root.path(), &public, &whole(), 1_600), None);
}

#[test]
fn measures_over_bound_documents_reads_work_and_sizes_add_nothing() {
    let root = tree();
    let public = scope(PUBLIC);
    let long = format!("{PERF}{}", "\n".repeat(MAX_LINES));
    put(root.path(), DOC, &long);
    assert_eq!(
        compare(root.path(), &public, &[observed(DOC, &long, 1, 38)], 1_600),
        None
    );
    let large = format!("{PERF}{}", "x".repeat(128 * 1024));
    put(root.path(), DOC, &large);
    assert_eq!(
        compare(root.path(), &public, &[observed(DOC, &large, 1, 38)], 1_600),
        None
    );
    put(root.path(), DOC, PERF);
    let mut many = whole();
    for n in 0..4 {
        let path = format!("docs/extra{n}.md");
        put(root.path(), &path, "# x\n");
        many.push(observed(&path, "# x\n", 1, 1));
    }
    assert_eq!(compare(root.path(), &public, &many, 1_600), None);
    // An exhausted work budget delivers nothing.
    let starved = ScanLimits {
        matches: 8,
        bytes: MAX_TOTAL_BYTES as usize,
    };
    assert_eq!(
        compare_with(root.path(), &public, &whole(), 1_600, starved),
        None
    );
    assert_eq!(compare(root.path(), &public, &whole(), 300), None);
    let one = compare(root.path(), &public, &whole(), 1_000).unwrap();
    assert!(one.contains("1 more pair(s) not shown."), "{one}");
    assert!(one.len() <= 1_000);
}

#[test]
fn measures_credential_rows_never_select_or_render() {
    let (_, clues) = extract_prompt_with_detectors(
        "Compare the `SECRET_N25_CANARY` 99 us and 98 us benchmark results.",
        &[PromptDetector::Benchmark],
    );
    assert_eq!(clues.measure_scope(), None);
    let root = tree();
    let text = compare(root.path(), &scope(PUBLIC), &whole(), 1_600).unwrap();
    assert!(!text.contains(CANARY) && !text.contains("sk_live"));
}

#[test]
fn measures_sources_have_no_evaluation_repository_or_fixture_literals() {
    let forbidden = [
        concat!("Service", "Wire"),
        concat!("muna", "rium"),
        concat!("ask", "thefiles"),
        concat!("Np", "Sim"),
        concat!("Tcp", "Sim"),
        concat!("Thread", "ripper"),
        concat!("15", ".86"),
    ];
    for source in [include_str!("../measures.rs"), include_str!("tests.rs")] {
        for name in forbidden {
            assert!(!source.contains(name), "{name}");
        }
    }
}
