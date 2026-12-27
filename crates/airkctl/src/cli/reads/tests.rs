// SPDX-License-Identifier: Apache-2.0
//! Command-line cases for the five reads and `batch`. Expectations are
//! written by hand from read contract section 7 and docs/drastically-simplify/cli.md.
use super::super::{Cli, Command, Io, run};
use crate::contract::{
    ExitClass,
    literal::Style,
    markdown::{MarkdownItem, MarkdownPage, gap_text, render},
    reads::{CheckedRead, ReadBase, ReadRequest, parse_select, parse_timeout, select_on_page},
    reply::{CliReply, Format, NativeData},
    strict::{StrictObservation, check},
};
use airk_core::{
    evidence_report::{CoverageState, ReadStatus},
    index_freshness::IndexFreshness,
    result_page::ResultTotal,
};
use clap::{CommandFactory, Parser};
use serde_json::{Value, json};
use std::ffi::OsString;

mod batch;
mod map;
pub(in crate::cli) mod native;
mod refresh;

/// A one-folder status with complete coverage, in compact wire form.
const COMPLETE_STATUS: &str = r#"{"scope":"folder:Payments","members":[{"index_id":"idx_01010101010101010101010101010101","name":"Payments","revision":"airk-r1:1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a:3:2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b"}],"selection":{"include":[{"mode":"subtree","at":{"index_id":"idx_01010101010101010101010101010101","source_root_id":"src_05050505050505050505050505050505","path":""}}]},"coverage":"complete"}"#;
/// The same status with partial coverage and its gap.
const PARTIAL_STATUS: &str = r#"{"scope":"folder:Payments","members":[{"index_id":"idx_01010101010101010101010101010101","name":"Payments","revision":"airk-r1:1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a:3:2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b"}],"selection":{"include":[{"mode":"subtree","at":{"index_id":"idx_01010101010101010101010101010101","source_root_id":"src_05050505050505050505050505050505","path":""}}]},"coverage":"partial","coverage_gaps":[{"reason":"restricted"}]}"#;

/// A read's `data`: the hand-written status, then the output, then the continuation.
fn native(status: &str, output: Value, continuation: Option<&str>) -> NativeData {
    let status: ReadStatus = serde_json::from_str(status).unwrap();
    NativeData::project(&status, output, continuation).unwrap()
}

