// SPDX-License-Identifier: Apache-2.0
//! Synthetic N38 fixtures in the shape of the public fixture (a README headline range that links
//! the full tables, and a chart that keeps the unit but loses the scope and the one slower
//! result), with names of their own. Expected facts are written from that shape and the A48
//! rules, not from the implementation.
use super::*;
use crate::service_runtime::agent_hooks::budget::StopToken;
use airk_core::agent_assist::hook::line_sha256;
use std::sync::atomic::AtomicBool;

const README: &str = concat!("READ", "ME.md");
const PERF: &str = "docs/perf.md";
const SVG: &str = "docs/images/perf.svg";
const CANARY: &str = "sk-live-CANARY0123456789";

const README_SOURCE: &str = "# Widget\n\n## History\n\n### Release 3.0\n\nA performance release. Calls are **40–65% faster** than 2.0 over local sockets; connection setup is roughly **9× faster**. Full tables: [Performance](docs/perf.md).\n";
const PERF_SOURCE: &str = "# Performance\n\n![Call cost, 2.0 versus 3.0](images/perf.svg)\n\n## The numbers\n\nBoth versions ran the identical suite on the same machine on the same day. Means are **microseconds per call**; lower is better.\n\n### Steady state — persistent client\n\n| Benchmark | 2.0 | 3.0 | Faster by |\n|---|---:|---:|---:|\n| Small | 20.0 | 12.0 | 40% |\n| List | 60.0 | 21.0 | 65% |\n\n### Connection setup\n\nConnection setup over local sockets is *slower* in 3.0; TCP setup is about 9× faster.\n\nBuild token: sk-live-CANARY0123456789\n";
const SVG_SOURCE: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" role=\"img\" aria-label=\"Bar chart of mean microseconds per call in 2.0 and 3.0; 3.0 is faster in every one.\">\n  <title>Call cost</title>\n  <text x=\"1\" y=\"2\">Mean microseconds per call, same machine.</text>\n  <text x=\"1\" y=\"3\">40% faster</text>\n  <text x=\"1\" y=\"4\">65% faster</text>\n</svg>\n";

fn wording() -> Wording {
    Wording {
        full: false,
        prefix: true,
        wiki: false,
        max_bytes: 4096,
    }
}

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn worktree() -> tempfile::TempDir {
    let root = airk_host::test_support::tempdir().unwrap();
    for (path, text) in [
        (README, README_SOURCE),
        (PERF, PERF_SOURCE),
        (SVG, SVG_SOURCE),
    ] {
        put(root.path(), path, text);
    }
    root
}

fn line(text: &str, needle: &str) -> u32 {
    text.lines().position(|l| l.contains(needle)).unwrap() as u32 + 1
}

fn observed(path: &str, text: &str, first: u32, last: u32) -> Observation {
    Observation {
        path: path.into(),
        first_line: Some(first),
        last_line: Some(last),
        line_sha256: (first..=last)
            .map(|n| line_sha256(text.lines().nth(n as usize - 1).unwrap()))
            .collect(),
    }
}

fn whole(path: &str, text: &str) -> Observation {
    observed(path, text, 1, text.lines().count() as u32)
}

fn prepare_with(
    root: &Path,
    returned: &[Observation],
    embedding: &[String],
    cancel: &AtomicBool,
) -> Option<String> {
    let inputs = Inputs {
        returned,
        embedding,
        wording: wording(),
    };
    let scan = ScanBudget::new(StopToken::new(cancel, None), SCAN);
    prepare(root, &inputs, &scan).map(VerifiedFact::into_text)
}

fn budget() -> ScanBudget<'static> {
    static CANCEL: AtomicBool = AtomicBool::new(false);
    ScanBudget::new(StopToken::new(&CANCEL, None), SCAN)
}

fn run(root: &Path, returned: &[Observation], embedding: &[String]) -> Option<String> {
    prepare_with(root, returned, embedding, &AtomicBool::new(false))
}

