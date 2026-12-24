// SPDX-License-Identifier: Apache-2.0
//! `airk.cli/1`: the one JSON document a public command writes with `--json`,
//! and the line each batch request writes (read contract section 7, row 20).
//!
//! A reply has `schema`, `ok`, `command`, and `data` or `error`. A batch line
//! adds `id`. A failure may carry both `error` and the authorized partial
//! `data`. `data` is the complete native reply, serialized once: the fields
//! of the read's status and of its operation output at one level, with
//! `continuation` beside them ([`NativeData::project`]). The read context is
//! transport data and never printed. There is no `class`: the process exit
//! code and the stable error code are enough.
use super::{ExitClass, MAX_ERROR_MESSAGE_CHARS, schema};
use airk_core::evidence_report::ReadStatus;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::io::Write;

/// The envelope's schema name.
pub const CLI_SCHEMA: &str = "airk.cli/1";
/// Bytes in a batch request ID.
pub const MAX_REPLY_ID_BYTES: usize = 64;
/// Bytes in a command path such as `search` or `folder add`.
pub const MAX_COMMAND_BYTES: usize = 64;
/// Bytes in a stable error code.
pub const MAX_ERROR_CODE_BYTES: usize = 128;
/// Bytes in a job or request identity carried by an error.
pub const MAX_ERROR_IDENTITY_BYTES: usize = 256;

/// The top-level names of `ReadStatus` (read contract section 7: no
/// operation output may reuse one). `index_freshness` and `folders` join
/// `ReadStatus` with T07 (row 17) and are reserved already.
pub const READ_STATUS_FIELDS: [&str; 7] = [
    "scope",
    "members",
    "selection",
    "coverage",
    "coverage_gaps",
    "index_freshness",
    "folders",
];
/// The member that carries the next page's token beside the status.
pub const CONTINUATION_FIELD: &str = "continuation";

/// The `data` of a reply. A read builds it only with [`NativeData::project`],
/// so every success and every permitted failure payload has the same flat
/// shape. A management command passes its one document through
/// [`NativeData::document`].
#[derive(Clone, Debug, PartialEq)]
pub struct NativeData(Map<String, Value>);

impl NativeData {
    /// Put the status fields, then the operation output's fields, then the
    /// continuation at one level. An output that reuses a status field name or
    /// `continuation` is refused before merging, whether or not the status
    /// serialized that field. The read context is not an input, so it cannot
    /// be printed.
    pub fn project(
        status: &ReadStatus,
        output: Value,
        continuation: Option<&str>,
    ) -> Result<Self, CliFailure> {
        let Value::Object(output) = output else {
            return Err(projection_fault(
                "the operation output is not a JSON object",
            ));
        };
        if let Some(key) = output
            .keys()
            .find(|key| READ_STATUS_FIELDS.contains(&key.as_str()) || *key == CONTINUATION_FIELD)
        {
            return Err(projection_fault(&format!(
                "the operation output reuses the reserved field {key:?}"
            )));
        }
        let Ok(Value::Object(mut data)) = serde_json::to_value(status) else {
            return Err(projection_fault(
                "the read status did not encode as an object",
            ));
        };
        if let Some(key) = data
            .keys()
            .find(|key| !READ_STATUS_FIELDS.contains(&key.as_str()))
        {
            return Err(projection_fault(&format!(
                "the read status has the unreserved field {key:?}"
            )));
        }
        data.extend(output);
        if let Some(continuation) = continuation {
            data.insert(CONTINUATION_FIELD.into(), continuation.into());
        }
        Ok(Self(data))
    }

    /// One top-level member.
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(name)
    }

    /// The document of a management command, unchanged. Its native owner
    /// already fixed its shape, so no read status is added.
    pub fn document(document: Value) -> Result<Self, CliFailure> {
        match document {
            Value::Object(document) => Ok(Self(document)),
            _ => Err(projection_fault("the document is not a JSON object")),
        }
    }

    pub fn into_value(self) -> Value {
        Value::Object(self.0)
    }
}

/// A native reply this client cannot print in the contract's shape (exit 8).
fn projection_fault(detail: &str) -> CliFailure {
    CliFailure::new(
        ExitClass::Internal,
        CliError::new(
            "invalid_native_reply",
            false,
            &format!("The service's reply could not be printed: {detail}."),
        ),
    )
}

/// The output a public read was asked for. Text is for people; JSON is one
/// `airk.cli/1` document; Markdown is the citation preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Text,
    Json,
    Markdown,
}