/// Run one command line in process with no installation and no service.
fn run_as(program: &str, arguments: &[&str], stdin: &[u8]) -> (u8, String, String) {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut input = stdin;
    let mut io = Io {
        read_attempt: None,
        stdin: &mut input,
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window_scope: false,
    };
    let mut line = vec![OsString::from(program)];
    line.extend(arguments.iter().map(OsString::from));
    let code = crate::install::with_fixture_discovery(
        || crate::install::Discovery::NotFound,
        || run(line, &mut io),
    );
    (
        code,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

fn airk(arguments: &[&str]) -> (u8, String, String) {
    run_as("airk", arguments, b"")
}

/// The one envelope a `--json` run wrote.
fn envelope(stdout: &str) -> Value {
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    CliReply::decode(stdout.trim_end()).unwrap();
    serde_json::from_str(stdout).unwrap()
}

fn checked(arguments: &[&str]) -> Result<CheckedRead, crate::contract::reply::CliFailure> {
    let cli = Cli::try_parse_from(std::iter::once("airk").chain(arguments.iter().copied()))
        .unwrap_or_else(|error| panic!("{arguments:?}: {error}"));
    match cli.command {
        Command::Search(command) => command.check(),
        Command::Map(command) => command.check(),
        Command::Read(command) => command.check(),
        Command::Overview(command) => command.check(),
        Command::Verify(command) => command.check(),
        _ => panic!("not a read: {arguments:?}"),
    }
}

fn refusal(arguments: &[&str]) -> (String, String) {
    let failure = checked(arguments).expect_err("accepted");
    assert_eq!(failure.class, ExitClass::Usage, "{arguments:?}");
    (failure.error.code.clone(), failure.error.message.clone())
}

#[test]
fn search_expression_refuses_plain_arguments_and_keeps_diagnostics_neutral() {
    for forbidden in [
        &["private-target"][..],
        &["--match", "terms"],
        &["--kind", "text"],
        &["--type", "code"],
        &["--exclude-type", "tests"],
        &["--language", "rust"],
        &["--ext", ".rs"],
        &["--exclude-ext", ".rs"],
        &["--code-only"],
        &["--hide-documents"],
    ] {
        let args = [
            &["search", "--expr", "private-query kind:text", "--json"],
            forbidden,
        ]
        .concat();
        let (code, stdout, stderr) = airk(&args);
        assert_eq!((code, stderr.as_str()), (2, ""), "{forbidden:?}");
        assert!(!stdout.contains("private-query"));
        assert!(!stdout.contains("private-target"));
    }
    let (code, stdout, stderr) = airk(&["search", "--expr", "café not type:tests", "--json"]);
    assert_eq!((code, stderr.as_str()), (2, ""));
    let reply = envelope(&stdout);
    assert_eq!(reply["error"]["code"], "invalid_argument");
    let message = reply["error"]["message"].as_str().unwrap();
    assert!(message.contains("Bytes [6, 9)") && message.contains("uppercase NOT"));
    assert!(!stdout.contains("café") && !stdout.contains("type:tests"));

    let (code, stdout, _) = airk(&["search", "--json"]);
    assert_eq!(code, 2);
    assert!(
        envelope(&stdout)["error"]["message"]
            .as_str()
            .unwrap()
            .contains("<QUERY>")
    );

    let args = json!({"expr":"private-query"}).as_object().unwrap().clone();
    assert!(ReadRequest::from_line("search", args).is_err());
}

/// A damaged reference is refused before any service is looked for.
#[test]
fn a_damaged_reference_is_refused_before_any_service_contact() {
    let damaged = [
        format!("{}Z{}", &map::LINE[..40], &map::LINE[41..]),
        map::LINE[..map::LINE.len() - 4].to_owned(),
    ];
    assert_ne!(damaged[0], map::LINE);
    for read in [
        &["verify", "ref_42", "--json"][..],
        &["read", "--ref", "ref_42", "--json"],
        // Not only the shape: one changed character, and one cut off.
        &["verify", damaged[0].as_str(), "--json"],
        &["read", "--ref", damaged[1].as_str(), "--json"],
        &["verify", "", "--json"],
    ] {
        let (code, stdout, stderr) = airk(read);
        assert_eq!((code, stderr.as_str()), (2, ""), "{read:?}");
        assert_eq!(
            envelope(&stdout),
            json!({"schema": "airk.cli/1", "ok": false, "command": read[0], "error": {
                "code": "reference_invalid", "retryable": false,
                "message": "The reference is damaged, incomplete or of another version.",
                "hint": "Copy the complete ref of a citation from a --json or --markdown reply."}})
        );
    }
}

#[test]
fn a_served_read_without_an_installation_reports_it_in_one_envelope() {
    for read in [
        &[
            "search",
            "settlement date",
            "--in",
            "group:Payments",
            "--json",
        ][..],
        &["read", "src/csv.rs", "--lines", "81:97", "--json"],
        &["overview", "--brief", "--json"],
        &["read", "Plan.docx", "--outline", "--json"],
        &["read", "--ref", map::LINE, "--json"],
        &["map", "write_payout_row", "--focus", "tests", "--json"],
        &["verify", map::LINE, "--json"],
    ] {
        let (code, stdout, stderr) = airk(read);
        assert_eq!(code, ExitClass::ServiceMissing.code(), "{read:?}");
        let reply = envelope(&stdout);
        assert_eq!(reply["command"], read[0]);
        assert_eq!(reply["ok"], false);
        assert_eq!(stderr, "", "{read:?}");
    }
}

#[test]
fn json_with_markdown_exits_2_with_one_envelope() {
    let (code, stdout, stderr) = airk(&["search", "x", "--json", "--markdown"]);
    assert_eq!(code, 2);
    let reply = envelope(&stdout);
    assert_eq!(
        (reply["ok"].as_bool(), reply["command"].as_str()),
        (Some(false), Some("search"))
    );
    assert_eq!(reply["error"]["code"], "usage");
    assert_eq!(stderr, "");
}

#[test]
fn markdown_and_text_failures_go_to_stderr_only() {
    for format in [&["--markdown"][..], &[]] {
        let mut arguments = vec![
            "read",
            "Payments.xlsx",
            "--sheet",
            "Payouts",
            "--slide",
            "4",
        ];
        arguments.extend_from_slice(format);
        let (code, stdout, stderr) = airk(&arguments);
        assert_eq!(code, 2);
        assert_eq!(stdout, "");
        assert_eq!(
            stderr,
            "airk: --slide cannot be combined with --sheet.\nTry: airk read Payments.xlsx --sheet Payouts --range D18\n"
        );
    }
}

#[test]
fn quoted_paths_spaces_and_unicode_reach_the_request_unchanged() {
    let read = checked(&[
        "read",
        "Work Folder:specs/Payments Plan.xlsx",
        "--in",
        "group:Pay Outs",
        "--sheet",
        "Q1 Payouts",
        "--range",
        "D18",
    ])
    .unwrap();
    let ReadRequest::Read(args) = &read.request else {
        panic!()
    };
    assert_eq!(
        args.path.as_deref(),
        Some("Work Folder:specs/Payments Plan.xlsx")
    );
    assert_eq!(args.sheet.as_deref(), Some("Q1 Payouts"));
    assert_eq!(read.scope.base, Some(ReadBase::Group("Pay Outs".into())));

    let unicode = checked(&[
        "read",
        "Spécifications/Überblick 計画.docx",
        "--section",
        "Export rules / Résumé",
    ])
    .unwrap();
    let ReadRequest::Read(args) = &unicode.request else {
        panic!()
    };
    assert_eq!(
        args.path.as_deref(),
        Some("Spécifications/Überblick 計画.docx")
    );
    assert_eq!(unicode.scope.base, None);

    let search = checked(&[
        "search",
        "--match",
        "phrase",
        "--path",
        "Work:specs/Pay ments [old]",
        "--repo",
        ".",
        "--exclude-path",
        "Work:specs/Pay ments [old]/Drafts",
        "--",
        "-leading dash",
    ])
    .unwrap();
    let ReadRequest::Search(args) = &search.request else {
        panic!()
    };
    assert_eq!(args.query, "-leading dash");
    assert_eq!(
        serde_json::to_value(&search.scope.locations).unwrap(),
        json!({
            "include": [
                {"mode": "subtree", "at": {"folder": "Work", "path": "specs/Pay ments [old]"}},
                {"mode": "repository", "at": {"path": "."}}
            ],
            "exclude": [{"folder": "Work", "path": "specs/Pay ments [old]/Drafts"}]
        })
    );
    // A folder name may contain a colon; the path after the last one never does.
    let colon = checked(&["search", "x", "--path", "a:b:c/d"]).unwrap();
    assert_eq!(
        serde_json::to_value(&colon.scope.locations).unwrap()["include"][0]["at"],
        json!({"folder": "a:b", "path": "c/d"})
    );
    for base in [
        ("Exporter", ReadBase::Name("Exporter".into())),
        ("folder:Ex porter", ReadBase::Folder("Ex porter".into())),
    ] {
        assert_eq!(
            checked(&["verify", map::LINE, "--in", base.0])
                .unwrap()
                .scope
                .base,
            Some(base.1)
        );
    }
}

#[test]
fn malformed_locations_exit_2_and_nothing_is_dropped() {
    for path in [
        "../outside",
        "C:\\work\\specs",
        "C:/work/specs",
        "/abs/specs",
        "specs/*.md",
        "specs/",
        "./specs",
        "specs//old",
        "",
    ] {
        let (code, _) = refusal(&["search", "x", "--path", path]);
        assert_eq!(code, "invalid_location", "{path:?}");
    }
    for base in ["", "group:", "folder:  "] {
        assert_eq!(
            refusal(&["search", "x", "--in", base]).0,
            "invalid_location",
            "{base:?}"
        );
    }
    assert_eq!(
        refusal(&["search", "x", "--path", "specs", "--path", "specs"]).0,
        "invalid_location"
    );
    assert_eq!(refusal(&["read", "../secret.txt"]).0, "invalid_location");
    assert_eq!(refusal(&["read", "."]).0, "invalid_location");
    assert_eq!(refusal(&["overview", "--at", "/etc"]).0, "invalid_location");
}

/// Only the program name differs here, after shell tokenization, so this
/// covers the parser and its output, not the managed `rk` shortcut's own
/// quoting and forwarding. The phase pair runs the real `rk` and `airk`.
#[test]
fn the_program_name_does_not_change_parsing_or_output() {
    let cases: [&[&str]; 4] = [
        &["search", "Résumé \"quoted\"", "--json"],
        &["find", "name"],
        &["map"],
        &["read", "a b.txt", "--lines", "9:1"],
    ];
    for arguments in cases {
        let airk = run_as("airk", arguments, b"");
        for program in ["rk", r"C:\tools\rk.exe", "/usr/local/bin/rk"] {
            assert_eq!(
                run_as(program, arguments, b""),
                airk,
                "{program} {arguments:?}"
            );
        }
    }
}

#[test]
fn strict_fails_with_its_data_and_an_empty_complete_success_stands() {
    let search = checked(&["search", "PAY-1047", "--strict"])
        .unwrap()
        .request;
    let complete = StrictObservation {
        coverage: Some(CoverageState::Complete),
        freshness: Some(IndexFreshness::Current),
        citations: 0,
        verified_citations: 0,
        source_matches: None,
    };
    let empty = native(COMPLETE_STATUS, json!({"results": []}), None);
    assert_eq!(check(&search, &complete, empty.clone()).unwrap(), empty);
    let next_page = native(
        COMPLETE_STATUS,
        json!({"results": [{"ref": "ref_1"}]}),
        Some("p_next"),
    );
    let one_page = StrictObservation {
        citations: 1,
        verified_citations: 1,
        ..complete
    };
    assert_eq!(
        check(&search, &one_page, next_page.clone()).unwrap(),
        next_page,
        "a further page is not a failure"
    );

    for (observation, needs) in [
        (
            StrictObservation {
                coverage: Some(CoverageState::Partial),
                ..complete
            },
            "complete coverage",
        ),
        (
            StrictObservation {
                freshness: Some(IndexFreshness::ChangesDetected),
                ..complete
            },
            "current index freshness",
        ),
        (
            StrictObservation {
                freshness: None,
                ..complete
            },
            "current index freshness",
        ),
        (
            StrictObservation {
                citations: 2,
                verified_citations: 1,
                ..complete
            },
            "verified citations",
        ),
    ] {
        let partial = native(PARTIAL_STATUS, json!({"results": [{"ref": "ref_1"}]}), None);
        let failure = check(&search, &observation, partial.clone()).unwrap_err();
        assert_eq!(failure.class, ExitClass::Refused);
        assert_eq!(failure.error.code, "strict_unmet");
        assert!(
            failure.error.message.contains(needs),
            "{}",
            failure.error.message
        );
        assert_eq!(
            failure.data,
            Some(partial.clone()),
            "the permitted data is kept"
        );
        // The kept data stays flat: status fields, then the results.
        let line: Value = serde_json::from_str(&failure.reply("search").to_line()).unwrap();
        let expected: Value = serde_json::from_str(&format!(
            "{{\"schema\":\"airk.cli/1\",\"ok\":false,\"command\":\"search\",\"data\":{{{},\"results\":[{{\"ref\":\"ref_1\"}}]}},\"error\":{{\"code\":\"strict_unmet\",\"retryable\":false,\"message\":{}}}}}",
            &PARTIAL_STATUS[1..PARTIAL_STATUS.len() - 1],
            json!(failure.error.message)
        ))
        .unwrap();
        assert_eq!(line, expected);
    }
    let relaxed = checked(&["search", "PAY-1047"]).unwrap().request;
    let stale = StrictObservation {
        freshness: Some(IndexFreshness::Unknown),
        ..complete
    };
    assert!(
        check(&relaxed, &stale, native(COMPLETE_STATUS, json!({}), None)).is_ok(),
        "only --strict checks"
    );

    let read = checked(&["read", "src/csv.rs", "--lines", "1:2", "--strict"])
        .unwrap()
        .request;
    let matched = StrictObservation {
        source_matches: Some(true),
        ..StrictObservation::default()
    };
    assert!(
        check(&read, &matched, native(COMPLETE_STATUS, json!({}), None)).is_ok(),
        "an exact read needs only its own source"
    );
    let changed = StrictObservation {
        source_matches: Some(false),
        ..complete
    };
    assert!(
        check(&read, &changed, native(COMPLETE_STATUS, json!({}), None))
            .unwrap_err()
            .error
            .message
            .contains("a matching source")
    );
    let verify = checked(&["verify", map::LINE, "--strict"]).unwrap().request;
    assert!(
        check(
            &verify,
            &StrictObservation::default(),
            native(COMPLETE_STATUS, json!({}), None)
        )
        .is_err()
    );
}

/// Row 21: every removed command path with its current command. `None` has no
/// replacement. Written from the reviewed management map, not from the code.
const RETIRED: &[(&str, Option<&str>)] = &[
    ("admin", Some("airk open admin")),
    ("admin url", Some("airk open admin --url")),
    ("agents", Some("airk mcp status")),
    (
        "agents connect",
        Some("airk mcp connect <client> --in <folder-or-group>"),
    ),
    ("agents hooks", None),
    ("agents manual", Some("airk mcp config <client>")),
    ("agents remove", Some("airk mcp disconnect <client>")),
    (
        "agents repair",
        Some("airk mcp connect <client> --in <folder-or-group>"),
    ),
    ("agents sessions", None),
    ("agents silence", None),
    ("agents skills", Some("airk skills list")),
    ("case", None),
    ("citation", Some("airk verify <citation>")),
    ("citation open", Some("airk read <path>")),
    ("citation snapshot", None),
    (
        "code-facts",
        Some("airk search <name> --match exact --kind definition --detail"),
    ),
    ("configure", None),
    ("context", Some("airk read <path> --lines <start>:<end>")),
    ("facts", Some("airk overview --focus requirements")),
    ("feedback", None),
    ("files", Some("airk search <name> --kind file")),
    ("find", Some("airk search <query>")),
    (
        "folder approve",
        Some("airk folder add <path> --name <name> --apply <request-id>"),
    ),
    ("folder receipt", Some("airk doctor --request <request-id>")),
    ("folders", Some("airk folder tree --in <folder-or-group>")),
    ("imports", Some("airk overview --focus dependencies")),
    ("info", Some("airk read <path> --outline")),
    ("init", Some("airk folder add <path> --name <name>")),
    (
        "index watch status",
        Some("airk index status --in <folder-or-group>"),
    ),
    ("inspect", Some("airk index status --in <folder-or-group>")),
    ("jobs", Some("airk job list")),
    ("jobs cancel", Some("airk job cancel <job-id>")),
    ("jobs get", Some("airk job show <job-id>")),
    ("jobs retry", Some("airk index refresh --in <folder>")),
    ("library", Some("airk folder list")),
    ("library change", Some("airk folder edit <folder>")),
    ("library describe", None),
    (
        "library rename",
        Some("airk folder edit <folder> --rename <name>"),
    ),
    ("library retire", Some("airk folder remove <folder>")),
    (
        "library set-create",
        Some("airk group create <name> --member <folder>"),
    ),
    ("library set-delete", Some("airk group remove <group>")),
    (
        "library set-rename",
        Some("airk group edit <group> --rename <name>"),
    ),
    (
        "library setup",
        Some("airk folder add <path> --name <name>"),
    ),
    (
        "library setup-apply",
        Some("airk folder add <path> --name <name> --apply <request-id>"),
    ),
    ("library show", Some("airk folder show <folder>")),
    ("outline", Some("airk read <path> --outline")),
    ("parse", Some("airk batch --input <file>")),
    ("progress", Some("airk index status --in <folder-or-group>")),
    ("project", Some("airk group show <group>")),
    ("projects", Some("airk folder list")),
    (
        "read-document",
        Some("airk read <path> --sheet <name> --range <cells>"),
    ),
    ("records", None),
    (
        "refs",
        Some("airk search <name> --match exact --kind reference"),
    ),
    ("related", Some("airk map <target>")),
    ("relationships", Some("airk map <target> --focus trace")),
    ("result", None),
    ("rotate", None),
    ("scope", Some("airk search <query> --in <folder-or-group>")),
    (
        "scope default",
        Some("airk group default --workspace <path> --in <folder-or-group>"),
    ),
    ("scope defaults", Some("airk mcp status")),
    ("scope resolve", Some("airk search <query> --json")),
    ("service inventory", Some("airk doctor")),
    ("service login", Some("airk service settings")),
    ("service purge", Some("airk open diagnostics")),
    ("service purge-plan", Some("airk open diagnostics")),
    ("settings", Some("airk open admin")),
    (
        "symbol",
        Some("airk search <name> --match exact --kind definition"),
    ),
    ("tests", Some("airk map <target> --focus tests")),
    ("tools", Some("airk help --all")),
    (
        "tools call",
        Some("airk search <query> --in <folder-or-group>"),
    ),
    ("tools shell", Some("airk batch --input <file>")),
    ("trail", None),
    ("usage", None),
    ("workbench", Some("airk open workbench")),
];

#[test]
fn every_retired_command_exits_2_before_any_service_contact() {
    assert_eq!(crate::contract::retired::RETIRED_COMMANDS, RETIRED);
    let missing = std::env::temp_dir().join("airkctl-t08-no-such-control-root");
    for (name, hint) in RETIRED {
        let sentence = match hint {
            Some(hint) => format!("Use \"{hint}\" instead."),
            None => "Nothing replaces it.".into(),
        };
        let hint = hint.unwrap_or("airk help");
        // Arguments that the old command accepted and the new parser would refuse.
        let mut line = vec!["--service-runtime-dir", missing.to_str().unwrap()];
        line.extend(name.split(' '));
        line.extend(["x", "--bogus", "--json"]);
        let (code, stdout, stderr) = airk(&line);
        assert_eq!(code, 2, "{name}");
        assert_eq!(stderr, "");
        assert_eq!(
            envelope(&stdout),
            json!({"schema": "airk.cli/1", "ok": false, "command": name, "error": {
                "code": "command_removed",
                "retryable": false,
                "message": format!("\"airk {name}\" was removed in AIRK 1.10. {sentence}"),
                "hint": hint,
            }}),
            "{name}"
        );
        // An old script reads the refusal from --output json too.
        let mut line = vec!["--output", "json"];
        line.extend(name.split(' '));
        let (code, stdout, stderr) = airk(&line);
        assert_eq!((code, stderr.as_str()), (2, ""), "{name}");
        assert_eq!(envelope(&stdout)["error"]["code"], "command_removed");
        // At a terminal.
        let (code, stdout, stderr) = airk(&name.split(' ').collect::<Vec<_>>());
        assert_eq!((code, stdout.as_str()), (2, ""), "{name}");
        assert_eq!(
            stderr,
            format!("airk: \"airk {name}\" was removed in AIRK 1.10. {sentence}\nTry: {hint}\n")
        );
    }
    // A removed subcommand without a line of its own takes its family's.
    let (code, stdout, _) = airk(&["agents", "list", "--json"]);
    assert_eq!(code, 2);
    let reply = envelope(&stdout);
    assert_eq!(
        (reply["command"].as_str(), reply["error"]["hint"].as_str()),
        (Some("agents"), Some("airk mcp status"))
    );
    let (code, stdout, _) = airk(&["map", "--json"]);
    assert_eq!(code, 2);
    let reply = envelope(&stdout);
    assert_eq!(
        (
            reply["error"]["code"].as_str(),
            reply["error"]["hint"].as_str()
        ),
        (Some("command_removed"), Some("airk overview"))
    );
    // A retired word below a kept command is that command's own argument.
    for line in [["search", "settings"], ["help", "library"]] {
        let (_, stdout, stderr) = airk(&line);
        assert!(!(stdout + &stderr).contains("was removed"), "{line:?}");
    }
}

/// Removed options, by hand from the management map: the command that is named
/// in the refusal and its replacement.
#[test]
fn a_retired_option_names_its_own_replacement() {
    let refresh = Some("airk index refresh --in <folder-or-group>");
    let export = Some("airk service logs --export <file>");
    for (line, command, named, hint) in [
        (&["index"][..], "index", "index", refresh),
        (&["index", "--index", "idx_1"], "index", "index", refresh),
        (&["index", "--full"], "index", "index --full", refresh),
        (
            &["index", "--full", "--help"],
            "index",
            "index --full",
            refresh,
        ),
        // The Help switch hides nothing, wherever it stands.
        (
            &["index", "--help", "--full"],
            "index",
            "index --full",
            refresh,
        ),
        (
            &["service", "--help", "logs", "--raw"],
            "service logs",
            "service logs --raw",
            Some("airk open diagnostics"),
        ),
        (
            &["service", "logs", "--raw", "--help"],
            "service logs",
            "service logs --raw",
            Some("airk open diagnostics"),
        ),
        (
            &["--help", "library", "list", "-h", "--kind", "projects"],
            "library list",
            "library list --kind projects",
            Some("airk group list"),
        ),
        (
            &["library", "--help", "change"],
            "library change",
            "library change",
            Some("airk folder edit <folder>"),
        ),
        (
            &["library", "change", "-h"],
            "library change",
            "library change",
            Some("airk folder edit <folder>"),
        ),
        (
            &["library", "list", "--kind", "projects"],
            "library list",
            "library list --kind projects",
            Some("airk group list"),
        ),
        (
            &["library", "list", "--kind=memberships"],
            "library list",
            "library list --kind memberships",
            Some("airk group list"),
        ),
        (
            &["library", "list", "--kind", "sources"],
            "library list",
            "library list --kind sources",
            Some("airk folder show <folder>"),
        ),
        (
            &["library", "list", "--kind", "grants"],
            "library list",
            "library list --kind grants",
            None,
        ),
        (
            &["library", "list", "--kind", "indexes"],
            "library",
            "library",
            Some("airk folder list"),
        ),
        (
            &["library", "show", "--set", "prj_1"],
            "library show",
            "library show --set",
            Some("airk group show <group>"),
        ),
        (
            &["library", "show", "--index", "idx_1"],
            "library show",
            "library show",
            Some("airk folder show <folder>"),
        ),
        (
            &["open", "--page", "folders"],
            "open",
            "open --page",
            Some("airk open admin"),
        ),
        (
            &["open", "--page", "diagnostics"],
            "open",
            "open --page diagnostics",
            Some("airk open diagnostics"),
        ),
        (&["open", "--path", "x"], "open", "open --path", None),
        (
            &["service", "logs", "--all"],
            "service logs",
            "service logs --all",
            export,
        ),
        (
            &["service", "logs", "--output-file", "x"],
            "service logs",
            "service logs --output-file",
            export,
        ),
        (
            &["service", "logs", "--raw"],
            "service logs",
            "service logs --raw",
            Some("airk open diagnostics"),
        ),
    ] {
        let sentence = match hint {
            Some(hint) => format!("Use \"{hint}\" instead."),
            None => "Nothing replaces it.".into(),
        };
        let (code, stdout, stderr) = airk(&[line, &["--json"]].concat());
        assert_eq!((code, stderr.as_str()), (2, ""), "{line:?}");
        assert_eq!(
            envelope(&stdout),
            json!({"schema": "airk.cli/1", "ok": false, "command": command, "error": {
                "code": "command_removed",
                "retryable": false,
                "message": format!("\"airk {named}\" was removed in AIRK 1.10. {sentence}"),
                "hint": hint.unwrap_or("airk help"),
            }}),
            "{line:?}"
        );
    }
}

/// The selection and output options that every command had are refused before
/// the parser prints its Help, and the hint is about the command at hand.
#[test]
fn a_retired_selection_option_is_refused_before_help() {
    for (line, command, option, hint) in [
        (
            &["search", "x", "--output", "json", "--help"][..],
            "search",
            "--output",
            "airk search --json",
        ),
        (
            &["--output=json", "version"],
            "version",
            "--output",
            "airk version --json",
        ),
        (
            &["search", "x", "--index", "idx_1"],
            "search",
            "--index",
            "airk search --in <folder-or-group>",
        ),
        (
            &["index", "status", "--root", "."],
            "index status",
            "--root",
            "airk index status --in <folder-or-group>",
        ),
        (
            &["doctor", "--index", "idx_1"],
            "doctor",
            "--index",
            "airk doctor --in <folder-or-group>",
        ),
        (
            &["job", "show", "--runtime-dir", "x"],
            "job show",
            "--runtime-dir",
            "airk job show --help",
        ),
    ] {
        let (code, stdout, stderr) = airk(&[line, &["--json"]].concat());
        assert_eq!((code, stderr.as_str()), (2, ""), "{line:?}");
        let reply = envelope(&stdout);
        assert_eq!(reply["command"], command, "{line:?}");
        assert_eq!(reply["error"]["code"], "usage");
        assert_eq!(reply["error"]["hint"], hint, "{line:?}");
        let message = reply["error"]["message"].as_str().unwrap();
        assert!(
            message.starts_with(&format!("{option} was removed in AIRK 1.10.")),
            "{message}"
        );
    }
}

/// What stays: Help of current commands, text that only looks like an option,
/// an option that a command defines itself, and the private commands.
#[test]
fn current_forms_are_not_taken_for_retired_ones() {
    for line in [
        &["index", "--help"][..],
        &["index", "-h"],
        &["search", "--help"],
    ] {
        let (code, stdout, stderr) = airk(line);
        assert_eq!((code, stderr.as_str()), (0, ""), "{line:?}");
        assert!(stdout.contains("Usage: airk"), "{line:?}");
    }
    let removed = |line: &[&str]| {
        let line: Vec<_> = line.iter().map(OsString::from).collect();
        crate::contract::retired::removed(&line, &Cli::command())
            .map(|(command, failure)| (command, failure.error.code))
    };
    for line in [
        &["search", "--", "--output"][..],
        &["search", "--continue", "--root", "x"],
        &["service", "--help", "logs"],
        &["service", "--help", "--", "logs", "--raw"],
        &["service", "logs", "--help", "--export", "--raw"],
        &["search", "settings", "--json"],
        &["group", "default", "--workspace", "x", "--in", "Docs"],
        &["index", "watch", "on", "--in", "Docs"],
        &["index", "status", "--in", "Docs"],
        &["open", "admin", "--url"],
        &["agents", "hooks", "remove-all", "--output", "json"],
        &[
            "service",
            "health",
            "--output",
            "json",
            "--runtime-dir",
            "x",
        ],
    ] {
        assert_eq!(removed(line), None, "{line:?}");
    }
}

/// `airk` alone is a question, not a mistake: the short Help on stdout.
#[test]
fn no_arguments_print_the_short_help() {
    let (code, stdout, stderr) = airk(&[]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    assert!(stdout.starts_with("AIRK: search, read and manage your indexed folders\n"));
    for expected in [
        "Usage: airk",
        "\n  search ",
        "airk folder add <path> --name <name>",
    ] {
        assert!(stdout.contains(expected), "{expected}");
    }
    assert_eq!(stdout, airk(&["-h"]).1);
}

/// A refused path or query stays out of every error, in each format and in a
/// batch: errors are logged and shared.
#[test]
fn an_error_never_repeats_a_refused_path_or_query() {
    const SECRET: &str = "zanzibar";
    let path = |rest: &str| format!("C:\\{SECRET}\\{rest}");
    let (absolute, upward) = (path("a.rs"), format!("../{SECRET}"));
    let dashed = format!("--{SECRET} and more");
    let lines: Vec<Vec<&str>> = vec![
        vec!["read", &absolute],
        vec!["read", &upward],
        vec!["read", "a.rs", "--lines", SECRET],
        vec!["read", "a.xlsx", "--sheet", "S", "--range", SECRET],
        vec!["search", "x", "--in", "folder: \u{7} zanzibar"],
        vec!["search", "x", "--path", &absolute],
        vec!["search", "x", "--repo", &upward],
        vec!["search", "x", "--exclude-path", &absolute],
        vec!["search", "x", "--timeout", SECRET],
        vec!["search", "x", "--markdown", "--select", SECRET],
        vec!["search", "x", "--ext", SECRET],
        vec!["search", "x", "--limit", SECRET],
        vec!["search", "x", "--match", SECRET],
        vec!["search", "x", &absolute],
        vec!["search", &dashed],
        vec!["search", "x", "--json=zanzibar"],
        vec![SECRET],
        vec!["folder", SECRET],
        vec![
            "folder",
            "edit",
            "Docs",
            "--exclude",
            &absolute,
            "--preview",
        ],
        vec![
            "folder",
            "edit",
            "Docs",
            "--mcp-exclude",
            &absolute,
            "--preview",
        ],
        vec![
            "folder",
            "edit",
            "Docs",
            "--rename",
            "zanzibar\u{7}",
            "--preview",
        ],
        vec!["folder", "add", ".", "--name", "zanzibar\u{7}", "--preview"],
        vec!["folder", "tree", "--in", "Docs", "--parent", &absolute],
        vec!["group", "create", "G", "--path", &absolute, "--preview"],
        vec!["group", "edit", "G", "--remove", SECRET, "--preview"],
        vec!["job", "show", SECRET],
        vec!["job", "wait", "00", "--timeout", SECRET],
        vec!["batch", "--in", "Docs", "--input", "zanzibar.jsonl"],
        vec!["help", "zanzibar"],
    ];
    for line in &lines {
        for format in [&["--json"][..], &[]] {
            // Before the arguments, so that a refused one cannot hide it.
            let (command, rest) = line.split_at(1);
            let line = [command, rest, format].concat();
            let (code, stdout, stderr) = airk(&line);
            assert_eq!(code, 2, "{line:?}: {stdout}{stderr}");
            assert!(
                !(stdout.clone() + &stderr).contains(SECRET),
                "{line:?}: {stdout}{stderr}"
            );
        }
    }
    for request in [
        r#"{"id":"a","command":"zanzibar"}"#,
        r#"{"id":"a","command":"search","args":{"query":"x","match":"zanzibar"}}"#,
        r#"{"id":"a","command":"search","args":{"query":["zanzibar"]}}"#,
        r#"{"id":"a","command":"search","args":{"query":"x","zanzibar":1}}"#,
        r#"{"id":"a","command":"search","args":{"query":"x","ext":"zanzibar"}}"#,
        r#"{"id":"a","command":"read","args":{"path":"C:\\zanzibar"}}"#,
        r#"{"id":"a","zanzibar":1,"command":"search"}"#,
        r#"{"id":"a","zanzibar":1,"zanzibar":2}"#,
        r#"zanzibar"#,
    ] {
        let line = ["batch", "--in", "Docs", "--input", "-"];
        let (code, stdout, stderr) = run_as("airk", &line, request.as_bytes());
        assert_eq!((code, stderr.as_str()), (2, ""), "{request}");
        assert!(!stdout.contains(SECRET), "{stdout}");
    }
}

#[test]
fn select_takes_distinct_positions_on_the_current_page() {
    assert_eq!(parse_select("4,1", 8).unwrap(), [1, 4]);
    assert_eq!(parse_select(" 2 , 3 ", 8).unwrap(), [2, 3]);
    for invalid in ["0", "9", "1,1", "1,,2", "a", "", "-1", "1.5", "1;2"] {
        let failure = parse_select(invalid, 8).unwrap_err();
        assert_eq!(
            (failure.class, failure.error.code.as_str()),
            (ExitClass::Usage, "invalid_select"),
            "{invalid:?}"
        );
    }
    assert_eq!(
        checked(&[
            "search",
            "x",
            "--markdown",
            "--select",
            "12",
            "--limit",
            "12"
        ])
        .unwrap()
        .select,
        Some(vec![12])
    );
    assert_eq!(
        refusal(&["search", "x", "--markdown", "--select", "9"]).0,
        "invalid_select"
    );
    assert_eq!(
        refusal(&["map", "t", "--markdown", "--select", "5"]).0,
        "invalid_select",
        "map pages hold 4 by default"
    );
    assert_eq!(
        checked(&["map", "t", "--markdown", "--select", "4"])
            .unwrap()
            .format,
        Format::Markdown
    );
    // --select needs --markdown, and is not an option of read.
    assert_eq!(airk(&["search", "x", "--select", "1"]).0, 2);
    assert_eq!(airk(&["read", "a.md", "--markdown", "--select", "1"]).0, 2);
    // After the reply: a position beyond the returned page is refused too.
    assert!(select_on_page(&[1, 4], 4).is_ok());
    assert_eq!(
        select_on_page(&[1, 4], 3).unwrap_err().error.code,
        "invalid_select"
    );
}

#[test]
fn refresh_is_offered_only_for_whole_folder_search_and_map() {
    let ok = checked(&[
        "search",
        "settlement date",
        "--in",
        "group:Payments",
        "--refresh",
    ])
    .unwrap();
    assert!(ok.refresh);
    assert!(
        checked(&["map", "settlement_date", "--refresh", "--strict", "--json"])
            .unwrap()
            .refresh
    );
    for arguments in [
        &["search", "x", "--refresh", "--continue", "p_1"][..],
        &["search", "x", "--refresh", "--path", "specs"],
        &["map", "t", "--refresh", "--repo", "."],
        &["map", "t", "--refresh", "--exclude-path", "Drafts"],
    ] {
        assert_eq!(refusal(arguments).0, "refresh_refused", "{arguments:?}");
    }
    for read in [
        &["read", "a.md", "--refresh"][..],
        &["overview", "--refresh"],
        &["verify", "ref_1", "--refresh"],
    ] {
        assert_eq!(airk(read).0, 2, "{read:?}");
    }
}

#[test]
fn the_reads_refuse_the_1_9_selection_and_output_options() {
    for arguments in [
        &["search", "x", "--output", "json"][..],
        &["--output", "text", "search", "x"],
        &["--root", ".", "search", "x"],
        &["--collection", "default", "read", "a.md"],
        &["--service-project", &"ab".repeat(32), "verify", "ref_1"],
        &["--data-dir", "D:/data", "overview"],
    ] {
        let (code, stdout, stderr) = airk(arguments);
        assert_eq!(code, 2, "{arguments:?}");
        // A script that still asks for the earlier JSON reads the refusal in it.
        let json = arguments.contains(&"json");
        assert_eq!((stdout.is_empty(), stderr.is_empty()), (!json, json));
        assert!(
            (stdout + &stderr).contains("was removed in AIRK 1.10."),
            "{arguments:?}"
        );
    }
    // The parser no longer knows the 1.9 project option.
    let (code, _, stderr) = airk(&["search", "x", "--project", "prj_1"]);
    assert_eq!(code, 2);
    assert!(stderr.contains("--project"), "{stderr}");
    let (code, stdout, _) = airk(&["search", "x", "--root", ".", "--json"]);
    assert_eq!(code, 2);
    assert_eq!(
        envelope(&stdout)["error"]["hint"],
        "airk search --in <folder-or-group>"
    );
    // A batch always answers in JSON, even without --json.
    let (code, stdout, stderr) = airk(&["batch", "--input", "-", "--root", "."]);
    assert_eq!((code, stderr.as_str()), (2, ""));
    let reply = envelope(&stdout);
    assert_eq!(reply["command"], "batch");
    assert_eq!(reply.get("id"), None);
    assert_eq!(reply["error"]["code"], "usage");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("--root was removed in AIRK 1.10.")
    );
}

#[test]
fn read_selectors_follow_the_document_rules() {
    for valid in [
        &["read", "src/csv.rs", "--lines", "81:97"][..],
        &["read", "Plan.docx", "--outline"],
        &["read", "Deck.pptx", "--slide", "4"],
        &["read", "Plan.docx", "--table", "2", "--row", "3"],
        &["read", "Plan.docx", "--block", "12"],
        &[
            "read",
            "Payments.xlsx",
            "--sheet",
            "Payouts",
            "--row",
            "18",
            "--column",
            "Field",
        ],
        &[
            "read",
            "Payments.xlsx",
            "--sheet",
            "Payouts",
            "--range",
            "B18:D18",
        ],
        &[
            "read",
            "Payments.xlsx",
            "--sheet",
            "Payouts",
            "--column",
            "Field",
            "--phrase",
            "PAY-1047",
        ],
        &["read", "--ref", map::LINE],
    ] {
        checked(valid).unwrap_or_else(|failure| panic!("{valid:?}: {}", failure.error.message));
    }
    for (invalid, code) in [
        (&["read"][..], "invalid_argument"),
        (&["read", "a.md", "--lines", "0:3"][..], "invalid_argument"),
        (&["read", "a.md", "--lines", "9:1"][..], "invalid_argument"),
        (
            &["read", "a.md", "--lines", "81-97"][..],
            "invalid_argument",
        ),
        (
            &["read", "a.md", "--lines", "1:2", "--section", "x"][..],
            "incompatible_selectors",
        ),
        (
            &["read", "a.md", "--outline", "--phrase", "x"][..],
            "incompatible_selectors",
        ),
        (
            &["read", "a.md", "--outline", "--detail"][..],
            "incompatible_selectors",
        ),
        (
            &["read", "--ref", map::LINE, "--lines", "1:2"][..],
            "incompatible_selectors",
        ),
        (
            &["read", "a.xlsx", "--row", "3"][..],
            "incompatible_selectors",
        ),
        (
            &[
                "read", "a.xlsx", "--sheet", "S", "--row", "3", "--range", "A3",
            ][..],
            "incompatible_selectors",
        ),
        (
            &["read", "a.xlsx", "--range", "A1"][..],
            "incompatible_selectors",
        ),
        (
            &["read", "a.xlsx", "--column", "Field"][..],
            "incompatible_selectors",
        ),
        (
            &["read", "a.docx", "--table", "1", "--section", "x"][..],
            "incompatible_selectors",
        ),
        (
            &["read", "a.xlsx", "--sheet", "S", "--range", "D18:A1"][..],
            "invalid_argument",
        ),
        (
            &["read", "a.xlsx", "--sheet", " ", "--range", "A1"][..],
            "invalid_argument",
        ),
        (&["verify", "ref with space"][..], "reference_invalid"),
        (&["search", " "][..], "invalid_argument"),
        (&["search", "two\nlines"][..], "invalid_argument"),
        (
            &["search", "x", "--max-bytes", "16383"][..],
            "invalid_argument",
        ),
        (
            &["read", "a.md", "--max-bytes", "1048577"][..],
            "invalid_argument",
        ),
        (
            &["read", "a.rs", "--lines", "1:2001"][..],
            "invalid_argument",
        ),
        (&["search", "x", "--ext", "xlsx"][..], "invalid_argument"),
        (&["search", "x", "--ext", ".XLSX"][..], "invalid_argument"),
        (
            &["search", "x", "--type", "code", "--type", "code"][..],
            "invalid_argument",
        ),
    ] {
        assert_eq!(refusal(invalid).0, code, "{invalid:?}");
    }
    checked(&["read", "a.rs", "--lines", "1:2000"]).unwrap();
    for bytes in ["16384", "1048576"] {
        checked(&["search", "x", "--max-bytes", bytes]).unwrap();
    }
    assert_eq!(refusal(&["search", &"x".repeat(513)]).0, "invalid_argument");
    checked(&["search", &"x".repeat(512)]).unwrap();
    for clap_refusal in [
        &["read", "a.md", "--slide", "0"][..],
        // The native search takes one kind.
        &["search", "x", "--kind", "file", "--kind", "text"],
        &["read", "a.md", "--start-line", "1"],
        &["read", "a.md", "--ref", "ref_1"],
        &["search", "x", "--limit", "33"],
        &["search", "x", "--sort", "newest"],
        &["map", "t", "--focus", "components"],
        &["overview", "--focus", "callers"],
        &["map", "t", "--change", "rename it"],
        &["overview", "core", "--at", "src/lib.rs"],
    ] {
        assert_eq!(airk(clap_refusal).0, 2, "{clap_refusal:?}");
    }
}

#[test]
fn each_read_declares_exactly_its_options() {
    use clap::CommandFactory;
    let common = [
        "in",
        "path",
        "repo",
        "exclude-path",
        "json",
        "markdown",
        "timeout",
        "strict",
        "detail",
        "max-bytes",
    ];
    let results = [
        "type",
        "exclude-type",
        "language",
        "ext",
        "exclude-ext",
        "code-only",
        "hide-documents",
        "sort",
        "limit",
        "continue",
    ];
    let expected: [(&str, Vec<&str>); 5] = [
        (
            "search",
            [
                &["expr", "match", "kind", "refresh", "select"][..],
                &results,
            ]
            .concat(),
        ),
        (
            "map",
            [&["change", "focus", "refresh", "select"][..], &results].concat(),
        ),
        (
            "read",
            vec![
                "ref", "lines", "outline", "section", "slide", "block", "table", "row", "sheet",
                "range", "column", "phrase", "continue",
            ],
        ),
        ("overview", vec!["brief", "at", "focus", "continue"]),
        ("verify", vec![]),
    ];
    let globals = [
        "output",
        "service-runtime-dir",
        "service-project",
        "project",
        "root",
        "data-dir",
        "collection",
        "fixture-i4-root",
        "help",
    ];
    let mut root = Cli::command();
    root.build();
    for (name, own) in expected {
        let command = root.find_subcommand(name).unwrap();
        let mut declared: Vec<&str> = command
            .get_arguments()
            .filter_map(|argument| argument.get_long())
            .filter(|long| !globals.contains(long))
            .collect();
        declared.sort_unstable();
        let mut wanted: Vec<&str> = own.into_iter().chain(common).collect();
        wanted.sort_unstable();
        assert_eq!(declared, wanted, "{name}");
    }
    let batch = root.find_subcommand("batch").unwrap();
    let mut declared: Vec<&str> = batch
        .get_arguments()
        .filter_map(|argument| argument.get_long())
        .filter(|long| !globals.contains(long))
        .collect();
    declared.sort_unstable();
    assert_eq!(
        declared,
        ["exclude-path", "in", "input", "path", "repo", "timeout"]
    );
}

#[test]
fn batch_checks_its_whole_input_before_any_read() {
    let good =
        b"{\"id\":\"writer\",\"command\":\"map\",\"args\":{\"target\":\"settlement_date\"}}\n";
    let (code, stdout, stderr) = run_as(
        "airk",
        &["batch", "--in", "group:Payments", "--input", "-"],
        good,
    );
    // The input is good, so the batch goes on to its service: none is installed.
    assert_eq!(
        (code, stderr.as_str()),
        (ExitClass::ServiceMissing.code(), "")
    );
    let reply = envelope(&stdout);
    assert_eq!(reply["command"], "batch");
    assert_eq!(reply.get("id"), None);

    let mixed = b"{\"id\":\"a\",\"command\":\"map\",\"args\":{\"target\":\"t\"}}\n{\"id\":\"b\",\"command\":\"search\",\"args\":{\"query\":\"x\",\"in\":\"group:Other\"}}\n";
    let (code, stdout, _) = run_as("airk", &["batch", "--input", "-"], mixed);
    assert_eq!(code, 2);
    let reply = envelope(&stdout);
    assert_eq!(reply["error"]["code"], "batch_invalid");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("Line 2 (id \"b\")")
    );
    assert_eq!(reply.get("id"), None, "a whole-batch refusal is not a line");

    // Every refusal of a recognized batch is one JSON document on stdout,
    // with command "batch" and no id, whether the parser or a later check
    // refused it, and whether or not --json was given.
    for (arguments, code) in [
        (
            &["batch", "--input", "-", "--timeout", "121s"][..],
            "invalid_argument",
        ),
        (
            &["batch", "--input", "-", "--path", "../x"],
            "invalid_location",
        ),
        (&["batch", "--input", "-", "--markdown"], "usage"),
        (&["batch", "--input", "-", "--refresh"], "usage"),
        (&["batch", "--input", "-", "--json"], "usage"),
        (&["batch", "--input", "-", "--output", "json"], "usage"),
        (&["batch"], "usage"),
        (&["batch", "--in"], "usage"),
    ] {
        let (exit, stdout, stderr) = run_as("airk", arguments, good);
        assert_eq!((exit, stderr.as_str()), (2, ""), "{arguments:?}");
        let reply = envelope(&stdout);
        assert_eq!(reply["command"], "batch", "{arguments:?}");
        assert_eq!(reply.get("id"), None, "{arguments:?}");
        assert_eq!(reply["error"]["code"], code, "{arguments:?}");
    }
    let missing = std::env::temp_dir().join("airkctl-t08-no-such-batch.jsonl");
    let (exit, stdout, stderr) = airk(&["batch", "--input", missing.to_str().unwrap()]);
    assert_eq!((exit, stderr.as_str()), (2, ""));
    let reply = envelope(&stdout);
    assert_eq!(reply["error"]["code"], "batch_input_unreadable");
    assert_eq!(reply.get("id"), None);

    // A zero byte budget on a later line refuses the whole batch: no read starts.
    let zero = b"{\"id\":\"a\",\"command\":\"overview\"}\n{\"id\":\"b\",\"command\":\"search\",\"args\":{\"query\":\"x\",\"max_bytes\":0}}\n";
    let (exit, stdout, stderr) = run_as("airk", &["batch", "--input", "-"], zero);
    assert_eq!((exit, stderr.as_str()), (2, ""));
    let reply = envelope(&stdout);
    assert_eq!(reply["command"], "batch");
    assert_eq!(reply.get("id"), None);
    assert_eq!(reply["error"]["code"], "batch_invalid");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("Line 2 (id \"b\")")
    );
    assert_eq!(airk(&["search", "x", "--max-bytes", "0"]).0, 2);
    assert_eq!(airk(&["search", "x", "--max-bytes", "1"]).0, 2);

    // So does what a later line names wrongly.
    for (line, code) in [
        (
            r#"{"id":"b","command":"verify","args":{"citation":"ref_42"}}"#,
            "reference_invalid",
        ),
        (
            r#"{"id":"b","command":"read","args":{"ref":"ref_42"}}"#,
            "reference_invalid",
        ),
        (
            r#"{"id":"b","command":"read","args":{"path":"a.rs","outline":true,"detail":true}}"#,
            "incompatible_selectors",
        ),
    ] {
        let input = format!("{{\"id\":\"a\",\"command\":\"overview\"}}\n{line}\n");
        let (exit, stdout, stderr) = run_as("airk", &["batch", "--input", "-"], input.as_bytes());
        assert_eq!((exit, stderr.as_str()), (2, ""), "{line}");
        let reply = envelope(&stdout);
        assert_eq!(
            (&reply["error"]["code"], reply.get("id")),
            (&code.into(), None)
        );
        assert!(
            (reply["error"]["message"].as_str().unwrap()).starts_with("Line 2 (id \"b\"): "),
            "{reply}"
        );
    }

    // Explicit Help is still Help, with the limits.
    let (exit, stdout, stderr) = airk(&["batch", "--help"]);
    assert_eq!((exit, stderr.as_str()), (0, ""));
    for limit in [
        "64 requests",
        "64 KiB per line",
        "1 MiB of input",
        "8 MiB of output",
        "120 seconds",
        "next byte or end of input",
        "before or after the first byte",
    ] {
        assert!(stdout.contains(limit), "{limit}: {stdout}");
    }
}