#[test]
fn positive_headline_loses_denominator_scope_and_the_slower_result() {
    let tree = worktree();
    let got = run(tree.path(), &[whole(README, README_SOURCE)], &[]).unwrap();
    let at = |needle: &str| format!("`{PERF}:{}`", line(PERF_SOURCE, needle));
    let numbers = at("Means are");
    let expect = [
        format!(
            "Caption measures (AIRK, read from the working folder): `{README}:{}` 40–65%, 9× faster.",
            line(README_SOURCE, "40–65%")
        ),
        format!(
            "- Denominator: the source states mean ({numbers}), per call ({numbers}), microseconds ({numbers})."
        ),
        format!(
            "- Inclusion: the source states same machine ({numbers}), same day ({numbers}), steady state ({}), persistent ({}).",
            at("### Steady state"),
            at("### Steady state")
        ),
        format!("- The source also says slower at {}.", at("*slower*")),
    ];
    assert_eq!(got, expect.join("\n"));
}

#[test]
fn a_chart_keeps_the_unit_but_not_the_scope_or_the_slower_result() {
    let tree = worktree();
    let got = run(tree.path(), &[whole(SVG, SVG_SOURCE)], &[PERF.to_owned()]).unwrap();
    assert!(
        got.starts_with(&format!(
            "Caption measures (AIRK, read from the working folder): `{SVG}:{}` 40% faster; `{SVG}:{}` 65% faster.",
            line(SVG_SOURCE, "40% faster"),
            line(SVG_SOURCE, "65% faster")
        )),
        "{got}"
    );
    assert!(
        got.contains("- Denominator: the source states mean"),
        "{got}"
    );
    assert!(got.contains("- Inclusion: the source states"), "{got}");
    assert!(got.contains("The source also says slower at"), "{got}");
    assert!(!got.to_ascii_lowercase().contains("not found"), "{got}");
    // An SVG with no Markdown file embedding it has no cited source.
    assert!(run(tree.path(), &[whole(SVG, SVG_SOURCE)], &[README.to_owned()]).is_none());
}

#[test]
fn a_value_absent_from_the_cited_source_is_not_reported_as_absent() {
    let tree = worktree();
    let readme = README_SOURCE.replace("**40–65% faster**", "**+800% faster**");
    put(tree.path(), README, &readme);
    let got = run(tree.path(), &[whole(README, &readme)], &[]).unwrap();
    assert!(got.contains("+800%, 9× faster."), "{got}");
    assert!(!got.to_ascii_lowercase().contains("not found"), "{got}");
}

// Review item 1: a source value with another sign is not a witness, values stated in two
// sections (another metric or period) refuse, and a second claim line never qualifies the first.
#[test]
fn witnesses_must_share_the_sign_and_one_section() {
    let tree = worktree();
    let signed = README_SOURCE.replace("**40–65% faster**", "**+40% faster**");
    put(tree.path(), README, &signed);
    put(
        tree.path(),
        PERF,
        &PERF_SOURCE.replace("| 40% |", "| -40% |"),
    );
    let got = run(tree.path(), &[whole(README, &signed)], &[]).unwrap();
    assert!(got.contains("+40%"), "{got}");
    assert!(!got.to_ascii_lowercase().contains("not found"), "{got}");

    let tree = worktree();
    let other =
        format!("{PERF_SOURCE}\n## Throughput last year\n\nMean throughput was 40% higher.\n");
    put(tree.path(), PERF, &other);
    assert!(run(tree.path(), &[whole(README, README_SOURCE)], &[]).is_none());

    let tree = worktree();
    let two = format!(
        "{README_SOURCE}\nMean per call, same machine: lookups are 12% faster. See [Performance](docs/perf.md).\n"
    );
    put(tree.path(), README, &two);
    assert!(run(tree.path(), &[whole(README, &two)], &[]).is_none());
}

