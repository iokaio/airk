// SPDX-License-Identifier: Apache-2.0
//! Build-time export of the exact native documentation owners.
use super::*;

#[test]
fn help_content_manifest_matches_native_owners() {
    for args in [
        json!({}),
        json!({"topic":null}),
        json!({"topic":"overview"}),
    ] {
        assert!(serde_json::from_value::<HelpArgs>(args).is_ok());
    }
    assert!(serde_json::from_value::<HelpArgs>(json!({"topic":42})).is_err());
    let every = all_topics();
    let topics = every
        .iter()
        .map(|topic| json!({"id":topic.id,"title":topic.title,"text":topic.text}))
        .collect::<Vec<_>>();
    let ids = every
        .iter()
        .map(|topic| topic.id)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        ids.len(),
        topics.len(),
        "topic identities must remain unique"
    );
    // Structural topics, then the help documents of step 5.3 (28 November 2026).
    for required in [
        "overview",
        "topics",
        "cli",
        "commands",
        "mcp",
        "tools",
        "install-airk",
        "connect-agent",
        "usage-report",
        "workbench-what",
        "request-recovery",
        "privacy-local",
        "portable-setup",
        "admin-what",
        "model-stages",
        "help-airk-help",
        "hooks-install",
        "settings-admin",
    ] {
        assert!(
            ids.contains(required),
            "missing applicable native guide {required}"
        );
    }
    let commands = embedded_cli_help();
    for required in [
        "",
        "service status",
        "service start",
        "agents connect",
        "tools call",
        "usage report",
    ] {
        assert!(
            commands.contains_key(required),
            "missing parser command {required}"
        );
    }
    let tools = crate::unified::tools();
    for required in [
        "help",
        "search_passages",
        "read_indexed_range",
        "index_status",
        "diagnostics",
        "parse",
    ] {
        assert!(
            tools.iter().any(|tool| tool.name == required),
            "missing native tool {required}"
        );
    }
    let value = json!({"schema":"airk.help.native-content/1","version":env!("CARGO_PKG_VERSION"),
        "topics":topics,"cliCommands":commands,"helpRequestSchema":rmcp::schemars::schema_for!(HelpArgs),"tools":tools,
        // Every native operation under its native name: Admin and Workbench read
        // their schemas here, whatever the public MCP catalog advertises.
        "nativeTools":crate::local::tools()});
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/help/content.json");
    if std::env::var_os("AIRK_WRITE_HELP_CONTENT").as_deref() == Some(std::ffi::OsStr::new("1")) {
        std::fs::write(&path, serde_json::to_string_pretty(&value).unwrap() + "\n").unwrap();
    }
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        saved, value,
        "regenerate AIRK_WRITE_HELP_CONTENT=1 and review complete native Help content/schema/catalog"
    );
}

