// SPDX-License-Identifier: Apache-2.0
//! Read contract vectors over independently written expectations and retained 1D rows.

use airk_core::{
    agent_assist::receipt::{CaptureState, Completion, Runner},
    index_catalog::SourceRootId,
    tool_names::{MCP_TOOLS, native_name_of_public},
    workbench_records::{
        Action, Capture, Gap, GapKind, Observation, RecordBody, RetentionMode, TestCounts,
        TrailEvent, WorkRecord, execution_evidence,
        reads::{
            ClientCoverage, ExecutionComparison, LeadBasis, LeadCoverage, READ_WORK_SCHEMA,
            READ_WORK_TOOL, ReadBounds, ReadGapKind, ReadRefusal, ReadWork, ReadWorkOutcome,
            ReadWorkResult, Recording, RelatedLead, TRAIL_QUERY_SCHEMA, TRAIL_QUERY_TOOL,
            TrailBinding, TrailCursorBinding, TrailDisclosure, TrailPage, TrailQuery,
            TrailQueryOutcome, TrailQueryResult, TrailReadGap, TrailReadGapKind, TrailSummary,
            TurnComparison, WorkAccess, WorkCursorBinding, WorkDisclosure, WorkPage, WorkView,
            has_witnessed_open, project_event, project_i2_trail,
            project_saved_work as project_authorized_work, schema_document, trail_status,
            turn_witnesses,
        },
    },
};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn project_saved_work(
    request: &ReadWork,
    disclosure: &WorkDisclosure<'_>,
    row: Option<&WorkRecord>,
    now: u64,
) -> (
    airk_core::workbench_records::reads::WorkStatus,
    Option<airk_core::workbench_records::reads::SavedWorkRecord>,
) {
    // The retained v1 fixture's output assertion is independently admitted.
    let visible = "00000000000000000000000000000004".parse().unwrap();
    project_authorized_work(request, disclosure, row, now, |witness| {
        Ok(witness.event_id == visible)
    })
    .unwrap()
}

#[test]
fn browser_saved_work_text_is_pinned_to_the_expanded_record() {
    let note = WorkRecord::decode(WORK_ROWS.lines().next().unwrap().as_bytes()).unwrap();
    let evidence = WorkRecord::decode(WORK_ROWS.lines().nth(1).unwrap().as_bytes()).unwrap();
    let root = "src_0000000000000000000000000000000c".parse().unwrap();
    let detail = |class, id| {
        serde_json::from_value::<ReadWork>(json!({"ref":{"class":class,"id":id},"view":"detail"}))
            .unwrap()
    };
    let request = detail("review_note", note.id);
    let other = detail("selected_evidence", evidence.id);
    let roots = [root];
    let mut disclosure = WorkDisclosure {
        index: note.index_id,
        roots: &roots,
        access: Some(WorkAccess::BrowserTitles),
    };
    let now = note.saved_at_ms;
    let (_, title) = project_saved_work(&request, &disclosure, Some(&note), now);
    assert!(title.unwrap().full_text.is_none());

    disclosure.access = Some(WorkAccess::BrowserDetail {
        reference: request.reference,
    });
    let (_, expanded) = project_saved_work(&request, &disclosure, Some(&note), now);
    let text = serde_json::to_string(&expanded.unwrap().full_text.unwrap()).unwrap();
    assert!(text.contains("Hold until the second export check completes."));
    assert!(!text.contains("The export requires a separate archive check."));
    assert!(
        project_saved_work(&other, &disclosure, Some(&evidence), now)
            .1
            .is_none()
    );
    let mut trace = request;
    trace.view = Some(WorkView::Trace);
    assert!(
        project_saved_work(&trace, &disclosure, Some(&note), now)
            .1
            .is_none()
    );
}

const FIXTURE: &str = include_str!("fixtures/workbench_reads/cases-v1.json");
const TRAIL_ROWS: &str = include_str!("fixtures/workbench_records/trail-event-v1.jsonl");
const WORK_ROWS: &str = include_str!("fixtures/workbench_records/record-v1.jsonl");

fn cases(section: &Value) -> &[Value] {
    section.as_array().expect("case array")
}

