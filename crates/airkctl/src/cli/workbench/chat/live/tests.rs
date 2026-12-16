// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::cli::feedback::tests::FakeGh;
use std::{
    cell::RefCell,
    fs,
    io::{Cursor, Read, Write},
    path::Path,
    rc::Rc,
    time::Instant,
};

#[test]
fn queued_empty_f2_after_send_preserves_the_prompt() {
    let root = tempfile::tempdir().unwrap();
    let id = Incarnation::from_bytes([5; 16]);
    let cursor = WorkbenchTurnCursor {
        owner_id: id,
        conversation_id: id,
        click_id: id,
        sequence: 1,
    };
    let mut chat = console_with_active_turn(root.path(), &cursor, id);
    chat.draft.attachment_budget_bytes = None;
    let before = chat.draft.revision;
    let (mut stdin, mut stdout, mut stderr) = (std::io::empty(), Vec::new(), Vec::new());
    let mut io = Io {
        stdin: &mut stdin,
        stdout: &mut stdout,
        stderr: &mut stderr,
        read_attempt: None,
        full_responses: false,
        window: None,
    };
    let mut cx = Context {
        output: Output::Text,
        io: &mut io,
    };
    chat.line(&mut cx, String::new(), |_| unreachable!())
        .unwrap();
    assert_eq!(chat.draft.prompt, "Keep this chat draft");
    assert_eq!(chat.draft.revision, before);
    assert!(stderr.is_empty());
}

#[test]
fn stop_notice_begins_on_its_own_line_after_streamed_output() {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut stdin = std::io::empty();
    let mut io = Io {
        stdin: &mut stdin,
        stdout: &mut stdout,
        stderr: &mut stderr,
        read_attempt: None,
        full_responses: false,
        window: None,
    };
    let mut cx = Context {
        output: Output::Text,
        io: &mut io,
    };
    let mut activity = "The streamed answer ended here.".to_owned();
    let (notice, result) = capture(&mut cx, |cx| write_stop_notice(cx, &activity));
    result.unwrap();
    append_activity(&mut activity, &notice);
    assert!(
        activity.starts_with("The streamed answer ended here.\nStop requested."),
        "{activity}"
    );
}

#[test]
fn draft_evidence_shows_trimmed_source_text_and_its_byte_count() {
    let root = tempfile::tempdir().unwrap();
    let id = Incarnation::from_bytes([5; 16]);
    let cursor = WorkbenchTurnCursor {
        owner_id: id,
        conversation_id: id,
        click_id: id,
        sequence: 1,
    };
    let mut chat = console_with_active_turn(root.path(), &cursor, id);
    let observation = super::search_fixture::published_observation(false, 1);
    let page = search::SearchPage::read("settlement", &observation).unwrap();
    chat.draft
        .evidence
        .push(page.passages[0].evidence(id).unwrap());
    chat.edits
        .change_evidence(&mut chat.draft, id, "trim", "0 6")
        .unwrap();
    let panel = Panels::evidence(&chat);
    let shown = &panel.choices[0].detail;
    assert!(shown.contains("Trimmed to 6 bytes"), "{shown}");
    assert!(shown.ends_with("\nledger"), "{shown}");
    assert!(!shown.contains("lookup"), "{shown}");
}

#[test]
fn outgoing_preview_displays_drive_and_unc_paths_without_windows_io_prefix() {
    let local = r"\\?\C:\fictional\site";
    let unc = r"\\?\UNC\server\share\notes";
    let preview_local = passages::plain_preview_for_working_directory(local);
    let preview_unc = passages::plain_preview_for_working_directory(unc);
    assert!(
        preview_local.contains(r"Working folder: C:\fictional\site"),
        "{preview_local}"
    );
    assert!(
        preview_unc.contains(r"Working folder: \\server\share\notes"),
        "{preview_unc}"
    );
}

#[test]
fn removing_the_thirty_third_item_names_the_evicted_evidence() {
    let root = tempfile::tempdir().unwrap();
    let id = Incarnation::from_bytes([5; 16]);
    let cursor = WorkbenchTurnCursor {
        owner_id: id,
        conversation_id: id,
        click_id: id,
        sequence: 1,
    };
    let mut chat = console_with_active_turn(root.path(), &cursor, id);
    let observation = super::search_fixture::published_observation(false, 1);
    let page = search::SearchPage::read("settlement", &observation).unwrap();
    for n in 1..=32 {
        let mut item = page.passages[0]
            .evidence(Incarnation::from_bytes([n; 16]))
            .unwrap();
        if n == 1
            && let EvidenceOrigin::Source(origin) = &mut item.origin
        {
            origin.source_relative_path = "oldest-fixture-note.md".into();
        }
        chat.edits.keep_removed(item);
    }
    chat.draft.evidence.push(
        page.passages[0]
            .evidence(Incarnation::from_bytes([33; 16]))
            .unwrap(),
    );
    let (mut stdin, mut stdout, mut stderr) = (std::io::empty(), Vec::new(), Vec::new());
    let mut io = Io {
        stdin: &mut stdin,
        stdout: &mut stdout,
        stderr: &mut stderr,
        read_attempt: None,
        full_responses: false,
        window: None,
    };
    let mut cx = Context {
        output: Output::Text,
        io: &mut io,
    };
    chat.line(&mut cx, "/evidence remove 1".into(), |_| unreachable!())
        .unwrap();
    assert_eq!(chat.edits.removed_evidence.len(), 32);
    let display = String::from_utf8(stderr).unwrap();
    assert!(display.contains("oldest-fixture-note.md"), "{display}");
    assert!(display.contains("can no longer be restored"), "{display}");
}

#[test]
fn numbered_reopen_commands_reject_wrong_record_classes_before_contacting_the_service() {
    use airk_core::workbench_records::reads::WorkReadClass;

    let root = tempfile::tempdir().unwrap();
    let cursor = WorkbenchTurnCursor {
        owner_id: Incarnation::from_bytes([1; 16]),
        conversation_id: Incarnation::from_bytes([2; 16]),
        click_id: Incarnation::from_bytes([3; 16]),
        sequence: 1,
    };
    let mut chat = console_with_active_turn(root.path(), &cursor, Incarnation::from_bytes([4; 16]));
    let (index, id, _) = witnessed_run_fixture();
    chat.record_addresses = vec![
        (
            index,
            WorkReadRef {
                class: WorkReadClass::Decision,
                id,
            },
        ),
        (
            index,
            WorkReadRef {
                class: WorkReadClass::ReviewNote,
                id,
            },
        ),
    ];
    let mut stdin = std::io::empty();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut io = Io {
        stdin: &mut stdin,
        stdout: &mut stdout,
        stderr: &mut stderr,
        read_attempt: None,
        full_responses: false,
        window: None,
    };
    let mut cx = Context {
        output: Output::Text,
        io: &mut io,
    };

    // The fixture has no live grant or service. A row-kind error must win
    // before any live scope check or disposition request.
    let review = chat.decision(&mut cx, "reopen 1").unwrap_err();
    assert_eq!(
        review.message,
        "That row is not a review note. Choose a number labeled Review note on the current Records page."
    );
    let case = chat.case_action(&mut cx, "reopen 2").unwrap_err();
    assert_eq!(
        case.message,
        "That row is not a case decision. Choose a number labeled Decision on the current Records page."
    );
}

#[test]
fn a_closed_owner_before_hello_does_not_start_the_reconnect_loop() {
    let failure = link::greeting_error(channel_lost());
    assert_eq!(failure.code, "workbench_owner_closed");
    assert!(failure.message.contains("local Workbench process"));
    assert!(failure.message.contains("airk workbench"));
    assert!(!reconnect::interrupted(&failure));
    assert!(reconnect::interrupted(&channel_lost()));
    assert_eq!(
        link::greeting_error(invalid_owner_reply()),
        invalid_owner_reply()
    );
}

#[test]
fn witnessed_run_picker_lists_named_runs_once_and_guides_an_empty_session() {
    let mut review = cases::CaseReview::default();
    let empty = review.run_choices();
    assert!(empty.contains("No witnessed runs are available in this session."));
    assert!(empty.contains("open a saved case decision from Records"));
    let (index, run, witness) = witnessed_run_fixture();
    review.remember_run(index, run, &witness);
    review.remember_run(index, run, &witness);
    let choices = review.run_choices();
    assert_eq!(choices.matches("bin/exporter.exe").count(), 1);
    assert!(choices.contains("1. Build: bin/exporter.exe · Fixture: cases/settlements.xlsx"));
    assert!(!choices.contains(&index.to_string()) && !choices.contains(&"ab".repeat(32)));
}

