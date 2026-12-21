// SPDX-License-Identifier: Apache-2.0
//! Synthetic N26 fixtures in the shape of the public fixture (a public operator guide whose
//! troubleshooting table has a row for the named release and a row for an unreleased one, and a
//! more specific internal implementation ledger), with names of their own. Expected facts are
//! written from that shape and the A39 rules, not from the implementation.
use super::*;
use crate::service_runtime::agent_hooks::budget::StopToken;
use airk_core::agent_assist::hook::line_sha256;
use std::sync::atomic::AtomicBool;

const GUIDE: &str = "docs/guides/jobs.md";
const README: &str = concat!("READ", "ME.md");
const LEDGER: &str = "docs/design/runner-ledger.md";
const ONCALL: &str = "docs/ops/oncall.md";
const CANARY: &str = "sk-live-CANARY0123456789";

const GUIDE_SOURCE: &str = "---\naudience: public\n---\n# Operating the job runner\n\n## Troubleshooting\n\n| Symptom | Action |\n|---|---|\n| Job stays `running` after a worker restart | On v1.4, cancel the job with `acmectl jobs cancel <id>`, fix the worker, then enqueue it again. |\n| Job `failed` after its final lease lapsed | Since 1.5 the runner fails a `running` job whose final claim lapsed; enqueue it again. |\n| Permission denied on the cache | Check the cache directory owner. |\n\n## Cancelling jobs\n\nCancellation moves a `pending` or `running` job to `cancelled`.\n";
const README_SOURCE: &str =
    "# Job runner\n\nA job that stays running needs the troubleshooting guide.\n";
const LEDGER_SOURCE: &str = "# Runner implementation ledger\n\nStatus: candidate. The 1.5 cleanup fails stuck running jobs after the final claim lapses (sk-live-CANARY0123456789).\n";
const ONCALL_SOURCE: &str = "---\naudience: internal\n---\n# On-call notes\n\nFor version 1.4.0, restart the running worker by hand.\n";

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
        (GUIDE, GUIDE_SOURCE),
        (README, README_SOURCE),
        (LEDGER, LEDGER_SOURCE),
        (ONCALL, ONCALL_SOURCE),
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

/// The agent's read of the troubleshooting table.
fn table_read() -> Observation {
    observed(
        GUIDE,
        GUIDE_SOURCE,
        line(GUIDE_SOURCE, "| Symptom"),
        line(GUIDE_SOURCE, "Permission denied"),
    )
}

fn extra() -> Vec<String> {
    vec![README.to_owned()]
}

fn prepare_with(
    root: &Path,
    version: &str,
    term: Option<&str>,
    returned: &[Observation],
    extra: &[String],
    unread_internal: usize,
    cancel: &AtomicBool,
) -> Option<String> {
    let request = Request {
        version,
        term,
        wording: wording(),
    };
    let scan = ScanBudget::new(StopToken::new(cancel, None), SCAN);
    prepare(root, &request, returned, extra, unread_internal, &scan).map(VerifiedFact::into_text)
}

/// The index returned the guide, the README and the ledger. The ledger is
/// internal by path and is excluded before any read.
fn run(
    root: &Path,
    version: &str,
    term: Option<&str>,
    returned: &[Observation],
    extra: &[String],
) -> Option<String> {
    prepare_with(
        root,
        version,
        term,
        returned,
        extra,
        1,
        &AtomicBool::new(false),
    )
}

#[test]
fn positive_public_shape_cites_fitting_public_rows_and_counts_internal_notes() {
    let tree = worktree();
    let got = run(
        tree.path(),
        "1.4.0",
        Some("running"),
        &[table_read()],
        &extra(),
    )
    .unwrap();
    let expect = [
        "Support sources (AIRK, read from the working folder) for version 1.4.0, public documents only:".to_owned(),
        format!("- applies to 1.4.0: `{GUIDE}:{}` (marker 1.4).", line(GUIDE_SOURCE, "worker restart")),
        format!("- describes 1.5; not applicable to 1.4.0: `{GUIDE}:{}`.", line(GUIDE_SOURCE, "final lease lapsed")),
        format!("- no version marker: `{README}:{}`.", line(README_SOURCE, "stays running")),
        "- internal note excluded: 1 document.".to_owned(),
    ];
    assert_eq!(got, expect.join("\n"));
}

