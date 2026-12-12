// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service_runtime::agent_hooks::budget::StopToken;
use std::sync::atomic::AtomicBool;

const SUMMARY: &str = "docs/summary.md";
const CHART: &str = "docs/chart.svg";
const SETUP: &str = "docs/setup.md";

/// A summary stating one range over every benchmark, and a rounded handshake ratio.
const SUMMARY_TEXT: &str = "# Release 3.0\n\nCalls are **20\u{2013}50% faster** on RPC; RPC handshake is roughly **12\u{d7} faster** on Linux.\n";

/// A chart that plots one platform's benchmarks, including one IPC bar.
const CHART_TEXT: &str = concat!(
    "<svg xmlns=\"http://www.w3.org/2000/svg\" role=\"img\" aria-label=\"Bar chart of mean time per call on Linux across three steady benchmarks; 3.0 is faster in each.\">\n",
    "  <text x=\"1\" y=\"1\">IpcSmall</text>\n",
    "  <text x=\"1\" y=\"1\">45% faster</text>\n",
    "  <text x=\"1\" y=\"1\">RpcSmall</text>\n",
    "  <text x=\"1\" y=\"1\">22% faster</text>\n",
    "  <text x=\"1\" y=\"1\">RpcList</text>\n",
    "  <text x=\"1\" y=\"1\">48% faster</text>\n",
    "  <text x=\"1\" y=\"1\">RpcMap</text>\n",
    "  <text x=\"1\" y=\"1\">41% faster</text>\n",
    "</svg>\n",
);

const SETUP_TEXT: &str = "# Setup\n\nThe RPC handshake is about 11.8\u{d7} faster on Linux.\n";

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn worktree(files: &[(&str, &str)]) -> tempfile::TempDir {
    let root = airk_host::test_support::tempdir().unwrap();
    for (path, text) in files {
        put(root.path(), path, text);
    }
    root
}

fn count(text: &str) -> u32 {
    text.split('\n').count() as u32 - u32::from(text.ends_with('\n'))
}

fn read(path: &str, text: &str, first: u32, last: u32) -> Observation {
    Observation {
        path: path.into(),
        first_line: Some(first),
        last_line: Some(last),
        line_sha256: text
            .split('\n')
            .skip(first as usize - 1)
            .take((last - first + 1) as usize)
            .map(line_sha256)
            .collect(),
    }
}

fn whole(path: &str, text: &str) -> Observation {
    read(path, text, 1, count(text))
}

const STYLE: Style = Style {
    wiki: false,
    prefix: true,
    max_bytes: 1600,
};

fn run(
    root: &Path,
    current: (&str, &str),
    observed: &[Observation],
    held: Option<HeldReport>,
    cancel: &AtomicBool,
) -> Option<Prepared> {
    let budget = ScanBudget::new(
        StopToken::new(cancel, None),
        ScanLimits {
            matches: 2 * MAX_SPAN_LINES + 2 * MAX_CLAIMS,
            bytes: 2 * MAX_FILE_BYTES as usize,
        },
    );
    let _ = current.1;
    prepare(root, current.0, observed, held, STYLE, &budget)
}

/// Read `earlier` whole, then `current` whole, in one turn; the delivered text, if any.
fn reconcile(earlier: (&str, &str), current: (&str, &str)) -> Option<String> {
    let tree = worktree(&[earlier, current]);
    let cancel = AtomicBool::new(false);
    let first = run(
        tree.path(),
        earlier,
        &[whole(earlier.0, earlier.1)],
        None,
        &cancel,
    )?;
    if !matches!(first.outcome, Outcome::Hold) {
        return None;
    }
    let held = first.hold?;
    let second = run(
        tree.path(),
        current,
        &[whole(current.0, current.1)],
        Some(held),
        &cancel,
    )?;
    match second.outcome {
        Outcome::Deliver(fact) => Some(fact.text().to_owned()),
        _ => None,
    }
}

fn md(body: &str) -> String {
    format!("# Report\n\n{body}\n")
}