#[test]
fn timeouts_are_whole_ms_s_or_m_up_to_120_seconds() {
    for (value, millis) in [
        ("500ms", 500),
        ("30s", 30_000),
        ("2m", 120_000),
        ("120s", 120_000),
    ] {
        assert_eq!(parse_timeout(value).unwrap().as_millis(), millis, "{value}");
    }
    for value in [
        "0s",
        "3m",
        "121s",
        "10",
        "1h",
        "-1s",
        "1.5s",
        "s",
        "",
        "18446744073709551615m",
    ] {
        assert_eq!(
            parse_timeout(value).unwrap_err().error.code,
            "invalid_argument",
            "{value:?}"
        );
    }
}

/// A folder that was never indexed is named as that, with the command that
/// shows its state. Files are counted only where the reply proves a count.
#[test]
fn coverage_gaps_say_what_is_missing_in_plain_words() {
    let id = "idx_02020202020202020202020202020202";
    for (gap, text) in [
        (
            json!({"reason": "member_unavailable", "index_id": id, "cause": "policy_applying"}),
            format!("{id}: AIRK is applying a change to this folder. Try again when its job has finished."),
        ),
        (
            json!({"reason": "member_unavailable", "index_id": id, "cause": "unrecognized"}),
            format!("{id} could not be read"),
        ),
        (
            json!({"reason": "member_unavailable", "index_id": id, "cause": "not_indexed"}),
            format!("{id} is not indexed yet (see `airk index status --in {id}`)"),
        ),
        (
            json!({"reason": "member_unavailable", "index_id": id}),
            format!("{id} could not be read"),
        ),
        (
            json!({"reason": "unsupported_format", "index_id": "idx_01010101010101010101010101010101", "files": 3}),
            "3 files in unsupported formats in Payments".into(),
        ),
        (
            json!({"reason": "unsupported_format", "index_id": "idx_01010101010101010101010101010101", "files": 1}),
            "1 file in unsupported formats in Payments".into(),
        ),
        (
            json!({"reason": "unsupported_format", "index_id": "idx_01010101010101010101010101010101"}),
            "files in unsupported formats in Payments".into(),
        ),
        (
            json!({"reason": "left_out_for_size", "index_id": "idx_01010101010101010101010101010101", "folders": 1, "paths": ["old"]}),
            "1 folder left out because of the size limit (`old`) in Payments".into(),
        ),
        (
            json!({"reason": "left_out_for_size", "index_id": "idx_01010101010101010101010101010101", "folders": 5, "paths": ["old", "runs/a"]}),
            "5 folders left out because of the size limit (`old`, `runs/a` and 3 more) in Payments"
                .into(),
        ),
        (
            json!({"reason": "left_out_for_size", "index_id": "idx_01010101010101010101010101010101"}),
            "some folders left out because of the size limit in Payments".into(),
        ),
        (
            json!({"reason": "generated_files", "index_id": "idx_01010101010101010101010101010101", "files": 60}),
            "60 files that a program wrote, such as logs or installed packages, left out in Payments"
                .into(),
        ),
        (
            json!({"reason": "generated_files", "index_id": "idx_01010101010101010101010101010101", "files": 1}),
            "1 file that a program wrote, such as logs or installed packages, left out in Payments"
                .into(),
        ),
        (
            json!({"reason": "generated_files", "index_id": "idx_01010101010101010101010101010101"}),
            "files that a program wrote, such as logs or installed packages, left out in Payments"
                .into(),
        ),
    ] {
        let mut status: Value = serde_json::from_str(PARTIAL_STATUS).unwrap();
        status["coverage_gaps"] = json!([gap]);
        let status: ReadStatus = serde_json::from_value(status).unwrap();
        assert_eq!(
            gap_text(&status, &status.coverage_gaps[0], Style::Text),
            text
        );
    }
}

