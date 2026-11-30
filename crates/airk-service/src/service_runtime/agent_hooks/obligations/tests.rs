// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::agent_assist::hook::line_sha256;
use std::sync::atomic::AtomicBool;

const DOC: &str = "docs/policy.md";
const TODAY: Day = (2026, 11, 29);
const CODE: Style = Style { wiki: false, prefix: true, max_bytes: 4096 };

// R-1 carries a link and two backticked paths, one missing, and a live and a lapsed exception.
// SEC-3 has an undated exception that names it and no evidence. The last bullet is no obligation.
const POLICY: &str = "# Dependency policy\n\nStatus: Accepted\n\n## R-1 Licences\n\nThird-party crates MUST be in the allow list, see [the gate](../ci/gate.md) and `ci/deny.toml`.\nGate script: `ci/missing.sh`.\n\nException: libfoo is exempt until 2026-12-31.\nWaiver for libbar, valid until 2026-01-15.\n\n## R-2 Banned sources\n\nGit sources MUST NOT be used (SEC-3). No exceptions are recorded.\n\nExemption for SEC-3 recorded without a date.\n\n- the gate must run on every build\n";

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn worktree(doc: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    put(root.path(), DOC, doc);
    put(root.path(), "ci/gate.md", "gate\n");
    put(root.path(), "ci/deny.toml", "deny\n");
    root
}

fn line(text: &str, needle: &str) -> u32 {
    text.lines().position(|l| l.contains(needle)).unwrap() as u32 + 1
}

fn whole(text: &str) -> Observation {
    Observation {
        path: DOC.into(),
        first_line: Some(1),
        last_line: Some(text.lines().count() as u32),
        line_sha256: text.lines().map(line_sha256).collect(),
    }
}

fn run(root: &Path, style: Style, today: Day, returned: &[Observation]) -> Option<String> {
    prepare(root, style, today, returned, &AtomicBool::new(false)).map(|fact| fact.text().to_owned())
}

fn audit_at(root: &Path, text: &str, today: Day) -> Option<String> {
    run(root, CODE, today, &[whole(text)])
}

fn audit(root: &Path, text: &str) -> Option<String> {
    audit_at(root, text, TODAY)
}

fn tree_audit(text: &str) -> Option<String> {
    let tree = worktree(text);
    audit(tree.path(), text)
}

#[test]
fn binds_each_obligation_to_its_exceptions_expiry_and_evidence_without_prose() {
    let tree = worktree(POLICY);
    let got = audit(tree.path(), POLICY).unwrap();
    let l = |needle| line(POLICY, needle);
    let p = |n: u32| format!("`{DOC}:{n}`");
    assert!(got.contains("obligations: 2") && got.contains("2026-11-29"), "{got}");
    assert!(got.contains(&format!("- R-1 {}; status accepted (marker {})", p(l("MUST be")), p(l("Status:")))), "{got}");
    assert!(got.contains(&format!("exception {}: in force until 2026-12-31", p(l("libfoo")))), "{got}");
    assert!(got.contains(&format!("exception {}: expired (2026-01-15)", p(l("Waiver for")))), "{got}");
    assert!(
        got.contains("evidence: `ci/gate.md` present; `ci/deny.toml` present; `ci/missing.sh` missing"),
        "{got}"
    );
    assert!(got.contains(&format!("- SEC-3 {}", p(l("MUST NOT")))), "{got}");
    assert!(got.contains(&format!("exception {}: no expiry stated", p(l("Exemption for")))), "{got}");
    assert!(got.contains("no evidence path stated"), "{got}");
    assert_eq!(got.matches("cannot close this obligation").count(), 1, "{got}");
    for prose in ["allow list", "Git sources", "libfoo", "libbar", "must run"] {
        assert!(!got.contains(prose), "{prose}: {got}");
    }
    assert_eq!(got.matches("\n  exception ").count(), 3, "{got}");
}

