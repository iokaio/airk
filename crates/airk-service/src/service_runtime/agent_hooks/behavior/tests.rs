// SPDX-License-Identifier: Apache-2.0
use super::super::budget::StopToken;
use super::*;
use airk_core::agent_assist::hook::{PromptDetector, extract_prompt_with_detectors};
use std::sync::atomic::AtomicBool;

const REVISION: &str = concat!(
    "airk-r1:00000000000000000000000000000000:3:",
    "0101010101010101010101010101010101010101010101010101010101010101",
);

const SOURCE: &str = "src/modes.rs";
const COMPOSE: &str = "deploy/compose.production.yaml";
const MATCH: &str = r#"
fn display() -> Result<Display, Error> {
    match std::env::var("DISPLAY_MODE").as_deref().unwrap_or("compact") {
        "compact" => Ok(Display::Compact),
        "expanded" | "wide" => Ok(Display::Expanded),
        other => Err(format!("PRIVATE_ENV_CANARY: {other}")),
    }
}
"#;
const SECOND: &str = r#"
fn storage() -> Result<Storage, Error> {
    let style = std::env::var("STORAGE_STYLE")?;
    if style == "sorted" {
        Ok(make_sorted())
    } else if style == "flat" {
        Ok(make_flat())
    } else {
        return Err(Error::Unknown)
    }
}
"#;
const NO_DEFAULT: &str = r#"
fn display() -> Result<Display, Error> {
    match std::env::var("DISPLAY_MODE")?.as_str() {
        "compact" => Ok(Display::Compact),
        "expanded" => Ok(Display::Expanded),
        _ => Err(Error::Unknown),
    }
}
"#;
const NOT_FROM_SETTING: &str = r##"
fn display(externally_chosen: &str) -> Result<Display, Error> {
    let _noise = r#"match var("DISPLAY_MODE").unwrap_or("compact") {
        "compact" => Ok(Display::Compact), _ => Err(Error::Unknown),
    }"#;
    /* nested /* braces { } */ match var("DISPLAY_MODE") { } */
    match externally_chosen {
        "compact" => Ok(Display::Compact),
        "expanded" => Ok(Display::Expanded),
        _ => Err(Error::Unknown),
    }
}
"##;
const YAML: &str = "services:
  display:
    environment:
      DISPLAY_MODE: expanded
      DATABASE_PASSWORD: PRIVATE_YAML_CANARY
";

fn scope(prompt: &str) -> BehaviorScope {
    extract_prompt_with_detectors(prompt, &[PromptDetector::ProfileConditionals])
        .1
        .profile_conditional_scope()
        .unwrap()
}

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn observation(text: &str, first: u32, last: u32) -> Observation {
    Observation {
        path: SOURCE.into(),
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

fn scan(cancel: &AtomicBool) -> ScanBudget<'_> {
    ScanBudget::new(StopToken::new(cancel, None), SCAN_LIMITS)
}

fn wording() -> Wording {
    Wording {
        full: false,
        prefix: false,
        wiki: false,
        max_bytes: 4096,
    }
}

fn explain(
    root: &Path,
    text: &str,
    request: &BehaviorScope,
    span: (u32, u32),
    evidence: IndexEvidence,
    compose: &ReadLines,
) -> Option<String> {
    put(root, SOURCE, text);
    let cancel = AtomicBool::new(false);
    let scan = scan(&cancel);
    let candidate = prepare(root, request, &[observation(text, span.0, span.1)], &scan)?;
    finish(
        root,
        request,
        &candidate,
        evidence,
        compose,
        &scan,
        wording(),
    )
    .map(VerifiedFact::into_text)
}

#[test]
fn behavior_unnamed_mode_retains_both_branch_conditions() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let reply = explain(
        tree.path(),
        MATCH,
        &scope("How does the display process run?"),
        (3, 3),
        IndexEvidence::empty(),
        &ReadLines::new(),
    )
    .unwrap();
    assert!(reply.contains("Setting: DISPLAY_MODE (src/modes.rs:3)."));
    assert!(reply.contains("Source default: \"compact\" (src/modes.rs:3)."));
    assert!(reply.contains("\"compact\" => src/modes.rs:4."));
    assert!(reply.contains("\"expanded\" => src/modes.rs:5."));
    assert!(reply.contains("\"wide\" => src/modes.rs:5."));
    assert!(reply.contains("Unknown value => error at src/modes.rs:6."));
    assert!(reply.contains("no value was named"));
    assert!(
        reply.contains(
            "effective launch, process environment and deployment overrides are unverified"
        )
    );
    assert!(!reply.contains("PRIVATE_ENV_CANARY"));
    assert!(!reply.contains("Display::Compact"));
}