#[test]
fn a_range_over_more_benchmarks_than_the_chart_differs_with_both_inclusion_rules() {
    let text = reconcile((SUMMARY, SUMMARY_TEXT), (CHART, CHART_TEXT)).unwrap();
    assert_eq!(
        text,
        format!(
            "Reported numbers in `{SUMMARY}` and `{CHART}` (AIRK, read from the working folder):\n\
             - 20\u{2013}50% (`{SUMMARY}:3`), qualifiers `on RPC` (`{SUMMARY}:3`); \
             22% (`{CHART}:5`), 48% (`{CHART}:7`), 41% (`{CHART}:9`), qualifiers \
             `per call` (`{CHART}:1`), `on Linux` (`{CHART}:1`), \
             `across three steady benchmarks` (`{CHART}:1`): differs beyond rounding; \
             compare the inclusion rules above"
        )
    );
    // The IPC bar is a different subject, and no cause is attributed.
    assert!(!text.contains("45%"), "{text}");
    for word in ["because", "caused", "due to"] {
        assert!(!text.contains(word), "{word}: {text}");
    }
}

#[test]
fn the_rounded_handshake_ratio_is_rounding_only_with_the_same_scope() {
    let text = reconcile((SUMMARY, SUMMARY_TEXT), (SETUP, SETUP_TEXT)).unwrap();
    assert!(
        text.ends_with(&format!(
            "\n- rounding only: 12\u{d7} (`{SUMMARY}:3`) and 11.8\u{d7} (`{SETUP}:3`) agree at 1\u{d7}"
        )),
        "{text}"
    );
    assert!(!text.contains("differs"), "{text}");
}