/// One `airk.cli/1` document or batch line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CliReply {
    /// Always `airk.cli/1`.
    pub schema: String,
    /// True exactly when `error` is absent.
    pub ok: bool,
    /// The command path that ran, such as `search` or `folder add`.
    pub command: String,
    /// The request ID of a batch line; absent outside a batch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The complete native reply. On failure, only the part the caller may
    /// see, and only when the command produced one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "schema::native_value")]
    pub data: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<CliError>,
}

/// A typed failure. Scripts branch on `code` and the exit status, never on
/// `message`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CliError {
    /// Stable lower-case code: letters, digits and `_`, at most 128 bytes.
    pub code: String,
    /// Whether repeating the same request unchanged may succeed.
    pub retryable: bool,
    /// Human text, at most 4,096 characters.
    pub message: String,
    /// The current command or the nearest valid example.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
    /// A submitted job this failure concerns, such as a failed refresh.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    /// The receipt identity of an uncertain operation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// Why a batch stopped before this request ran. Present exactly when
    /// `code` is `batch_stopped`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<BatchStopReason>,
}

/// Why a batch stopped. The batch never replaces an entry of its read context.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BatchStopReason {
    /// The publications or selection the batch read from changed.
    ReadContextChanged,
    /// The caller lost access to the batch's scope.
    ScopedReadUnavailable,
    /// The output limit left room only for the closing lines.
    OutputLimit,
    /// The batch's one deadline passed.
    Deadline,
}

impl BatchStopReason {
    pub const ALL: [Self; 4] = [
        Self::ReadContextChanged,
        Self::ScopedReadUnavailable,
        Self::OutputLimit,
        Self::Deadline,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReadContextChanged => "read_context_changed",
            Self::ScopedReadUnavailable => "scoped_read_unavailable",
            Self::OutputLimit => "output_limit",
            Self::Deadline => "deadline",
        }
    }

    /// The message of a closing line. It names the reason in parentheses.
    pub const fn message(self) -> &'static str {
        match self {
            Self::ReadContextChanged => {
                "Not run: the batch stopped because the indexed evidence changed (read_context_changed). Start a new batch."
            }
            Self::ScopedReadUnavailable => {
                "Not run: the batch stopped because its scope is no longer available (scoped_read_unavailable)."
            }
            // The request that crossed the limit may already have run.
            Self::OutputLimit => {
                "No reply was delivered because the batch reached its output limit (output_limit). Send this request in a new batch."
            }
            // A read may have started and replied too late.
            Self::Deadline => {
                "No reply was delivered because the batch reached its deadline (deadline). Send this request in a new batch."
            }
        }
    }

    /// A deadline or output limit may pass on a smaller batch; a changed
    /// context or lost access needs a new start, not a repeat.
    pub const fn retryable(self) -> bool {
        matches!(self, Self::OutputLimit | Self::Deadline)
    }
}

impl CliError {
    /// A failure with a bounded message and no optional member.
    pub fn new(code: &str, retryable: bool, message: &str) -> Self {
        Self {
            code: code.to_owned(),
            retryable,
            message: bounded(message),
            hint: None,
            retry_after_ms: None,
            job_id: None,
            request_id: None,
            reason: None,
        }
    }

    pub fn with_hint(mut self, hint: &str) -> Self {
        self.hint = Some(bounded(hint));
        self
    }

    /// The closing error of a request that a stopped batch did not run.
    pub fn batch_stopped(reason: BatchStopReason) -> Self {
        Self {
            reason: Some(reason),
            ..Self::new("batch_stopped", reason.retryable(), reason.message())
        }
    }

    /// Reject an error that breaks the contract after decoding.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !stable_code(&self.code) {
            return Err("cli_error_code");
        }
        if self.message.chars().count() > MAX_ERROR_MESSAGE_CHARS
            || self.hint.as_deref().is_some_and(|hint| {
                hint.is_empty() || hint.chars().count() > MAX_ERROR_MESSAGE_CHARS
            })
        {
            return Err("cli_error_text");
        }
        if [&self.job_id, &self.request_id]
            .into_iter()
            .flatten()
            .any(|identity| {
                identity.is_empty()
                    || identity.len() > MAX_ERROR_IDENTITY_BYTES
                    || identity.chars().any(char::is_control)
            })
        {
            return Err("cli_error_identity");
        }
        if (self.code == "batch_stopped") != self.reason.is_some() {
            return Err("cli_error_reason");
        }
        if let Some(reason) = self.reason
            && !self.message.contains(&format!("({})", reason.as_str()))
        {
            return Err("cli_error_reason");
        }
        Ok(())
    }
}