fn trail_window(fixture: &Value, events: &[TrailEvent]) -> Value {
    let queries: Vec<_> = cases(&fixture["queries"])
        .iter()
        .map(|case| {
            let query: TrailQuery = serde_json::from_value(case["args"].clone()).unwrap();
            let actual = query.validate().ok().map(|_| {
                events
                    .iter()
                    .filter(|row| query.matches(row))
                    .map(|row| row.sequence)
                    .collect::<Vec<_>>()
            });
            assert_eq!(json!(actual), case["expected"], "{}", case["args"]);
            json!({"args":case["args"], "sequence":actual})
        })
        .collect();

    let cursor: Vec<_> = cases(&fixture["cursor"])
        .iter()
        .map(|case| {
            let fingerprint = |args: &Value| {
                serde_json::from_value::<TrailQuery>(args.clone())
                    .unwrap()
                    .selector_fingerprint()
                    .unwrap()
            };
            let same = fingerprint(&case["left"]) == fingerprint(&case["right"]);
            assert_eq!(json!(same), case["same"], "{case}");
            json!({"left":case["left"], "right":case["right"], "same":same})
        })
        .collect();

    let mut bounds = fixture["window_bytes"].clone();
    let byte_bounds = json!({"limit":bounds["limit"], "max_bytes":bounds["max_bytes"]});
    let bounds_args: TrailQuery = serde_json::from_value(byte_bounds.clone()).unwrap();
    let validated = bounds_args.validate().unwrap();
    assert_eq!(serde_json::to_value(validated).unwrap(), byte_bounds);
    for (name, expected) in [("fits_text_bytes", true), ("rejects_text_bytes", false)] {
        let sample = "a".repeat(serde_json::from_value(bounds[name].clone()).unwrap());
        assert_eq!(validated.fits(&sample), expected, "{name}");
        bounds[format!("{name}_result")] = json!(expected);
    }
    json!({"query":queries, "cursor":cursor, "byte_limit":bounds})
}

fn trail_interpretation(fixture: &Value, events: &[TrailEvent]) -> Value {
    let first = &events[0];
    let Observation::CommandLaunch { execution_id, .. } = first.event else {
        panic!("launch witness missing");
    };
    let execution: Vec<_> = cases(&fixture["execution"])
        .iter()
        .map(|case| {
            let prefix: usize = serde_json::from_value(case["prefix"].clone()).unwrap();
            let actual = execution_evidence(
                &events[..prefix],
                first.index_id,
                first.session_id,
                execution_id,
            );
            assert_eq!(json!(actual), case["expected"], "{case}");
            json!({"prefix":prefix, "result":actual})
        })
        .collect();
    let turn = turn_witnesses(
        events,
        first.index_id,
        first.session_id,
        first.turn_id.unwrap(),
    );
    assert_eq!(serde_json::to_value(&turn).unwrap(), fixture["turn"]);

    let locator = events[3].event.locator().unwrap();
    let leads: Vec<_> = cases(&fixture["leads"])
        .iter()
        .map(|case| {
            let mut source = locator.clone();
            let mut action = Action::Read;
            let change = case["change"].as_str().unwrap();
            match change {
                "none" => {}
                "different_root_same_relative_name" => {
                    source.source_root_id = "src_00000000000000000000000000000063".parse().unwrap();
                }
                "different_publication" => source.publication.generation += 1,
                "different_action" => action = Action::Edit,
                _ => panic!("unknown lead case {change}"),
            }
            let mut draft = events[3].draft();
            draft.publication = Some(source.publication);
            draft.event = Observation::FileAction { action, source };
            let row = TrailEvent::stamp(
                draft,
                4,
                events[3].saved_at_ms,
                Capture::Outline,
                RetentionMode::Days90,
            )
            .unwrap();
            let open = has_witnessed_open(locator, &[row]);
            assert_eq!(json!(open), case["open_witnessed"], "{change}");
            json!({"change":change, "open_witnessed":open})
        })
        .collect();
    json!({"execution":execution, "turn":turn, "leads":leads})
}

