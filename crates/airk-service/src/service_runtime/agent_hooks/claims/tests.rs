// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::agent_assist::hook::line_sha256;

const COMMIT: &str = "1234567890abcdef1234567890abcdef12345678";
const DOC: &str = "server/README.md";
const CONFIG: &str = "server/src/app/src/config.rs";
const PROFILE: &str = "server/src/extract/src/lib.rs";
const MANIFEST: &str = "server/Cargo.toml";

const README: &str = "# Server\n\nThe source version is **1.4.0 (unreleased)**. It requires Rust 1.70.\n\n## Configuration\n\nAll `ACME_`-prefixed. The contract is stable; unset-but-required vars fail closed at startup:\n\n| Var | Default | Purpose |\n|---|---|---|\n| `ACME_ADDR` | `0.0.0.0:8080` | listener |\n| `ACME_STORE` | `postgres` | `postgres` \\| `memory` |\n| `ACME_PDF_MEMORY_MIB` / `_CPU_SECS` / `_TIMEOUT_SECS` | 512 / 10 / 30 | `isolated` only, **provisional**: Linux enforces; Windows does not |\n";
const CONFIG_SOURCE: &str = "fn env_or(key: &str, default: &str) -> String {\n    std::env::var(key).unwrap_or_else(|_| default.to_string())\n}\n\nfn number(key: &str, default: u64) -> Result<u64, String> {\n    std::env::var(key).ok().map_or(Ok(default), |v| v.parse().map_err(|_| key.to_string()))\n}\n\nfn mebibytes(key: &str, default: u64) -> Result<u64, String> {\n    Ok(number(key, default / (1024 * 1024))? * 1024 * 1024)\n}\n\npub fn from_env() -> Result<(), String> {\n    let store = match env_or(\"ACME_STORE\", \"memory\").as_str() {\n        \"postgres\" | \"memory\" => 1,\n        _ => return Err(\"bad\".into()),\n    };\n    let url = std::env::var(\"ACME_DATABASE_URL\").ok();\n    if store == 1 && url.is_none() {\n        return Err(\"ACME_STORE=postgres requires ACME_DATABASE_URL\".into());\n    }\n    let addr = env_or(\"ACME_ADDR\", \"0.0.0.0:8080\");\n    Ok(())\n}\n\nfn limits() {\n    const MIB: u64 = 1024 * 1024;\n    let d = acme_extract::Limits::DEFAULT_PROFILE;\n    let a = mebibytes(\"ACME_PDF_MEMORY_MIB\", d.memory_bytes)?;\n    let b = number(\"ACME_PDF_CPU_SECS\", d.cpu_seconds)?;\n    let c = number(\n        \"ACME_PDF_TIMEOUT_SECS\",\n        d.wall_clock.as_secs(),\n    )?;\n}\n\n#[cfg(test)]\nmod tests {\n    fn t() {\n        std::env::set_var(\"ACME_STORE\", \"postgres\");\n    }\n}\n";
const PROFILE_SOURCE: &str = "const MIB: u64 = 1024 * 1024;\n\nimpl Limits {\n    /// Default profile frozen after measurements.\n    pub const DEFAULT_PROFILE: Self = Self {\n        memory_bytes: 512 * MIB,\n        cpu_seconds: 30,\n        wall_clock: Duration::from_secs(60),\n    };\n}\n";
const CARGO: &str =
    "[workspace]\n[workspace.package]\nversion = \"1.5.0\"\nrust-version = \"1.85\"\n";

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn worktree() -> tempfile::TempDir {
    let root = airk_host::test_support::tempdir().unwrap();
    put(root.path(), ".git/HEAD", &format!("{COMMIT}\n"));
    put(root.path(), MANIFEST, CARGO);
    put(root.path(), DOC, README);
    put(root.path(), CONFIG, CONFIG_SOURCE);
    put(root.path(), PROFILE, PROFILE_SOURCE);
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

fn run(root: &Path, returned: &[Observation], stop: &AtomicBool) -> Option<String> {
    let shown = Shown {
        style: CitationStyle::Code,
        prefix: true,
        limit: 8192,
    };
    let budget = ScanBudget::new(StopToken::new(stop, None), limits());
    prepare(root, &shown, returned, &budget).map(VerifiedFact::into_text)
}

fn check(root: &Path, returned: &[Observation]) -> Option<String> {
    run(root, returned, &AtomicBool::new(false))
}

fn whole(text: &str) -> Observation {
    observed(DOC, text, 1, text.lines().count() as u32)
}

#[test]
fn claims_a_false_default_with_its_source_and_qualifiers() {
    let tree = worktree();
    let got = check(tree.path(), &[whole(README)]).unwrap();
    let store = line(CONFIG_SOURCE, "env_or(\"ACME_STORE\"");
    let requires = line(CONFIG_SOURCE, "ACME_STORE=postgres requires");
    assert!(got.contains("AIRK, read from the working folder"), "{got}");
    assert!(!got.contains("1234567"), "{got}");
    assert!(
        got.contains(&format!(
            "`{DOC}`:{} ACME_STORE: documented `postgres`, source `memory` at `{CONFIG}:{store}`",
            line(README, "`ACME_STORE`")
        )),
        "{got}"
    );
    assert!(got.contains("allowed values postgres|memory"), "{got}");
    assert!(
        got.contains(&format!(
            "ACME_STORE=postgres requires ACME_DATABASE_URL (`{CONFIG}:{}-{requires}`)",
            requires - 1
        )),
        "{got}"
    );
    assert!(
        got.contains(&format!(
            "section states a stable contract with fail-closed behavior (`{DOC}:{}`)",
            line(README, "fail closed")
        )),
        "{got}"
    );
    assert!(!got.contains("ACME_ADDR"), "{got}");
    assert!(!got.contains("ACME_PDF_MEMORY_MIB"), "{got}");
}

#[test]
fn claims_constant_profile_defaults_and_keeps_the_scope() {
    let tree = worktree();
    let got = check(tree.path(), &[whole(README)]).unwrap();
    let cpu = line(CONFIG_SOURCE, "\"ACME_PDF_CPU_SECS\"");
    let timeout = line(CONFIG_SOURCE, "\"ACME_PDF_TIMEOUT_SECS\"");
    let cpu_field = line(PROFILE_SOURCE, "cpu_seconds");
    let wall_field = line(PROFILE_SOURCE, "wall_clock");
    assert!(
        got.contains(&format!(
            "ACME_PDF_CPU_SECS: documented `10`, source `30` at `{CONFIG}:{cpu}`, constant at `{PROFILE}:{cpu_field}`"
        )),
        "{got}"
    );
    assert!(
        got.contains(&format!(
            "ACME_PDF_TIMEOUT_SECS: documented `30`, source `60` at `{CONFIG}:{timeout}`, constant at `{PROFILE}:{wall_field}`"
        )),
        "{got}"
    );
    for kept in [
        "applies to isolated only".to_owned(),
        "documented as provisional".to_owned(),
        "platform note for Linux, Windows".to_owned(),
        format!(
            "source comment calls the profile frozen (`{PROFILE}:{}`)",
            line(PROFILE_SOURCE, "frozen")
        ),
    ] {
        assert!(got.contains(&kept), "{kept}: {got}");
    }
}

#[test]
fn claims_a_stale_version_and_toolchain_requirement_from_the_manifest() {
    let tree = worktree();
    let got = check(tree.path(), &[observed(DOC, README, 3, 3)]).unwrap();
    assert!(
        got.contains(&format!(
            "source version: documented `1.4.0`, source `1.5.0` at `{MANIFEST}:3`"
        )),
        "{got}"
    );
    assert!(got.contains("documented as unreleased"), "{got}");
    assert!(
        got.contains(&format!(
            "required Rust: documented `1.70`, source `1.85` at `{MANIFEST}:4`"
        )),
        "{got}"
    );
}

#[test]
fn correct_statements_are_silent() {
    let tree = worktree();
    let readme = README
        .replace("`postgres` | `postgres`", "`memory` | `postgres`")
        .replace("512 / 10 / 30", "512 / 30 / 60")
        .replace("1.4.0 (unreleased)", "1.5.0 (unreleased)")
        .replace("Rust 1.70", "Rust 1.85");
    put(tree.path(), DOC, &readme);
    assert!(check(tree.path(), &[whole(&readme)]).is_none());
}

#[test]
fn a_true_historical_statement_for_a_named_release_is_silent() {
    let tree = worktree();
    let changelog = "# Changelog\n\n## 1.5.0 — unreleased\n\nNothing yet.\n\n## 1.0.0 — 2024-01-01\n\n| `ACME_STORE` | `postgres` | `postgres` \\| `memory` |\n";
    put(tree.path(), "server/CHANGELOG.md", changelog);
    assert!(
        check(
            tree.path(),
            &[observed("server/CHANGELOG.md", changelog, 1, 9)]
        )
        .is_none()
    );
    let scoped = "| `ACME_STORE` | `postgres` | since 0.9 `postgres` |\n";
    put(tree.path(), DOC, scoped);
    assert!(check(tree.path(), &[observed(DOC, scoped, 1, 1)]).is_none());
}

#[test]
fn ambiguous_names_deliver_nothing() {
    let tree = worktree();
    let twice = format!(
        "{CONFIG_SOURCE}\nfn again() {{ let s = env_or(\"ACME_STORE\", \"postgres\"); }}\n"
    );
    put(tree.path(), CONFIG, &twice);
    assert!(check(tree.path(), &[observed(DOC, README, 11, 12)]).is_none());
}

#[test]
fn disabled_switch_or_missing_request_admits_nothing() {
    let returned = [observed(DOC, README, 11, 12)];
    let mut settings = AssistSettings::default();
    assert!(!admitted(&settings, &returned));
    settings.fact_claim_sources = true;
    assert!(admitted(&settings, &returned));
    let code = [observed(CONFIG, CONFIG_SOURCE, 1, 2)];
    assert!(!admitted(&settings, &code));
}

#[test]
fn unusable_evidence_falls_through_to_the_ordinary_path() {
    let tree = worktree();
    let stale = observed(DOC, "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\n", 11, 12);
    assert!(check(tree.path(), &[stale]).is_none());
    assert!(check(tree.path(), &[observed("server/MISSING.md", README, 1, 2)]).is_none());
    let cancelled = AtomicBool::new(true);
    assert!(run(tree.path(), &[whole(README)], &cancelled).is_none());
    put(tree.path(), CONFIG, "\u{0}\u{1}not rust");
    assert!(check(tree.path(), &[observed(DOC, README, 11, 12)]).is_none());
}

#[test]
fn over_bound_trees_and_documents_deliver_nothing() {
    let tree = worktree();
    for n in 0..=MAX_FILES {
        put(
            tree.path(),
            &format!("server/src/bulk/f{n}.rs"),
            "fn x() {}\n",
        );
    }
    assert!(check(tree.path(), &[observed(DOC, README, 11, 12)]).is_none());

    let tree = worktree();
    let huge = format!("{README}{}", "x".repeat(MAX_DOC_BYTES as usize));
    put(tree.path(), DOC, &huge);
    assert!(check(tree.path(), &[observed(DOC, &huge, 11, 12)]).is_none());

    let tree = worktree();
    let rows: String = (0..40)
        .map(|n| format!("| `ACME_X{n}_LIMIT` | `1` | n |\n"))
        .collect();
    let source: String = std::iter::once(
        "fn env_or(k: &str, d: &str) -> String {\n    std::env::var(k).unwrap_or_else(|_| d.to_string())\n}\n".to_owned(),
    )
    .chain((0..40).map(|n| format!("let v{n} = env_or(\"ACME_X{n}_LIMIT\", \"2\");\n")))
    .collect();
    put(tree.path(), DOC, &rows);
    put(tree.path(), CONFIG, &source);
    let got = check(tree.path(), &[observed(DOC, &rows, 1, 40)]).unwrap();
    assert!(
        got.matches("documented `1`").count() <= MAX_MISMATCHES,
        "{got}"
    );
}

#[test]
fn credential_looking_names_and_values_never_appear() {
    let canary = "sk-live-CANARY0123456789";
    let tree = worktree();
    let source = format!(
        "let a = env_or(\"ACME_STORE\", \"{canary}\");\nlet b = env_or(\"ACME_API_KEY\", \"{canary}\");\n"
    );
    let readme = "| `ACME_STORE` | `postgres` | `postgres` |\n| `ACME_API_KEY` | `none` | n |\n";
    put(tree.path(), CONFIG, &source);
    put(tree.path(), DOC, readme);
    if let Some(got) = check(tree.path(), &[observed(DOC, readme, 1, 2)]) {
        assert!(!got.contains("CANARY") && !got.contains("API_KEY"), "{got}");
    }

    let tree = worktree();
    let readme =
        format!("| `ACME_STORE` | `postgres` | `postgres` \\| `{canary}` \\| `memory` |\n");
    put(tree.path(), DOC, &readme);
    if let Some(got) = check(tree.path(), &[observed(DOC, &readme, 1, 1)]) {
        assert!(!got.contains("CANARY") && !got.contains("sk-"), "{got}");
    }
}

#[test]
fn module_source_has_no_evaluation_repository_literals() {
    let source = include_str!("../claims.rs");
    for word in ["munarium", "MUNARIUM", "askthefiles", "ServiceWire"] {
        assert!(!source.contains(word), "{word}");
    }
}

#[test]
fn test_code_is_blanked_without_moving_lines() {
    let text = "a\n#[cfg(test)]\nmod t {\n    fn x() {}\n}\nb\n";
    let blanked = blank_tests(text);
    assert_eq!(blanked.lines().count(), text.lines().count());
    assert!(!blanked.contains("fn x"));
}

const HELPERS: &str = "fn number(key: &str, default: u64) -> u64 {\n    std::env::var(key).ok().and_then(|v| v.parse().ok()).unwrap_or(default)\n}\nfn mebibytes(key: &str, default: u64) -> u64 {\n    number(key, default / 1048576);\n    std::env::var_os(key);\n    0\n}\nfn label(key: &str, default: u64) -> u64 {\n    default\n}\nfn var(key: &str) -> Option<String> {\n    None\n}\n";
const LIMITS: &str = "let d = acme_extract::Limits::DEFAULT_PROFILE;\n";

fn row_doc(name: &str, claimed: &str, prose: &str) -> String {
    format!("| `{name}` | {claimed} | {prose} |\n")
}

fn verdict(source: &str, doc: &str) -> Option<String> {
    let tree = worktree();
    put(
        tree.path(),
        CONFIG,
        &format!("{HELPERS}\nfn f() {{\n{LIMITS}{source}\n}}\n"),
    );
    put(tree.path(), DOC, doc);
    check(tree.path(), &[whole(doc)])
}

fn claims(source: &str, name: &str, claimed: &str) -> Option<String> {
    verdict(source, &row_doc(name, claimed, "n"))
}

#[test]
fn contradiction_needs_the_exact_environment_read_shape() {
    let ok = claims(
        "let a = number(\"ACME_WAIT_SECS\", 30);",
        "ACME_WAIT_SECS",
        "10",
    )
    .unwrap();
    assert!(ok.contains("documented `10`, source `30`"), "{ok}");
    // The callee does not read the environment.
    assert!(
        claims(
            "let a = label(\"ACME_WAIT_SECS\", 30);",
            "ACME_WAIT_SECS",
            "10"
        )
        .is_none()
    );
    // The same names inside comments never count, alone or beside the real site.
    assert!(
        claims(
            "// number(\"ACME_WAIT_SECS\", 30)\n/* number(\"ACME_WAIT_SECS\", 30) */",
            "ACME_WAIT_SECS",
            "10"
        )
        .is_none()
    );
    let beside = claims(
        "// number(\"ACME_WAIT_SECS\", 99)\nlet a = number(\"ACME_WAIT_SECS\", 30);",
        "ACME_WAIT_SECS",
        "10",
    )
    .unwrap();
    assert!(
        beside.contains("source `30`") && !beside.contains("99"),
        "{beside}"
    );
    // A comma form on `env::var`, and an unwrap on a local `var`, are not environment defaults.
    assert!(
        claims(
            "let a = std::env::var(\"ACME_STORE\", \"memory\");",
            "ACME_STORE",
            "postgres"
        )
        .is_none()
    );
    assert!(
        claims(
            "let a = var(\"ACME_STORE\").unwrap_or(\"memory\");",
            "ACME_STORE",
            "postgres"
        )
        .is_none()
    );
    let real = claims(
        "let a = std::env::var(\"ACME_STORE\").as_deref().unwrap_or(\"memory\");",
        "ACME_STORE",
        "postgres",
    )
    .unwrap();
    assert!(real.contains("source `memory`"), "{real}");
}

#[test]
fn contradiction_needs_the_unit_and_value_form_to_match() {
    let seconds = claims(
        "let a = number(\"ACME_X_SECS\", d.cpu_seconds);",
        "ACME_X_SECS",
        "10",
    )
    .unwrap();
    assert!(seconds.contains("source `30`"), "{seconds}");
    assert!(
        claims(
            "let a = number(\"ACME_X_MS\", d.cpu_seconds);",
            "ACME_X_MS",
            "10"
        )
        .is_none()
    );
    assert!(
        claims(
            "let a = number(\"ACME_X_SECS\", d.memory_bytes);",
            "ACME_X_SECS",
            "10"
        )
        .is_none()
    );
    assert!(
        claims(
            "let a = number(\"ACME_X_MIB\", d.memory_bytes);",
            "ACME_X_MIB",
            "10"
        )
        .is_none()
    );
    assert!(
        claims(
            "let a = mebibytes(\"ACME_X_SECS\", d.memory_bytes);",
            "ACME_X_SECS",
            "10"
        )
        .is_none()
    );
    assert!(
        claims(
            "let a = number(\"ACME_X_SECS\", d.wall_clock);",
            "ACME_X_SECS",
            "10"
        )
        .is_none()
    );
    let mib = claims(
        "let a = mebibytes(\"ACME_X_MIB\", d.memory_bytes);",
        "ACME_X_MIB",
        "256",
    )
    .unwrap();
    assert!(mib.contains("source `512`"), "{mib}");
    for claimed in ["010", "+10", "1_0", "10 s", "10.0"] {
        assert!(
            claims(
                "let a = number(\"ACME_WAIT_SECS\", 30);",
                "ACME_WAIT_SECS",
                claimed
            )
            .is_none(),
            "{claimed}"
        );
    }
}

#[test]
fn profile_resolution_must_be_unique() {
    let source = "let a = number(\"ACME_X_SECS\", d.cpu_seconds);";
    assert!(claims(source, "ACME_X_SECS", "10").is_some());
    let twice = format!("{LIMITS}{source}");
    assert!(claims(&twice, "ACME_X_SECS", "10").is_none());

    let tree = worktree();
    put(
        tree.path(),
        CONFIG,
        &format!("{HELPERS}\nfn f() {{\n{LIMITS}{source}\n}}\n"),
    );
    put(
        tree.path(),
        "server/src/other/src/lib.rs",
        &PROFILE_SOURCE.replace("cpu_seconds: 30", "cpu_seconds: 31"),
    );
    let doc = row_doc("ACME_X_SECS", "10", "n");
    put(tree.path(), DOC, &doc);
    assert!(check(tree.path(), &[whole(&doc)]).is_none());
}

#[test]
fn historical_hidden_and_negated_prose_is_not_a_current_claim() {
    let source = "let a = std::env::var(\"ACME_STORE\").unwrap_or(\"memory\");";
    let row = row_doc("ACME_STORE", "`postgres`", "n");
    let current = format!("## Unreleased\n\n### Settings\n\n{row}");
    assert!(verdict(source, &current).is_some());
    let nested = format!("## 1.0.0\n\n### Settings\n\n{row}");
    assert!(verdict(source, &nested).is_none());
    assert!(verdict(source, &format!("```\n{row}```\n")).is_none());
    assert!(verdict(source, &format!("<!--\n{row}-->\n")).is_none());

    let with = |prose: &str| verdict(source, &row_doc("ACME_STORE", "`postgres`", prose)).unwrap();
    assert!(with("provisional").contains("documented as provisional"));
    for negated in [
        "not provisional",
        "no longer provisional",
        "non-provisional",
    ] {
        assert!(!with(negated).contains("provisional"), "{negated}");
    }
    assert!(!with("was off by default").contains("off by default"));
}

#[test]
fn manifest_binds_to_the_nearest_declaration_without_guessing() {
    let tree = worktree();
    let doc = "# App\n\nThe source version is 1.4.0.\n";
    put(tree.path(), "server/app/README.md", doc);
    put(
        tree.path(),
        "server/app/Cargo.toml",
        "[package]\nname = \"app\"\n",
    );
    let at = [observed("server/app/README.md", doc, 3, 3)];
    assert!(check(tree.path(), &at).is_none());
    put(
        tree.path(),
        "server/app/Cargo.toml",
        "[package]\nname = \"app\"\nversion.workspace = true\n",
    );
    let got = check(tree.path(), &at).unwrap();
    assert!(
        got.contains(&format!("source `1.5.0` at `{MANIFEST}:3`")),
        "{got}"
    );
    put(
        tree.path(),
        "server/app/Cargo.toml",
        "[package]\nname = \"app\"\nversion = \"1.4.0\"\n",
    );
    assert!(check(tree.path(), &at).is_none());
}

#[test]
fn an_unreadable_eligible_source_leaves_the_claim_unresolved() {
    let source = "let a = number(\"ACME_WAIT_SECS\", 30);";
    let doc = row_doc("ACME_WAIT_SECS", "10", "n");
    assert!(verdict(source, &doc).is_some());
    let tree = worktree();
    put(
        tree.path(),
        CONFIG,
        &format!("{HELPERS}\nfn f() {{\n{source}\n}}\n"),
    );
    put(tree.path(), DOC, &doc);
    put(
        tree.path(),
        "server/src/big.rs",
        &"//\n".repeat(MAX_FILE_BYTES as usize),
    );
    assert!(check(tree.path(), &[whole(&doc)]).is_none());
}

#[test]
fn credential_shaped_paths_names_and_values_never_render() {
    let source = "let a = std::env::var(\"ACME_STORE\").unwrap_or(\"sk_live_CANARY123\");\nlet b = std::env::var(\"ACME_MODE\").unwrap_or(\"fast\");";
    let doc = format!(
        "{}{}",
        row_doc("ACME_STORE", "`postgres`", "n"),
        row_doc("ACME_MODE", "`slow`", "n")
    );
    let got = verdict(source, &doc).unwrap();
    assert!(got.contains("ACME_MODE"), "{got}");
    assert!(
        !got.contains("CANARY") && !got.contains("ACME_STORE"),
        "{got}"
    );

    let tree = worktree();
    let named = "server/ghp_CANARY0123456789/README.md";
    let clean = "server/docs/README.md";
    for (path, expect) in [(clean, true), (named, false)] {
        let readme = row_doc("ACME_STORE", "`postgres`", "n");
        put(tree.path(), path, &readme);
        let got = check(tree.path(), &[observed(path, &readme, 1, 1)]);
        assert_eq!(got.is_some(), expect, "{path}");
        assert!(got.is_none_or(|g| !g.contains("CANARY")));
    }
}

#[test]
fn a_value_outside_the_guarded_token_shape_delivers_nothing() {
    let tree = worktree();
    let readme = row_doc("ACME_ADDR", "`0.0.0.0:80`", "n");
    put(tree.path(), DOC, &readme);
    assert!(check(tree.path(), &[whole(&readme)]).is_none());
}

#[test]
fn a_cancelled_row_check_proves_nothing() {
    let sources = vec![
        (
            CONFIG.to_owned(),
            "fn f() { number(\"ACME_WAIT_SECS\", 30); }".to_owned(),
        ),
        ("x.rs".to_owned(), HELPERS.to_owned()),
    ];
    let row = row("| `ACME_WAIT_SECS` | 10 | n |", 1).unwrap();
    let (idle, stopped) = (AtomicBool::new(false), AtomicBool::new(true));
    assert_eq!(
        check_row(
            &row,
            &sources,
            &ScanBudget::new(
                StopToken::new(&idle, None),
                ScanLimits {
                    matches: MAX_LOOKUP_WORK,
                    bytes: 1
                }
            )
        )
        .len(),
        1
    );
    assert!(
        check_row(
            &row,
            &sources,
            &ScanBudget::new(
                StopToken::new(&stopped, None),
                ScanLimits {
                    matches: MAX_LOOKUP_WORK,
                    bytes: 1
                }
            )
        )
        .is_empty()
    );
}

#[test]
fn comments_are_masked_without_moving_offsets() {
    let text = "a // x\n/* b\n c */ d\n/// doc\nlet s = \"// not\"; // end\n";
    let masked = mask_comments(text);
    assert_eq!(masked.len(), text.len());
    assert_eq!(masked.lines().count(), text.lines().count());
    assert!(!masked.contains('x') && !masked.contains("b\n") && !masked.contains("end"));
    assert!(masked.contains("/// doc") && masked.contains("\"// not\"") && masked.contains('d'));
}

fn limits() -> ScanLimits {
    ScanLimits {
        matches: MAX_ENTRIES * 2 + MAX_FILES + 64 + MAX_LOOKUP_WORK,
        bytes: MAX_TOTAL_BYTES as usize,
    }
}

#[test]
fn a_helper_must_read_the_same_key_and_use_its_fallback() {
    let finding = |config: &str| {
        let tree = worktree();
        put(tree.path(), CONFIG, config);
        check(tree.path(), &[whole(README)])
            .is_some_and(|got| got.contains("ACME_STORE: documented"))
    };
    assert!(finding(CONFIG_SOURCE));
    // A helper that reads another variable and returns a fixed value does not bind the key.
    let other = CONFIG_SOURCE.replace(
        "std::env::var(key).unwrap_or_else(|_| default.to_string())",
        "let _ = std::env::var(\"ENABLE_LOGS\"); \"memory\".to_string()",
    );
    assert!(!finding(&other));
    // A helper that ignores its fallback does not bind it either.
    let ignored = CONFIG_SOURCE.replace(
        "std::env::var(key).unwrap_or_else(|_| default.to_string())",
        "std::env::var(key).unwrap_or_else(|_| String::new())",
    );
    assert!(!finding(&ignored));
}

#[test]
fn a_name_inside_a_raw_string_is_not_a_live_read() {
    let idle = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&idle, None), limits());
    let live = format!("{HELPERS}\nfn f() {{ number(\"ACME_X_SECS\", 30); }}\n");
    let raw = format!("{HELPERS}\nfn f() {{ let s = r#\"number(\"ACME_X_SECS\", 30)\"#; }}\n");
    assert!(lookup(&[(CONFIG.to_owned(), live)], "ACME_X_SECS", &budget).is_some());
    assert!(lookup(&[(CONFIG.to_owned(), raw.clone())], "ACME_X_SECS", &budget).is_none());
    assert!(in_raw_string(&raw, raw.find("ACME_X_SECS").unwrap()));
}

