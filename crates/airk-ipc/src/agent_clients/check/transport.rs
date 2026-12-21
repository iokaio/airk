// SPDX-License-Identifier: Apache-2.0
//! The smallest MCP client that a connection test needs: requests over plain
//! loopback HTTP, one TCP connection each. The account of every listener is
//! checked before the first byte is written. It follows no redirect, reads a
//! bounded reply and ends by the deadline of the whole test.
use crate::tcp_peer;
use serde_json::{Value, json};
use std::{
    io::{ErrorKind, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::{Duration, Instant},
};

/// Six tool definitions or one tool result with its text copy.
const MAX_REPLY_BYTES: usize = 1 << 20;
const MAX_HEAD_BYTES: usize = 16 * 1024;
/// A listener that accepts and says nothing does not get the whole time.
const FIRST_ANSWER: Duration = Duration::from_secs(10);
const CONNECT: Duration = Duration::from_secs(5);
/// Closing the session is a courtesy. The service also ends an idle one.
const CLOSE: Duration = Duration::from_secs(1);
const PROTOCOL: &str = "2025-11-25";
/// `serverInfo.name` of `/mcp`.
const SERVER: &str = "airk";

/// Why no answer can be used. No text of the other side is part of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fault {
    /// The time of the whole test is over.
    Deadline,
    /// No program listens, or it closed the connection or said nothing.
    Silent,
    /// Another account's program listens there.
    Foreign,
    /// Something answers that is not AIRK.
    NotAirk,
}

pub(super) struct Session {
    address: SocketAddr,
    scope: Option<String>,
    id: Option<String>,
    deadline: Instant,
    sent: u64,
}

impl Session {
    /// `scope` holds no control character: the caller has checked it.
    pub(super) fn open(port: u16, scope: Option<&str>, deadline: Instant) -> Result<Self, Fault> {
        let mut session = Self {
            address: SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
            scope: scope.map(str::to_owned),
            id: None,
            deadline,
            sent: 0,
        };
        let first = deadline.min(Instant::now() + FIRST_ANSWER);
        let hello = json!({
            "protocolVersion": PROTOCOL,
            "capabilities": {},
            "clientInfo": {"name": "airk-connection-test", "version": env!("CARGO_PKG_VERSION")},
        });
        let answer = session
            .request("initialize", hello, first)
            .map_err(|fault| match fault {
                Fault::Deadline if Instant::now() < deadline => Fault::Silent,
                fault => fault,
            })?;
        if answer.pointer("/result/serverInfo/name") != Some(&json!(SERVER)) {
            return Err(Fault::NotAirk);
        }
        let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        session.exchange("POST", Some(&ready), None, deadline)?;
        Ok(session)
    }

    /// The names of the tools. An answer without a list offers none.
    pub(super) fn tools(&mut self) -> Result<Vec<String>, Fault> {
        let answer = self.request("tools/list", json!({}), self.deadline)?;
        let tools = answer.pointer("/result/tools").and_then(Value::as_array);
        let names = tools
            .into_iter()
            .flatten()
            .filter_map(|tool| tool["name"].as_str());
        Ok(names.map(str::to_owned).collect())
    }

    /// The JSON object of the tool's answer, or its error object.
    pub(super) fn call(
        &mut self,
        tool: &str,
        arguments: Value,
    ) -> Result<Result<Value, Value>, Fault> {
        let call = json!({"name": tool, "arguments": arguments});
        let mut answer = self.request("tools/call", call, self.deadline)?;
        if let Some(error) = answer.get_mut("error") {
            return Ok(Err(error.take()));
        }
        let result = answer.get_mut("result").ok_or(Fault::NotAirk)?;
        let refused = result["isError"] == true;
        let mut content = result["structuredContent"].take();
        Ok(if refused {
            Err(content["error"].take())
        } else {
            Ok(content)
        })
    }

    pub(super) fn close(mut self) {
        if self.id.is_some() {
            let until = self.deadline.min(Instant::now() + CLOSE);
            let _ = self.exchange("DELETE", None, None, until);
        }
    }

