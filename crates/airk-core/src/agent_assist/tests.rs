// SPDX-License-Identifier: Apache-2.0
use super::test_catalog::{self, expand, role, stem_and_extension};
use super::{CommandTrust, FileRole};
use std::collections::BTreeMap;

#[test]
fn the_compiled_catalog_loads_and_gives_each_language_one_entry() {
    let catalog = test_catalog::catalog();
    assert_eq!(catalog.schema, "airk.test-catalog/1");
    assert_eq!(catalog.entry_for("csharp").unwrap().id, "dotnet");
    assert_eq!(catalog.entry_for("fsharp").unwrap().id, "dotnet");
    assert_eq!(catalog.entry_for("rust").unwrap().id, "rust");
    assert_eq!(catalog.entry_for("python").unwrap().id, "python");
    assert_eq!(catalog.entry_for("typescript").unwrap().id, "javascript");
    assert_eq!(catalog.entry_for("go").unwrap().id, "go");
    assert_eq!(catalog.entry_for("json").unwrap().id, "build-config");
    assert!(catalog.entry_for("json").unwrap().none.is_some());
    assert!(catalog.entry_for("no-such-language").is_none());
}

#[test]
fn test_files_are_recognized_by_each_ecosystems_layout() {
    let cases = [
        ("tests/App.Tests/WidgetTests.cs", "csharp", FileRole::Test),
        ("src/App/Widget.cs", "csharp", FileRole::Source),
        ("clients/python/tests/test_sse.py", "python", FileRole::Test),
        ("pkg/sse_test.py", "python", FileRole::Test),
        ("src/munarium_client/_sse.py", "python", FileRole::Source),
        ("server/src/core/tests/money.rs", "rust", FileRole::Test),
        ("server/src/core/src/money.rs", "rust", FileRole::Source),
        ("cmd/server/main_test.go", "go", FileRole::Test),
        ("cmd/server/main.go", "go", FileRole::Source),
        ("web/src/app.spec.ts", "typescript", FileRole::Test),
        ("web/src/app.ts", "typescript", FileRole::Source),
        ("src/test/java/io/x/ClientTest.java", "java", FileRole::Test),
        ("lib/widget_spec.rb", "ruby", FileRole::Test),
        ("t/basic.t", "perl", FileRole::Test),
        ("README.md", "markdown", FileRole::Document),
        ("Cargo.toml", "toml", FileRole::Configuration),
        ("src/App/App.csproj", "msbuild", FileRole::Build),
    ];
    for (path, language, expected) in cases {
        assert_eq!(role(path, language), expected, "{path}");
    }
}

#[test]
fn pairing_follows_the_language_convention_only() {
    let catalog = test_catalog::catalog();
    let dotnet = catalog.entry_for("csharp").unwrap();
    assert!(dotnet.pairs("WidgetTests", "Widget"));
    assert!(!dotnet.pairs("test_widget", "widget"));
    let python = catalog.entry_for("python").unwrap();
    assert!(python.pairs("test_sse", "sse"));
    assert!(python.pairs("sse_test", "sse"));
    assert!(!python.pairs("test_sse", ""));
    assert_eq!(stem_and_extension("a/b/test_sse.py"), ("test_sse", ".py"));
    assert_eq!(stem_and_extension("a/.gitignore"), (".gitignore", ""));
}

#[test]
fn frameworks_and_project_files_are_recognized_from_text_and_names() {
    let catalog = test_catalog::catalog();
    let dotnet = catalog.entry_for("csharp").unwrap();
    assert_eq!(
        dotnet
            .framework_in("using Xunit;\n[Fact] public void A() {}")
            .unwrap()
            .id,
        "xunit"
    );
    assert_eq!(
        dotnet
            .framework_in("[TestMethod] public void A() {}")
            .unwrap()
            .id,
        "mstest"
    );
    assert!(dotnet.framework_in("public void A() {}").is_none());
    assert!(dotnet.is_project_file("tests/App.Tests/App.Tests.csproj"));
    assert!(!dotnet.is_project_file("tests/App.Tests/csproj"));
    let rust = catalog.entry_for("rust").unwrap();
    assert!(rust.is_project_file("server/src/core/Cargo.toml"));
    assert_eq!(rust.trust(), CommandTrust::Verified);
}

