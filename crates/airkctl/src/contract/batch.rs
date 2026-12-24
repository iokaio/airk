// SPDX-License-Identifier: Apache-2.0
//! `airk batch` (read contract section 7): newline-delimited read requests
//! under one scope, one deadline and one read context.
//!
//! The batch has one absolute deadline, fixed when intake starts. Intake,
//! the whole-input check, every read and every delivered reply fall inside
//! it, and a reader gets only the time that remains. Every line is checked
//! before any read; one failure exits 2 and runs nothing. Each request then
//! writes one `airk.cli/1` line with its `id`, in input order. The batch is
//! stateless: it keeps one read context, sends it with every later line, adds
//! each folder that a later reply names for the first time and never replaces
//! an entry. So a folder stays bound from its first use on. On a changed
//! context, lost access, the output limit or the deadline, every validated ID without a
//! delivered reply gets a closing `batch_stopped` line with that reason. The
//! batch exits 0 only when every line succeeded, otherwise 1.
use super::{
    ExitClass,
    reads::ReadRequest,
    reply::{BatchStopReason, CliError, CliFailure, CliReply, MAX_REPLY_ID_BYTES, NativeData},
};
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::{
    io::{ErrorKind, Read, Write},
    sync::mpsc,
    time::{Duration, Instant},
};

/// Requests in one batch.
pub const MAX_BATCH_REQUESTS: usize = 64;
/// Bytes in one input line, without its line ending.
pub const MAX_BATCH_LINE_BYTES: usize = 64 * 1024;
/// Bytes of input in total.
pub const MAX_BATCH_INPUT_BYTES: usize = 1024 * 1024;
/// Bytes of output in total, including the reserve for closing lines.
pub const MAX_BATCH_OUTPUT_BYTES: usize = 8 * 1024 * 1024;
/// The batch's one deadline; `--timeout` can only reduce it.
pub const BATCH_DEADLINE: Duration = Duration::from_secs(120);
/// Bytes asked of the input per read during intake; the deadline is checked
/// after each read.
pub const INTAKE_CHUNK_BYTES: usize = 8 * 1024;

/// A batch's checked requests, scope and absolute deadline.
#[derive(Debug)]
pub struct CheckedBatch {
    pub requests: Vec<BatchRequest>,
    pub scope: super::reads::ScopeRequest,
    /// The batch's one deadline, fixed when intake started.
    pub expires: Instant,
}

/// One checked request and the input line it came from (one-based).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchRequest {
    pub line: usize,
    pub id: String,
    pub request: ReadRequest,
}

/// Read a borrowed input, such as stdin, in chunks of at most
/// [`INTAKE_CHUNK_BYTES`], checking the deadline before the first read and
/// after every read returns. A read in progress cannot be abandoned on a
/// borrowed reader, so this does not bound intake: standard input that stays
/// open and stops sending blocks the batch until its next byte or end of
/// input, before or after the first byte (coordinator ruling, T08 r2). When
/// that read returns after the deadline, intake ends with
/// `batch_input_deadline`.
pub fn read_input(
    input: &mut dyn Read,
    expires: Instant,
    now: &mut dyn FnMut() -> Instant,
) -> Result<Vec<u8>, CliFailure> {
    let mut bytes = Vec::new();
    let mut chunk = vec![0; INTAKE_CHUNK_BYTES];
    if now() >= expires {
        return Err(intake_deadline());
    }
    loop {
        let read = match input.read(&mut chunk) {
            Ok(read) => Some(read),
            Err(error) if error.kind() == ErrorKind::Interrupted => None,
            Err(error) => return Err(unreadable(&error)),
        };
        if now() >= expires {
            return Err(intake_deadline());
        }
        match read {
            None => continue,
            Some(0) => return Ok(bytes),
            Some(read) => {
                bytes.extend_from_slice(&chunk[..read]);
                if bytes.len() > MAX_BATCH_INPUT_BYTES {
                    return Err(input_too_large());
                }
            }
        }
    }
}

/// How the intake thread of an owned input ended.
enum OwnedIntake {
    Read(Vec<u8>),
    OpenFailed(std::io::Error),
    ReadFailed(std::io::Error),
}

