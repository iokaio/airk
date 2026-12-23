// SPDX-License-Identifier: Apache-2.0
//! The catalog is compared with the reviewed one, and each translation with a
//! native request that is written out here.
use super::*;
use crate::{identity::Incarnation, read_attempt::ReadClock};

const REVIEWED: &str = include_str!("../../../../fixtures/split/agents/agent_tools.json");

fn arguments(value: Value) -> Arguments {
    match value {
        Value::Object(arguments) => arguments,
        other => panic!("not an object: {other}"),
    }
}

fn translated(tool: &str, value: Value) -> Result<EvidenceReadRequest, Refused> {
    let attempt = ReadAttemptBudget {
        schema: 1,
        request_id: Incarnation::from_bytes([10; 16]),
        clock: ReadClock::UnixMonotonic,
        expires_monotonic_ns: 9,
        remaining_ns: 9,
        native_retry_expires_monotonic_ns: None,
    };
    request(tool, arguments(value), ClientFamily::Unknown, attempt)
}

/// The refusal of a call, which must say nothing beside its code and text.
fn refusal(tool: &str, value: Value) -> (String, String) {
    let error = match translated(tool, value.clone()) {
        Ok(_) => panic!("{tool} accepted {value}"),
        Err(error) => *error,
    };
    assert!(!error.retryable && error.retry_after_ms.is_none());
    assert!(error.details.is_none() && error.context.is_none());
    (error.code, error.message)
}

#[test]
fn the_catalog_is_the_reviewed_one() {
    let reviewed: Value = serde_json::from_str(REVIEWED).unwrap();
    let reviewed = reviewed["tools"].as_array().unwrap();
    for (tool, expected) in catalog().iter().zip(reviewed) {
        assert_eq!(tool, expected, "{}", expected["name"]);
    }
    assert_eq!(catalog().len(), reviewed.len());
    // Every byte of the catalog is in the context of every agent.
    let bytes = serde_json::to_vec(catalog()).unwrap().len();
    assert!(bytes <= 10 * 1024, "{bytes}");
}

/// Refresh, installation, changes, jobs, agent control and private paths have
/// no tool and no argument.
#[test]
fn the_catalog_only_reads_and_offers_no_selection_of_its_own() {
    let names: Vec<_> = names().collect();
    assert_eq!(
        names,
        [
            "project_overview",
            "search",
            "read_source",
            "map_change",
            "related_code",
            "airk_help"
        ]
    );
    for tool in catalog() {
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        for argument in properties(tool).keys() {
            for word in [
                "index",
                "group",
                "scope",
                "workspace",
                "audience",
                "context",
                "refresh",
                "profile",
            ] {
                assert!(!argument.contains(word), "{} {argument}", tool["name"]);
            }
        }
    }
}