fn witnessed_run_fixture() -> (
    airk_core::index_catalog::IndexId,
    airk_core::workbench_records::WorkbenchId,
    airk_core::workbench_records::CaseWitness,
) {
    use airk_core::workbench_records::{AssertionOutcome, CaseSelection, CaseWitness};
    let hash = "ab".repeat(32);
    let index = "idx_22222222222222222222222222222222";
    let root = "src_33333333333333333333333333333333";
    let run = "44".repeat(16).parse().unwrap();
    let selection: CaseSelection = serde_json::from_value(serde_json::json!({
        "project_id":"prj_11111111111111111111111111111111",
        "build":{"source_root_id":root,"relative_path":"bin/exporter.exe","artifact_sha256":hash,"declared_revision":null},
        "fixture":{"index_id":index,"source_root_id":root,"source_relative_path":"cases/settlements.xlsx",
            "publication":airk_core::identity::RevisionToken{incarnation:Incarnation::from_bytes([5; 16]),generation:1,revision:hash.parse().unwrap()},
            "content_sha256":hash,"lines":null},
        "format":"manuscript_docx",
        "assertions":[{"expect":"present","literal_sha256":hash},{"expect":"absent","literal_sha256":"bc".repeat(32)}]
    })).unwrap();
    let witness = CaseWitness::new(
        run,
        selection,
        hash.parse().unwrap(),
        [AssertionOutcome::Passed; 2],
    )
    .unwrap();
    (index.parse().unwrap(), run, witness)
}

#[test]
fn ordinary_command_palette_shows_named_tasks_without_shell_syntax() {
    let picker = Panels::actions("related code", false, false, false);
    assert_eq!(picker.label, "Workbench tasks");
    assert_eq!(picker.choices.len(), 1);
    assert_eq!(picker.choices[0].command, "/related");
    assert!(picker.list(0).contains("Read related code"));
    assert!(!picker.list(0).contains("/related"));
}

#[test]
fn console_session_map_accepts_native_read_metadata() {
    let body = serde_json::json!({
        "schema": "airk.agent.map/1", "publication": "fictional publication", "focus": "components",
        "files": 8, "budget_tokens": 1000, "approximate_tokens": 11, "cuts": [],
        "text": "The probe belongs to the fictional API.", "request_id": "fictional-request",
        "scope_observation": { "qualifier": "selected_subset" }
    });
    let rendered =
        views::read_summary("session_map", &body).expect("the native body should render");
    assert_eq!(
        rendered,
        "Session map · 8 indexed files\nThe probe belongs to the fictional API."
    );
    assert_eq!(
        body["request_id"], "fictional-request",
        "the exact retained response stays available for export"
    );
}

#[test]
fn console_search_keeps_paging_distinct_from_partial_folder_coverage() {
    let root = tempfile::tempdir().unwrap();
    let cursor = WorkbenchTurnCursor {
        owner_id: Incarnation::from_bytes([1; 16]),
        conversation_id: Incarnation::from_bytes([2; 16]),
        click_id: Incarnation::from_bytes([3; 16]),
        sequence: 1,
    };
    let mut chat = console_with_active_turn(root.path(), &cursor, Incarnation::from_bytes([4; 16]));
    chat.search = search_fixture::page();
    assert!(chat.search.cursor.is_some());
    for (partial, name) in [(false, "complete"), (true, "partial")] {
        chat.search.partial = partial;
        let notices = chat.disclosures("Search", 0, None);
        assert!(notices.contains(&format!("Coverage: {name} · 1 loaded · More available")));
        assert!(!notices.contains("of 1"));
        assert!(
            Panels::search(&chat.search, &Default::default())
                .body
                .contains("1 loaded · More available (/more)")
        );
    }
    chat.search.cursor = None;
    assert!(
        !chat
            .disclosures("Search", 0, None)
            .contains("More available")
    );
}

#[test]
fn console_search_header_explains_readiness_independently_of_excerpt_limits() {
    use serde_json::json;

    let root = tempfile::tempdir().unwrap();
    let cursor = WorkbenchTurnCursor {
        owner_id: Incarnation::from_bytes([1; 16]),
        conversation_id: Incarnation::from_bytes([2; 16]),
        click_id: Incarnation::from_bytes([3; 16]),
        sequence: 1,
    };
    let mut chat = console_with_active_turn(root.path(), &cursor, Incarnation::from_bytes([4; 16]));
    for (semantic, reason, discovery, expected) in [
        (
            "partial",
            Some("semantic_coverage_incomplete"),
            "ready",
            Some("its meaning-based search is not finished yet"),
        ),
        (
            "pending",
            None,
            "ready",
            Some("its meaning-based search is not finished yet"),
        ),
        (
            "failed",
            Some("semantic_coverage_incomplete"),
            "ready",
            Some("its meaning-based search could not be built"),
        ),
        (
            "pending",
            Some("semantic_upgrade_pending"),
            "ready",
            Some("its meaning-based search needs an update"),
        ),
        (
            "ready",
            None,
            "partial",
            Some("some of its files are not indexed yet"),
        ),
        ("ready", None, "ready", None),
        ("disabled", None, "ready", None),
    ] {
        let mut response = search_fixture::published_observation(false, 1);
        response["partial"] = json!(false);
        response["truncated"] = json!(expected.is_none());
        response["cursor"] = Value::Null;
        let member = &mut response["members"][0]["result"];
        let lexical = semantic == "disabled";
        member["execution"] = json!({
            "version": 1,
            "requested_mode": "default",
            "served_mode": if lexical { "lexical" } else { "hybrid" },
            "incomplete": reason.is_some(), "incomplete_reason": reason,
        });
        member["semantic_readiness"] = json!({
            "state": semantic,
            "completed_artifacts": match semantic {
                "ready" => 1436,
                "partial" | "failed" => 128,
                _ => 0,
            },
            "selected_artifacts": if lexical { 0 } else { 1436 },
        });
        member["discovery_readiness"] = json!({"state": discovery});
        member["hits"][0]["truncated"] = json!(expected.is_none());

        chat.search = search::SearchPage::read("settlement", &response).unwrap();
        let shown = chat.disclosures("Search", 0, None);
        if let Some(reason) = expected {
            assert!(shown.starts_with("Coverage: partial"), "{shown}");
            assert_eq!(
                shown.lines().nth(1),
                Some(format!("Contracts: {reason}.").as_str())
            );
        } else {
            assert!(shown.starts_with("Coverage: complete"), "{shown}");
            assert!(shown.contains("Excerpt truncated"), "{shown}");
            assert_eq!(shown.lines().count(), 1);
        }
    }
}

#[test]
fn console_records_disclose_continuations_without_printing_cursors() {
    let index = "idx_22222222222222222222222222222222";
    let project = "prj_11111111111111111111111111111111";
    let reference = serde_json::json!({"class":"saved_query","id":"ab".repeat(16)});
    let record = serde_json::json!({"title":"Settlement exceptions","decision_owner":null,"citations":[],"locator":null,"full_text":null});
    let cursor = "fixture-private-cursor";
    let legacy = serde_json::json!({"schema":"airk.workbench.read-work-list/1","result":{
        "project_id":project,"index_id":index,"disclosure":"titles_only",
        "records":[{"status":"found","ref":reference,"owner":null,"record":record}],
        "next_cursor":cursor
    }});
    let projects = serde_json::json!({"schema":"airk.workbench.read-work-list/2","result":{
        "project_id":project,"disclosure":"titles_only",
        "records":[{"status":"found","index_id":index,"ref":reference,"owner":null,"saved_at_ms":1_797_325_920_000_u64,"record":record},
            {"status":"omitted","reason":"scope_unverifiable"}],
        "next_cursor":cursor
    }});
    assert!(
        views::read_summary("read_work", &projects)
            .unwrap()
            .contains("Record 2 · The service could not verify folder scope")
    );
    for result in [legacy, projects] {
        let shown = views::read_summary("read_work", &result).unwrap();
        assert!(shown.contains("1 loaded. More records available."));
        assert!(shown.contains("Settlement exceptions"));
        assert!(!shown.contains(cursor));
    }
    let mut record = record;
    let location = serde_json::json!({"index_id":index,"source_root_id":"src_33333333333333333333333333333333",
        "publication":format!("airk-r1:{}:1:{}", "aa".repeat(16), "bb".repeat(32)),"source_relative_path":"src/transactions.rs",
        "content_sha256":null,"lines":{"first":12,"last":13}});
    let selected =
        serde_json::json!({"class":"selected_evidence","id":"cd".repeat(16),"locator":location});
    record["citations"] = serde_json::json!([{"relation":"correction","reference":selected}]);
    let detail = serde_json::json!({"schema":"airk.workbench.read-work/1","result":{
        "status":"found","view":"trace","ref":reference,"disclosure":"titles_only","record":record,
        "references":[{"reference":selected,"retained_locator":location,"status":"resolved"}],
        "next_cursor":cursor
    }});
    let shown = views::read_summary("read_work", &detail).unwrap();
    assert!(shown.contains("1 linked records loaded. More records available."));
    assert!(
        shown.contains("Citation 1 · Correction · Selected evidence · src/transactions.rs:12–13")
    );
    assert!(
        shown
            .contains("Linked record 1 · Selected evidence · Verified · src/transactions.rs:12–13")
    );
    assert!(!shown.contains(cursor) && !shown.contains(&"cd".repeat(16)));
}

#[test]
fn case_retention_shows_the_date_and_named_policies() {
    use airk_core::workbench_records::{Retention, RetentionMode};
    assert_eq!(
        cases::retention_summary(RetentionMode::UntilRemoved.stamp(1).unwrap()),
        "Retention: Until removed"
    );
    assert_eq!(
        cases::retention_summary(Retention {
            mode: RetentionMode::Days90,
            expires_at_ms: Some(1_800_000_000_000),
        }),
        "Retention: 90 days\nExpires: 2027-01-15 (UTC)"
    );
}