fn trail_privacy(fixture: &Value, events: &[TrailEvent]) -> Value {
    let root = events[3].event.locator().unwrap().source_root_id;
    let stored = &events[2];
    let mut draft = stored.draft();
    draft.event = Observation::AgentStatement {
        statement_text: Some("synthetic agent claim".into()),
    };
    let row = TrailEvent::stamp(
        draft,
        stored.sequence,
        stored.saved_at_ms,
        Capture::FullText,
        RetentionMode::Days90,
    )
    .unwrap();

    let result: Vec<_> = cases(&fixture["privacy"])
        .iter()
        .map(|case| {
            let scope = TrailDisclosure {
                index: stored.index_id,
                session: stored.session_id,
                roots: &[root],
                requested: serde_json::from_value(case["requested"].clone()).unwrap(),
                admitted: serde_json::from_value(case["admitted"].clone()).unwrap(),
                full_text_safe: case["safe"].as_bool().unwrap(),
                test_labels_safe: false,
            };
            let projected = project_event(&row, &scope, row.saved_at_ms).unwrap();
            assert_eq!(projected.row.capture, Capture::FullText);
            assert_eq!(projected.row.status, stored.status);
            assert_eq!(projected.row.witness, stored.witness);
            let Observation::AgentStatement { statement_text } = projected.row.event else {
                panic!("statement disappeared");
            };
            let actual = json!({
                "capture":projected.disclosed_capture,
                "withheld":projected.withheld_text,
                "text":statement_text,
            });
            assert_eq!(actual, case["expected"], "{}", case["name"]);
            json!({"name":case["name"], "result":actual})
        })
        .collect();

    let scope = TrailDisclosure {
        index: stored.index_id,
        session: stored.session_id,
        roots: &[],
        requested: Capture::Outline,
        admitted: Capture::Outline,
        full_text_safe: false,
        test_labels_safe: false,
    };
    let location_released = project_event(&events[3], &scope, events[3].saved_at_ms).is_some();
    assert_eq!(
        json!(location_released),
        fixture["outside_root_location_released"]
    );
    let stored_receipt = &events[3];
    let mut draft = stored_receipt.draft();
    draft.gaps.push(Gap {
        kind: GapKind::OutOfRoot,
        count: Some(1),
    });
    draft.event = Observation::TestReceipt {
        execution_id: "0000000000000000000000000000000f".parse().unwrap(),
        runner: Runner::Cargo,
        completion: Completion::FinishedTests,
        capture_state: CaptureState::Complete,
        counts: Some(TestCounts {
            passed: 2,
            failed: 1,
            ignored: 0,
        }),
        failing_names: vec!["D:/outside/tests.rs".into()],
    };
    let receipt = TrailEvent::stamp(
        draft,
        stored_receipt.sequence,
        stored_receipt.saved_at_ms,
        Capture::FullText,
        RetentionMode::Days90,
    )
    .unwrap();
    let receipt_scope = TrailDisclosure {
        requested: Capture::FullText,
        admitted: Capture::FullText,
        full_text_safe: true,
        test_labels_safe: true,
        ..scope
    };
    let projected = project_event(&receipt, &receipt_scope, receipt.saved_at_ms).unwrap();
    let Observation::TestReceipt {
        counts,
        failing_names,
        ..
    } = projected.row.event
    else {
        panic!("receipt disappeared");
    };
    let receipt_result = json!({
        "capture": projected.disclosed_capture,
        "withheld": projected.withheld_text,
        "counts": counts,
        "failing_names": failing_names,
    });
    assert_eq!(receipt_result, fixture["out_of_root_receipt"]);
    json!({
        "text":result,
        "outside_root_location_released":location_released,
        "out_of_root_receipt":receipt_result,
    })
}

fn saved_work(fixture: &Value, root: SourceRootId) -> Vec<Value> {
    let records: Vec<_> = WORK_ROWS
        .lines()
        .map(|line| WorkRecord::decode(line.as_bytes()).unwrap())
        .collect();
    let index = records[0].index_id;
    for invalid in cases(&fixture["invalid_work"]) {
        let result = serde_json::from_value::<ReadWork>(invalid.clone())
            .ok()
            .and_then(|request| request.validate().ok());
        assert!(result.is_none(), "{invalid}");
    }
    cases(&fixture["work"])
        .iter()
        .map(|case| {
            let request: ReadWork = serde_json::from_value(case["request"].clone()).unwrap();
            request.validate().unwrap();
            let row = serde_json::from_value::<Option<usize>>(case["record"].clone())
                .unwrap()
                .map(|index| &records[index]);
            let roots = [root];
            let disclosure = WorkDisclosure {
                index,
                roots: if case["roots"] == true { &roots } else { &[] },
                access: case["disclosed"]
                    .as_bool()
                    .unwrap()
                    .then_some(WorkAccess::OwnerPrivate),
            };
            let (actual, _) =
                project_saved_work(&request, &disclosure, row, case["now_ms"].as_u64().unwrap());
            assert_eq!(json!(actual), case["expected"], "{case}");
            json!({"request":case["request"], "status":actual})
        })
        .collect()
}

