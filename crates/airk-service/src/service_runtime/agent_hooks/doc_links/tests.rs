// SPDX-License-Identifier: Apache-2.0
use super::{super::budget::StopToken, *};
use airk_core::agent_assist::{
    hook::{HookClient, line_sha256},
    session::{Policy, PromptFinish, PromptUpdate, TaskBoundary, TaskInstall, TaskPayload},
};
use std::{fs, sync::atomic::AtomicBool, time::Duration};

const SOURCE: &str = "guides/start.md";
const TARGET: &str = "packages/widget/index.md";
const LANDING: &str =
    "# Start\n\nWidget help is at [widget reference](../packages/widget/index.md#library).\n";
const CLIENT: &str = "# Widget\n\n## Setup\n\n## Usage\n";

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn tree() -> tempfile::TempDir {
    let dir = airk_host::test_support::tempdir().unwrap();
    write(dir.path(), SOURCE, LANDING);
    write(dir.path(), TARGET, CLIENT);
    dir
}

fn observation(path: &str, first_line: u32, text: &str) -> Observation {
    let digests: Vec<_> = text.lines().map(line_sha256).collect();
    Observation {
        path: path.into(),
        first_line: Some(first_line),
        last_line: Some(first_line + digests.len() as u32 - 1),
        line_sha256: digests,
    }
}

fn resolve(root: &Path, obs: &[Observation]) -> Option<String> {
    let cancel = AtomicBool::new(false);
    let stop = StopToken::new(&cancel, Some(Instant::now() + Duration::from_secs(5)));
    let scan = ScanBudget::new(stop, SCAN_LIMITS);
    prepare(root, obs, &scan, 1600, CitationStyle::Code).map(VerifiedFact::into_text)
}

#[test]
fn cites_an_existing_target_with_a_missing_local_fragment() {
    let dir = tree();
    let text = resolve(dir.path(), &[observation(SOURCE, 1, LANDING)]).unwrap();
    assert_eq!(
        text,
        "Documentation link at \x60guides/start.md\x60:3 points to an existing page \x60packages/widget/index.md\x60. No matching local heading slug or explicit anchor for \x60#library\x60 was found in the working-tree page."
    );
    assert!(!text.contains("widget reference"));
    assert!(!text.contains("Usage"));
}

#[test]
fn explicit_legacy_alias_and_duplicate_rendered_heading_are_silent() {
    let dir = tree();
    write(
        dir.path(),
        TARGET,
        "# Widget\n\n| Entry | Compatibility alias |\n| --- | --- |\n| Old | <a id='library'></a> |\n",
    );
    assert!(resolve(dir.path(), &[observation(SOURCE, 1, LANDING)]).is_none());

    let source = LANDING.replace("#library", "#getting-started-2");
    write(dir.path(), SOURCE, &source);
    write(
        dir.path(),
        TARGET,
        "# Widget\n\n## Getting Started\n\n## Getting Started-1\n\n## Getting \x60Started\x60\n",
    );
    assert!(resolve(dir.path(), &[observation(SOURCE, 1, &source)]).is_none());

    write(
        dir.path(),
        SOURCE,
        "# Widget\n\n[How to start](#getting-started)\n\n## Getting Started\n",
    );
    let source = fs::read_to_string(dir.path().join(SOURCE)).unwrap();
    assert!(resolve(dir.path(), &[observation(SOURCE, 1, &source)]).is_none());
}

#[test]
fn images_code_comments_and_unobserved_links_are_not_navigation_evidence() {
    let dir = tree();
    let link = "[client](../packages/widget/index.md#library)";
    let source = format!(
        "# Start\n\n\x60\x60\x60md\n{link}\n\x60\x60\x60\n\n\x60{link}\x60\n<!-- {link} -->\n!{link}\n> {link}\n{link}\n\n\t{link}\n\n<!-- more --> {link}\n"
    );
    write(dir.path(), SOURCE, &source);
    let read = observation(SOURCE, 1, &source);
    assert!(resolve(dir.path(), &[read]).is_none());

    write(dir.path(), SOURCE, LANDING);
    assert!(resolve(dir.path(), &[observation(SOURCE, 1, "# Start")]).is_none());
    let target =
        "# Widget\n\n<!-- <a id='library'></a> -->\n\n\x60\x60\x60md\n## Library\n\x60\x60\x60\n";
    write(dir.path(), TARGET, target);
    assert!(resolve(dir.path(), &[observation(SOURCE, 1, LANDING)]).is_some());
}