#[test]
fn reopened_case_names_the_recorder_and_the_recorded_run_action() {
    use airk_core::workbench_records::{
        CaseAvailability, ProjectDispositionOutcome, RetentionMode,
    };
    let id = witnessed_run_fixture().1;
    let saved = ProjectDispositionOutcome::CaseFound {
        id,
        recorded_by: "Morgan Lee".into(),
        saved_at_ms: 1,
        retention: RetentionMode::UntilRemoved.stamp(1).unwrap(),
        evidence_id: id,
        availability: CaseAvailability::Qualified,
        fixture_status: None,
    };
    assert_eq!(
        cases::decision_summary(&saved),
        "Saved case decision\nRecorded by Morgan Lee\nRetention: Until removed\nRecorded run evidence is available. Use /case receipt to read it."
    );
}

#[cfg(windows)]
#[test]
#[ignore = "Requires a dedicated visible console for the approved UI capture"]
fn capture_windowed_console_results() {
    let title: Vec<_> = "AIRK Host Review Private"
        .encode_utf16()
        .chain([0])
        .collect();
    // SAFETY: The inspector names only the inherited console of this isolated fixture process.
    assert_ne!(
        unsafe { windows_sys::Win32::System::Console::SetConsoleTitleW(title.as_ptr()) },
        0
    );
    let mut terminal = Terminal::open().unwrap();
    if std::env::var_os("AIRK_HOST_REVIEW_SCREEN_EVIDENCE").is_some() {
        capture_console_screen_evidence(&mut terminal);
        return;
    }
    if std::env::var_os("AIRK_HOST_REVIEW_AUDIT").is_some() {
        capture_console_audit(&mut terminal);
        return;
    }
    if std::env::var_os("AIRK_WORKBENCH_PLAIN").is_some() {
        let preview = passages::preview_fixture();
        let screen = Screen::new(
            "Outgoing draft",
            "Coastal Atlas · Codex",
            "Preview",
            preview.trim_start(),
        );
        terminal.paint(&screen, "/send", 0).unwrap();
        while !matches!(terminal.read().unwrap(), Some(Input::Quit)) {}
        return;
    }
    if std::env::var_os("AIRK_HOST_REVIEW_MORE_STATES").is_some() {
        capture_console_read_and_review(&mut terminal);
        return;
    }
    let summary = super::views::read_summary(
        "session_map",
        &serde_json::json!({
            "schema":"airk.agent.map/1", "publication":"fixture-publication", "focus":"components",
            "files":3,"budget_tokens":1000,"approximate_tokens":80,"cuts":[],
            "text":"Service owns the payout queue.\nThe exporter reads the settlement date."
        }),
    )
    .unwrap();
    let mut cases = cases::CaseReview::default();
    let empty = cases.run_choices();
    let (index, run, receipt) = witnessed_run_fixture();
    cases.remember_run(index, run, &receipt);
    let available = cases.run_choices();
    let deadline = Instant::now() + Duration::from_secs(150);
    let command_lines = console_commands().collect::<Vec<_>>().join("\n");
    let palette = Panels::actions("", false, false, false);
    let tasks = palette.list(0);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let help = runtime.block_on(passages::release_help_fixture()).unwrap();
    let screens = [
        ("Session map", summary.as_str(), "/map components"),
        (
            "Open a witnessed QA run",
            available.as_str(),
            "/case open 1",
        ),
        ("Open a witnessed QA run", empty.as_str(), "/case open"),
        (
            "Command reference",
            command_lines.as_str(),
            "/help commands",
        ),
        ("Commands", tasks.as_str(), ""),
        ("Help", help.as_str(), "/help How do I create an index?"),
    ];
    let mut page = 0;
    while Instant::now() < deadline {
        let (title, body, command) = screens[page];
        let scope = "Coastal Atlas · Codex";
        let screen = if title == "Workbench tasks" {
            palette.screen(title, scope, body, 0)
        } else {
            Screen::new(title, scope, title, body)
        };
        terminal.paint(&screen, command, 0).unwrap();
        match terminal.read().unwrap() {
            Some(Input::Command) => page = (page + 1) % screens.len(),
            Some(Input::Quit) => return,
            _ => {}
        }
    }
}

#[cfg(windows)]
fn capture_console_screen_evidence(terminal: &mut Terminal) {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let (evidence, activity) = runtime
        .block_on(passages::screen_evidence_fixture())
        .unwrap();
    let scenes = [("Draft evidence", evidence), ("Turn activity", activity)];
    let mut index = 0;
    loop {
        let (view, panels) = &scenes[index];
        let body = panels.list(0);
        terminal
            .paint(
                &panels.screen(view, "Coastal Atlas · Codex", &body, 0),
                "",
                0,
            )
            .unwrap();
        match terminal.read().unwrap() {
            Some(Input::Command) => index = (index + 1) % scenes.len(),
            Some(Input::Quit) => return,
            _ => {}
        }
    }
}

#[cfg(windows)]
fn capture_console_audit(terminal: &mut Terminal) {
    use airk_core::workbench_records::{
        CaseAvailability, ProjectDispositionOutcome, RetentionMode, transfer::owner::Request,
    };
    use serde_json::json;
    let address = witnessed_run_fixture().1;
    let accepted: ProjectDispositionOutcome = serde_json::from_value(json!({
        "status":"case_accepted","id":address,"run_id":address,"case_id":"ab".repeat(32),"saved_at_ms":1792224000000u64,
        "retention":{"mode":"days_90","expires_at_ms":1800000000000u64},
        "evidence":{"class":"selected_evidence","id":address,"locator":null}
    })).unwrap();
    let reopened = ProjectDispositionOutcome::CaseFound {
        id: address,
        recorded_by: "Morgan Lee".into(),
        saved_at_ms: 1,
        retention: RetentionMode::UntilRemoved.stamp(1).unwrap(),
        evidence_id: address,
        availability: CaseAvailability::Qualified,
        fixture_status: None,
    };
    let trail = passages::audit_trail_fixture();
    let trail = Panels::trail(views::read_summary("trail_query", &trail).unwrap(), true);
    let request: Request = serde_json::from_value(json!({
        "action": "recipe", "scope": { "index_id": "idx_22222222222222222222222222222222", "roots": ["src_33333333333333333333333333333333"] },
        "request": {"operation":"save_query","id":address,"recipe":{
            "title":"Settlement exceptions","capture":"full_text","inputs":{"query":"settlement","mode":"lexical"}
        }}
    })).unwrap();
    let saved = views::record_operation(
        &request,
        &json!({
            "status":"saved","id":address,"saved_at_ms":1792224000000u64,
            "retention":{"mode":"days_90","expires_at_ms":1800000000000u64},"capture":"full_text"
        }),
    );
    let normal = |title, body| Panels {
        label: title,
        body,
        ..Default::default()
    };
    let screens = [
        (
            "Case decision",
            normal("Case decision", cases::decision_summary(&accepted)),
        ),
        (
            "Case decision",
            normal("Case decision", cases::decision_summary(&reopened)),
        ),
        ("Run activity", trail),
        (
            "Records",
            normal("Choose a record task", RECORD_OWNER_GUIDANCE.into()),
        ),
        ("Records", normal("Saved records", saved)),
    ];
    let mut page = 0;
    loop {
        let (view, panel) = &screens[page];
        let body = panel.list(0);
        terminal
            .paint(
                &panel.screen(view, "Coastal Atlas · Codex", &body, 0),
                "",
                0,
            )
            .unwrap();
        match terminal.read().unwrap() {
            Some(Input::Command) => page = (page + 1) % screens.len(),
            Some(Input::Quit) => return,
            _ => {}
        }
    }
}