#[test]
fn workbench_read_semantic_cases() {
    let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
    assert_eq!(fixture["schema"], "airk.workbench.read-semantic-cases/1");
    let roster = MCP_TOOLS;
    assert_eq!(json!(roster), fixture["roster"]);
    for name in [TRAIL_QUERY_TOOL, READ_WORK_TOOL] {
        assert_eq!(
            json!(native_name_of_public(name)),
            fixture["native_names"][name]
        );
    }

    let events: Vec<_> = TRAIL_ROWS
        .lines()
        .map(|line| TrailEvent::decode(line.as_bytes()).unwrap())
        .collect();
    let availability: Vec<_> = cases(&fixture["availability"])
        .iter()
        .map(|case| {
            let binding: TrailBinding = serde_json::from_value(case["binding"].clone()).unwrap();
            let actual = trail_status(binding, case["has_rows"].as_bool().unwrap());
            assert_eq!(json!(actual), case["expected"], "{case}");
            json!({"binding":binding, "has_rows":case["has_rows"], "status":actual})
        })
        .collect();
    let root = events[3].event.locator().unwrap().source_root_id;
    let result = json!({
        "schema":fixture["schema"],
        "roster":roster,
        "availability":availability,
        "window":trail_window(&fixture, &events),
        "interpretation":trail_interpretation(&fixture, &events),
        "privacy":trail_privacy(&fixture, &events),
        "work":saved_work(&fixture, root)
    });
    if let Some(path) = std::env::var_os("AIRK_WORKBENCH_READ_CASES_OUTPUT") {
        fs::write(path, serde_json::to_string_pretty(&result).unwrap() + "\n").unwrap();
    }
}

#[test]
fn workbench_read_argument_refusals() {
    let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
    for input in cases(&fixture["strict_trail"]) {
        assert!(
            serde_json::from_str::<TrailQuery>(input.as_str().unwrap()).is_err(),
            "{input}"
        );
    }
    for input in cases(&fixture["strict_work"]) {
        assert!(
            serde_json::from_str::<ReadWork>(input.as_str().unwrap()).is_err(),
            "{input}"
        );
    }
    let expected: ReadBounds = serde_json::from_value(fixture["default_bounds"].clone()).unwrap();
    assert_eq!(TrailQuery::default().validate().unwrap(), expected);
}

#[test]
fn workbench_read_schema() {
    let schema = schema_document();
    if let Some(path) = std::env::var_os("AIRK_WORKBENCH_READ_SCHEMA_OUTPUT") {
        fs::write(path, serde_json::to_string_pretty(&schema).unwrap() + "\n").unwrap();
    } else {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packages/contracts-gen/workbench_reads.schema.json");
        let retained: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(schema, retained);
    }
}

const REVIEW_FIXTURE: &str = include_str!("fixtures/workbench_reads/review-v1.json");

#[test]
fn workbench_read_review_envelopes() {
    let fixture: Value = serde_json::from_str(REVIEW_FIXTURE).unwrap();
    assert_eq!(fixture["schema"], "airk.workbench.read-review-cases/1");
    let trail = assert_trail_envelope(&fixture);
    let work = assert_work_envelopes(&fixture);
    let refusals: Vec<_> = cases(&fixture["refusals"])
        .iter()
        .map(|expected| {
            let reason = match expected["result"]["reason"].as_str().unwrap() {
                "byte_limit" => ReadRefusal::ByteLimit {
                    required_bytes: serde_json::from_value(
                        expected["result"]["required_bytes"].clone(),
                    )
                    .unwrap(),
                },
                "cursor_expired" => ReadRefusal::CursorExpired,
                other => panic!("unknown refusal {other}"),
            };
            let actual = if expected["schema"] == TRAIL_QUERY_SCHEMA {
                json!(TrailQueryResult::new(TrailQueryOutcome::Refused(reason)))
            } else {
                assert_eq!(expected["schema"], READ_WORK_SCHEMA);
                json!(ReadWorkResult::new(ReadWorkOutcome::Refused(reason)))
            };
            assert_eq!(&actual, expected);
            actual
        })
        .collect();
    let mut invalid = trail.clone();
    invalid["schema"] = json!("airk.workbench.trail-query/2");
    assert!(serde_json::from_value::<TrailQueryResult>(invalid).is_err());
    let mut invalid = work[0].clone();
    invalid["result"]["record"]
        .as_object_mut()
        .unwrap()
        .remove("full_text");
    assert!(serde_json::from_value::<ReadWorkResult>(invalid).is_err());
    let mut invalid = refusals[0].clone();
    invalid["result"]
        .as_object_mut()
        .unwrap()
        .remove("required_bytes");
    assert!(serde_json::from_value::<TrailQueryResult>(invalid).is_err());

    if let Some(path) = std::env::var_os("AIRK_WORKBENCH_READ_REVIEW_OUTPUT") {
        let result =
            json!({"schema": fixture["schema"], "trail":trail, "work":work, "refusals":refusals});
        fs::write(path, serde_json::to_string_pretty(&result).unwrap() + "\n").unwrap();
    }
}