#[test]
fn internal_paths_content_and_secrets_never_appear() {
    let tree = worktree();
    let got = run(
        tree.path(),
        "1.4.0",
        Some("running"),
        &[table_read()],
        &extra(),
    )
    .unwrap();
    assert!(LEDGER_SOURCE.contains(CANARY));
    for hidden in [
        LEDGER,
        ONCALL,
        "ledger",
        "oncall",
        CANARY,
        "CANARY",
        "sk-",
        "candidate",
        "restart the running worker",
    ] {
        assert!(!got.contains(hidden), "{hidden}: {got}");
    }
    for prose in [
        "acmectl",
        "enqueue it again",
        "Permission denied",
        "troubleshooting guide",
    ] {
        assert!(!got.contains(prose), "{prose}: {got}");
    }
    // An explicit internal label on a follow-up source also refuses the resolution.
    assert!(
        run(
            tree.path(),
            "1.4.0",
            Some("running"),
            &[table_read()],
            &[ONCALL.to_owned()]
        )
        .is_none()
    );
    // A credential-shaped public path is refused by the citation guard, never rendered.
    let tree = worktree();
    let secret = format!("docs/guides/{CANARY}.md");
    put(
        tree.path(),
        &secret,
        "# Secret\n\nA running job on v1.4 is cancelled.\n",
    );
    let got = run(
        tree.path(),
        "1.4.0",
        Some("running"),
        &[table_read()],
        &[secret],
    );
    assert!(
        got.as_deref().is_none_or(|text| !text.contains("CANARY")),
        "{got:?}"
    );
}

#[test]
fn public_control_with_only_internal_or_unmarked_sources_delivers_nothing() {
    let tree = worktree();
    let ledger = observed(LEDGER, LEDGER_SOURCE, 1, 3);
    assert!(
        run(
            tree.path(),
            "1.4.0",
            Some("running"),
            &[ledger],
            &[README.to_owned()]
        )
        .is_none()
    );
    let plain = "# Guide\n\n| Symptom | Action |\n|---|---|\n| Job stays running | Cancel and enqueue it again. |\n";
    put(tree.path(), GUIDE, plain);
    assert!(
        run(
            tree.path(),
            "1.4.0",
            Some("running"),
            &[observed(GUIDE, plain, 3, 5)],
            &[]
        )
        .is_none()
    );
}

#[test]
fn heading_markers_scope_unmarked_lines() {
    let tree = worktree();
    let guide = "# Guide\n\n## Behaviour since 1.5\n\nA running job whose claim lapsed is failed.\n\n## Release 1.4 notes\n\nCancel a running job, then enqueue it.\n";
    put(tree.path(), GUIDE, guide);
    let got = run(
        tree.path(),
        "1.4.0",
        Some("running"),
        &[observed(GUIDE, guide, 1, 9)],
        &[],
    )
    .unwrap();
    assert!(
        got.contains(&format!("- applies to 1.4.0: `{GUIDE}:9` (marker 1.4).")),
        "{got}"
    );
    assert!(
        got.contains(&format!(
            "- describes 1.5; not applicable to 1.4.0: `{GUIDE}:5`."
        )),
        "{got}"
    );
}

// Review item 5: a heading inside a fenced example never sets the version scope.
#[test]
fn a_heading_inside_a_code_example_does_not_scope_later_lines() {
    let tree = worktree();
    let guide = "# Guide for version 2.5\n\n```markdown\n## Release 2.4\n```\n\nRestart a running worker.\n";
    put(tree.path(), GUIDE, guide);
    let got = run(
        tree.path(),
        "2.4.0",
        Some("running"),
        &[observed(GUIDE, guide, 1, 7)],
        &[],
    )
    .unwrap();
    assert!(
        got.contains(&format!(
            "- describes 2.5; not applicable to 2.4.0: `{GUIDE}:7`."
        )),
        "{got}"
    );
    assert!(!got.contains("applies to"), "{got}");
}