#[cfg(windows)]
fn capture_console_read_and_review(terminal: &mut Terminal) {
    use airk_core::workbench_records::reads::{
        ProjectWorkListItem, ProjectWorkListPage, ProjectWorkListResult, SavedWorkRecord,
        WorkDisclosureLevel, WorkReadClass, WorkReadRef,
    };

    let cursor = WorkbenchTurnCursor {
        owner_id: Incarnation::from_bytes([1; 16]),
        conversation_id: Incarnation::from_bytes([2; 16]),
        click_id: Incarnation::from_bytes([3; 16]),
        sequence: 1,
    };
    let sandbox = tempfile::tempdir().unwrap();
    let mut chat =
        console_with_active_turn(sandbox.path(), &cursor, Incarnation::from_bytes([4; 16]));
    chat.active = None;
    let (index, record, _) = witnessed_run_fixture();
    let list = ProjectWorkListResult::page(ProjectWorkListPage {
        project_id: chat.project.id,
        disclosure: WorkDisclosureLevel::TitlesOnly,
        records: vec![ProjectWorkListItem::Found {
            index_id: index,
            owner: None,
            saved_at_ms: 1_797_325_920_000,
            reference: WorkReadRef {
                class: WorkReadClass::SavedQuery,
                id: record,
            },
            record: Box::new(SavedWorkRecord {
                title: "Settlement exceptions".into(),
                decision_owner: None,
                citations: Vec::new(),
                locator: None,
                full_text: None,
            }),
        }],
        next_cursor: None,
    });
    let records = views::read_summary("read_work", &serde_json::to_value(list).unwrap()).unwrap();
    let mut stdin = std::io::empty();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut io = Io {
        stdin: &mut stdin,
        stdout: &mut stdout,
        stderr: &mut stderr,
        read_attempt: None,
        full_responses: false,
        window: None,
    };
    let mut cx = Context {
        output: Output::Text,
        io: &mut io,
    };
    chat.transfer(&mut cx, "").unwrap();
    let error = chat.trail(&mut cx, "").unwrap_err();
    let transfer = String::from_utf8(stderr).unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let decisions = runtime.block_on(passages::decision_capture());
    assert_eq!(decisions.len(), 2);

    let search = search_fixture::page();
    let passages = Panels::search(&search, &Default::default());
    let search_body = passages.list(0);
    let header = "Coastal Atlas · Codex";
    let mut search_screen = passages.screen("Search", header, &search_body, 0);
    search_screen.results = Some((&search, 0));

    let decision_bodies: Vec<_> = decisions.iter().map(|(panel, _)| panel.list(0)).collect();
    let activity = views::read_summary("trail_query", &passages::trail_fixture()).unwrap();
    let mut alert = Screen::new("Trail", header, "Recording unavailable", &error.message);
    alert.footer = "F1 Actions  Esc Back";
    let mut confirm = decisions[0]
        .0
        .screen("Review decision", header, &decision_bodies[0], 0);
    confirm.disclosures = decisions[0].1.clone();
    let mut saved = decisions[1]
        .0
        .screen("Review decision", header, &decision_bodies[1], 0);
    saved.disclosures = decisions[1].1.clone();
    let screens = [
        (search_screen, "/search settlement date"),
        (
            Screen::new("Records", header, "Saved records", &records),
            "/records",
        ),
        (
            Screen::new("Record transfer", header, "Transfer records", &transfer),
            "/transfer",
        ),
        (
            Screen::new("Turn activity", header, "Recorded activity", &activity),
            "/trail",
        ),
        (confirm, "/review save"),
        (saved, ""),
        (alert, "/trail"),
    ];
    let mut page = 0;
    let deadline = Instant::now() + Duration::from_secs(150);
    while Instant::now() < deadline {
        let (screen, command) = &screens[page];
        terminal.paint(screen, command, 0).unwrap();
        match terminal.read().unwrap() {
            Some(Input::Command) => page = (page + 1) % screens.len(),
            Some(Input::Quit) => return,
            _ => {}
        }
    }
}

#[cfg(windows)]
const TITLE: &str = "A fictional terminal suggestion";
#[cfg(windows)]
const SECRET: &str = "password: feedback-fixture-only";
#[cfg(windows)]
const BODY: &str = concat!(
    "Report type: Feedback\n",
    "\n## AIRK area\n\nTerminal\n",
    "\n## What worked or caused friction\n\nThe preview is clear.\n",
    "\n## Why\n\nI could review it.\n",
);

#[cfg(windows)]
#[test]
fn feedback_console_posts_reviewed_bytes_and_preserves_the_active_turn() {
    let gh = FakeGh::new();
    fs::write(gh.path().join("behavior"), "posted").unwrap();
    let cursor = WorkbenchTurnCursor {
        owner_id: Incarnation::from_bytes([1; 16]),
        conversation_id: Incarnation::from_bytes([2; 16]),
        click_id: Incarnation::from_bytes([3; 16]),
        sequence: 17,
    };
    let packet = Incarnation::from_bytes([4; 16]);
    let mut chat = console_with_active_turn(gh.path(), &cursor, packet);
    let draft = serde_json::to_value(&chat.draft).unwrap();

    for suggestion in [SECRET, ""] {
        let diagnostics = Rc::new(RefCell::new(Vec::new()));
        let expected_body = if suggestion.is_empty() {
            BODY.to_owned()
        } else {
            format!("{BODY}\n## Suggested improvement\n\n[Redacted]\n")
        };
        let mut input = AnswerAfterReview {
            lines: Cursor::new(
                format!("feedback\n{TITLE}\nTerminal\nThe preview is clear.\nI could review it.\n{suggestion}\nn\n")
                    .into_bytes(),
            ),
            answer: Some(|| {
                let diagnostics = diagnostics.borrow();
                let transcript = std::str::from_utf8(&diagnostics).unwrap();
                assert!(transcript.contains(&format!(
                    "Everything you send will be publicly visible on GitHub, including any diagnostic details you include. The issue will be posted under your GitHub account. Review the full title and issue text before submitting.\nDestination: https://github.com/iokaio/airk-feedback\nExact title ({} bytes):\n{TITLE}\nExact issue body ({} bytes):\n{expected_body}\n",
                    TITLE.len(),
                    expected_body.len()
                )));
                assert!(!gh.path().join("events").exists());
                assert!(!transcript.contains(SECRET));
                if suggestion == SECRET {
                    assert!(transcript.contains("Redacted Suggested improvement (CredentialKey)"));
                    assert!(transcript.ends_with("Type redact to approve the shown removal, edit to revise, or Enter to cancel: "));
                    assert!(!transcript.contains("Type submit "));
                    return "submit unapproved\n".to_owned();
                }
                let (_, prompt) = transcript.rsplit_once("Type submit ").unwrap();
                let (code, _) = prompt.split_once(" to post this public issue").unwrap();
                assert_eq!(code.len(), 8);
                format!("submit {code}\n")
            }),
        };
        let mut stdout = Vec::new();
        let mut stderr = SharedOutput(Rc::clone(&diagnostics));
        let mut streams = Io {
            read_attempt: None,
            stdin: &mut input,
            stdout: &mut stdout,
            stderr: &mut stderr,
            full_responses: false,
            window: None,
        };
        let mut cx = Context {
            output: Output::Text,
            io: &mut streams,
        };
        chat.line(&mut cx, "/feedback".to_owned(), |cx| gh.run_form(cx))
            .unwrap();
        assert!(
            input.answer.is_none(),
            "the form never requested confirmation"
        );
        let active = chat
            .active
            .as_ref()
            .expect("feedback cleared the active turn");
        assert_eq!(active.click, cursor.click_id);
        assert_eq!(active.packet, packet);
        assert!(active.cursor.as_ref() == Some(&cursor));
        assert_eq!(serde_json::to_value(&chat.draft).unwrap(), draft);

        if suggestion == SECRET {
            assert!(stdout.is_empty());
            assert!(!gh.path().join("events").exists());
        } else {
            let stdout = String::from_utf8(stdout).unwrap();
            assert!(stdout.contains("https://github.com/iokaio/airk-feedback/issues/17"));
        }
    }

    assert_eq!(
        fs::read_to_string(gh.path().join("events")).unwrap(),
        "auth\nissue\n"
    );
    assert_eq!(
        fs::read_to_string(gh.path().join("issue.argv"))
            .unwrap()
            .split('\0')
            .collect::<Vec<_>>(),
        [
            "issue",
            "create",
            "--repo",
            "github.com/iokaio/airk-feedback",
            "--title=A fictional terminal suggestion",
            "--body-file",
            "-",
        ]
    );
    assert_eq!(
        fs::read(gh.path().join("issue.stdin")).unwrap(),
        BODY.as_bytes()
    );
}

pub(super) fn console_with_active_turn(
    root: &Path,
    cursor: &WorkbenchTurnCursor,
    packet: Incarnation,
) -> Chat {
    let renew_at = Instant::now() + Duration::from_secs(3600);
    Chat {
        owner: Owner::fixture(cursor.owner_id),
        scope: Scope::fixture(root.join("no-service"), renew_at),
        conversation: cursor.conversation_id,
        draft: TurnDraft {
            revision: Incarnation::from_bytes([5; 16]),
            read_scope_id: "ab".repeat(32).parse().unwrap(),
            destination: "Fictional chat route".into(),
            prompt: "Keep this chat draft".into(),
            context_enabled: false,
            attachment_budget_bytes: Some(512),
            history: Vec::new(),
            skill: None,
            evidence: Vec::new(),
        },
        edits: DraftEdits::default(),
        project: QueryProject {
            id: "prj_11111111111111111111111111111111".parse().unwrap(),
            name: "Fixture project".into(),
            definition_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
            scope_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
            defaults_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
            default_indexes: Vec::new(),
            description: None,
        },
        indexes: Vec::new(),
        adapter: "fixture".into(),
        permission: None,
        startup_notice: None,
        scope_notice: None,
        mode: Some(ConsoleEditMode::ReadOnly),
        allow_subagents: false,
        pending: BTreeMap::new(),
        permission_menu: Vec::new(),
        record_query: None,
        trail_query: None,
        record_addresses: Vec::new(),
        transfer_pending: None,
        children: BTreeMap::new(),
        clients: Vec::new(),
        retained_result: None,
        cases: cases::CaseReview::default(),
        turn_activity: None,
        decision: Default::default(),
        search: search::SearchPage::default(),
        search_scoring_disabled: false,
        help: help::Help::default(),
        unverified: Default::default(),
        screen: None,
        working_directory: root.display().to_string(),
        folder_name: None,
        write_root_enforced: false,
        review: None,
        confirmation: None,
        active: Some(Active {
            click: cursor.click_id,
            packet,
            cursor: Some(cursor.clone()),
            recorded: false,
        }),
    }
}