fn assert_trail_envelope(fixture: &Value) -> Value {
    let launch = TrailEvent::decode(TRAIL_ROWS.lines().next().unwrap().as_bytes()).unwrap();
    let evidence = WorkRecord::decode(WORK_ROWS.lines().nth(1).unwrap().as_bytes()).unwrap();
    let RecordBody::SelectedEvidence { source, .. } = evidence.body else {
        panic!("evidence locator missing");
    };
    let Observation::CommandLaunch { execution_id, .. } = launch.event else {
        panic!("expected a launch");
    };
    let mut draft = launch.draft();
    draft.event = Observation::CommandLaunch {
        execution_id,
        command_text: Some(fixture["launch_text"].as_str().unwrap().to_owned()),
    };
    let row = TrailEvent::stamp(
        draft,
        launch.sequence,
        launch.saved_at_ms,
        Capture::FullText,
        RetentionMode::Days90,
    )
    .unwrap();
    let disclosure = TrailDisclosure {
        index: row.index_id,
        session: row.session_id,
        roots: &[source.source_root_id],
        requested: Capture::Outline,
        admitted: Capture::FullText,
        full_text_safe: true,
        test_labels_safe: false,
    };
    for case in cases(&fixture["trail_retention"]) {
        let projected = project_event(&row, &disclosure, case["now_ms"].as_u64().unwrap());
        assert_eq!(json!(projected.is_some()), case["expected"], "{case}");
    }

    let event = project_event(&row, &disclosure, row.saved_at_ms).unwrap();
    let turn_id = row.turn_id.unwrap();
    let witnesses = turn_witnesses(
        std::slice::from_ref(&event.row),
        row.index_id,
        row.session_id,
        turn_id,
    );
    let execution = execution_evidence(
        std::slice::from_ref(&event.row),
        row.index_id,
        row.session_id,
        execution_id,
    );
    let result = TrailQueryResult::from_page(TrailPage {
        status: trail_status(
            TrailBinding::Session {
                recording: Recording::On,
                client: ClientCoverage::Supported,
            },
            true,
        ),
        index_id: Some(row.index_id),
        session_id: Some(row.session_id),
        recording: Recording::On,
        client_coverage: ClientCoverage::Supported,
        supported_capture: Some(Capture::FullText),
        disclosed_capture: Capture::Outline,
        gaps: vec![TrailReadGap {
            kind: TrailReadGapKind::Projected(ReadGapKind::UndisclosedText),
            count: Some(1),
        }],
        events: vec![event],
        unavailable: vec![],
        write_folder_outside_project: false,
        summary: TrailSummary::default(),
        comparisons: vec![TurnComparison {
            turn_id,
            asserted_event_ids: witnesses.asserted_event_ids,
            observed_event_ids: witnesses.observed_event_ids,
            executions: vec![ExecutionComparison {
                execution_id,
                termination: execution.termination,
                output_check_event_ids: Vec::new(),
            }],
        }],
        related_leads: vec![RelatedLead {
            locator: source,
            basis: LeadBasis::RelatedOpenNotWitnessed,
        }],
        lead_coverage: LeadCoverage::Partial,
        next_cursor: Some("sealed-test-token".into()),
    });
    let encoded = serde_json::to_vec(&result).unwrap();
    let actual: Value = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(actual, fixture["trail_page"]);
    assert_eq!(
        serde_json::from_slice::<TrailQueryResult>(&encoded).unwrap(),
        result
    );
    actual
}

