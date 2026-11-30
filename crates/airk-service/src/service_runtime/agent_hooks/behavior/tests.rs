// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::agent_assist::hook::{PromptDetector, extract_prompt_with_detectors};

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
    let style = config_or("STORAGE_STYLE", "sorted");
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
    let candidate = prepare(root, request, &[observation(text, span.0, span.1)], &cancel)?;
    finish(root, request, &candidate, evidence, compose, &cancel).map(|reply| reply.text)
}

#[test]
fn behavior_unnamed_mode_retains_both_branch_conditions() {
    let tree = tempfile::tempdir().unwrap();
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
    let tree = tempfile::tempdir().unwrap();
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
    assert!(reply.contains("Source default: \"sorted\""));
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
    let tree = tempfile::tempdir().unwrap();
    put(
        tree.path(),
        "src/presentation.rs",
        "pub enum Expanded { Full }\n",
    );
    let request = scope("How does the display work with the expanded profile?");
    let mut evidence = IndexEvidence::empty();
    evidence.revision = Some("index:834a21".to_owned());
    evidence.definitions.insert(
        "Expanded".to_owned(),
        Location {
            path: "src/presentation.rs".to_owned(),
            line: 1,
        },
    );
    let reply = explain(
        tree.path(),
        MATCH,
        &request,
        (3, 4),
        evidence,
        &ReadLines::new(),
    )
    .unwrap();
    assert!(reply.contains("Requested value: \"expanded\"."));
    assert!(reply.contains("\"expanded\" => src/modes.rs:5 (definition src/presentation.rs:1)."));
    assert!(reply.contains("Indexed revision: index:834a21."));
    assert!(!reply.contains("no value was named"));
}

#[test]
fn behavior_mode_without_default_keeps_the_source_conditional() {
    let tree = tempfile::tempdir().unwrap();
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
fn behavior_observed_compose_assignment_blocks_default_selection_and_redacts_values() {
    let tree = tempfile::tempdir().unwrap();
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
    assert!(
        reply.contains(
            "Possible override: Compose environment at deploy/compose.production.yaml:4."
        )
    );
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
    assert!(!stale.contains("Possible override"));
}

#[test]
fn behavior_requested_revision_cannot_use_a_different_indexed_revision() {
    let tree = tempfile::tempdir().unwrap();
    let mut evidence = IndexEvidence::empty();
    evidence.revision = Some("index:834a21".to_owned());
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
        "Condition: requested revision v2.3.1 is unverified against indexed revision index:834a21."
    );
}

#[test]
fn behavior_lookalike_match_macros_and_stale_reads_fall_open() {
    let tree = tempfile::tempdir().unwrap();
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
    let stale = [observation(&MATCH.replace("compact", "collapsed"), 3, 3)];
    assert!(prepare(tree.path(), &req, &stale, &cancel).is_none());
    let candidate = prepare(tree.path(), &req, &[observation(MATCH, 3, 3)], &cancel).unwrap();
    put(tree.path(), SOURCE, &MATCH.replace("Expanded", "Large"));
    assert!(
        finish(
            tree.path(),
            &req,
            &candidate,
            IndexEvidence::empty(),
            &ReadLines::new(),
            &cancel
        )
        .is_none()
    );
    assert!(!generated::ends_event(&Ok(HookReply::nothing(
        HookReason::NothingToAdd
    ))));
}

#[test]
fn behavior_disabled_hook_and_over_bound_file_add_nothing() {
    let tree = tempfile::tempdir().unwrap();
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