#[cfg(windows)]
#[test]
fn both_opening_screens_name_the_indexes_that_were_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let seed = Incarnation::from_bytes([15; 16]);
    let cursor = WorkbenchTurnCursor {
        owner_id: seed,
        conversation_id: seed,
        click_id: seed,
        sequence: 0,
    };
    let mut chat = console_with_active_turn(dir.path(), &cursor, seed);
    let notice = "Not searched: Press (folder setup is not finished).";
    chat.scope_notice = Some(notice.into());
    for compact in [false, true] {
        let introduction = chat.introduction(compact);
        assert!(
            introduction.lines().any(|line| line == notice),
            "{introduction}"
        );
    }
}

#[test]
fn search_only_reports_the_available_agent_state_in_startup_mode_and_preview() {
    use airk_core::workbench_owner::WorkbenchClientCapability;
    let root = tempfile::tempdir().unwrap();
    let cursor = WorkbenchTurnCursor {
        owner_id: Incarnation::from_bytes([1; 16]),
        conversation_id: Incarnation::from_bytes([2; 16]),
        click_id: Incarnation::from_bytes([3; 16]),
        sequence: 1,
    };
    let mut chat = console_with_active_turn(root.path(), &cursor, Incarnation::from_bytes([4; 16]));
    chat.active = None;
    chat.adapter.clear();
    for (available, message) in [
        (
            false,
            "No agent is installed or signed in. Search works now; run /clients to see why.",
        ),
        (
            true,
            "No installed agent is ready to use. Search works now; run /clients to see why.",
        ),
    ] {
        chat.clients = vec![WorkbenchClientCapability {
            permission: None,
            vendor_version: None,
            adapter_id: "codex".into(),
            adapter_version: "fixture".into(),
            destination: "fixture agent".into(),
            executable: available.then(|| "fixture.exe".to_owned()),
            available,
            edit_modes: Vec::new(),
            status_label: None,
            write_root_enforced: false,
            children_available: false,
            billing: WorkbenchBilling::Unknown,
        }];
        chat.startup_notice = available.then(|| "Codex: permission check refused".into());
        let introduction = chat.introduction(false);
        assert!(introduction.contains(message));
        assert_eq!(
            introduction.contains("Codex: permission check refused"),
            available,
        );

        let mut stdin = Cursor::new([]);
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let mut io = Io {
            read_attempt: None,
            stdin: &mut stdin,
            stdout: &mut stdout,
            stderr: &mut stderr,
            full_responses: false,
            window: None,
        };
        let mut cx = Context {
            output: Output::Text,
            io: &mut io,
        };
        assert_eq!(chat.prepare(&mut cx).unwrap_err().message, message);
        assert_eq!(
            chat.permission_mode(&mut cx, "").unwrap_err().message,
            message
        );
    }
}

#[cfg(windows)]
struct SharedOutput(Rc<RefCell<Vec<u8>>>);

#[cfg(windows)]
impl Write for SharedOutput {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(windows)]
struct AnswerAfterReview<F> {
    lines: Cursor<Vec<u8>>,
    answer: Option<F>,
}

#[cfg(windows)]
impl<F: FnOnce() -> String> Read for AnswerAfterReview<F> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let count = self.lines.read(bytes)?;
        if count == 0
            && let Some(answer) = self.answer.take()
        {
            self.lines = Cursor::new(answer().into_bytes());
            return self.lines.read(bytes);
        }
        Ok(count)
    }
}

#[test]
fn feedback_console_renews_leases_while_the_form_has_the_console() {
    let (renewed, observed) = sync_channel(1);
    with_feedback_renewal(
        || {
            let _ = renewed.try_send(());
            Ok(())
        },
        || observed.recv_timeout(Duration::from_secs(5)).unwrap(),
    )
    .unwrap();
}

#[test]
fn console_excerpt_selection_uses_original_utf8_boundaries() {
    let original = "Alpha 🦀 café.\nSecond line.";
    assert_eq!(
        super::excerpt_selection(original, "🦀 café").unwrap(),
        (6, 16)
    );
    assert!(super::excerpt_selection("one one", "one").is_err());
    assert!(super::excerpt_selection(original, "").is_err());
    assert!(super::excerpt_selection(original, "missing").is_err());
}

#[test]
fn console_named_screen_reads_keep_the_native_request() {
    use airk_core::workbench_packet::ScreenOperation::*;
    assert_eq!(
        super::screen_arguments(RelatedCode, "change drop the old export").unwrap(),
        serde_json::from_str::<serde_json::Map<String, Value>>(
            r#"{"change":"drop the old export"}"#
        )
        .unwrap()
    );
    assert_eq!(
        super::screen_arguments(SessionMap, "components").unwrap(),
        serde_json::from_str::<serde_json::Map<String, Value>>(r#"{"focus":"components"}"#)
            .unwrap()
    );
    assert_eq!(
        super::screen_arguments(CoveringTests, "src/service.rs").unwrap(),
        serde_json::from_str::<serde_json::Map<String, Value>>(r#"{"path":"src/service.rs"}"#)
            .unwrap()
    );
    assert!(super::screen_arguments(CoveringTests, "").is_err());
    assert_eq!(
        super::screen_arguments(ReviewChanges, "src/service.rs").unwrap(),
        serde_json::from_str::<serde_json::Map<String, Value>>(
            r#"{"input":{"format":"paths","text":"src/service.rs"},"view":"impact"}"#
        )
        .unwrap()
    );
}

#[test]
fn terminal_send_requires_a_fresh_confirmation_on_its_own_line() {
    let issued = Incarnation::from_bytes([7; 16]);
    let mut pending = Some(issued);
    assert_eq!(consume_confirmation(&mut pending, "/send"), Some(false));
    assert_eq!(consume_confirmation(&mut pending, "SEND 07070707"), None);

    let mut pending = Some(issued);
    assert_eq!(
        consume_confirmation(&mut pending, "SEND 07070707"),
        Some(true)
    );
    assert_eq!(consume_confirmation(&mut pending, "SEND 07070707"), None);

    let mut changed = Some(Incarnation::from_bytes([8; 16]));
    assert_eq!(
        consume_confirmation(&mut changed, "SEND 07070707"),
        Some(false)
    );
}

#[test]
fn terminal_removed_evidence_does_not_consume_core_draft_capacity() -> anyhow::Result<()> {
    let ident = |number| Incarnation::from_bytes([number; 16]);
    let fixture: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../airk-core/tests/fixtures/workbench_packet/cases-v1.json"
    )))?;
    let mut draft = TurnDraft {
        revision: ident(250),
        read_scope_id: "ab".repeat(32).parse()?,
        destination: "Fixture review".into(),
        prompt: "Check the active evidence.".into(),
        context_enabled: true,
        attachment_budget_bytes: None,
        history: Vec::new(),
        skill: None,
        evidence: Vec::new(),
    };
    let mut edits = DraftEdits::default();
    for number in 1..=33 {
        let key = ident(number);
        let item = serde_json::from_value(serde_json::json!({
            "id": key,
            "origin": fixture["origin"],
            "lines": {"first": 1, "last": 2},
            "original_text": "discarded fixture note",
            "edit": "original",
            "removed": false,
            "pinned": false
        }))?;
        draft.evidence.push(item);
        edits
            .screen_summaries
            .insert(key, format!("Retained item {number}"));
        edits
            .change_evidence(&mut draft, key, "remove", "")
            .expect("an active item can be removed");
    }
    assert_eq!(edits.removed_evidence.len(), 32);
    assert_eq!(edits.removed_evidence.front().unwrap().id, ident(2));
    assert!(!edits.screen_summaries.contains_key(&ident(1)));

    for number in 34..=161 {
        draft
            .evidence
            .push(serde_json::from_value(serde_json::json!({
                "id": ident(number),
                "origin": fixture["origin"],
                "lines": {"first": 1, "last": 2},
                "original_text": "active fixture note",
                "edit": "original",
                "removed": false,
                "pinned": false
            }))?);
    }
    assert_eq!(draft.evidence.len(), 128);
    let refused = edits
        .change_evidence(&mut draft, ident(2), "restore", "")
        .unwrap_err();
    assert_eq!(refused.code, "workbench_draft_full");
    assert_eq!(edits.removed_evidence.len(), 32);
    assert_eq!(edits.removed_evidence.front().unwrap().id, ident(2));

    let frozen = airk_core::workbench_packet::freeze_turn(&draft, draft.revision, ident(251));
    let TurnOutcome::Ready { request, .. } = frozen.outcome else {
        panic!("128 active items must prepare with 32 local removals");
    };
    let attachment = std::str::from_utf8(request.attachment_bytes())?;
    assert!(attachment.contains("active fixture note"));
    assert!(!attachment.contains("discarded fixture note"));

    edits
        .change_evidence(&mut draft, ident(34), "forget", "")
        .unwrap();
    edits
        .change_evidence(&mut draft, ident(2), "restore", "")
        .unwrap();
    assert_eq!(draft.evidence.last().unwrap().id, ident(2));
    assert!(edits.screen_summaries.contains_key(&ident(2)));
    edits.forget_removed();
    assert!(edits.removed_evidence.is_empty());
    assert_eq!(edits.screen_summaries.len(), 1);
    Ok(())
}

