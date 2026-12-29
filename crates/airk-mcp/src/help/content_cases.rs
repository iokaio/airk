// SPDX-License-Identifier: Apache-2.0
//! Build-time export of the exact native documentation owners.
use super::*;
use std::collections::BTreeMap;

/// What the search of the browser and the editor shares with the native one.
fn presentation() -> Value {
    let aliases: BTreeMap<_, _> = docs::docs()
        .iter()
        .map(|doc| (doc.topic.id, &doc.words))
        .collect();
    json!({
        "search": {
            "stopWords": airk_core::help_search::STOP,
            "stemSuffixes": airk_core::help_search::STEM_SUFFIXES,
            "minimumStemBytes": airk_core::help_search::MIN_STEM_BYTES,
            "aliases": aliases
        }
    })
}

/// The names with an underscore that a person may meet, by the topic that
/// explains them: agent tools, and identifiers of the example project.
const PUBLIC_NAMES: &[(&str, &[&str])] = &[
    ("getting-started", &["write_payout_row"]),
    ("map-change", &["write_payout_row"]),
    ("searching", &["write_payout_row", "settlement_date"]),
    ("search-file-types", &["settlement_date"]),
    ("search-citations", &["ref_42"]),
    // In the list of words that find the topic, and for scripts.
    ("moving-to-1-10", &["command_removed"]),
    (
        "mcp",
        &[
            "project_overview",
            "map_change",
            "related_code",
            "read_source",
            "airk_help",
        ],
    ),
    (
        "tools",
        &[
            "project_overview",
            "read_source",
            "map_change",
            "related_code",
            "airk_help",
        ],
    ),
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
    for (id, _) in PUBLIC_NAMES {
        assert!(
            topics.iter().any(|topic| topic.id == *id),
            "unknown Help topic {id}"
        );
    }
    for topic in &topics {
        assert!(
            raw.find(topic.text).is_none(),
            "{}: {:?}",
            topic.id,
            raw.find(topic.text)
        );
        assert!(
            identifiers.find(topic.title).is_none(),
            "{} title: {}",
            topic.id,
            topic.title
        );
        let public = PUBLIC_NAMES
            .iter()
            .find(|(id, _)| *id == topic.id)
            .map_or(&[][..], |(_, names)| names);
        // The odd parts are code: `name` or a fenced block.
        for (offset, part) in topic.text.split('`').enumerate() {
            for token in identifiers.find_iter(part) {
                assert!(
                    offset % 2 == 1 && public.contains(&token.as_str()),
                    "{}: {}",
                    topic.id,
                    token.as_str()
                );
            }
            if let Some(invocation) = command.find(part) {
                assert!(offset % 2 == 1, "{}: {}", topic.id, invocation.as_str());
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
    // Structural topics, then a guide of each section of the manual.
    for required in [
        "overview",
        "topics",
        "cli",
        "commands",
        "tools",
        "glossary",
        "getting-started",
        "installation",
        "upgrades",
        "uninstall-airk",
        "privacy",
        "indexing",
        "index-exclude",
        "groups",
        "searching",
        "search-expressions",
        "search-hide-files",
        "search-citations",
        "architecture",
        "map-change",
        "requirements",
        "read-document",
        "scripting",
        "moving-to-1-10",
        "mcp",
        "sharing",
        "agents",
        "skills",
        "troubleshooting",
        "report-a-problem",
        "join-the-community",
        "service",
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
        "folder add",
        "search",
        "read",
        "mcp connect",
    ] {
        assert!(
            commands.contains_key(required),
            "missing parser command {required}"
        );
    }
    let tools = crate::agent::tools();
    let names: std::collections::BTreeSet<_> =
        tools.iter().map(|tool| tool.name.as_ref()).collect();
    assert_eq!(
        names,
        [
            "airk_help",
            "map_change",
            "project_overview",
            "read_source",
            "related_code",
            "search",
        ]
        .into_iter()
        .collect(),
    );
    let value = json!({"schema":"airk.help.native-content/1","version":env!("CARGO_PKG_VERSION"),
        "topics":topics,"presentation":presentation(),"cliCommands":commands,"helpRequestSchema":rmcp::schemars::schema_for!(HelpArgs),"tools":tools,
        "nativeTools":tools});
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
    // What a person must find in each guide, written from the approved text and
    // the parser, and not taken from the catalog.
    for (topic, required) in [
        (
            "report-a-problem",
            vec![
                "https://github.com/iokaio/airk-feedback/issues/new",
                "GitHub account",
                "what you did, what you expected and what happened",
                "your AIRK version and system",
                "Anything that feels wrong or makes no sense is welcome",
                "Copy diagnostics",
                "The issue is public",
                "AIRK sends nothing by itself",
                "Keep security problems out of the public feedback repository",
                "Follow SECURITY.md in `iokaio/airk`",
                "Report a vulnerability",
                "private reporting route",
                "airk help join-the-community",
            ],
        ),
        (
            "join-the-community",
            vec![
                "Ioka Discord community",
                "https://discord.gg/hZXq6HgdYx",
                "airk help report-a-problem",
            ],
        ),
        (
            "installation",
            vec!["share one AIRK installation", "`rk`", "airk doctor"],
        ),
        (
            "upgrades",
            vec![
                "Run the same installer again. It continues the saved operation or prints the command that does.",
                "Approve your source folders again",
            ],
        ),
        (
            "upgrade-installer",
            vec![
                "empty folder list",
                "uninstalling 1.10",
                r"%LOCALAPPDATA%\AIRK Service\state\service",
                "~/Library/Application Support/AIRK/state/service",
                "~/.local/state/airk/service",
            ],
        ),
        (
            "repair",
            vec!["airk service repair", "--installer", "--sha256"],
        ),
        (
            "uninstall-airk",
            vec![
                "airk mcp disconnect codex",
                "airk service uninstall --yes --purge-indexes",
                "Removing AIRK never deletes your source files.",
            ],
        ),
        (
            "portable",
            vec![
                r".\rk.cmd open",
                "./rk open",
                "Approve source folders in **Admin**",
                "Unblock-File -LiteralPath",
                r#"icacls $destination /inheritance:r /grant:r "${env:USERDOMAIN}\${env:USERNAME}:(OI)(CI)F""#,
                "Expand-Archive -LiteralPath",
                "mkdir -m 700",
                "airk: alternate streams require manual recovery",
                "airk: private object grants foreign access",
                "Extract into a new folder using its real path.",
                "unblock the ZIP before extracting again",
                "The copy keeps its storage in `.airk-portable`.",
                r".\rk.cmd service stop",
                r".\rk.cmd skills list",
                r".\rk.cmd skills show NAME",
                r".\rk.cmd skills guide CLIENT",
                "./rk service stop",
                "./rk skills list",
                "./rk skills show NAME",
                "./rk skills guide CLIENT",
                "`doctor`",
            ],
        ),
        (
            "indexing",
            vec![
                "airk folder add ./exporter --name Exporter",
                "PDF files are not indexed",
                "airk index rebuild --in Exporter --preview --json",
            ],
        ),
        (
            "index-exclude",
            vec![
                "airk folder edit Exporter --exclude docs/drafts/",
                "Exclusions do not accept wildcards",
                "An exclusion always wins over an ignore file.",
            ],
        ),
        (
            "index-move",
            vec![
                "airk folder edit Exporter --storage D:\\airk\\exporter",
                "watching and usage counts stay",
                "If you stop the first build, the old index stays.",
                "a drive that is mounted inside a folder",
            ],
        ),
        (
            "index-remove",
            vec![
                "airk index purge --in <folder ID>",
                "this folder's usage counts",
                "the review lists both storage folders",
            ],
        ),
        (
            "index-watching",
            vec![
                "**Freshness unknown.**",
                "That check dates the results for one minute after it ends.",
                "On a Mac, saved changes prompt scans, but AIRK cannot confirm that it saw every change.",
                "If the folder is over a watch limit, AIRK checks it from time to time.",
            ],
        ),
        (
            "groups",
            vec![
                "airk group create Payments --member Exporter",
                "airk group default --workspace . --in group:Payments",
                "write `folder:Payments` or `group:Payments`",
            ],
        ),
        (
            "searching",
            vec![
                "--match exact",
                "--kind definition",
                "--continue",
                "airk help search-expressions",
            ],
        ),
        (
            "search-expressions",
            vec![
                "Preview",
                "syntax may change",
                "Query builder",
                "payout ext:.rs ext:.ts",
                "double quotes",
                "uppercase `NOT`",
                "512 UTF-8 bytes",
                "airk search --expr",
            ],
        ),
        (
            "folder-size",
            vec![
                "**Leave out and review again**",
                "**Choose what to leave out**",
                "--replace-size-exclusion testdata/ --exclude testdata/raw/",
                "AIRK never changes your own exclusions",
                "it is not known whether the folder fits",
                "checked only while AIRK indexes",
            ],
        ),
        (
            "generated-files",
            vec![
                "files that a program wrote by itself, such as logs",
                "**Keep in the index**",
                "**Index them all**",
                "--keep-generated runs/nightly/logs/",
                "--stop-keeping-generated",
                "--leave-out-generated off",
                "What you exclude yourself stays out",
            ],
        ),
        (
            "search-hide-files",
            vec!["--exclude-ext .md", "A filter is not an exclusion."],
        ),
        (
            "map-change",
            vec![
                "**Inferred**",
                "found, not passed",
                "airk map --change",
                "The indexed copy of fees.rs has only 4 lines. Choose a line from 1 to 4, or refresh the index if the file changed.",
            ],
        ),
        (
            "scripting",
            vec![
                "--preview --json",
                "--apply <ID>",
                "airk doctor --request <ID>",
                "exit 2",
            ],
        ),
        (
            "moving-to-1-10",
            vec![
                "`map` is now `airk overview`",
                "`airk mcp connect <client>`",
                "Retired syntax stops with exit 2.",
            ],
        ),
        (
            "sharing",
            vec![
                "A new folder is closed to agents.",
                "--mcp-exclude specs/Payments/Drafts",
                "An agent that can run commands or open files may also read your files directly.",
            ],
        ),
        (
            "agents",
            vec![
                "airk mcp connect codex --in group:Payments",
                "airk mcp config claude",
                "airk mcp test CLIENT",
                "For a document, AIRK confirms the place by its path.",
            ],
        ),
        ("mcp", vec!["on this computer only", "It needs no token."]),
        (
            "ts-service-down",
            vec!["airk service start", "AIRK remembers that"],
        ),
        (
            "ts-agent-no-tools",
            vec![
                "airk mcp status",
                "Reload the client.",
                "a network folder is withheld from agents",
                "cannot prove the folders do not overlap",
                "You can still search your other folders yourself.",
                "Reconnect the network folder or plug the drive back in.",
                "remove it from AIRK",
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
fn help_finds_the_first_guide_before_a_folder_is_chosen() {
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
fn help_ranks_the_guide_for_everyday_questions() {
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
