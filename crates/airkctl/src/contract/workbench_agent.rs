// SPDX-License-Identifier: Apache-2.0
//! Closed coordinator requests and observations on the private Workbench channel.

use super::{MAX_INVOKE_DEADLINE_MS, MAX_INVOKE_STDIN_BYTES, schema::incarnation};
use airk_core::{
    identity::Incarnation,
    service_events::workbench_lifecycle::{
        WorkbenchChildSnapshot, WorkbenchTerminalKind, WorkbenchTurnPhase,
    },
};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

pub const WORKBENCH_AGENT_PROTOCOL: u32 = 1;

fn protocol_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type": "integer", "const": WORKBENCH_AGENT_PROTOCOL})
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchAgentRequestFrame {
    #[schemars(schema_with = "protocol_schema")]
    pub protocol: u32,
    #[schemars(schema_with = "incarnation")]
    pub id: Incarnation,
    pub request: WorkbenchAgentRequest,
}

impl WorkbenchAgentRequestFrame {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.protocol != WORKBENCH_AGENT_PROTOCOL {
            return Err("workbench_protocol_mismatch");
        }
        nonzero(self.id)?;
        self.request.validate()
    }
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkbenchAgentRequest {
    Start {
        adapter_id: String,
        #[schemars(schema_with = "incarnation")]
        child_request_id: Incarnation,
        prompt: String,
    },
    Send {
        #[schemars(schema_with = "incarnation")]
        child_id: Incarnation,
        #[schemars(schema_with = "incarnation")]
        message_id: Incarnation,
        message: String,
    },
    Read {
        #[schemars(schema_with = "incarnation")]
        child_id: Incarnation,
        #[serde(skip_serializing_if = "Option::is_none")]
        cursor: Option<WorkbenchChildCursor>,
    },
    Wait {
        #[schemars(schema_with = "incarnation")]
        child_id: Incarnation,
        #[schemars(range(min = 1, max = MAX_INVOKE_DEADLINE_MS))]
        deadline_ms: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        cursor: Option<WorkbenchChildCursor>,
    },
    Stop {
        #[schemars(schema_with = "incarnation")]
        child_id: Incarnation,
    },
    List {},
}

impl WorkbenchAgentRequest {
    pub fn validate(&self) -> Result<(), &'static str> {
        const INVALID: &str = "workbench_invalid_request";
        match self {
            Self::Start {
                adapter_id,
                child_request_id,
                prompt,
            } => {
                nonzero(*child_request_id)?;
                if adapter_id.is_empty()
                    || adapter_id.len() > 32
                    || !adapter_id.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                    })
                    || prompt.trim().is_empty()
                    || prompt.len() > MAX_INVOKE_STDIN_BYTES
                {
                    return Err(INVALID);
                }
            }
            Self::Send {
                child_id,
                message_id,
                message,
            } => {
                nonzero(*child_id)?;
                nonzero(*message_id)?;
                if message.trim().is_empty() || message.len() > MAX_INVOKE_STDIN_BYTES {
                    return Err(INVALID);
                }
            }
            Self::Read { child_id, cursor } => validate_cursor(*child_id, cursor.as_ref())?,
            Self::Wait {
                child_id,
                deadline_ms,
                cursor,
            } => {
                validate_cursor(*child_id, cursor.as_ref())?;
                if !(1..=MAX_INVOKE_DEADLINE_MS).contains(deadline_ms) {
                    return Err(INVALID);
                }
            }
            Self::Stop { child_id } => nonzero(*child_id)?,
            Self::List {} => {}
        }
        Ok(())
    }
}

fn nonzero(value: Incarnation) -> Result<(), &'static str> {
    if value.as_bytes() == &[0; 16] {
        return Err("workbench_invalid_request");
    }
    Ok(())
}

fn validate_cursor(
    child_id: Incarnation,
    cursor: Option<&WorkbenchChildCursor>,
) -> Result<(), &'static str> {
    nonzero(child_id)?;
    if let Some(cursor) = cursor {
        nonzero(cursor.owner_id)?;
        nonzero(cursor.conversation_id)?;
        nonzero(cursor.click_id)?;
        nonzero(cursor.parent_process_owner_id)?;
        if cursor.child_id != child_id || cursor.sequence == 0 {
            return Err("workbench_invalid_request");
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchChildCursor {
    #[schemars(schema_with = "incarnation")]
    pub owner_id: Incarnation,
    #[schemars(schema_with = "incarnation")]
    pub conversation_id: Incarnation,
    #[schemars(schema_with = "incarnation")]
    pub click_id: Incarnation,
    #[schemars(schema_with = "incarnation")]
    pub parent_process_owner_id: Incarnation,
    #[schemars(schema_with = "incarnation")]
    pub child_id: Incarnation,
    #[schemars(range(min = 1))]
    pub sequence: u32,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkbenchChildEvent {
    Child {
        cursor: WorkbenchChildCursor,
        child: Box<WorkbenchChildSnapshot>,
    },
    Output {
        cursor: WorkbenchChildCursor,
        text: String,
    },
}

impl WorkbenchChildEvent {
    pub fn cursor(&self) -> &WorkbenchChildCursor {
        match self {
            Self::Child { cursor, .. } | Self::Output { cursor, .. } => cursor,
        }
    }
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchAgentReplyFrame {
    #[schemars(schema_with = "protocol_schema")]
    pub protocol: u32,
    #[schemars(schema_with = "incarnation")]
    pub id: Incarnation,
    pub outcome: WorkbenchAgentOutcome,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkbenchAgentOutcome {
    Child {
        child: Box<WorkbenchChildSnapshot>,
    },
    ChildRead {
        child: Box<WorkbenchChildSnapshot>,
        events: Vec<WorkbenchChildEvent>,
        #[serde(deserialize_with = "required_cursor")]
        #[schemars(required, schema_with = "nullable_cursor")]
        next_cursor: Option<WorkbenchChildCursor>,
        gap: bool,
    },
    Children {
        children: Vec<WorkbenchChildSnapshot>,
    },
    Refused {
        code: String,
        retryable: bool,
    },
}

fn required_cursor<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<WorkbenchChildCursor>, D::Error> {
    Option::deserialize(input)
}

fn nullable_cursor(generator: &mut SchemaGenerator) -> Schema {
    generator.subschema_for::<Option<WorkbenchChildCursor>>()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChildDisplayState {
    Working,
    NeedsYou,
    Done,
    Blocked,
    Idle,
}

impl ChildDisplayState {
    pub fn for_child(child: &WorkbenchChildSnapshot) -> Self {
        match child.phase {
            WorkbenchTurnPhase::Admitted
            | WorkbenchTurnPhase::Acknowledged
            | WorkbenchTurnPhase::Streaming => Self::Working,
            WorkbenchTurnPhase::WaitingForApproval => Self::NeedsYou,
            WorkbenchTurnPhase::Uncertain => Self::Blocked,
            WorkbenchTurnPhase::Terminal => match child.terminal_kind {
                Some(WorkbenchTerminalKind::Completed) => Self::Done,
                Some(WorkbenchTerminalKind::Cancelled) => Self::Idle,
                _ => Self::Blocked,
            },
        }
    }
}
