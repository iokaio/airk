// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::agent_assist::hook::line_sha256;

const COMMIT: &str = "1234567890abcdef1234567890abcdef12345678";
const DOC: &str = "server/README.md";
const CONFIG: &str = "server/src/app/src/config.rs";
const PROFILE: &str = "server/src/extract/src/lib.rs";
const MANIFEST: &str = "server/Cargo.toml";

const README: &str = "# Server\n\nThe source version is **1.4.0 (unreleased)**. It requires Rust 1.70.\n\n## Configuration\n\nAll `ACME_`-prefixed. The contract is stable; unset-but-required vars fail closed at startup:\n\n| Var | Default | Purpose |\n|---|---|---|\n| `ACME_ADDR` | `0.0.0.0:8080` | listener |\n| `ACME_STORE` | `postgres` | `postgres` \\| `memory` |\n| `ACME_PDF_MEMORY_MIB` / `_CPU_SECS` / `_TIMEOUT_SECS` | 512 / 10 / 30 | `isolated` only, **provisional**: Linux enforces; Windows does not |\n";
const CONFIG_SOURCE: &str = "fn env_or(key: &str, default: &str) -> String {\n    std::env::var(key).unwrap_or_else(|_| default.to_string())\n}\n\npub fn from_env() -> Result<(), String> {\n    let store = match env_or(\"ACME_STORE\", \"memory\").as_str() {\n        \"postgres\" | \"memory\" => 1,\n        _ => return Err(\"bad\".into()),\n    };\n    let url = std::env::var(\"ACME_DATABASE_URL\").ok();\n    if store == 1 && url.is_none() {\n        return Err(\"ACME_STORE=postgres requires ACME_DATABASE_URL\".into());\n    }\n    let addr = env_or(\"ACME_ADDR\", \"0.0.0.0:8080\");\n    Ok(())\n}\n\nfn limits() {\n    const MIB: u64 = 1024 * 1024;\n    let d = acme_extract::Limits::DEFAULT_PROFILE;\n    let a = mebibytes(\"ACME_PDF_MEMORY_MIB\", d.memory_bytes)?;\n    let b = number(\"ACME_PDF_CPU_SECS\", d.cpu_seconds)?;\n    let c = number(\n        \"ACME_PDF_TIMEOUT_SECS\",\n        d.wall_clock.as_secs(),\n    )?;\n}\n\n#[cfg(test)]\nmod tests {\n    fn t() {\n        std::env::set_var(\"ACME_STORE\", \"postgres\");\n    }\n}\n";
const PROFILE_SOURCE: &str = "const MIB: u64 = 1024 * 1024;\n\nimpl Limits {\n    /// Default profile frozen after measurements.\n    pub const DEFAULT_PROFILE: Self = Self {\n        memory_bytes: 512 * MIB,\n        cpu_seconds: 30,\n        wall_clock: Duration::from_secs(60),\n    };\n}\n";
const CARGO: &str = "[workspace]\n[workspace.package]\nversion = \"1.5.0\"\nrust-version = \"1.85\"\n";

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn worktree() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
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

fn check(root: &Path, returned: &[Observation]) -> Option<String> {
    prepare(root, false, true, returned, &AtomicBool::new(false)).map(|p| p.text)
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
    assert!(got.contains("commit 1234567"), "{got}");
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
            "ACME_STORE=postgres requires ACME_DATABASE_URL ({CONFIG}:{}-{requires})",
            requires - 1
        )),
        "{got}"
    );
    assert!(
        got.contains(&format!(
            "section states a stable contract with fail-closed behavior ({DOC}:{})",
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
            "source comment calls the profile frozen ({PROFILE}:{})",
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
        got.contains(&format!("source version: documented `1.4.0`, source `1.5.0` at `{MANIFEST}:3`")),
        "{got}"
    );
    assert!(got.contains("documented as unreleased"), "{got}");
    assert!(
        got.contains(&format!("required Rust: documented `1.70`, source `1.85` at `{MANIFEST}:4`")),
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
    assert!(check(tree.path(), &[observed("server/CHANGELOG.md", changelog, 1, 9)]).is_none());
    let scoped = "| `ACME_STORE` | `postgres` | since 0.9 `postgres` |\n";
    put(tree.path(), DOC, scoped);
    assert!(check(tree.path(), &[observed(DOC, scoped, 1, 1)]).is_none());
}

#[test]
fn ambiguous_names_deliver_nothing() {
    let tree = worktree();
    let twice = format!("{CONFIG_SOURCE}\nfn again() {{ let s = env_or(\"ACME_STORE\", \"postgres\"); }}\n");
    put(tree.path(), CONFIG, &twice);
    assert!(check(tree.path(), &[observed(DOC, README, 11, 12)]).is_none());
}

#[test]
fn disabled_switch_or_missing_request_admits_nothing() {
    let returned = [observed(DOC, README, 11, 12)];
    let mut settings = AssistSettings::default();
    assert!(!admitted(&settings, true, &returned));
    settings.fact_claim_sources = true;
    assert!(admitted(&settings, true, &returned));
    assert!(!admitted(&settings, false, &returned));
    let code = [observed(CONFIG, CONFIG_SOURCE, 1, 2)];
    assert!(!admitted(&settings, true, &code));
}

#[test]
fn unusable_evidence_falls_through_to_the_ordinary_path() {
    let tree = worktree();
    let stale = observed(DOC, "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\n", 11, 12);
    assert!(check(tree.path(), &[stale]).is_none());
    assert!(check(tree.path(), &[observed("server/MISSING.md", README, 1, 2)]).is_none());
    let cancelled = AtomicBool::new(true);
    assert!(prepare(tree.path(), false, true, &[whole(README)], &cancelled).is_none());
    put(tree.path(), CONFIG, "\u{0}\u{1}not rust");
    assert!(check(tree.path(), &[observed(DOC, README, 11, 12)]).is_none());
}

#[test]
fn over_bound_trees_and_documents_deliver_nothing() {
    let tree = worktree();
    for n in 0..=MAX_FILES {
        put(tree.path(), &format!("server/src/bulk/f{n}.rs"), "fn x() {}\n");
    }
    assert!(check(tree.path(), &[observed(DOC, README, 11, 12)]).is_none());

    let tree = worktree();
    let huge = format!("{README}{}", "x".repeat(MAX_DOC_BYTES as usize));
    put(tree.path(), DOC, &huge);
    assert!(check(tree.path(), &[observed(DOC, &huge, 11, 12)]).is_none());

    let tree = worktree();
    let rows: String = (0..40).map(|n| format!("| `ACME_X{n}_LIMIT` | `1` | n |\n")).collect();
    let source: String = (0..40)
        .map(|n| format!("let v{n} = env_or(\"ACME_X{n}_LIMIT\", \"2\");\n"))
        .collect();
    put(tree.path(), DOC, &rows);
    put(tree.path(), CONFIG, &source);
    let got = check(tree.path(), &[observed(DOC, &rows, 1, 40)]).unwrap();
    assert!(got.matches("documented `1`").count() <= MAX_MISMATCHES, "{got}");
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
    let readme = format!("| `ACME_STORE` | `postgres` | `postgres` \\| `{canary}` \\| `memory` |\n");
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
