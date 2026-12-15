// SPDX-License-Identifier: Apache-2.0
//! Build-time export of the exact native documentation owners.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

fn plain_preview(source: &str, topic_keys: &BTreeSet<&str>) -> Option<String> {
    static STOP: OnceLock<regex::Regex> = OnceLock::new();
    static SENTENCE: OnceLock<regex::Regex> = OnceLock::new();
    static NON_PROSE: OnceLock<regex::Regex> = OnceLock::new();
    let technical = STOP.get_or_init(|| regex::Regex::new(
        r"[`{}<>\[\]*_|]|--[A-Za-z]|\b[A-Fa-f0-9]{16,}\b|\bX-AIRK-[A-Za-z]+\b|\b(?:FOLDER|INDEX|NAME|PATH|TOKEN|PROJECT|ROOT|FILE)\b|\b(?:file|https?):|\bairk(?:ctl|svc)?\s+[a-z][a-z-]+|(?:^|\s)/[a-z][a-z-]*"
    ).unwrap());
    let sentences = SENTENCE.get_or_init(|| regex::Regex::new(r"[.!?](?:\s|$)").unwrap());
    let mark = NON_PROSE.get_or_init(|| {
        regex::Regex::new(r"^(?:\s{4}|\s*(?:#|[-*+]\s|[0-9]+[.)]\s|[|>]))").unwrap()
    });
    let mut fenced = false;
    let mut paragraph = String::new();
    // Segment only authored prose paragraphs. Flush at Markdown structure and blank lines.
    for line in source.lines().chain(std::iter::once("")) {
        if line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~") {
            fenced = !fenced;
        } else if !fenced && !line.trim().is_empty() && !mark.is_match(line) {
            if !paragraph.is_empty() {
                paragraph.push(' ');
            }
            paragraph.push_str(line.trim());
            continue;
        }
        if !paragraph.is_empty() {
            let mut start = 0;
            for end in sentences.find_iter(&paragraph) {
                let candidate = paragraph[start..end.end()].replace("**", "");
                start = end.end();
                let normalized = candidate.split_whitespace().collect::<Vec<_>>().join(" ");
                if (24..=180).contains(&normalized.chars().count())
                    && !technical.is_match(&normalized)
                    && !normalized
                        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                        .any(|word| {
                            word.contains('-')
                                && topic_keys.contains(word.to_ascii_lowercase().as_str())
                        })
                {
                    return Some(normalized);
                }
            }
            paragraph.clear();
        }
    }
    None
}

fn presentation(topics: &[Topic]) -> Value {
    let keys: BTreeSet<_> = topics.iter().map(|topic| topic.id).collect();
    let previews: BTreeMap<_, _> = topics
        .iter()
        .filter_map(|topic| plain_preview(topic.text, &keys).map(|preview| (topic.id, preview)))
        .collect();
    let cases = [
        ("mixed", "See workbench-agent-feedback for next steps. A read-only guide explains what you can review.", Some("A read-only guide explains what you can review.")),
        ("raw", "The response includes scope_required, idx_0123 and prj_4567.", None),
        ("commands", "```text\nairk service start\n```\n\n- Select the name of the folder you want to review.", None),
        ("authored", "Choose a folder on this computer so AIRK can find passages in its files.", Some("Choose a folder on this computer so AIRK can find passages in its files.")),
        ("flags", "Run airk library setup --name NAME for your new index.", None),
        ("marked", "Select **Jobs and logs** to check when indexing will finish.", Some("Select Jobs and logs to check when indexing will finish.")),
    ].into_iter().map(|(id, text, expected)| {
        let preview = plain_preview(text, &keys);
        assert_eq!(preview.as_deref(), expected, "Help preview case {id}");
        json!({ "id": id, "text": text, "expected": expected, "preview": preview })
    }).collect::<Vec<_>>();
    let aliases: BTreeMap<_, _> = docs::docs()
        .iter()
        .map(|doc| (doc.topic.id, &doc.words))
        .collect();
    json!({
        "previews": previews,
        "previewCases": cases,
        "search": {
            "stopWords": docs::STOP,
            "stemSuffixes": docs::STEM_SUFFIXES,
            "minimumStemBytes": docs::MIN_STEM_BYTES,
            "aliases": aliases
        }
    })
}