#[test]
fn behavior_two_selectors_require_the_read_or_name_to_disambiguate() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let text = format!("{MATCH}{SECOND}");
    let unknown = scope("How does the process run?");
    assert!(
        explain(
            tree.path(),
            &text,
            &unknown,
            (3, 18),
            IndexEvidence::empty(),
            &ReadLines::new()
        )
        .is_none()
    );
    let named = scope("How does STORAGE_STYLE work?");
    let reply = explain(
        tree.path(),
        &text,
        &named,
        (3, 18),
        IndexEvidence::empty(),
        &ReadLines::new(),
    )
    .unwrap();
    assert!(reply.contains("Setting: STORAGE_STYLE"));
    assert!(reply.contains("Source default: no literal default"));
    assert!(reply.contains("\"flat\" =>"));
    assert!(!reply.contains("DISPLAY_MODE"));
    let unrelated = scope("How does REMOTE_MODE work?");
    assert!(
        explain(
            tree.path(),
            &text,
            &unrelated,
            (3, 3),
            IndexEvidence::empty(),
            &ReadLines::new()
        )
        .is_none()
    );
}

#[test]
fn behavior_named_profile_binds_to_source_value_and_verified_definition() {
    let tree = airk_host::test_support::tempdir().unwrap();
    put(
        tree.path(),
        "src/presentation.rs",
        "pub fn expanded_display() -> Display { Display::Expanded }\n",
    );
    let request = scope("How does the display work with the expanded profile?");
    let mut evidence = IndexEvidence::empty();
    evidence.revision = Some(REVISION.to_owned());
    evidence.definitions.insert(
        "expanded_display".to_owned(),
        Location {
            path: "src/presentation.rs".to_owned(),
            line: 1,
        },
    );
    let calls = MATCH.replace("Display::Expanded", "expanded_display()");
    let reply = explain(
        tree.path(),
        &calls,
        &request,
        (3, 4),
        evidence,
        &ReadLines::new(),
    )
    .unwrap();
    assert!(reply.contains("Requested value: \"expanded\"."));
    assert!(
        reply.contains(
            "\"expanded\" => src/modes.rs:5 (indexed declaration src/presentation.rs:1)."
        )
    );
    assert!(!reply.contains("no value was named"));
}

#[test]
fn behavior_mode_without_default_keeps_the_source_conditional() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let reply = explain(
        tree.path(),
        NO_DEFAULT,
        &scope("How does the process run?"),
        (3, 3),
        IndexEvidence::empty(),
        &ReadLines::new(),
    )
    .unwrap();
    assert!(reply.contains("no literal default (src/modes.rs:3)"));
    assert!(reply.contains("select a branch only when the effective value is known"));
    assert!(!reply.contains("default applies"));
}

