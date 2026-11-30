// SPDX-License-Identifier: Apache-2.0
use super::{super::tests::Repo, *};
use crate::service_runtime::agent_hooks::budget::StopToken;
use airk_core::agent_assist::{
    hook::{HookClient, extract_prompt, line_sha256},
    session::{Policy, PromptFinish, PromptUpdate, TaskBoundary, TaskInstall},
};
use std::{fs, sync::atomic::AtomicBool, time::Duration};

const ENTRY: &str = "tools/check.ps1";
const OTHER: &str = "tools/lint.ps1";
const GUIDE: &str = "docs/start.md";
const TAG: &str = "v2.1.0";
const OLD: &str = "# Synthetic release\nparam(\n    [switch]\x24Local,\n    [switch]\x24Legacy,\n    [string]\x24Format\n)\n";
const NEW: &str = "# Synthetic head\n[CmdletBinding()]\nparam([switch]\x24Local, [Alias('Report')][string]\x24Format, [string]\x24Output)\n";
const GUIDE_TEXT: &str = "# Run the check\n~~~powershell\npwsh -NoProfile -File ./tools/check.ps1 -Local\npwsh -File ./tools/check.ps1 -LOCAL -Output sk_live_FixtureCanary\npwsh -File ./tools/other.ps1 -Foreign\npwsh -File ./tools/check.ps1 -Format -ValueLooking\n~~~\nThe prose mentions -Outside.\n";
const WORDING: Wording = Wording {
    full: false,
    prefix: false,
    wiki: false,
    max_bytes: 4096,
};

fn put(repo: &Repo, path: &str, text: &str) {
    let target = repo.root().join(path);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(target, text).unwrap();
}

fn observe(path: &str, contents: &str) -> Observation {
    let line_sha256 = contents.lines().map(line_sha256).collect::<Vec<_>>();
    Observation {
        path: path.to_owned(),
        first_line: Some(1),
        last_line: Some(line_sha256.len() as u32),
        line_sha256,
    }
}

fn fixture(old: &str, new: &str, guide: &str) -> Repo {
    let repo = Repo::new();
    put(&repo, ENTRY, old);
    put(&repo, OTHER, old);
    repo.git(&["add", "."]);
    repo.commit("first parser");
    repo.git(&["tag", "-a", TAG, "-m", "release"]);
    put(&repo, ENTRY, new);
    put(&repo, OTHER, new);
    put(&repo, GUIDE, guide);
    repo.git(&["add", "."]);
    repo.commit("later parser");
    // The tag namespace must win over the same-named branch.
    repo.git(&["branch", TAG]);
    repo
}

fn observed_request(script: Observation, guide: Observation) -> TutorialRequest {
    TutorialRequest {
        tag: TAG.to_owned(),
        script: Some(script),
        guide: Some(guide),
    }
}