// Review item 2: an internal or confidential source, or a period the caption does not share,
// refuses.
#[test]
fn restricted_sources_and_other_periods_refuse() {
    let tree = worktree();
    put(
        tree.path(),
        PERF,
        &PERF_SOURCE.replace(
            "## The numbers\n",
            "## The numbers\n\nInternal only: do not forward.\n",
        ),
    );
    assert!(run(tree.path(), &[whole(README, README_SOURCE)], &[]).is_none());

    let tree = worktree();
    put(
        tree.path(),
        PERF,
        &PERF_SOURCE.replace("on the same day.", "on the same day in Q1."),
    );
    assert!(run(tree.path(), &[whole(README, README_SOURCE)], &[]).is_none());
    let q1 = README_SOURCE.replace("A performance release.", "A Q1 performance release.");
    put(tree.path(), README, &q1);
    assert!(run(tree.path(), &[whole(README, &q1)], &[]).is_some());
}

// Review item 3: comments, SVG titles, aria labels and hidden elements are not visible text, and
// a plain link back to a chart is not an embedding.
#[test]
fn hidden_text_never_counts_as_stated() {
    let tree = worktree();
    let commented =
        README_SOURCE.replace("than 2.0", "<!-- mean per call, same machine --> than 2.0");
    put(tree.path(), README, &commented);
    assert!(run(tree.path(), &[whole(README, &commented)], &[]).is_none());

    let tree = worktree();
    let hidden = SVG_SOURCE.replace(
        "<text x=\"1\" y=\"2\">",
        "<text x=\"1\" y=\"2\" display=\"none\">",
    );
    put(tree.path(), SVG, &hidden);
    assert!(run(tree.path(), &[whole(SVG, &hidden)], &[PERF.to_owned()]).is_none());

    let tree = worktree();
    let labelled = SVG_SOURCE.replace(
        "  <text x=\"1\" y=\"2\">Mean microseconds per call, same machine.</text>\n",
        "",
    );
    put(tree.path(), SVG, &labelled);
    let got = run(tree.path(), &[whole(SVG, &labelled)], &[PERF.to_owned()]).unwrap();
    assert!(got.contains("- Inclusion: the source states"), "{got}");
    assert!(!got.contains("states none"), "{got}");

    let tree = worktree();
    put(
        tree.path(),
        PERF,
        &PERF_SOURCE.replace(
            "![Call cost, 2.0 versus 3.0](images/perf.svg)",
            "[Call cost](images/perf.svg)",
        ),
    );
    assert!(run(tree.path(), &[whole(SVG, SVG_SOURCE)], &[PERF.to_owned()]).is_none());
}

#[test]
fn public_control_without_a_cited_source_or_source_words_delivers_nothing() {
    let tree = worktree();
    let unlinked = README_SOURCE.replace(" Full tables: [Performance](docs/perf.md).", "");
    put(tree.path(), README, &unlinked);
    assert!(run(tree.path(), &[whole(README, &unlinked)], &[]).is_none());

    let tree = worktree();
    put(
        tree.path(),
        PERF,
        "# Performance\n\nThe new release is better.\n",
    );
    assert!(run(tree.path(), &[whole(README, README_SOURCE)], &[]).is_none());

    let tree = worktree();
    let plain = "# Widget\n\nA release with many fixes. See [Performance](docs/perf.md).\n";
    put(tree.path(), README, plain);
    assert!(run(tree.path(), &[whole(README, plain)], &[]).is_none());
}

#[test]
fn disabled_switch_or_missing_request_admits_nothing() {
    let returned = [whole(README, README_SOURCE)];
    let mut settings = AssistSettings::default();
    assert!(!settings.fact_caption_measures);
    assert!(!admitted(&settings, true, &returned));
    settings.fact_caption_measures = true;
    assert!(admitted(&settings, true, &returned));
    assert!(!admitted(&settings, false, &returned));
    assert!(admitted(&settings, true, &[whole(SVG, SVG_SOURCE)]));
    assert!(!admitted(
        &settings,
        true,
        &[observed("src/lib.rs", "fn x() {}\n", 1, 1)]
    ));
}

