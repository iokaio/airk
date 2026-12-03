// SPDX-License-Identifier: Apache-2.0
//! Fixed authenticated loopback requests to the native Admin listener.
use crate::contract::{ErrorLine, ExitClass};
use airk_core::{index_catalog::QueryProjectId, service_http::EndpointDescriptor};
use airk_ipc::{
    http_access::{self, LaunchReply, LaunchRequest},
    tcp_peer,
};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    path::Path,
    time::{Duration, Instant},
};

const DEADLINE: Duration = Duration::from_secs(2);
const PROJECT_DEADLINE: Duration = Duration::from_secs(5);
const MAX_LAUNCH_REPLY: u64 = 4096;
const MAX_PROJECT_REPLY: u64 = 16 * 1024 * 1024;

pub(super) fn failure(error: http_access::AccessError) -> ErrorLine {
    ErrorLine::new(
        ExitClass::Refused,
        error.code(),
        false,
        "The browser access token is unavailable or invalid.",
    )
}

pub(super) fn url(
    control: &Path,
    endpoint: &EndpointDescriptor,
    target: &str,
) -> Result<String, ErrorLine> {
    let failure = || {
        ErrorLine::new(
            ExitClass::Refused,
            "admin_launch_refused",
            false,
            "The local service refused browser entry.",
        )
    };
    let body = serde_json::to_vec(&LaunchRequest {
        target: target.into(),
    })
    .map_err(|_| failure())?;
    if body.len() > 512 {
        return Err(failure());
    }
    let bytes = post(
        control,
        endpoint,
        http_access::LAUNCH_PATH,
        &body,
        (MAX_LAUNCH_REPLY, DEADLINE),
        failure,
    )?;
    let proof = reply(&bytes).ok_or_else(failure)?;
    Ok(format!(
        "http://127.0.0.1:{}{}?l={proof}",
        endpoint.url.port(),
        http_access::ENTER_PATH
    ))
}

pub(super) fn describe_project(
    control: &Path,
    endpoint: &EndpointDescriptor,
    project: QueryProjectId,
) -> Result<serde_json::Value, ErrorLine> {
    let failure = || {
        ErrorLine::new(
            ExitClass::Refused,
            "workbench_project_unavailable",
            false,
            "The local service could not describe this Workbench project.",
        )
    };
    let path = format!("/admin/api/v1/spaces/{project}/call/project.describe");
    let bytes = post(
        control,
        endpoint,
        &path,
        b"{}",
        (MAX_PROJECT_REPLY, PROJECT_DEADLINE),
        failure,
    )?;
    let (status, body) = response_body(&bytes, MAX_PROJECT_REPLY).ok_or_else(failure)?;
    let value: serde_json::Value = serde_json::from_str(body).map_err(|_| failure())?;
    if status != "HTTP/1.1 200 OK"
        || value["ok"] != true
        || value["operation"] != "project.describe"
    {
        return Err(failure());
    }
    let result = &value["result"];
    if result["project_id"] != serde_json::json!(project) {
        return Err(failure());
    }
    match result["state"].as_str() {
        Some("not_found") => Err(ErrorLine::new(
            ExitClass::Refused,
            "workbench_project_not_found",
            false,
            "The requested Workbench project was not found.",
        )),
        Some("catalogued" | "unindexed" | "partial") => Ok(result.clone()),
        _ => Err(failure()),
    }
}

fn post(
    control: &Path,
    endpoint: &EndpointDescriptor,
    path: &str,
    body: &[u8],
    (max_reply, timeout): (u64, Duration),
    failure: impl Fn() -> ErrorLine,
) -> Result<Vec<u8>, ErrorLine> {
    let token = http_access::load(control, endpoint).map_err(self::failure)?;
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, endpoint.url.port()));
    let mut stream = TcpStream::connect_timeout(&address, DEADLINE).map_err(|_| failure())?;
    let local = stream.local_addr().map_err(|_| failure())?;
    // Connect may return before accept. Verify the concrete socket before
    // writing credentials, including when a former listener's port was reused.
    let deadline = Instant::now() + DEADLINE;
    while !tcp_peer::recheck(address, local) {
        if tcp_peer::account(address, local) == tcp_peer::Account::Foreign
            || Instant::now() >= deadline
        {
            return Err(failure());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    stream
        .set_read_timeout(Some(DEADLINE))
        .map_err(|_| failure())?;
    stream
        .set_write_timeout(Some(DEADLINE))
        .map_err(|_| failure())?;
    let origin = if endpoint.url.port() == 80 {
        "http://127.0.0.1".into()
    } else {
        format!("http://{address}")
    };
    write!(stream,
        "POST {} HTTP/1.1\r\nHost: {address}\r\nOrigin: {origin}\r\nX-AIRK-Request: 1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n",
        path, body.len()
    ).and_then(|()| stream.write_all(body)).map_err(|_| failure())?;
    let deadline = Instant::now() + timeout;
    let mut bytes = Vec::new();
    let mut buffer = [0; 8192];
    loop {
        stream
            .set_read_timeout(Some(
                deadline
                    .checked_duration_since(Instant::now())
                    .filter(|left| !left.is_zero())
                    .ok_or_else(&failure)?,
            ))
            .map_err(|_| failure())?;
        let count = stream.read(&mut buffer).map_err(|_| failure())?;
        if count == 0 {
            return Ok(bytes);
        }
        if bytes.len() as u64 + count as u64 > max_reply {
            return Err(failure());
        }
        bytes.extend_from_slice(&buffer[..count]);
    }
}

fn reply(bytes: &[u8]) -> Option<String> {
    let (status, body) = response_body(bytes, MAX_LAUNCH_REPLY)?;
    if status != "HTTP/1.1 200 OK" {
        return None;
    }
    let LaunchReply { proof } = serde_json::from_str(body).ok()?;
    http_access::canonical_secret(&proof).then_some(proof)
}

fn response_body(bytes: &[u8], max_reply: u64) -> Option<(&str, &str)> {
    if bytes.len() as u64 > max_reply {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let (headers, body) = text.split_once("\r\n\r\n")?;
    let mut headers = headers.split("\r\n");
    let status = headers.next()?;
    let mut lengths = headers.filter_map(|header| {
        let (name, value) = header.split_once(':')?;
        name.eq_ignore_ascii_case("content-length").then_some(value)
    });
    if lengths.next()?.trim().parse::<usize>().ok()? != body.len() || lengths.next().is_some() {
        return None;
    }
    Some((status, body))
}