#[test]
fn terminal_draft_controls_keep_origin_and_invalidate_only_the_edited_draft() {
    use serde_json::{json, to_value};
    let fixture: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../airk-core/tests/fixtures/workbench_packet/cases-v1.json"
    )))
    .unwrap();
    let key = "57".repeat(16);
    let evidence = json!({"id":key,"origin":fixture["origin"],"lines":{"first":1,"last":2},
        "original_text":"a\r\nΩ end","edit":"original","removed":false,"pinned":false});
    let mut draft = TurnDraft {
        revision: Incarnation::from_bytes([1; 16]),
        read_scope_id: "ab".repeat(32).parse().unwrap(),
        destination: "Review fixture".into(),
        prompt: "Review this excerpt".into(),
        context_enabled: true,
        attachment_budget_bytes: None,
        history: Vec::new(),
        skill: None,
        evidence: Vec::new(),
    };
    let mut edits = DraftEdits::default();
    let first = draft.revision;
    for (verb, text) in [
        ("/context", format!("add {evidence}")),
        ("/context", format!("pin {key}")),
        ("/context", format!("trim {key} 3 5")),
        ("/context", format!("remove {key}")),
        ("/context", format!("restore {key}")),
        (
            "/history",
            "add {\"role\":\"user\",\"text\":\"Keep my prior question\"}".into(),
        ),
        ("/history", "exclude 1".into()),
        ("/history", "undo 1".into()),
        ("/skill", "base on".into()),
        ("/skill", "select Search".into()),
    ] {
        assert!(matches!(
            edits.apply(&mut draft, verb, &text),
            Ok(Action::Changed)
        ));
    }
    assert_ne!(draft.revision, first);
    assert_eq!(
        to_value(&draft.evidence[0].origin).unwrap(),
        fixture["origin"]
    );
    let skill = draft.skill.as_ref().unwrap();
    assert_eq!(skill.name, "Search");
    assert!(
        skill
            .text
            .starts_with("Act only on the instruction the person sends.")
    );
    assert!(skill.text.ends_with("\n\nCheck coverage before interpreting a hit. Preserve its root, relative location and indexed revision."));
    let view = crate::cli::workbench::chat::freeze_turn(&draft, draft.revision, first);
    let TurnOutcome::Ready { request, .. } = view.outcome else {
        panic!("draft must prepare")
    };
    assert!(
        request
            .attachment_bytes()
            .windows("Ω".len())
            .any(|bytes| bytes == "Ω".as_bytes())
    );
    assert_eq!(request.history()[0].text, "Keep my prior question");
    let revision = draft.revision;
    for text in [format!("trim {key} 2 3"), format!("trim {key} 4 5")] {
        let Err(error) = edits.apply(&mut draft, "/context", &text) else {
            panic!("split CRLF and split UTF-8 trims must refuse");
        };
        assert_eq!(error.code, "invalid_draft");
        assert_eq!(draft.revision, revision);
    }
    assert!(matches!(
        edits.apply(&mut draft, "/skill", "show"),
        Ok(Action::Display(_))
    ));
    assert_eq!(draft.revision, revision);

    set_help_question(&mut draft, "How do I use Workbench Help?");
    assert!(is_help_draft(&draft));
    assert!(!draft.context_enabled);
    assert!(draft.history.is_empty() && draft.evidence.is_empty());
    let view = crate::cli::workbench::chat::freeze_turn(&draft, draft.revision, first);
    let TurnOutcome::Ready { request, .. } = view.outcome else {
        panic!("Help draft must prepare");
    };
    assert_eq!(request.prompt(), "How do I use Workbench Help?");
    assert!(request.history().is_empty() && request.attachment_bytes().is_empty());
}

#[test]
fn terminal_and_explicit_cli_full_send_refuse_before_owner_exchange() {
    use airk_core::agent_assist::settings::workbench_permissions::{
        AgentCli, AgentPermissionPolicy, PermissionLevel,
    };
    let root = tempfile::tempdir().unwrap();
    let cursor = WorkbenchTurnCursor {
        owner_id: Incarnation::from_bytes([1; 16]),
        conversation_id: Incarnation::from_bytes([2; 16]),
        click_id: Incarnation::from_bytes([3; 16]),
        sequence: 1,
    };
    use clap::Parser;
    for argv in [
        vec!["airk", "workbench"],
        vec!["airk", "workbench", "--edit-mode", "full-access"],
    ] {
        let cli = crate::cli::Cli::try_parse_from(argv).unwrap();
        let crate::cli::Command::Workbench { launch, .. } = cli.command else {
            panic!("expected workbench")
        };
        let requested = launch.edit_mode;
        let mut chat = console_with_active_turn(root.path(), &cursor, cursor.click_id);
        chat.active = None;
        chat.mode = requested;
        let policy = AgentPermissionPolicy {
            agent: AgentCli::Claude,
            settings_revision: "absent".into(),
            saved_level: None,
            full_access_acknowledged: false,
        };
        chat.permission = Some(policy.review(
            permissions::draft(requested),
            &[PermissionLevel::FullAccess],
        ));
        let mut input = Cursor::new(Vec::new());
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut io = Io {
            read_attempt: None,
            stdin: &mut input,
            stdout: &mut out,
            stderr: &mut err,
            full_responses: false,
            window: None,
        };
        let mut cx = Context {
            output: Output::Json,
            io: &mut io,
        };
        assert_eq!(
            chat.send(&mut cx).unwrap_err().code,
            "workbench_full_access_acknowledgement_required"
        );
        assert!(chat.active.is_none() && out.is_empty());
    }
}

#[test]
fn workbench_console_shows_agent_failure_and_retry_after_settlement() {
    let turn: WorkbenchTurnSnapshot = serde_json::from_value(serde_json::json!({
        "phase":"terminal","terminal_kind":"failed","stop_status":"stopped",
        "uncertain_reason":null,"vendor_session_id":null,"vendor_turn_id":null,
        "receipt":{
            "owner_id":"11".repeat(16),"conversation_id":"12".repeat(16),
            "click_id":"13".repeat(16),"process_owner_id":"14".repeat(16),
            "adapter_id":"copilot","packet_id":"15".repeat(16),"packet_sha256":"16".repeat(32),
            "intended_write_folder":"D:/Fixture/Project","read_scope_id":"17".repeat(32),
            "executable":"copilot","adapter_version":"fixture","destination":"test",
            "effective_edit_mode":"ask_before_editing","history":{"kind":"fresh"},
            "turn_kind":"work","allow_subagents":false,"child_limit":0
        },
        "agent_failure":{
            "reason":"folder_trust","message":"Confirm folder trust",
            "recovery":"Run copilot in D:/Fixture/Project and review its trust request."
        }
    }))
    .unwrap();
    let mut input = Cursor::new(Vec::new());
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut io = Io {
        read_attempt: None,
        stdin: &mut input,
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window: None,
    };
    render_turn_status(
        &mut Context {
            output: Output::Json,
            io: &mut io,
        },
        &turn,
    )
    .unwrap();
    assert!(stdout.is_empty());
    assert_eq!(
        String::from_utf8(stderr).unwrap(),
        concat!(
            "\nTurn settled · process stopped.\n",
            "Folder trust\nConfirm folder trust\n",
            "Run copilot in D:/Fixture/Project and review its trust request.\n",
            "Retry: type /retry to review a fresh preview.\n",
        )
    );
}

/// Console side of the console/web parity check: the console prints each
/// Rust-emitted case's canonical lines exactly; the web Edge test renders
/// the same cases.
#[test]
fn workbench_console_prints_copilot_trust_steps_from_the_shared_cases() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/split/i2/workbench_lifecycle/copilot_trust_feedback.json");
    let cases: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let cases = cases["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 3);
    for case in cases {
        let turn: WorkbenchTurnSnapshot = serde_json::from_value(serde_json::json!({
            "phase":"terminal","terminal_kind":"refused","stop_status":"stopped",
            "uncertain_reason":null,"vendor_session_id":null,"vendor_turn_id":null,
            "receipt":{
                "owner_id":"11".repeat(16),"conversation_id":"12".repeat(16),
                "click_id":"13".repeat(16),"process_owner_id":"14".repeat(16),
                "adapter_id":"copilot","packet_id":"15".repeat(16),"packet_sha256":"16".repeat(32),
                "intended_write_folder":"D:/Fixture/Project","read_scope_id":"17".repeat(32),
                "executable":"copilot","adapter_version":"fixture","destination":"test",
                "effective_edit_mode":"ask_before_editing","history":{"kind":"fresh"},
                "turn_kind":"work","allow_subagents":false,"child_limit":0
            },
            "agent_failure":case["failure"]
        }))
        .unwrap();
        let mut input = Cursor::new(Vec::new());
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let mut io = Io {
            read_attempt: None,
            stdin: &mut input,
            stdout: &mut stdout,
            stderr: &mut stderr,
            full_responses: false,
            window: None,
        };
        render_turn_status(
            &mut Context {
                output: Output::Json,
                io: &mut io,
            },
            &turn,
        )
        .unwrap();
        let failure = &case["failure"];
        let mut expected = format!(
            "\nTurn settled · process stopped.\n{}\n{}\n",
            if failure["reason"] == "folder_trust" {
                "Folder trust"
            } else {
                "Agent error"
            },
            failure["message"].as_str().unwrap()
        );
        for line in case["console_lines"].as_array().unwrap() {
            expected.push_str(line.as_str().unwrap());
            expected.push('\n');
        }
        expected.push_str("Retry: type /retry to review a fresh preview.\n");
        assert_eq!(
            String::from_utf8(stderr).unwrap(),
            expected,
            "{}",
            case["name"]
        );
        let steps = failure["steps"].as_array().unwrap();
        let lines = case["console_lines"].as_array().unwrap();
        let command = failure.get("command").and_then(|value| value.as_str());
        assert_eq!(lines.len(), steps.len() + usize::from(command.is_some()));
        if let Some(command) = command {
            assert_eq!(lines[1], format!("   {command}"));
        }
    }
}

