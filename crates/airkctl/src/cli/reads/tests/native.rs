// SPDX-License-Identifier: Apache-2.0
//! The everyday reads against scripted native replies. The replies are
//! hand-written wire documents of `evidence_read.rs`; the expected output is
//! written from read contract section 7 and docs/drastically-simplify/cli.md.
use super::super::{
    super::{CommandService, Context, Output, Selection, manage::Native},
    Pipe,
    native::{data, observe},
    run_read_on, target,
};
use super::*;
use crate::cli::printed::tests::{REASON, disclosed};
use crate::contract::{
    ErrorLine,
    reads::ScopeRequest,
    reply::{CliError, CliFailure},
};
use airk_core::{
    evidence_read::{EvidenceReadReply, EvidenceReadRequest},
    read_attempt::ReadClock,
    service::{ControlMethod, ControlResponse},
};
use std::collections::VecDeque;

/// A service that answers each evidence read with the next scripted reply.
pub(super) struct Scripted {
    replies: VecDeque<Value>,
    pub sent: Vec<EvidenceReadRequest>,
}

impl Pipe for &mut Scripted {
    fn send(&mut self, method: ControlMethod) -> Result<ControlResponse, ErrorLine> {
        let ControlMethod::EvidenceRead { request } = method else {
            panic!("a read sends only evidence reads")
        };
        self.sent.push(*request);
        let reply = self.replies.pop_front().expect("an unexpected read");
        Ok(serde_json::from_value(reply).expect("a native reply"))
    }

    fn native(&self) -> &dyn Native {
        panic!("only a refresh starts index work")
    }
}

pub(super) fn scripted(replies: impl IntoIterator<Item = Value>) -> Scripted {
    Scripted {
        replies: replies.into_iter().collect(),
        sent: Vec::new(),
    }
}

fn selection(arguments: &[&str]) -> Selection {
    Selection {
        control: None,
        project: None,
        root: ".".into(),
        data_dir: None,
        collection: "default".into(),
        service: CommandService::default(),
        arguments: arguments.iter().map(OsString::from).collect(),
    }
}

