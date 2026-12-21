// SPDX-License-Identifier: Apache-2.0
//! Evidence for a browser that the owner's account signed in.
//!
//! The plane admits the session, narrows the call to its own time and holds both
//! through delivery. This hook only reads as the owner, like the protected pipe.
//! No other loopback route reaches it.
use super::{State, evidence_read, location_tree};
use airk_core::{read_scope::ReadAudience, service::ControlResponse};
use airk_https::admin_plane::BrowserEvidenceRead;
use airk_mcp::read_attempt::ReadAttemptContext;
use std::sync::Arc;

pub(super) async fn response(
    state: &Arc<State>,
    read: BrowserEvidenceRead,
    context: ReadAttemptContext,
) -> ControlResponse {
    match read {
        BrowserEvidenceRead::Read(request) => {
            evidence_read::response(state, *request, context, ReadAudience::Owner).await
        }
        BrowserEvidenceRead::Locations(request) => {
            location_tree::response(state, *request, context).await
        }
    }
}