pub(super) mod passages;
#[cfg(windows)]
mod permission;

#[test]
fn workbench_window_refuses_index_mutations_before_contacting_the_service() {
    use airk_core::identity::Sha256Digest;
    use airk_core::service::{ControlMethod, JobKind, RequestKey};
    let root = tempfile::tempdir().unwrap();
    let scope = Scope::fixture(root.path().join("no-endpoint"), Instant::now());
    let project = Sha256Digest::from_bytes([10; 32]);
    let caller = Incarnation::from_bytes([11; 16]);
    let key = RequestKey {
        namespace: caller,
        epoch: 1,
        nonce: caller,
    };
    let enqueue = || ControlMethod::Enqueue {
        project,
        caller,
        key: key.clone(),
        kind: JobKind::Index,
    };
    for method in [
        ControlMethod::Pause {
            project,
            paused: false,
        },
        enqueue(),
        ControlMethod::ClientRequestPrepare {
            caller,
            key: key.clone(),
            request: Box::new(enqueue()),
        },
        ControlMethod::ClientRequestSubmit { nonce: caller },
    ] {
        let Err(error) = scope.request(method) else {
            panic!("W4 issued an index mutation")
        };
        assert_eq!(error.code, "workbench_index_management_handoff_required");
    }
}

#[test]
fn write_folder_uses_the_verified_capability_and_native_name() {
    let dir = tempfile::tempdir().unwrap();
    let seed = Incarnation::from_bytes([13; 16]);
    let cursor = WorkbenchTurnCursor {
        owner_id: seed,
        conversation_id: seed,
        click_id: seed,
        sequence: 0,
    };
    let mut chat = console_with_active_turn(dir.path(), &cursor, seed);
    chat.folder_name = Some("Exporter".into());
    assert_eq!(super::agent_name("claude"), "Claude Code");
    assert_eq!(super::agent_name("codex"), "Codex");
    let path = Some(chat.working_directory.as_str());
    assert_eq!(
        chat.write_boundary(path, Some(EditMode::AskBeforeEditing)),
        "Intended write folder: Exporter\nThis client can write elsewhere."
    );
    assert_eq!(
        chat.write_boundary(path, Some(EditMode::ReadOnly)),
        "Write access: Read only"
    );
    chat.write_root_enforced = true;
    assert_eq!(
        chat.write_boundary(path, Some(EditMode::Automatic)),
        "Writes to: Exporter"
    );
}

#[test]
fn reconnect_restores_only_local_composer_in_the_newly_admitted_scope() {
    let temp = tempfile::tempdir().unwrap();
    let ident = |byte| Incarnation::from_bytes([byte; 16]);
    let cursor = WorkbenchTurnCursor {
        owner_id: ident(1),
        conversation_id: ident(2),
        click_id: ident(3),
        sequence: 1,
    };
    let mut old = console_with_active_turn(temp.path(), &cursor, ident(4));
    let mut fresh = console_with_active_turn(temp.path(), &cursor, ident(5));
    fresh.active = None;
    fresh.conversation = ident(6);
    fresh.draft.revision = ident(7);
    old.confirmation = Some(ident(8));
    old.search.query = "contract clause".into();
    old.draft.prompt = "a typed draft".into();
    let sources: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../airk-core/tests/fixtures/workbench_packet/cases-v1.json"
    )))
    .unwrap();
    let item: EvidenceDraft = serde_json::from_value(
        serde_json::json!({"id":ident(9),"origin":sources["origin"],"lines":null,
        "original_text":"retained excerpt","edit":"original","removed":false,"pinned":true}),
    )
    .unwrap();
    old.draft.evidence.push(item);
    let correct = fresh.draft.read_scope_id;
    fresh.draft.read_scope_id = "ff".repeat(32).parse().unwrap();
    assert!(old.restore_local(&mut fresh).is_err());
    assert!(fresh.draft.evidence.is_empty());
    fresh.draft.read_scope_id = correct;
    old.restore_local(&mut fresh).unwrap();
    assert_eq!(fresh.search.query, "contract clause");
    assert_eq!(fresh.draft.prompt, "a typed draft");
    assert_eq!(fresh.draft.evidence[0].id, ident(9));
    assert!(fresh.draft.evidence[0].pinned);
    assert_eq!(fresh.draft.revision, ident(7));
    assert_eq!(fresh.conversation, ident(6));
    assert!(fresh.review.is_none() && fresh.confirmation.is_none() && fresh.active.is_none());
    assert!(fresh.search.binding.is_none() && fresh.pending.is_empty());
}

#[cfg(windows)]
mod agent_matrix {
    use super::*;
    use airk_core::workbench_owner::WorkbenchClientCapability;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    const ANSWER: &str = "Use the settlement date documented in src/csv.rs:12.";
    const PROGRESS: &str = "Checking the payout.";
    const BEFORE: &str = "date = submitted\n";
    const AFTER: &str = "date = settlement\n";

    struct Agent {
        id: &'static str,
        name: &'static str,
        adapter: &'static str,
        version: &'static str,
        destination: &'static str,
        sign_in: &'static str,
        action: &'static str,
        deny: &'static str,
        allow: &'static str,
        automatic: bool,
    }

    const CLAUDE: Agent = Agent {
        id: "claude",
        name: "Claude Code",
        adapter: "claude-stream/1",
        version: "2.1.296",
        destination: "Claude Code configured account",
        sign_in: "Claude subscription",
        action: "Edit",
        deny: "Deny",
        allow: "Allow once",
        automatic: true,
    };
    const CODEX: Agent = Agent {
        id: "codex",
        name: "Codex",
        adapter: "codex-app-server/1",
        version: "0.164.0",
        destination: "OpenAI Codex configured account",
        sign_in: "ChatGPT subscription",
        action: "Edit file",
        deny: "Deny",
        allow: "Allow once",
        automatic: true,
    };
    const COPILOT: Agent = Agent {
        id: "copilot",
        name: "GitHub Copilot",
        adapter: "acp/1",
        version: "1.0.0",
        destination: "GitHub Copilot subscription",
        sign_in: "Sign-in unverified. Ask before editing",
        action: "Edit settlement date",
        deny: "Reject this change",
        allow: "Approve this change",
        automatic: false,
    };

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Case {
        Answer,
        Allow,
        Deny,
        Stop,
    }

