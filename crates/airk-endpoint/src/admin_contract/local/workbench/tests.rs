// SPDX-License-Identifier: Apache-2.0
use super::*;

#[test]
fn scoring_confirmation_has_only_a_profile_and_confirmation_on_the_project_route() {
    use crate::admin_contract::local::route;
    let op = "workbench.scoring.download";
    let route_path =
        "/admin/api/v1/spaces/prj_01010101010101010101010101010101/call/workbench.scoring.download";
    assert!(route(route_path).unwrap().requires_retained_peer());
    assert!(route("/admin/api/v1/call/workbench.scoring.download").is_none());
    assert!(matches!(
        decode(op, br#"{"profile_id":"catalog-profile","confirmed":true}"#),
        Ok(BrowserWorkbenchCall::ScoringDownload(input)) if input.confirmed && input.profile_id == "catalog-profile"
    ));
    for body in [
        br#"{"profile_id":"catalog-profile"}"#.as_slice(),
        br#"{"profile_id":"catalog-profile","confirmed":true,"bytes":42}"#,
        br#"{"profile_id":"catalog-profile","confirmed":true,"url":"https://other.invalid"}"#,
    ] {
        assert!(matches!(
            decode(op, body),
            Err(AdminCode::AdminMalformedRequest)
        ));
    }
    assert!(matches!(
        decode("workbench.scoring.review", b"{}"),
        Ok(BrowserWorkbenchCall::ScoringReview)
    ));
    assert!(matches!(
        decode("workbench.scoring.review", br#"{"confirmed":true}"#),
        Err(AdminCode::AdminMalformedRequest)
    ));
}

#[test]
fn browser_preview_bytes_match_the_frozen_request_and_its_digest() {
    use airk_core::{
        identity::Sha256Digest,
        workbench_packet::{EvidenceDraft, ScreenOperation, freeze_turn},
    };
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};

    let id = |byte| Incarnation::from_bytes([byte; 16]);
    let scope = Sha256Digest::from_bytes([4; 32]);
    let row = |byte, text: &str| {
        EvidenceDraft::screen(
            id(byte),
            ScreenOperation::ReviewChanges,
            scope,
            text.to_owned(),
        )
        .unwrap()
    };
    let mut removed = row(2, "removed draft excerpt");
    removed.removed = true;
    let mut draft = TurnDraft {
        revision: id(8),
        read_scope_id: scope,
        destination: "fixture client".into(),
        prompt: "Private prompt visible separately".into(),
        history: Vec::new(),
        skill: None,
        context_enabled: true,
        attachment_budget_bytes: Some(4096),
        evidence: vec![
            row(1, "café <img>\nsecond line"),
            removed,
            row(3, "password: synthetic hidden text"),
        ],
    };
    let project = |draft: &TurnDraft, revision| {
        let outcome = freeze_turn(draft, revision, id(7)).outcome;
        let held = match &outcome {
            TurnOutcome::Ready { request, .. } => {
                request.validate().unwrap();
                Some(request.clone())
            }
            TurnOutcome::Blocked { .. } => None,
        };
        let projected = serde_json::to_value(BrowserPreviewOutcome::from(outcome)).unwrap();
        if let Some(request) = held {
            let bytes = projected["attachment_utf8"].as_str().unwrap().as_bytes();
            assert_eq!(bytes, request.attachment_bytes());
            assert_eq!(projected["receipt"]["attachment_bytes"], bytes.len());
            assert_eq!(
                projected["receipt"]["packet_sha256"],
                format!("{:x}", Sha256::digest(bytes)),
            );
            assert_eq!(projected.as_object().unwrap().len(), 3);
        } else {
            assert!(projected.get("attachment_utf8").is_none());
        }
        projected
    };
    let ready = project(&draft, draft.revision);
    let visible = ready["attachment_utf8"].as_str().unwrap();
    assert!(visible.contains("café <img>"));
    assert!(
        !visible.contains("removed draft excerpt") && !visible.contains("synthetic hidden text")
    );
    assert_eq!(ready["receipt"]["omissions"][0]["reason"], "user_removed");
    assert_eq!(
        ready["receipt"]["omissions"][1]["reason"],
        "secret_redaction"
    );
    let blocked = project(&draft, id(9));
    assert_eq!(blocked["reason"], "stale_preview");
    draft.context_enabled = false;
    let empty = project(&draft, draft.revision);
    assert_eq!(empty["attachment_utf8"], "");
    let cases = json!({ "ready": ready, "blocked": blocked, "empty": empty });
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/split/i3/browser_preview_cases.json");
    if std::env::var("AIRK_WRITE_BROWSER_PREVIEW_CASES").as_deref() == Ok("1") {
        std::fs::write(
            &path,
            format!("{}\n", serde_json::to_string_pretty(&cases).unwrap()),
        )
        .unwrap();
    }
    assert_eq!(
        cases,
        serde_json::from_slice::<Value>(&std::fs::read(path).unwrap()).unwrap()
    );
}

#[test]
fn browser_confirmation_can_only_address_the_click() {
    let id = "01010101010101010101010101010101";
    let mut good = serde_json::json!({"conversation_id":id,"click_id":id});
    assert!(matches!(
        decode("workbench.admission.claim", good.to_string().as_bytes()),
        Ok(BrowserWorkbenchCall::Confirm(_))
    ));
    for key in [
        "packet",
        "claim",
        "captured_scope",
        "current_scope",
        "owner_generation",
        "window_lease",
    ] {
        good[key] = serde_json::Value::Null;
        assert!(matches!(
            decode("workbench.admission.claim", good.to_string().as_bytes()),
            Err(AdminCode::AdminMalformedRequest)
        ));
        good.as_object_mut().unwrap().remove(key);
    }
    let array = serde_json::json!([id, id]);
    assert!(matches!(
        decode("workbench.admission.claim", array.to_string().as_bytes()),
        Err(AdminCode::AdminMalformedRequest)
    ));
}

#[test]
fn browser_feedback_only_accepts_the_four_closed_project_actions() {
    use crate::admin_contract::local::{LocalRoute, Space, route};
    use serde_json::json;
    let op = "workbench.feedback";
    let path = "/admin/api/v1/spaces/prj_01010101010101010101010101010101/call/workbench.feedback";
    let admitted = route(path).unwrap();
    assert!(matches!(
        admitted,
        LocalRoute::Call {
            space: Space::Project(_),
            ..
        }
    ));
    assert!(admitted.requires_retained_peer());
    assert!(route("/admin/api/v1/call/workbench.feedback").is_none());
    let id = "01010101010101010101010101010101";
    for request in [
        json!({"action":"form"}),
        json!({"action":"prepare","owner_generation":id,"kind":"feedback","title":"Sample","fields":[],"include_diagnostics":false}),
        json!({"action":"request_review","owner_generation":id,"review_id":id}),
        json!({"action":"status","owner_generation":id,"review_id":id}),
    ] {
        assert!(matches!(
            decode(op, request.to_string().as_bytes()),
            Ok(BrowserWorkbenchCall::Feedback(_))
        ));
        for key in [
            "confirmed",
            "repository",
            "gh",
            "project_id",
            "answer",
            "outcome",
            "duplicate_risk_digest",
        ] {
            let mut forged = request.clone();
            forged[key] = json!("untrusted");
            assert!(matches!(
                decode(op, forged.to_string().as_bytes()),
                Err(AdminCode::AdminMalformedRequest)
            ));
        }
    }
    for bad in [
        json!({"action":"submit"}),
        json!({"action":"status","review_id":id}),
        json!({"action":"request_review","owner_generation":id,"review_id":"invalid"}),
    ] {
        assert!(matches!(
            decode(op, bad.to_string().as_bytes()),
            Err(AdminCode::AdminMalformedRequest)
        ));
    }
}

#[test]
fn browser_feedback_projection_matches_native_semantic_cases() {
    use serde_json::{Value, json};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/split/i3");
    let owner: Value = serde_json::from_slice(
        &std::fs::read(root.join("browser_feedback_owner_cases.json")).unwrap(),
    )
    .unwrap();
    let generation = Incarnation::from_bytes([1; 16]);
    let project = |key: &str| {
        serde_json::to_value(
            feedback::BrowserFeedbackResult::from_owner(
                generation,
                serde_json::from_value(owner[key].clone()).unwrap(),
            )
            .unwrap(),
        )
        .unwrap()
    };
    let mut draft = owner["draft"].clone();
    draft["action"] = json!("prepare");
    draft["owner_generation"] = json!(generation);
    let cases = json!({"form":project("form"), "prepared":project("prepared"), "redacted":project("redacted"), "draft":draft});
    assert_eq!(cases["prepared"]["title"], "Report sample");
    assert_eq!(
        cases["prepared"]["destination"],
        "https://github.com/iokaio/airk-feedback"
    );
    assert!(
        cases["prepared"].get("prefill_url").is_none()
            && cases["prepared"].get("tracker_url").is_none()
    );
    assert_eq!(cases["redacted"]["redactions"][0]["field"], "Issue title");
    let path = root.join("browser_feedback_cases.json");
    if std::env::var("AIRK_WRITE_BROWSER_FEEDBACK_CASES").as_deref() == Ok("1") {
        std::fs::write(
            &path,
            format!("{}\n", serde_json::to_string_pretty(&cases).unwrap()),
        )
        .unwrap();
    }
    assert_eq!(
        cases,
        serde_json::from_slice::<Value>(&std::fs::read(path).unwrap()).unwrap()
    );
}

fn permission_decision(choice: &str) -> BrowserPermissionDecision {
    BrowserPermissionDecision {
        owner_generation: Incarnation::from_bytes([1; 16]),
        conversation_id: Incarnation::from_bytes([2; 16]),
        click_id: Incarnation::from_bytes([3; 16]),
        permission_id: Incarnation::from_bytes([4; 16]),
        choice_id: choice.into(),
    }
}

#[test]
fn browser_permission_decision_is_project_scoped_and_closed() {
    use crate::admin_contract::local::{LocalRoute, Space, route};
    let path = format!(
        "/admin/api/v1/spaces/prj_{}/call/{PERMISSION_DECISION_OPERATION}",
        Incarnation::from_bytes([5; 16])
    );
    let admitted = route(&path).unwrap();
    assert!(matches!(
        admitted,
        LocalRoute::Call {
            space: Space::Project(_),
            operation: PERMISSION_DECISION_OPERATION,
        }
    ));
    assert!(admitted.requires_retained_peer());
    assert!(
        route(&format!(
            "/admin/api/v1/call/{PERMISSION_DECISION_OPERATION}"
        ))
        .is_none()
    );

    let mut request = serde_json::to_value(permission_decision("allow")).unwrap();
    let decode_request = |request: &serde_json::Value| {
        decode(
            PERMISSION_DECISION_OPERATION,
            request.to_string().as_bytes(),
        )
    };
    assert!(matches!(
        decode_request(&request),
        Ok(BrowserWorkbenchCall::DecidePermission(BrowserPermissionDecision { choice_id, .. }))
            if choice_id == "allow"
    ));
    request["vendor_request_id"] = serde_json::json!("forged");
    assert!(matches!(
        decode_request(&request),
        Err(AdminCode::AdminMalformedRequest)
    ));
    request.as_object_mut().unwrap().remove("vendor_request_id");
    request.as_object_mut().unwrap().remove("owner_generation");
    assert!(matches!(
        decode_request(&request),
        Err(AdminCode::AdminMalformedRequest)
    ));
}

#[test]
fn emit_browser_permission_semantic_cases() {
    use serde_json::{Value, json};
    let decision = permission_decision("allow");
    let outcome = BrowserPermissionOutcome::PermissionRelayed {
        permission_id: decision.permission_id,
    };
    let stale = json!({"ok":false,"error":{"code":"workbench_permission_stale"}});
    let cases = json!({
        "operation": PERMISSION_DECISION_OPERATION,
        "cases": [
            {"name":"accept", "request":decision, "expected":{"ok":true,"result":outcome}},
            {"name":"duplicate", "request":decision, "expected":stale},
            {"name":"wrong_option", "request":permission_decision("always_allow"),
             "expected":{"ok":false,"error":{"code":"workbench_permission_choice_refused"}}},
            {"name":"expired", "request":decision, "expected":stale},
            {"name":"stopped", "request":decision, "expected":stale},
        ],
    });
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/split/i3/browser_permission_cases.json");
    if std::env::var("AIRK_WRITE_BROWSER_PERMISSION_CASES").as_deref() == Ok("1") {
        std::fs::write(
            &path,
            format!("{}\n", serde_json::to_string_pretty(&cases).unwrap()),
        )
        .unwrap();
    }
    let retained: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(retained, cases);
}

#[test]
fn agent_profile_operations_require_a_scoped_helper_and_closed_native_requests() {
    use crate::admin_contract::local::route;
    for (op, body) in [
        (
            "workbench.permission.review",
            r#"{"agent":"copilot","draft":"automatic"}"#,
        ),
        (
            "workbench.permission.update",
            r#"{"agent":"codex","change":{"action":"acknowledge_full_access"},"expected_revision":"r","action_token":"1234567890abcdef1234567890abcdef"}"#,
        ),
        ("workbench.skills.list", r#"{"agent":"gemini"}"#),
        (
            "workbench.skills.change",
            r#"{"agent":"gemini","action":"install","skill":"airk-workbench-search","expected_revision":"r"}"#,
        ),
    ] {
        assert!(
            route(&format!(
                "/admin/api/v1/spaces/prj_01010101010101010101010101010101/call/{op}"
            ))
            .unwrap()
            .requires_retained_peer()
        );
        assert!(route(&format!("/admin/api/v1/call/{op}")).is_none());
        assert!(decode(op, body.as_bytes()).is_ok());
        let mut injected: serde_json::Value = serde_json::from_str(body).unwrap();
        injected["path"] = serde_json::json!("/other");
        assert!(decode(op, &serde_json::to_vec(&injected).unwrap()).is_err());
    }
    for body in [
        r#"{"agent":"gemini","action":"restore","skill":"x","expected_revision":"r"}"#,
        r#"{"agent":"grok","agent":"agy","action":"install","skill":"x","expected_revision":"r"}"#,
    ] {
        assert!(decode("workbench.skills.change", body.as_bytes()).is_err());
    }
}

#[test]
fn project_disposition_cases_are_closed_and_project_scoped() {
    use crate::admin_contract::local::route;
    use airk_core::workbench_records::{
        CitationRefusal, Disposition, DispositionCitation, ProjectDispositionOutcome as Outcome,
        RetentionMode, WorkbenchId,
    };
    use serde_json::{Value, json};
    let project = format!("prj_{}", Incarnation::from_bytes([1; 16]));
    let index = format!("idx_{}", Incarnation::from_bytes([2; 16]));
    let note = WorkbenchId::try_from(Incarnation::from_bytes([3; 16])).unwrap();
    let citation = WorkbenchId::try_from(Incarnation::from_bytes([4; 16])).unwrap();
    let request = json!({
        "selection":{"namespace":Incarnation::from_bytes([5;16]), "expected_catalog_revision":1,
            "index_ids":[index], "project_ids":[project]},
        "index_id": index, "id": note, "request":{"action":"reopen"}
    });
    let BrowserWorkbenchCall::Disposition(parsed) = decode(
        DISPOSITION_OPERATION,
        &serde_json::to_vec(&request).unwrap(),
    )
    .unwrap() else {
        panic!("wrong disposition route")
    };
    assert_eq!(serde_json::to_value(parsed).unwrap(), request);
    assert!(
        route(&format!(
            "/admin/api/v1/spaces/{project}/call/{DISPOSITION_OPERATION}"
        ))
        .unwrap()
        .requires_retained_peer()
    );
    assert!(route(&format!("/admin/api/v1/call/{DISPOSITION_OPERATION}")).is_none());
    let duplicate = request.to_string().replace(
        r#""action":"reopen""#,
        r#""action":"save","action":"reopen""#,
    );
    assert!(decode(DISPOSITION_OPERATION, duplicate.as_bytes()).is_err());
    let mut forged = request.clone();
    forged["window"] = json!({"lease":"caller-supplied"});
    assert!(decode(DISPOSITION_OPERATION, &serde_json::to_vec(&forged).unwrap()).is_err());
    let retention = RetentionMode::UntilRemoved.stamp(10).unwrap();
    let opened = Outcome::Found {
        id: note,
        author: "Reviewer".into(),
        disposition: Disposition::HoldSignOff,
        saved_at_ms: 10,
        retention,
        citations: vec![DispositionCitation::Unavailable {
            id: citation,
            reason: CitationRefusal::OutOfScope,
        }],
    };
    let saved = Outcome::Saved {
        id: note,
        saved_at_ms: 10,
        retention,
        capture: None,
        evidence: vec![],
        evidence_omitted: false,
    };
    let cases = json!({"operation":DISPOSITION_OPERATION, "project":project, "request":request, "saved":saved, "reopened":opened});
    assert_eq!(
        cases["reopened"]["citations"][0],
        json!({"id":citation,"status":"unavailable","reason":"out_of_scope"})
    );
    assert!(cases["reopened"].get("text").is_none());
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/split/i3/project_disposition_cases.json");
    if std::env::var("AIRK_WRITE_DISPOSITION_CASES").as_deref() == Ok("1") {
        std::fs::write(
            &path,
            format!("{}\n", serde_json::to_string_pretty(&cases).unwrap()),
        )
        .unwrap();
    }
    assert_eq!(
        cases,
        serde_json::from_slice::<Value>(&std::fs::read(path).unwrap()).unwrap()
    );
}