#[test]
fn a_call_becomes_exactly_the_written_native_request() {
    for (tool, given, locations, operation, max_bytes) in [
        (
            "project_overview",
            json!({}),
            json!({}),
            json!({"op":"overview","input":{"brief":false,"limit":8}}),
            16_384,
        ),
        (
            "project_overview",
            json!({"focus":"tests","at":"Payments:api/src","brief":true,"max_bytes":65_536}),
            json!({}),
            json!({"op":"overview","input":{"focus":"tests","brief":true,"limit":8,
                "active_path":{"folder":"Payments","path":"api/src"}}}),
            65_536,
        ),
        (
            "search",
            json!({"query":"payout id","match":"phrase","kind":"definition","type":["code"],
                "exclude_type":["tests"],"language":["rust"],"ext":[".rs"],"exclude_ext":[".md"],
                "sort":"code_first","limit":3,"detail":true,
                "path":["api","Ledger:src"],"repo":["services/pay"],"exclude_path":["api/old"]}),
            json!({"include":[
                {"mode":"subtree","at":{"path":"api"}},
                {"mode":"subtree","at":{"folder":"Ledger","path":"src"}},
                {"mode":"repository","at":{"path":"services/pay"}}],
                "exclude":[{"path":"api/old"}]}),
            json!({"op":"search","input":{"query":"payout id","match":"phrase",
                "kind":"definition","order":"code_first","limit":3,"detail":true,
                "filters":{"categories":["code"],"exclude_categories":["tests"],
                    "languages":["rust"],"extensions":[".rs"],"exclude_extensions":[".md"]}}}),
            16_384,
        ),
        (
            "map_change",
            json!({"change":"retire the ledger field","focus":"tests","type":["code"],
                "exclude_type":["tests"],"language":["rust"],"ext":[".rs"],"exclude_ext":[".md"],
                "sort":"code_first","limit":3,"detail":true,"path":["api"]}),
            json!({"include":[{"mode":"subtree","at":{"path":"api"}}]}),
            json!({"op":"map","input":{"subject":{"kind":"change","change":"retire the ledger field"},
                "focus":"tests","order":"code_first","limit":3,
                "filters":{"categories":["code"],"exclude_categories":["tests"],
                    "languages":["rust"],"extensions":[".rs"],"exclude_extensions":[".md"]}}}),
            16_384,
        ),
        (
            "related_code",
            json!({"target":"api/lib.rs:8","focus":"callers"}),
            json!({}),
            json!({"op":"map","input":{"subject":{"kind":"target","target":"api/lib.rs:8"},
                "focus":"callers"}}),
            16_384,
        ),
        (
            "read_source",
            json!({"path":"Payments:api/lib.rs","lines":"81:97"}),
            json!({}),
            json!({"op":"read","input":{"folder":"Payments","path":"api/lib.rs",
                "lines":{"start":81,"end":97}}}),
            16_384,
        ),
        (
            "read_source",
            json!({"path":"Payments.xlsx","sheet":"July","range":"B18:D18","column":"Amount",
                "detail":true}),
            json!({}),
            json!({"op":"read","input":{"path":"Payments.xlsx","sheet":"July",
                "range":"B18:D18","header":"Amount","detail":true}}),
            16_384,
        ),
    ] {
        let expected: EvidenceReadRequest = serde_json::from_value(json!({
            "base": {"kind":"named","name":"selection"},
            "locations": locations,
            "operation": operation,
            "limits": {"max_bytes": max_bytes},
            "usage_client": "unknown",
            "read_attempt": {"schema":1,"request_id":"0a".repeat(16),"clock":"unix_monotonic",
                "expires_monotonic_ns":9,"remaining_ns":9},
        }))
        .unwrap();
        assert_eq!(
            serde_json::to_value(translated(tool, given.clone()).unwrap()).unwrap(),
            serde_json::to_value(expected).unwrap(),
            "{tool} {given}"
        );
    }
}

/// The published arguments are the accepted ones. Each has a value here that
/// changes the native request, so none is published and then ignored; any
/// other name is refused.
#[test]
fn every_published_argument_is_accepted_and_used() {
    for (tool, needed, values) in [
        (
            "project_overview",
            json!({}),
            json!({"brief":true,"focus":"tests","component":"api","at":"api/src","path":["api"],
                "repo":["api"],"exclude_path":["api"],"continuation":"p_1","max_bytes":20_000}),
        ),
        (
            "search",
            json!({"query":"x"}),
            json!({"query":"y","match":"phrase","kind":"definition","type":["code"],
                "exclude_type":["tests"],"language":["rust"],"ext":[".rs"],"exclude_ext":[".md"],
                "sort":"code_first","limit":3,"detail":true,"path":["api"],"repo":["api"],
                "exclude_path":["api"],"continuation":"p_1","max_bytes":20_000}),
        ),
        (
            "read_source",
            json!({"path":"a"}),
            json!({"path":"b","lines":"2:3","section":"Scope","slide":2,"block":2,"table":2,
                "row":[{"table":2},{"table":2,"row":3}],"sheet":"July",
                "range":[{"sheet":"July"},{"sheet":"July","range":"B18:D18"}],
                "column":[{"sheet":"July"},{"sheet":"July","column":"Amount"}],
                "phrase":"net total","detail":true,"continuation":"p_1","max_bytes":20_000}),
        ),
    ] {
        let values = values.as_object().unwrap();
        assert_eq!(
            values.keys().collect::<Vec<_>>(),
            properties(definition(tool).unwrap())
                .keys()
                .filter(|name| !matches!(name.as_str(), "ref" | "expr"))
                .collect::<Vec<_>>(),
            "{tool}"
        );
        let native = |added: &[&Value]| {
            let mut given = needed.clone();
            for added in added {
                let given = given.as_object_mut().unwrap();
                given.extend(added.as_object().unwrap().clone());
            }
            serde_json::to_value(
                translated(tool, given.clone())
                    .unwrap_or_else(|error| panic!("{given}: {error:?}")),
            )
            .unwrap()
        };
        for (name, value) in values {
            // A place inside another comes with the call that lacks only it.
            let (without, with) = match value.as_array().map(Vec::as_slice) {
                Some([without, with]) => (without.clone(), with.clone()),
                _ => (json!({}), json!({(name): value})),
            };
            assert_ne!(native(&[&without]), native(&[&with]), "{tool} {name}");
        }
    }
}