    impl Case {
        fn choice(self) -> Option<&'static str> {
            match self {
                Self::Allow => Some("allow"),
                Self::Deny => Some("deny"),
                _ => None,
            }
        }
    }

    struct Session {
        reads: u32,
        decision: Option<String>,
        stops: u32,
        closes: u32,
        file: &'static str,
    }

    fn terminal_case(agent: Agent, case: Case) {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().display().to_string();
        let target = root.path().join("src/csv.rs").display().to_string();
        let cursor = WorkbenchTurnCursor {
            owner_id: Incarnation::from_bytes([1; 16]),
            conversation_id: Incarnation::from_bytes([2; 16]),
            click_id: Incarnation::from_bytes([3; 16]),
            sequence: 1,
        };
        let packet = Incarnation::from_bytes([4; 16]);
        let permission = Incarnation::from_bytes([5; 16]);
        let mut chat = console_with_active_turn(root.path(), &cursor, packet);
        let mut modes = vec![EditMode::FullAccess];
        if agent.automatic {
            modes.push(EditMode::Automatic);
        }
        modes.extend([EditMode::AskBeforeEditing, EditMode::ReadOnly]);
        chat.adapter = agent.id.into();
        chat.clients = vec![WorkbenchClientCapability {
            adapter_id: agent.id.into(),
            adapter_version: agent.adapter.into(),
            vendor_version: Some(agent.version.into()),
            destination: agent.destination.into(),
            executable: Some(format!("{}.exe", agent.id)),
            available: true,
            edit_modes: modes,
            status_label: Some(agent.sign_in.into()),
            write_root_enforced: false,
            permission: None,
            children_available: false,
            billing: WorkbenchBilling::Unknown,
        }];
        let clients = Panels::clients(&chat.clients).summary();
        assert!(clients.contains(agent.name) && clients.contains(agent.sign_in));
        let running = json!({
            "phase":"streaming","terminal_kind":null,"stop_status":"running",
            "uncertain_reason":null,"vendor_session_id":null,"vendor_turn_id":null,
            "receipt":{
                "owner_id":cursor.owner_id,"conversation_id":cursor.conversation_id,"click_id":cursor.click_id,
                "process_owner_id":"14".repeat(16),"adapter_id":agent.id,"packet_id":packet,
                "packet_sha256":"16".repeat(32),"intended_write_folder":if case.choice().is_some() { Some(&folder) } else { None },
                "read_scope_id":"17".repeat(32),"executable":format!("{}.exe", agent.id),
                "adapter_version":agent.adapter,"destination":agent.destination,
                "effective_edit_mode":if case.choice().is_some() { "ask_before_editing" } else { "read_only" },
                "history":{"kind":"fresh"},"turn_kind":if case.choice().is_some() { "work" } else { "read_only" },
                "allow_subagents":false,"child_limit":0
            }
        });
        let session = Arc::new(Mutex::new(Session {
            reads: 0,
            decision: None,
            stops: 0,
            closes: 0,
            file: BEFORE,
        }));
        let standin = Arc::clone(&session);
        let owner_cursor = cursor;
        let displayed_target = target.clone();
        chat.owner.fixture_exchange = Some(Box::new(move |request| {
            let mut state = standin.lock().unwrap();
            let mut turn = running.clone();
            let settle = |turn: &mut Value, kind| {
                turn["phase"] = json!("terminal");
                turn["terminal_kind"] = json!(kind);
                turn["stop_status"] = json!("stopped");
            };
            let event_cursor = |sequence| WorkbenchTurnCursor {
                sequence,
                ..owner_cursor.clone()
            };
            match request {
                Request::Read {
                    conversation_id,
                    click_id,
                    cursor,
                } => {
                    assert_eq!(conversation_id, owner_cursor.conversation_id);
                    assert_eq!(click_id, owner_cursor.click_id);
                    assert_eq!(
                        cursor.unwrap().sequence,
                        if state.reads == 0 || (state.reads == 1 && case != Case::Stop) {
                            1
                        } else {
                            2
                        }
                    );
                    state.reads += 1;
                    let mut events = Vec::new();
                    if state.reads == 1 && case == Case::Stop {
                        events.push(
                            json!({"cursor":event_cursor(2),"kind":"output","text":PROGRESS}),
                        );
                    } else if state.reads == 2 {
                        match case {
                            Case::Answer => {
                                events.push(
                                    json!({"cursor":event_cursor(2),"kind":"output","text":ANSWER}),
                                );
                                settle(&mut turn, "completed");
                            }
                            Case::Stop => {
                                assert_eq!(state.stops, 1);
                                settle(&mut turn, "cancelled");
                            }
                            Case::Allow | Case::Deny => {
                                turn["phase"] = json!("waiting_for_approval");
                                events.push(json!({"cursor":event_cursor(2),"kind":"permission_request",
                                    "permission_id":permission,"child_id":null,"action":agent.action,
                                    "target_path":displayed_target,"target_root":folder,"outside_write_root":false,
                                    "options":[{"choice_id":"deny","label":agent.deny},{"choice_id":"allow","label":agent.allow}]}));
                            }
                        }
                    } else if state.reads == 3 {
                        let choice = state.decision.as_deref().unwrap();
                        events.push(
                            json!({"cursor":event_cursor(3),"kind":"permission_resolved",
                            "permission_id":permission,"resolution":"answered","choice_id":choice}),
                        );
                        let text = if choice == "allow" {
                            "Changed src/csv.rs to use the settlement date."
                        } else {
                            "Edit refused. No files changed."
                        };
                        events.push(json!({"cursor":event_cursor(4),"kind":"output","text":text}));
                        settle(&mut turn, "completed");
                    }
                    serde_json::from_value(json!({"status":"turn_read","turn":turn,"events":events,
                        "next_cursor":events.last().map(|event| &event["cursor"]),"gap":false}))
                    .unwrap()
                }
                Request::DecidePermission {
                    conversation_id,
                    click_id,
                    permission_id,
                    choice_id,
                } => {
                    assert_eq!(conversation_id, owner_cursor.conversation_id);
                    assert_eq!(click_id, owner_cursor.click_id);
                    assert_eq!(permission_id, permission);
                    assert_eq!(Some(choice_id.as_str()), case.choice());
                    assert!(state.decision.is_none());
                    if choice_id == "allow" {
                        state.file = AFTER;
                    }
                    state.decision = Some(choice_id);
                    Outcome::PermissionRelayed { permission_id }
                }
                Request::Stop {
                    conversation_id,
                    click_id,
                    child_id,
                } => {
                    assert_eq!(conversation_id, owner_cursor.conversation_id);
                    assert_eq!(click_id, owner_cursor.click_id);
                    assert!(child_id.is_none());
                    assert!(case == Case::Stop);
                    state.stops += 1;
                    settle(&mut turn, "cancelled");
                    serde_json::from_value(json!({"status":"turn","turn":turn})).unwrap()
                }
                Request::CloseOwner {} => {
                    state.closes += 1;
                    Outcome::OwnerClosed {}
                }
                request => panic!(
                    "unexpected console owner request: {}",
                    serde_json::to_value(request).unwrap()
                ),
            }
        }));

        let mut stdin = Cursor::new([]);
        let mut stdout = Vec::new();
        let screen = Rc::new(RefCell::new(Vec::new()));
        let visible = || String::from_utf8(screen.borrow().clone()).unwrap();
        let mut stderr = SharedOutput(Rc::clone(&screen));
        let mut io = Io {
            read_attempt: None,
            stdin: &mut stdin,
            stdout: &mut stdout,
            stderr: &mut stderr,
            full_responses: false,
            window: None,
        };
        let mut cx = Context {
            output: Output::Text,
            io: &mut io,
        };
        let command = |chat: &mut Chat, cx: &mut Context, line: &str| {
            assert!(
                chat.line(cx, line.into(), |_| panic!("unexpected form"))
                    .is_ok()
            );
        };

        // Act only once the person can see the running output or the offered choices.
        chat.read_active(&mut cx).unwrap();
        assert!(chat.pending.is_empty());
        assert_eq!(session.lock().unwrap().file, BEFORE);
        if case == Case::Stop {
            assert!(visible().contains(PROGRESS));
            command(&mut chat, &mut cx, "/stop");
        }
        chat.read_active(&mut cx).unwrap();
        if let Some(choice) = case.choice() {
            assert_eq!(chat.pending.len(), 1);
            assert_eq!(session.lock().unwrap().file, BEFORE);
            let request = visible();
            assert!(request.contains(agent.action) && request.contains(&target));
            command(&mut chat, &mut cx, "/permission");
            let menu = visible();
            assert!(menu.contains(agent.allow) && menu.contains(agent.deny));
            command(
                &mut chat,
                &mut cx,
                if choice == "allow" {
                    "/permission 2"
                } else {
                    "/permission 1"
                },
            );
            assert!(chat.pending.is_empty());
            chat.read_active(&mut cx).unwrap();
        }
        assert!(chat.active.is_none() && chat.pending.is_empty());
        drop(chat);
        let state = session.lock().unwrap();
        assert_eq!(state.closes, 1);
        assert_eq!(state.stops, u32::from(case == Case::Stop));
        assert_eq!(state.decision.as_deref(), case.choice());
        assert_eq!(state.file, if case == Case::Allow { AFTER } else { BEFORE });
        let output = visible();
        match case {
            Case::Answer => assert!(output.contains(ANSWER)),
            Case::Allow | Case::Deny => {
                assert!(output.contains("Permission request answered."));
                let message = if case == Case::Allow {
                    "Changed src/csv.rs"
                } else {
                    "Edit refused. No files changed."
                };
                assert!(output.contains(message));
            }
            Case::Stop => assert!(!output.contains(ANSWER)),
        }
        assert!(output.contains("Turn settled · process stopped."));
    }

    macro_rules! matrix_tests {
        ($($test:ident: $agent:ident, $case:ident);+ $(;)?) => {
            $(#[test] fn $test() { terminal_case($agent, Case::$case); })+
        };
    }

    matrix_tests! {
        terminal_claude_answer: CLAUDE, Answer;
        terminal_claude_approved_edit: CLAUDE, Allow;
        terminal_claude_refused_edit: CLAUDE, Deny;
        terminal_claude_stop: CLAUDE, Stop;
        terminal_codex_answer: CODEX, Answer;
        terminal_codex_approved_edit: CODEX, Allow;
        terminal_codex_refused_edit: CODEX, Deny;
        terminal_codex_stop: CODEX, Stop;
        terminal_copilot_answer: COPILOT, Answer;
        terminal_copilot_approved_edit: COPILOT, Allow;
        terminal_copilot_refused_edit: COPILOT, Deny;
        terminal_copilot_stop: COPILOT, Stop;
    }
}
