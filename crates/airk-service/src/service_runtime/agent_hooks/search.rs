// SPDX-License-Identifier: Apache-2.0
//! Proof that a particular index reply completed inside the requested page.

use airk_core::agent_assist::tools::{FIND_SCHEMA, FindReply, Outcome};
use serde_json::Value;

/// Decode the typed body of a canonical find reply. The scoped read adds
/// these transport annotations separately from the search evidence.
pub(super) fn decode_reply(value: Value) -> Option<FindReply> {
    decode_scoped_body(value)
}

pub(super) fn decode_scoped_body<T: serde::de::DeserializeOwned>(mut value: Value) -> Option<T> {
    let fields = value.as_object_mut()?;
    for field in ["read_scope", "request_id", "scope_observation"] {
        fields.remove(field);
    }
    serde_json::from_value(value).ok()
}

pub(super) struct CompleteSearch<'a> {
    reply: &'a FindReply,
}

impl<'a> CompleteSearch<'a> {
    pub(super) fn reply(&self) -> &'a FindReply {
        self.reply
    }
}

#[must_use = "incomplete search evidence cannot support an absence claim"]
pub(super) enum SearchCompleteness<'a> {
    Complete(CompleteSearch<'a>),
    Incomplete,
}

pub(super) fn classify(reply: &FindReply, requested_limit: usize) -> SearchCompleteness<'_> {
    if reply.schema == FIND_SCHEMA
        && reply.outcome != Outcome::NotIndexed
        && reply.dropped == 0
        && reply.limit_reached.is_none()
        && reply.total == reply.results.len()
        && reply.results.len() < requested_limit
    {
        SearchCompleteness::Complete(CompleteSearch { reply })
    } else {
        SearchCompleteness::Incomplete
    }
}

#[cfg(test)]
mod tests;