fn with_scan<T>(test: impl FnOnce(&ScanBudget<'_>, Instant) -> T) -> T {
    let deadline = Instant::now() + Duration::from_secs(10);
    let stop = AtomicBool::new(false);
    let scan = ScanBudget::new(StopToken::new(&stop, Some(deadline)), LIMITS);
    test(&scan, deadline)
}

fn resolve(repo: &Repo, request: &TutorialRequest) -> Option<String> {
    with_scan(|scan, deadline| {
        prepare(repo.root(), request, scan, deadline, WORDING)
            .map(|prepared| prepared.fact.into_text())
    })
}

#[test]
fn tutorial_powershell_cites_release_declarations_and_head_only_spellings() {
    let repo = fixture(OLD, NEW, GUIDE_TEXT);
    let request = observed_request(observe(ENTRY, NEW), observe(GUIDE, GUIDE_TEXT));
    let rendered = resolve(&repo, &request).expect("bound tag and HEAD declarations");
    for line in [
        "Release parameters for tag v2.1.0 (PowerShell param)",
        "Guide command at \x60docs/start.md\x60:3",
        "- -Format at line 5 of v2.1.0 (\x60tools/check.ps1\x60)",
        "- -Legacy at line 4 of v2.1.0 (\x60tools/check.ps1\x60)",
        "- -Local at line 3 of v2.1.0 (\x60tools/check.ps1\x60)",
        "Added after v2.1.0\n- -Output at \x60tools/check.ps1\x60:3\n- -Report at \x60tools/check.ps1\x60:3",
        "Removed after v2.1.0\n- -Legacy at line 4 of v2.1.0 (\x60tools/check.ps1\x60)",
        "- \x60docs/start.md\x60:4 names -Output outside the declarations for v2.1.0.",
    ] {
        assert!(rendered.contains(line), "{line}\n{rendered}");
    }
    let script_anchors: Vec<_> = rendered
        .lines()
        .filter(|line| line.contains("\x60tools/check.ps1\x60:"))
        .collect();
    assert_eq!(
        script_anchors,
        [
            "- -Output at \x60tools/check.ps1\x60:3",
            "- -Report at \x60tools/check.ps1\x60:3",
        ]
    );
    for absent in [
        "Synthetic",
        "FixtureCanary",
        "-Foreign",
        "-Outside",
        "-ValueLooking",
    ] {
        assert!(!rendered.contains(absent), "{absent}\n{rendered}");
    }
    let bad = TutorialRequest {
        tag: "v2.2.0".into(),
        ..request
    };
    assert!(resolve(&repo, &bad).is_none());
}

#[test]
fn tutorial_reads_headingless_live_fences_after_inert_openers() {
    for (prefix, expected) in [
        ("", "Guide command at \x60docs/start.md\x60:2"),
        (
            "<!--\n~~~~powershell\n-->\n",
            "Guide command at \x60docs/start.md\x60:5",
        ),
    ] {
        let guide = format!("{prefix}~~~powershell\npwsh -File ./tools/check.ps1 -Output\n~~~\n");
        let repo = fixture(OLD, NEW, &guide);
        let request = observed_request(observe(ENTRY, NEW), observe(GUIDE, &guide));
        let rendered = resolve(&repo, &request).expect("fully observed live fence");
        assert!(rendered.contains(expected), "{rendered}");
    }
}

#[test]
fn tutorial_keeps_explicit_shell_and_powershell_aliases() {
    with_scan(|scan, _| {
        for (language, kind, script, command) in [
            (
                "pwsh",
                Parser::PowerShell,
                ENTRY,
                "pwsh -File ./tools/check.ps1",
            ),
            (
                "sh",
                Parser::Getopts,
                "tools/check.sh",
                "sh ./tools/check.sh",
            ),
            (
                "console",
                Parser::Argparse,
                "tools/check.py",
                "python ./tools/check.py",
            ),
        ] {
            let text = format!("~~~{language}\n{command}\n~~~\n");
            let observation = observe(GUIDE, &text);
            let found = guide::inspect(&text, &observation, script, kind, &Catalog::new(), scan)
                .expect("the language denotes a shell example");
            assert_eq!(found.command_line, 2);
        }
    });
}

#[test]
fn tutorial_refuses_unbound_or_partially_witnessed_examples() {
    let repo = fixture(OLD, NEW, GUIDE_TEXT);
    let bound = observed_request(observe(ENTRY, NEW), observe(GUIDE, GUIDE_TEXT));
    assert!(resolve(&repo, &bound).is_some());
    let other = observed_request(observe(OTHER, NEW), observe(GUIDE, GUIDE_TEXT));
    assert!(resolve(&repo, &other).is_none());

    let mut partial = observe(GUIDE, GUIDE_TEXT);
    partial.last_line = Some(4);
    partial.line_sha256.truncate(4);
    assert!(resolve(&repo, &observed_request(observe(ENTRY, NEW), partial)).is_none());

    for text in [
        "~~~powershell\npwsh -File ./check.ps1 -Output\n~~~\n",
        "pwsh -File ./tools/check.ps1 -Output\n",
        "~~~powershell\nSet-Location sample\npwsh -File ./tools/check.ps1 -Output\n~~~\n",
        "~~~text\npwsh -File ./tools/check.ps1 -Output\n~~~\n",
    ] {
        put(&repo, GUIDE, text);
        assert!(
            resolve(
                &repo,
                &observed_request(observe(ENTRY, NEW), observe(GUIDE, text))
            )
            .is_none()
        );
    }
}

#[test]
fn tutorial_slot_replaces_an_unrelated_guide_and_closes_with_the_permit() {
    let key = SessionKey {
        client: HookClient::ClaudeCode,
        session: "fixture".into(),
        agent: None,
    };
    let policy = Policy::default();
    let mut sessions = Sessions::default();
    let root = "fixture-root";
    let install = || PromptUpdate {
        policy: &policy,
        now: 10,
        ordinary_enabled: true,
        tasks: vec![TaskInstall {
            root,
            payload: TaskPayload::Tutorial(TutorialRequest {
                tag: TAG.to_owned(),
                script: None,
                guide: None,
            }),
        }],
    };
    let permit = sessions.begin_hook_prompt(&key, root, &policy, 10).unwrap();
    sessions.task_boundary(&key, TaskBoundary::Edit);
    assert!(sessions.finish_hook_prompt(&key, permit, install()) == PromptFinish::Ordinary);
    let old_ticket = sessions.ticket(&key).unwrap();
    let script = observe(ENTRY, NEW);
    let guide = observe(GUIDE, GUIDE_TEXT);
    assert!(
        request(
            true,
            &mut sessions,
            &key,
            root,
            &old_ticket,
            std::slice::from_ref(&script)
        )
        .is_none()
    );

    let permit = sessions.begin_hook_prompt(&key, root, &policy, 10).unwrap();
    assert!(sessions.finish_hook_prompt(&key, permit, install()) == PromptFinish::Tasks);
    let ticket = sessions.ticket(&key).unwrap();
    assert!(
        request(
            false,
            &mut sessions,
            &key,
            root,
            &ticket,
            std::slice::from_ref(&guide)
        )
        .is_none()
    );
    assert!(
        request(
            true,
            &mut sessions,
            &key,
            "other-root",
            &ticket,
            std::slice::from_ref(&guide)
        )
        .is_none()
    );
    assert!(
        request(
            true,
            &mut sessions,
            &key,
            root,
            &old_ticket,
            std::slice::from_ref(&guide)
        )
        .is_none()
    );
    assert!(
        request(
            true,
            &mut sessions,
            &key,
            root,
            &ticket,
            std::slice::from_ref(&script)
        )
        .is_none()
    );
    let unrelated = observe("overview.md", "Welcome.\n");
    let (_, before) = request(
        true,
        &mut sessions,
        &key,
        root,
        &ticket,
        std::slice::from_ref(&unrelated),
    )
    .unwrap();
    let (_, after) = request(
        true,
        &mut sessions,
        &key,
        root,
        &ticket,
        std::slice::from_ref(&guide),
    )
    .unwrap();
    assert_eq!(before.guide, Some(unrelated));
    assert_eq!(after.guide, Some(guide.clone()));
    let repo = fixture(OLD, NEW, GUIDE_TEXT);
    put(&repo, "overview.md", "Welcome.\n");
    assert!(resolve(&repo, &before).is_none());
    assert!(resolve(&repo, &after).is_some());
    sessions.task_boundary(&key, TaskBoundary::Edit);
    assert!(request(true, &mut sessions, &key, root, &ticket, &[guide]).is_none());
}

#[test]
fn tutorial_refuses_dirty_stale_and_over_bound_evidence() {
    let repo = fixture(OLD, NEW, GUIDE_TEXT);
    let request = observed_request(observe(ENTRY, NEW), observe(GUIDE, GUIDE_TEXT));
    let stale = observed_request(observe(ENTRY, OLD), observe(GUIDE, GUIDE_TEXT));
    assert!(resolve(&repo, &stale).is_none());
    put(&repo, ENTRY, &(NEW.to_owned() + "# edited\n"));
    assert!(resolve(&repo, &request).is_none());
    let large = format!("#{}\n{OLD}", "x".repeat(MAX_SOURCE));
    let repo = fixture(&large, NEW, GUIDE_TEXT);
    assert!(resolve(&repo, &request).is_none());

    let stop = AtomicBool::new(true);
    let scan = ScanBudget::new(StopToken::new(&stop, None), LIMITS);
    assert!(
        prepare(
            repo.root(),
            &request,
            &scan,
            Instant::now() + Duration::from_secs(5),
            WORDING
        )
        .is_none()
    );
}

#[test]
fn tutorial_checks_first_parent_even_for_additions_only() {
    let repo = fixture("param([switch]\x24Local)\n", NEW, GUIDE_TEXT);
    let request = observed_request(observe(ENTRY, NEW), observe(GUIDE, GUIDE_TEXT));
    assert!(resolve(&repo, &request).is_some());
    repo.git(&["checkout", "--orphan", "independent"]);
    repo.git(&["add", "."]);
    repo.commit("independent parser");
    assert!(resolve(&repo, &request).is_none());
}

#[test]
fn tutorial_keeps_the_catalog_when_guide_findings_exceed_the_bound() {
    let mut guide = String::from("~~~powershell\n");
    for index in 0..10 {
        guide.push_str(&format!("pwsh -File ./tools/check.ps1 -Unknown{index}\n"));
    }
    guide.push_str("~~~\n");
    let repo = fixture(OLD, NEW, &guide);
    let text = resolve(
        &repo,
        &observed_request(observe(ENTRY, NEW), observe(GUIDE, &guide)),
    )
    .unwrap();
    assert!(text.contains("Declared at the tag"));
    assert!(text.contains("Unknown7"));
    assert!(!text.contains("Unknown8"));
    assert!(text.contains("Additional unmatched guide flags omitted."));
}

#[test]
fn ordinary_prompt_extraction_keeps_tutorial_inert() {
    let prompt = "Write a tutorial for v2.1.0.";
    assert!(extract_prompt(prompt).1.tutorial_release().is_none());
    use airk_core::agent_assist::hook::{PromptDetector, extract_prompt_with_detectors};
    let clues = extract_prompt_with_detectors(prompt, &[PromptDetector::Tutorial]).1;
    assert_eq!(clues.tutorial_release(), Some(TAG));
}

#[test]
fn tutorial_avoids_claiming_a_possible_abbreviation_is_absent() {
    let kind = Parser::PowerShell;
    let stop = AtomicBool::new(false);
    let scan = ScanBudget::new(StopToken::new(&stop, None), LIMITS);
    let tag = kind.read("param([string]\x24OutputFormat)", &scan).unwrap();
    assert!(!kind.excludes_name(&tag, "-Output"));
    assert!(!kind.excludes_name(&tag, "-Verbose"));
    assert!(kind.excludes_name(&tag, "-Report"));
}

#[test]
fn tutorial_refuses_sensitive_or_dynamic_declarations() {
    let stop = AtomicBool::new(false);
    let scan = ScanBudget::new(StopToken::new(&stop, None), LIMITS);
    for text in [
        "param([string]\x24SecretCanary)",
        "param([Alias('ClientSecret')][switch]\x24VerboseMode)",
        "param([switch]\x24Local)\ndynamicparam { }",
        "function child { param([switch]\x24Local) }",
        "param([ValidateSet('text')][string]\x24Format)",
        "param([switch]\x24Local,[switch]\x24LOCAL)",
    ] {
        assert!(Parser::PowerShell.read(text, &scan).is_none(), "{text}");
    }
}

#[test]
fn tutorial_extracts_closed_clap_argparse_and_getopts_declarations() {
    let stop = AtomicBool::new(false);
    let scan = ScanBudget::new(StopToken::new(&stop, None), LIMITS);
    let shapes = [
        (
            Parser::Clap,
            "use clap::{Parser, Subcommand};\n#[derive(Parser)]\n#[command]\nstruct Args {\n    #[arg(long)]\n    output_path: String,\n    #[command(subcommand)]\n    job: Job,\n}\n#[derive(Subcommand)]\nenum Job {\n    #[command]\n    Verify,\n}\nfn main() { Args::parse(); }\n",
            vec![("--output-path", 6), ("verify", 13)],
        ),
        (
            Parser::Argparse,
            "import argparse\np = argparse.ArgumentParser()\np.add_argument('--output-path')\nargs = p.parse_args()\n",
            vec![("--output-path", 3)],
        ),
        (
            Parser::Getopts,
            "#!/bin/sh\nwhile getopts 'ab:' opt; do\n    :\ndone\n",
            vec![("-a", 2), ("-b", 2)],
        ),
    ];
    for (kind, text, expected) in shapes {
        let actual = kind.read(text, &scan).unwrap();
        assert_eq!(
            actual
                .values()
                .map(|arg| (arg.name.as_str(), arg.line))
                .collect::<Vec<_>>(),
            expected,
        );
    }
    for (kind, text) in [
        (
            Parser::Clap,
            "#[derive(Parser)]\nstruct Args { #[arg(long = \"custom\")] value: String }",
        ),
        (
            Parser::Argparse,
            "import argparse\np = argparse.ArgumentParser()\nif ready:\n    p.add_argument('--maybe')\np.parse_args()\n",
        ),
        (
            Parser::Getopts,
            "while getopts \"\x24OPTIONS\" opt; do\n    :\ndone\n",
        ),
    ] {
        assert!(kind.read(text, &scan).is_none(), "{text}");
    }
}