// Only these guides explain actual tool names that an agent can see.
const TOOL_REFERENCE_GUIDES: &[&str] = &[
    "cli",
    "mcp",
    "tools",
    "what-agents-get",
    "three-agent-tools",
    "workbench-read-document",
    "old-tools-gone",
    "related-tracing-hook",
    "find-code-what",
    "find-code-args",
    "find-cli",
    "related-code-what",
    "related-code-args",
    "related-cli",
    "reply-limits",
    "help-airk-help",
    "ts-agent-no-tools",
    "workbench-read-record",
    "workbench-mcp",
    "workbench-instructions",
    "workbench-activity-skills",
    "workbench-briefs",
];
const PUBLIC_TOOLS: &[&str] = &[
    "find_code",
    "related_code",
    "airk_help",
    "trail_query",
    "read_work",
    "read_document",
];
// Exact CLI tool names retained in the structural tools topic.
const NATIVE_TOOLS_TOPIC_NAMES: &[&str] = &[
    "airk_list_files",
    "airk_search",
    "airk_context",
    "airk_read_file",
    "airk_file_info",
    "airk_outline",
    "airk_symbols",
    "airk_code_facts",
    "airk_imports",
    "airk_references",
    "airk_relationships",
    "airk_document_facts",
    "airk_capabilities",
    "airk_status",
    "airk_covering_tests",
    "airk_session_map",
];
// These guides cover terminal commands or named agent tools and their CLI equivalents.
const CLI_REFERENCE_GUIDES: &[&str] = &[
    "cli",
    "tools",
    "what-is-airk",
    "service-what",
    "workbench-read-document",
    "old-tools-gone",
    "three-agent-tools",
    "install-silent",
    "verify-install",
    "upgrade-airk",
    "uninstall-airk",
    "portable-setup",
    "service-check",
    "service-start-stop",
    "service-login",
    "service-logs",
    "scope-default",
    "connect-repair",
    "agent-endpoint",
    "map-cli",
    "tests-cli",
    "tests-no-link",
    "find-cli",
    "related-cli",
    "help-cli",
    "hooks-what",
    "hooks-install",
    "hooks-status",
    "hooks-repair",
    "hooks-remove",
    "hooks-silence",
    "hooks-other-clients",
    "settings-admin",
    "model-enable",
    "admin-what",
    "cli-overview",
    "cli-read-commands",
    "usage-report",
    "privacy-written",
    "ts-agent-no-tools",
    "workbench-child-control",
    "workbench-local-scoring",
    "workbench-cli",
    "workbench-terminal-chat",
    "workbench-terminal-recovery",
];

#[test]
fn help_guides_have_no_internal_fields_codes_ids_or_raw_payloads() {
    let identifiers = regex::Regex::new(r"\b[A-Za-z][A-Za-z0-9]*_[A-Za-z0-9_]*\b").unwrap();
    let raw = regex::Regex::new(
        r#"(?mi)\b[0-9a-f]{16,}\b|\b(?:index|project|job|binding|review|recording|run|session|fixture|case) ID\b|\x60{3}json|\{\s*"|\[\s*\{\s*"|\b(?:hooks|find|related|watch|trace|map|profile|tools)\.[a-z][a-zA-Z]*(?:\.[a-zA-Z][a-zA-Z]*)?\b"#
    ).unwrap();
    let command = regex::Regex::new(r"\bairk\s+(?:--)?[a-z][a-z0-9_-]*").unwrap();
    assert!(command.is_match("airk\tfuture-subcommand"));
    assert!(command.is_match("airk future_subcommand"));
    let topics = all_topics();
    let native_tools = crate::local::tools();
    let tools_topic = topics.iter().find(|topic| topic.id == "tools").unwrap();
    for &name in NATIVE_TOOLS_TOPIC_NAMES {
        assert!(native_tools.iter().any(|tool| tool.name == name), "{name}");
        assert!(tools_topic.text.contains(&format!("`{name}`")), "{name}");
    }
    for &id in TOOL_REFERENCE_GUIDES.iter().chain(CLI_REFERENCE_GUIDES) {
        assert!(
            topics.iter().any(|topic| topic.id == id),
            "unknown Help reference {id}"
        );
    }
    for topic in &topics {
        assert!(
            raw.find(topic.text).is_none(),
            "{}: {:?}",
            topic.id,
            raw.find(topic.text)
        );
        for token in identifiers.find_iter(topic.title) {
            assert!(
                TOOL_REFERENCE_GUIDES.contains(&topic.id) && PUBLIC_TOOLS.contains(&token.as_str()),
                "{} title: {}",
                topic.id,
                token.as_str()
            );
        }
        for (offset, part) in topic.text.split('`').enumerate() {
            for token in identifiers.find_iter(part) {
                let public_tool = TOOL_REFERENCE_GUIDES.contains(&topic.id)
                    && PUBLIC_TOOLS.contains(&token.as_str());
                let native_tool =
                    topic.id == "tools" && NATIVE_TOOLS_TOPIC_NAMES.contains(&token.as_str());
                let login_path_env = topic.id == "workbench-manage-agents"
                    && token.as_str() == "AIRK_RESOLVING_PATH";
                assert!(
                    offset % 2 == 1 && (public_tool || native_tool || login_path_env),
                    "{}: {}",
                    topic.id,
                    token.as_str()
                );
            }
            if let Some(invocation) = command.find(part) {
                assert!(
                    offset % 2 == 1 && CLI_REFERENCE_GUIDES.contains(&topic.id),
                    "{}: {}",
                    topic.id,
                    invocation.as_str()
                );
            }
        }
    }
}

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
        "topics":topics,"presentation":presentation(&every),"cliCommands":commands,"helpRequestSchema":rmcp::schemars::schema_for!(HelpArgs),"tools":tools,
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
fn upgrade_guide_explains_interrupted_unix_setup() {
    let guide = all_topics()
        .into_iter()
        .find(|entry| entry.id == "upgrade-airk")
        .unwrap();
    assert!(
        guide
            .text
            .contains("run the same installer again and follow the command it prints")
    );
}