#[test]
fn a_command_is_given_only_when_every_placeholder_has_a_value() {
    let catalog = test_catalog::catalog();
    let commands = catalog
        .entry_for("csharp")
        .unwrap()
        .commands
        .as_ref()
        .unwrap();
    let mut values = BTreeMap::new();
    values.insert("project", "tests/App.Tests/App.Tests.csproj".to_owned());
    assert_eq!(expand(commands.class.as_ref().unwrap(), &values), None);
    values.insert("class", "WidgetTests".to_owned());
    assert_eq!(
        expand(commands.class.as_ref().unwrap(), &values).unwrap(),
        "dotnet test tests/App.Tests/App.Tests.csproj --filter FullyQualifiedName~WidgetTests"
    );
}

#[test]
fn a_malformed_catalog_is_refused() {
    let two = r#"{"schema":"airk.test-catalog/1","entries":[{"id":"a","languages":["x"],"none":"n"},{"id":"b","languages":["x"],"none":"n"}]}"#;
    assert!(
        test_catalog::parse(two)
            .unwrap_err()
            .to_string()
            .contains("two catalog entries")
    );
    let unknown = r#"{"schema":"airk.test-catalog/1","entries":[{"id":"a","languages":["x"],"frameworks":[],
        "test_paths":{"segments":[],"name_suffixes":[],"name_prefixes":[],"extensions":[]},"pairing":[],
        "commands":{"all":"run {nonsense}","file":null,"class":null,"test":null},"verification":"catalog"}]}"#;
    assert!(
        test_catalog::parse(unknown)
            .unwrap_err()
            .to_string()
            .contains("unknown placeholder")
    );
    let contradictory = r#"{"schema":"airk.test-catalog/1","entries":[{"id":"a","languages":["x"],"none":"n","pairing":[],
        "commands":{"all":"run","file":null,"class":null,"test":null}}]}"#;
    assert!(test_catalog::parse(contradictory).is_err());
}

mod hook_session_locate {
    use crate::agent_assist::hook::{
        HOOK_SCHEMA, HookClient, HookEvent, HookEventKind, StartSource, ToolKind,
    };
    use crate::agent_assist::locate::{IndexRoot, locate, main_checkout, normalize, silenced};
    use crate::agent_assist::session::{Decision, PersistedSessions, Policy, SessionKey, Sessions};

    fn key(agent: Option<&str>) -> SessionKey {
        SessionKey {
            client: HookClient::ClaudeCode,
            session: "s-1".into(),
            agent: agent.map(Into::into),
        }
    }

    #[cfg(windows)]
    #[test]
    fn failure_link_observations_and_tickets_match_equivalent_windows_paths() {
        let key = key(None);
        let policy = Policy::default();
        let mut sessions = Sessions::default();
        sessions.observe(&policy, &key, r"C:\Checkout", 1);
        let first = sessions.ticket(&key).unwrap();
        sessions.observe(&policy, &key, "c:/CHECKOUT/", 2);
        assert_eq!(sessions.ticket(&key).unwrap(), first);

        for (path, line, text) in [("src/Example.rs", 2, "b"), ("SRC/example.RS", 3, "c")] {
            sessions.note_observation(
                &policy,
                &key,
                r"C:\Checkout",
                crate::agent_assist::hook::Observation {
                    path: path.into(),
                    first_line: Some(line),
                    last_line: Some(line),
                    line_sha256: vec![crate::agent_assist::hook::line_sha256(text)],
                },
            );
        }
        assert!(sessions.observed_live_range(
            &key,
            "c:/checkout",
            "src/example.rs",
            2,
            3,
            "a\nb\nc"
        ));
        assert!(!sessions.observed_live_range(&key, "c:/other", "src/example.rs", 2, 3, "a\nb\nc"));
        sessions.forget_edited_ranges("C:/checkout", &["Src/example.rs".into()]);
        assert!(!sessions.observed_live_range(
            &key,
            "c:/checkout",
            "src/example.rs",
            2,
            3,
            "a\nb\nc"
        ));
    }

