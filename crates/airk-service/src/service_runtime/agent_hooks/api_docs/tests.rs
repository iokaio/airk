// SPDX-License-Identifier: Apache-2.0
use super::super::budget::StopToken;
use super::*;
use crate::service_runtime::agent_hooks::revision_history::tests::Repo;
use airk_core::agent_assist::{hook::line_sha256, settings::AssistSettings};
use std::{fs, sync::atomic::AtomicBool, time::Duration};

const FILE: &str = "wire.rs";
const FIRST: &str = r#"
#[derive(Deserialize, Default)]
pub struct BuildRequest {
    pub label: String,
}
"#;
const SOURCE: &str = r#"
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct BuildRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage_policy: Option<StagePolicy>,
    pub label: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum StagePolicy {
    ListReady,
    WaitForAll,
}

// PRIVATE_DOC_CANARY
"#;

fn observation(source: &str, needle: &str) -> Observation {
    let (line, text) = source
        .lines()
        .enumerate()
        .find(|(_, text)| text.contains(needle))
        .unwrap();
    let line = u32::try_from(line + 1).unwrap();
    Observation {
        path: FILE.into(),
        first_line: Some(line),
        last_line: Some(line),
        line_sha256: vec![line_sha256(text)],
    }
}

fn install(repo: &Repo, contents: &str) {
    fs::write(repo.root().join(FILE), contents).unwrap();
    repo.git(&["add", "--", FILE]);
    repo.commit("wire declaration");
}

fn resolve(
    repo: &Repo,
    field: &str,
    tag: Option<&str>,
    observation: Observation,
) -> Option<String> {
    let cancel = AtomicBool::new(false);
    let cutoff = Instant::now() + Duration::from_secs(15);
    let scan = ScanBudget::new(StopToken::new(&cancel, Some(cutoff)), SCAN_LIMITS);
    prepare(
        repo.root(),
        (field, tag),
        &[observation],
        &scan,
        cutoff,
        Wording {
            full: false,
            prefix: false,
            wiki: false,
            max_bytes: 4096,
        },
    )
    .map(VerifiedFact::into_text)
}

#[test]
fn cites_option_wire_semantics_and_absence_in_latest_release() {
    let repo = Repo::new();
    install(&repo, FIRST);
    repo.git(&["tag", "v1.4.0"]);
    install(&repo, SOURCE);
    let fact = resolve(
        &repo,
        "BuildRequest.stage_policy",
        None,
        observation(SOURCE, "pub stage_policy"),
    )
    .unwrap();
    for statement in [
        "wire.rs:6 — Rust declaration BuildRequest.stage_policy: Option<StagePolicy>.",
        "wire.rs:3 — Serde container denies unknown object fields.",
        "wire.rs:5 — Serde skips serialization when Option::is_none returns true.",
        "wire.rs:6 — Serde field default: None.",
        "Null: decodes to None. Empty: empty string rejected.",
        "wire.rs:13 — Accepted enum value: list_ready.",
        "wire.rs:14 — Accepted enum value: wait_for_all.",
        "Unknown enum values are rejected.",
        "Declaration absent from this path at latest stable tag v1.4.0.",
    ] {
        assert!(fact.contains(statement), "{statement}\n{fact}");
    }
    assert!(!fact.contains("PRIVATE_DOC_CANARY"));
}

#[test]
fn finds_first_tag_and_keeps_tagged_and_current_reads_separate() {
    let repo = Repo::new();
    install(&repo, FIRST);
    repo.git(&["tag", "v1.9.0"]);
    install(&repo, SOURCE);
    repo.git(&["tag", "-a", "v1.10.0", "-m", "added"]);
    repo.git(&["tag", "v2.0.0"]);
    let read = observation(SOURCE, "pub stage_policy");
    let fact = resolve(&repo, "stage_policy", Some("v2.0.0"), read.clone()).unwrap();
    assert!(fact.contains("Source revision: v2.0.0 (verified file)."));
    assert!(fact.contains(
        "wire.rs — Earliest verified release: BuildRequest.stage_policy at line 6 of v1.10.0."
    ));
    assert!(resolve(&repo, "stage_policy", Some("v1.9.0"), read.clone()).is_none());
    install(&repo, &SOURCE.replace("WaitForAll", "WaitForSome"));
    assert!(resolve(&repo, "stage_policy", Some("v1.10.0"), read).is_none());
}