#[test]
fn an_exception_is_expired_only_before_today_and_the_clock_is_injected() {
    let text = "# P\n\nR-9 MUST hold. Exception until 2026-11-29.\n";
    let tree = worktree(text);
    let same = audit_at(tree.path(), text, (2026, 11, 29)).unwrap();
    assert!(same.contains("in force until 2026-11-29") && !same.contains("cannot close"), "{same}");
    let late = audit_at(tree.path(), text, (2026, 11, 30)).unwrap();
    assert!(late.contains("expired (2026-11-29)") && late.contains("cannot close this obligation"), "{late}");
    let early = audit_at(tree.path(), text, (2026, 11, 28)).unwrap();
    assert!(early.contains("in force until 2026-11-29"), "{early}");
}

#[test]
fn the_service_clock_becomes_a_calendar_day() {
    assert_eq!(day_of(0), (1970, 1, 1));
    assert_eq!(day_of(1_709_164_800), (2024, 2, 29));
    assert_eq!(day_of(1_795_996_800), (2026, 11, 30));
    assert_eq!(day_of(1_796_083_199), (2026, 11, 30));
    assert_eq!(day_of(1_798_718_400), (2026, 12, 31));
}

#[test]
fn expiry_dates_have_a_closed_vocabulary() {
    assert_eq!(expiry("waiver until 2026-12-31"), Some((2026, 12, 31)));
    assert_eq!(expiry("exempt until 31 Dec 2026."), Some((2026, 12, 31)));
    assert_eq!(expiry("exempt until Dec 31, 2026"), Some((2026, 12, 31)));
    assert_eq!(expiry("waiver expires on 2027-01-02, granted 2026-11-01"), Some((2027, 1, 2)));
    assert_eq!(expiry("waiver until 2026-02-30"), None);
    assert_eq!(expiry("waiver until further notice"), None);
}

#[test]
fn an_approval_or_grant_date_is_never_the_expiry() {
    assert_eq!(expiry("waiver granted 2026-11-01"), None);
    assert_eq!(expiry("waiver approved on 2026-11-01"), None);
    assert_eq!(expiry("waiver granted 2026-11-01 and reviewed 2026-11-05"), None);
    assert_eq!(expiry("waiver until 2026-12-31, until 2027-03-01"), None);
    let text = "# P\n\nR-4 MUST hold. Waiver approved 2024-01-01.\n";
    let got = tree_audit(text).unwrap();
    assert!(got.contains("no expiry stated") && !got.contains("expired") && !got.contains("in force"), "{got}");
}

#[test]
fn identifiers_are_requirement_tokens_only() {
    assert_eq!(identifiers("R-12 and SEC-3 (REQ-AUTH), REQ-1.2."), ["R-12", "SEC-3", "REQ-AUTH", "REQ-1.2"]);
    assert!(identifiers("SHA-256 and UTF-8 on 2026-11-29 with kebab-case").is_empty());
    assert!(obligation("It MUST NOT, SHALL or is REQUIRED") && !obligation("It must, shall and is required"));
    assert!(!obligation("MUSTARD is a condiment"));
}

#[test]
fn the_lowercase_control_delivers_nothing() {
    let lower = "# P\n\nThe gate must run and is required before a build. Exception until 2027-01-01.\n\n- crates shall be listed `ci/deny.toml`\n";
    assert!(tree_audit(lower).is_none());
}

#[test]
fn quoted_commented_templated_and_inline_code_keywords_are_not_obligations() {
    for text in [
        "# P\n\nUse the word `MUST` for a rule.\n",
        "# P\n\nThe style says \"MUST\" and nothing else.\n",
        "# P\n\n> R-1 MUST hold.\n",
        "# P\n\n<!--\nR-1 MUST hold.\n-->\n",
        "# P\n\n{{ rule }} MUST hold.\n",
        "# P\n\n~~~\nR-1 MUST hold.\n~~~\n",
        "# P MUST\n\nplain text\n",
        "# P\n\nKeywords MUST, SHALL and REQUIRED are defined in RFC 2119.\n",
    ] {
        assert!(tree_audit(text).is_none(), "{text}");
    }
    let mixed = "# P\n\n```\nR-1 MUST hold\n```\n\nR-2 MUST hold. Exception until 2027-01-01.\n";
    let got = tree_audit(mixed).unwrap();
    assert!(got.contains("obligations: 1") && got.contains(&format!("R-2 `{DOC}:{}`", line(mixed, "R-2"))), "{got}");
    assert!(!got.contains("R-1"), "{got}");
}

