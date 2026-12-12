// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::agent_assist::{
    hook::{
        HookClient, PromptDetector, extract_prompt, extract_prompt_with_detectors, line_sha256,
    },
    session::{Policy, PromptFinish, PromptUpdate, TaskBoundary, TaskInstall},
    tools::FindReply,
};
use std::fs;

const TEST: &str = "src/tests/Garden/GardenTests.cs";
const PROJECT: &str = "src/tests/Garden/Garden.csproj";
const DOC: &str = "docs/issues.md";
const ISSUE: &str = "Output was \x60Garden.Record[]\x60 ([#27](issue)).\n";
const CI: &str = ".github/workflows/verify.yml";
const SOURCE: &str = r#"using Xunit;
namespace Garden.Tests;
public class IssueTests
{
    [Fact]
    public void Issue27_FormatsLines()
    {
        var output = new StringWriter();
        try
        {
            var copy = new Reporter(Output.ConsoleOnly, 8192);
            copy.Append("plum", 17);
        }
        finally { Console.SetOut(original); }
        Assert.Contains("Formatted line", output.ToString());
        Assert.DoesNotContain("Garden.Record[]", output.ToString());
    }

    [Fact]
    public void Issue270_Unrelated()
    {
        Assert.True(true);
    }
}
"#;
const CONFIG: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
    <PropertyGroup Condition=" '$(OS)' != 'Windows_NT' ">
        <TargetFrameworks>net10.0</TargetFrameworks>
    </PropertyGroup>
    <PropertyGroup Condition=" '$(OS)' == 'Windows_NT' ">
        <TargetFrameworks>net10.0;net48</TargetFrameworks>
    </PropertyGroup>
</Project>
"#;
const WORKFLOW: &str = r#"defaults:
  run:
    working-directory: src
jobs:
  prepare:
    runs-on: ubuntu-latest
    steps:
    - name: Unit tests
      run: >
        dotnet test tests/Garden/Garden.csproj
        --no-build -f net10.0 --verbosity normal
    - name: Different project
      run: dotnet test tests/Other/Other.csproj -f net10.0
  cross:
    runs-on: ${{ matrix.os }}
    strategy:
      matrix:
        os: [windows-latest, ubuntu-latest]
    steps:
    - name: Suite
      run: dotnet test tests/Garden/Garden.csproj -f net10.0
"#;

fn write(root: &Path, path: &str, text: &str) {
    let target = root.join(path);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(target, text).unwrap();
}

fn observed(path: &str, text: &str, first: u32, last: u32) -> Observation {
    let sha = text
        .lines()
        .skip((first - 1) as usize)
        .take((last - first + 1) as usize)
        .map(line_sha256)
        .collect();
    Observation {
        path: path.into(),
        first_line: Some(first),
        last_line: Some(last),
        line_sha256: sha,
    }
}

fn fixture() -> tempfile::TempDir {
    let exe = std::env::current_exe().unwrap();
    let temp = tempfile::tempdir_in(exe.parent().unwrap()).unwrap();
    for (path, text) in [
        (TEST, SOURCE),
        (PROJECT, CONFIG),
        (CI, WORKFLOW),
        (DOC, ISSUE),
    ] {
        write(temp.path(), path, text);
    }
    temp
}

const WORDING: Wording = Wording {
    full: false,
    prefix: false,
    wiki: false,
    max_bytes: 1600,
};

