// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::agent_assist::hook::line_sha256;

const COMMIT: &str = "1234567890abcdef1234567890abcdef12345678";
const DOC: &str = "docs/guide.md";
const OTHER: &str = "docs/other.md";

const GUIDE: &str = "# Retry guidance\n\n| Slug | `kind` | `action` | Meaning |\n|---|---|---|---|\n| `busy` | `true` | `repeat` | Wait for the limiting condition to clear. |\n| `slow`, `late` | `false` | `later` | Decide again later. |\n\nEvery other slug carries neither member. A block clears only after a verified repair.\nSession turns remain non-retryable regardless of these members.\n\nOn a budget failure, `kind: false` rules out a repeat and `later` means wait.\n\n## Types\n\nEach row carries a stable anchor, `#row-<slug>`. The console links every slug it\nshows to that anchor, and `coverage_check` checks that every slug has one.\n";
const OTHER_TEXT: &str = "# Checks\n\n| `coverage_check` | verifies the anchors |\n";

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn worktree(doc: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    put(root.path(), ".git/HEAD", &format!("{COMMIT}\n"));
    put(root.path(), DOC, doc);
    put(root.path(), OTHER, OTHER_TEXT);
    root
}

fn lines(doc: &str, first: u32, last: u32) -> Observation {
    Observation {
        path: DOC.into(),
        first_line: Some(first),
        last_line: Some(last),
        line_sha256: doc
            .lines()
            .skip(first as usize - 1)
            .take((last - first + 1) as usize)
            .map(line_sha256)
            .collect(),
    }
}

fn scanned(root: &Path, doc: &str, first: u32, last: u32, candidates: &[&str]) -> Option<Scanned> {
    let candidates: Vec<String> = candidates.iter().map(|c| (*c).to_owned()).collect();
    resolve(
        root,
        DOC,
        &[lines(doc, first, last)],
        &candidates,
        &AtomicBool::new(false),
    )
}

fn text_of(found: &Scanned) -> String {
    render(found, false, true).unwrap()
}

fn at(n: u32) -> String {
    format!("`{DOC}:{n}`")
}

#[test]
fn an_exception_and_a_defined_term_in_the_span_are_listed_without_quoting_prose() {
    let tree = worktree(GUIDE);
    let got = scanned(tree.path(), GUIDE, 8, 11, &[]).unwrap();
    let text = text_of(&got);
    assert!(
        text.starts_with(&format!(
            "Meaning inside the span `{DOC}:8-11` (AIRK, working copy at commit {}):",
            &COMMIT[..7]
        )),
        "{text}"
    );
    assert!(
        text.contains(&format!(
            "- exception clause (cue `only after`) at {}",
            at(8)
        )),
        "{text}"
    );
    assert!(
        text.contains(&format!(
            "- exception clause (cue `regardless of`) at {}",
            at(9)
        )),
        "{text}"
    );
    assert!(
        text.contains(&format!(
            "- defined term `later` at {}; defined at {}",
            at(11),
            at(6)
        )),
        "{text}"
    );
    assert!(
        text.ends_with("\nKeep these when rewriting the span."),
        "{text}"
    );
    for prose in [
        "verified repair",
        "Session turns",
        "limiting condition",
        "budget",
    ] {
        assert!(!text.contains(prose), "{prose}: {text}");
    }
    assert!(!text.contains("`kind`"), "{text}");
}

#[test]
fn a_placeholder_is_listed_and_a_term_is_defined_in_an_indexed_document() {
    let tree = worktree(GUIDE);
    let without = scanned(tree.path(), GUIDE, 15, 16, &[]).unwrap();
    assert_eq!(without.unresolved, ["coverage_check"]);
    let text = text_of(&without);
    assert!(
        text.contains(&format!("- placeholder `<slug>` at {}", at(15))),
        "{text}"
    );
    assert!(!text.contains("coverage_check"), "{text}");
    let with = scanned(tree.path(), GUIDE, 15, 16, &[OTHER]).unwrap();
    let text = text_of(&with);
    assert!(
        text.contains(&format!(
            "- defined term `coverage_check` at {}; defined at `{OTHER}:3`",
            at(16)
        )),
        "{text}"
    );
    assert!(with.unresolved.is_empty());
}

#[test]
fn the_public_control_delivers_nothing() {
    let tree = worktree(GUIDE);
    // Stylistic: a code name with no definition site, no cue, placeholder or keyword.
    let found = scanned(tree.path(), GUIDE, 16, 16, &[]).unwrap();
    assert!(render(&found, false, true).is_none());
    let plain = "# T\n\nThe console links each slug it shows. Never mind the rest.\n";
    let tree = worktree(plain);
    let found = scanned(tree.path(), plain, 1, 3, &[]).unwrap();
    assert!(render(&found, false, true).is_none());
}

#[test]
fn disabled_switch_or_missing_request_or_unranged_read_admits_nothing() {
    let returned = [lines(GUIDE, 8, 11)];
    let mut settings = AssistSettings::default();
    assert!(!admitted(&settings, true, &returned));
    settings.fact_prose_invariants = true;
    assert!(admitted(&settings, true, &returned));
    assert!(!admitted(&settings, false, &returned));
    let code = Observation {
        path: "src/lib.rs".into(),
        ..lines(GUIDE, 8, 11)
    };
    assert!(!admitted(&settings, true, &[code]));
    let unranged = Observation {
        first_line: None,
        last_line: None,
        line_sha256: Vec::new(),
        ..lines(GUIDE, 8, 11)
    };
    assert!(!admitted(&settings, true, &[unranged]));
}