#[test]
fn an_obligation_outside_the_returned_span_is_not_read() {
    let tree = worktree(POLICY);
    let partial = Observation {
        path: DOC.into(),
        first_line: Some(1),
        last_line: Some(3),
        line_sha256: POLICY.lines().take(3).map(line_sha256).collect(),
    };
    assert!(run(tree.path(), CODE, TODAY, &[partial]).is_none());
}

#[test]
fn negated_or_empty_exception_wording_records_no_exception() {
    for text in [
        "# P\n\nR-7 MUST hold. R-7 does not have a waiver.\n",
        "# P\n\nR-7 MUST hold.\n\nThere is no waiver for R-7.\n",
        "# P\n\nR-7 MUST hold.\n\nExceptions: none.\n",
        "# P\n\nR-7 MUST hold, without exception.\n",
    ] {
        let got = tree_audit(text).unwrap();
        assert!(!got.contains("exception"), "{text}: {got}");
    }
    let real = "# P\n\nR-7 MUST hold.\n\nR-7 is exempt until 2099-01-01.\n";
    assert!(tree_audit(real).unwrap().contains("in force until 2099-01-01"));
}

#[test]
fn an_exception_that_could_belong_to_several_obligations_delivers_nothing() {
    let ambiguous = "# Policy\n\nR-1 MUST hold.\nR-2 MUST hold.\n\nWaiver until 2099-01-01.\n";
    assert!(tree_audit(ambiguous).is_none());
    let named = "# Policy\n\nR-1 MUST hold.\nR-2 MUST hold.\n\nWaiver for R-2 until 2099-01-01.\n";
    let got = tree_audit(named).unwrap();
    assert_eq!(got.matches("\n  exception ").count(), 1, "{got}");
    assert!(got.contains("- R-2") && got.find("exception").unwrap() > got.find("- R-2").unwrap(), "{got}");
    let orphan = "# Policy\n\nR-1 MUST hold.\n\n## Other\n\nWaiver until 2099-01-01.\n";
    assert!(!tree_audit(orphan).unwrap().contains("exception"));
}

#[test]
fn evidence_is_the_obligation_line_or_the_line_after_it_and_stays_in_the_folder() {
    let text = "# P\n\nR-1 MUST pass: `ci/deny.toml:3-9`.\nSee [gate](../ci/gate.md#top) and [web](https://example.com/a.md) and [up](../../x.md).\nLater line cites `ci/missing.toml`.\n\nR-2 MUST be reviewed.\n`ci/gate.md` covers R-3 MUST hold.\n";
    let got = tree_audit(text).unwrap();
    assert!(got.contains("evidence: `ci/deny.toml` present; `ci/gate.md` present"), "{got}");
    assert!(!got.contains("example.com") && !got.contains("x.md") && !got.contains("missing.toml"), "{got}");
    assert!(got.contains("R-2") && got.contains("R-3"), "{got}");
}

#[test]
fn a_path_that_resolves_two_ways_delivers_nothing_and_a_unique_one_is_exact() {
    let text = "# P\n\nR-1 MUST pass: `ci/gate.md`.\n";
    let tree = worktree(text);
    assert!(audit(tree.path(), text).unwrap().contains("`ci/gate.md` present"));
    put(tree.path(), "docs/ci/gate.md", "another gate\n");
    assert!(audit(tree.path(), text).is_none());
    std::fs::remove_file(tree.path().join("ci/gate.md")).unwrap();
    let nested = audit(tree.path(), text).unwrap();
    assert!(nested.contains("`docs/ci/gate.md` present") && !nested.contains("`ci/gate.md`"), "{nested}");
}

#[test]
fn an_unreadable_or_missing_artifact_cannot_close_the_obligation() {
    let text = "# P\n\nR-1 MUST pass: `ci/gate.md`.\n\nR-2 MUST pass: `ci/absent.md`.\n";
    let tree = worktree(text);
    std::fs::remove_file(tree.path().join("ci/gate.md")).unwrap();
    std::fs::create_dir_all(tree.path().join("ci/gate.md")).unwrap();
    let got = audit(tree.path(), text).unwrap();
    assert!(got.contains("`ci/gate.md` unreadable") && got.contains("`ci/absent.md` missing"), "{got}");
    assert_eq!(got.matches("cannot close this obligation").count(), 2, "{got}");
}