#[test]
fn agent_guide_explains_login_path_and_startup_files() {
    let guide = all_topics()
        .into_iter()
        .find(|entry| entry.id == "workbench-manage-agents")
        .unwrap();
    assert!(guide.text.contains("login startup files"));
    assert!(guide.text.contains("AIRK_RESOLVING_PATH=1"));
}

#[test]
fn current_help_tasks_have_complete_native_guides_and_continuations() {
    // Independently required tasks/error terms, not derived from the topic catalog.
    // Each task's terms, in the help documents that now hold them (the old topics were split into
    // documents on 28 November 2026; `list_scopes` left with the MCP surface, question 22).
    for (topic, required) in [
        (
            "install-airk",
            vec![
                "Open a new terminal",
                "If setup reports a failure",
                "How do I check that AIRK installed correctly?",
            ],
        ),
        (
            "verify-install",
            vec![
                "### Command line",
                "On Windows, exit 11",
                "keep those files",
            ],
        ),
        (
            "search-modes",
            vec![
                "Search by words",
                "Search by meaning",
                "### Command line",
                "`--mode lexical`",
            ],
        ),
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
                "workspace default",
            ],
        ),
        ("scope-default", vec!["airk scope default --workspace"]),
        ("connect-repair", vec!["agents repair"]),
        (
            "scope-which-index",
            vec![
                "neither choice is available",
                "folder chosen by the agent client",
                "nearest saved workspace default",
                "### Connection reference",
                "MCP roots",
            ],
        ),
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
                "workbench --console",
                "F1 to browse Actions",
                "F8 or Ctrl+C",
            ],
        ),
        (
            "workbench-terminal-send",
            vec![
                "frozen packet",
                "128 active evidence items",
                "32 removed items",
                "/evidence trim 1 12 28",
            ],
        ),
        (
            "workbench-terminal-recovery",
            vec![
                "type `refresh`",
                "/retry",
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
                "CPU scoring readiness",
                "Indexing runs on the CPU on every platform",
                "The service runs the embedded gte reranker on the CPU with Candle",
                "Apache-2.0",
                "ordinary order",
            ],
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
                "CPU scoring readiness",
                "CPU on every platform",
                "fingerprint mismatch",
                "insufficient memory",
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
                "An index outside every project can be unavailable to search.",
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
        "In the browser, choose a title or open its bookmarked address to request that record.",
        "Every `read_work` surface excludes conversation prompts, replies, attachments and hashes.",
    ] {
        assert!(body.contains(text), "missing record disclosure: {text}");
    }
}

#[test]
fn workbench_activity_guide_names_both_hosts() {
    let guide =
        answer(serde_json::from_value(json!({"topic":"workbench-run-activity"})).unwrap()).unwrap();
    let body = guide["content"].as_str().unwrap();
    assert!(body.contains("browser and VS Code"));
    assert!(body.contains("**Activity**"));
    assert!(body.contains("**Find recorded sessions**"));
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
