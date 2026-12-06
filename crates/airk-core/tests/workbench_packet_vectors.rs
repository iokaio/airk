// SPDX-License-Identifier: Apache-2.0
//! Literal TypeScript schemas, byte vectors and immutable Send semantics.

use airk_core::{
    combined_reads::QualifiedOrigin,
    identity::{Incarnation, Sha256Digest},
    workbench_packet::{
        BlockReason, EvidenceDraft, EvidenceEdit, EvidenceOrigin, ExcerptLines, HistoryChoice,
        HistoryDraft, HistoryEntry, OmissionReason, SecretRule, TurnDraft, TurnOutcome,
        TurnRequest, TurnResult, VisibleSkill, freeze_turn, schema_document,
    },
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

const FIXTURE: &str = include_str!("fixtures/workbench_packet/cases-v1.json");
const DEADLINE: Duration = Duration::from_secs(10);

#[test]
fn the_packet_detector_recognizes_short_credential_assignments() {
    use airk_core::workbench_packet::detect_secret_text;
    for input in [
        "token: abc123",
        "CREDENTIAL=x",
        "CoOkIe: sid=z; locale=en",
        "Set-Cookie: a=b",
        "SessionId=b",
        "session id = b",
        "SESSION_ID: v",
        r#"{"TOKEN":0,"outcome":"expired"}"#,
        r#"{"CoOkIe":"z"}"#,
        r#"{"PaSsWoRd":"p"}"#,
        r#"{"SeCrEt":false}"#,
        "KEY=5",
        "x-api-key: q",
    ] {
        assert_eq!(
            detect_secret_text(input),
            Some(SecretRule::CredentialKey),
            "{input}"
        );
    }
    assert_eq!(detect_secret_text("tokenizer: normal"), None);
}

#[test]
fn diagnostic_redaction_masks_values_and_keeps_the_surrounding_guidance() {
    use airk_core::workbench_packet::redact_agent_diagnostic;
    for (input, expected) in [
        (
            "Visit https://provider.example/login, then retry",
            "Visit https://provider.example/login, then retry",
        ),
        (
            "Use the password manager, then retry",
            "Use the password manager, then retry",
        ),
        ("token: abc123", "token: [redacted]"),
        (
            "Use access token abc123, then retry",
            "Use access token [redacted], then retry",
        ),
        (
            "Use refresh token x, then retry",
            "Use refresh token [redacted], then retry",
        ),
        (
            "Use session token tiny, then retry",
            "Use session token [redacted], then retry",
        ),
        (
            "Use api key short, then retry",
            "Use api key [redacted], then retry",
        ),
        (
            "Use password correct horse, then retry",
            "Use password [redacted], then retry",
        ),
        (
            "The password is hunter2, then retry",
            "The password is [redacted], then retry",
        ),
        (
            "Use token abc123, then retry",
            "Use token [redacted], then retry",
        ),
        (
            "Present credential x, then retry",
            "Present credential [redacted], then retry",
        ),
        (
            "Present credentials x y, then retry",
            "Present credentials [redacted], then retry",
        ),
        (
            "Use secret a, then retry",
            "Use secret [redacted], then retry",
        ),
        (
            "Your Client Secret is b, then retry",
            "Your Client Secret is [redacted], then retry",
        ),
        (
            "Use passphrase correct horse, then retry",
            "Use passphrase [redacted], then retry",
        ),
        (
            "Enter PIN 7, then retry",
            "Enter PIN [redacted], then retry",
        ),
        (
            "Enter auth code z, then retry",
            "Enter auth code [redacted], then retry",
        ),
        (
            "Retry after 1234567890abcdefghijklmnopqrstuvwxyzABCD, then close",
            "Retry after [redacted], then close",
        ),
        (
            "Reference abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMN before retry",
            "Reference abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMN before retry",
        ),
        (
            "Authorization: Digest username=u, response=x",
            "Authorization: [redacted]",
        ),
        (
            r#"Authorization: Digest username="u, then retry", response=x, then retry"#,
            "Authorization: [redacted], then retry",
        ),
        (
            "Proxy-Authorization: Custom first=x, second=y, then retry",
            "Proxy-Authorization: [redacted], then retry",
        ),
        (
            "x-api-key: custom multi word value, then retry",
            "x-api-key: [redacted], then retry",
        ),
        (
            "passphrase: blue horse battery, then retry",
            "passphrase: [redacted], then retry",
        ),
        (
            "Read token: abc123, then retry",
            "Read token: [redacted], then retry",
        ),
        (
            "credentials: Digest username=u, response=x",
            "credentials: [redacted]",
        ),
        (
            "password: correct, horse=6, then retry",
            "password: [redacted], then retry",
        ),
        (
            "credentials: Custom first=a, second=b, status: denied\nRetry in provider settings",
            "credentials: [redacted], status: denied\nRetry in provider settings",
        ),
        (
            "password=deep blue shop status=denied\nRetry in provider settings",
            "password=[redacted] status=denied\nRetry in provider settings",
        ),
        ("PIN=5", "PIN=[redacted]"),
        ("auth code : g", "auth code : [redacted]"),
        ("token:\nRetry later", "token:\nRetry later"),
        (
            "Visit https://user:pass@host/?token=x, then retry",
            "Visit https://[redacted]@host/?token=[redacted], then retry",
        ),
        (
            "Use https://host/login?next=repo&%74oken=x&view=main, then retry",
            "Use https://host/login?next=repo&%74oken=[redacted]&view=main, then retry",
        ),
        (
            r#"Read {"SessionId":"a\"b","retry":true} before continuing"#,
            r#"Read {"SessionId":"[redacted]","retry":true} before continuing"#,
        ),
        (
            r#"Read {"pin":7,"retry":true}"#,
            r#"Read {"pin":[redacted],"retry":true}"#,
        ),
        (
            "Read {\"token\":[\n  \"abc123\"\n],\"retry\":true}",
            "Read {\"token\":[redacted],\"retry\":true}",
        ),
        (
            "Authorization: Bearer z, then retry",
            "Authorization: [redacted], then retry",
        ),
        (
            "Device code ABCD-EFGH, then retry",
            "Device code [redacted], then retry",
        ),
        (
            "Cookie: a=b; session=c, then retry",
            "Cookie: [redacted], then retry",
        ),
        (
            "to\u{200b}ken: abc123, then retry",
            "token: [redacted], then retry",
        ),
    ] {
        assert_eq!(redact_agent_diagnostic(input), expected, "{input}");
        assert_eq!(
            redact_agent_diagnostic(expected),
            expected,
            "already screened {expected}"
        );
    }
}

#[derive(Deserialize)]
struct Fixtures {
    schema: String,
    origin: QualifiedOrigin,
    cases: Vec<Case>,
    race: Race,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    #[serde(default = "enabled")]
    context_enabled: bool,
    budget: Option<u32>,
    #[serde(default)]
    prompt: String,
    #[serde(default)]
    history: Vec<History>,
    skill: Option<VisibleSkill>,
    evidence: Vec<Item>,
    expected: Expected,
}

fn enabled() -> bool {
    true
}

#[derive(Deserialize)]
struct History {
    #[serde(flatten)]
    entry: HistoryEntry,
    keep: bool,
}

#[derive(Deserialize)]
struct Item {
    id: u8,
    #[serde(default)]
    text: String,
    repeat: Option<(String, usize)>,
    path: Option<String>,
    trim: Option<[usize; 2]>,
    replace: Option<String>,
    #[serde(default)]
    removed: bool,
    #[serde(default)]
    pinned: bool,
}

#[derive(Deserialize)]
struct Omitted {
    id: u8,
    reason: OmissionReason,
    rule: Option<SecretRule>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Expected {
    Ready {
        attachment: String,
        sha256: Sha256Digest,
        included: Vec<u8>,
        omissions: Vec<Omitted>,
        #[serde(default)]
        history: Vec<HistoryEntry>,
        #[serde(default)]
        prompt: String,
        skill: Option<VisibleSkill>,
    },
    Blocked {
        reason: BlockReason,
        pin_ids: Vec<u8>,
        required_bytes: Option<u32>,
        budget: Option<u32>,
        omissions: Vec<Omitted>,
    },
}

#[derive(Deserialize)]
struct Race {
    viewed_text: String,
    refreshed_text: String,
    expected_attachment: String,
    expected_attachment_sha256: Sha256Digest,
    next_attachment: String,
    next_attachment_sha256: Sha256Digest,
    stale_reason: BlockReason,
}

fn id(last_byte: u8) -> Incarnation {
    let mut bytes = [0; 16];
    bytes[15] = last_byte;
    Incarnation::from_bytes(bytes)
}

fn empty_draft() -> TurnDraft {
    TurnDraft {
        revision: id(40),
        read_scope_id: Sha256Digest::from_bytes([4; 32]),
        destination: "Verified fixture route".into(),
        prompt: String::new(),
        history: Vec::new(),
        skill: None,
        context_enabled: true,
        attachment_budget_bytes: None,
        evidence: Vec::new(),
    }
}

fn item(origin: QualifiedOrigin, text: String) -> EvidenceDraft {
    EvidenceDraft {
        id: id(1),
        origin: origin.into(),
        lines: Some(ExcerptLines { first: 2, last: 5 }),
        original_text: text,
        edit: EvidenceEdit::Original,
        removed: false,
        pinned: false,
    }
}

fn draft(case: &Case, origin: &QualifiedOrigin) -> TurnDraft {
    let mut result = empty_draft();
    result.context_enabled = case.context_enabled;
    result.attachment_budget_bytes = case.budget;
    result.prompt.clone_from(&case.prompt);
    result.skill.clone_from(&case.skill);
    result.history = case
        .history
        .iter()
        .map(|h| HistoryDraft {
            entry: h.entry.clone(),
            choice: if h.keep {
                HistoryChoice::Keep
            } else {
                HistoryChoice::Exclude
            },
        })
        .collect();
    for spec in &case.evidence {
        let mut evidence = item(
            origin.clone(),
            spec.repeat
                .as_ref()
                .map_or_else(|| spec.text.clone(), |(s, count)| s.repeat(*count)),
        );
        evidence.id = id(spec.id);
        if let Some(path) = &spec.path {
            let EvidenceOrigin::Source(origin) = &mut evidence.origin else {
                panic!("source fixture has no source origin")
            };
            origin.source_relative_path.clone_from(path);
        }
        if let Some([start, end]) = spec.trim {
            evidence.edit = EvidenceEdit::Trim { start, end };
        }
        if let Some(replacement) = &spec.replace {
            evidence.edit = EvidenceEdit::Replace(replacement.clone());
        }
        evidence.removed = spec.removed;
        evidence.pinned = spec.pinned;
        result.evidence.push(evidence);
    }
    result
}

fn assert_omissions(actual: &[airk_core::workbench_packet::Omission], expected: &[Omitted]) {
    let actual: Vec<_> = actual
        .iter()
        .map(|x| (x.item_id, x.reason, x.secret_rule))
        .collect();
    let expected: Vec<_> = expected
        .iter()
        .map(|x| (id(x.id), x.reason, x.rule))
        .collect();
    assert_eq!(actual, expected);
}

fn assert_case(case: &Case, base: &QualifiedOrigin) -> TurnResult {
    let draft = draft(case, base);
    let result = freeze_turn(&draft, draft.revision, id(90));
    match (&result.outcome, &case.expected) {
        (
            TurnOutcome::Ready { request, receipt },
            Expected::Ready {
                attachment,
                sha256,
                included,
                omissions,
                history,
                prompt,
                skill,
            },
        ) => {
            assert_eq!(
                request.attachment_bytes(),
                attachment.as_bytes(),
                "{}",
                case.name
            );
            assert_eq!(request.packet_sha256(), *sha256);
            assert_eq!(receipt.packet_sha256, *sha256);
            assert_eq!(receipt.attachment_bytes as usize, attachment.len());
            assert_eq!(receipt.attachment_budget_bytes, case.budget.unwrap_or(4096));
            assert_eq!(receipt.context_enabled, case.context_enabled);
            assert_eq!(receipt.destination, "Verified fixture route");
            assert_eq!(receipt.packet_id, id(90));
            assert_eq!(receipt.draft_revision, draft.revision);
            assert_eq!(
                receipt.included_item_ids,
                included.iter().copied().map(id).collect::<Vec<_>>()
            );
            assert_omissions(&receipt.omissions, omissions);
            let wire = serde_json::to_value(request).unwrap();
            assert_eq!(wire["history"], serde_json::to_value(history).unwrap());
            assert_eq!(wire["prompt"], *prompt);
            assert_eq!(wire["skill"], serde_json::to_value(skill).unwrap());
            let checked: TurnRequest = serde_json::from_value(wire).unwrap();
            checked.validate().unwrap();
            assert_eq!(checked.attachment_bytes(), attachment.as_bytes());
        }
        (
            TurnOutcome::Blocked {
                reason,
                pin_ids,
                required_bytes,
                attachment_budget_bytes,
                omissions,
            },
            Expected::Blocked {
                reason: expected_reason,
                pin_ids: expected_pins,
                required_bytes: expected_size,
                budget,
                omissions: expected_omissions,
            },
        ) => {
            assert_eq!(reason, expected_reason, "{}", case.name);
            assert_eq!(
                *pin_ids,
                expected_pins.iter().copied().map(id).collect::<Vec<_>>()
            );
            assert_eq!(required_bytes, expected_size);
            assert_eq!(attachment_budget_bytes, budget);
            assert_omissions(omissions, expected_omissions);
        }
        _ => panic!("unexpected preparation disposition for {}", case.name),
    }
    result
}

fn assert_race(base: &QualifiedOrigin, race: &Race) -> Value {
    let mut original = empty_draft();
    original
        .evidence
        .push(item(base.clone(), race.viewed_text.clone()));
    let visible_revision = original.revision;
    let mut newer = original.clone();
    newer.revision = id(41);
    newer.evidence[0]
        .original_text
        .clone_from(&race.refreshed_text);
    let active = Mutex::new(Arc::new(original));
    let (captured_tx, captured_rx) = mpsc::sync_channel(1);
    let (refresh_tx, refresh_rx) = mpsc::sync_channel(1);
    let frozen = thread::scope(|threads| {
        let active_ref = &active;
        let worker = threads.spawn(move || {
            let snapshot = Arc::clone(&active_ref.lock().unwrap());
            captured_tx.send(()).unwrap();
            refresh_rx.recv_timeout(DEADLINE).unwrap();
            freeze_turn(&snapshot, visible_revision, id(91))
        });
        captured_rx.recv_timeout(DEADLINE).unwrap();
        *active.lock().unwrap() = Arc::new(newer);
        refresh_tx.send(()).unwrap();
        worker.join().unwrap()
    });
    let TurnOutcome::Ready { request, receipt } = &frozen.outcome else {
        panic!("captured turn changed during refresh");
    };
    let preview = request.attachment_bytes();
    let host_request: TurnRequest =
        serde_json::from_slice(&serde_json::to_vec(request).unwrap()).unwrap();
    host_request.validate().unwrap();
    // Model an adapter extracting and writing the exact inner attachment.
    let mut released = Vec::new();
    std::io::Write::write_all(&mut released, host_request.attachment_bytes()).unwrap();
    assert_eq!(released, race.expected_attachment.as_bytes());
    assert_eq!(preview, released.as_slice());
    assert_eq!(receipt.packet_sha256, race.expected_attachment_sha256);
    assert_eq!(host_request.packet_sha256(), receipt.packet_sha256);

    let live = active.into_inner().unwrap();
    let stale = freeze_turn(&live, visible_revision, id(92));
    assert!(
        matches!(stale.outcome, TurnOutcome::Blocked { reason, .. } if reason == race.stale_reason)
    );
    let next = freeze_turn(&live, live.revision, id(93));
    let TurnOutcome::Ready { request, receipt } = &next.outcome else {
        panic!("next turn blocked");
    };
    assert_eq!(request.attachment_bytes(), race.next_attachment.as_bytes());
    assert_eq!(receipt.packet_sha256, race.next_attachment_sha256);
    json!({"captured": frozen, "stale": stale, "next": next})
}

#[test]
fn workbench_packet_vectors() {
    let fixtures: Fixtures = serde_json::from_str(FIXTURE).unwrap();
    assert_eq!(fixtures.schema, "airk.workbench.packet-semantic-cases/1");
    assert_eq!(fixtures.cases.len(), 11);
    let cases: Vec<_> = fixtures
        .cases
        .iter()
        .map(|case| {
            json!({
                "name": case.name, "result": assert_case(case, &fixtures.origin),
            })
        })
        .collect();
    let race = assert_race(&fixtures.origin, &fixtures.race);
    if let Some(path) = std::env::var_os("AIRK_WORKBENCH_PACKET_CASES_OUTPUT") {
        let emitted = serde_json::to_string_pretty(&json!({
            "schema": fixtures.schema, "cases": cases, "race": race,
        }))
        .unwrap();
        std::fs::write(path, emitted + "\n").unwrap();
    }
}

#[test]
fn workbench_packet_schema() {
    let schema = schema_document();
    if let Some(path) = std::env::var_os("AIRK_WORKBENCH_PACKET_SCHEMA_OUTPUT") {
        std::fs::write(path, serde_json::to_string_pretty(&schema).unwrap() + "\n").unwrap();
    } else {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packages/contracts-gen/workbench_packet.schema.json");
        let existing: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(schema, existing);
    }
}

#[test]
fn screen_context_uses_the_existing_wire_budget_redaction_and_scope() {
    let mut draft = empty_draft();
    let scope = draft.read_scope_id;
    let valid = json!({
        "id":id(2), "origin":{"screen_context":{"operation":"session_map","read_scope_id":scope}},
        "lines":null, "original_text":"é\r\nsession structure", "edit":{"trim":{"start":4,"end":21}},
        "pinned":false, "removed":false,
    });
    let item: EvidenceDraft = serde_json::from_value(valid.clone()).unwrap();
    draft.evidence.push(item.clone());
    let TurnOutcome::Ready { request, receipt } =
        freeze_turn(&draft, draft.revision, id(3)).outcome
    else {
        panic!("screen attachment refused")
    };
    let bytes = request.attachment_bytes();
    let attached: Value = serde_json::from_slice(bytes).unwrap();
    assert_eq!(receipt.attachment_budget_bytes, 4096);
    assert_eq!(receipt.attachment_bytes as usize, bytes.len());
    assert_eq!(
        attached["items"][0],
        json!({
            "origin":valid["origin"], "lines":null, "state":"trimmed", "text":"session structure"
        })
    );
    request
        .validate_with_origins(|_| panic!("screen claimed an indexed source"))
        .unwrap();

    // Rehash an otherwise canonical frozen attachment with a different item scope.
    // The receiver must refuse even if the surrounding request has the live scope.
    use sha2::Digest;
    let wrong = Sha256Digest::from_bytes([23; 32]);
    let changed = std::str::from_utf8(bytes)
        .unwrap()
        .replace(&scope.to_string(), &wrong.to_string());
    let mut forged = serde_json::to_value(request).unwrap();
    forged["attachment_utf8"] = json!(changed);
    forged["packet_sha256"] = json!(Sha256Digest::from_bytes(
        sha2::Sha256::digest(changed.as_bytes()).into()
    ));
    let forged: TurnRequest = serde_json::from_value(forged).unwrap();
    assert_eq!(forged.read_scope_id(), scope);
    assert!(
        forged
            .validate()
            .unwrap_err()
            .to_string()
            .contains("screen-context scope")
    );

    let mut stale = valid.clone();
    stale["origin"]["screen_context"]["read_scope_id"] = json!(Sha256Digest::from_bytes([23; 32]));
    draft.evidence[0] = serde_json::from_value(stale).unwrap();
    assert!(matches!(
        freeze_turn(&draft, draft.revision, id(3)).outcome,
        TurnOutcome::Blocked {
            reason: BlockReason::InvalidDraft,
            ..
        }
    ));

    let mut invalid_operation = valid.clone();
    invalid_operation["origin"]["screen_context"]["operation"] = json!("execute");
    assert!(serde_json::from_value::<EvidenceDraft>(invalid_operation).is_err());
    let mut extra_origin = valid.clone();
    extra_origin["origin"]["screen_context"]["path"] = json!("unknown");
    assert!(serde_json::from_value::<EvidenceDraft>(extra_origin).is_err());

    let mut removed = item.clone();
    removed.removed = true;
    let mut secret = item.clone();
    secret.id = id(4);
    secret.original_text = "api_key = private-example".into();
    secret.edit = EvidenceEdit::Original;
    let mut over_budget = item;
    over_budget.id = id(5);
    over_budget.original_text = "x".repeat(4096);
    over_budget.edit = EvidenceEdit::Original;
    draft.evidence = vec![removed, secret, over_budget];
    let TurnOutcome::Ready { request, receipt } =
        freeze_turn(&draft, draft.revision, id(3)).outcome
    else {
        panic!("ordinary omission policy refused the draft")
    };
    assert!(request.attachment_bytes().is_empty());
    assert_eq!(
        receipt
            .omissions
            .iter()
            .map(|item| item.reason)
            .collect::<Vec<_>>(),
        vec![
            OmissionReason::UserRemoved,
            OmissionReason::SecretRedaction,
            OmissionReason::Budget
        ]
    );
}

fn valid_request_wire() -> Value {
    let fixture: Fixtures = serde_json::from_str(FIXTURE).unwrap();
    let case = &fixture.cases[0];
    assert_eq!(case.name, "unicode_and_line_boundaries");
    let result = assert_case(case, &fixture.origin);
    let TurnOutcome::Ready { request, .. } = result.outcome else {
        panic!("canonical request fixture blocked");
    };
    serde_json::to_value(request).unwrap()
}

fn set_attachment_with_digest(wire: &mut Value, attachment: String) {
    use sha2::{Digest, Sha256};

    wire["packet_sha256"] = json!(format!("{:x}", Sha256::digest(attachment.as_bytes())));
    wire["attachment_utf8"] = json!(attachment);
}

fn assert_validation_refusal(wire: Value, expected: &str) {
    let request: TurnRequest = serde_json::from_value(wire).unwrap();
    assert_eq!(request.validate().unwrap_err().to_string(), expected);
}

#[test]
fn workbench_packet_validate_rejects_untrusted_wire() {
    let valid = valid_request_wire();
    let attachment = valid["attachment_utf8"].as_str().unwrap();

    let mut wrong_digest = valid.clone();
    wrong_digest["packet_sha256"] = json!("00".repeat(32));
    assert_validation_refusal(
        wrong_digest,
        "invalid Workbench attachment length, capture or hash",
    );

    let mut injected = valid.clone();
    let secret = attachment.replacen("line one", "WORKBENCH_API_KEY=fixture", 1);
    assert_ne!(secret, attachment);
    set_attachment_with_digest(&mut injected, secret);
    assert_validation_refusal(injected, "invalid Workbench attachment evidence");

    let mut unchecked = valid.clone();
    unchecked["context_enabled"] = json!(false);
    assert_validation_refusal(
        unchecked,
        "invalid Workbench attachment length, capture or hash",
    );

    for budget in [4095, 32769] {
        let mut bad_budget = valid.clone();
        bad_budget["attachment_budget_bytes"] = json!(budget);
        assert_validation_refusal(bad_budget, "invalid Workbench turn sections");
    }
}

#[test]
fn workbench_packet_validate_rejects_noncanonical_attachment_bytes() {
    let valid = valid_request_wire();
    let attachment = valid["attachment_utf8"].as_str().unwrap();
    let parsed: Value = serde_json::from_str(attachment).unwrap();
    let reordered = format!(
        r#"{{"items":{},"schema":"airk.workbench.attachment/1"}}"#,
        serde_json::to_string(&parsed["items"]).unwrap()
    );
    for noncanonical in [
        format!(" {attachment}"),
        attachment.replace("Résumé", r"R\u00e9sum\u00e9"),
        reordered,
    ] {
        assert_ne!(noncanonical, attachment);
        assert_eq!(
            serde_json::from_str::<Value>(&noncanonical).unwrap(),
            parsed
        );
        let mut wire = valid.clone();
        set_attachment_with_digest(&mut wire, noncanonical);
        assert_validation_refusal(wire, "Workbench attachment is not canonical compact JSON");
    }
}

#[test]
fn workbench_packet_deserialization_requires_exact_fields() {
    let valid = valid_request_wire();
    assert!(valid["skill"].is_null());

    let mut missing_skill = valid.clone();
    assert!(
        missing_skill
            .as_object_mut()
            .unwrap()
            .remove("skill")
            .is_some()
    );
    assert!(matches!(
        serde_json::from_value::<TurnRequest>(missing_skill),
        Err(error) if error.to_string().contains("missing field") && error.to_string().contains("skill")
    ));

    let mut unknown_field = valid;
    unknown_field["unexpected"] = json!(true);
    assert!(matches!(
        serde_json::from_value::<TurnRequest>(unknown_field),
        Err(error) if error.to_string().contains("unknown field") && error.to_string().contains("unexpected")
    ));
}
