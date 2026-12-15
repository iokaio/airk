// SPDX-License-Identifier: Apache-2.0
//! Receipt recovery for the HTTP and framed views of reviewed fixture mutations.

use anyhow::{Result, bail, ensure};
use serde_json::Value;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub enum Review<'a> {
    Catalog {
        preview: &'a Value,
        request: &'a Value,
        preview_digest: &'a Value,
    },
    Setup {
        request: &'a Value,
        request_digest: &'a Value,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum State {
    Applied,
    Unprepared,
    Pending,
}

impl<'a> Review<'a> {
    pub fn catalog(preview: &'a Value, request: &'a Value, preview_digest: &'a Value) -> Self {
        Self::Catalog {
            preview,
            request,
            preview_digest,
        }
    }

    pub fn setup(result: &'a Value) -> Self {
        Self::Setup {
            request: &result["draft"]["request"],
            request_digest: &result["request_digest"],
        }
    }

    fn request_digest(self) -> &'a Value {
        match self {
            Self::Catalog { preview, .. } => &preview["request_digest"],
            Self::Setup { request_digest, .. } => request_digest,
        }
    }

    pub fn recover(self, envelope: &Value) -> Result<bool> {
        let error = &envelope["error"];
        let code = match self {
            Self::Catalog { .. } => "catalog_apply_outcome_unknown",
            Self::Setup { .. } => "catalog_index_setup_outcome_unknown",
        };
        if error["code"] != code {
            return Ok(error["code"] == super::registry::UNKNOWN);
        }
        let native = &error["native"];
        // The review token restores the original caller/key on both Admin routes.
        // The native digest binds both fields even though the public projection redacts them.
        ensure!(
            native["status"] == "catalog_outcome_unknown"
                && native["code"] == code
                && self.request_digest().is_string()
                && native["request_digest"] == *self.request_digest(),
            "crossed unknown review outcome: {envelope}"
        );
        Ok(true)
    }

    pub fn state(self, status: u16, envelope: &Value) -> Result<State> {
        if status != 200 || envelope["ok"] != true {
            self.recover(envelope)?;
            return Ok(State::Pending);
        }
        let result = &envelope["result"];
        match self {
            Self::Catalog {
                preview,
                request,
                preview_digest,
            } => {
                let receipt = &result["receipt"];
                let fence = &result["fence"];
                if result["status"] == "catalog_receipt_unprepared" {
                    ensure!(
                        result["request"] == *request
                            && self.request_digest().is_string()
                            && result["request_digest"] == *self.request_digest(),
                        "crossed unprepared catalog receipt: {envelope}"
                    );
                    return Ok(State::Unprepared);
                }
                if result["status"] != "catalog_receipt" {
                    return Ok(State::Pending);
                }
                if fence["state"] == "pending" || fence["state"] == "applied" {
                    ensure!(
                        fence["value"]["request"] == *request
                            && fence["value"]["preview_digest"] == *preview_digest,
                        "crossed catalog fence: {envelope}"
                    );
                }
                if receipt.is_null() {
                    return Ok(State::Pending);
                }
                ensure!(
                    receipt["operation_id"].is_string()
                        && self.request_digest().is_string()
                        && receipt["request_digest"] == *self.request_digest()
                        && receipt["catalog_revision"] == preview["next_revision"]
                        && receipt["authority_fence_required"]
                            == preview["authority_fence_required"],
                    "crossed catalog receipt: {envelope}"
                );
                if preview["authority_fence_required"] == false
                    || (fence["state"] == "applied" && fence["value"]["metadata"] == *receipt)
                {
                    return Ok(State::Applied);
                }
            }
            Self::Setup {
                request,
                request_digest,
            } if result["status"] == "catalog_index_setup_receipt" => {
                let receipt = &result["receipt"];
                if !receipt.is_null() {
                    ensure!(
                        receipt["request"] == *request
                            && request_digest.is_string()
                            && receipt["request_digest"] == *request_digest
                            && receipt["operation_id"].is_string(),
                        "crossed setup receipt: {envelope}"
                    );
                    if receipt["stage"] == "ready" {
                        return Ok(State::Applied);
                    }
                }
            }
            Self::Setup { .. } => {}
        }
        Ok(State::Pending)
    }
}

pub fn poll(
    review: Review<'_>,
    apply: &Value,
    replies: impl IntoIterator<Item = Result<(u16, Value)>>,
) -> Result<Option<Value>> {
    let mut last = None;
    let mut failure = None;
    for reply in replies {
        match reply {
            Ok((status, envelope)) => match review.state(status, &envelope)? {
                State::Applied => return Ok(Some(envelope)),
                State::Unprepared => return Ok(None),
                State::Pending => last = Some(envelope),
            },
            Err(error) => failure = Some(format!("{error:#}")),
        }
    }
    let last = last.unwrap_or(Value::Null);
    bail!(
        "reviewed mutation did not settle: apply={apply}; last receipt reply={last}; receipt read error={failure:?}"
    )
}

pub fn replies(
    until: Instant,
    mut observe: impl FnMut() -> Result<(u16, Value)>,
) -> impl Iterator<Item = Result<(u16, Value)>> {
    let mut first = true;
    std::iter::from_fn(move || {
        if !first {
            let delay = Duration::from_millis(25);
            if Instant::now() + delay >= until {
                return None;
            }
            std::thread::sleep(delay);
        }
        first = false;
        if Instant::now() >= until {
            return None;
        }
        Some(match observe() {
            Ok((_, envelope)) if Instant::now() >= until => Err(anyhow::anyhow!(
                "receipt arrived after the deadline: {envelope}"
            )),
            reply => reply,
        })
    })
}