impl CliReply {
    pub fn success(command: &str, data: NativeData) -> Self {
        Self {
            schema: CLI_SCHEMA.into(),
            ok: true,
            command: command.into(),
            id: None,
            data: Some(data.into_value()),
            error: None,
        }
    }

    pub fn failure(command: &str, error: CliError, data: Option<NativeData>) -> Self {
        Self {
            schema: CLI_SCHEMA.into(),
            ok: false,
            command: command.into(),
            id: None,
            data: data.map(NativeData::into_value),
            error: Some(error),
        }
    }

    pub fn with_id(mut self, id: &str) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Decode one document and check the rules the types cannot express.
    pub fn decode(text: &str) -> anyhow::Result<Self> {
        let reply: Self = serde_json::from_str(text)?;
        reply.validate().map_err(anyhow::Error::msg)?;
        Ok(reply)
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.schema != CLI_SCHEMA {
            return Err("cli_reply_schema");
        }
        if !command_path(&self.command) {
            return Err("cli_reply_command");
        }
        if self
            .id
            .as_deref()
            .is_some_and(|id| id.is_empty() || id.len() > MAX_REPLY_ID_BYTES)
        {
            return Err("cli_reply_id");
        }
        match (&self.error, self.ok) {
            (None, true) if self.data.is_some() => Ok(()),
            (None, _) => Err("cli_reply_outcome"),
            (Some(_), true) => Err("cli_reply_outcome"),
            (Some(error), false) => {
                if error.reason.is_some() && (self.data.is_some() || self.id.is_none()) {
                    return Err("cli_reply_closing_line");
                }
                error.validate()
            }
        }
    }

    /// The compact single-line encoding written to stdout.
    pub fn to_line(&self) -> String {
        // A reply holds only strings, numbers and JSON values, so it encodes.
        serde_json::to_string(self).unwrap_or_else(|_| {
            format!(r#"{{"schema":"{CLI_SCHEMA}","ok":false,"command":"airk","error":{{"code":"internal","retryable":false,"message":"reply encoding failed"}}}}"#)
        })
    }

    /// Write the reply as one line and flush.
    pub fn write(&self, out: &mut dyn Write) -> std::io::Result<()> {
        writeln!(out, "{}", self.to_line())?;
        out.flush()
    }
}

/// A command's typed failure before encoding: the exit class stays with the
/// process status and never enters the document.
#[derive(Clone, Debug, PartialEq)]
pub struct CliFailure {
    pub class: ExitClass,
    pub error: Box<CliError>,
    pub data: Option<NativeData>,
}

/// A control client's failure, with its native response as the kept data.
impl From<super::ErrorLine> for CliFailure {
    fn from(line: super::ErrorLine) -> Self {
        let mut error = CliError::new(&line.code, line.retryable, &line.message);
        error.retry_after_ms = line.retry_after_ms;
        Self {
            class: line.class,
            error: Box::new(error),
            data: line
                .native
                .and_then(|native| NativeData::document(native).ok()),
        }
    }
}

impl CliFailure {
    pub fn new(class: ExitClass, error: CliError) -> Self {
        Self {
            class,
            error: Box::new(error),
            data: None,
        }
    }

    /// An invalid request (exit 2).
    pub fn usage(code: &str, message: &str) -> Self {
        Self::new(ExitClass::Usage, CliError::new(code, false, message))
    }

    pub fn with_hint(mut self, hint: &str) -> Self {
        self.error.hint = Some(bounded(hint));
        self
    }

    pub fn with_data(mut self, data: NativeData) -> Self {
        self.data = Some(data);
        self
    }

    pub fn reply(&self, command: &str) -> CliReply {
        CliReply::failure(command, (*self.error).clone(), self.data.clone())
    }
}

fn bounded(text: &str) -> String {
    text.chars().take(MAX_ERROR_MESSAGE_CHARS).collect()
}

fn stable_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= MAX_ERROR_CODE_BYTES
        && code
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

/// Lower-case words of letters, digits and `-`, separated by single spaces.
fn command_path(command: &str) -> bool {
    !command.is_empty()
        && command.len() <= MAX_COMMAND_BYTES
        && command.split(' ').all(|word| {
            !word.is_empty()
                && word
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
}

#[cfg(test)]
mod tests;