    fn request(&mut self, method: &str, params: Value, until: Instant) -> Result<Value, Fault> {
        self.sent += 1;
        let id = self.sent;
        let body = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        self.exchange("POST", Some(&body), Some(id), until)?
            .ok_or(Fault::NotAirk)
    }

    /// One HTTP exchange. `answers` is the ID whose answer ends it.
    fn exchange(
        &mut self,
        verb: &str,
        body: Option<&Value>,
        answers: Option<u64>,
        until: Instant,
    ) -> Result<Option<Value>, Fault> {
        let mut stream = connect(self.address, until)?;
        let body = body.map(Value::to_string).unwrap_or_default();
        let address = self.address;
        let mut head = format!(
            "{verb} /mcp HTTP/1.1\r\nHost: {address}\r\nAccept: application/json, text/event-stream\r\nConnection: close\r\nContent-Length: {}\r\n",
            body.len()
        );
        if !body.is_empty() {
            head.push_str("Content-Type: application/json\r\n");
        }
        if let Some(scope) = &self.scope {
            head.push_str(&format!("X-AIRK-Scope: {scope}\r\n"));
        }
        if let Some(id) = &self.id {
            head.push_str(&format!(
                "Mcp-Session-Id: {id}\r\nMcp-Protocol-Version: {PROTOCOL}\r\n"
            ));
        }
        head.push_str("\r\n");
        stream
            .set_write_timeout(Some(left(until)?))
            .map_err(|_| Fault::Silent)?;
        // In one piece: a listener that answers the head alone and closes
        // would reset the connection, and its answer would be lost.
        head.push_str(&body);
        stream.write_all(head.as_bytes()).map_err(fault)?;
        let mut received = Vec::new();
        let mut buffer = vec![0; 64 * 1024];
        loop {
            stream
                .set_read_timeout(Some(left(until)?))
                .map_err(|_| Fault::Silent)?;
            let count = stream.read(&mut buffer).map_err(fault)?;
            received.extend_from_slice(&buffer[..count]);
            if received.len() > MAX_REPLY_BYTES {
                return Err(Fault::NotAirk);
            }
            let ended = count == 0;
            if let Some(reply) = Reply::read(&received, ended)? {
                if let Some(id) = &reply.session {
                    self.id = Some(id.clone());
                }
                let Some(id) = answers else {
                    return Ok(None);
                };
                if let Some(answer) = reply.answer(id)? {
                    return Ok(Some(answer));
                }
            }
            if ended {
                // It closed the connection without a complete answer.
                return Err(if received.is_empty() {
                    Fault::Silent
                } else {
                    Fault::NotAirk
                });
            }
        }
    }
}

fn left(until: Instant) -> Result<Duration, Fault> {
    until
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
        .ok_or(Fault::Deadline)
}

fn fault(error: std::io::Error) -> Fault {
    match error.kind() {
        ErrorKind::TimedOut | ErrorKind::WouldBlock => Fault::Deadline,
        _ => Fault::Silent,
    }
}