/// Open and read an owned input, such as a request file, on its own thread,
/// and wait for both only until the deadline. A file whose open or read never
/// finishes, such as a FIFO with no writer, cannot hold the batch past its
/// deadline: the thread is left to finish on its own and its result is
/// dropped. An open that fails before the deadline exits 2 with
/// `batch_input_unreadable`; anything that ends at or after the deadline exits
/// 1 with `batch_input_deadline`. The error never repeats the path.
pub fn read_opened_input<R, F>(open: F, expires: Instant) -> Result<Vec<u8>, CliFailure>
where
    R: Read,
    F: FnOnce() -> std::io::Result<R> + Send + 'static,
{
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name("airk-batch-intake".into())
        .spawn(move || {
            let outcome = match open() {
                Err(error) => OwnedIntake::OpenFailed(error),
                Ok(input) => {
                    let mut bytes = Vec::new();
                    match input
                        .take(MAX_BATCH_INPUT_BYTES as u64 + 1)
                        .read_to_end(&mut bytes)
                    {
                        Ok(_) => OwnedIntake::Read(bytes),
                        Err(error) => OwnedIntake::ReadFailed(error),
                    }
                }
            };
            // The batch may have stopped waiting; then nobody receives this.
            let _ = sender.send(outcome);
        })
        .map_err(|error| unreadable(&error))?;
    let remaining = expires.saturating_duration_since(Instant::now());
    let outcome = match receiver.recv_timeout(remaining) {
        Ok(outcome) => outcome,
        Err(mpsc::RecvTimeoutError::Timeout) => return Err(intake_deadline()),
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            return Err(unreadable(&std::io::Error::other(
                "the intake thread ended without a result",
            )));
        }
    };
    if Instant::now() >= expires {
        return Err(intake_deadline());
    }
    match outcome {
        OwnedIntake::Read(bytes) if bytes.len() > MAX_BATCH_INPUT_BYTES => Err(input_too_large()),
        OwnedIntake::Read(bytes) => Ok(bytes),
        OwnedIntake::OpenFailed(error) => Err(CliFailure::usage(
            "batch_input_unreadable",
            &format!("The file given with --input could not be opened: {error}."),
        )),
        OwnedIntake::ReadFailed(error) => Err(unreadable(&error)),
    }
}

fn unreadable(error: &std::io::Error) -> CliFailure {
    CliFailure::usage(
        "batch_input_unreadable",
        &format!("The batch input could not be read: {error}."),
    )
}

fn input_too_large() -> CliFailure {
    limit(&format!(
        "The batch input is larger than {MAX_BATCH_INPUT_BYTES} bytes."
    ))
}

/// Intake did not finish by the batch's deadline (exit 1). No line was
/// validated, so this is one whole-batch document without an ID.
pub fn intake_deadline() -> CliFailure {
    CliFailure::new(
        ExitClass::Refused,
        CliError::new(
            "batch_input_deadline",
            true,
            "The batch input did not finish arriving before the batch deadline; no request ran.",
        ),
    )
    .with_hint(
        "Write the requests to a file and pass it with --input <file>, or allow more time with --timeout (at most 120s).",
    )
}

/// The batch deadline: 120 seconds, or a shorter `--timeout`.
pub fn deadline(timeout: Option<Duration>) -> Result<Duration, CliFailure> {
    match timeout {
        None => Ok(BATCH_DEADLINE),
        Some(timeout) if !timeout.is_zero() && timeout <= BATCH_DEADLINE => Ok(timeout),
        Some(_) => Err(CliFailure::usage(
            "invalid_argument",
            "--timeout for a batch must be more than zero and at most 120s.",
        )
        .with_hint("airk batch --input requests.jsonl --timeout 30s")),
    }
}

/// Check every line before any read. The first failure, in input order,
/// exits 2.
pub fn parse(input: &[u8]) -> Result<Vec<BatchRequest>, CliFailure> {
    if input.len() > MAX_BATCH_INPUT_BYTES {
        return Err(input_too_large());
    }
    let text =
        std::str::from_utf8(input).map_err(|_| invalid(0, None, "the input is not UTF-8"))?;
    let mut lines: Vec<&str> = text.split('\n').collect();
    // Only the final line ending is optional; a blank line elsewhere is not JSON.
    if lines.last() == Some(&"") {
        lines.pop();
    }
    if lines.is_empty() {
        return Err(
            CliFailure::usage("batch_empty", "The batch has no requests.").with_hint(EXAMPLE),
        );
    }
    if lines.len() > MAX_BATCH_REQUESTS {
        return Err(limit(&format!(
            "The batch has {} requests; at most {MAX_BATCH_REQUESTS} are allowed.",
            lines.len()
        )));
    }
    let mut requests: Vec<BatchRequest> = Vec::with_capacity(lines.len());
    for (index, line) in lines.into_iter().enumerate() {
        let number = index + 1;
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.len() > MAX_BATCH_LINE_BYTES {
            return Err(limit(&format!(
                "Line {number} is longer than {MAX_BATCH_LINE_BYTES} bytes."
            )));
        }
        let request = parse_line(number, line)?;
        if requests.iter().any(|earlier| earlier.id == request.id) {
            return Err(CliFailure::usage(
                "batch_duplicate_id",
                &format!("Line {number} repeats the ID {:?}.", request.id),
            )
            .with_hint(EXAMPLE));
        }
        requests.push(request);
    }
    Ok(requests)
}