    #[test]
    fn observed_ranges_require_matching_live_lines_and_are_transient_and_bounded() {
        use crate::agent_assist::hook::Observation;
        let policy = Policy {
            max_paths: 2,
            ..Policy::default()
        };
        let session = key(None);
        let mut state = Sessions::default();
        state.observe(&policy, &session, "root", 1);
        let digest = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let row = |line: u32| Observation {
            path: "a.cs".into(),
            first_line: Some(line),
            last_line: Some(line),
            line_sha256: vec![digest.into()],
        };
        for line in [2, 3, 4] {
            state.note_observation(&policy, &session, "root", row(line));
        }
        assert!(state.observed_live_range(&session, "root", "a.cs", 2, 3, "first\r\nabc\r\nabc"));
        assert!(!state.observed_live_range(&session, "root", "a.cs", 2, 3, "first\nabc\nchanged"));
        assert!(!state.observed_live_range(&session, "root", "a.cs", 3, 4, "first\nabc\nabc\nabc"));
        assert!(!state.observed_live_range(&session, "other", "a.cs", 2, 2, "first\nabc"));
        assert!(!state.observed_path(&key(Some("child")), "root", "a.cs"));
        assert!(
            !serde_json::to_string(&state.persisted())
                .unwrap()
                .contains(digest)
        );
        state.forget_edited_ranges("root", &["a.cs".into()]);
        assert!(!state.observed_path(&session, "root", "a.cs"));
        state.note_observation(&policy, &session, "root", row(2));
        state.forget_observations(&session);
        assert!(!state.observed_path(&session, "root", "a.cs"));
        state.supplied_batch(&policy, &session, &["one".into(), "two".into()], 2);
        assert_eq!(state.get(&session).unwrap().session_additions, 1);
        assert!(state.was_supplied(&session, "two"));
    }

    #[test]
    fn a_fact_is_supplied_once_and_again_only_after_a_compaction() {
        let policy = Policy::default();
        let mut sessions = Sessions::default();
        sessions.observe(&policy, &key(None), "D:/w", 100);
        assert_eq!(
            sessions.decide(&policy, &key(None), "tests:a.cs"),
            Decision::Supply
        );
        sessions.supplied(&policy, &key(None), "tests:a.cs", 101);
        assert_eq!(
            sessions.decide(&policy, &key(None), "tests:a.cs"),
            Decision::AlreadySupplied
        );
        // A sub-agent has its own record: the parent's fact may still be given to it.
        sessions.observe(&policy, &key(Some("agent-7")), "D:/w", 102);
        assert_eq!(
            sessions.decide(&policy, &key(Some("agent-7")), "tests:a.cs"),
            Decision::Supply
        );
        sessions.compacting(&key(None));
        assert_eq!(
            sessions.decide(&policy, &key(None), "tests:a.cs"),
            Decision::Supply
        );
        sessions.supplied(&policy, &key(None), "tests:a.cs", 103);
        assert_eq!(
            sessions.decide(&policy, &key(None), "tests:a.cs"),
            Decision::AlreadySupplied
        );
    }

    #[test]
    fn budgets_stop_additions_until_the_next_prompt() {
        let policy = Policy {
            request_budget: 2,
            session_budget: 3,
            ..Policy::default()
        };
        let mut sessions = Sessions::default();
        sessions.observe(&policy, &key(None), "D:/w", 0);
        for fact in ["a", "b"] {
            assert_eq!(sessions.decide(&policy, &key(None), fact), Decision::Supply);
            sessions.supplied(&policy, &key(None), fact, 1);
        }
        assert_eq!(
            sessions.decide(&policy, &key(None), "c"),
            Decision::BudgetSpent
        );
        sessions.prompt(&key(None));
        assert_eq!(sessions.decide(&policy, &key(None), "c"), Decision::Supply);
        sessions.supplied(&policy, &key(None), "c", 2);
        sessions.prompt(&key(None));
        assert_eq!(
            sessions.decide(&policy, &key(None), "d"),
            Decision::BudgetSpent,
            "the session budget is spent"
        );
    }

    #[test]
    fn working_state_ends_after_an_hour_and_the_record_after_a_day() {
        let policy = Policy::default();
        let mut sessions = Sessions::default();
        sessions.observe(&policy, &key(None), "D:/w", 1_000);
        sessions.note_paths(&policy, &key(None), &["src/a.cs".into()], &[]);
        sessions.supplied(&policy, &key(None), "map", 1_000);
        assert!(sessions.has_read(&key(None), "src/a.cs"));
        sessions.prune(&policy, 1_000 + 3_599);
        assert!(sessions.has_read(&key(None), "src/a.cs"));
        sessions.prune(&policy, 1_000 + 3_600);
        assert!(!sessions.has_read(&key(None), "src/a.cs"));
        assert_eq!(
            sessions.decide(&policy, &key(None), "map"),
            Decision::AlreadySupplied,
            "the list outlives working state"
        );
        sessions.prune(&policy, 1_000 + 86_400);
        assert!(sessions.get(&key(None)).is_none());
    }