/// A connection to a listener of this account. Connecting can return before
/// the other side accepts, and Linux can leave a socket out of one look at its
/// table, so an owner that is not known yet is looked up again.
fn connect(address: SocketAddr, until: Instant) -> Result<TcpStream, Fault> {
    let stream = TcpStream::connect_timeout(&address, left(until)?.min(CONNECT))
        .map_err(|_| left(until).err().unwrap_or(Fault::Silent))?;
    let local = stream.local_addr().map_err(|_| Fault::Silent)?;
    loop {
        match tcp_peer::account(address, local) {
            tcp_peer::Account::Foreign => return Err(Fault::Foreign),
            tcp_peer::Account::Same if tcp_peer::recheck(address, local) => return Ok(stream),
            tcp_peer::Account::Same | tcp_peer::Account::Unavailable => {}
        }
        left(until)?;
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// What has arrived of one reply.
struct Reply {
    session: Option<String>,
    events: bool,
    body: Vec<u8>,
    complete: bool,
}

impl Reply {
    /// `None` until the head is complete.
    fn read(received: &[u8], ended: bool) -> Result<Option<Self>, Fault> {
        let end = received.windows(4).position(|four| four == b"\r\n\r\n");
        if end.unwrap_or(received.len()) > MAX_HEAD_BYTES {
            return Err(Fault::NotAirk);
        }
        let Some(end) = end else {
            return Ok(None);
        };
        let head = std::str::from_utf8(&received[..end]).map_err(|_| Fault::NotAirk)?;
        let mut lines = head.split("\r\n");
        let status = lines
            .next()
            .and_then(|line| line.strip_prefix("HTTP/1.1 "))
            .and_then(|line| line.get(..3))
            .ok_or(Fault::NotAirk)?;
        // AIRK is ending or full.
        if status == "503" {
            return Err(Fault::Silent);
        }
        // A redirect is not followed: AIRK never sends one.
        if !matches!(status, "200" | "202" | "204") {
            return Err(Fault::NotAirk);
        }
        let field = |name: &str| {
            lines.clone().find_map(|line| {
                let (field, value) = line.split_once(':')?;
                field.eq_ignore_ascii_case(name).then(|| value.trim())
            })
        };
        let length = field("content-length")
            .map(|length| {
                length
                    .parse::<usize>()
                    .ok()
                    .filter(|length| *length <= MAX_REPLY_BYTES)
                    .ok_or(Fault::NotAirk)
            })
            .transpose()?;
        let rest = &received[end + 4..];
        let (body, complete) = if field("transfer-encoding")
            .is_some_and(|value| value.eq_ignore_ascii_case("chunked"))
        {
            chunks(rest)?
        } else if let Some(length) = length {
            (
                rest[..rest.len().min(length)].to_vec(),
                rest.len() >= length,
            )
        } else {
            (rest.to_vec(), ended || status != "200")
        };
        let session = field("mcp-session-id")
            .filter(|id| id.len() <= 128 && id.bytes().all(|byte| byte.is_ascii_graphic()));
        Ok(Some(Self {
            session: session.map(str::to_owned),
            events: field("content-type").is_some_and(|kind| {
                kind.get(..17)
                    .is_some_and(|kind| kind.eq_ignore_ascii_case("text/event-stream"))
            }),
            body,
            complete,
        }))
    }

    /// The JSON-RPC answer with this ID, `None` while it may still come.
    fn answer(&self, id: u64) -> Result<Option<Value>, Fault> {
        let answers = |message: &Value| message["jsonrpc"] == "2.0" && message["id"] == id;
        if !self.events {
            if !self.complete {
                return Ok(None);
            }
            return serde_json::from_slice(&self.body)
                .ok()
                .filter(answers)
                .map(Some)
                .ok_or(Fault::NotAirk);
        }
        // Only complete events count: a blank line ends one.
        let text = String::from_utf8_lossy(&self.body).replace("\r\n", "\n");
        let whole = text.rsplit_once("\n\n").map_or("", |(events, _)| events);
        let found = whole.split("\n\n").find_map(|event| {
            let data: Vec<&str> = event
                .lines()
                .filter_map(|line| line.strip_prefix("data:"))
                .map(|data| data.strip_prefix(' ').unwrap_or(data))
                .collect();
            serde_json::from_str(&data.join("\n")).ok().filter(answers)
        });
        if found.is_none() && self.complete {
            return Err(Fault::NotAirk);
        }
        Ok(found)
    }
}

/// The decoded part of a chunked body and whether it is complete.
fn chunks(mut rest: &[u8]) -> Result<(Vec<u8>, bool), Fault> {
    let mut body = Vec::new();
    let mut announced = 0_usize;
    loop {
        let Some(end) = rest.windows(2).position(|two| two == b"\r\n") else {
            return Ok((body, false));
        };
        let size = std::str::from_utf8(&rest[..end])
            .ok()
            .and_then(|line| line.split(';').next())
            .and_then(|size| usize::from_str_radix(size.trim(), 16).ok())
            .ok_or(Fault::NotAirk)?;
        announced = announced
            .checked_add(size)
            .filter(|total| *total <= MAX_REPLY_BYTES)
            .ok_or(Fault::NotAirk)?;
        if size == 0 {
            return Ok((body, true));
        }
        let data = &rest[end + 2..];
        body.extend_from_slice(&data[..data.len().min(size)]);
        let Some(next) = data.get(size + 2..) else {
            return Ok((body, false));
        };
        rest = next;
    }
}