#[test]
fn a_reference_and_a_map_subject_are_validated_before_selection() {
    use crate::{DocumentLocation, evidence_reference::EvidenceReference};
    let reference = EvidenceReference {
        at: serde_json::from_value(json!({
            "index_id":"idx_01010101010101010101010101010101",
            "source_root_id":"src_02020202020202020202020202020202",
            "path":"example.rs"
        }))
        .unwrap(),
        content_hash: crate::identity::Sha256Digest::from_bytes([3; 32]),
        location: DocumentLocation::Lines { start: 3, end: 5 },
        cells: None,
    }
    .token()
    .unwrap();
    let native = translated(READ_SOURCE, json!({"ref": reference})).unwrap();
    let EvidenceOperation::Read(input) = native.operation else {
        panic!("a citation must use the native passage operation");
    };
    assert!(input.path.is_none() && input.lines.is_none());
    assert_eq!(input.reference.as_deref(), Some(reference.as_str()));
    for (tool, input, code) in [
        (READ_SOURCE, json!({"ref": "damaged"}), "reference_invalid"),
        (
            READ_SOURCE,
            json!({"ref": reference, "lines":"1:2"}),
            "invalid_arguments",
        ),
        (
            READ_SOURCE,
            json!({"ref": reference, "path":"example.rs"}),
            "invalid_arguments",
        ),
        (
            MAP_CHANGE,
            json!({"target":"x","change":"remove x"}),
            "invalid_arguments",
        ),
        (
            MAP_CHANGE,
            json!({"target":"x","detail":"true"}),
            "invalid_arguments",
        ),
        (RELATED_CODE, json!({"target":"x"}), "invalid_arguments"),
        (
            RELATED_CODE,
            json!({"target":"x","focus":null}),
            "invalid_arguments",
        ),
    ] {
        assert_eq!(refusal(tool, input).0, code);
    }
}

/// No argument can carry a base, a read context, a refresh or another tool.
#[test]
fn a_call_never_sets_what_the_service_decides() {
    let request = translated("search", json!({"query":"x","continuation":"p_1"})).unwrap();
    assert_eq!(request.continuation.as_deref(), Some("p_1"));
    assert!(request.context.is_none() && request.refresh.is_empty());
    assert!(request.limits.time_ms.is_none());
    for name in [
        "base",
        "context",
        "refresh",
        "index_ids",
        "workspace",
        "scope",
    ] {
        let (code, message) = refusal("search", json!({"query":"x", (name):"y"}));
        assert_eq!(code, "invalid_arguments");
        assert_eq!(
            message,
            format!(
                "unknown argument `{name}`. search takes continuation, detail, exclude_ext, exclude_path, exclude_type, expr, ext, kind, language, limit, match, max_bytes, path, query, repo, sort, type."
            )
        );
    }
    assert_eq!(
        translated("airk_help", json!({})).unwrap_err().code,
        "scoped_read_unavailable"
    );
}