#[test]
fn behavior_observed_compose_setting_does_not_authorize_an_unbound_service() {
    let tree = airk_host::test_support::tempdir().unwrap();
    put(tree.path(), COMPOSE, YAML);
    let compose = [(
        COMPOSE.to_owned(),
        [(4, line_sha256("      DISPLAY_MODE: expanded"))].into(),
    )]
    .into();
    let reply = explain(
        tree.path(),
        MATCH,
        &scope("How does the process run?"),
        (3, 3),
        IndexEvidence::empty(),
        &compose,
    )
    .unwrap();
    assert!(reply.contains("Compose service for this process is unverified"));
    assert!(!reply.contains(COMPOSE));
    assert!(!reply.contains("Possible override"));
    assert!(reply.contains("default applies when the selector reads no value"));
    assert!(!reply.contains("PRIVATE_YAML_CANARY"));
    assert!(!reply.contains("PRIVATE_ENV_CANARY"));
    let detached = [(
        COMPOSE.to_owned(),
        [(4, line_sha256("      DISPLAY_MODE: compact"))].into(),
    )]
    .into();
    let stale = explain(
        tree.path(),
        MATCH,
        &scope("How does the process run?"),
        (3, 3),
        IndexEvidence::empty(),
        &detached,
    )
    .unwrap();
    assert!(!stale.contains("Compose service"));

    let invalid = "services: [not a services map";
    put(tree.path(), COMPOSE, invalid);
    let observed = [(COMPOSE.to_owned(), [(1, line_sha256(invalid))].into())].into();
    let unparsed = explain(
        tree.path(),
        MATCH,
        &scope("How does the process run?"),
        (3, 3),
        IndexEvidence::empty(),
        &observed,
    )
    .unwrap();
    assert!(!unparsed.contains("Compose service"));
    assert!(
        unparsed.contains(
            "effective launch, process environment and deployment overrides are unverified"
        )
    );
}

#[test]
fn behavior_requested_revision_cannot_use_a_different_indexed_revision() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let mut evidence = IndexEvidence::empty();
    evidence.revision = Some(REVISION.to_owned());
    let reply = explain(
        tree.path(),
        MATCH,
        &scope("How does the process run at revision v2.3.1?"),
        (3, 3),
        evidence,
        &ReadLines::new(),
    )
    .unwrap();
    assert_eq!(
        reply,
        format!(
            "Condition: requested revision v2.3.1 is unverified for the selector against indexed revision {REVISION}."
        )
    );
}

#[test]
fn behavior_lookalike_match_macros_and_stale_reads_fall_open() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let req = scope("How does the process run?");
    assert!(
        explain(
            tree.path(),
            NOT_FROM_SETTING,
            &req,
            (2, 12),
            IndexEvidence::empty(),
            &ReadLines::new()
        )
        .is_none()
    );
    let macro_only = format!("macro_rules! ignored {{ () => {{ {MATCH} }} }}");
    assert!(
        explain(
            tree.path(),
            &macro_only,
            &req,
            (1, 8),
            IndexEvidence::empty(),
            &ReadLines::new()
        )
        .is_none()
    );
    put(tree.path(), SOURCE, MATCH);
    let cancel = AtomicBool::new(false);
    let scan = scan(&cancel);
    let stale = [observation(&MATCH.replace("compact", "collapsed"), 3, 3)];
    assert!(prepare(tree.path(), &req, &stale, &scan).is_none());
    let candidate = prepare(tree.path(), &req, &[observation(MATCH, 3, 3)], &scan).unwrap();
    put(tree.path(), SOURCE, &MATCH.replace("Expanded", "Large"));
    assert!(
        finish(
            tree.path(),
            &req,
            &candidate,
            IndexEvidence::empty(),
            &ReadLines::new(),
            &scan,
            wording(),
        )
        .is_none()
    );
    assert!(!generated::ends_event(&Ok(HookReply::nothing(
        HookReason::NothingToAdd
    ))));
}

#[test]
fn behavior_disabled_hook_and_over_bound_file_add_nothing() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let mut settings = AssistSettings::default();
    let returned = [observation(MATCH, 3, 3)];
    assert!(!eligible(&settings, &returned));
    settings.fact_profile_conditionals = true;
    assert!(eligible(&settings, &returned));
    let large = format!("{MATCH}//{}", "x".repeat(128 * 1024));
    assert!(
        explain(
            tree.path(),
            &large,
            &scope("How does the process run?"),
            (3, 3),
            IndexEvidence::empty(),
            &ReadLines::new()
        )
        .is_none()
    );
}

#[test]
fn behavior_module_has_no_evaluation_repository_literals() {
    let forbidden = [
        concat!("muna", "rium"),
        concat!("MUNA", "RIUM"),
        concat!("ask", "thefiles"),
    ];
    for source in [include_str!("../behavior.rs"), include_str!("syntax.rs")] {
        for name in forbidden {
            assert!(!source.contains(name), "{name}");
        }
    }
}

