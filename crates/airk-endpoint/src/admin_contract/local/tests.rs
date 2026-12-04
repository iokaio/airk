// SPDX-License-Identifier: Apache-2.0
//! Hand-authored expectations for decisions 20 and 21.
use super::*;
use serde_json::{Value, json};
use std::{fs, path::Path};

const PROJECT: &str = "prj_01010101010101010101010101010101";
const INDEX: &str = "idx_02020202020202020202020202020202";
const RECORD: &str = "03030303030303030303030303030303";

fn document() -> Value {
    let details = format!("/admin/api/v1/spaces/{PROJECT}/call/workbench.record.details");
    let event_path = format!("/admin/api/v1/spaces/{PROJECT}/events");
    let shell = format!("/admin/spaces/{PROJECT}/workbench/search");
    let valid_body = json!({"index_id":INDEX,"ref":{"class":"decision","id":RECORD}});
    json!({
        "schema":"airk.admin.local-admission-cases/1",
        "routes":[
            ["/admin", "picker"],
            ["/admin/", "picker"],
            ["/admin/spaces/service/manage/index-library", "service_shell"],
            ["/admin/spaces/service/manage/records", "service_shell"],
            ["/admin/spaces/service/manage/scoring", "service_shell"],
            [format!("/admin/spaces/{PROJECT}/manage/records"), "missing"],
            [format!("/admin/spaces/{PROJECT}/manage/scoring"), "missing"],
            ["/admin/spaces/service/workbench/search", "missing"],
            [shell, "workbench_shell"],
            [format!("/admin/spaces/{PROJECT}/manage/activity"), "project_shell"],
            [format!("/admin/spaces/{PROJECT}/workbench/records/{RECORD}"), "workbench_shell"],
            [format!("/admin/spaces/{PROJECT}/workbench/records/{}", "0".repeat(32)), "missing"],
            [format!("/admin/spaces/{PROJECT}/manage/search/extra"), "missing"],
            ["/admin/spaces/prj_ABC/workbench/search", "missing"],
            [format!("{shell}?path=x"), "missing"],
            [format!("{shell}/%2e%2e"), "missing"],
            ["/admin/assets/app.a.js", "asset"],
            ["/admin/api/v1/call/project.describe", "service_call"],
            ["/admin/api/v1/call/workbench.record.details", "missing"],
            [details, "project_call"],
            ["/admin/api/v1/events", "service_events"],
            [event_path, "project_events"],
            ["/admin/launch", "missing"],
            ["/admin/api/v1/session", "missing"],
            ["/admin/api/v1/session/logout", "missing"],
            ["/admin/api/v1/workbench/bootstrap", "missing"],
            ["/admin/api/v1/workbench/renew", "missing"]
        ],
        "admission":[
            ["GET",shell,["127.0.0.1:1234"],[],"same_user",true,true,1234,"accepted"],
            ["GET","/admin/assets/app.a.js",["localhost:1234"],["http://localhost:1234"],"same_user",true,true,1234,"accepted"],
            ["GET","/admin/",["localhost"],["http://localhost"],"same_user",true,true,80,"accepted"],
            ["GET","/admin/",["localhost:80"],["http://localhost:80"],"same_user",true,true,80,"admin_origin_refused"],
            ["GET",shell,["localhost:1234"],[],"unavailable",true,true,1234,"admin_peer_refused"],
            ["GET",shell,["127.0.0.1:1234"],[],"other_user",true,true,1234,"admin_peer_refused"],
            ["GET","/admin/",["localhost:1234"],[],"same_user",false,true,1234,"admin_host_refused"],
            ["GET","/admin/",["localhost:1234"],[],"same_user",true,false,1234,"admin_host_refused"],
            ["GET","/admin/",["localhost.:1234"],[],"same_user",true,true,1234,"admin_host_refused"],
            ["GET","/admin/",["localhost.attacker:1234"],[],"same_user",true,true,1234,"admin_host_refused"],
            ["GET","/admin/",["localhost:1235"],[],"same_user",true,true,1234,"admin_host_refused"],
            ["GET","/admin/",["localhost:1234","localhost:1234"],[],"same_user",true,true,1234,"admin_host_refused"],
            ["GET","/admin/",["localhost:1234"],["null"],"same_user",true,true,1234,"admin_origin_refused"],
            ["POST","/admin/api/v1/events",["127.0.0.1:1234"],["http://127.0.0.1:1234"],"same_user",true,true,1234,"accepted"],
            ["POST",event_path,["localhost:1234"],["http://localhost:1234"],"same_user",true,true,1234,"accepted"],
            ["POST",details,["localhost:1234"],["http://localhost:1234"],"same_user",true,true,1234,"accepted"],
            ["POST",details,["localhost:1234"],["http://127.0.0.1:1234"],"same_user",true,true,1234,"admin_origin_refused"],
            ["POST",details,["localhost:1234"],["https://localhost:1234"],"same_user",true,true,1234,"admin_origin_refused"],
            ["POST",details,["localhost:1234"],[],"same_user",true,true,1234,"admin_origin_refused"],
            ["POST",details,["localhost:1234"],["http://localhost:1234","http://localhost:1234"],"same_user",true,true,1234,"admin_origin_refused"],
            ["POST",details,["localhost:1234"],["http://localhost:1234, http://localhost:1234"],"same_user",true,true,1234,"admin_origin_refused"],
            ["POST",details,["localhost:1234"],["http://localhost:1234"],"unavailable",true,true,1234,"admin_peer_refused"],
            ["GET",details,["localhost:1234"],[],"same_user",true,true,1234,"admin_method_not_allowed"],
            ["OPTIONS",details,["localhost:1234"],["http://elsewhere"],"same_user",true,true,1234,"admin_preflight_refused"]
        ],
        "events":[
            ["service", {}, "management"],
            ["project", {}, "management"],
            ["project", {"workbench":{"scope":{"kind":"turn","conversation_id":RECORD,"click_id":RECORD}}}, "workbench"],
            ["service", {"workbench":{"scope":{"kind":"turn","conversation_id":RECORD,"click_id":RECORD}}}, "malformed"],
            ["project", {"workbench":{"scope":{"kind":"turn","conversation_id":RECORD,"click_id":RECORD},"cursor":RECORD,"start_at":"current"}}, "malformed"]
        ],
        "valid_detail":valid_body,
        "invalid_detail":[
            [INDEX,{"class":"decision","id":RECORD}],
            {"index_id":INDEX,"ref":["decision",RECORD]},
            {"index_id":INDEX,"ref":[{"class":"decision","id":RECORD}]},
            {"index_id":INDEX,"ref":{"class":"decision","id":RECORD},"caller":"owner"},
            {"index_id":INDEX,"ref":{"class":"decision","id":RECORD},"cursor":"extra"},
            {"index_id":INDEX,"ref":{"class":"decision","id":RECORD},"view":"trace"},
            {"index_id":INDEX,"ref":{"class":"decision","id":"0".repeat(32)}}
        ],
    })
}