    #[test]
    fn the_oldest_session_goes_first_at_the_cap_and_an_end_removes_its_sub_agents() {
        let policy = Policy {
            max_sessions: 2,
            ..Policy::default()
        };
        let mut sessions = Sessions::default();
        let other = |name: &str| SessionKey {
            client: HookClient::ClaudeCode,
            session: name.into(),
            agent: None,
        };
        sessions.observe(&policy, &other("old"), "D:/w", 1);
        sessions.observe(&policy, &other("mid"), "D:/w", 2);
        sessions.observe(&policy, &other("new"), "D:/w", 3);
        assert!(sessions.get(&other("old")).is_none());
        assert_eq!(sessions.len(), 2);
        let mut sessions = Sessions::default();
        sessions.observe(&Policy::default(), &key(None), "D:/w", 1);
        sessions.observe(&Policy::default(), &key(Some("a")), "D:/w", 1);
        sessions.end(&key(None));
        assert!(sessions.is_empty());
    }

    #[test]
    fn the_state_file_keeps_identifiers_and_times_only_and_restores_without_working_state() {
        let policy = Policy::default();
        let mut sessions = Sessions::default();
        sessions.observe(&policy, &key(None), "D:/private/work", 10);
        sessions.note_paths(&policy, &key(None), &["src/secret.cs".into()], &[]);
        sessions.supplied(&policy, &key(None), "tests:src/a.cs", 11);
        let text = serde_json::to_string(&sessions.persisted()).unwrap();
        assert!(
            !text.contains("secret") && !text.contains("private"),
            "{text}"
        );
        let restored = Sessions::restore(
            &policy,
            serde_json::from_str::<PersistedSessions>(&text).unwrap(),
            20,
        )
        .unwrap();
        assert_eq!(
            restored.decide(&policy, &key(None), "tests:src/a.cs"),
            Decision::AlreadySupplied
        );
        assert!(restored.get(&key(None)).unwrap().working.is_none());
        let wrong = PersistedSessions {
            schema: "other".into(),
            sessions: vec![],
        };
        assert!(Sessions::restore(&policy, wrong, 0).is_err());
    }

    #[test]
    fn folders_resolve_to_the_longest_containing_root_and_worktrees_to_their_main_checkout() {
        let roots = vec![
            IndexRoot {
                index: "idx_a".into(),
                root: r"D:\code\app".into(),
            },
            IndexRoot {
                index: "idx_b".into(),
                root: "D:/code/app/server".into(),
            },
        ];
        let found = locate(&roots, "d:/Code/App/server/src", true).unwrap();
        assert_eq!(
            (found.index.as_str(), found.relative.as_str()),
            ("idx_b", "src")
        );
        assert_eq!(locate(&roots, "D:/code/app", true).unwrap().relative, "");
        assert!(locate(&roots, "D:/code/application", true).is_none());
        assert!(
            locate(&roots, "D:/code/App", false).is_none(),
            "case matters where the platform says so"
        );
        assert_eq!(normalize(r"D:\code\app\", false), "D:/code/app");
        assert_eq!(
            main_checkout("gitdir: D:/code/app/.git/worktrees/feature-x\n").as_deref(),
            Some("D:/code/app")
        );
        assert_eq!(main_checkout("gitdir: D:/code/app/.git\n"), None);
        assert!(silenced(&["D:/private".into()], "D:/private/notes", true));
        assert_eq!(
            locate(&roots, r"\\?\D:\code\app\x", true).unwrap().relative,
            "x"
        );
        assert_eq!(normalize(r"\\?\UNC\server\share", false), "//server/share");
        assert!(!silenced(&["D:/private".into()], "D:/privateer", true));
    }

    #[test]
    fn hook_events_are_bounded() {
        let mut event = HookEvent {
            schema: HOOK_SCHEMA.into(),
            client: HookClient::ClaudeCode,
            session: "s".into(),
            agent: None,
            cwd: "D:/w".into(),
            event: HookEventKind::SessionStart {
                source: StartSource::Startup,
            },
            observations: Vec::new(),
            tool_evidence: None,
            failure_link: None,
            command_result: None,
            profile: None,
        };
        assert!(event.validate().is_ok());
        event.event = HookEventKind::PostToolUse {
            tool: ToolKind::Edit,
            paths: vec!["a".into(); 33],
        };
        assert!(event.validate().is_err());
        event.event = HookEventKind::PreCompact;
        event.session = String::new();
        assert!(event.validate().is_err());
        assert_eq!(
            serde_json::to_value(HookEventKind::PreCompact).unwrap(),
            serde_json::json!({"kind": "pre_compact"})
        );
    }
}