fn parse_line(number: usize, line: &str) -> Result<BatchRequest, CliFailure> {
    let value = strict_json(line)
        .map_err(|error| invalid(number, None, &format!("not one JSON object: {error}")))?;
    let Value::Object(mut fields) = value else {
        return Err(invalid(number, None, "not a JSON object"));
    };
    if fields
        .keys()
        .any(|key| !matches!(key.as_str(), "id" | "command" | "args"))
    {
        return Err(invalid(
            number,
            None,
            "an unknown field; a line has only id, command and args, and scope is given once on the batch command line",
        ));
    }
    let id = match fields.remove("id") {
        Some(Value::String(id)) if !id.is_empty() && id.len() <= MAX_REPLY_ID_BYTES => id,
        _ => {
            return Err(invalid(
                number,
                None,
                &format!("\"id\" must be a string of 1 to {MAX_REPLY_ID_BYTES} bytes"),
            ));
        }
    };
    let Some(Value::String(command)) = fields.remove("command") else {
        return Err(invalid(
            number,
            Some(&id),
            "\"command\" must be one of overview, search, map, read or verify",
        ));
    };
    let args = match fields.remove("args") {
        None => Map::new(),
        Some(Value::Object(args)) => args,
        Some(_) => return Err(invalid(number, Some(&id), "\"args\" must be a JSON object")),
    };
    let request = ReadRequest::from_line(&command, args)
        .map_err(|message| invalid(number, Some(&id), &message))?;
    request.validate().map_err(|failure| {
        let mut failure = failure;
        failure.error.message = format!("Line {number} (id {id:?}): {}", failure.error.message);
        failure
    })?;
    Ok(BatchRequest {
        line: number,
        id,
        request,
    })
}

const EXAMPLE: &str = r#"airk batch --in group:Payments --input requests.jsonl, with lines such as {"id":"rule","command":"read","args":{"path":"Payments.xlsx","sheet":"Payouts","range":"D18"}}"#;

fn invalid(line: usize, id: Option<&str>, detail: &str) -> CliFailure {
    let place = match (line, id) {
        (0, _) => "The batch input".to_owned(),
        (line, Some(id)) => format!("Line {line} (id {id:?})"),
        (line, None) => format!("Line {line}"),
    };
    CliFailure::usage("batch_invalid", &format!("{place}: {detail}.")).with_hint(EXAMPLE)
}

fn limit(message: &str) -> CliFailure {
    CliFailure::usage("batch_input_limit", message).with_hint(
        "Split the requests into batches of at most 64 lines, 64 KiB per line and 1 MiB in total.",
    )
}

/// Parse JSON, refusing a repeated key at any depth, so a line cannot carry
/// two values for one field.
fn strict_json(text: &str) -> Result<Value, serde_json::Error> {
    struct Strict(Value);
    impl<'de> Deserialize<'de> for Strict {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            deserializer.deserialize_any(StrictVisitor).map(Strict)
        }
    }
    struct StrictVisitor;
    impl<'de> Visitor<'de> for StrictVisitor {
        type Value = Value;
        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
            formatter.write_str("JSON")
        }
        fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
            Ok(Value::Bool(value))
        }
        fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
            Ok(value.into())
        }
        fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
            Ok(value.into())
        }
        fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
            Ok(serde_json::Number::from_f64(value).map_or(Value::Null, Value::Number))
        }
        fn visit_str<E>(self, value: &str) -> Result<Value, E> {
            Ok(Value::String(value.into()))
        }
        fn visit_string<E>(self, value: String) -> Result<Value, E> {
            Ok(Value::String(value))
        }
        fn visit_unit<E>(self) -> Result<Value, E> {
            Ok(Value::Null)
        }
        fn visit_none<E>(self) -> Result<Value, E> {
            Ok(Value::Null)
        }
        fn visit_some<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
            Strict::deserialize(deserializer).map(|Strict(value)| value)
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
            let mut values = Vec::new();
            while let Some(Strict(value)) = seq.next_element()? {
                values.push(value);
            }
            Ok(Value::Array(values))
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
            let mut values = Map::new();
            while let Some(key) = map.next_key::<String>()? {
                let Strict(value) = map.next_value()?;
                if values.insert(key, value).is_some() {
                    return Err(de::Error::custom("an object names a member twice"));
                }
            }
            Ok(Value::Object(values))
        }
    }
    let mut deserializer = serde_json::Deserializer::from_str(text);
    let Strict(value) = Strict::deserialize(&mut deserializer)?;
    deserializer.end()?;
    Ok(value)
}

/// What one line's read produced.
pub struct LineOutcome<C> {
    /// The complete native reply, or the typed failure with any permitted data.
    pub reply: Result<NativeData, CliFailure>,
    /// The read context the service returned with this reply, if any.
    pub context: Option<C>,
}