#[test]
fn introduction_line_at_a_tag_is_never_a_live_anchor() {
    let repo = Repo::new();
    install(&repo, SOURCE);
    repo.git(&["tag", "v1.2.0"]);

    let moved = format!("{}{SOURCE}", "\n".repeat(10));
    install(&repo, &moved);
    let fact = resolve(
        &repo,
        "BuildRequest.stage_policy",
        None,
        observation(&moved, "pub stage_policy"),
    )
    .unwrap();

    assert!(
        fact.contains("wire.rs:16 — Rust declaration BuildRequest.stage_policy"),
        "{fact}"
    );
    assert!(
        fact.contains(
            "wire.rs — Earliest verified release: BuildRequest.stage_policy at line 6 of v1.2.0."
        ),
        "{fact}"
    );
    assert!(!fact.contains("wire.rs:6"), "{fact}");
}

#[test]
fn unrelated_declared_or_unobserved_field_stays_silent() {
    let repo = Repo::new();
    let source = format!("{SOURCE}\nstruct Another {{ stage_policy: bool }}\n");
    install(&repo, &source);
    assert!(
        resolve(
            &repo,
            "OtherRequest.stage_policy",
            None,
            observation(&source, "pub stage_policy")
        )
        .is_none()
    );
    assert!(
        resolve(
            &repo,
            "BuildRequest.stage_policy",
            None,
            observation(&source, "pub label")
        )
        .is_none()
    );
    assert!(
        resolve(
            &repo,
            "BuildRequest.stage_policy",
            None,
            observation(&source, "struct Another")
        )
        .is_none()
    );
}

#[test]
fn default_literal_and_const_lines_are_cited_without_arbitrary_strings() {
    let repo = Repo::new();
    let source = r#"
#[derive(Deserialize)]
#[serde(default)]
struct BuildOptions {
    retries: u32,
    #[serde(default = "mode")]
    strategy: String,
    #[serde(rename = "visible")]
    enabled: bool,
}
const RETRIES: u32 = 3;
fn mode() -> String { "PRIVATE_VALUE_CANARY" }

impl Default for BuildOptions {
    fn default() -> Self {
        Self { retries: RETRIES, strategy: mode(), enabled: true }
    }
}
"#;
    install(&repo, source);
    let retries = resolve(
        &repo,
        "BuildOptions.retries",
        None,
        observation(source, "retries: u32"),
    )
    .unwrap();
    assert!(retries.contains("wire.rs:11 — Serde container default: 3."));
    let renamed = resolve(
        &repo,
        "BuildOptions.visible",
        None,
        observation(source, "enabled: bool"),
    )
    .unwrap();
    assert!(renamed.contains("wire.rs:8 — Serde field rename: visible."));
    assert!(renamed.contains("wire.rs:16 — Serde container default: true."));
    let strategy = resolve(
        &repo,
        "strategy",
        None,
        observation(source, "strategy: String"),
    )
    .unwrap();
    assert!(
        strategy.contains(
            "wire.rs:12 — Serde field default: string or opaque literal (value withheld)."
        )
    );
    assert!(!strategy.contains("PRIVATE_VALUE_CANARY"));
}

#[test]
fn serde_other_and_custom_deserialization_are_qualified() {
    let repo = Repo::new();
    let source = r#"
#[derive(Deserialize)]
struct Query {
    #[serde(deserialize_with = "parse_rule")]
    rule: Option<Rule>,
}
#[derive(Deserialize)]
#[serde(tag = "kind")]
enum Rule {
    Regular,
    #[serde(other)]
    Remaining,
}
"#;
    install(&repo, source);
    let fact = resolve(
        &repo,
        "Query.rule",
        None,
        observation(source, "rule: Option"),
    )
    .unwrap();
    assert!(fact.contains(
        "Omitted: not determined from the declaration. Null: not determined from the declaration."
    ));
    assert!(fact.contains("wire.rs:11 — Serde other variant: Remaining."));
    assert!(!fact.contains("Unknown enum values are rejected"));
}