#[test]
fn markdown_states_scope_revisions_gaps_freshness_and_the_subset() {
    let status: ReadStatus = serde_json::from_value(json!({
        "scope": "group:Payments",
        "members": [
            {"index_id": "idx_01010101010101010101010101010101", "name": "Exporter",
             "revision": format!("airk-r1:{}:3:{}", "1a".repeat(16), "2b".repeat(32))},
            {"index_id": "idx_02020202020202020202020202020202", "name": "Specs",
             "revision": format!("airk-r1:{}:9:{}", "3c".repeat(16), "4d".repeat(32))}
        ],
        "selection": {"include": [
            {"mode": "subtree", "at": {"index_id": "idx_01010101010101010101010101010101", "source_root_id": "src_05050505050505050505050505050505", "path": ""}},
            {"mode": "subtree", "at": {"index_id": "idx_02020202020202020202020202020202", "source_root_id": "src_06060606060606060606060606060606", "path": ""}}
        ]},
        "coverage": "partial",
        "coverage_gaps": [
            {"reason": "scan_incomplete", "index_id": "idx_02020202020202020202020202020202"},
            {"reason": "restricted"}
        ],
        "index_freshness": "current",
        "folders": [
            {"index_id": "idx_01010101010101010101010101010101", "describes": "folder",
             "state": "current", "checked_unix_ms": 1},
            {"index_id": "idx_02020202020202020202020202020202", "describes": "folder",
             "state": "current", "checked_unix_ms": 1}
        ]
    }))
    .unwrap();
    let unstated = ReadStatus {
        index_freshness: None,
        ..status.clone()
    };
    let items = [
        MarkdownItem {
            position: 1,
            title: "`src/csv.rs` lines 81 to 97".into(),
            reference: Some("ref_42".into()),
            text: "fn write_payout_row() {\n    let date = ```settlement```;\n\n}".into(),
        },
        MarkdownItem {
            position: 2,
            title: "`README.md` lines 1 to 2".into(),
            reference: None,
            text: "skipped".into(),
        },
        MarkdownItem {
            position: 3,
            title: "Payments.xlsx, sheet Payouts, D18".into(),
            reference: Some("ref_43".into()),
            text: "Settlement date".into(),
        },
    ];
    let page = MarkdownPage {
        command: "search",
        status: &status,
        total: Some(ResultTotal::AtLeast { count: 40 }),
        items: &items,
        selected: Some(&[1, 3]),
        more: true,
        notes: &["The filters hid matches in tests.".to_owned()],
    };
    let expected = format!(
        "### AIRK search\n\n- Scope: `group:Payments`\n- Revisions: `Exporter` `airk-r1:{}:3:{}`; `Specs` `airk-r1:{}:9:{}`\n- Coverage: partial; gaps: scan incomplete in `Specs`; restricted\n- Index freshness: current\n- Total: at least 40\n- Subset: positions 1, 3 of 3 on this page\n- More results: a further page exists\n- Note: The filters hid matches in tests.\n\n**Position 1.** `src/csv.rs` lines 81 to 97 (`ref_42`)\n\n````text\nfn write_payout_row() {{\n    let date = ```settlement```;\n\n}}\n````\n\n**Position 3.** Payments.xlsx, sheet Payouts, D18 (`ref_43`)\n\n```text\nSettlement date\n```\n",
        "1a".repeat(16),
        "2b".repeat(32),
        "3c".repeat(16),
        "4d".repeat(32),
    );
    assert_eq!(render(&page), expected);

    let empty = MarkdownPage {
        status: &unstated,
        items: &[],
        selected: None,
        more: false,
        total: None,
        notes: &[],
        ..page
    };
    let rendered = render(&empty);
    assert!(
        rendered.ends_with(
            "- Coverage: partial; gaps: scan incomplete in `Specs`; restricted\n\nNo results.\n"
        ),
        "{rendered}"
    );

    // Nonconsecutive and two-digit positions keep their own labels.
    let wide: Vec<MarkdownItem> = (1..=12)
        .map(|position| MarkdownItem {
            position,
            title: format!("`doc{position}.md` line {position}"),
            reference: Some(format!("ref_{position}")),
            text: format!("line {position}"),
        })
        .collect();
    let subset = MarkdownPage {
        status: &status,
        items: &wide,
        selected: Some(&[4, 12]),
        more: false,
        notes: &[],
        ..page
    };
    let rendered = render(&subset);
    assert!(
        rendered.ends_with(
            "- Subset: positions 4, 12 of 12 on this page\n\n**Position 4.** `doc4.md` line 4 (`ref_4`)\n\n```text\nline 4\n```\n\n**Position 12.** `doc12.md` line 12 (`ref_12`)\n\n```text\nline 12\n```\n"
        ),
        "{rendered}"
    );
}
