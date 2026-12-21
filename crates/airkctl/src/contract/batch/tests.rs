// SPDX-License-Identifier: Apache-2.0
//! Batch cases written by hand from the table in read contract section 7.
//! Limits come from the test-local contract values below, not from the
//! module's constants.
use super::*;
use crate::contract::reads::{MapArgs, ReadArgs, ReadRequest};
use airk_core::evidence_report::ReadStatus;
use serde_json::json;
use std::cell::Cell;
use std::rc::Rc;

/// Read contract section 7, "Batch": 64 requests, 64 KiB per line, 1 MiB of
/// input, 8 MiB of output and one 120-second deadline.
const REQUESTS: usize = 64;
const LINE_BYTES: usize = 65_536;
const INPUT_BYTES: usize = 1_048_576;
const OUTPUT_BYTES: usize = 8_388_608;
const DEADLINE: Duration = Duration::from_secs(120);

/// A one-folder status with complete coverage, in compact wire form.
const STATUS: &str = r#"{"scope":"folder:Payments","members":[{"index_id":"idx_01010101010101010101010101010101","name":"Payments","revision":"airk-r1:1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a:3:2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b"}],"selection":{"include":[{"mode":"subtree","at":{"index_id":"idx_01010101010101010101010101010101","source_root_id":"src_05050505050505050505050505050505","path":""}}]},"coverage":"complete"}"#;

fn data(text_bytes: usize) -> NativeData {
    let status: ReadStatus = serde_json::from_str(STATUS).unwrap();
    NativeData::project(&status, json!({"text": "x".repeat(text_bytes)}), None).unwrap()
}

/// A deadline no test reaches.
fn far() -> Instant {
    Instant::now() + Duration::from_secs(3600)
}

#[test]
fn the_limits_are_the_contract_values() {
    assert_eq!(MAX_BATCH_REQUESTS, REQUESTS);
    assert_eq!(MAX_BATCH_LINE_BYTES, LINE_BYTES);
    assert_eq!(MAX_BATCH_INPUT_BYTES, INPUT_BYTES);
    assert_eq!(MAX_BATCH_OUTPUT_BYTES, OUTPUT_BYTES);
    assert_eq!(BATCH_DEADLINE, DEADLINE);
}

fn refused(input: &str) -> CliFailure {
    parse(input.as_bytes()).expect_err("batch accepted invalid input")
}

fn assert_refused(input: &str, code: &str, words: &[&str]) {
    let failure = refused(input);
    assert_eq!(failure.class, ExitClass::Usage, "{input}");
    assert_eq!(
        failure.error.code, code,
        "{input}: {}",
        failure.error.message
    );
    for word in words {
        assert!(
            failure.error.message.contains(word),
            "{input}: {} lacks {word}",
            failure.error.message
        );
    }
}

#[test]
fn the_design_example_parses_into_typed_requests_in_order() {
    let input = concat!(
        r#"{"id":"writer","command":"map","args":{"target":"settlement_date"}}"#,
        "\n",
        r#"{"id":"rule","command":"read","args":{"path":"Payments.xlsx","sheet":"Payouts","range":"D18"}}"#,
        "\n",
    );
    let requests = parse(input.as_bytes()).unwrap();
    assert_eq!(
        requests,
        vec![
            BatchRequest {
                line: 1,
                id: "writer".into(),
                request: ReadRequest::Map(MapArgs {
                    target: Some("settlement_date".into()),
                    ..MapArgs::default()
                }),
            },
            BatchRequest {
                line: 2,
                id: "rule".into(),
                request: ReadRequest::Read(ReadArgs {
                    path: Some("Payments.xlsx".into()),
                    sheet: Some("Payouts".into()),
                    range: Some("D18".into()),
                    ..ReadArgs::default()
                }),
            },
        ]
    );
}