#[test]
fn disabled_stale_dirty_and_over_bound_reads_stay_silent() {
    let repo = Repo::new();
    let read = observation(SOURCE, "pub stage_policy");
    assert!(!eligible(
        AssistSettings::default().fact_api_declarations,
        std::slice::from_ref(&read)
    ));
    assert!(eligible(true, std::slice::from_ref(&read)));
    install(&repo, SOURCE);
    let mut stale = read.clone();
    stale.line_sha256[0] = line_sha256("wrong content");
    assert!(resolve(&repo, "stage_policy", None, stale).is_none());
    fs::write(repo.root().join(FILE), format!("{SOURCE}\n// dirty")).unwrap();
    assert!(resolve(&repo, "stage_policy", None, read.clone()).is_none());
    install(&repo, &format!("{SOURCE}\n//{}", "x".repeat(192 * 1024)));
    assert!(resolve(&repo, "stage_policy", None, read).is_none());
}

#[test]
fn container_rename_all_names_the_wire_key_and_field_override_takes_precedence() {
    let repo = Repo::new();
    let source = r#"
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Batch {
    allow_empty: bool,
    #[serde(rename = "name")]
    internal_name: String,
}
"#;
    install(&repo, source);
    for field in ["Batch.allow_empty", "Batch.allowEmpty"] {
        let fact = resolve(&repo, field, None, observation(source, "allow_empty:")).unwrap();
        assert!(fact.contains("wire.rs:3 — Serde field name under rename_all: allowEmpty."));
    }
    let fact = resolve(&repo, "name", None, observation(source, "internal_name:")).unwrap();
    assert!(fact.contains("wire.rs:6 — Serde field rename: name."));
    assert!(!fact.contains("internalName"));
}

#[test]
fn nested_and_conditionally_available_fields_are_not_cited() {
    let repo = Repo::new();
    for source in [
        "#[cfg(test)] mod tests { #[derive(Deserialize)] struct T { rule: bool, } }",
        "#[derive(Deserialize)] #[cfg(test)] struct T { rule: bool, }",
        "#![cfg(test)]\n#[derive(Deserialize)] struct T { rule: bool, }",
        "#[derive(Deserialize)] struct T { #[cfg_attr(test, serde(default))] rule: bool, }",
    ] {
        install(&repo, source);
        assert!(resolve(&repo, "T.rule", None, observation(source, "rule:")).is_none());
    }
}

#[test]
fn historical_type_change_or_missing_path_does_not_prove_declaration_history() {
    let changed = Repo::new();
    install(&changed, &SOURCE.replace("Option<StagePolicy>", "bool"));
    changed.git(&["tag", "v2.2.0"]);
    install(&changed, SOURCE);
    changed.git(&["tag", "v2.3.0"]);
    let renamed = Repo::new();
    install(&renamed, FIRST);
    renamed.git(&["mv", FILE, "other.rs"]);
    renamed.commit("move schema");
    renamed.git(&["tag", "v2.2.0"]);
    install(&renamed, SOURCE);
    for repo in [&changed, &renamed] {
        let fact = resolve(
            repo,
            "stage_policy",
            None,
            observation(SOURCE, "pub stage_policy"),
        )
        .unwrap();
        assert!(fact.contains("Introduction release: not determined from the available tags."));
        assert!(!fact.contains("Declaration absent"));
        assert!(!fact.contains("Earliest verified release"));
    }
}

#[test]
fn credential_shaped_wire_names_decline_the_fact() {
    let repo = Repo::new();
    let source = format!(
        "#[derive(Deserialize)] struct T {{ #[serde(rename = {:?})] rule: bool, }}",
        ["ghp_", "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdabcdabcd"].concat()
    );
    install(&repo, &source);
    assert!(resolve(&repo, "T.rule", None, observation(&source, "rule:")).is_none());
}

#[test]
fn split_renames_and_qualified_lookalike_types_stay_silent() {
    let repo = Repo::new();
    for source in [
        r#"#[derive(Deserialize)] #[serde(rename_all = "camelCase")]
           struct T { #[serde(rename(deserialize = "real_key"))] my_rule: Option<String>, }"#,
        "#[derive(Deserialize)] struct T { my_rule: other::Option<String>, }",
    ] {
        install(&repo, source);
        assert!(resolve(&repo, "T.my_rule", None, observation(source, "my_rule:")).is_none());
    }
}