#[test]
fn current_help_tasks_have_complete_native_guides_and_continuations() {
    // Independently required tasks/error terms, not derived from the topic catalog.
    // Each task's terms, in the help documents that now hold them (the old topics were split into
    // documents on 28 November 2026; `list_scopes` left with the MCP surface, question 22).
    for (topic, required) in [
        ("install-airk", vec!["Windows", "exit 11"]),
        (
            "install-silent",
            vec![
                "--silent",
                "Windows",
                "Linux",
                "macOS",
                "--acknowledge-reset",
            ],
        ),
        (
            "portable-setup",
            vec![
                "service setup --portable --program",
                "--data",
                "--state",
                "--cache",
                "--logs",
                "without adding PATH",
            ],
        ),
        ("admin-what", vec!["single-use"]),
        (
            "mcp",
            vec![
                "HTTP",
                "127.0.0.1",
                "no certificate to trust",
                "no token",
                "scope_required",
            ],
        ),
        ("scope-default", vec!["airk scope default --workspace"]),
        ("connect-repair", vec!["agents repair"]),
        ("scope-which-index", vec!["scope_required", "MCP roots"]),
        (
            "request-recovery",
            vec!["unknown outcome", "original", "identity"],
        ),
        (
            "model-stages",
            vec![
                "MiniLM",
                "gte-reranker-modernbert-base",
                "Search reranking",
                "Screen context",
                "default on",
            ],
        ),
        (
            "workbench-run-activity",
            vec![
                "turn credential or verified recording service generation is gone",
                "a copied locator fails at transport",
                "returns no data and leaves no trail row",
            ],
        ),
        (
            "workbench-terminal-chat",
            vec![
                "copied AIRK locator from an ended turn or recording service generation",
                "fails at transport and returns no data",
                "leaves no trail row",
            ],
        ),
        (
            "workbench-mcp",
            vec![
                "copied locator fails at transport once the turn credential or recording service generation is gone",
                "returns no data and leaves no trail row",
            ],
        ),
        (
            "workbench-local-scoring",
            vec![
                "works offline with no download",
                "off --screen-context",
                "unscored selection",
                "INT8 runs on CPU",
                "FP16 graph",
                "NVIDIA CUDA on Windows and Linux",
                "Core ML on Apple silicon",
                "Apache-2.0",
                "ordinary order",
            ],
        ),
        (
            "gpu-scoring-status",
            vec![
                "CPU fallback:",
                "fallback_reason",
                "disabled_by_setting",
                "os_unsupported",
                "gpu_warming",
                "workbench.scoring.gpu",
            ],
        ),
        (
            "gpu-scoring-windows",
            vec!["12.8.1", "cuDNN 9.10.2", "8.6", "never searches PATH"],
        ),
        (
            "gpu-scoring-linux",
            vec![
                "Ubuntu 24.04",
                "libcudnn9-cuda-12=9.10.2.21-1",
                "LD_LIBRARY_PATH",
            ],
        ),
        (
            "gpu-scoring-macos",
            vec!["macOS 15", "Nothing extra is installed"],
        ),
        (
            "model-enrollment",
            vec![
                "items were scored",
                "bounded candidate",
                "publication",
                "coverage",
            ],
        ),
        (
            "model-limits",
            vec![
                "provider",
                "CPU on every platform",
                "expired deadline",
                "configuration revision",
            ],
        ),
        (
            "usage-report",
            vec!["1..30 days", "31-day request refuses", "decimal strings"],
        ),
        (
            "index-health",
            vec![
                "not readable: no index set",
                "memberships",
                "Publication identity",
            ],
        ),
    ] {
        let every = all_topics();
        let guide = every
            .iter()
            .find(|entry| entry.id == topic)
            .unwrap_or_else(|| panic!("no help document {topic}"));
        for term in required {
            assert!(
                guide.text.contains(term),
                "{topic} lost applicable task term {term}"
            );
        }
        let mut line = 1;
        let mut loaded = Vec::new();
        loop {
            let args: HelpArgs =
                serde_json::from_value(json!({"topic":topic,"start_line":line,"max_bytes":4096}))
                    .unwrap();
            let page = answer(args).unwrap();
            assert!(serde_json::to_vec(&page).unwrap().len() <= 4096);
            assert_eq!(page["start_line"], line);
            loaded.push(page["content"].as_str().unwrap().to_owned());
            let Some(next) = page["next_line"].as_u64() else {
                break;
            };
            assert!(next > line as u64, "continuation must advance");
            line = usize::try_from(next).unwrap();
        }
        assert_eq!(
            loaded.join("\n"),
            guide.text,
            "continuation lost or replaced {topic} text"
        );
    }
}

#[test]
fn workbench_help_finds_the_frozen_no_project_guide() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/split/workbench_help/no-project.json"
    ))
    .unwrap();
    let ranked =
        answer(serde_json::from_value(json!({"question": fixture["question"]})).unwrap()).unwrap();
    let document = ranked["documents"]
        .as_array()
        .unwrap()
        .iter()
        .take(3)
        .find(|item| item["id"] == fixture["topic"])
        .expect("expected guide in the first three results");
    let guide =
        answer(serde_json::from_value(json!({"topic": fixture["topic"]})).unwrap()).unwrap();
    let text = guide["content"].as_str().unwrap();
    assert_eq!(guide["version"], ranked["version"]);
    assert_eq!(guide["topic"], fixture["topic"]);
    assert_eq!(text, document["text"].as_str().unwrap());
    assert!(text.contains(&format!("### {}", fixture["heading"].as_str().unwrap())));
    assert!(
        text.lines()
            .any(|line| Some(line) == fixture["success"].as_str())
    );
}

#[test]
fn workbench_help_states_the_current_record_disclosure() {
    let guide =
        answer(serde_json::from_value(json!({"topic":"workbench-read-record"})).unwrap()).unwrap();
    let body = guide["content"].as_str().unwrap();
    for text in [
        "Tokenless loopback defaults to titles only.",
        "record existence, class, title, status, owner, citations and locators with exact revisions",
        "Local programs running as you can read saved records when full text is enabled.",
        "Turning it off revokes that access and invalidates older loopback cursors.",
        "Private CLI and VS Code reads can return admitted full text independently of the loopback setting.",
        "Expand one record's details to request that record's text or excerpts.",
        "The browser makes no details request before expansion and cannot change disclosure policy.",
        "Every read_work surface excludes conversation prompts, replies, attachments and hashes.",
    ] {
        assert!(body.contains(text), "missing record disclosure: {text}");
    }
}

#[test]
fn workbench_help_ranks_guides_for_committed_tasks() {
    let fixtures: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/split/workbench_help/ranking.json"
    ))
    .unwrap();
    for case in fixtures.as_array().unwrap() {
        let ranked =
            answer(serde_json::from_value(json!({"question":case["question"]})).unwrap()).unwrap();
        let rows = ranked["documents"].as_array().unwrap();
        assert!(
            rows.iter().take(3).any(|item| item["id"] == case["topic"]),
            "{case} was missing in the first three documents: {ranked}"
        );
    }
}