#[test]
fn a_refusal_names_the_argument_and_never_its_value() {
    const SECRET: &str = "secret-folder";
    for (tool, given, code, message) in [
        (
            "search",
            json!({}),
            "invalid_arguments",
            "argument `query` is missing or not valid. It takes text of 1 to 512 bytes.",
        ),
        (
            "search",
            json!({"query":SECRET,"match":SECRET}),
            "invalid_arguments",
            "argument `match` is missing or not valid. It takes one of terms, phrase, exact.",
        ),
        (
            "search",
            json!({"query":"x","limit":33}),
            "invalid_arguments",
            "argument `limit` is missing or not valid. It takes a whole number from 1 to 32.",
        ),
        (
            "search",
            json!({"query":"x","limit":null}),
            "invalid_arguments",
            "argument `limit` is missing or not valid. It takes a whole number from 1 to 32.",
        ),
        (
            "search",
            json!({"query":"x","max_bytes":65_537}),
            "invalid_arguments",
            "argument `max_bytes` is missing or not valid. It takes a whole number from 16384 to 65536.",
        ),
        (
            "search",
            json!({"query":"x","detail":SECRET}),
            "invalid_arguments",
            "argument `detail` is missing or not valid. It takes true or false.",
        ),
        (
            "search",
            json!({"query":"x","path":["secret-folder/../x"]}),
            "location_malformed",
            "argument `path` is not PATH or FOLDER:PATH. Use the indexed path, relative to its folder, with / between parts and . for the folder itself.",
        ),
        (
            "search",
            json!({"query":"x","path":["secret-folder","secret-folder"]}),
            "location_malformed",
            "path names a place twice, or more than 128 places.",
        ),
        (
            "read_source",
            json!({"path":"secret-folder","lines":"9:1"}),
            "invalid_arguments",
            "argument `lines` is missing or not valid. It takes text: START:END, such as 81:97. Default 1:200. At most 2000 lines. Not with a document place.",
        ),
        (
            "read_source",
            json!({"path":"secret-folder","lines":"1:9","slide":2}),
            "invalid_arguments",
            "`lines`, `slide` is no valid place in one file. Give `lines` alone, or one of `section`, `slide`, `block`, `table` and `sheet`; `row` needs `table` or `sheet`; `range` and `column` need `sheet`.",
        ),
        (
            "project_overview",
            json!({"component":SECRET,"at":SECRET}),
            "invalid_arguments",
            "`component` and `at` cannot be used together.",
        ),
    ] {
        let refused = refusal(tool, given.clone());
        assert_eq!(refused, (code.into(), message.into()), "{tool} {given}");
        assert!(!refused.1.contains(SECRET));
    }
    // An unknown argument may itself be a private text.
    let (_, message) = refusal("search", json!({"query":"x","C:\\secret-folder\\x":1}));
    assert!(
        message.starts_with("unknown argument ``. search takes"),
        "{message}"
    );
}

#[test]
fn a_search_expression_produces_the_same_native_request_and_digest() {
    let common = json!({
        "sort": "code_first", "limit": 3, "detail": true, "max_bytes": 32_768,
        "path": ["api", "Ledger:src"], "repo": ["services/pay"], "exclude_path": ["api/old"]
    });
    let mut plain = common.clone();
    plain.as_object_mut().unwrap().extend(arguments(json!({
        "query": "payout id", "match": "phrase", "kind": "definition", "type": ["code"],
        "exclude_type": ["tests"], "language": ["rust"], "ext": [".rs", ".ts"],
        "exclude_ext": [".md"]
    })));
    let mut expression = common;
    expression["expr"] = json!(
        "'payout id' kind:definition type:code NOT type:tests language:rust ext:.rs ext:.ts NOT ext:.md"
    );
    let plain = translated(SEARCH, plain).unwrap();
    let expression = translated(SEARCH, expression).unwrap();
    assert_eq!(
        serde_json::to_value(&expression).unwrap(),
        serde_json::to_value(&plain).unwrap()
    );
    let digest = |read: &EvidenceReadRequest| {
        crate::read_continuation::request_digest(
            &read.base,
            &read.locations,
            &read.operation,
            &read.check().unwrap(),
        )
        .unwrap()
    };
    assert_eq!(digest(&expression), digest(&plain));
}