// Review item 1: an unsupported, conflicting or unclosed declaration refuses the resolution
// instead of falling back to a public directory.
#[test]
fn malformed_front_matter_refuses_instead_of_falling_back_to_the_path() {
    let body = "# Guide\n\nOn v1.4, cancel the running job.\n";
    for front in [
        "---\naudience: internal # on-call only\n---\n",
        "---\naudience: public\naudience: internal\n---\n",
        "---\naudience: partners\n---\n",
        "---\ntitle: unclosed\n",
    ] {
        let tree = worktree();
        let text = format!("{front}{body}");
        put(tree.path(), GUIDE, &text);
        let count = text.lines().count() as u32;
        assert!(
            run(
                tree.path(),
                "1.4.0",
                Some("running"),
                &[observed(GUIDE, &text, 1, count)],
                &[]
            )
            .is_none(),
            "{front}"
        );
    }
    assert_eq!(front_matter("# No block\n"), Ok(None));
    assert_eq!(front_matter("---\ntitle: x\n---\n"), Err(()));
    assert_eq!(front_matter("---\naudience: \"public\"\n---\n"), Err(()));
    assert_eq!(
        front_matter("---\naudience: public\n---\n"),
        Ok(Some(Audience::Public))
    );
}

// Review item 4: incidental numbers are not markers, an interval is evaluated whole, and a
// prerelease suffix or an unpaired combination refuses.
#[test]
fn version_markers_require_a_product_marker_and_a_complete_constraint() {
    let cancel = AtomicBool::new(false);
    let scan = ScanBudget::new(StopToken::new(&cancel, None), SCAN);
    let markers = |line: &str| markers(line, &scan);
    let at = |line: &str| {
        markers(line)
            .unwrap()
            .iter()
            .map(|m| m.version.text())
            .collect::<Vec<_>>()
    };
    assert_eq!(at("For v2.5, use a retry delay of 2.4 seconds."), ["2.5"]);
    assert!(
        markers("Address 10.0.0.1, published 2026-10-09, build 123.")
            .unwrap()
            .is_empty()
    );
    assert!(markers("Use x1.4 or 1.4x.").unwrap().is_empty());
    assert!(markers("In 1.4.2 it changed.").unwrap().is_empty());
    assert!(markers("Fixed in v1.5.0-rc.1.").is_err());
    let fit = |line: &str, requested: &str| {
        let requested = Version::parse(requested).unwrap();
        constraint(markers(line).unwrap())
            .unwrap()
            .map(|c| c.applies(&requested))
    };
    assert_eq!(fit("On v1.4, cancel it.", "1.4.0"), Some(true));
    assert_eq!(fit("Since 1.5 it fails.", "1.4.0"), Some(false));
    assert_eq!(fit("Since 1.2 it is supported.", "1.4.0"), Some(true));
    assert_eq!(fit("Until 1.5 it is retried.", "1.4.0"), Some(true));
    assert_eq!(fit("Before 1.4 it was absent.", "1.4.0"), Some(false));
    assert_eq!(
        fit("Since v2.4 until v2.5 it retries.", "2.6.0"),
        Some(false)
    );
    assert_eq!(
        fit("Since v2.4 until v2.5 it retries.", "2.4.1"),
        Some(true)
    );
    assert!(constraint(markers("Works on v2.4 and v2.5.").unwrap()).is_err());

    let tree = worktree();
    let guide = "# Guide\n\n| Symptom | Action |\n|---|---|\n| Job stays running | Fixed in v1.4.0-rc.1. |\n";
    put(tree.path(), GUIDE, guide);
    assert!(
        run(
            tree.path(),
            "1.4.0",
            Some("running"),
            &[observed(GUIDE, guide, 3, 5)],
            &[]
        )
        .is_none()
    );
}