#[test]
fn unusable_evidence_fails_open() {
    let tree = worktree();
    let stale = observed(README, &"x\n".repeat(10), 7, 7);
    assert!(run(tree.path(), &[stale], &[]).is_none());
    std::fs::remove_file(tree.path().join(PERF)).unwrap();
    assert!(run(tree.path(), &[whole(README, README_SOURCE)], &[]).is_none());
    let tree = worktree();
    assert!(
        prepare_with(
            tree.path(),
            &[whole(README, README_SOURCE)],
            &[],
            &AtomicBool::new(true)
        )
        .is_none()
    );
}

#[test]
fn over_bound_claims_and_documents_deliver_nothing() {
    let tree = worktree();
    let rows: String = (0..5)
        .map(|n| format!("  <text>{}% faster</text>\n", 10 + n))
        .collect();
    let many = format!("<svg>\n{rows}</svg>\n");
    put(tree.path(), SVG, &many);
    assert!(run(tree.path(), &[whole(SVG, &many)], &[PERF.to_owned()]).is_none());

    let tree = worktree();
    let huge = format!("{PERF_SOURCE}{}", "x".repeat(MAX_DOC_BYTES as usize));
    put(tree.path(), PERF, &huge);
    assert!(run(tree.path(), &[whole(README, README_SOURCE)], &[]).is_none());

    let tree = worktree();
    let embedding: Vec<String> = (0..7).map(|n| format!("docs/e{n}.md")).collect();
    for path in &embedding {
        put(
            tree.path(),
            path,
            "# E\n\n![x](images/perf.svg)\n\nMeans are per call.\n",
        );
    }
    assert!(run(tree.path(), &[whole(SVG, SVG_SOURCE)], &embedding).is_none());
    assert!(
        measures("A 1234567890% jump.", &budget())
            .unwrap()
            .is_empty()
    );
}

// Review item 4: every rendered path and value passes the shared guard.
#[test]
fn source_prose_and_secrets_never_appear() {
    let tree = worktree();
    assert!(PERF_SOURCE.contains(CANARY));
    for got in [
        run(tree.path(), &[whole(README, README_SOURCE)], &[]).unwrap(),
        run(tree.path(), &[whole(SVG, SVG_SOURCE)], &[PERF.to_owned()]).unwrap(),
    ] {
        for hidden in [
            CANARY,
            "CANARY",
            "sk-",
            "local sockets",
            "identical suite",
            "Build token",
            "Bar chart",
        ] {
            assert!(!got.contains(hidden), "{hidden}: {got}");
        }
    }
    let tree = worktree();
    let secret = format!("docs/{CANARY}.md");
    put(tree.path(), &secret, PERF_SOURCE);
    let linked = README_SOURCE.replace("](docs/perf.md)", &format!("]({secret})"));
    put(tree.path(), README, &linked);
    let got = run(tree.path(), &[whole(README, &linked)], &[]);
    assert!(
        got.as_deref().is_none_or(|text| !text.contains("CANARY")),
        "{got:?}"
    );
}