#[test]
fn local_trust_cases() {
    let expected = document();
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/split/i3/local_trust_cases.json");
    if std::env::var("AIRK_WRITE_LOCAL_TRUST_CASES").as_deref() == Ok("1") {
        fs::write(
            &file,
            format!("{}\n", serde_json::to_string_pretty(&expected).unwrap()),
        )
        .unwrap();
    }
    let actual: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    assert_eq!(actual, expected);

    for pair in actual["routes"].as_array().unwrap() {
        let target = pair[0].as_str().unwrap();
        let outcome = match route(target) {
            None => "missing",
            Some(LocalRoute::Picker) => "picker",
            Some(LocalRoute::Asset(_)) => "asset",
            Some(LocalRoute::Shell {
                space: Space::Service,
                ..
            }) => "service_shell",
            Some(LocalRoute::Shell {
                screen: Screen::Workbench,
                ..
            }) => "workbench_shell",
            Some(LocalRoute::Shell { .. }) => "project_shell",
            Some(LocalRoute::Call {
                space: Space::Service,
                ..
            }) => "service_call",
            Some(LocalRoute::Call { .. }) => "project_call",
            Some(LocalRoute::Events {
                space: Space::Service,
            }) => "service_events",
            Some(LocalRoute::Events { .. }) => "project_events",
        };
        assert_eq!(outcome, pair[1].as_str().unwrap(), "{target}");
    }

    for case in actual["admission"].as_array().unwrap() {
        let host: Vec<String> = serde_json::from_value(case[2].clone()).unwrap();
        let origin: Vec<String> = serde_json::from_value(case[3].clone()).unwrap();
        let request = LocalRequest {
            method: case[0].as_str().unwrap(),
            target: case[1].as_str().unwrap(),
            host: &host,
            origin: &origin,
            fetch_site: &[],
            request_header: &["1".into()],
            peer: serde_json::from_value(case[4].clone()).unwrap(),
            loopback_connection: case[5].as_bool().unwrap(),
            origin_form: case[6].as_bool().unwrap(),
            listener_port: case[7].as_u64().unwrap().try_into().unwrap(),
            content_type: &["application/json".into()],
            content_length: Some(32),
            upgrade: false,
        };
        let outcome = admit(&request).map_or_else(|code| json!(code), |_| json!("accepted"));
        assert_eq!(outcome, case[8], "{case}");
    }

    for case in actual["events"].as_array().unwrap() {
        let space = if case[0] == "service" {
            Space::Service
        } else {
            Space::Project(PROJECT.parse().unwrap())
        };
        let body = case[1].to_string();
        let outcome = match decode_events(space, body.as_bytes()) {
            Ok(AdminEventStreamRequest::Management(_)) => "management",
            Ok(AdminEventStreamRequest::Workbench(_)) => "workbench",
            Err(AdminCode::AdminMalformedRequest) => "malformed",
            Err(other) => panic!("unexpected refusal {other:?}"),
        };
        assert_eq!(outcome, case[2].as_str().unwrap(), "{case}");
    }

    let read = decode_record_details(actual["valid_detail"].to_string().as_bytes()).unwrap();
    assert_eq!(read.index_id.to_string(), INDEX);
    assert_eq!(read.into_read_work().view, Some(WorkView::Detail));
    for body in actual["invalid_detail"].as_array().unwrap() {
        assert_eq!(
            decode_record_details(body.to_string().as_bytes()),
            Err(AdminCode::AdminMalformedRequest)
        );
    }
}