fn assert_work_envelopes(fixture: &Value) -> Vec<Value> {
    let mut records: Vec<_> = WORK_ROWS
        .lines()
        .map(|line| WorkRecord::decode(line.as_bytes()).unwrap())
        .collect();
    records.extend(
        cases(&fixture["extra_work_records"])
            .iter()
            .map(|record| WorkRecord::decode(&serde_json::to_vec(record).unwrap()).unwrap()),
    );
    let RecordBody::SelectedEvidence { ref source, .. } = records[1].body else {
        panic!("evidence locator missing");
    };
    cases(&fixture["work"])
        .iter()
        .map(|case| {
            let expected = &case["expected"];
            let row = &records[case["source"].as_u64().unwrap() as usize];
            let request: ReadWork =
                serde_json::from_value(json!({"ref":expected["result"]["ref"]})).unwrap();
            let access: WorkAccess = serde_json::from_value(case["access"].clone()).unwrap();
            let disclosure = WorkDisclosure {
                index: row.index_id,
                roots: &[source.source_root_id],
                access: Some(access),
            };
            let (status, record) = project_saved_work(
                &request,
                &disclosure,
                Some(row),
                case["now_ms"].as_u64().unwrap(),
            );
            let result = ReadWorkResult::from_page(WorkPage {
                status,
                view: WorkView::Detail,
                reference: request.reference,
                disclosure: access.level(),
                record,
                references: Vec::new(),
                next_cursor: None,
            });
            let encoded = serde_json::to_vec(&result).unwrap();
            let actual: Value = serde_json::from_slice(&encoded).unwrap();
            assert_eq!(&actual, expected, "{}", case["name"]);
            assert_eq!(
                actual.to_string().contains("saved_at_ms"),
                actual["result"]["record"]["full_text"].is_object(),
                "only the full text of a record tells when it was saved: {}",
                case["name"]
            );
            assert_eq!(
                serde_json::from_slice::<ReadWorkResult>(&encoded).unwrap(),
                result
            );
            actual
        })
        .collect()
}

fn cursor_context(binding: &Value, case: &Value) -> Value {
    let mut context = binding["context"].clone();
    if let Some(path) = case["replace"].as_str() {
        *context.pointer_mut(path).unwrap() = case["with"].clone();
    }
    context
}

fn cursor_resume<T: serde::Serialize>(result: Result<T, ReadRefusal>) -> Value {
    match result {
        Ok(position) => json!(position),
        Err(reason) => json!(reason),
    }
}

#[test]
fn workbench_read_cursor_bindings() {
    let fixture: Value = serde_json::from_str(REVIEW_FIXTURE).unwrap();
    let trail = &fixture["trail_cursor"];
    let mut binding: TrailCursorBinding = serde_json::from_value(trail["binding"].clone()).unwrap();
    for case in cases(&trail["cases"]) {
        let current = serde_json::from_value(cursor_context(&trail["binding"], case)).unwrap();
        assert_eq!(
            cursor_resume(binding.resume(&current)),
            case["expected"],
            "{}",
            case["name"]
        );
    }
    binding.examined_sequence = trail["invalid_fence"]["examined_sequence"]
        .as_u64()
        .unwrap();
    assert_eq!(
        cursor_resume(binding.resume(&binding.context)),
        trail["invalid_fence"]["expected"]
    );
    let work = &fixture["work_cursor"];
    let binding: WorkCursorBinding = serde_json::from_value(work["binding"].clone()).unwrap();
    for case in cases(&work["cases"]) {
        let current = serde_json::from_value(cursor_context(&work["binding"], case)).unwrap();
        assert_eq!(
            cursor_resume(binding.resume(&current)),
            case["expected"],
            "{}",
            case["name"]
        );
    }
}