#[test]
fn unusable_evidence_falls_through_to_the_ordinary_path() {
    let tree = worktree(GUIDE);
    let stale = Observation {
        line_sha256: vec![line_sha256("other"); 4],
        ..lines(GUIDE, 8, 11)
    };
    let cancel = AtomicBool::new(false);
    assert!(resolve(tree.path(), DOC, &[stale], &[], &cancel).is_none());
    let outside = Observation {
        path: "../x.md".into(),
        ..lines(GUIDE, 8, 11)
    };
    assert!(resolve(tree.path(), "../x.md", &[outside], &[], &cancel).is_none());
    let halted = AtomicBool::new(true);
    assert!(resolve(tree.path(), DOC, &[lines(GUIDE, 8, 11)], &[], &halted).is_none());
    std::fs::remove_file(tree.path().join(DOC)).unwrap();
    assert!(scanned(tree.path(), GUIDE, 8, 11, &[]).is_none());
}

#[test]
fn over_bound_spans_files_and_item_counts_are_cut_or_deliver_nothing() {
    let many: String = (0..MAX_SPAN_LINES + 1)
        .map(|n| format!("Line {n} unless set.\n"))
        .collect();
    let tree = worktree(&many);
    assert!(scanned(tree.path(), &many, 1, MAX_SPAN_LINES as u32 + 1, &[]).is_none());

    let items: String = (0..MAX_ITEMS + 3)
        .map(|n| format!("Item {n} unless set.\n"))
        .collect();
    let tree = worktree(&items);
    let got = scanned(tree.path(), &items, 1, (MAX_ITEMS + 3) as u32, &[]).unwrap();
    let text = text_of(&got);
    assert_eq!(
        text.matches("\n- exception clause").count(),
        MAX_ITEMS,
        "{text}"
    );
    assert!(
        text.contains("3 further items not listed (limit 12)."),
        "{text}"
    );

    let huge = format!("{GUIDE}{}", "x".repeat(MAX_DOC_BYTES as usize));
    let tree = worktree(&huge);
    assert!(scanned(tree.path(), &huge, 8, 11, &[]).is_none());
}

#[test]
fn credential_looking_text_never_appears() {
    let canary = "sk-live-CANARY0123456789";
    let doc = format!(
        "# T\n\nUse `{canary}` and `{{{{{canary}}}}}` and `<{canary}>` here unless {canary} is set.\nThe `api_key_value` MUST stay.\n"
    );
    let tree = worktree(&doc);
    let got = scanned(tree.path(), &doc, 1, 4, &[]).unwrap();
    let text = text_of(&got);
    assert!(
        !text.contains("CANARY") && !text.contains("sk-") && !text.contains("api_key"),
        "{text}"
    );
    assert!(text.contains("normative keyword `MUST`"), "{text}");
}

#[test]
fn fenced_lines_are_not_scanned() {
    let doc = "# T\n\n```text\nunless {{name}} MUST\n```\n\nPlain words.\n";
    let tree = worktree(doc);
    let got = scanned(tree.path(), doc, 1, 7, &[]).unwrap();
    assert!(render(&got, false, true).is_none());
}

#[test]
fn tokens_cues_and_terms_are_syntactic() {
    assert_eq!(
        placeholders(
            "Set {{name}} or ${HOME} or <NAME> or [TODO] and TBD; keep `a/<slug>` but not <br> or `Vec<u8>` or `<p>`."
        ),
        ["{{name}}", "${HOME}", "<NAME>", "<slug>", "[TODO]", "TBD"]
    );
    assert!(placeholders("{{ }} ${} <> TBDX [todo]").is_empty());
    assert_eq!(
        normative("It MUST NOT fail; it SHOULD log, and may skip. MAY too `MUST`."),
        ["MUST NOT", "SHOULD", "MAY"]
    );
    assert!(normative("must and Shall").is_empty());
    assert_eq!(cue("This rule does not apply here"), Some("does not apply"));
    assert_eq!(
        cue("Everyone with the exception of staff"),
        Some("with the exception of")
    );
    assert_eq!(cue("Never retry; the `unless` word"), None);
    assert!(cue("The excepted case").is_none());
    assert!(term_token("retry_now") && term_token("Retry-After") && term_token("a.b.c"));
    assert!(
        !term_token("ab")
            && !term_token("true")
            && !term_token("kind: false")
            && !term_token("api_key_value")
            && !term_token("0123456789abcdef0123")
            && !term_token("#row-<slug>")
    );
    let table =
        "| A | B | C |\n|---|---|---|\n| x | `v` | text |\n| y | `w` | |\n| `v` | z | t |\n";
    assert_eq!(value_sites(table, "v"), [3]);
    assert!(value_sites(table, "w").is_empty());
    assert!(value_sites(table, "b").is_empty());
}

#[test]
fn module_source_has_no_evaluation_repository_literals() {
    let source = include_str!("../prose.rs");
    for word in [
        "munarium",
        "MUNARIUM",
        "askthefiles",
        "ServiceWire",
        "ClearView",
        "COMPAT",
        "retry_later",
        "docs_coverage",
    ] {
        assert!(!source.contains(word), "{word}");
    }
}