// Re-review item 2: a quoted or flow-style key, a byte-order mark or another front-matter syntax
// refuses; a guide directory never makes such a file public.
#[test]
fn uncertain_front_matter_refuses_instead_of_falling_back_to_public() {
    let body = "# Guide\n\nOn v1.4, cancel the running job.\n";
    for front in [
        "---\n\"audience\": internal\n---\n",
        "---\n\"\\u0061udience\": internal\n---\n",
        "---\naudience: public\n\"\\u0061udience\": internal\n---\n",
        "\n---\n\"\\u0061udience\": internal\n---\n",
        "---\nAudience: public\n---\n",
        "---\n  audience: public\n---\n",
        "---\ntitle: Guide only\n---\n",
        "---\n---\n",
        "---\n'audience': internal\n---\n",
        "---\n{audience: internal}\n---\n",
        "---\nmeta: {audience: internal}\n---\n",
        "+++\naudience = \"internal\"\n+++\n",
        "\u{feff}---\naudience: internal\n---\n",
    ] {
        let tree = worktree();
        let text = format!("{front}{body}");
        put(tree.path(), GUIDE, &text);
        let count = text.lines().count() as u32;
        assert!(front_matter(&text).is_err(), "{front:?}");
        assert!(
            run(
                tree.path(),
                "1.4.0",
                Some("running"),
                &[observed(GUIDE, &text, 1, count)],
                &[]
            )
            .is_none(),
            "{front:?}"
        );
    }
}

// Re-review item 7: one pathological line stops at the marker bound in linear time, and a long
// line observes cancellation inside the line.
#[test]
fn a_pathological_marker_line_stops_at_the_bound_and_observes_cancellation() {
    let tree = worktree();
    let line = format!("A running job {}\n", "v1.4 ".repeat(52_000));
    let guide = format!("# Guide\n\n{line}");
    put(tree.path(), GUIDE, &guide);
    let started = std::time::Instant::now();
    assert!(
        run(
            tree.path(),
            "1.4.0",
            Some("running"),
            &[observed(GUIDE, &guide, 3, 3)],
            &[]
        )
        .is_none()
    );
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );

    let cancel = AtomicBool::new(false);
    let scan = ScanBudget::new(StopToken::new(&cancel, None), SCAN);
    let long = format!("Since v1.4, {}", "x 1.4 ".repeat(10_000));
    assert_eq!(markers(&long, &scan).map(|m| m.len()), Ok(1));
    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(markers(&long, &scan).is_err());
}

#[test]
fn cancellation_refuses_a_single_numeric_run_and_the_backward_cue_scan() {
    let cancel = AtomicBool::new(false);
    let scan = ScanBudget::new(StopToken::new(&cancel, None), SCAN);
    let oversized = format!("v{}1", "1.".repeat(24_000));
    let cue = format!("Since{}1.4", " ".repeat(48_000));
    let at = cue.len() - "1.4".len();

    assert!(markers(&oversized, &scan).unwrap().is_empty());
    assert_eq!(word_before(&cue, at, &scan).as_deref(), Ok("since"));

    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(markers(&oversized, &scan).is_err());
    assert!(word_before(&cue, at, &scan).is_err());
}

// Review item 6: hits that are internal by path are removed before candidates are chosen, so
// they cannot crowd out a public guide, and too many remaining candidates refuse.
#[test]
fn internal_hits_are_excluded_before_candidates_and_overflow_refuses() {
    use super::super::search::{decode_reply, fixture as find};
    let hits: Vec<_> = (0..7)
        .map(|n| format!("docs/design/note{n}.md"))
        .chain(["docs/guides/public.md", GUIDE, "src/lib.rs"].map(str::to_owned))
        .map(|path| find::hit(&path, 1, "text", "documents", None, "matched"))
        .collect();
    let reply = decode_reply(find::body(hits, 10, Vec::new()), "guide").unwrap();
    let (candidates, internal) = indexed_markdown(&reply, GUIDE);
    assert_eq!(candidates, ["docs/guides/public.md"]);
    assert_eq!(internal, 7);

    let tree = worktree();
    let docs: Vec<String> = (0..7).map(|n| format!("docs/guides/extra{n}.md")).collect();
    for path in &docs {
        put(tree.path(), path, "# Extra\n");
    }
    assert!(
        run(
            tree.path(),
            "1.4.0",
            Some("running"),
            &[table_read()],
            &docs
        )
        .is_none()
    );
}

