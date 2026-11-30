// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::agent_assist::hook::line_sha256;

const COMMIT: &str = "1234567890abcdef1234567890abcdef12345678";
const DOC: &str = "docs/policy.md";
const TODAY: Day = (2026, 11, 29);

// R-1 carries a link and two backticked paths, one missing, and a live and a lapsed exception.
// SEC-3 has an undated exception that names it and no evidence. The last bullet is no obligation.
const POLICY: &str = "# Dependency policy\n\nStatus: Accepted\n\n## R-1 Licences\n\nThird-party crates MUST be in the allow list, see [the gate](../ci/gate.md) and `ci/deny.toml`.\nGate script: `ci/missing.sh`.\n\nException: humantime is exempt until 2026-12-31.\nWaiver for chrono, valid until 2026-01-15.\n\n## R-2 Banned sources\n\nGit sources MUST NOT be used (SEC-3). No exceptions are recorded.\n\nExemption for SEC-3 recorded without a date.\n\n- the gate must run on every build\n";

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn worktree(doc: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    put(root.path(), ".git/HEAD", &format!("{COMMIT}\n"));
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

fn audit_at(root: &Path, text: &str, today: Day) -> Option<String> {
    prepare(root, false, true, today, &[whole(text)], &AtomicBool::new(false)).map(|p| p.text)
}

fn audit(root: &Path, text: &str) -> Option<String> {
    audit_at(root, text, TODAY)
}

#[test]
fn binds_each_obligation_to_its_exceptions_expiry_and_evidence_without_prose() {
    let tree = worktree(POLICY);
    let got = audit(tree.path(), POLICY).unwrap();
    let l = |needle| line(POLICY, needle);
    let p = |n: u32| format!("`{DOC}:{n}`");
    assert!(got.contains("obligations: 2") && got.contains("2026-11-29"), "{got}");
    assert!(
        got.contains(&format!("- R-1 {}; status accepted (marker {})", p(l("MUST be")), p(l("Status:")))),
        "{got}"
    );
    assert!(got.contains(&format!("exception {}: in force until 2026-12-31", p(l("humantime")))), "{got}");
    assert!(got.contains(&format!("exception {}: expired (2026-01-15)", p(l("Waiver for")))), "{got}");
    assert!(
        got.contains("evidence: `ci/gate.md` present; `ci/deny.toml` present; `ci/missing.sh` missing"),
        "{got}"
    );
    assert!(got.contains(&format!("- SEC-3 {}", p(l("MUST NOT")))), "{got}");
    assert!(got.contains(&format!("exception {}: no expiry stated", p(l("Exemption for")))), "{got}");
    assert!(got.contains("no evidence path stated"), "{got}");
    // Only R-1 has an expired exception or missing evidence.
    assert_eq!(got.matches("cannot close this obligation").count(), 1, "{got}");
    for prose in ["allow list", "Git sources", "humantime", "chrono", "must run"] {
        assert!(!got.contains(prose), "{prose}: {got}");
    }
    // The negated statement records no exception, and an exception of another section stays there.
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
    assert_eq!(expiry("waiver granted 2026-11-01"), Some((2026, 11, 1)));
    assert_eq!(expiry("waiver granted 2026-11-01 and reviewed 2026-11-05"), None);
    assert_eq!(expiry("waiver until 2026-02-30"), None);
    assert_eq!(expiry("waiver until further notice"), None);
}

#[test]
fn identifiers_are_requirement_tokens_only() {
    assert_eq!(identifiers("R-12 and SEC-3 (REQ-AUTH), REQ-1.2."), ["R-12", "SEC-3", "REQ-AUTH", "REQ-1.2"]);
    assert!(identifiers("SHA-256 and UTF-8 on 2026-11-29 with kebab-case").is_empty());
    assert!(obligation("It MUST NOT, SHALL or is REQUIRED") && !obligation("It must, shall and is required"));
    assert!(!obligation("MUSTARD is a condiment"));
}

#[test]
fn the_public_control_delivers_nothing() {
    let lower = "# P\n\nThe gate must run and is required before a build. Exception until 2027-01-01.\n\n- crates shall be listed `ci/deny.toml`\n";
    let tree = worktree(lower);
    assert!(audit(tree.path(), lower).is_none());
}

#[test]
fn an_obligation_in_a_code_fence_heading_or_outside_the_span_is_not_read() {
    let text = "# P MUST\n\n```\nR-1 MUST hold\n```\n\nR-2 MUST hold. Exception until 2027-01-01.\n";
    let tree = worktree(text);
    let got = audit(tree.path(), text).unwrap();
    assert!(got.contains("obligations: 1") && got.contains(&format!("R-2 `{DOC}:{}`", line(text, "R-2"))), "{got}");
    assert!(!got.contains("R-1"), "{got}");
    let partial = Observation {
        path: DOC.into(),
        first_line: Some(1),
        last_line: Some(3),
        line_sha256: text.lines().take(3).map(line_sha256).collect(),
    };
    assert!(prepare(tree.path(), false, true, TODAY, &[partial], &AtomicBool::new(false)).is_none());
}

#[test]
fn evidence_is_the_obligation_line_or_the_line_after_it_and_stays_in_the_folder() {
    let text = "# P\n\nR-1 MUST pass: `ci/deny.toml:3-9`.\nSee [gate](../ci/gate.md#top) and [web](https://example.com/a.md) and [up](../../x.md).\nLater line cites `ci/missing.toml`.\n\nR-2 MUST be reviewed.\n`ci/gate.md` covers R-3 MUST hold.\n";
    let tree = worktree(text);
    let got = audit(tree.path(), text).unwrap();
    assert!(got.contains("evidence: `ci/deny.toml` present; `ci/gate.md` present"), "{got}");
    assert!(!got.contains("example.com") && !got.contains("x.md") && !got.contains("missing.toml"), "{got}");
    assert!(got.contains("R-2") && got.contains("R-3"), "{got}");
}

#[test]
fn wiki_wording_uses_wiki_links() {
    let tree = worktree(POLICY);
    let got = prepare(tree.path(), true, false, TODAY, &[whole(POLICY)], &AtomicBool::new(false)).unwrap().text;
    assert!(got.contains(&format!("[[{DOC}]]:{}", line(POLICY, "MUST be"))), "{got}");
    assert!(got.contains(&format!("(commit {})", &COMMIT[..7])), "{got}");
}

#[test]
fn disabled_switch_or_missing_request_admits_nothing() {
    let returned = [whole(POLICY)];
    let mut settings = AssistSettings::default();
    assert!(!admitted(&settings, true, &returned));
    settings.fact_requirement_obligations = true;
    assert!(admitted(&settings, true, &returned));
    assert!(!admitted(&settings, false, &returned));
    let code = Observation { path: "src/lib.rs".into(), ..whole(POLICY) };
    assert!(!admitted(&settings, true, &[code]));
}

#[test]
fn unusable_evidence_falls_through_to_the_ordinary_path() {
    let tree = worktree(POLICY);
    let stale = Observation { first_line: Some(3), last_line: Some(6), ..whole("a\nb\nc\nd\n") };
    assert!(prepare(tree.path(), false, true, TODAY, &[stale], &AtomicBool::new(false)).is_none());
    let cancelled = AtomicBool::new(true);
    assert!(prepare(tree.path(), false, true, TODAY, &[whole(POLICY)], &cancelled).is_none());
    let outside = Observation { path: "../x.md".into(), ..whole(POLICY) };
    assert!(prepare(tree.path(), false, true, TODAY, &[outside], &AtomicBool::new(false)).is_none());
    let missing = Observation { path: "docs/none.md".into(), ..whole(POLICY) };
    assert!(prepare(tree.path(), false, true, TODAY, &[missing], &AtomicBool::new(false)).is_none());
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
    let tree = worktree(&many);
    assert!(audit(tree.path(), &many).is_none());

    let links: String = (0..=MAX_EVIDENCE).map(|n| format!("`ci/e{n}.md` ")).collect();
    let evidence = format!("R-1 MUST hold {links}\n");
    let tree = worktree(&evidence);
    assert!(audit(tree.path(), &evidence).is_none());

    let waivers: String = (0..=MAX_EXCEPTIONS).map(|n| format!("Waiver {n} until 2027-01-01.\n\n")).collect();
    let crowded = format!("R-1 MUST hold.\n\n{waivers}");
    let tree = worktree(&crowded);
    assert!(audit(tree.path(), &crowded).is_none());
}

#[test]
fn credential_looking_text_never_appears() {
    let canary = "sk-live-CANARY0123456789";
    let prose = format!("# P\n\nR-1 MUST hold for {canary}. Exception until 2027-01-01 for {canary}.\n");
    let tree = worktree(&prose);
    let got = audit(tree.path(), &prose).unwrap();
    assert!(!got.contains("CANARY") && !got.contains("sk-"), "{got}");
    let path = format!("# P\n\nR-1 MUST hold, see `keys/{canary}.txt`.\n");
    let tree = worktree(&path);
    assert!(audit(tree.path(), &path).is_none());
    let id = "# P\n\nSEC-TOKEN-1 MUST hold.\n";
    let tree = worktree(id);
    assert!(audit(tree.path(), id).is_none());
}

#[test]
fn module_source_has_no_evaluation_repository_literals() {
    let source = include_str!("../obligations.rs");
    for word in ["munarium", "MUNARIUM", "askthefiles", "ServiceWire", "artifact-damage", "RUSTSEC"] {
        assert!(!source.contains(word), "{word}");
    }
}