#[test]
fn behavior_only_proven_environment_lookups_count() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let request = scope("How does the display process run?");
    let injected = MATCH
        .replace(
            "fn display()",
            "fn display(lookup: impl Fn(&str) -> Option<String>)",
        )
        .replace("std::env::var(", "lookup(");
    let entry = "pub fn display_from_env() -> Result<Display, Error> { display(|key| std::env::var(key).ok()) }\n";
    assert!(
        explain(
            tree.path(),
            &format!("{entry}{injected}"),
            &request,
            (4, 4),
            IndexEvidence::empty(),
            &ReadLines::new()
        )
        .unwrap()
        .contains("Setting: DISPLAY_MODE")
    );
    for (fixture, line) in [
        (injected.clone(), 3),
        (
            format!(
                "{}{injected}",
                entry.replace("std::env::var", "fixtures::var")
            ),
            4,
        ),
        (MATCH.replace("std::env::var", "fixtures::var"), 3),
        (format!("mod std {{}}\n{MATCH}"), 4),
        (MATCH.replace("std::env::var", "config_or"), 3),
    ] {
        assert!(
            explain(
                tree.path(),
                &fixture,
                &request,
                (line, line),
                IndexEvidence::empty(),
                &ReadLines::new()
            )
            .is_none()
        );
    }
}

#[test]
fn behavior_cfg_and_test_only_selectors_cannot_supply_a_fact() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let request = scope("How does the display process run?");
    assert!(
        explain(
            tree.path(),
            MATCH,
            &request,
            (3, 3),
            IndexEvidence::empty(),
            &ReadLines::new()
        )
        .is_some()
    );
    for fixture in [
        format!("#[cfg(test)] mod tests {{{MATCH}}}"),
        format!("#[cfg(feature = \"alternate\")]{MATCH}"),
        format!("#[tokio::test]{MATCH}"),
        format!("#![cfg(test)]{MATCH}"),
    ] {
        assert!(
            explain(
                tree.path(),
                &fixture,
                &request,
                (3, 3),
                IndexEvidence::empty(),
                &ReadLines::new()
            )
            .is_none(),
            "{fixture}"
        );
    }
}

#[test]
fn behavior_cfg_macro_branch_has_no_active_selector() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let fixture = r#"fn display() -> Result<Display, Error> {
    if cfg!(any()) {
        match std::env::var("DISPLAY_MODE").as_deref().unwrap_or("compact") {
            "compact" => Ok(Display::Compact),
            "wide" => Ok(Display::Expanded),
            other => Err(other.to_owned()),
        }
    } else {
        Ok(Display::Compact)
    }
}
"#;
    assert!(
        explain(
            tree.path(),
            fixture,
            &scope("What happens with DISPLAY_MODE=wide?"),
            (1, 11),
            IndexEvidence::empty(),
            &ReadLines::new(),
        )
        .is_none()
    );
}

#[test]
fn behavior_nested_std_import_is_an_ambiguous_selector() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let fixture = r#"use crate::shim::{std};

fn display() -> Result<Display, Error> {
    match std::env::var("DISPLAY_MODE").as_deref().unwrap_or("compact") {
        "compact" => Ok(Display::Compact),
        "wide" => Ok(Display::Expanded),
        other => Err(other.to_owned()),
    }
}
"#;
    assert!(
        explain(
            tree.path(),
            fixture,
            &scope("What happens with DISPLAY_MODE=wide?"),
            (1, 9),
            IndexEvidence::empty(),
            &ReadLines::new(),
        )
        .is_none()
    );
}

#[test]
fn behavior_raw_identifier_can_shadow_std() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let fixture = r#"mod r#std {
    pub mod env {
        pub fn var(_: &str) -> Result<String, ()> { Ok("compact".into()) }
    }
}