/// Run one read command against `service`; its exit code, stdout and stderr.
pub(super) fn ask<P: Pipe>(service: P, arguments: &[&str]) -> (u8, String, String) {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut input = std::io::empty();
    let mut io = Io {
        read_attempt: None,
        stdin: &mut input,
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window_scope: false,
    };
    let mut cx = Context {
        output: Output::Text,
        native_owner: true,
        io: &mut io,
    };
    let cli = Cli::try_parse_from(std::iter::once("airk").chain(arguments.iter().copied()))
        .unwrap_or_else(|error| panic!("{arguments:?}: {error}"));
    let (command, format, checked) = match cli.command {
        Command::Search(command) => ("search", command.output.format(), command.check()),
        Command::Read(command) => ("read", command.output.format(), command.check()),
        Command::Overview(command) => ("overview", command.output.format(), command.check()),
        Command::Map(command) => ("map", command.output.format(), command.check()),
        Command::Verify(command) => ("verify", command.output.format(), command.check()),
        _ => panic!("not a served read: {arguments:?}"),
    };
    let code = run_read_on(
        &mut cx,
        &Selection {
            control: cli.service_runtime_dir,
            ..selection(arguments)
        },
        command,
        checked,
        format,
        || Ok(service),
    );
    (
        code,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

pub(super) const PAYMENTS: &str = "idx_01010101010101010101010101010101";
const EXPORTER: &str = "idx_02020202020202020202020202020202";
pub(super) const ROOT: &str = "src_05050505050505050505050505050505";
pub(super) const REVISION: &str = "airk-r1:1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a:3:2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b";
pub(super) const HASH: &str = "0404040404040404040404040404040404040404040404040404040404040404";
const SCOPE: &str = "0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d";

fn freshness(index: &str, state: &str) -> Value {
    let mut folder = json!({
        "index_id": index, "describes": "folder", "state": state, "checked_unix_ms": 1000,
    });
    if state != "current" {
        folder["reason"] = "watch_gap".into();
    }
    folder
}

pub(in crate::cli) fn one_folder(state: &str) -> Value {
    json!({
        "scope": "folder:Payments",
        "members": [{"index_id": PAYMENTS, "name": "Payments", "revision": REVISION}],
        "selection": {"include": [{"mode": "subtree",
            "at": {"index_id": PAYMENTS, "source_root_id": ROOT, "path": ""}}]},
        "coverage": "complete",
        "index_freshness": state,
        "folders": [freshness(PAYMENTS, state)],
    })
}

/// The status of a folder tree, which states no freshness.
pub(in crate::cli) fn tree_status() -> Value {
    let mut status = one_folder("unknown");
    let fields = status.as_object_mut().expect("a status object");
    fields.remove("index_freshness");
    fields.remove("folders");
    status
}

pub(in crate::cli) fn context() -> Value {
    json!({"scope": SCOPE, "publications": [{"index_id": PAYMENTS, "revision": REVISION}]})
}

/// The reference that every citation in a reply carries. Its spelling is
/// pinned by `scripts/dev/read_vectors.py`.
pub(super) fn reference_of(citation: &Value) -> Value {
    let citation = serde_json::from_value(citation.clone()).expect("a citation");
    json!(airk_core::evidence_reference::reference_to(&citation))
}

pub(in crate::cli) fn hit(
    path: &str,
    start: u32,
    end: u32,
    text: &str,
    verification: &str,
) -> Value {
    let at = json!({"index_id": PAYMENTS, "source_root_id": ROOT, "path": path});
    let citation = json!({"at": at, "revision": REVISION, "content_hash": HASH,
        "location": {"Lines": {"start": start, "end": end}}});
    json!({
        // `found` moves it beside the results.
        "verification": verification,
        "at": at, "path": path, "revision": REVISION, "content_hash": HASH,
        "category": "code", "hit": "definition", "text": text,
        "verification": verification,
        "ref": reference_of(&citation), "citation": citation,
    })
}

/// The source checks of these results, one for each file in path order.
fn checks_of(results: &mut [Value]) -> Vec<Value> {
    let mut checks: Vec<Value> = Vec::new();
    for result in results {
        let check = result.as_object_mut().unwrap().remove("verification");
        let check = json!({"at": result["at"], "check": check.unwrap()});
        if !checks.contains(&check) {
            checks.push(check);
        }
    }
    checks.sort_by_key(|check| check["at"]["path"].to_string());
    checks
}

pub(in crate::cli) fn found(
    status: Value,
    mut results: Vec<Value>,
    continuation: Option<&str>,
) -> Value {
    let checks = checks_of(&mut results);
    let mut reply = json!({
        "status": status,
        "result": {"op": "search", "output": {
            "total": {"kind": "exact", "count": results.len()}, "results": results,
            "verification": checks}},
        "context": context(),
    });
    if let Some(token) = continuation {
        reply["continuation"] = token.into();
    }
    json!({"status": "evidence_read", "reply": reply})
}

pub(in crate::cli) fn delivered(output: Value) -> Value {
    json!({"status": "evidence_read", "reply": {
        "status": one_folder("current"),
        "result": {"op": "read", "output": output},
        "context": context(),
    }})
}

pub(in crate::cli) fn refused(error: Value) -> Value {
    json!({"status": "evidence_read_failed", "error": error})
}

/// `base` with the fields of `extra` at the same level.
pub(super) fn with(mut base: Value, extra: &Value) -> Value {
    for (name, value) in extra.as_object().unwrap() {
        base[name] = value.clone();
    }
    base
}

#[test]
fn search_sends_every_option_and_prints_the_native_reply_once() {
    let mut results = vec![hit("src/csv.rs", 81, 97, "fn write()", "matched")];
    let mut service = scripted([found(one_folder("current"), results.clone(), Some("p_2"))]);
    let checks = checks_of(&mut results);
    let arguments = "search payout --in folder:Payments --path src --match phrase --kind definition --type code --exclude-ext .md --sort code-first --limit 3 --detail --max-bytes 65536 --timeout 30s --json";
    let arguments: Vec<&str> = arguments.split(' ').collect();
    let (code, stdout, stderr) = ask(&mut service, &arguments);
    assert_eq!((code, stderr.as_str()), (0, ""));
    let data = with(
        one_folder("current"),
        &json!({"results": results, "total": {"kind": "exact", "count": 1},
            "verification": checks, "continuation": "p_2"}),
    );
    assert_eq!(
        envelope(&stdout),
        json!({"schema": "airk.cli/1", "ok": true, "command": "search", "data": data}),
        "the read context and the operation tag are not printed"
    );
    assert_eq!(service.sent.len(), 1);
    let sent = serde_json::to_value(&service.sent[0]).unwrap();
    assert_eq!(
        sent["base"],
        json!({"kind": "named", "name": "folder:Payments"})
    );
    assert_eq!(
        sent["locations"]["include"],
        json!([{"mode": "subtree", "at": {"path": "src"}}])
    );
    assert_eq!(sent["operation"]["op"], "search");
    let input = &sent["operation"]["input"];
    assert_eq!(input["query"], "payout");
    assert_eq!(input["match"], "phrase");
    assert_eq!(input["kind"], "definition");
    assert_eq!(input["filters"]["categories"], json!(["code"]));
    assert_eq!(input["filters"]["exclude_extensions"], json!([".md"]));
    assert_eq!(input["order"], "code_first");
    assert_eq!(input["limit"], 3);
    assert_eq!(input["detail"], true);
    assert_eq!(
        sent["limits"],
        json!({"time_ms": 30000, "max_bytes": 65536})
    );
    assert_eq!(sent["usage_client"], "cli");
    assert_eq!(sent.get("continuation"), None);
    assert_eq!(sent.get("context"), None);
    // Thirty seconds for the read and five to deliver it.
    assert_eq!(service.sent[0].read_attempt.remaining_ns, 35_000_000_000);
    assert_eq!(
        service.sent[0].read_attempt.clock,
        if cfg!(windows) {
            ReadClock::WindowsPerformanceCounter
        } else {
            ReadClock::UnixMonotonic
        }
    );
}

#[test]
fn search_expression_sends_the_same_input_and_request_digest_as_flags() {
    let reply = found(one_folder("current"), Vec::new(), Some("p_2"));
    let mut expression = scripted([reply.clone()]);
    let mut plain = scripted([reply]);
    let controls = [
        "--in",
        "folder:Payments",
        "--path",
        "src",
        "--sort",
        "path",
        "--limit",
        "2",
        "--detail",
        "--max-bytes",
        "65536",
        "--timeout",
        "30s",
        "--json",
    ];
    let expressed = [
        "search",
        "--expr",
        "'settlement date' kind:text language:rust NOT ext:.md ext:.rs ext:.ts",
    ];
    let structured = [
        "search",
        "settlement date",
        "--match",
        "phrase",
        "--kind",
        "text",
        "--language",
        "rust",
        "--exclude-ext",
        ".md",
        "--ext",
        ".rs",
        "--ext",
        ".ts",
    ];
    let actual = ask(&mut expression, &[&expressed[..], &controls].concat());
    let expected = ask(&mut plain, &[&structured[..], &controls].concat());
    assert_eq!(actual.0, 0, "{}", actual.2);
    assert_eq!(actual, expected);
    assert_eq!(expression.sent.len(), 1);
    assert_eq!(plain.sent.len(), 1);
    let actual = &expression.sent[0];
    let expected = &plain.sent[0];
    assert_eq!(actual.operation, expected.operation);
    assert_eq!(
        actual.digest(&actual.check().unwrap()).unwrap(),
        expected.digest(&expected.check().unwrap()).unwrap()
    );
    let input = &serde_json::to_value(&actual.operation).unwrap()["input"];
    assert_eq!(input["filters"]["extensions"], json!([".rs", ".ts"]));
    assert_eq!(input["query"], "settlement date");
}

#[test]
fn search_expression_more_preserves_the_argument_and_scope() {
    let reply = found(one_folder("current"), Vec::new(), Some("p_2"));
    let (code, stdout, stderr) = ask(
        &mut scripted([reply.clone()]),
        &[
            "search",
            "--expr",
            "'settlement date' NOT ext:.md",
            "--in",
            "folder:Payments",
            "--limit",
            "2",
        ],
    );
    assert_eq!((code, stderr.as_str()), (0, ""));
    let more = stdout
        .lines()
        .last()
        .unwrap()
        .strip_prefix("More  ")
        .unwrap();
    let expected = if cfg!(windows) {
        "airk search --expr '''settlement date'' NOT ext:.md' --in folder:Payments --limit 2 --continue p_2"
    } else {
        r"airk search --expr ''\''settlement date'\'' NOT ext:.md' --in folder:Payments --limit 2 --continue p_2"
    };
    assert_eq!(more, expected);

    let argument = r#""settlement date" NOT ext:.md"#;
    let (code, stdout, stderr) = ask(&mut scripted([reply]), &["search", "--expr", argument]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    let more = stdout
        .lines()
        .last()
        .unwrap()
        .strip_prefix("More  ")
        .unwrap();
    if cfg!(windows) {
        assert_eq!(
            disclosed(more, REASON),
            json!({"arguments":["search","--expr",argument,"--continue","p_2"]})
        );
    } else {
        assert_eq!(
            more,
            r#"airk search --expr '"settlement date" NOT ext:.md' --continue p_2"#
        );
    }
}

#[test]
fn limits_are_sent_only_when_given_and_stay_under_the_operation_ceiling() {
    for (arguments, time_ms, remaining) in [
        // The page token binds the limits, so a default is left to the service.
        ("search x", None, 125_000_000_000_u64),
        ("search x --timeout 2m", Some(120_000), 125_000_000_000),
        ("read a.rs", None, 5_000_000_000),
        ("read a.rs --timeout 30s", Some(5000), 5_000_000_000),
        ("search x --timeout 500ms", Some(500), 5_500_000_000),
    ] {
        let mut service = scripted([refused(json!({
            "code": "scope_required", "message": "name a folder", "retryable": false}))]);
        ask(&mut service, &arguments.split(' ').collect::<Vec<_>>());
        let sent = &service.sent[0];
        assert_eq!(sent.limits.time_ms, time_ms, "{arguments}");
        assert_eq!(sent.limits.max_bytes, None);
        assert_eq!(sent.read_attempt.remaining_ns, remaining, "{arguments}");
        // With no --in, the service resolves the working directory's default.
        let here = std::env::current_dir().unwrap();
        assert_eq!(
            serde_json::to_value(&sent.base).unwrap(),
            json!({"kind": "workspace", "path": here.to_str().unwrap()})
        );
    }
}

#[test]
fn a_read_sends_its_folder_path_and_selectors_apart() {
    let missing = || {
        refused(json!({
            "code": "location_not_found",
            "message": "nothing is published there in this selection", "retryable": false}))
    };
    let mut service = scripted([missing()]);
    let arguments = "read Specs:plans/Payments.xlsx --in group:Payments --sheet Payouts --row 18 --column Field --continue airk-doc2:x";
    let (code, stdout, stderr) = ask(&mut service, &arguments.split(' ').collect::<Vec<_>>());
    assert_eq!((code, stdout.as_str()), (1, ""));
    assert_eq!(
        stderr,
        "airk: Nothing is published there in this selection.\nTry: airk folder tree --in <folder>\n"
    );
    // The file exists, but AIRK left its folder out. The status names the folder.
    let left_out = refused(json!({
        "code": "left_out_for_size", "retryable": false,
        "message": "AIRK left this folder out of the index because the index was over a size limit"}));
    let (code, _, stderr) = ask(&mut scripted([left_out]), &["read", "old/a.md"]);
    assert_eq!(code, 1);
    assert_eq!(
        stderr,
        "airk: AIRK left this folder out of the index because the index was over a size limit.\nTry: airk index status --in <folder>\n"
    );
    let sent = serde_json::to_value(&service.sent[0]).unwrap();
    assert_eq!(
        sent["base"],
        json!({"kind": "named", "name": "group:Payments"})
    );
    assert_eq!(sent["continuation"], "airk-doc2:x");
    assert_eq!(sent["operation"]["op"], "read");
    let input = &sent["operation"]["input"];
    assert_eq!(input["folder"], "Specs");
    assert_eq!(input["path"], "plans/Payments.xlsx");
    assert_eq!(input["sheet"], "Payouts");
    assert_eq!(input["row"], 18);
    assert_eq!(input["header"], "Field");
    assert_eq!(input["lines"], Value::Null);

    let mut service = scripted([missing()]);
    ask(&mut service, &["read", "src/csv.rs", "--lines", "81:97"]);
    let sent = serde_json::to_value(&service.sent[0]).unwrap();
    let input = &sent["operation"]["input"];
    assert_eq!(input["lines"], json!({"start": 81, "end": 97}));
    assert_eq!(input["folder"], Value::Null);
}

#[test]
fn search_text_states_scope_freshness_sources_totals_and_the_next_command() {
    let status = with(
        one_folder("changes_detected"),
        &json!({"coverage": "partial",
            "coverage_gaps": [{"reason": "extraction_failed", "index_id": PAYMENTS, "files": 2}]}),
    );
    let first = with(
        hit("src/csv.rs", 81, 97, "fn write() {\n    todo", "matched"),
        &json!({"definition": {"name": "write", "start_line": 80, "end_line": 99}}),
    );
    let second = hit("src/old.rs", 3, 3, "payout", "mismatch");
    let mut reply = found(status, vec![first, second], Some("p 2"));
    let output = &mut reply["reply"]["result"]["output"];
    output["total"] = json!({"kind": "at_least", "count": 40});
    output["filtered"] = json!({"hid_every_match": false, "hidden": ["tests", "documents"]});
    let (code, stdout, stderr) = ask(
        &mut scripted([reply]),
        &[
            "search",
            "payout row",
            "--in",
            "Payments",
            "--continue",
            "p_1",
        ],
    );
    assert_eq!((code, stderr.as_str()), (0, ""));
    let expected = "\
folder:Payments   1 folder   Index changes detected   Coverage partial
Gap   2 files not extracted in Payments

  1  src/csv.rs  lines 81 to 97  [code, definition]
     fn write() {
         todo
     in write, lines 80 to 99

  2  src/old.rs  line 3  [code, definition]  source changed since indexing
     payout

Total at least 40

Note  The filters hid matches in tests and documents.

Refs  --json and --markdown give each citation a reference for airk read --ref and airk verify.

More  airk search 'payout row' --in Payments --continue 'p 2'
";
    assert_eq!(stdout, expected);
}

#[test]
fn a_result_of_several_folders_is_spelled_so_it_can_be_pasted_back() {
    let status = with(
        one_folder("current"),
        &json!({
            "scope": "group:Payouts",
            "members": [
                {"index_id": PAYMENTS, "name": "Payments", "revision": REVISION},
                {"index_id": EXPORTER, "name": "Exporter", "revision": REVISION},
            ],
            "folders": [freshness(PAYMENTS, "current"), freshness(EXPORTER, "current")],
        }),
    );
    let results = vec![hit("src/csv.rs", 1, 2, "x", "matched")];
    let mut service = scripted([found(status, results, None)]);
    let (_, stdout, _) = ask(&mut service, &["search", "x", "--in", "group:Payouts"]);
    assert!(
        stdout.starts_with(
            "group:Payouts   2 folders   Index current   Coverage complete\n\n  1  Payments:src/csv.rs  lines 1 to 2"
        ),
        "{stdout}"
    );
}

#[test]
fn search_markdown_numbers_the_page_and_select_discloses_its_subset() {
    let page = || {
        let results = vec![
            hit("src/csv.rs", 81, 97, "fn write()", "matched"),
            hit("src/old.rs", 3, 3, "payout", "missing"),
        ];
        found(one_folder("current"), results, Some("p_2"))
    };
    let (code, stdout, stderr) = ask(
        &mut scripted([page()]),
        &["search", "payout", "--markdown", "--select", "2"],
    );
    assert_eq!((code, stderr.as_str()), (0, ""));
    let expected = format!(
        "### AIRK search

- Scope: `folder:Payments`
- Revisions: `Payments` `{REVISION}`
- Coverage: complete
- Index freshness: current
- Total: 2
- Subset: positions 2 of 2 on this page
- More results: a further page exists

**Position 2.** `src/old.rs` line 3; source missing (`{}`)

```text
payout
```
",
        hit("src/old.rs", 3, 3, "payout", "missing")["ref"]
            .as_str()
            .unwrap()
    );
    assert_eq!(stdout, expected);
    // The page the service returned is shorter than the requested one.
    let (code, stdout, stderr) = ask(
        &mut scripted([page()]),
        &["search", "payout", "--markdown", "--select", "3"],
    );
    assert_eq!((code, stdout.as_str()), (2, ""));
    assert!(stderr.starts_with("airk: --select names position 3, but this page has 2 results."));
}

#[test]
fn an_empty_result_is_a_success_and_says_when_filters_hid_every_match() {
    let empty = found(one_folder("current"), Vec::new(), None);
    let mut filtered = empty.clone();
    filtered["reply"]["result"]["output"]["filtered"] = json!({"hid_every_match": true});
    let (code, stdout, stderr) = ask(
        &mut scripted([empty.clone()]),
        &["search", "x", "--strict", "--json"],
    );
    assert_eq!((code, stderr.as_str()), (0, ""), "empty and complete");
    assert_eq!(envelope(&stdout)["data"]["results"], json!([]));
    let (code, stdout, _) = ask(&mut scripted([filtered]), &["search", "x"]);
    assert_eq!(code, 0);
    assert_eq!(
        stdout,
        "folder:Payments   1 folder   Index current   Coverage complete\n\nNo results.\n\nTotal 0\n\nNote  Every match was hidden by this search's filters.\n"
    );
    // Issue #7: an exact-zero complete search adds the whole-word tip only for
    // plain terms and exact match modes, and omits it for phrase, expressions,
    // file-name search and filter-empty states.
    let (code, stdout, _) = ask(&mut scripted([empty.clone()]), &["search", "orch"]);
    assert_eq!(code, 0);
    assert!(
        stdout.contains("Note  Search matches whole words. Try the full word.\n"),
        "expected whole-word tip, got:\n{stdout}"
    );
    let (code, stdout, _) = ask(
        &mut scripted([empty.clone()]),
        &["search", "orch", "--match", "exact"],
    );
    assert_eq!(code, 0);
    assert!(
        stdout.contains("Note  Search matches whole words. Try the full word.\n"),
        "expected whole-word tip for exact match, got:\n{stdout}"
    );
    let (code, stdout, _) = ask(
        &mut scripted([empty.clone()]),
        &["search", "orch", "--match", "phrase"],
    );
    assert_eq!(code, 0);
    assert!(
        !stdout.contains("whole words"),
        "phrase search should not show whole-word tip, got:\n{stdout}"
    );
    let (code, stdout, _) = ask(
        &mut scripted([empty.clone()]),
        &["search", "--expr", "orch"],
    );
    assert_eq!(code, 0);
    assert!(
        !stdout.contains("whole words"),
        "expression search should not show whole-word tip, got:\n{stdout}"
    );
    let (code, stdout, _) = ask(
        &mut scripted([empty.clone()]),
        &["search", "orch", "--kind", "file"],
    );
    assert_eq!(code, 0);
    assert!(
        !stdout.contains("whole words"),
        "file-name search should not show whole-word tip, got:\n{stdout}"
    );
    let (code, stdout, _) = ask(
        &mut scripted([empty]),
        &["search", "--expr", "orch kind:file"],
    );
    assert_eq!(code, 0);
    assert!(
        !stdout.contains("whole words"),
        "expression file-name search should not show whole-word tip, got:\n{stdout}"
    );
}

/// The current page is empty, and the question is not: neither view may read
/// as "nothing exists".
#[test]
fn an_empty_page_keeps_the_total_of_the_question() {
    let status = with(
        one_folder("current"),
        &json!({"coverage": "partial", "coverage_gaps": [{"reason": "restricted"}]}),
    );
    for (total, words) in [
        (json!({"kind": "at_least", "count": 40}), "at least 40"),
        (json!({"kind": "unknown"}), "unknown"),
    ] {
        let mut page = found(status.clone(), Vec::new(), Some("p_2"));
        page["reply"]["result"]["output"]["total"] = total;
        let line = ["search", "x"];
        let (code, stdout, _) = ask(&mut scripted([page.clone()]), &line);
        assert_eq!(code, 0);
        assert_eq!(
            stdout,
            format!(
                "folder:Payments   1 folder   Index current   Coverage partial\nGap   restricted\n\nNo results.\n\nTotal {words}\n\nMore  airk search x --continue p_2\n"
            )
        );
        let (code, stdout, _) = ask(
            &mut scripted([page]),
            &[&line[..], &["--markdown"]].concat(),
        );
        assert_eq!(code, 0);
        assert!(
            stdout.contains(&format!(
                "\n- Total: {words}\n- More results: a further page exists\n"
            )),
            "{stdout}"
        );
    }
}

#[test]
fn a_strict_failure_keeps_its_data_in_every_format() {
    let stale = || {
        let results = vec![hit("src/csv.rs", 1, 2, "x", "matched")];
        found(one_folder("unknown"), results, None)
    };
    let (code, stdout, stderr) = ask(
        &mut scripted([stale()]),
        &["search", "x", "--strict", "--json"],
    );
    assert_eq!((code, stderr.as_str()), (1, ""));
    let reply = envelope(&stdout);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"]["code"], "strict_unmet");
    assert_eq!(reply["data"]["results"][0]["path"], "src/csv.rs");
    for arguments in [
        &["search", "x", "--strict"][..],
        &["search", "x", "--strict", "--markdown"],
    ] {
        let (code, stdout, stderr) = ask(&mut scripted([stale()]), arguments);
        assert_eq!(code, 1, "{arguments:?}");
        assert!(stdout.contains("src/csv.rs"), "{stdout}");
        assert!(
            stderr.starts_with("airk: --strict needs current index freshness;"),
            "{stderr}"
        );
    }
    // One cited source that no longer matches is enough.
    let results = vec![
        hit("a.rs", 1, 1, "x", "matched"),
        hit("b.rs", 1, 1, "x", "mismatch"),
    ];
    let (code, stdout, _) = ask(
        &mut scripted([found(one_folder("current"), results, None)]),
        &["search", "x", "--strict", "--json"],
    );
    assert_eq!(code, 1);
    let message = envelope(&stdout)["error"]["message"].to_string();
    assert!(message.contains("verified citations"), "{message}");
}

/// The reply to an overview of two claims, with what it states of each cited
/// file. `b.toml` is cited twice: once for its claim and once against it.
pub(in crate::cli) fn overview(checks: &[(&str, &str)]) -> Value {
    let claim = |path: &str, field: &str| {
        let at = json!({"index_id": PAYMENTS, "source_root_id": ROOT, "path": path});
        let citation = json!({"at": at, "revision": REVISION, "content_hash": HASH,
            "location": {"Lines": {"start": 1, "end": 1}}});
        let mut claim = json!({
            "section": "components",
            "subject": {"kind": "component", "at": at, "name": path},
            "statement": {"kind": "property", "property": "build_target", "value": "cargo package"},
            "basis": "observed", "rule": {"id": "cargo-manifest", "version": 1},
            "citations": [citation],
        });
        claim[field] = json!([citation]);
        claim
    };
    let checks: Vec<_> = checks
        .iter()
        .map(|(path, check)| {
            json!({"at": {"index_id": PAYMENTS, "source_root_id": ROOT, "path": path},
                "check": check})
        })
        .collect();
    json!({"status": "evidence_read", "reply": {
        "status": one_folder("current"),
        "result": {"op": "overview", "output": {
            "schema": "airk.profile/1",
            "member_total": {"kind": "exact", "count": 1},
            "claims": [claim("a.toml", "citations"), claim("b.toml", "counterevidence")],
            "sections": [{"section": "components", "shown": 2,
                "total": {"kind": "exact", "count": 2}}],
            "verification": checks,
        }},
        "continuation": "next-page",
        "context": context(),
    }})
}

/// A cited file that the page does not state was not checked.
#[test]
fn an_overview_reply_is_one_level_and_counts_each_citation() {
    let page = |checks: &[(&str, &str)]| -> EvidenceReadReply {
        serde_json::from_value(overview(checks)["reply"].clone()).expect("an overview reply")
    };
    for (checks, verified) in [
        (&[("a.toml", "matched"), ("b.toml", "matched")][..], 3),
        (&[("a.toml", "matched"), ("b.toml", "mismatch")], 1),
        (&[("b.toml", "matched")], 2),
        (&[], 0),
    ] {
        let observed = observe(&page(checks));
        assert_eq!(
            (observed.citations, observed.verified_citations),
            (3, verified),
            "{checks:?}"
        );
    }
    let data = data(&page(&[("a.toml", "matched")])).unwrap().into_value();
    assert_eq!(data["scope"], "folder:Payments");
    assert_eq!(data["schema"], "airk.profile/1");
    assert_eq!(data["claims"][1]["subject"]["name"], "b.toml");
    assert_eq!(data["continuation"], "next-page");
    assert_eq!(data.get("context"), None);
}

#[test]
fn an_overview_sends_its_request_and_refuses_what_no_service_would_take() {
    let page = || scripted([overview(&[])]);
    for (arguments, input) in [
        (&["overview"][..], json!({"brief": false, "limit": 8})),
        (
            &["overview", "payout api", "--focus", "tests", "--detail"],
            json!({"component": "payout api", "focus": "tests", "brief": false, "limit": 8}),
        ),
        (
            &["overview", "--at", "Payments:src/csv.rs", "--brief"],
            json!({"active_path": {"folder": "Payments", "path": "src/csv.rs"},
                "brief": true, "limit": 8}),
        ),
    ] {
        let mut service = page();
        let (code, _, stderr) = ask(&mut service, arguments);
        assert_eq!((code, stderr.as_str()), (0, ""), "{arguments:?}");
        assert_eq!(
            serde_json::to_value(&service.sent[0].operation).unwrap(),
            json!({"op": "overview", "input": input}),
            "{arguments:?}"
        );
    }
    let mut service = page();
    let (code, ..) = ask(
        &mut service,
        &[
            "overview",
            "--in",
            "group:Payments",
            "--path",
            "Payments:src",
            "--max-bytes",
            "20000",
            "--timeout",
            "30s",
            "--continue",
            "p_1",
        ],
    );
    assert_eq!(code, 0);
    let sent = &service.sent[0];
    assert_eq!(
        serde_json::to_value(&sent.base).unwrap(),
        json!({"kind": "named", "name": "group:Payments"})
    );
    assert_eq!(
        serde_json::to_value(&sent.locations).unwrap()["include"][0]["at"],
        json!({"folder": "Payments", "path": "src"})
    );
    assert_eq!(
        (sent.limits.time_ms, sent.limits.max_bytes),
        (Some(30_000), Some(20_000))
    );
    assert_eq!(sent.continuation.as_deref(), Some("p_1"));

    // The longest name a component can have, and one byte more.
    let (longest, longer) = ("n".repeat(1_024), "n".repeat(1_025));
    assert_eq!(ask(&mut page(), &["overview", &longest]).0, 0);
    let mut unasked = scripted([]);
    let (code, stdout, stderr) = ask(&mut unasked, &["overview", &longer]);
    assert_eq!((code, stdout.as_str()), (2, ""));
    assert!(
        stderr.starts_with("airk: component must be non-blank text of at most 1024 bytes."),
        "{stderr}"
    );
    assert!(unasked.sent.is_empty());
}

/// One reply through the output path of every read: the same claims in text,
/// Markdown and JSON, a briefing as well, and the printed follow-ups are taken
/// by the parser that this command has.
#[test]
fn an_overview_prints_one_reply_in_every_format() {
    let line = [
        "--service-runtime-dir",
        "D:/state",
        "overview",
        "--in",
        "group:Payments",
        "--focus",
        "components",
    ];
    let shown = |option: &[&str]| {
        let checks = [("a.toml", "matched"), ("b.toml", "mismatch")];
        ask(
            &mut scripted([overview(&checks)]),
            &[&line[..], option].concat(),
        )
    };
    let (code, stdout, stderr) = shown(&[]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    let expected = format!(
        "\
AIRK overview
Scope       folder:Payments
Schema      airk.profile/1
Folders     \"Payments\" {PAYMENTS} {REVISION}
Members     1 on this page of exactly 1
Roots       Payments {ROOT}
Selection   Payments:. (subtree)
Coverage    complete
Freshness   current
Focus       components

Components (2 on this page)
  1. a.toml (component at Payments:a.toml)
     build target: cargo package
     observed; rule cargo-manifest/1
     cites Payments:a.toml:1
  2. b.toml (component at Payments:b.toml)
     build target: cargo package
     observed; rule cargo-manifest/1
     cites Payments:b.toml:1
     disputed by Payments:b.toml:1

Sections
  Components    2 of exactly 2

Source checks at delivery (separate from the claims)
  Payments:a.toml  matched
  Payments:b.toml  changed since indexing

Cited files
  Payments:a.toml  sha256 {HASH}
  Payments:b.toml  sha256 {HASH}

Back        airk --service-runtime-dir D:/state overview --in group:Payments
More        airk --service-runtime-dir D:/state overview --focus components --in group:Payments --continue next-page
"
    );
    assert_eq!(stdout, expected);
    for label in ["Back", "More"] {
        let command = stdout
            .lines()
            .find_map(|line| line.strip_prefix(label))
            .unwrap();
        let words: Vec<&str> = command.split_whitespace().skip(1).collect();
        assert_eq!(ask(&mut scripted([overview(&[])]), &words).0, 0, "{label}");
    }

    let (code, stdout, stderr) = shown(&["--markdown"]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    assert!(
        stdout.starts_with("### AIRK overview\n\n- Scope: `folder:Payments`\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains(
            "\n#### Components (2 on this page)\n\n**Claim 1.** `a.toml` (component at `Payments:a.toml`)\n\n- build target: `cargo package`\n"
        ),
        "{stdout}"
    );
    assert!(!stdout.contains("No results"), "{stdout}");

    let (code, stdout, stderr) = shown(&["--json"]);
    assert_eq!((code, stderr.as_str()), (0, ""));
    let reply = envelope(&stdout);
    assert_eq!(reply["command"], "overview");
    let native = overview(&[("a.toml", "matched"), ("b.toml", "mismatch")]);
    let mut data = with(one_folder("current"), &native["reply"]["result"]["output"]);
    data["continuation"] = "next-page".into();
    assert_eq!(reply["data"], data);

    let (code, stdout, _) = shown(&["--brief"]);
    assert_eq!(code, 0);
    assert!(stdout.starts_with("AIRK briefing\nScope "), "{stdout}");

    // One changed source is enough for --strict, and the page still stands.
    let (code, stdout, stderr) = shown(&["--strict"]);
    assert_eq!(code, 1);
    assert!(
        stdout.contains("\nComponents (2 on this page)\n"),
        "{stdout}"
    );
    assert!(stderr.contains("verified citations"), "{stderr}");
}

/// The quoting that `search` and `overview` share. PowerShell cuts a bare
/// `-a.b` at its dot and ends a string at a typographic quote.
#[test]
fn a_printed_word_is_quoted_for_its_shell() {
    use super::super::super::printed::{Shell, word as quoted};
    for (word, powershell, posix) in [
        ("group:Payments", "group:Payments", "group:Payments"),
        ("--in=Work", "--in=Work", "--in=Work"),
        ("-a.b", "'-a.b'", "-a.b"),
        ("it's", "'it''s'", r"'it'\''s'"),
        ("it\u{2019}s", "'it\u{2019}\u{2019}s'", "'it\u{2019}s'"),
        ("a b", "'a b'", "'a b'"),
    ] {
        assert_eq!(quoted(word, Shell::PowerShell), powershell);
        assert_eq!(quoted(word, Shell::Posix), posix);
    }
}

pub(in crate::cli) fn code_read(verification: &str) -> Value {
    let at = json!({"index_id": PAYMENTS, "source_root_id": ROOT, "path": "src/csv.rs"});
    let citation = json!({"at": at, "revision": REVISION, "content_hash": HASH,
        "location": {"Lines": {"start": 9, "end": 10}}});
    json!({
        "kind": "code", "at": at, "path": "src/csv.rs", "language": "rust",
        "lines": {"start": 9, "end": 10}, "total_lines": 120, "truncated": true,
        "text": "fn a() {\n}\n", "verification": verification,
        "ref": reference_of(&citation), "citation": citation,
    })
}

#[test]
fn a_code_read_shows_numbered_lines_a_cut_span_and_its_source_state() {
    let read = |verification: &str, option: &[&str]| {
        let arguments = [&["read", "src/csv.rs", "--lines", "9:40"], option].concat();
        ask(
            &mut scripted([delivered(code_read(verification))]),
            &arguments,
        )
    };
    let (code, stdout, _) = read("matched", &["--strict"]);
    assert_eq!(code, 0);
    let expected = "\
folder:Payments   1 folder   Index current   Coverage complete

src/csv.rs  lines 9 to 10 of 120
 9  fn a() {
10  }

Note  The passage was cut. Continue with: airk read src/csv.rs --lines 11:40 --in idx_01010101010101010101010101010101 --strict

Refs  --json and --markdown give each citation a reference for airk read --ref and airk verify.
";
    assert_eq!(stdout, expected);
    let (code, stdout, stderr) = read("mismatch", &["--strict", "--json"]);
    assert_eq!((code, stderr.as_str()), (1, ""));
    let reply = envelope(&stdout);
    let message = reply["error"]["message"].as_str().unwrap();
    assert!(message.contains("a matching source"), "{message}");
    assert_eq!(
        reply["data"],
        with(one_folder("current"), &code_read("mismatch")),
        "the code output sits beside the status"
    );
    let (_, stdout, _) = read("mismatch", &["--markdown"]);
    assert!(
        stdout.contains(&format!(
            "**Position 1.** `src/csv.rs` lines 9 to 10; source changed since indexing (`{}`)\n\n```text\nfn a() {{\n}}\n```\n",
            code_read("mismatch")["ref"].as_str().unwrap()
        )),
        "{stdout}"
    );
}

fn document(outcome: &str, extra: Value) -> Value {
    with(
        json!({
            "kind": "document", "schema": "airk.agent.document/2", "path": "Payments.xlsx",
            "revision": REVISION, "outcome": outcome, "locations": [], "truncated": false,
            "indexed_detail_limited": false,
        }),
        &extra,
    )
}

#[test]
fn a_cell_shows_its_header_formula_and_everything_that_was_withheld() {
    let reply = document(
        "found",
        json!({
            "locations": [{
                "text": "Settlement date", "start_line": 40, "end_line": 40,
                "location": {"WorksheetRow": {"sheet": "Payouts", "row": 18}}, "cell": "D18",
                "header": {"text": "Field", "cell": "D1", "basis": "table_header"},
                "formula": {"text": "=B2", "cached": true},
                "hidden": true,
            }],
            "hidden_cells_omitted": true,
            "unavailable": [
                {"location": {"WorksheetRow": {"sheet": "Payouts", "row": 18}}, "cell": "C18",
                 "content": ["formula"]},
                {"location": {"Slide": {"number": 4}}, "content": ["notes", "image_text"]},
            ],
        }),
    );
    let read = |option: &[&str]| {
        let base = [
            "read",
            "Payments.xlsx",
            "--sheet",
            "Payouts",
            "--range",
            "C18:D18",
        ];
        ask(
            &mut scripted([delivered(reply.clone())]),
            &[&base[..], option].concat(),
        )
    };
    let (code, stdout, _) = read(&[]);
    assert_eq!(code, 0);
    let expected = "\
folder:Payments   1 folder   Index current   Coverage complete

Payments.xlsx

  sheet Payouts, D18; column \"Field\" from D1 (table header); formula =B2, showing its stored result; hidden in the workbook
    Settlement date

Note  Hidden cells or a hidden header of this selection were left out.

Note  Not available at sheet Payouts, C18: formula.

Note  Not available at slide 4: notes, image text.
";
    assert_eq!(stdout, expected);
    let (_, stdout, _) = read(&["--markdown"]);
    let expected = "\
- Note: Hidden cells or a hidden header of this selection were left out.
- Note: Not available at sheet `Payouts`, C18: formula.
- Note: Not available at slide 4: notes, image text.

**Position 1.** `Payments.xlsx`, sheet `Payouts`, D18; column `Field` from D1 (table header); formula `=B2`, showing its stored result; hidden in the workbook

```text
Settlement date
```
";
    assert!(stdout.ends_with(expected), "{stdout}");
    let (_, stdout, _) = read(&["--json"]);
    assert_eq!(
        envelope(&stdout)["data"],
        with(one_folder("current"), &reply)
    );
}

#[test]
fn an_ambiguous_column_lists_ranges_to_choose_and_no_cell_text() {
    let reply = document(
        "ambiguous",
        json!({"candidates": [
            {"sheet": "Payouts", "range": "C18", "header": "Limit", "header_cell": "C1"},
            {"sheet": "Payouts", "range": "F18", "header": "Limit", "header_cell": "F1"},
        ]}),
    );
    let read = |option: &str| {
        let arguments =
            format!("read Payments.xlsx --sheet Payouts --row 18 --column Limit{option}");
        ask(
            &mut scripted([delivered(reply.clone())]),
            &arguments.split(' ').collect::<Vec<_>>(),
        )
    };
    let (code, stdout, _) = read("");
    assert_eq!(code, 0);
    let expected = "\
folder:Payments   1 folder   Index current   Coverage complete

Payments.xlsx

Note  More than one cell matches. Choose one range:

Note  --sheet Payouts --range C18 (column \"Limit\" from C1)

Note  --sheet Payouts --range F18 (column \"Limit\" from F1)
";
    assert_eq!(stdout, expected);
    let (_, stdout, _) = read(" --markdown");
    assert!(
        stdout.contains("- Note: `--sheet Payouts --range C18` (column `Limit` from C1)\n"),
        "{stdout}"
    );
    let (_, stdout, _) = read(" --json");
    assert_eq!(
        envelope(&stdout)["data"],
        with(one_folder("current"), &reply)
    );
}

#[test]
fn refusals_keep_the_native_code_and_name_the_next_step() {
    for (error, exit, expected) in [
        (
            json!({"code": "stale_continuation", "message": "the results changed. Start again without the page token", "retryable": false}),
            1,
            json!({"code": "stale_continuation", "message": "The results changed. Start again without the page token.", "retryable": false,
                "hint": "Send the request again without --continue."}),
        ),
        (
            json!({"code": "location_folder_required", "message": "more than one folder could hold this path. Name the folder", "retryable": false,
                "details": {"kind": "candidates", "names": ["Exporter", "Importer"]}}),
            1,
            json!({"code": "location_folder_required", "retryable": false,
                "message": "More than one folder could hold this path. Name the folder. It could be in: Exporter, Importer.",
                "hint": "Qualify the path as Exporter:<path>."}),
        ),
        (
            json!({"code": "group_review_required", "message": "review the group before using it", "retryable": false,
                "details": {"kind": "rules", "rules": [
                    {"id": format!("rule_{}", "1".repeat(32)), "review": "root_replaced"},
                    {"id": format!("rule_{}", "2".repeat(32)), "review": "location_missing"}]}}),
            1,
            json!({"code": "group_review_required", "retryable": false, "message": format!(
                "Review the group before using it. To review: rule_{} (the folder was deleted, moved or replaced, or cannot be reached), rule_{} (the directory was missing when checked).",
                "1".repeat(32), "2".repeat(32)), "hint": "airk group show <group>"}),
        ),
        (
            json!({"code": "invalid_arguments", "message": "the operation input or its limits are invalid", "retryable": false}),
            2,
            json!({"code": "invalid_arguments", "message": "The operation input or its limits are invalid.", "retryable": false}),
        ),
        // A read after the last line keeps the sentence with the line count.
        (
            json!({"code": "invalid_arguments", "message": "The indexed copy of this file has only 4 lines. Choose lines from 1 to 4.", "retryable": false}),
            2,
            json!({"code": "invalid_arguments", "message": "The indexed copy of this file has only 4 lines. Choose lines from 1 to 4.", "retryable": false}),
        ),
        (
            json!({"code": "registry_busy", "message": "the service is busy. Try again", "retryable": true, "retry_after_ms": 250}),
            1,
            json!({"code": "registry_busy", "message": "The service is busy. Try again.", "retryable": true, "retry_after_ms": 250}),
        ),
        (
            json!({"code": "scoped_read_unavailable", "message": "read is outside the installed authority or cannot be safely scoped", "retryable": false}),
            1,
            json!({"code": "scoped_read_unavailable", "message": "Read is outside the installed authority or cannot be safely scoped.", "retryable": false}),
        ),
    ] {
        let (code, stdout, stderr) = ask(
            &mut scripted([refused(error.clone())]),
            &["search", "x", "--json"],
        );
        assert_eq!((code, stderr.as_str()), (exit, ""), "{error}");
        assert_eq!(
            envelope(&stdout),
            json!({"schema": "airk.cli/1", "ok": false, "command": "search", "error": expected}),
        );
    }
    // A reply to another operation is not evidence for this one.
    let (code, stdout, _) = ask(
        &mut scripted([delivered(code_read("matched"))]),
        &["search", "x", "--json"],
    );
    assert_eq!(code, 8);
    assert_eq!(envelope(&stdout)["error"]["code"], "invalid_native_reply");
}

#[test]
fn a_read_in_a_session_window_names_its_scope() {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut input = std::io::empty();
    let mut io = Io {
        read_attempt: None,
        stdin: &mut input,
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window_scope: true,
    };
    let cx = Context {
        output: Output::Text,
        native_owner: true,
        io: &mut io,
    };
    let failure = target(&cx, "overview", &ScopeRequest::default())
        .err()
        .expect("the working directory is not the window's grant");
    assert_eq!(
        (failure.class, failure.error.code.as_str()),
        (ExitClass::Refused, "scope_required")
    );
    // A saved default does not count in a window.
    assert_eq!(
        failure.error.hint.as_deref(),
        Some("airk overview --in <folder-or-group>")
    );
    let named = ScopeRequest {
        base: Some(ReadBase::Group("Payments".into())),
        ..ScopeRequest::default()
    };
    assert!(target(&cx, "overview", &named).is_ok());
}

/// The hint of `scope_required` shows the command that was used.
#[test]
fn a_missing_scope_names_the_command_that_was_used() {
    let error = json!({"code": "scope_required", "message": "name a folder", "retryable": false});
    for (arguments, used) in [
        (&["search", "x"][..], "airk search <query>"),
        (&["read", "a.rs"], "airk read <path>"),
        (&["overview", "--brief"], "airk overview"),
    ] {
        let (code, _, stderr) = ask(&mut scripted([refused(error.clone())]), arguments);
        assert_eq!(code, 1);
        assert_eq!(
            stderr,
            format!(
                "airk: Name a folder.\nTry: {used} --in <folder-or-group>, or save a default with airk group default --workspace <path> --in <folder-or-group>\n"
            )
        );
    }
    for (command, used) in [
        ("batch", "airk batch --input <file> --in <folder-or-group>"),
        ("folder tree", "airk folder tree --in <folder-or-group>"),
        ("map", "airk map <target> --in <folder-or-group>"),
        ("verify", "airk verify <citation> --in <folder-or-group>"),
    ] {
        let failure = |code| {
            let error = CliError::new(code, false, "Name a folder.");
            super::super::scoped(CliFailure::new(ExitClass::Refused, error), command)
        };
        let hint = failure("scope_required").error.hint.unwrap();
        assert!(hint.starts_with(&format!("{used}, or save ")), "{hint}");
        assert_eq!(failure("registry_busy").error.hint, None);

        // Without a working directory there is no default to save.
        let unreadable = || Err(std::io::Error::other("gone"));
        let failure =
            super::super::native::base(command, &ScopeRequest::default(), unreadable).unwrap_err();
        assert_eq!(failure.error.hint.as_deref(), Some(used));
    }
}

/// A next page on this computer's own shell, through the whole command.
#[test]
fn a_search_with_double_quotes_prints_its_next_page() {
    let reply = found(one_folder("current"), Vec::new(), Some("p_2"));
    let (code, stdout, _) = ask(&mut scripted([reply]), &["search", "say \"hi\""]);
    assert_eq!(code, 0);
    let more = stdout
        .lines()
        .last()
        .unwrap()
        .strip_prefix("More  ")
        .unwrap();
    if cfg!(windows) {
        assert_eq!(
            disclosed(more, REASON),
            json!({"arguments": ["search", "say \"hi\"", "--continue", "p_2"]})
        );
    } else {
        assert_eq!(more, "airk search 'say \"hi\"' --continue p_2");
    }
}

/// Search says about freshness what the overview says, in both forms.
#[test]
fn search_freshness_names_its_coverage_and_its_count() {
    let shown = |status: Value, option: &[&str]| {
        let reply = found(status, Vec::new(), None);
        ask(&mut scripted([reply]), &[&["search", "x"], option].concat()).1
    };
    let mut part = one_folder("current");
    part["folders"][0]["describes"] = "selection".into();
    assert!(
        shown(part.clone(), &[]).starts_with(
            "folder:Payments   1 folder   Index current, for the selected part only   Coverage complete\n"
        )
    );
    assert!(
        shown(part, &["--markdown"])
            .contains("\n- Index freshness: current, for the selected part only\n")
    );
    let mut group = one_folder("changes_detected");
    group["members"] = json!([
        {"index_id": PAYMENTS, "name": "Pay`ments`", "revision": REVISION},
        {"index_id": EXPORTER, "name": "Exporter", "revision": REVISION},
    ]);
    group["folders"] = json!([
        freshness(PAYMENTS, "changes_detected"),
        freshness(EXPORTER, "current"),
    ]);
    group["folders"][0]["changes"] = 3.into();
    assert!(shown(group.clone(), &[]).contains(
        "   Index changes detected (Pay`ments` changes detected, 3 changed files; Exporter current)   "
    ));
    assert!(shown(group, &["--markdown"]).contains(
        "\n- Index freshness: changes detected (`` Pay`ments` `` changes detected, 3 changed files; `Exporter` current)\n"
    ));
}

/// Names and options in a Markdown page are literal: nothing in them becomes
/// markup, and a copied choice names the same sheet.
#[test]
fn markdown_keeps_names_and_choices_literal() {
    let mut reply = document(
        "ambiguous",
        json!({"candidates": [
            {"sheet": "Q`Plan`", "range": "C18", "header": "*Limit*", "header_cell": "C1"},
            {"sheet": "say \"hi\"", "range": "F18", "header": "Limit", "header_cell": "F1"},
        ]}),
    );
    reply["unavailable"] = json!([{
        "location": {"WorksheetRow": {"sheet": "_A_\u{202e}", "row": 18}},
        "cell": "D18", "content": ["formula"],
    }]);
    let arguments = [
        "read",
        "Payments.xlsx",
        "--sheet",
        "Q`Plan`",
        "--row",
        "18",
        "--column",
        "Limit",
    ];
    let (_, text, _) = ask(&mut scripted([delivered(reply.clone())]), &arguments);
    assert!(
        text.contains("\nNote  --sheet 'Q`Plan`' --range C18 (column \"*Limit*\" from C1)\n"),
        "{text}"
    );
    let arguments = [&arguments[..], &["--markdown"]].concat();
    let (_, markdown, _) = ask(&mut scripted([delivered(reply)]), &arguments);
    let quoted = if cfg!(windows) {
        format!(
            "- Note: no command can replay this request ({REASON}); the complete request is `{}` (column `Limit` from F1)\n",
            r#"{"range":"F18","sheet":"say \"hi\""}"#
        )
    } else {
        "- Note: `--sheet 'say \"hi\"' --range F18` (column `Limit` from F1)\n".to_owned()
    };
    for note in [
        "- Note: ``--sheet 'Q`Plan`' --range C18`` (column `*Limit*` from C1)\n",
        &quoted,
        "- Note: Not available at sheet `\"_A_\\u{202e}\"`, D18: formula.\n",
    ] {
        assert!(markdown.contains(note), "{note} in\n{markdown}");
    }
    let cut = ask(
        &mut scripted([delivered(code_read("matched"))]),
        &["read", "src/csv.rs", "--lines", "9:40", "--markdown"],
    );
    assert!(
        cut.1.contains(&format!(
            "- Note: The passage was cut. Continue with: `airk read src/csv.rs --lines 11:40 --in {PAYMENTS}`\n"
        )),
        "{}",
        cut.1
    );
}

/// The command after a cut asks for the rest of what was asked, in the same
/// folder, and for no more lines than one read may show.
#[test]
fn a_cut_passage_names_the_command_for_the_rest() {
    let cut = |path: &str, total: u32, arguments: &[&str]| {
        let mut read = code_read("matched");
        read["path"] = path.into();
        read["total_lines"] = total.into();
        let (code, stdout, _) = ask(&mut scripted([delivered(read)]), arguments);
        assert_eq!(code, 0);
        (stdout.lines())
            .find_map(|line| line.strip_prefix("Note  The passage was cut."))
            .unwrap_or_else(|| panic!("{stdout}"))
            .trim_start_matches(" Continue with: ")
            .to_owned()
    };
    let read = ["read", "src/csv.rs"];
    let folder = format!("--in {PAYMENTS}");
    assert_eq!(
        cut("src/csv.rs", 120, &read),
        format!("airk read src/csv.rs --lines 11:120 {folder}")
    );
    assert_eq!(
        cut("src/csv.rs", 9_000, &read),
        format!("airk read src/csv.rs --lines 11:200 {folder}"),
        "a read without a range asked for 200 lines"
    );
    assert_eq!(
        cut(
            "src/csv.rs",
            120,
            &["read", "src/csv.rs", "--lines", "9:40", "--strict"]
        ),
        format!("airk read src/csv.rs --lines 11:40 {folder} --strict")
    );
    // The same service and the same limits. A path that looks like an option
    // is none.
    let arguments = "--service-runtime-dir run read src/csv.rs --lines 9:900 --in Other --max-bytes 65536 --timeout 30s";
    assert_eq!(
        cut("-x y.rs", 120, &arguments.split(' ').collect::<Vec<_>>()),
        format!(
            "airk --service-runtime-dir run read --lines 11:120 {folder} --max-bytes 65536 --timeout 30s -- '-x y.rs'"
        )
    );
    // The rest of a citation ends where the citation ends.
    let cited = airk_core::evidence_reference::EvidenceReference {
        location: serde_json::from_value(json!({"Lines": {"start": 9, "end": 30}})).unwrap(),
        ..airk_core::evidence_reference::EvidenceReference::parse(super::map::LINE).unwrap()
    };
    assert_eq!(
        cut(
            "src/csv.rs",
            120,
            &["read", "--ref", &cited.token().unwrap()]
        ),
        format!("airk read src/csv.rs --lines 11:30 {folder}")
    );
    // Where another kind of citation ends, no line number says.
    let row = airk_core::evidence_reference::EvidenceReference {
        location: serde_json::from_value(json!({"Slide": {"number": 2}})).unwrap(),
        ..cited
    };
    let arguments = ["read", "--ref", &row.token().unwrap()];
    assert_eq!(cut("src/csv.rs", 120, &arguments), "");
}

/// What a source or a name holds cannot steer the terminal or forge a line, in
/// either form for people. JSON gives it unchanged.
#[test]
fn no_field_carries_an_escape_sequence_to_the_page() {
    const RAW: &str = "a\u{1b}[2K\u{202e}\u{7}\rb\u{2028}c";
    const SHOWN: &str = "a\\u{1b}[2K\\u{202e}\\u{7}\\u{d}b\\u{2028}c";
    let sheet = json!({"WorksheetRow": {"sheet": RAW, "row": 18}});
    let mut search = found(
        one_folder("current"),
        vec![hit("src/x.rs", 9, 9, RAW, "matched")],
        None,
    );
    // The index refuses a control character in the name of a folder.
    search["reply"]["status"]["scope"] = "folder:Pay\u{202e}ments".into();
    let result = &mut search["reply"]["result"]["output"]["results"][0];
    result["path"] = RAW.into();
    result["definition"] = json!({"name": RAW, "start_line": 9, "end_line": 9});
    let mut code = code_read("matched");
    code["path"] = RAW.into();
    code["text"] = format!("{RAW}\n\tb").into();
    let page = document(
        "found",
        json!({
            "path": RAW,
            "locations": [{
                "text": format!("{RAW}\n\u{2764}\u{fe0f} \u{0645}\u{200c}\u{0645}"),
                "start_line": 40, "end_line": 40,
                "location": sheet, "cell": "D18", "heading_path": [RAW],
                "header": {"text": RAW, "cell": "D1", "basis": "table_header"},
                "formula": {"text": RAW, "cached": true},
            }],
            "unavailable": [{"location": sheet, "content": ["formula"]}],
        }),
    );
    // How often each form shows the value: every field is there once.
    for (arguments, reply, text, markdown) in [
        (&["search", "x"][..], search, 3, 2),
        (&["read", "a", "--lines", "9:10"], delivered(code), 2, 2),
        (&["read", "a"], delivered(page), 7, 7),
    ] {
        for (format, times) in [(&[][..], text), (&["--markdown"], markdown)] {
            let line = [arguments, format].concat();
            let (exit, stdout, _) = ask(&mut scripted([reply.clone()]), &line);
            assert_eq!(exit, 0, "{line:?}");
            let steering = |character: char| {
                (character.is_control() && !matches!(character, '\n' | '\t'))
                    || matches!(character, '\u{202e}' | '\u{2028}')
            };
            assert!(!stdout.contains(steering), "{line:?}: {stdout:?}");
            assert_eq!(stdout.matches(SHOWN).count(), times, "{line:?}: {stdout}");
        }
        let line = [arguments, &["--json"]].concat();
        let (_, stdout, _) = ask(&mut scripted([reply.clone()]), &line);
        let data = &envelope(&stdout)["data"];
        assert!(data.to_string().contains(&json!(RAW).to_string()));
    }
    // A tab, a joiner and a variation selector are ordinary text.
    for text in ["\tb", "\u{2764}\u{fe0f} \u{0645}\u{200c}\u{0645}"] {
        assert_eq!(crate::contract::literal::printable(text), text);
    }
}
