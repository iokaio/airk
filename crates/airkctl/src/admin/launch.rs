// SPDX-License-Identifier: Apache-2.0
//! Fixed local HTTP request for obtaining a browser entry proof.
use crate::contract::{ErrorLine, ExitClass};
use airk_core::service_http::EndpointDescriptor;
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
const MAX_REPLY: u64 = 4096;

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
    let token = http_access::load(control, endpoint).map_err(self::failure)?;
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, endpoint.url.port()));
    let body = serde_json::to_vec(&LaunchRequest {
        target: target.into(),
    })
    .map_err(|_| failure())?;
    if body.len() > 512 {
        return Err(failure());
    }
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
        http_access::LAUNCH_PATH, body.len()
    ).and_then(|()| stream.write_all(&body)).map_err(|_| failure())?;
    let mut bytes = Vec::new();
    stream
        .take(MAX_REPLY + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| failure())?;
    let proof = reply(&bytes).ok_or_else(failure)?;
    Ok(format!(
        "http://{address}{}?l={proof}",
        http_access::ENTER_PATH
    ))
}

fn reply(bytes: &[u8]) -> Option<String> {
    if bytes.len() as u64 > MAX_REPLY {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let (headers, body) = text.split_once("\r\n\r\n")?;
    let mut headers = headers.split("\r\n");
    if headers.next()? != "HTTP/1.1 200 OK" {
        return None;
    }
    let mut lengths = headers.filter_map(|header| {
        let (name, value) = header.split_once(':')?;
        name.eq_ignore_ascii_case("content-length").then_some(value)
    });
    if lengths.next()?.trim().parse::<usize>().ok()? != body.len() || lengths.next().is_some() {
        return None;
    }
    let LaunchReply { proof } = serde_json::from_str(body).ok()?;
    http_access::canonical_secret(&proof).then_some(proof)
}