#[test]
fn workbench_read_test_label_safety() {
    let fixture: Value = serde_json::from_str(REVIEW_FIXTURE).unwrap();
    let event = TrailEvent::decode(TRAIL_ROWS.lines().last().unwrap().as_bytes()).unwrap();
    let Observation::OutputAssertion { execution_id, .. } = event.event else {
        panic!("expected typed receipt witness");
    };
    for case in cases(&fixture["test_labels"]) {
        let mut draft = event.draft();
        let counts = Some(TestCounts {
            passed: 2,
            failed: 1,
            ignored: 0,
        });
        draft.event = Observation::TestReceipt {
            execution_id,
            runner: Runner::Cargo,
            completion: Completion::FinishedTests,
            capture_state: CaptureState::Complete,
            counts,
            failing_names: serde_json::from_value(case["input"].clone()).unwrap(),
        };
        let row = TrailEvent::stamp(
            draft,
            event.sequence,
            event.saved_at_ms,
            Capture::Outline,
            RetentionMode::Days90,
        )
        .unwrap();
        let disclosure = TrailDisclosure {
            index: row.index_id,
            session: row.session_id,
            roots: &[],
            requested: Capture::Outline,
            admitted: Capture::Outline,
            full_text_safe: false,
            test_labels_safe: case["trusted"].as_bool().unwrap(),
        };
        let projected = project_event(&row, &disclosure, row.saved_at_ms).unwrap();
        let Observation::TestReceipt {
            counts: projected_counts,
            failing_names,
            ..
        } = projected.row.event
        else {
            panic!("receipt disappeared");
        };
        assert_eq!(counts, projected_counts);
        assert_eq!(json!(failing_names), case["expected"], "{case}");
    }
}

#[test]
fn workbench_read_i2_notice_uses_the_admitted_native_page() {
    let fixture: Value = serde_json::from_str(REVIEW_FIXTURE).unwrap();
    let native: TrailQueryResult = serde_json::from_value(assert_trail_envelope(&fixture)).unwrap();
    let TrailQueryOutcome::Page(mut page) = native.result else {
        panic!("expected a native page");
    };
    let owner = "01010101010101010101010101010101".parse().unwrap();
    let scope = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
        .parse()
        .unwrap();
    let expected = json!({
        "status":"trail_read",
        "events":[{
            "cursor":{
                "owner_id":"01010101010101010101010101010101",
                "index_id":"idx_0000000000000000000000000000000a",
                "session_id":"0000000000000000000000000000000d",
                "scope_identity":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                "sequence":1
            },
            "notice":{
                "event_id":"00000000000000000000000000000001",
                "index_id":"idx_0000000000000000000000000000000a",
                "session_id":"0000000000000000000000000000000d",
                "turn_id":"0000000000000000000000000000000e",
                "sequence":1,"status":"observed","observation_kind":"command_launch"
            }
        }],
        "next_cursor":{
            "owner_id":"01010101010101010101010101010101",
            "index_id":"idx_0000000000000000000000000000000a",
            "session_id":"0000000000000000000000000000000d",
            "scope_identity":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            "sequence":1
        },
        "gap":false
    });
    assert_eq!(project_i2_trail(&page, owner, scope, true), expected);
    page.events.clear();
    assert_eq!(
        project_i2_trail(&page, owner, scope, false),
        json!({"status":"trail_read","events":[],"next_cursor":null,"gap":true})
    );
}

#[test]
fn project_record_browse_semantic_vectors() {
    use airk_core::workbench_records::reads::{
        ProjectWorkList, ProjectWorkListResult, ReadWorkRequest, WorkList,
    };
    let request = json!({
        "view":"project_list","project_id":"prj_0000000000000000000000000000000d",
        "classes":["decision","activity"],"retention":"until_removed","limit":2,"max_bytes":4096,"cursor":null
    });
    let native: ProjectWorkList = serde_json::from_value(request.clone()).unwrap();
    assert_eq!(serde_json::to_value(&native).unwrap(), request);
    assert!(serde_json::from_value::<ReadWorkRequest>(request).is_err());
    assert_eq!(WorkList::from(native).validate().unwrap().limit, 2);
    let response = json!({"schema":"airk.workbench.read-work-list/2","result":{
        "project_id":"prj_0000000000000000000000000000000d","disclosure":"titles_only",
        "records":[{"status":"omitted","reason":"outside_scope"},{"status":"omitted","reason":"scope_unverifiable"}],
        "next_cursor":null
    }});
    let parsed: ProjectWorkListResult = serde_json::from_value(response.clone()).unwrap();
    assert_eq!(serde_json::to_value(parsed).unwrap(), response);
    for field in ["index_id", "ref", "owner", "record", "saved_at_ms"] {
        let mut leak = response.clone();
        leak["result"]["records"][0][field] = json!("identifying data");
        assert!(
            serde_json::from_value::<ProjectWorkListResult>(leak).is_err(),
            "{field}"
        );
    }

    // Decision 156: a found row of this list has its save time, and nothing else of the full text.
    let mut found = response.clone();
    found["result"]["records"] = json!([{
        "status":"found","index_id":"idx_0000000000000000000000000000000a",
        "ref":{"class":"review_note","id":"00000000000000000000000000000014"},
        "owner":"Release owner","saved_at_ms":1_797_325_920_000_u64,
        "record":{"title":"Review note","decision_owner":null,"citations":[],"locator":null,"full_text":null}
    }]);
    let parsed: ProjectWorkListResult = serde_json::from_value(found.clone()).unwrap();
    assert_eq!(serde_json::to_value(parsed).unwrap(), found);
    let row = found["result"]["records"][0].as_object_mut().unwrap();
    row.remove("saved_at_ms");
    assert!(serde_json::from_value::<ProjectWorkListResult>(found).is_err());
}