#[test]
fn fences_close_only_on_a_matching_marker_and_hide_their_headings() {
    let table = "| Var | Default | Purpose |\n|---|---|---|\n| `ACME_STORE` | `postgres` | x |\n";
    let finds = |doc: &str| {
        let tree = worktree();
        put(tree.path(), DOC, doc);
        check(tree.path(), &[whole(doc)]).is_some_and(|got| got.contains("ACME_STORE: documented"))
    };
    assert!(finds(&format!("# Server\n\n## Configuration\n\n{table}")));
    // A shorter inner fence does not close a four-backtick example.
    assert!(!finds(&format!(
        "# Server\n\n## Configuration\n\n````md\n```\n{table}````\n"
    )));
    // A heading inside an earlier fence does not hide the released-version heading above it.
    assert!(!finds(&format!(
        "# Server\n\n## 1.2.0\n\n```\n## Notes\n```\n\n{table}"
    )));
}

#[test]
fn a_negated_or_unbound_qualifier_refuses_the_row() {
    let finds = |readme: &str, config: &str| {
        let tree = worktree();
        put(tree.path(), DOC, readme);
        put(tree.path(), CONFIG, config);
        check(tree.path(), &[whole(readme)])
            .is_some_and(|got| got.contains("ACME_STORE: documented"))
    };
    assert!(finds(README, CONFIG_SOURCE));
    let negated = README.replace(
        "The contract is stable; unset-but-required vars fail closed at startup:",
        "The policy is unstable and does not fail closed:",
    );
    assert!(!finds(&negated, CONFIG_SOURCE));
    // A requirement stated only in an example string, not a guarded error, is not established.
    let example = CONFIG_SOURCE.replace(
        "return Err(\"ACME_STORE=postgres requires ACME_DATABASE_URL\".into());",
        "let _example = \"ACME_STORE=postgres requires ACME_DATABASE_URL\";",
    );
    assert!(!finds(README, &example));
}