#[test]
fn disabled_switch_or_missing_request_admits_nothing() {
    let returned = [table_read()];
    let mut settings = AssistSettings::default();
    assert!(!settings.fact_support_sources);
    assert!(!admitted(&settings, true, &returned));
    settings.fact_support_sources = true;
    assert!(admitted(&settings, true, &returned));
    assert!(!admitted(&settings, false, &returned));
    let code = [observed("src/lib.rs", "fn x() {}\n", 1, 1)];
    assert!(!admitted(&settings, true, &code));
}

#[test]
fn unusable_evidence_fails_open() {
    let tree = worktree();
    let stale = observed(GUIDE, &"x\n".repeat(20), 8, 10);
    assert!(run(tree.path(), "1.4.0", Some("running"), &[stale], &extra()).is_none());
    assert!(
        run(
            tree.path(),
            "1.4.0",
            Some("running"),
            &[table_read()],
            &["docs/missing.md".to_owned()]
        )
        .is_none()
    );
    let cancelled = AtomicBool::new(true);
    assert!(
        prepare_with(
            tree.path(),
            "1.4.0",
            Some("running"),
            &[table_read()],
            &extra(),
            1,
            &cancelled
        )
        .is_none()
    );
    assert!(
        run(
            tree.path(),
            "not-a-version",
            Some("running"),
            &[table_read()],
            &extra()
        )
        .is_none()
    );
}

#[test]
fn over_bound_sources_deliver_nothing() {
    let tree = worktree();
    let rows: String = (0..12)
        .map(|n| format!("| Job {n} stays running | Since 1.{n}, cancel it. |\n"))
        .collect();
    let many = format!("# Guide\n\n| Symptom | Action |\n|---|---|\n{rows}");
    put(tree.path(), GUIDE, &many);
    let count = many.lines().count() as u32;
    assert!(
        run(
            tree.path(),
            "1.4.0",
            Some("running"),
            &[observed(GUIDE, &many, 1, count)],
            &[]
        )
        .is_none()
    );

    let tree = worktree();
    let huge = format!("{GUIDE_SOURCE}{}", "x".repeat(MAX_DOC_BYTES as usize));
    put(tree.path(), GUIDE, &huge);
    assert!(run(tree.path(), "1.4.0", Some("running"), &[table_read()], &[]).is_none());
}

#[test]
fn audiences_follow_the_closed_rules() {
    assert_eq!(
        audience("docs/design/plan.md", ""),
        Some(Audience::Internal)
    );
    assert_eq!(
        audience("product/docs/design/release-ledger.md", ""),
        Some(Audience::Internal)
    );
    assert_eq!(
        audience("notes/internal/x.md", ""),
        Some(Audience::Internal)
    );
    assert_eq!(
        audience("docs/x.md", "---\naudience: internal\n---\n"),
        None
    );
    assert_eq!(
        audience("docs/guides/x.md", "---\naudience: internal\n---\n"),
        None
    );
    assert_eq!(audience("docs/guides/x.md", ""), Some(Audience::Public));
    assert_eq!(audience("docs/api/x.md", ""), Some(Audience::Public));
    assert_eq!(audience("product/README.md", ""), Some(Audience::Public));
    assert_eq!(
        audience("docs/x.md", "---\naudience: public\n---\n"),
        Some(Audience::Public)
    );
    assert_eq!(
        audience("docs/x.md", "audience: public\n"),
        Some(Audience::Unknown)
    );
    assert_eq!(audience("docs/x.md", ""), Some(Audience::Unknown));
    assert_eq!(
        audience("docs/guides/x.md", "---\naudience: staff\n---\n"),
        None
    );
}

// Review item 10: neither the module nor these tests copy evaluation-repository names or paths.
#[test]
fn sources_have_no_evaluation_repository_literals() {
    let words = [
        ["muna", "rium"].concat(),
        ["Muna", "rium"].concat(),
        ["askthe", "files"].concat(),
        ["Service", "Wire"].concat(),
        ["data", "store"].concat(),
        ["Clear", "View"].concat(),
        ["implementation", "-ledger"].concat(),
    ];
    for source in [include_str!("../support.rs"), include_str!("tests.rs")] {
        for word in &words {
            assert!(!source.contains(word.as_str()), "{word}");
        }
    }
}