#[test]
fn unresolved_root_redirect_and_ambiguous_observations_fail_open() {
    let dir = tree();
    let root = dir.path();
    let read = observation(SOURCE, 1, LANDING);
    write(
        root,
        TARGET,
        "<meta http-equiv='refresh' content='0; url=new.md'>\n",
    );
    assert!(resolve(root, std::slice::from_ref(&read)).is_none());
    write(root, TARGET, "Widget\n======\n");
    assert!(resolve(root, std::slice::from_ref(&read)).is_none());
    write(root, TARGET, "## \x60 Library \x60\n");
    assert!(resolve(root, std::slice::from_ref(&read)).is_none());
    write(root, TARGET, "## Lib<!-- transparent -->rary\n");
    assert!(resolve(root, std::slice::from_ref(&read)).is_none());
    fs::remove_file(root.join(TARGET)).unwrap();
    assert!(resolve(root, std::slice::from_ref(&read)).is_none());

    write(root, TARGET, CLIENT);
    write(
        root,
        SOURCE,
        &LANDING.replace("Widget help", "Previous text"),
    );
    assert!(resolve(root, std::slice::from_ref(&read)).is_none());

    let source = format!("{LANDING}[Another](../packages/widget/index.md#other)\n");
    write(root, SOURCE, &source);
    assert!(resolve(root, &[observation(SOURCE, 1, &source)]).is_none());

    let source = LANDING.replace("../packages/", "../../outside/");
    write(root, SOURCE, &source);
    assert!(resolve(root, &[observation(SOURCE, 1, &source)]).is_none());
}

#[test]
fn old_release_and_external_links_remain_silent() {
    let dir = tree();
    let root = dir.path();
    let source = "\
[Historical](../releases/v1.4/client.md#library)
[Published](https://example.org/project/tree/v1.4/docs/index.md#library)
";
    write(root, SOURCE, source);
    write(root, "releases/v1.4/client.md", CLIENT);
    assert!(resolve(root, &[observation(SOURCE, 1, source)]).is_none());
}

#[test]
fn bounds_and_secrets_refuse_delivery() {
    let dir = tree();
    let root = dir.path();
    let read = observation(SOURCE, 1, LANDING);
    write(root, TARGET, &"# Heading\n".repeat(2049));
    assert!(resolve(root, std::slice::from_ref(&read)).is_none());
    write(root, TARGET, &"a".repeat(97 * 1024));
    assert!(resolve(root, &[read]).is_none());

    let canary = "sk_live_sample1234567890";
    let source = format!("{LANDING}<!-- {canary} -->\n");
    write(root, SOURCE, &source);
    write(root, TARGET, CLIENT);
    let result = resolve(root, &[observation(SOURCE, 1, &source)]).unwrap();
    assert!(!result.contains(canary));
    let source = LANDING.replace("library)", &format!("{canary})"));
    write(root, SOURCE, &source);
    assert!(resolve(root, &[observation(SOURCE, 1, &source)]).is_none());
}

#[test]
fn switch_off_root_and_first_edit_fence_admission() {
    let mut sessions = Sessions::default();
    let policy = Policy::default();
    let key = SessionKey {
        session: "doc-link".into(),
        client: HookClient::ClaudeCode,
        agent: None,
    };
    sessions.observe(&policy, &key, "/work", 100);
    let permit = sessions
        .begin_hook_prompt(&key, "/work", &policy, 100)
        .unwrap();
    assert_eq!(
        sessions.finish_hook_prompt(
            &key,
            permit,
            PromptUpdate {
                policy: &policy,
                now: 100,
                ordinary_enabled: true,
                tasks: vec![TaskInstall {
                    root: "/work",
                    payload: TaskPayload::DocLinkRepair
                }],
            },
        ),
        PromptFinish::Tasks,
    );
    let ticket = sessions.ticket(&key).unwrap();
    assert!(requested(true, &sessions, &key, "/work", &ticket).is_some());
    assert!(requested(false, &sessions, &key, "/work", &ticket).is_none());
    assert!(requested(true, &sessions, &key, "/other", &ticket).is_none());
    sessions.task_boundary(&key, TaskBoundary::Edit);
    assert!(requested(true, &sessions, &key, "/work", &ticket).is_none());
}