#[test]
fn measures_links_and_visible_svg_text() {
    let scan = budget();
    let texts = |line: &str| {
        measures(line, &scan)
            .unwrap()
            .into_iter()
            .map(|m| {
                format!(
                    "{}{}{}",
                    m.sign,
                    m.values.join("–"),
                    if m.times { "×" } else { "%" }
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        texts("Calls are **31–58% faster**; setup is **6× faster** and +410% more."),
        ["31–58%", "6×", "+410%"]
    );
    assert_eq!(
        texts("A 2x gain, 3 to 5% less, version 7.0.0, x2 and 10.5%."),
        ["2×", "3–5%", "10.5%"]
    );
    assert!(texts("Version 2.0 and 2026-10-09.").is_empty());
    assert_eq!(
        resolve("", "docs/perf.md#numbers").as_deref(),
        Some("docs/perf.md")
    );
    assert_eq!(
        resolve("docs", "images/perf.svg").as_deref(),
        Some("docs/images/perf.svg")
    );
    assert_eq!(
        resolve("docs", concat!("../READ", "ME.md")).as_deref(),
        Some(README)
    );
    assert!(resolve("", "../escape.md").is_none());
    assert!(resolve("", "https://example.com/x.md").is_none());
    assert_eq!(
        periods("Q2 and FY26, March 2026, may", &budget()).unwrap(),
        ["fy26", "march 2026", "q2"]
    );
}

#[test]
fn sources_have_no_evaluation_repository_literals() {
    let words = [
        ["muna", "rium"].concat(),
        ["Service", "Wire"].concat(),
        ["askthe", "files"].concat(),
        ["Np", "Conn"].concat(),
        ["Thread", "ripper"].concat(),
        ["9", "20"].concat(),
    ];
    for (name, source) in [
        ("module", include_str!("../measure_caption.rs")),
        ("tests", include_str!("tests.rs")),
    ] {
        for word in &words {
            assert!(!source.contains(word.as_str()), "{name}: {word}");
        }
    }
}

// Re-review item 1: SVG text the parser cannot prove visible refuses.
#[test]
fn svg_text_of_unproven_visibility_refuses() {
    for hidden in [
        SVG_SOURCE.replace(
            "<text x=\"1\" y=\"2\">",
            "<text x='1' y='2' display='none'>",
        ),
        SVG_SOURCE.replace(
            "<text x=\"1\" y=\"2\">",
            "<text x=\"1\" y=\"2\" style=\"visibility: hidden\">",
        ),
        SVG_SOURCE.replace(
            "<text x=\"1\" y=\"2\">",
            "<text x=\"1\" y=\"2\" opacity=\"0.0\">",
        ),
        SVG_SOURCE.replace(
            "<text x=\"1\" y=\"2\">",
            "<text x=\"1\" y=\"2\" aria-hidden=\"true\">",
        ),
        SVG_SOURCE.replace("</svg>", "  <!-- <text>20% faster</text> -->\n</svg>"),
        SVG_SOURCE.replace("</svg>", "  <defs><text>20% faster</text></defs>\n</svg>"),
    ] {
        let tree = worktree();
        put(tree.path(), SVG, &hidden);
        assert!(
            run(tree.path(), &[whole(SVG, &hidden)], &[PERF.to_owned()]).is_none(),
            "{hidden}"
        );
    }
}

// Re-review item 2: a cited fragment binds its section; values elsewhere do not establish it.
#[test]
fn a_cited_fragment_binds_the_section() {
    let tree = worktree();
    let readme = README_SOURCE.replace("](docs/perf.md)", "](docs/perf.md#named-pipes)");
    put(tree.path(), README, &readme);
    assert!(run(tree.path(), &[whole(README, &readme)], &[]).is_none());
    let perf = format!(
        "{PERF_SOURCE}\n## Named pipes\n\nRaw timings only: 20.0 and 12.0 microseconds per call.\n"
    );
    put(tree.path(), PERF, &perf);
    assert!(run(tree.path(), &[whole(README, &readme)], &[]).is_none());
    let readme = README_SOURCE.replace("](docs/perf.md)", "](docs/perf.md#the-numbers)");
    put(tree.path(), README, &readme);
    put(tree.path(), PERF, PERF_SOURCE);
    assert!(run(tree.path(), &[whole(README, &readme)], &[]).is_some());
}

// Re-review item 3: a negated claim refuses, and a negated opposite is not a caveat.
#[test]
fn negated_claims_refuse_and_negated_caveats_are_not_reported() {
    let tree = worktree();
    let negated = README_SOURCE.replace(
        "Calls are **40–65% faster**",
        "Calls are not **40–65% faster**",
    );
    put(tree.path(), README, &negated);
    assert!(run(tree.path(), &[whole(README, &negated)], &[]).is_none());
    let two = README_SOURCE.replace(
        "roughly **9× faster**",
        "roughly **9× faster** and setup is slower",
    );
    put(tree.path(), README, &two);
    assert!(run(tree.path(), &[whole(README, &two)], &[]).is_none());

    let tree = worktree();
    put(
        tree.path(),
        PERF,
        &PERF_SOURCE.replace(
            "Connection setup over local sockets is *slower* in 3.0;",
            "Setup was never slower in 3.0;",
        ),
    );
    let got = run(tree.path(), &[whole(README, README_SOURCE)], &[]).unwrap();
    assert!(!got.contains("The source also says slower"), "{got}");
}

// Re-review item 4: periods keep month or quarter with its year, and a vague period refuses.
#[test]
fn periods_keep_their_year_and_vague_periods_refuse() {
    assert_ne!(
        periods("May 2024 results", &budget()).unwrap(),
        periods("June 2024 results", &budget()).unwrap()
    );
    assert_ne!(
        periods("Q1 2024 and Q2 2025", &budget()).unwrap(),
        periods("Q1 2025 and Q2 2024", &budget()).unwrap()
    );
    assert!(periods("Results for this quarter", &budget()).is_err());
    assert!(periods("We may ship soon", &budget()).unwrap().is_empty());
    let tree = worktree();
    let readme =
        README_SOURCE.replace("A performance release.", "A June 2024 performance release.");
    put(tree.path(), README, &readme);
    put(
        tree.path(),
        PERF,
        &PERF_SOURCE.replace("on the same day.", "on the same day in May 2024."),
    );
    assert!(run(tree.path(), &[whole(README, &readme)], &[]).is_none());
}

// Re-review item 5: structured internal classifications refuse.
#[test]
fn structured_internal_classifications_refuse() {
    for perf in [
        format!("---\naudience: \"internal\"\n---\n{PERF_SOURCE}"),
        format!("---\n'audience': 'internal'\n---\n{PERF_SOURCE}"),
        format!("---\nmeta: {{audience: internal}}\n---\n{PERF_SOURCE}"),
        format!("\u{feff}---\naudience: public\n---\n{PERF_SOURCE}"),
        format!("---\ntitle: unclosed\n{PERF_SOURCE}"),
        PERF_SOURCE.replace(
            "## The numbers",
            "## Internal\n\nTeam notes.\n\n## The numbers",
        ),
    ] {
        let tree = worktree();
        put(tree.path(), PERF, &perf);
        assert!(
            run(tree.path(), &[whole(README, README_SOURCE)], &[]).is_none(),
            "{perf}"
        );
    }
    let tree = worktree();
    put(
        tree.path(),
        PERF,
        &format!("---\naudience: public\n---\n{PERF_SOURCE}"),
    );
    assert!(run(tree.path(), &[whole(README, README_SOURCE)], &[]).is_some());
}

// Re-review item 6: a typographic minus keeps its sign, and an over-limit line refuses.
#[test]
fn signs_are_kept_and_over_limit_lines_refuse() {
    let scan = budget();
    let found = measures("Latency is −20% lower.", &scan).unwrap();
    assert_eq!(found[0].sign, "-");
    let nine: String = (1..=9).map(|n| format!("{n}% faster, ")).collect();
    assert!(measures(&nine, &scan).is_err());
    let tree = worktree();
    let readme = README_SOURCE.replace("**40–65% faster**", "**−40% faster**");
    put(tree.path(), README, &readme);
    let got = run(tree.path(), &[whole(README, &readme)], &[]).unwrap();
    assert!(got.contains("-40%, 9× faster."), "{got}");
    assert!(!got.to_ascii_lowercase().contains("not found"), "{got}");
}

// Re-review item 7: a long digit run is read once and a long line observes cancellation.
#[test]
fn long_numeric_runs_are_linear_and_cancellable() {
    let scan = budget();
    let started = std::time::Instant::now();
    let line = format!("{}% faster", "7".repeat(200_000));
    assert!(measures(&line, &scan).unwrap().is_empty());
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    let cancel = AtomicBool::new(true);
    let stopped = ScanBudget::new(StopToken::new(&cancel, None), SCAN);
    assert!(measures(&"x ".repeat(4096), &stopped).is_err());
}

// Re-review item 8: an incomplete index reply refuses.
#[test]
fn incomplete_search_replies_refuse() {
    let hit = |path: &str| json!({ "path": path, "line": 1, "kind": "text", "role": "document", "live": "current" });
    let reply = |results: Value, total: u64, dropped: u64, limit: Option<&str>| {
        let mut value = json!({
            "schema": FIND_SCHEMA,
            "query": "perf.svg",
            "revision": "1",
            "outcome": "found",
            "results": results,
            "total": total,
            "dropped": dropped,
        });
        if let Some(limit) = limit {
            value["limit_reached"] = json!(limit);
        }
        value
    };
    let results = json!([hit("docs/a.md"), hit("docs/b.md")]);
    let mut scoped = reply(results.clone(), 2, 0, None);
    scoped["read_scope"] = json!("working_folder");
    scoped["request_id"] = json!("synthetic-request");
    scoped["scope_observation"] = json!({"mismatches": []});
    assert_eq!(
        indexed_pages(scoped, SVG, MAX_SOURCES, is_prose, &budget()).unwrap(),
        ["docs/a.md", "docs/b.md"]
    );
    for reply in [
        reply(results.clone(), 7, 0, None),
        reply(results.clone(), 2, 1, None),
        reply(results.clone(), 2, 0, Some("size")),
        json!({ "results": results, "total": 2, "dropped": 0 }),
    ] {
        assert!(indexed_pages(reply, SVG, MAX_SOURCES, is_prose, &budget()).is_none());
    }
}

// The dispatcher holds only a box, so this case cannot grow the shared future.
#[test]
fn svg_title_never_licenses_a_raw_or_split_text_fallback() {
    for svg in [
        "<svg><title>Cost</title><foreignObject><text>40% faster</text></foreignObject></svg>",
        "<svg><title><text>40% faster</text></title></svg>",
        "<svg><title>Cost</title><text>not<tspan>40% faster</tspan></text></svg>",
        "<svg><title>Cost</title><text>n&#111;t 40% faster</text></svg>",
    ] {
        let tree = worktree();
        put(tree.path(), SVG, svg);
        assert!(run(tree.path(), &[whole(SVG, svg)], &[PERF.to_owned()]).is_none());
    }
}

#[test]
fn markdown_cannot_join_a_direction_across_a_comment() {
    let tree = worktree();
    let caption =
        "# Brief\n\nCalls are **40% fast<!-- historical note -->er**. [Metrics](docs/perf.md).\n";
    put(tree.path(), README, caption);
    assert!(run(tree.path(), &[whole(README, caption)], &[]).is_none());
}

#[test]
fn hidden_image_links_are_not_embeddings() {
    for page in [
        "# Measurements\n\n<!-- ![Plot](images/perf.svg) -->\n\nMean per call: 40%.\n",
        "# Measurements\n\n<div hidden><img src=\"images/perf.svg\"></div>\n\nMean per call: 40%.\n",
        "# Measurements\n\n![Plot](images/perf.svg)\n\n<head><base href=\"other/\"></head>\n\nMean per call: 40%.\n",
    ] {
        let tree = worktree();
        put(tree.path(), PERF, page);
        assert!(run(tree.path(), &[whole(SVG, SVG_SOURCE)], &[PERF.to_owned()]).is_none());
    }
}

#[test]
fn a_long_live_line_cannot_exhaust_the_match_budget_silently() {
    static ACTIVE: AtomicBool = AtomicBool::new(false);
    let scan = ScanBudget::new(
        StopToken::new(&ACTIVE, None),
        ScanLimits {
            matches: 4,
            bytes: 1024,
        },
    );
    assert!(links("00000000000000000![Plot](p.svg)", &scan).is_none());
}

#[test]
fn n38_keeps_its_hook_future_out_of_the_shared_stack_frame() {
    fn inline_bytes<F: std::future::Future>(
        _: impl FnOnce(&'static Context<'static>) -> F,
    ) -> usize {
        std::mem::size_of::<F>()
    }
    assert_eq!(
        inline_bytes(|cx| after_read(cx, "", "", &[], Instant::now())),
        std::mem::size_of::<usize>()
    );
}