fn display() -> Result<Display, Error> {
    match std::env::var("DISPLAY_MODE").as_deref().unwrap_or("compact") {
        "compact" => Ok(Display::Compact),
        "wide" => Ok(Display::Expanded),
        other => Err(other.to_owned()),
    }
}
"#;
    assert!(
        explain(
            tree.path(),
            fixture,
            &scope("What happens with DISPLAY_MODE=wide?"),
            (7, 13),
            IndexEvidence::empty(),
            &ReadLines::new(),
        )
        .is_none()
    );
}

#[test]
fn behavior_rebound_error_constructor_has_no_verified_error_branch() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let request = scope("What happens with DISPLAY_MODE=wide?");
    let rebound = format!("use crate::shim::{{success as r#Err}};\n{MATCH}");
    assert!(
        explain(
            tree.path(),
            &rebound,
            &request,
            (4, 4),
            IndexEvidence::empty(),
            &ReadLines::new(),
        )
        .is_none()
    );
    let addition = explain(
        tree.path(),
        MATCH,
        &request,
        (3, 3),
        IndexEvidence::empty(),
        &ReadLines::new(),
    )
    .unwrap();
    assert!(addition.contains("Unknown value => error at src/modes.rs:6."));
}

#[test]
fn behavior_review_probes_cannot_claim_a_live_selector_or_error() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let request = scope("What happens with DISPLAY_MODE=wide?");
    let source = r#"fn display() -> Result<Display, Error> {
    match std::env::var("DISPLAY_MODE").as_deref().unwrap_or("compact") {
        "compact" => Ok(Display::Compact),
        "wide" => Ok(Display::Expanded),
        other => Err(other.to_owned()),
    }
}
"#;
    let probes = [
        source.replacen(
            "fn display()",
            "fn display(Err: fn(String) -> Result<Display, Error>)",
            1,
        ),
        source.replacen("    match", "    let (Err,) = (fake_ok,);\n    match", 1),
        format!("use crate::shim::std::{{{{self}}}};\n\n{source}"),
        format!("#[core::prelude::v1::cfg(any())]\n{source}"),
    ];
    for probe in probes {
        assert!(
            explain(
                tree.path(),
                &probe,
                &request,
                (1, u32::try_from(probe.lines().count()).unwrap()),
                IndexEvidence::empty(),
                &ReadLines::new(),
            )
            .is_none(),
            "{probe}"
        );
    }
    let addition = explain(
        tree.path(),
        source,
        &request,
        (1, 7),
        IndexEvidence::empty(),
        &ReadLines::new(),
    )
    .unwrap();
    assert!(addition.contains("Unknown value => error at src/modes.rs:5."));
}

#[test]
fn behavior_cannot_claim_an_error_when_a_match_arm_binds_err() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let source = r#"fn display() -> Result<Display, Error> {
    let fake = |_: String| Ok(Display::Compact);
    match Some(fake) {
        None => if true { Ok(Display::Compact) } else { Ok(Display::Compact) }
        Some(Err @ _) => match std::env::var("DISPLAY_MODE").as_deref().unwrap_or("compact") {
            "compact" => Ok(Display::Compact),
            "wide" => Ok(Display::Expanded),
            other => Err(other.to_owned()),
        },
    }
}
"#;
    assert!(
        explain(
            tree.path(),
            source,
            &scope("What happens with DISPLAY_MODE=wide?"),
            (1, 11),
            IndexEvidence::empty(),
            &ReadLines::new(),
        )
        .is_none()
    );
}

#[test]
fn behavior_requires_an_unshadowed_error_macro() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let request = scope("What happens with DISPLAY_MODE=wide?");
    let source = r#"fn display() -> Result<Display, Error> {
    match std::env::var("DISPLAY_MODE").as_deref().unwrap_or("compact") {
        "compact" => Ok(Display::Compact),
        "wide" => Ok(Display::Expanded),
        other => panic!("{}", other),
    }
}
"#;
    for binding in [
        "macro_rules! panic { ($($t:tt)*) => { Ok(Display::Compact) }; }",
        "use crate::modes::panic;",
        "pub use crate::modes::{quiet as panic};",
    ] {
        let shadowed = format!("{binding}\n{source}");
        assert!(
            explain(
                tree.path(),
                &shadowed,
                &request,
                (2, 8),
                IndexEvidence::empty(),
                &ReadLines::new(),
            )
            .is_none(),
            "{binding}"
        );
    }
    let fact = explain(
        tree.path(),
        source,
        &request,
        (1, 7),
        IndexEvidence::empty(),
        &ReadLines::new(),
    )
    .unwrap();
    assert!(fact.contains("Unknown value => error at src/modes.rs:5."));
}