fn with_scan<T>(run: impl FnOnce(&ScanBudget<'_>) -> T) -> T {
    use super::super::budget::StopToken;
    let stop = std::sync::atomic::AtomicBool::new(false);
    let scan = ScanBudget::new(StopToken::new(&stop, None), SCAN_LIMITS);
    run(&scan)
}

fn resolve(
    root: &Path,
    anchor: &Observation,
    selector: &str,
    test: Option<&str>,
    workflows: &[&str],
) -> Option<String> {
    let paths = CandidatePaths {
        test: test.map(str::to_owned),
        workflows: workflows.iter().map(|path| (*path).to_owned()).collect(),
    };
    with_scan(|scan| {
        prepare(root, anchor, selector, &paths, scan, WORDING, |_| {
            Some(Delivery::default())
        })
        .map(|(fact, _)| fact.into_text())
    })
}

#[test]
fn repro_binds_the_recipe_and_keeps_static_evidence_unexecuted() {
    let repo = fixture();
    let read = observed(TEST, SOURCE, 5, 16);
    let text = resolve(repo.path(), &read, "Garden.Record[]", None, &[CI]).unwrap();
    for fact in [
        "Garden.Tests.IssueTests.Issue27_FormatsLines at \x60src/tests/Garden/GardenTests.cs\x60:6",
        "Input new StringWriter at \x60src/tests/Garden/GardenTests.cs\x60:8",
        "Input Output.ConsoleOnly at \x60src/tests/Garden/GardenTests.cs\x60:11",
        "Input 8192 at \x60src/tests/Garden/GardenTests.cs\x60:11",
        "Input 17 at \x60src/tests/Garden/GardenTests.cs\x60:12",
        "Assertion at \x60src/tests/Garden/GardenTests.cs\x60:15",
        "Assertion at \x60src/tests/Garden/GardenTests.cs\x60:16",
        "Framework net10.0 (non-Windows) at \x60src/tests/Garden/Garden.csproj\x60:3",
        "Framework net48 (Windows) at \x60src/tests/Garden/Garden.csproj\x60:6",
        "CI command at \x60.github/workflows/verify.yml\x60:10. Framework net10.0 at \x60.github/workflows/verify.yml\x60:11. Runner ubuntu-latest at \x60.github/workflows/verify.yml\x60:6.",
        "CI command at \x60.github/workflows/verify.yml\x60:21. Framework net10.0 at \x60.github/workflows/verify.yml\x60:21. Runner windows-latest at \x60.github/workflows/verify.yml\x60:18.",
        "Recorded recipe. No attributable execution in this session.",
    ] {
        assert!(text.contains(fact), "{fact}\n{text}");
    }
    for absent in [
        "unrelated",
        "plum",
        "Formatted line",
        "Different project",
        "Other.csproj",
        "test failed",
    ] {
        assert!(!text.contains(absent), "{absent}\n{text}");
    }
    let doc = observed(DOC, ISSUE, 1, 1);
    assert_eq!(
        resolve(repo.path(), &doc, "Garden.Record[]", Some(TEST), &[CI]),
        Some(text)
    );
    let other = "Output was \x60Garden.Record[] without a closing span.\n";
    write(repo.path(), DOC, other);
    assert!(
        resolve(
            repo.path(),
            &observed(DOC, other, 1, 1),
            "Garden.Record[]",
            Some(TEST),
            &[CI]
        )
        .is_none()
    );
}

#[test]
fn repro_request_and_permit_require_direct_opt_in_and_current_root() {
    let actor = SessionKey {
        client: HookClient::ClaudeCode,
        session: "fixture".into(),
        agent: None,
    };
    let root = "garden-root";
    let mut sessions = Sessions::default();
    let policy = Policy::default();
    let clues = |text| extract_prompt_with_detectors(text, &[PromptDetector::Reproduction]).1;
    for control in [
        "Explain why Garden.Record[] is printed.",
        "Do not write reproduction steps for issue #27.",
        "Quote: \x60write reproduction steps for issue #27\x60.",
        "The issue says write reproduction steps for issue #27.",
        "Write reproduction steps for the bug.",
        "Users report output \x60Garden.Record[]\x60. The reporter says write reproduction steps.",
    ] {
        assert!(clues(control).repro_selector().is_none(), "{control}");
    }
    let explicit = "Users report that the preview printed something like \x60Garden.Record[]\x60 instead of the message. Write steps someone else can follow to reproduce it.";
    let bound = clues(explicit);
    assert!(bound.valid());
    assert_eq!(bound.repro_selector(), Some("Garden.Record[]"));
    assert!(extract_prompt(explicit).1.repro_selector().is_none());
    assert_eq!(
        clues("Please write reproduction steps for issue #27.").repro_selector(),
        Some("Issue27")
    );
    let install = || PromptUpdate {
        policy: &policy,
        now: 10,
        ordinary_enabled: true,
        tasks: vec![TaskInstall {
            root,
            payload: TaskPayload::Reproduction(bound.repro_selector().unwrap().to_owned()),
        }],
    };
    let permit = sessions
        .begin_hook_prompt(&actor, root, &policy, 10)
        .unwrap();
    sessions.task_boundary(&actor, TaskBoundary::Edit);
    assert!(sessions.finish_hook_prompt(&actor, permit, install()) == PromptFinish::Ordinary);
    let old = sessions.ticket(&actor).unwrap();
    assert!(request(true, &sessions, &actor, root, &old).is_none());

    let permit = sessions
        .begin_hook_prompt(&actor, root, &policy, 10)
        .unwrap();
    assert!(sessions.finish_hook_prompt(&actor, permit, install()) == PromptFinish::Tasks);
    let ticket = sessions.ticket(&actor).unwrap();
    assert_eq!(
        request(true, &sessions, &actor, root, &ticket).unwrap().1,
        "Garden.Record[]"
    );
    assert!(request(false, &sessions, &actor, root, &ticket).is_none());
    assert!(request(true, &sessions, &actor, "other-root", &ticket).is_none());
    assert!(request(true, &sessions, &actor, root, &old).is_none());
    sessions.task_boundary(&actor, TaskBoundary::Edit);
    assert!(request(true, &sessions, &actor, root, &ticket).is_none());
}

#[test]
fn reproduction_selector_must_be_a_live_issue_or_literal_operand() {
    let lines = [1, 2, 3, 4, 5].into_iter().collect();
    with_scan(|scan| {
        assert!(
            document_selector(
                "<!-- Output was \x60Garden.Record[]\x60 (#27). -->\n",
                &lines,
                "Garden.Record[]",
                scan
            )
            .is_none()
        );
        assert!(document_selector("~~~\nFailure #27\n~~~\n", &lines, "Issue27", scan).is_none());
        assert_eq!(
            document_selector(ISSUE, &lines, "Garden.Record[]", scan).as_deref(),
            Some("Issue27")
        );
    });
}

#[test]
fn repro_refuses_stale_unmatched_and_over_bound_evidence() {
    let repo = fixture();
    let read = observed(TEST, SOURCE, 5, 16);
    assert!(resolve(repo.path(), &read, "Issue2", None, &[CI]).is_none());
    assert!(resolve(repo.path(), &read, "Unknown.Value[]", None, &[CI]).is_none());
    assert!(resolve(repo.path(), &read, "Issue27", None, &[CI; 4]).is_none());
    let rewritten = SOURCE.replace("8192", "4096");
    write(repo.path(), TEST, &rewritten);
    assert!(resolve(repo.path(), &read, "Issue27", None, &[CI]).is_none());
    let over = "#".repeat(MAX_SOURCE) + SOURCE;
    write(repo.path(), TEST, &over);
    assert!(
        resolve(
            repo.path(),
            &observed(TEST, &over, 5, 16),
            "Issue27",
            None,
            &[CI]
        )
        .is_none()
    );
}

#[test]
fn incomplete_search_cannot_nominate_a_unique_test() {
    use airk_core::agent_assist::{
        FileRole,
        tools::{FindResult, LimitReached, Live},
    };

    let good = FindReply {
        schema: FIND_SCHEMA.into(),
        query: "Issue27".into(),
        kind: Some(FindKind::Text),
        revision: "airk-r1:fixture".into(),
        outcome: Outcome::Found,
        results: vec![FindResult {
            path: TEST.into(),
            line: 6,
            kind: FindKind::Text,
            role: FileRole::Test,
            name: None,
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
    let paths = |reply: &FindReply| {
        let result = json!({"content": [{
            "type": "text",
            "text": serde_json::to_string(reply).unwrap()
        }]});
        with_scan(|scan| {
            candidates(
                &ControlResponse::ToolResult { result },
                Search::Test,
                "Issue27",
                scan,
            )
        })
    };
    assert_eq!(paths(&good).unwrap(), [TEST]);
    for reply in [
        FindReply {
            outcome: Outcome::NotIndexed,
            results: Vec::new(),
            total: 0,
            ..good.clone()
        },
        FindReply {
            limit_reached: Some(LimitReached::Time),
            ..good.clone()
        },
        FindReply {
            limit_reached: Some(LimitReached::Size),
            ..good.clone()
        },
        FindReply {
            dropped: 1,
            ..good.clone()
        },
        FindReply {
            total: 2,
            ..good.clone()
        },
        FindReply {
            total: 0,
            ..good.clone()
        },
        FindReply {
            outcome: Outcome::NothingFound,
            ..good.clone()
        },
        FindReply {
            results: vec![good.results[0].clone(); 16],
            total: 16,
            ..good
        },
    ] {
        assert!(paths(&reply).is_none(), "{reply:?}");
    }
}

#[test]
fn repro_cites_guards_and_the_verified_cargo_target() {
    let root = fixture();
    let cargo_test = "#[cfg(windows)]\n#[test]\nfn opens_report() {\n    let x = Reporter::new(42);\n    assert_eq!(x.number(), 42);\n}\n";
    write(root.path(), "core/tests/report.rs", cargo_test);
    write(
        root.path(),
        "core/Cargo.toml",
        "[package]\nname = \"garden-core\"\nversion = \"0.1.0\"\n",
    );
    let text = resolve(
        root.path(),
        &observed("core/tests/report.rs", cargo_test, 1, 6),
        "opens_report",
        None,
        &[],
    )
    .unwrap();
    assert!(text.contains("Guard windows at \x60core/tests/report.rs\x60:1"));
    assert!(text.contains("Cargo package garden-core in \x60core/Cargo.toml\x60, target report."));
    assert!(text.contains("No attributable execution in this session"));
}

#[test]
fn workflow_conditions_filters_and_matrix_exclusions_suppress_ci_claims() {
    const SIMPLE: &str = "jobs:\n  verify:\n    runs-on: ubuntu-latest\n    steps:\n    - name: Test\n      run: dotnet test src/tests/Garden/Garden.csproj -f net10.0\n";
    let repo = fixture();
    let read = observed(TEST, SOURCE, 5, 16);
    write(repo.path(), CI, SIMPLE);
    assert!(
        resolve(repo.path(), &read, "Issue27", None, &[CI])
            .unwrap()
            .contains("CI command at")
    );
    for body in [
        SIMPLE.replace("      run:", "      if: false\n      run:"),
        SIMPLE.replace("      run:", "      continue-on-error: true\n      run:"),
        SIMPLE.replace("-f net10.0", "-f net10.0 --filter Category=Slow"),
        SIMPLE.replace("-f net10.0", "-f net10.0 --skip Issue27"),
        WORKFLOW.replace(
            "        os:",
            "        exclude:\n        - os: windows-latest\n        os:",
        ),
        WORKFLOW.replace("working-directory: src", "working-directory: sibling"),
    ] {
        write(repo.path(), CI, &body);
        assert!(
            !resolve(repo.path(), &read, "Issue27", None, &[CI])
                .unwrap()
                .contains("CI command at"),
            "{body}"
        );
    }
}

#[test]
fn repro_keeps_credentials_and_unnecessary_command_values_out_of_output() {
    let repo = fixture();
    let canary = "private-bearer-CANARY-290";
    let numeric_canary = "5280019281765432";
    let source = SOURCE
        .replace("\"plum\"", &format!("{canary:?}"))
        .replace("8192", numeric_canary);
    write(repo.path(), TEST, &source);
    let text = resolve(
        repo.path(),
        &observed(TEST, &source, 5, 16),
        "Issue27",
        None,
        &[CI],
    )
    .unwrap();
    assert!(!text.contains(canary));
    assert!(!text.contains(numeric_canary));
    assert!(!text.contains("dotnet test"));
}

#[test]
fn hidden_issue_operands_do_not_nominate_a_recipe() {
    let seen = BTreeSet::from([1, 2]);
    with_scan(|scan| {
        let hidden = "Report <!-- `Garden.Record[]` #27 -->\n<pre>#27</pre>";
        assert_eq!(
            document_selector(hidden, &seen, "Garden.Record[]", scan),
            None
        );
        assert_eq!(document_selector(hidden, &seen, "Issue27", scan), None);
        let split = "Report `Garden.Record[]` <!-- hidden --> (#27).\n";
        assert_eq!(
            document_selector(split, &seen, "Garden.Record[]", scan),
            None
        );
        let live = "Report `Garden.Record[]` (#27).\n";
        assert_eq!(
            document_selector(live, &seen, "Garden.Record[]", scan).as_deref(),
            Some("Issue27"),
        );
    });
}

#[test]
fn a_workflow_comment_or_unrelated_key_cannot_supply_a_runner_or_command() {
    let repo = fixture();
    let read = observed(TEST, SOURCE, 5, 16);
    let body = concat!(
        "jobs:\n",
        "  verify:\n",
        "    # runs-on: ubuntu-latest\n",
        "    steps:\n",
        "    - name: Check\n",
        "      # run: dotnet test src/tests/Garden/Garden.csproj -f net10.0\n",
        "      with:\n",
        "        run: dotnet test src/tests/Garden/Garden.csproj -f net10.0\n",
    );
    write(repo.path(), CI, body);
    let answer = resolve(repo.path(), &read, "Issue27", None, &[CI]).unwrap();
    assert!(!answer.contains("CI command at"), "{answer}");
    assert!(!answer.contains("ubuntu-latest"), "{answer}");
    assert!(
        answer.contains("No attributable execution in this session."),
        "{answer}"
    );
}

#[test]
fn csharp_scope_and_guard_walks_spend_the_same_scan_budget() {
    use super::super::budget::{Stop, StopToken};
    use std::fmt::Write;

    let mut source = String::from("namespace Garden;\npublic class Cases {\n");
    for i in 0..64 {
        writeln!(&mut source, "    private const int Padding{i} = 0;").unwrap();
    }
    source.push_str(
        "    [Fact]\n    public void Issue27_Replays() {\n        Assert.Equal(1, 1);\n    }\n}\n",
    );
    with_scan(|scan| {
        let test = source::locate(&source, "Issue27", false, None, scan).unwrap();
        assert_eq!(test.name, "Garden.Cases.Issue27_Replays");
    });
    let stop = std::sync::atomic::AtomicBool::new(false);
    let scan = ScanBudget::new(
        StopToken::new(&stop, None),
        ScanLimits {
            matches: 750,
            bytes: MAX_SOURCE,
        },
    );
    // A 450-token prefix and the test fit once. Repeated walks still spend
    // the same budget and must decline when they cannot verify the scope.
    assert!(source::locate(&source, "Issue27", false, None, &scan).is_none());
    assert_eq!(scan.charge_matches(0), Err(Stop::Limit));
}

#[test]
fn repro_declines_cfg_on_a_public_rust_module() {
    let text = "#[cfg(any())]\npub mod dead {\n    #[test]\n    fn prints_empty_record() {\n        let record = String::new();\n        assert_eq!(record.lines().count(), 0);\n    }\n}\n";
    with_scan(|scan| {
        assert!(source::locate(text, "prints_empty_record", true, None, scan).is_none());
    });
}

#[test]
fn repro_declines_a_rust_target_with_an_inner_cfg() {
    let text = "#![cfg(any())]\n#[test]\nfn prints_empty_record() {\n    let record = String::new();\n    assert_eq!(record.lines().count(), 0);\n}\n";
    with_scan(|scan| {
        assert!(source::locate(text, "prints_empty_record", true, None, scan).is_none());
    });
}

#[test]
fn repro_declines_conditional_setup_or_assertions() {
    for body in [
        "#[cfg(any())] assert_eq!(record.lines().count(), 0);",
        "if cfg!(any()) { assert_eq!(record.lines().count(), 0); }",
    ] {
        let text =
            format!("#[test]\nfn prints_empty_record() {{ let record = String::new(); {body} }}");
        with_scan(|scan| {
            assert!(source::locate(&text, "prints_empty_record", true, None, scan).is_none());
        });
    }
    let csharp = "#if false\npublic class Cases {\n    [Fact]\n    public void PrintsEmptyRecord() { Assert.Equal(0, 0); }\n}\n#endif\n";
    with_scan(|scan| {
        assert!(source::locate(csharp, "PrintsEmptyRecord", false, None, scan).is_none());
    });
}

#[test]
fn repro_refuses_unquoted_path_qualified_cfg() {
    let source = "#[test]\nfn prints_empty_record() {\n    let record = String::new();\n    assert_eq!(record.lines().count(), 0);\n}\n";
    let inner = format!("#![core::prelude::v1::cfg(any())]\n{source}");
    let module = format!("#[core::prelude::v1::cfg(any())]\npub mod hidden {{\n{source}\n}}");
    let body = source.replace(
        "    assert_eq!",
        "    #[core::prelude::v1::cfg_attr(unix, cfg(any()))]\n    assert_eq!",
    );
    with_scan(|scan| {
        assert!(source::locate(source, "prints_empty_record", true, None, scan).is_some());
    });
    for text in [inner, module, body] {
        with_scan(|scan| {
            assert!(
                source::locate(&text, "prints_empty_record", true, None, scan).is_none(),
                "{text}"
            );
        });
    }
}

#[test]
fn repro_refuses_conditional_control_flow_inside_csharp_test_body() {
    let text = r#"public class Cases {
    [Fact]
    public void PrintsEmptyRecord() {
        var record = new EmptyRecord();
#if WINDOWS
        return;
#endif
        Assert.Equal(0, record.Count);
    }
}
"#;
    with_scan(|scan| {
        assert!(source::locate(text, "PrintsEmptyRecord", false, None, scan).is_none());
    });
    let live = text.replace("#if WINDOWS\n        return;\n#endif\n", "");
    with_scan(|scan| {
        assert!(source::locate(&live, "PrintsEmptyRecord", false, None, scan).is_some());
    });
    let comment = live.replace(
        "        Assert.Equal",
        "/*\n#if WINDOWS\n#endif\n*/\n        Assert.Equal",
    );
    with_scan(|scan| {
        assert!(source::locate(&comment, "PrintsEmptyRecord", false, None, scan).is_some());
    });
}

#[test]
fn repro_refuses_shadowed_rust_test_attributes() {
    let test = "#[test]\nfn prints_empty_record() { assert_eq!(0, 0); }\n";
    for shadow in [
        "use my_noop::test;",
        "use my_noop::noop as test;",
        "use my_noop::*;",
        "macro_rules! test { ($($tokens:tt)*) => {}; }",
    ] {
        let text = format!("{shadow}\n{test}");
        with_scan(|scan| {
            assert!(
                source::locate(&text, "prints_empty_record", true, None, scan).is_none(),
                "{shadow}"
            );
        });
    }
}

#[test]
fn repro_refuses_shadowed_csharp_fact_attributes() {
    let test = "public class Cases {\n[Fact]\npublic void PrintsEmptyRecord() { Assert.Equal(0, 0); }\n}\n";
    for shadow in [
        "using Fact = MyNoop.Fact;",
        "using static MyNoop.TestAttributes;",
        "public class FactAttribute : System.Attribute {}",
        "public class @Fact : System.Attribute {}",
    ] {
        let text = format!("{shadow}\n{test}");
        with_scan(|scan| {
            assert!(
                source::locate(&text, "PrintsEmptyRecord", false, None, scan).is_none(),
                "{shadow}"
            );
        });
    }
}
