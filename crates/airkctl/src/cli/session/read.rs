// SPDX-License-Identifier: Apache-2.0
//! Evidence reads relayed for the editor window (read contract, section 5).
//!
//! The session process is a direct connection of the same account on the
//! protected pipe. A relayed read therefore names its base and reads as the
//! owner, like the public CLI. The frame holds the native request without
//! `usage_client` and `read_attempt`: this process sets both, and a frame that
//! supplies either one is malformed. So is a frame that names a member twice,
//! at any depth: the later value would silently replace the reviewed one. No
//! request field names an audience or a grant.
use airk_core::search_expression::SearchExpressionRequest;
use airk_core::{
    evidence_read::{EvidenceOperation, EvidenceResult},
    identity::Incarnation,
    read_attempt::{ReadAttemptBudget, read_budget_for_tool},
    service::{ControlMethod, ControlResponse},
    usage::ClientFamily,
};
use serde::{
    Deserialize, Deserializer,
    de::{Error, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Map, Value};
use std::{collections::HashSet, fmt};

/// The members only this process may set.
const SESSION_OWNED: [&str; 2] = ["usage_client", "read_attempt"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    id: Incarnation,
    request: Request,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Control { method: Method },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Method {
    EvidenceRead {
        request: Map<String, Value>,
    },
    LocationTree {
        request: Map<String, Value>,
    },
    #[serde(rename = "airk.search-expression/1")]
    SearchExpression {
        request: Box<SearchExpressionRequest>,
    },
}

/// Any JSON value whose objects name each member once.
struct Distinct;

impl<'de> Deserialize<'de> for Distinct {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(Self)
    }
}

impl<'de> Visitor<'de> for Distinct {
    type Value = Self;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JSON with distinct members")
    }
    fn visit_bool<E>(self, _: bool) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_i64<E>(self, _: i64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_u64<E>(self, _: u64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_f64<E>(self, _: f64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_str<E>(self, _: &str) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_unit<E>(self) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Self, A::Error> {
        while items.next_element::<Self>()?.is_some() {}
        Ok(self)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut members: A) -> Result<Self, A::Error> {
        let mut names = HashSet::new();
        while let Some(name) = members.next_key::<String>()? {
            members.next_value::<Self>()?;
            if !names.insert(name) {
                return Err(A::Error::custom("a member is named twice"));
            }
        }
        Ok(self)
    }
}

/// One admitted read. Its attempt is a placeholder until [`Relayed::attempt`].
pub(super) struct Relayed {
    method: ControlMethod,
    allowance_ms: u64,
}

impl Relayed {
    /// The operation's own native allowance, counted from the frame's receipt.
    pub(super) fn allowance_ms(&self) -> u64 {
        self.allowance_ms
    }

    /// The native request with the time that is left of the original
    /// allowance, and the test for its answers: its own reply, a refusal or a
    /// retry.
    pub(super) fn attempt(
        mut self,
        live: ReadAttemptBudget,
    ) -> (ControlMethod, fn(&ControlResponse) -> bool) {
        let answers: fn(&ControlResponse) -> bool = match &mut self.method {
            ControlMethod::EvidenceRead { request } => {
                request.read_attempt = live;
                match &request.operation {
                    EvidenceOperation::Search(_) => |response| {
                        evidence(response, |result| {
                            matches!(result, EvidenceResult::Search(_))
                        })
                    },
                    EvidenceOperation::Read(_) => |response| {
                        evidence(response, |result| matches!(result, EvidenceResult::Read(_)))
                    },
                    EvidenceOperation::Overview(_) => |response| {
                        evidence(response, |result| {
                            matches!(result, EvidenceResult::Overview(_))
                        })
                    },
                    EvidenceOperation::Map(_) => |response| {
                        evidence(response, |result| matches!(result, EvidenceResult::Map(_)))
                    },
                    EvidenceOperation::Verify(_) => |response| {
                        evidence(response, |result| {
                            matches!(result, EvidenceResult::Verify(_))
                        })
                    },
                }
            }
            ControlMethod::LocationTree { request } => {
                request.read_attempt = live;
                |response| {
                    matches!(response, ControlResponse::LocationTree { .. }) || ended(response)
                }
            }
            _ => unreachable!("only a read is decoded here"),
        };
        (self.method, answers)
    }
}

/// A refusal or a retry, which either method may answer.
fn ended(response: &ControlResponse) -> bool {
    matches!(
        response,
        ControlResponse::Failure { .. } | ControlResponse::Retry(_)
    )
}

/// The result of the operation that was asked, or how the read ended.
fn evidence(response: &ControlResponse, own: fn(&EvidenceResult) -> bool) -> bool {
    match response {
        ControlResponse::EvidenceRead { reply } => own(&reply.result),
        ControlResponse::EvidenceReadFailed { .. } => true,
        other => ended(other),
    }
}

/// The read of a frame that is not an ordinary session request. `None` when
/// the frame is no read, or when its body is malformed: the caller answers
/// both as an invalid request.
pub(super) fn decode(raw: &str) -> Option<(Incarnation, super::Work)> {
    let Frame {
        id,
        request: Request::Control { method },
    } = serde_json::from_str(raw).ok()?;
    serde_json::from_str::<Distinct>(raw).ok()?;
    let owned =
        |request: &Map<String, Value>| SESSION_OWNED.iter().any(|m| request.contains_key(*m));
    let unset = serde_json::to_value(ReadAttemptBudget {
        schema: 1,
        request_id: id,
        clock: crate::cli::read_context::native_clock(),
        expires_monotonic_ns: 0,
        remaining_ns: 0,
        native_retry_expires_monotonic_ns: None,
    })
    .ok()?;
    let method = match method {
        Method::EvidenceRead { mut request } if !owned(&request) => {
            request.insert("read_attempt".into(), unset);
            request.insert(
                "usage_client".into(),
                serde_json::to_value(ClientFamily::Vscode).ok()?,
            );
            ControlMethod::EvidenceRead {
                request: serde_json::from_value(Value::Object(request)).ok()?,
            }
        }
        Method::LocationTree { mut request } if !owned(&request) => {
            request.insert("read_attempt".into(), unset);
            ControlMethod::LocationTree {
                request: serde_json::from_value(Value::Object(request)).ok()?,
            }
        }
        Method::SearchExpression { request } => {
            return Some((id, super::Work::Expression(request)));
        }
        _ => return None,
    };
    let tool = match &method {
        ControlMethod::EvidenceRead { request } => request.operation.tool(),
        _ => airk_core::location_tree::TREE_OPERATION,
    };
    let allowance_ms = u64::try_from(read_budget_for_tool(tool).as_millis()).ok()?;
    Some((
        id,
        super::Work::Read(Box::new(Relayed {
            method,
            allowance_ms,
        })),
    ))
}