#[test]
fn behavior_nominated_definition_must_be_current_unique_and_guarded() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let request = scope("How does the display work with the expanded profile?");
    let branch = MATCH.replace("Display::Expanded", "expanded_display()");
    let path = "src/presentation.rs";
    let function = "fn expanded_display() -> Display { Display::Expanded }";
    let nominate = |file: &str| {
        let mut index = IndexEvidence::empty();
        index.definitions.insert(
            "expanded_display".into(),
            Location {
                path: file.into(),
                line: 1,
            },
        );
        index
    };
    put(tree.path(), path, function);
    let has_citation = |fixture| {
        explain(
            tree.path(),
            &branch,
            &request,
            (3, 3),
            fixture,
            &ReadLines::new(),
        )
        .is_some_and(|text| text.contains("indexed declaration"))
    };
    assert!(has_citation(nominate(path)));
    put(
        tree.path(),
        path,
        &format!("{function}\nmod alternate {{ {function} }}"),
    );
    assert!(!has_citation(nominate(path)));
    let secret_path = "src/sk_live_demo.rs";
    put(tree.path(), secret_path, function);
    assert!(
        explain(
            tree.path(),
            &branch,
            &request,
            (3, 3),
            nominate(secret_path),
            &ReadLines::new()
        )
        .is_none()
    );
}

#[test]
fn behavior_scan_refuses_a_cancelled_or_exhausted_lookup() {
    let stopped = AtomicBool::new(true);
    assert!(syntax::selectors(MATCH, &scan(&stopped)).is_none());
    let running = AtomicBool::new(false);
    let checked = ScanBudget::new(
        StopToken::new(&running, None),
        ScanLimits {
            matches: 18,
            bytes: 4096,
        },
    );
    assert!(syntax::selectors(MATCH, &checked).is_none());
}

#[test]
fn behavior_index_hints_require_the_named_unique_current_definition() {
    use airk_core::agent_assist::tools::{FindResult, LimitReached};
    let name = "expanded_display";
    let reply = FindReply {
        schema: FIND_SCHEMA.into(),
        query: name.into(),
        kind: Some(FindKind::Definition),
        revision: REVISION.into(),
        outcome: Outcome::Found,
        results: vec![FindResult {
            path: "src/presentation.rs".into(),
            line: 1,
            kind: FindKind::Definition,
            role: FileRole::Source,
            name: Some(name.into()),
            range: None,
            live: Live::Current,
            uses: None,
            first_uses: Vec::new(),
            tests: Vec::new(),
            syntax_kind: None,
            signature: None,
        }],
        total: 1,
        dropped: 0,
        changed: Vec::new(),
        limit_reached: None,
        settings: None,
    };
    let mut evidence = IndexEvidence::empty();
    evidence.add(name, reply.clone()).unwrap();
    assert_eq!(evidence.definitions.len(), 1);
    assert!(
        IndexEvidence::empty()
            .add("unrelated", reply.clone())
            .is_none()
    );
    let mut capped = reply.clone();
    capped.limit_reached = Some(LimitReached::Time);
    let mut ambiguous = reply.clone();
    ambiguous.total = 2;
    let mut dropped = reply.clone();
    dropped.dropped = 1;
    let mut wrong_schema = reply.clone();
    wrong_schema.schema = "other-schema".into();
    let mut stale = reply;
    stale.results[0].live = Live::Moved;
    for incomplete in [capped, ambiguous, dropped, wrong_schema, stale] {
        let mut evidence = IndexEvidence::empty();
        evidence.add(name, incomplete).unwrap();
        assert!(evidence.definitions.is_empty());
    }
}