#[test]
fn wiki_wording_uses_wiki_links() {
    let tree = worktree(POLICY);
    let wiki = Style { wiki: true, prefix: false, max_bytes: 4096 };
    let got = run(tree.path(), wiki, TODAY, &[whole(POLICY)]).unwrap();
    assert!(got.contains(&format!("[[{DOC}]]:{}", line(POLICY, "MUST be"))), "{got}");
    assert!(!got.contains("(AIRK, read from the working folder)"), "{got}");
}

#[test]
fn disabled_switch_or_non_prose_read_admits_nothing() {
    let returned = [whole(POLICY)];
    let mut settings = AssistSettings::default();
    assert!(!admitted(&settings, &returned));
    settings.fact_requirement_obligations = true;
    assert!(admitted(&settings, &returned));
    let code = Observation { path: "src/lib.rs".into(), ..whole(POLICY) };
    assert!(!admitted(&settings, &[code]));
    let data = Observation { path: "ci/deny.toml".into(), ..whole(POLICY) };
    assert!(!admitted(&settings, &[data]));
}

#[test]
fn unusable_evidence_falls_through_to_the_ordinary_path() {
    let tree = worktree(POLICY);
    let stale = Observation { first_line: Some(3), last_line: Some(6), ..whole("a\nb\nc\nd\n") };
    assert!(run(tree.path(), CODE, TODAY, &[stale]).is_none());
    let cancelled = AtomicBool::new(true);
    assert!(prepare(tree.path(), CODE, TODAY, &[whole(POLICY)], &cancelled).is_none());
    let outside = Observation { path: "../x.md".into(), ..whole(POLICY) };
    assert!(run(tree.path(), CODE, TODAY, &[outside]).is_none());
    let missing = Observation { path: "docs/none.md".into(), ..whole(POLICY) };
    assert!(run(tree.path(), CODE, TODAY, &[missing]).is_none());
    // The file changed after it was read: its lines no longer match the observation.
    put(tree.path(), DOC, "# P\n\nR-1 MUST hold.\n");
    assert!(audit(tree.path(), POLICY).is_none());
}

#[test]
fn over_bound_documents_and_counts_deliver_nothing() {
    let tree = worktree(POLICY);
    let huge = format!("{POLICY}{}", "x".repeat(MAX_DOC_BYTES as usize));
    put(tree.path(), DOC, &huge);
    assert!(audit(tree.path(), &huge).is_none());

    let many: String = (0..=MAX_OBLIGATIONS).map(|n| format!("R-{n} MUST hold.\n\n")).collect();
    assert!(tree_audit(&many).is_none());

    let links: String = (0..=MAX_EVIDENCE).map(|n| format!("`ci/e{n}.md` ")).collect();
    assert!(tree_audit(&format!("R-1 MUST hold {links}\n")).is_none());

    let waivers: String = (0..=MAX_EXCEPTIONS).map(|n| format!("Waiver {n} until 2027-01-01.\n\n")).collect();
    assert!(tree_audit(&format!("R-1 MUST hold.\n\n{waivers}")).is_none());
}

#[test]
fn credential_looking_text_never_appears() {
    let canary = "sk-live-CANARY0123456789";
    let prose = format!("# P\n\nR-1 MUST hold for {canary}. Exception until 2027-01-01 for {canary}.\n");
    let got = tree_audit(&prose).unwrap();
    assert!(!got.contains("CANARY") && !got.contains("sk-"), "{got}");
    let path = format!("# P\n\nR-1 MUST hold, see `keys/{canary}.txt`.\n");
    assert!(tree_audit(&path).is_none());
    let token = "ghp_0123456789abcdefghijklmnopqrstuvwxyz";
    let nested = format!("# P\n\nR-1 MUST hold, see `ci/{token}/gate.md`.\n");
    assert!(tree_audit(&nested).is_none());
}

#[test]
fn module_source_has_no_evaluation_repository_literals_and_no_legacy_admission() {
    let source = include_str!("../obligations.rs");
    for word in ["munarium", "MUNARIUM", "askthefiles", "ServiceWire", "artifact-damage", "RUSTSEC", "humantime", "chrono"] {
        assert!(!source.contains(word), "{word}");
    }
    assert!(!source.contains(concat!("admit_", "legacy_after_read")));
}