/// The native side of a batch: one read per line, with the batch's context.
pub trait BatchReader {
    /// The service's read context. It is transport data and never printed.
    type Context;
    /// Add to `kept` what a later reply names for the first time. Nothing
    /// that `kept` already names changes.
    fn add(kept: &mut Self::Context, later: Self::Context);
    /// Run one request. `context` is what the batch received so far;
    /// `remaining` is what is left of the batch's deadline.
    fn read(
        &mut self,
        request: &BatchRequest,
        context: Option<&Self::Context>,
        remaining: Duration,
    ) -> LineOutcome<Self::Context>;
}

/// The batch's outcome: the exit class and how its lines ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchSummary {
    pub class: ExitClass,
    pub succeeded: usize,
    pub failed: usize,
    pub stopped: Option<BatchStopReason>,
    pub unfinished: usize,
}

/// The closing line of a request the batch did not run.
pub fn closing_line(request: &BatchRequest, reason: BatchStopReason) -> CliReply {
    CliReply::failure(
        request.request.command(),
        CliError::batch_stopped(reason),
        None,
    )
    .with_id(&request.id)
}

/// Bytes reserved so every request in `unfinished` can still be closed.
pub fn closing_reserve(unfinished: &[BatchRequest]) -> usize {
    unfinished
        .iter()
        .map(|request| {
            BatchStopReason::ALL
                .into_iter()
                .map(|reason| closing_line(request, reason).to_line().len() + 1)
                .max()
                .unwrap_or_default()
        })
        .sum()
}

/// Run checked requests in order against the batch's absolute deadline
/// `expires`, on the clock `now`. A reader gets only the time that remains.
/// A reply that comes back at or after the deadline, or whose line is ready
/// to write only then, is not delivered: its ID closes with the deadline
/// reason, with every later ID. The last check comes after encoding and the
/// output reserve, immediately before the write. Output errors end the batch
/// as internal.
pub fn run<R: BatchReader>(
    requests: &[BatchRequest],
    reader: &mut R,
    now: &mut dyn FnMut() -> Instant,
    expires: Instant,
    out: &mut dyn Write,
) -> std::io::Result<BatchSummary> {
    let mut context: Option<R::Context> = None;
    let mut written = 0usize;
    let mut summary = BatchSummary {
        class: ExitClass::Success,
        succeeded: 0,
        failed: 0,
        stopped: None,
        unfinished: 0,
    };
    let mut index = 0;
    while index < requests.len() {
        let request = &requests[index];
        let remaining = expires.saturating_duration_since(now());
        if remaining.is_zero() {
            summary.stopped = Some(BatchStopReason::Deadline);
            break;
        }
        let outcome = reader.read(request, context.as_ref(), remaining);
        match (&mut context, outcome.context) {
            (Some(kept), Some(later)) => R::add(kept, later),
            (None, later) => context = later,
            (Some(_), None) => {}
        }
        // A reply that returned late is not delivered.
        if now() >= expires {
            summary.stopped = Some(BatchStopReason::Deadline);
            break;
        }
        let (line, stop) = match outcome.reply {
            Ok(data) => (CliReply::success(request.request.command(), data), None),
            Err(failure) => {
                let stop = match failure.error.code.as_str() {
                    "read_context_changed" => Some(BatchStopReason::ReadContextChanged),
                    "scoped_read_unavailable" => Some(BatchStopReason::ScopedReadUnavailable),
                    _ => None,
                };
                (failure.reply(request.request.command()), stop)
            }
        };
        let line = line.with_id(&request.id);
        let encoded = line.to_line();
        if written + encoded.len() + 1 + closing_reserve(&requests[index + 1..])
            > MAX_BATCH_OUTPUT_BYTES
        {
            summary.stopped = Some(BatchStopReason::OutputLimit);
            break;
        }
        // The last check before delivery, after encoding and the reserve:
        // a line whose time ran out while it was prepared is not written.
        // A write that has started is completed, however long it blocks.
        if now() >= expires {
            summary.stopped = Some(BatchStopReason::Deadline);
            break;
        }
        writeln!(out, "{encoded}")?;
        written += encoded.len() + 1;
        if line.ok {
            summary.succeeded += 1;
        } else {
            summary.failed += 1;
        }
        index += 1;
        if let Some(reason) = stop {
            summary.stopped = Some(reason);
            break;
        }
    }
    if let Some(reason) = summary.stopped {
        for request in &requests[index..] {
            closing_line(request, reason).write(out)?;
            summary.unfinished += 1;
        }
    }
    out.flush()?;
    if summary.failed > 0 || summary.unfinished > 0 {
        summary.class = ExitClass::Refused;
    }
    Ok(summary)
}

#[cfg(test)]
mod tests;