#[test]
fn a_listing_that_changes_after_the_scan_is_not_the_evidence() {
    let tree = worktree();
    let stop = AtomicBool::new(false);
    let budget = ScanBudget::new(StopToken::new(&stop, None), limits());
    let mut files = Evidence::open(
        tree.path(),
        budget.token(),
        ReadLimits {
            files: MAX_FILES,
            file_bytes: MAX_FILE_BYTES,
            total_bytes: MAX_TOTAL_BYTES,
        },
    )
    .unwrap();
    let (found, listing) = sources(&mut files, &budget, "server").unwrap();
    assert!(found.iter().any(|(path, _)| path == CONFIG));
    assert!(unchanged(files.root(), &listing, &budget));
    put(
        tree.path(),
        "server/src/app/src/second.rs",
        "fn env_or(key: &str, default: &str) {}\n",
    );
    assert!(!unchanged(files.root(), &listing, &budget));
}

#[test]
fn source_rescans_are_charged_and_stop_with_the_budget() {
    let sources = vec![(
        CONFIG.to_owned(),
        format!("{HELPERS}\nfn f() {{ number(\"ACME_X_SECS\", 30); }}\n"),
    )];
    let stop = AtomicBool::new(false);
    let starved = ScanBudget::new(
        StopToken::new(&stop, None),
        ScanLimits {
            matches: 1,
            bytes: 1,
        },
    );
    assert!(lookup(&sources, "ACME_X_SECS", &starved).is_none());
    let stopped = AtomicBool::new(true);
    let cancelled = ScanBudget::new(StopToken::new(&stopped, None), limits());
    assert!(lookup(&sources, "ACME_X_SECS", &cancelled).is_none());
}