#[test]
fn workbench_record_list_semantic_vectors() {
    use airk_core::workbench_records::reads::{ReadWorkRequest, ReadWorkResponse};
    let fixture: Value =
        serde_json::from_str(include_str!("fixtures/workbench_reads/list-v1.json")).unwrap();
    let request: ReadWorkRequest = serde_json::from_value(fixture["request"].clone()).unwrap();
    let ReadWorkRequest::List(request) = request else {
        panic!("expected list request")
    };
    assert_eq!(
        request.validate().unwrap(),
        ReadBounds {
            limit: 2,
            max_bytes: 4096
        }
    );
    let page: ReadWorkResponse = serde_json::from_value(fixture["browser_page"].clone()).unwrap();
    assert_eq!(serde_json::to_value(page).unwrap(), fixture["browser_page"]);
    // The one-index list also answers MCP, so its titles-only rows have no save time (decision 156).
    for pointer in ["/result/records/0", "/result/records/0/record"] {
        let mut leak = fixture["browser_page"].clone();
        leak.pointer_mut(pointer).unwrap()["saved_at_ms"] = json!(1);
        assert!(
            serde_json::from_value::<ReadWorkResponse>(leak).is_err(),
            "{pointer}"
        );
    }
    for case in cases(&fixture["invalid"]) {
        if let Ok(ReadWorkRequest::List(parsed)) = serde_json::from_value(case.clone()) {
            assert!(parsed.validate().is_err(), "{case}");
        } else {
            assert!(
                serde_json::from_value::<ReadWorkRequest>(case.clone()).is_err(),
                "{case}"
            );
        }
    }
}

#[test]
fn workbench_read_decision_8_matches_private_and_opt_in_without_conversation() {
    use airk_core::workbench_records::reads::{WorkDisclosureLevel, WorkReadClass, WorkStatus};
    let fixture: Value = serde_json::from_str(REVIEW_FIXTURE).unwrap();
    let records = WORK_ROWS
        .lines()
        .map(|line| WorkRecord::decode(line.as_bytes()).unwrap())
        .collect::<Vec<_>>();
    let evidence = &records[1];
    let RecordBody::SelectedEvidence { ref source, .. } = evidence.body else {
        panic!("retained evidence fixture is missing");
    };
    let case = cases(&fixture["work"])
        .iter()
        .find(|case| case["name"] == "setting_on_evidence")
        .unwrap();
    let reference = case["expected"]["result"]["ref"].clone();
    let request: ReadWork = serde_json::from_value(json!({"ref":reference})).unwrap();
    let now = case["now_ms"].as_u64().unwrap();
    let roots = [source.source_root_id];
    let mut public = WorkDisclosure {
        index: evidence.index_id,
        roots: &roots,
        access: Some(WorkAccess::Loopback {
            full_text: false,
            policy_revision: 1,
        }),
    };
    let (status, titles) = project_saved_work(&request, &public, Some(evidence), now);
    assert_eq!(status, WorkStatus::Found);
    assert!(titles.unwrap().full_text.is_none());
    assert_eq!(
        public.access.unwrap().level(),
        WorkDisclosureLevel::TitlesOnly
    );

    public.access = Some(WorkAccess::Loopback {
        full_text: true,
        policy_revision: 2,
    });
    let enabled = project_saved_work(&request, &public, Some(evidence), now);
    public.access = Some(WorkAccess::OwnerPrivate);
    let private = project_saved_work(&request, &public, Some(evidence), now);
    assert_eq!(private, enabled);
    assert_eq!(
        serde_json::to_value(private.1).unwrap(),
        case["expected"]["result"]["record"]
    );
    assert!(serde_json::from_value::<WorkReadClass>(json!("conversation")).is_err());
}