#[test]
fn a_search_expression_refuses_mixed_and_rejected_input_without_echoing_it() {
    for field in [
        "query",
        "match",
        "kind",
        "type",
        "exclude_type",
        "language",
        "ext",
        "exclude_ext",
    ] {
        let mut given = json!({"expr":"private-sentinel"});
        given[field] = Value::Null;
        assert_eq!(
            refusal(SEARCH, given),
            (
                "invalid_arguments".into(),
                format!("Give `{field}` or `expr`, never both.")
            )
        );
    }
    for expr in [Value::Null, json!(false)] {
        assert_eq!(
            refusal(SEARCH, json!({"expr":expr})),
            (
                "invalid_arguments".into(),
                "argument `expr` is missing or not valid. It takes text of 1 to 512 bytes.".into()
            )
        );
    }
    assert_eq!(
        refusal(SEARCH, json!({"expr":"'private-é' not type:tests"})),
        (
            "invalid_arguments".into(),
            "Bytes [13, 16): Use uppercase NOT to exclude a category or file extension.".into()
        )
    );
}

#[test]
fn an_unknown_tool_is_refused_with_the_names_of_the_catalog() {
    for tool in ["", "SEARCH", "airk_search", "find_code", "list_scopes"] {
        let (code, message) = refusal(tool, json!({"query":"x"}));
        assert_eq!(code, "unknown_tool");
        assert_eq!(
            message,
            "AIRK has these tools: project_overview, search, read_source, map_change, related_code, airk_help."
        );
    }
}

/// A bundled guide can only call tools served by this build.
#[test]
fn the_catalog_serves_the_tools_that_the_guides_name() {
    let named = crate::skill_catalog::catalog()
        .skills
        .iter()
        .flat_map(|skill| skill.requirements.tools.iter().map(String::as_str))
        .collect::<std::collections::BTreeSet<_>>();
    let served = names().collect::<std::collections::BTreeSet<_>>();
    let missing: Vec<_> = named.difference(&served).copied().collect();
    assert!(
        missing.is_empty(),
        "guides name unavailable tools: {missing:?}"
    );
}

/// The protocol-3 frames of `agent_tool`, byte for byte. A remote console and
/// a session relay refuse the method, so only a direct connection carries it.
#[test]
fn a_call_over_the_pipe_keeps_its_written_bytes() -> anyhow::Result<()> {
    use crate::service::{ControlMethod, ControlRequest};
    const ATTEMPT: &str = r#""read_attempt":{"schema":1,"request_id":"0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a","clock":"unix_monotonic","expires_monotonic_ns":9,"remaining_ns":9}"#;
    for (members, scope, workspace) in [
        (r#""scope":"group:Payouts","#, Some("group:Payouts"), None),
        (
            r#""workspace":"/work/payments","#,
            None,
            Some("/work/payments"),
        ),
        ("", None, None),
    ] {
        let text = format!(
            r#"{{"protocol":3,"method":{{"agent_tool":{{"name":"search","arguments":{{"limit":2,"query":"payout"}},{members}"usage_client":"claude_code",{ATTEMPT}}}}}}}"#
        );
        let request: ControlRequest = serde_json::from_str(&text)?;
        assert_eq!(serde_json::to_string(&request)?, text);
        assert_eq!(request.method.request_frame_budget(), 128 * 1024);
        assert_eq!(request.method.response_frame_budget(), 4 * 1024 * 1024);
        assert_eq!(
            request.method.metadata_relay_refusal(),
            Some("console_method_not_reviewed")
        );
        let ControlMethod::AgentTool {
            name,
            arguments,
            scope: named,
            workspace: folder,
            usage_client,
            ..
        } = request.method
        else {
            anyhow::bail!("an agent call")
        };
        assert_eq!(name, "search");
        assert_eq!(usage_client, ClientFamily::ClaudeCode);
        assert_eq!(
            Value::Object(arguments),
            json!({"query":"payout","limit":2})
        );
        assert_eq!((named.as_deref(), folder.as_deref()), (scope, workspace));
    }
    // It has no field that names an audience or a base, and it names its client
    // as one of the known programs.
    for member in [
        r#""usage_client":"cli","audience":"owner","#,
        r#""usage_client":"cli","base":{"kind":"named","name":"x"},"#,
        r#""usage_client":"cli","selection":"admin","#,
        r#""usage_client":"C:/private/agent.exe","#,
        "",
    ] {
        let text = format!(
            r#"{{"protocol":3,"method":{{"agent_tool":{{"name":"search","arguments":{{}},{member}{ATTEMPT}}}}}}}"#
        );
        assert!(
            serde_json::from_str::<ControlRequest>(&text).is_err(),
            "{member}"
        );
    }
    Ok(())
}
