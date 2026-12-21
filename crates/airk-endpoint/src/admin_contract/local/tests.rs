// SPDX-License-Identifier: Apache-2.0
//! Browser addresses, admission and request bodies against hand-written cases.
use super::*;
use serde_json::{Value, json};

const CASES: &str = include_str!("../../../../../fixtures/split/i3/local_trust_cases.json");

fn cases() -> Value {
    serde_json::from_str(CASES).unwrap()
}

fn request<'a>(target: &'a str, host: &'a [String], origin: &'a [String]) -> LocalRequest<'a> {
    LocalRequest {
        target,
        origin_form: true,
        loopback_connection: true,
        listener_port: 1234,
        method: "POST",
        host,
        origin,
        fetch_site: &[],
        request_header: &[],
        content_type: &[],
        content_length: None,
        upgrade: false,
        peer: PeerProof::SameUser,
    }
}

#[test]
fn addresses_name_a_page_a_call_or_nothing() {
    for case in cases()["routes"].as_array().unwrap() {
        let target = case[0].as_str().unwrap();
        let found = match route(target.as_bytes()) {
            PathMatch::Route { route } => match route {
                Route::Page { page } => serde_json::to_value(page).unwrap(),
                Route::Retired => json!("retired"),
                Route::Asset { .. } => json!("asset"),
                Route::Call { .. } => json!("call"),
                Route::Events => json!("events"),
                Route::Opening => json!("opening"),
                Route::Logout => json!("logout"),
            },
            _ => json!("missing"),
        };
        assert_eq!(found, case[1], "{target}");
    }
}

#[test]
fn the_browser_page_list_is_the_reviewed_one() {
    let pages: Vec<Value> = BROWSER_PAGES
        .iter()
        .map(|row| json!([row.page, row.path]))
        .collect();
    assert_eq!(json!(pages), cases()["pages"]);
}

#[test]
fn admission_follows_the_reviewed_cases() {
    let one = ["1".to_owned()];
    let content_type = ["application/json".to_owned()];
    for case in cases()["admission"].as_array().unwrap() {
        let host: Vec<String> = serde_json::from_value(case[2].clone()).unwrap();
        let origin: Vec<String> = serde_json::from_value(case[3].clone()).unwrap();
        let request = LocalRequest {
            method: case[0].as_str().unwrap(),
            request_header: &one,
            peer: serde_json::from_value(case[4].clone()).unwrap(),
            loopback_connection: case[5].as_bool().unwrap(),
            origin_form: case[6].as_bool().unwrap(),
            listener_port: case[7].as_u64().unwrap().try_into().unwrap(),
            content_type: &content_type,
            content_length: Some(32),
            ..request(case[1].as_str().unwrap(), &host, &origin)
        };
        let outcome = admit(&request).map_or_else(|code| json!(code), |_| json!("accepted"));
        assert_eq!(outcome, case[8], "{case}");
    }
}

#[test]
fn each_call_refuses_a_body_past_its_own_limit() {
    let host = ["localhost:1234".to_owned()];
    let origin = ["http://localhost:1234".to_owned()];
    let one = ["1".to_owned()];
    let content_type = ["application/json".to_owned()];
    for case in cases()["body_limits"].as_array().unwrap() {
        let request = LocalRequest {
            request_header: &one,
            content_type: &content_type,
            content_length: case[1].as_u64(),
            ..request(case[0].as_str().unwrap(), &host, &origin)
        };
        let outcome = admit(&request).map_or_else(|code| json!(code), |_| json!("accepted"));
        assert_eq!(outcome, case[2], "{case}");
    }
}

#[test]
fn an_opening_request_is_one_closed_object() {
    let name = "0a".repeat(16);
    let decoded: OpeningRequest =
        decode_object(json!({ "open": name }).to_string().as_bytes()).unwrap();
    assert_eq!(decoded.open, name);
    for body in [
        json!([name]).to_string(),
        json!({"open": name, "base": {}}).to_string(),
        json!({}).to_string(),
        String::new(),
    ] {
        assert_eq!(
            decode_object::<OpeningRequest>(body.as_bytes()),
            Err(AdminCode::AdminMalformedRequest),
            "{body}"
        );
    }
}