#[test]
fn line_endings_are_lf_or_crlf_and_only_the_final_one_is_optional() {
    let lines = "{\"id\":\"a\",\"command\":\"overview\"}\r\n{\"id\":\"b\",\"command\":\"verify\",\"args\":{\"citation\":\"ref_42\"}}";
    assert_eq!(parse(lines.as_bytes()).unwrap().len(), 2);
    assert_refused(
        "{\"id\":\"a\",\"command\":\"overview\"}\n\n{\"id\":\"b\",\"command\":\"overview\"}\n",
        "batch_invalid",
        &["Line 2"],
    );
    assert_refused("", "batch_empty", &[]);
    assert_refused("\n", "batch_invalid", &["Line 1"]);
}

#[test]
fn every_input_limit_exits_2_before_any_read() {
    let line = |id: usize| format!("{{\"id\":\"r{id}\",\"command\":\"overview\"}}\n");
    let full: String = (0..REQUESTS).map(line).collect();
    assert_eq!(parse(full.as_bytes()).unwrap().len(), REQUESTS);
    let over: String = (0..REQUESTS + 1).map(line).collect();
    assert_refused(&over, "batch_input_limit", &["65 requests"]);

    // A line of exactly 64 KiB is accepted; one byte more is refused.
    let head = r#"{"id":"wide","command":"overview","args":{}"#;
    let exact = format!("{head}{}}}", " ".repeat(LINE_BYTES - head.len() - 1));
    assert_eq!(exact.len(), LINE_BYTES);
    assert_eq!(parse(exact.as_bytes()).unwrap().len(), 1);
    let wider = format!("{head}{}}}", " ".repeat(LINE_BYTES - head.len()));
    assert_eq!(wider.len(), LINE_BYTES + 1);
    assert_refused(&wider, "batch_input_limit", &["Line 1", "65536"]);
    // The line ending is not part of the line: 64 KiB plus CRLF is accepted.
    assert_eq!(parse(format!("{exact}\r\n").as_bytes()).unwrap().len(), 1);

    // 1 MiB in total: sixteen lines of 64 KiB each, with their line endings,
    // fit exactly; one more byte does not.
    let mut total = String::new();
    for id in 0..16 {
        let head = format!(r#"{{"id":"t{id:02}","command":"overview","args":{{}}"#);
        total.push_str(&format!(
            "{head}{}}}\n",
            " ".repeat(INPUT_BYTES / 16 - head.len() - 2)
        ));
    }
    assert_eq!(total.len(), INPUT_BYTES);
    assert_eq!(parse(total.as_bytes()).unwrap().len(), 16);
    let mut over = total.clone();
    over.push(' ');
    assert_eq!(over.len(), INPUT_BYTES + 1);
    assert_refused(&over, "batch_input_limit", &["1048576"]);
    let failure = read_input(&mut over.as_bytes(), far(), &mut Instant::now).unwrap_err();
    assert_eq!(failure.error.code, "batch_input_limit");
    assert_eq!(
        read_input(&mut total.as_bytes(), far(), &mut Instant::now)
            .unwrap()
            .len(),
        INPUT_BYTES
    );
    let over = over.into_bytes();
    let failure = read_opened_input(move || Ok(std::io::Cursor::new(over)), far()).unwrap_err();
    assert_eq!(failure.error.code, "batch_input_limit");
    let total = total.into_bytes();
    assert_eq!(
        read_opened_input(move || Ok(std::io::Cursor::new(total)), far())
            .unwrap()
            .len(),
        INPUT_BYTES
    );
}

#[test]
fn ids_must_be_unique_strings_of_1_to_64_bytes() {
    assert_refused(
        "{\"id\":\"same\",\"command\":\"overview\"}\n{\"id\":\"same\",\"command\":\"overview\"}",
        "batch_duplicate_id",
        &["Line 2", "same"],
    );
    let sixty_four = format!("{{\"id\":\"{}\",\"command\":\"overview\"}}", "é".repeat(32));
    assert_eq!(parse(sixty_four.as_bytes()).unwrap()[0].id.len(), 64);
    let long = format!("\"{}\"", "x".repeat(65));
    for id in [r#""""#, long.as_str(), "7", "null"] {
        assert_refused(
            &format!("{{\"id\":{id},\"command\":\"overview\"}}"),
            "batch_invalid",
            &["\"id\""],
        );
    }
    assert_refused(r#"{"command":"overview"}"#, "batch_invalid", &["\"id\""]);
}

#[test]
fn malformed_lines_are_refused_with_their_line_number() {
    for (input, words) in [
        (
            "{\"id\":\"a\",\"command\":\"overview\"",
            &["Line 1", "JSON"][..],
        ),
        ("[\"overview\"]", &["Line 1", "object"][..]),
        (
            "{\"id\":\"a\",\"id\":\"b\",\"command\":\"overview\"}",
            &["names a member twice"][..],
        ),
        (
            "{\"id\":\"a\",\"command\":\"search\",\"args\":{\"query\":\"x\",\"query\":\"y\"}}",
            &["names a member twice"][..],
        ),
        (
            "{\"id\":\"a\",\"command\":\"overview\"} {}",
            &["Line 1"][..],
        ),
        (
            "{\"id\":\"a\",\"command\":\"find\",\"args\":{}}",
            &["\"command\" must be one of"][..],
        ),
        ("{\"id\":\"a\",\"command\":7}", &["\"command\""][..]),
        (
            "{\"id\":\"a\",\"command\":\"read\",\"args\":[]}",
            &["\"args\""][..],
        ),
        (
            "{\"id\":\"a\",\"command\":\"search\",\"args\":{\"query\":\"x\",\"bogus\":1}}",
            &["an unknown argument; search takes query"][..],
        ),
        (
            "{\"id\":\"a\",\"command\":\"search\",\"args\":{\"query\":\"x\",\"limit\":\"8\"}}",
            &["invalid search arguments"][..],
        ),
        (
            "{\"id\":\"a\",\"command\":\"overview\",\"note\":1}",
            &["an unknown field; a line has only"][..],
        ),
    ] {
        assert_refused(input, "batch_invalid", words);
    }
}

#[test]
fn a_line_cannot_set_scope_locations_refresh_output_or_a_nested_batch() {
    assert_refused(
        r#"{"id":"a","command":"search","in":"group:Payments","args":{"query":"x"}}"#,
        "batch_invalid",
        &["an unknown field", "scope is given once"],
    );
    for key in [
        "in",
        "repo",
        "exclude_path",
        "path",
        "refresh",
        "batch",
        "input",
        "timeout",
        "select",
        "json",
        "markdown",
        "scope",
        "locations",
    ] {
        let input =
            format!(r#"{{"id":"a","command":"search","args":{{"query":"x","{key}":"y"}}}}"#);
        assert_refused(
            &input,
            "batch_invalid",
            &[&format!("\"{key}\" cannot be set in a batch line")],
        );
    }
    assert_refused(
        r#"{"id":"a","command":"batch","args":{"input":"-"}}"#,
        "batch_invalid",
        &["a batch cannot contain a batch"],
    );
    // `read` names its document path; that is not a location.
    let read = parse(br#"{"id":"a","command":"read","args":{"path":"specs/Plan.docx","section":"Export rules"}}"#).unwrap();
    assert_eq!(read[0].request.command(), "read");
    assert_refused(
        r#"{"id":"a","command":"read","args":{"path":"specs/Plan.docx","repo":"."}}"#,
        "batch_invalid",
        &["\"repo\" cannot be set in a batch line"],
    );
}

#[test]
fn each_line_gets_the_same_typed_checks_as_the_flags() {
    assert_refused(
        r#"{"id":"cell","command":"read","args":{"path":"Payments.xlsx","sheet":"Payouts","slide":4}}"#,
        "incompatible_selectors",
        &["Line 1 (id \"cell\")", "--slide"],
    );
    assert_refused(
        r#"{"id":"m","command":"map","args":{}}"#,
        "command_removed",
        &["Line 1 (id \"m\")", "airk overview"],
    );
    assert_refused(
        r#"{"id":"s","command":"search","args":{"query":"x","ext":["md"]}}"#,
        "invalid_argument",
        &["Line 1 (id \"s\")"],
    );
    let search = parse(br#"{"id":"s","command":"search","args":{"query":"PAY-1047","match":"exact","kind":"definition","type":["code"],"ext":[".xlsx"],"sort":"code_first","limit":12,"strict":true}}"#).unwrap();
    let ReadRequest::Search(args) = &search[0].request else {
        panic!("not a search")
    };
    assert_eq!(args.results.limit, Some(12));
    assert_eq!(args.kind, Some(airk_core::result_page::HitKind::Definition));
    assert!(args.controls.strict);
    // One kind, not a list, and the native limits of a query, a reply and a
    // line range hold for a line as they do for a flag.
    assert_refused(
        r#"{"id":"s","command":"search","args":{"query":"x","kind":["definition"]}}"#,
        "batch_invalid",
        &["Line 1 (id \"s\")"],
    );
    for args in [
        r#"{"query":"x","max_bytes":16383}"#.to_owned(),
        r#"{"query":"x","max_bytes":1048577}"#.to_owned(),
        r#"{"query":"two\nlines"}"#.to_owned(),
        format!(r#"{{"query":"{}"}}"#, "x".repeat(513)),
    ] {
        assert_refused(
            &format!(r#"{{"id":"s","command":"search","args":{args}}}"#),
            "invalid_argument",
            &["Line 1 (id \"s\")"],
        );
    }
    assert_refused(
        r#"{"id":"r","command":"read","args":{"path":"a.rs","lines":"1:2001"}}"#,
        "invalid_argument",
        &["Line 1 (id \"r\")", "2000"],
    );
}

#[test]
fn the_deadline_is_120_seconds_and_timeout_only_reduces_it() {
    assert_eq!(deadline(None).unwrap(), DEADLINE);
    assert_eq!(
        deadline(Some(Duration::from_secs(30))).unwrap(),
        Duration::from_secs(30)
    );
    assert_eq!(
        deadline(Some(Duration::from_secs(120))).unwrap(),
        Duration::from_secs(120)
    );
    for timeout in [Duration::ZERO, Duration::from_millis(120_001)] {
        let failure = deadline(Some(timeout)).unwrap_err();
        assert_eq!(
            (failure.class, failure.error.code.as_str()),
            (ExitClass::Usage, "invalid_argument")
        );
    }
}

/// A scripted reader: each line's outcome is chosen by its ID. Each read
/// moves the shared clock on by `step`.
struct Script {
    clock: Rc<Cell<Instant>>,
    step: Duration,
    calls: Vec<(String, Option<&'static str>, Duration)>,
    text_bytes: usize,
    sizes: Vec<(&'static str, usize)>,
}

impl BatchReader for Script {
    type Context = &'static str;
    fn add(kept: &mut &'static str, later: &'static str) {
        if (*kept, later) == ("first", "second") {
            *kept = "first and second";
        }
    }
    fn read(
        &mut self,
        request: &BatchRequest,
        context: Option<&&'static str>,
        remaining: Duration,
    ) -> LineOutcome<&'static str> {
        self.calls
            .push((request.id.clone(), context.copied(), remaining));
        self.clock.set(self.clock.get() + self.step);
        let failure =
            |code: &str| CliFailure::new(ExitClass::Refused, CliError::new(code, false, "refused"));
        match request.id.as_str() {
            "fails-with-context" => LineOutcome {
                reply: Err(failure("source_missing")),
                context: Some("first"),
            },
            "fails" => LineOutcome {
                reply: Err(failure("source_missing")),
                context: None,
            },
            "changed" => LineOutcome {
                reply: Err(failure("read_context_changed")),
                context: None,
            },
            "revoked" => LineOutcome {
                reply: Err(failure("scoped_read_unavailable")),
                context: None,
            },
            "second-context" => LineOutcome {
                reply: Ok(data(2)),
                context: Some("second"),
            },
            id => LineOutcome {
                reply: Ok(data(
                    self.sizes
                        .iter()
                        .find(|(sized, _)| *sized == id)
                        .map_or(self.text_bytes, |(_, bytes)| *bytes),
                )),
                context: Some("first"),
            },
        }
    }
}

fn requests(ids: &[&str]) -> Vec<BatchRequest> {
    ids.iter()
        .enumerate()
        .map(|(index, id)| BatchRequest {
            line: index + 1,
            id: (*id).into(),
            request: ReadRequest::Overview(Default::default()),
        })
        .collect()
}

/// Run `ids` with a fake clock and a deadline `limit` after the start.
/// Returns the summary, the written lines and the reader.
fn run_script(
    ids: &[&str],
    step: Duration,
    limit: Duration,
    text_bytes: usize,
    sizes: &[(&'static str, usize)],
) -> (BatchSummary, Vec<String>, Script) {
    let start = Instant::now();
    let clock = Rc::new(Cell::new(start));
    let mut script = Script {
        clock: clock.clone(),
        step,
        calls: Vec::new(),
        text_bytes,
        sizes: sizes.to_vec(),
    };
    let mut now = || clock.get();
    let mut out = Vec::new();
    let summary = run(
        &requests(ids),
        &mut script,
        &mut now,
        start + limit,
        &mut out,
    )
    .unwrap();
    assert!(out.len() <= OUTPUT_BYTES);
    assert!(out.is_empty() || out.ends_with(b"\n"));
    let lines = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|line| {
            CliReply::decode(line).unwrap();
            line.to_owned()
        })
        .collect();
    (summary, lines, script)
}

fn execute(
    ids: &[&str],
    step: Duration,
    limit: Duration,
    text_bytes: usize,
) -> (BatchSummary, Vec<Value>, Script) {
    let (summary, lines, script) = run_script(ids, step, limit, text_bytes, &[]);
    let lines = lines
        .iter()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    (summary, lines, script)
}

/// A hand-written closing line of `overview` for `id`, which is already JSON-escaped.
fn closing(id: &str, reason: &str) -> String {
    let (retryable, message) = match reason {
        "output_limit" => (
            true,
            "No reply was delivered because the batch reached its output limit (output_limit). Send this request in a new batch.",
        ),
        "deadline" => (
            true,
            "No reply was delivered because the batch reached its deadline (deadline). Send this request in a new batch.",
        ),
        _ => unreachable!("{reason}"),
    };
    format!(
        r#"{{"schema":"airk.cli/1","ok":false,"command":"overview","id":"{id}","error":{{"code":"batch_stopped","retryable":{retryable},"message":"{message}","reason":"{reason}"}}}}"#
    )
}

#[test]
fn every_line_succeeds_in_order_and_the_context_grows() {
    let (summary, lines, script) = execute(
        &["a", "second-context", "c", "d"],
        Duration::ZERO,
        BATCH_DEADLINE,
        1,
    );
    assert_eq!(summary.class, ExitClass::Success);
    assert_eq!(
        (summary.succeeded, summary.failed, summary.unfinished),
        (4, 0, 0)
    );
    let ids: Vec<_> = lines
        .iter()
        .map(|line| line["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["a", "second-context", "c", "d"]);
    assert!(
        lines
            .iter()
            .all(|line| line["ok"] == true && line["command"] == "overview")
    );
    // Each line carries everything that the earlier replies named.
    let contexts: Vec<_> = script.calls.iter().map(|call| call.1).collect();
    assert_eq!(
        contexts,
        [
            None,
            Some("first"),
            Some("first and second"),
            Some("first and second")
        ]
    );
}

#[test]
fn a_failed_line_does_not_stop_the_batch_but_makes_it_exit_1() {
    let (summary, lines, script) = execute(
        &["fails-with-context", "fails", "c"],
        Duration::ZERO,
        BATCH_DEADLINE,
        1,
    );
    assert_eq!(summary.class, ExitClass::Refused);
    assert_eq!(
        (summary.succeeded, summary.failed, summary.stopped),
        (1, 2, None)
    );
    assert_eq!(lines[0]["error"]["code"], "source_missing");
    assert_eq!(lines[2]["ok"], true);
    // The first error after resolution supplies the context.
    assert_eq!(script.calls[1].1, Some("first"));
}

#[test]
fn a_changed_context_or_lost_access_closes_every_unfinished_id() {
    for (trigger, reason) in [
        ("changed", "read_context_changed"),
        ("revoked", "scoped_read_unavailable"),
    ] {
        let (summary, lines, script) =
            execute(&["a", trigger, "c", "d"], Duration::ZERO, BATCH_DEADLINE, 1);
        assert_eq!(summary.class, ExitClass::Refused);
        assert_eq!(script.calls.len(), 2, "no read after the stop");
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0]["ok"], true);
        assert_eq!(lines[1]["error"]["code"], reason);
        assert_eq!(lines[1].get("data"), None);
        for (line, id) in lines[2..].iter().zip(["c", "d"]) {
            assert_eq!(line["id"], id);
            assert_eq!(line["error"]["code"], "batch_stopped");
            assert_eq!(line["error"]["reason"], reason);
        }
        assert_eq!(summary.unfinished, 2);
    }
}

#[test]
fn the_one_deadline_covers_the_whole_batch() {
    // Each read takes 6 s against a 10 s deadline: "a" replies at 6 s, "b"
    // starts with the 4 s that remain and replies at 12 s, too late.
    let (summary, lines, script) = run_script(
        &["a", "b", "c", "d"],
        Duration::from_secs(6),
        Duration::from_secs(10),
        1,
        &[],
    );
    let remaining: Vec<_> = script.calls.iter().map(|call| call.2).collect();
    assert_eq!(remaining, [Duration::from_secs(10), Duration::from_secs(4)]);
    assert_eq!(summary.stopped, Some(BatchStopReason::Deadline));
    assert_eq!(summary.class, ExitClass::Refused);
    assert_eq!((summary.succeeded, summary.unfinished), (1, 3));
    assert_eq!(lines.len(), 4);
    let first: Value = serde_json::from_str(&lines[0]).unwrap();
    assert_eq!(
        (first["id"].as_str(), first["ok"].as_bool()),
        (Some("a"), Some(true))
    );
    for (line, id) in lines[1..].iter().zip(["b", "c", "d"]) {
        assert_eq!(*line, closing(id, "deadline"));
    }
}

#[test]
fn a_late_final_reply_is_not_delivered() {
    // The only read replies after the deadline, or exactly at it.
    for step in [Duration::from_secs(11), Duration::from_secs(10)] {
        let (summary, lines, script) = run_script(&["last"], step, Duration::from_secs(10), 1, &[]);
        assert_eq!(script.calls.len(), 1, "the read ran");
        assert_eq!(lines, [closing("last", "deadline")], "{step:?}");
        assert_eq!(
            (summary.class, summary.succeeded, summary.unfinished),
            (ExitClass::Refused, 0, 1)
        );
    }
    // A reply just inside the deadline is delivered.
    let (summary, lines, _) = run_script(
        &["last"],
        Duration::from_secs(9),
        Duration::from_secs(10),
        1,
        &[],
    );
    assert_eq!(summary.class, ExitClass::Success);
    let line: Value = serde_json::from_str(&lines[0]).unwrap();
    assert_eq!(line["ok"], true);
}

#[test]
fn an_expired_deadline_closes_every_validated_id_without_a_read() {
    let (summary, lines, script) = run_script(&["a", "b"], Duration::ZERO, Duration::ZERO, 1, &[]);
    assert!(script.calls.is_empty());
    assert_eq!(lines, [closing("a", "deadline"), closing("b", "deadline")]);
    assert_eq!(summary.unfinished, 2);
}

/// Input that arrives one byte per read, moving the clock on each time.
struct Trickle {
    clock: Rc<Cell<Instant>>,
    step: Duration,
    bytes: Vec<u8>,
    reads: usize,
}

impl Read for Trickle {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.reads += 1;
        self.clock.set(self.clock.get() + self.step);
        if self.bytes.is_empty() || buffer.is_empty() {
            return Ok(0);
        }
        buffer[0] = self.bytes.remove(0);
        Ok(1)
    }
}

fn trickle(text: &str, step: Duration, limit: Duration) -> (Result<Vec<u8>, CliFailure>, usize) {
    let start = Instant::now();
    let clock = Rc::new(Cell::new(start));
    let mut input = Trickle {
        clock: clock.clone(),
        step,
        bytes: text.as_bytes().to_vec(),
        reads: 0,
    };
    let result = read_input(&mut input, start + limit, &mut || clock.get());
    (result, input.reads)
}

fn assert_intake_deadline(result: Result<Vec<u8>, CliFailure>) {
    let failure = result.unwrap_err();
    assert_eq!(failure.class, ExitClass::Refused);
    assert_eq!(failure.error.code, "batch_input_deadline");
    assert!(failure.error.retryable);
    assert!(failure.error.hint.is_some());
    let reply = failure.reply("batch");
    assert_eq!(reply.id, None, "no line was validated");
    CliReply::decode(&reply.to_line()).unwrap();
}

#[test]
fn stalled_intake_ends_at_the_deadline() {
    let line = "{\"id\":\"a\",\"command\":\"overview\"}\n";
    // One byte a second: the line and its end arrive within a minute.
    let (result, _) = trickle(line, Duration::from_secs(1), Duration::from_secs(60));
    assert_eq!(result.unwrap(), line.as_bytes());
    // One byte every 4 s against 10 s: the third read returns too late.
    let (result, reads) = trickle(line, Duration::from_secs(4), Duration::from_secs(10));
    assert_intake_deadline(result);
    assert_eq!(reads, 3);
    // The end of input itself arrives late.
    let (result, reads) = trickle("", Duration::from_secs(11), Duration::from_secs(10));
    assert_intake_deadline(result);
    assert_eq!(reads, 1);
    // An expired deadline reads nothing.
    let (result, reads) = trickle(line, Duration::from_secs(1), Duration::ZERO);
    assert_intake_deadline(result);
    assert_eq!(reads, 0);
}

/// An owned input that never ends until the test lets it.
struct Blocked(std::sync::mpsc::Receiver<()>);

impl Read for Blocked {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        let _ = self.0.recv();
        Ok(0)
    }
}

#[test]
fn an_owned_input_that_never_ends_cannot_hold_the_batch() {
    // The read never ends. The deadline has passed, so intake returns
    // without waiting.
    let (release, wait) = std::sync::mpsc::channel();
    assert_intake_deadline(read_opened_input(move || Ok(Blocked(wait)), Instant::now()));
    drop(release);
}

#[test]
fn a_stalled_open_cannot_hold_the_batch() {
    // The open itself never returns, as with a FIFO that has no writer.
    let (release, wait) = std::sync::mpsc::channel::<()>();
    assert_intake_deadline(read_opened_input(
        move || {
            let _ = wait.recv();
            Ok(std::io::empty())
        },
        Instant::now(),
    ));
    drop(release);
}

#[test]
fn an_open_that_fails_in_time_is_an_unreadable_input() {
    let failure = read_opened_input(
        || Err::<std::io::Empty, _>(std::io::Error::from(ErrorKind::NotFound)),
        far(),
    )
    .unwrap_err();
    assert_eq!(failure.class, ExitClass::Usage);
    assert_eq!(failure.error.code, "batch_input_unreadable");
    assert!(!failure.error.retryable);
    assert!(
        failure
            .error
            .message
            .starts_with("The file given with --input could not be opened:"),
        "{}",
        failure.error.message
    );
}

/// A clock that returns `times` (seconds after the start) in order, then
/// `after` for every later reading.
fn sampled(start: Instant, times: &[u64], after: u64) -> impl FnMut() -> Instant + '_ {
    let mut times = times.iter().copied();
    move || start + Duration::from_secs(times.next().unwrap_or(after))
}

#[test]
fn a_timely_reply_whose_delivery_check_is_late_is_not_written() {
    // The runner reads the clock before each read, after it returns and
    // immediately before the write. Against a 10 s deadline, "a" is read at
    // 0 s, returns at 1 s and is written at 2 s; "b" is read at 3 s and
    // returns at 4 s, in time, but its line is ready only at 10 s.
    let start = Instant::now();
    let mut script = Script {
        clock: Rc::new(Cell::new(start)),
        step: Duration::ZERO,
        calls: Vec::new(),
        text_bytes: 1,
        sizes: Vec::new(),
    };
    let mut now = sampled(start, &[0, 1, 2, 3, 4], 10);
    let mut out = Vec::new();
    let summary = run(
        &requests(&["a", "b"]),
        &mut script,
        &mut now,
        start + Duration::from_secs(10),
        &mut out,
    )
    .unwrap();
    let lines: Vec<String> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(script.calls.len(), 2, "both reads ran and returned in time");
    assert_eq!(lines.len(), 2);
    let first: Value = serde_json::from_str(&lines[0]).unwrap();
    assert_eq!(
        (first["id"].as_str(), first["ok"].as_bool()),
        (Some("a"), Some(true))
    );
    assert_eq!(lines[1], closing("b", "deadline"));
    assert_eq!(summary.stopped, Some(BatchStopReason::Deadline));
    assert_eq!(
        (summary.class, summary.succeeded, summary.unfinished),
        (ExitClass::Refused, 1, 1)
    );

    // The same reads with the delivery check at 9 s: both lines are written.
    let mut script = Script {
        clock: Rc::new(Cell::new(start)),
        step: Duration::ZERO,
        calls: Vec::new(),
        text_bytes: 1,
        sizes: Vec::new(),
    };
    let mut now = sampled(start, &[0, 1, 2, 3, 4], 9);
    let mut out = Vec::new();
    let summary = run(
        &requests(&["a", "b"]),
        &mut script,
        &mut now,
        start + Duration::from_secs(10),
        &mut out,
    )
    .unwrap();
    assert_eq!(summary.class, ExitClass::Success);
    assert_eq!(summary.succeeded, 2);
}

#[test]
fn the_output_limit_keeps_room_for_one_closing_line_per_unfinished_id() {
    // IDs that need JSON escaping: q"1 and t\2.
    let ids = ["big", "q\"1", "t\\2"];
    let (q1, t2) = (
        closing(r#"q\"1"#, "output_limit"),
        closing(r#"t\\2"#, "output_limit"),
    );
    // The output-limit line is as long as the longest closing line of these
    // IDs (the read_context_changed one), so it is what the reserve holds.
    let longest = r#"{"schema":"airk.cli/1","ok":false,"command":"overview","id":"q\"1","error":{"code":"batch_stopped","retryable":false,"message":"Not run: the batch stopped because the indexed evidence changed (read_context_changed). Start a new batch.","reason":"read_context_changed"}}"#;
    assert_eq!((q1.len(), longest.len()), (269, 269));
    let reserve = q1.len() + 1 + t2.len() + 1;
    // The success line of "big" without text, written by hand.
    let empty = format!(
        r#"{{"schema":"airk.cli/1","ok":true,"command":"overview","id":"big","data":{{{},"text":""}}}}"#,
        &STATUS[1..STATUS.len() - 1]
    );

    // "big" fills the output exactly up to the reserve: it is written, and
    // the next reply, larger than its closing line, closes both later IDs.
    let fits = OUTPUT_BYTES - reserve - 1 - empty.len();
    let (summary, lines, script) =
        run_script(&ids, Duration::ZERO, DEADLINE, 1024, &[("big", fits)]);
    assert_eq!(script.calls.len(), 2);
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].len(), empty.len() + fits);
    assert_eq!(lines[1..], [q1.clone(), t2.clone()]);
    assert_eq!(
        lines.iter().map(|line| line.len() + 1).sum::<usize>(),
        OUTPUT_BYTES
    );
    assert_eq!(summary.stopped, Some(BatchStopReason::OutputLimit));
    assert_eq!((summary.succeeded, summary.unfinished), (1, 2));

    // One byte more and "big" alone would still fit in 8 MiB, but not with
    // room to close the other two: all three close.
    let (summary, lines, script) =
        run_script(&ids, Duration::ZERO, DEADLINE, 1024, &[("big", fits + 1)]);
    assert_eq!(
        script.calls.len(),
        1,
        "the read ran but its reply did not fit"
    );
    // The line and its line ending alone fit.
    assert!(empty.len() + fits + 1 < OUTPUT_BYTES);
    assert_eq!(lines, [closing("big", "output_limit"), q1, t2]);
    assert_eq!((summary.succeeded, summary.unfinished), (0, 3));
}