#[test]
fn the_public_control_delivers_nothing() {
    // One source alone is only held.
    let tree = worktree(&[(SUMMARY, SUMMARY_TEXT)]);
    let alone = run(
        tree.path(),
        (SUMMARY, SUMMARY_TEXT),
        &[whole(SUMMARY, SUMMARY_TEXT)],
        None,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(matches!(alone.outcome, Outcome::Hold) && alone.hold.is_some());
    // Numbers with no shared subject are not paired.
    let other = md("The cache hit rate is 44% higher on the warm pool.");
    assert!(reconcile((SUMMARY, SUMMARY_TEXT), ("docs/cache.md", &other)).is_none());
}

#[test]
fn opposite_or_signed_directions_never_agree() {
    let up = md("Throughput is 12% faster on RPC.");
    let down = md("Throughput is 12% slower on RPC.");
    assert!(reconcile(("docs/a.md", &up), ("docs/b.md", &down)).is_none());
    let plus = md("RPC throughput changed +12% on Linux.");
    let minus = md("RPC throughput changed -12% on Linux.");
    assert!(reconcile(("docs/a.md", &plus), ("docs/b.md", &minus)).is_none());
    let both = md("RPC throughput is 12% faster or slower on Linux.");
    assert!(reconcile(("docs/a.md", &both), ("docs/b.md", &up)).is_none());
}

#[test]
fn each_bound_is_quantized_once_at_its_own_precision() {
    // 1.49999 is 1 at whole percent; it does not round to 1.5 and then to 2.
    let a = md("RPC calls are 1.49999% faster on Linux.");
    let b = md("RPC calls are 2% faster on Linux.");
    let text = reconcile(("docs/a.md", &a), ("docs/b.md", &b)).unwrap();
    assert!(
        text.ends_with("differs beyond rounding; compare the inclusion rules above"),
        "{text}"
    );
    // Mixed precision: each bound pair uses its own coarser precision.
    let range = md("RPC calls are 1\u{2013}2.01% faster on Linux.");
    let near = md("RPC calls are 1.4\u{2013}2% faster on Linux.");
    let text = reconcile(("docs/a.md", &range), ("docs/b.md", &near)).unwrap();
    assert!(
        text.contains("rounding only:") && text.ends_with("agree at 1%"),
        "{text}"
    );
    let far = md("RPC calls are 1.5\u{2013}2% faster on Linux.");
    let text = reconcile(("docs/a.md", &range), ("docs/b.md", &far)).unwrap();
    assert!(text.contains("differs beyond rounding"), "{text}");
    assert_eq!(
        Bound {
            mantissa: 149_999,
            decimals: 5
        }
        .at(0),
        1
    );
    assert_eq!(
        Bound {
            mantissa: 15,
            decimals: 1
        }
        .at(0),
        2
    );
    assert_eq!(
        Bound {
            mantissa: 5,
            decimals: 0
        }
        .text(),
        "5"
    );
    assert_eq!(
        Bound {
            mantissa: 105,
            decimals: 3
        }
        .text(),
        "0.105"
    );
}

#[test]
fn a_shared_metric_word_or_a_tie_is_not_a_match() {
    let rpc = md("RPC throughput is up 20% on Linux.");
    let ipc = md("IPC throughput is up 21% on Linux.");
    assert!(reconcile(("docs/a.md", &rpc), ("docs/b.md", &ipc)).is_none());
    // Two equally plausible earlier claims for one later claim: refused.
    let tied = md("RPC throughput is up 20% on Linux; RPC throughput is up 22% on Linux.");
    let one = md("RPC throughput is up 21% on Linux.");
    assert!(reconcile(("docs/a.md", &tied), ("docs/b.md", &one)).is_none());
}

#[test]
fn equal_values_with_different_denominators_show_both_scopes() {
    let a = md("Requests fail at 20% of 100 requests.");
    let b = md("Requests fail at 20% of 200 requests.");
    let text = reconcile(("docs/a.md", &a), ("docs/b.md", &b)).unwrap();
    assert!(
        text.contains("`of 100 requests` (`docs/a.md:3`)")
            && text.contains("`of 200 requests` (`docs/b.md:3`)")
            && text.contains("the values agree at 1% but the stated scope differs"),
        "{text}"
    );
    assert!(!text.contains("rounding only"), "{text}");
}

#[test]
fn only_the_held_lines_of_this_turn_are_evidence() {
    let earlier = md("RPC calls are 20% faster on Linux.\n\nRPC calls are 90% faster on Windows.");
    let later = md("RPC calls are 21% faster on Linux.");
    let tree = worktree(&[("docs/a.md", &earlier), ("docs/b.md", &later)]);
    let cancel = AtomicBool::new(false);
    // Only line 5 was returned this turn; the 20% on line 3 is not evidence.
    let first = run(
        tree.path(),
        ("docs/a.md", &earlier),
        &[read("docs/a.md", &earlier, 5, 5)],
        None,
        &cancel,
    )
    .unwrap();
    let held = first.hold.unwrap();
    assert_eq!(held.lines.len(), 1);
    let second = run(
        tree.path(),
        ("docs/b.md", &later),
        &[whole("docs/b.md", &later)],
        Some(held.clone()),
        &cancel,
    )
    .unwrap();
    assert!(matches!(second.outcome, Outcome::Nothing));
    // A held line that changed since its read is refused.
    put(tree.path(), "docs/a.md", &earlier.replace("90%", "91%"));
    let third = run(
        tree.path(),
        ("docs/b.md", &later),
        &[whole("docs/b.md", &later)],
        Some(held),
        &cancel,
    )
    .unwrap();
    assert!(matches!(third.outcome, Outcome::Nothing));
}

#[test]
fn disabled_switch_closed_request_or_unsupported_read_admits_nothing() {
    let returned = [whole(CHART, CHART_TEXT)];
    let mut settings = AssistSettings::default();
    assert!(!settings.fact_report_reconciliation);
    assert!(!admitted(&settings, true, &returned));
    settings.fact_report_reconciliation = true;
    assert!(admitted(&settings, true, &returned));
    assert!(!admitted(&settings, false, &returned));
    for path in [
        "data/report.csv",
        "data/report.json",
        "src/lib.rs",
        "/abs/report.md",
        "../report.md",
    ] {
        let other = Observation {
            path: path.into(),
            ..whole(CHART, CHART_TEXT)
        };
        assert!(!admitted(&settings, true, &[other]), "{path}");
    }
    let unranged = Observation {
        first_line: None,
        last_line: None,
        line_sha256: Vec::new(),
        ..whole(CHART, CHART_TEXT)
    };
    assert!(!admitted(&settings, true, &[unranged]));
}

#[test]
fn unusable_evidence_falls_through_to_the_ordinary_path() {
    let tree = worktree(&[(SUMMARY, SUMMARY_TEXT)]);
    let cancel = AtomicBool::new(false);
    let stale = Observation {
        line_sha256: vec![line_sha256("other"); 3],
        ..read(SUMMARY, SUMMARY_TEXT, 1, 3)
    };
    assert!(
        run(
            tree.path(),
            (SUMMARY, SUMMARY_TEXT),
            &[stale],
            None,
            &cancel
        )
        .is_none()
    );
    let halted = AtomicBool::new(true);
    assert!(
        run(
            tree.path(),
            (SUMMARY, SUMMARY_TEXT),
            &[whole(SUMMARY, SUMMARY_TEXT)],
            None,
            &halted
        )
        .is_none()
    );
    std::fs::remove_file(tree.path().join(SUMMARY)).unwrap();
    assert!(
        run(
            tree.path(),
            (SUMMARY, SUMMARY_TEXT),
            &[whole(SUMMARY, SUMMARY_TEXT)],
            None,
            &cancel
        )
        .is_none()
    );
}

#[test]
fn over_bound_lines_claims_and_files_deliver_nothing() {
    let many: String = (0..=MAX_CLAIMS)
        .map(|n| format!("{}% ", 10 + n % 40))
        .collect();
    let wide = md(&format!("RPC calls are faster: {many}"));
    let tree = worktree(&[("docs/wide.md", &wide)]);
    let got = run(
        tree.path(),
        ("docs/wide.md", &wide),
        &[whole("docs/wide.md", &wide)],
        None,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(matches!(got.outcome, Outcome::Nothing) && got.hold.is_none());
    let long: String = (0..=MAX_SPAN_LINES)
        .map(|n| format!("Line {n} is 5% faster.\n"))
        .collect();
    let tree = worktree(&[("docs/long.md", &long)]);
    let got = run(
        tree.path(),
        ("docs/long.md", &long),
        &[whole("docs/long.md", &long)],
        None,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(matches!(got.outcome, Outcome::Nothing));
    let huge = format!("{SUMMARY_TEXT}{}", "x".repeat(MAX_FILE_BYTES as usize));
    let tree = worktree(&[(SUMMARY, &huge)]);
    assert!(
        run(
            tree.path(),
            (SUMMARY, &huge),
            &[read(SUMMARY, &huge, 1, 3)],
            None,
            &AtomicBool::new(false)
        )
        .is_none()
    );
}

#[test]
fn nested_fences_hide_their_examples() {
    let fenced = "# Report\n\n````text\n```\nRPC calls are 21% faster on Linux.\n```\n````\n";
    let tree = worktree(&[("docs/fenced.md", fenced)]);
    let got = run(
        tree.path(),
        ("docs/fenced.md", fenced),
        &[whole("docs/fenced.md", fenced)],
        None,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(matches!(got.outcome, Outcome::Nothing));
}

#[test]
fn credential_looking_text_never_appears() {
    let canary = "sk-live-CANARY0123456789";
    let a = md(&format!(
        "RPC calls on live hosts are 20% faster on {canary} across all CANARYTOKEN0123456789 runs."
    ));
    let b = md("RPC calls on live hosts runs are 30% faster.");
    let text = reconcile(("docs/a.md", &a), ("docs/b.md", &b)).unwrap();
    assert!(text.contains("differs beyond rounding"), "{text}");
    assert!(!text.contains("CANARY") && !text.contains("sk-"), "{text}");
    // An over-long numeric lexeme is not a figure.
    assert!(figures("1234567890123% faster", 8).unwrap().is_empty());
}

#[test]
fn figures_keep_units_ranges_and_precision() {
    let got = |text: &str| -> Vec<(i64, i64, Unit)> {
        figures(text, MAX_CLAIMS)
            .unwrap()
            .into_iter()
            .map(|f| (f.lo.mantissa, f.hi.mantissa, f.unit))
            .collect()
    };
    assert_eq!(
        got("13\u{2013}47% and 14x, 13.8\u{d7}"),
        [
            (13, 47, Unit::Percent),
            (14, 14, Unit::Ratio),
            (138, 138, Unit::Ratio)
        ]
    );
    assert!(
        got("6.0.1 on .NET 10 with v7 0x1F 7.0 and 3 x 4, -5% or +5%, 30\u{2013}20%").is_empty()
    );
    assert_eq!(
        qualifiers("across all 18 cells of 6 benchmarks only .NET 8, here", 7),
        [
            ("all 18 cells".to_owned(), 7),
            ("of 6 benchmarks".to_owned(), 7),
            ("only .NET 8".to_owned(), 7)
        ]
    );
}

#[test]
fn module_source_has_no_evaluation_repository_literals() {
    let source = include_str!("../reconcile.rs");
    for word in [
        "munarium",
        "askthefiles",
        "ServiceWire",
        "TcpSim",
        "NpSim",
        "TcpConn",
    ] {
        assert!(!source.contains(word), "{word}");
    }
}
