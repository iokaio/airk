// SPDX-License-Identifier: Apache-2.0
//! The bookmarked Project route has no browser auth session. Keep only the
//! native grants associated with bounded, issued evidence continuations.
use super::{ControlResponse, SelectionHold, SelectionScopeRef, WindowScopeSelection};
use serde_json::Value;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

const MAX_CURSORS: usize = 32;
const MAX_CURSOR_BYTES: usize = 32_768;

#[derive(Clone, Default)]
pub(in crate::admin_plane) struct Cursors(Arc<Mutex<VecDeque<Entry>>>);

struct Entry {
    token: String,
    tool: String,
    scope: WindowScopeSelection,
    grant: SelectionScopeRef,
    hold: Arc<SelectionHold>,
}

impl Cursors {
    pub(super) fn lookup(
        &self,
        encoded: Option<&Value>,
        tool: &str,
        scope: &WindowScopeSelection,
        checked: &SelectionScopeRef,
    ) -> Option<(SelectionScopeRef, Arc<SelectionHold>)> {
        let token = encoded?
            .as_str()
            .filter(|token| token.len() <= MAX_CURSOR_BYTES)?;
        let entries = self.0.lock().ok()?;
        let entry = entries.iter().find(|entry| {
            entry.token == token
                && entry.tool == tool
                && &entry.scope == scope
                && entry.grant.scope_identity == checked.scope_identity
                && entry.grant.catalog_revision == checked.catalog_revision
                && entry.grant.service_instance == checked.service_instance
        })?;
        Some((entry.grant, Arc::clone(&entry.hold)))
    }

    pub(super) fn retain(
        &self,
        response: &ControlResponse,
        tool: &str,
        scope: WindowScopeSelection,
        grant: SelectionScopeRef,
        hold: &Arc<SelectionHold>,
    ) {
        let Some(token) = cursor(response) else {
            return;
        };
        let Ok(mut entries) = self.0.lock() else {
            return;
        };
        if entries.iter().any(|entry| {
            entry.token == token
                && entry.tool == tool
                && entry.scope == scope
                && entry.grant == grant
        }) {
            return;
        }
        let evicted = (entries.len() >= MAX_CURSORS)
            .then(|| entries.pop_front())
            .flatten();
        entries.push_back(Entry {
            token,
            tool: tool.to_owned(),
            scope,
            grant,
            hold: Arc::clone(hold),
        });
        // Eviction can revoke a native grant. Release the cursor lock first.
        drop(entries);
        drop(evicted);
    }
}

fn cursor(response: &ControlResponse) -> Option<String> {
    let ControlResponse::ToolResult { result } = response else {
        return None;
    };
    if result["isError"] == true {
        return None;
    }
    let cursor = if let Some(token) = result["structuredContent"]["cursor"].as_str() {
        token.to_owned()
    } else if result.get("structuredContent").is_some() {
        return None;
    } else {
        let text = result["content"][0]["text"].as_str()?;
        let body: Value = serde_json::from_str(text).ok()?;
        body["cursor"].as_str()?.to_owned()
    };
    (!cursor.is_empty() && cursor.len() <= MAX_CURSOR_BYTES).then_some(cursor)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::admin_plane::SelectionAuthority;
    use airk_core::{
        identity::{Incarnation, Sha256Digest},
        index_catalog::CatalogRevision,
        scoped_reads::SelectionOwnerKind,
    };
    use serde_json::json;

    #[test]
    fn browser_evidence_cursor_binds_selection_operation_and_capacity() {
        let cursors = Cursors::default();
        let scope = WindowScopeSelection {
            namespace: Incarnation::from_bytes([1; 16]),
            expected_catalog_revision: CatalogRevision::INITIAL,
            project_ids: Vec::new(),
            index_ids: Vec::new(),
        };
        let mut grant = SelectionScopeRef {
            owner: SelectionOwnerKind::Admin,
            grant_nonce: Incarnation::from_bytes([2; 16]),
            service_instance: Incarnation::from_bytes([3; 16]),
            scope_identity: Sha256Digest::from_bytes([4; 32]),
            catalog_revision: CatalogRevision::INITIAL,
        };
        let revoked = Arc::new(Mutex::new(Vec::new()));
        let authority = SelectionAuthority {
            register: Arc::new(|_| true),
            revoke: Arc::new({
                let revoked = Arc::clone(&revoked);
                move |nonces| revoked.lock().unwrap().extend(nonces)
            }),
        };
        for offset in 0..=MAX_CURSORS {
            grant.grant_nonce = Incarnation::from_bytes([offset as u8; 16]);
            let hold = Arc::new(SelectionHold {
                authority: authority.clone(),
                nonce: grant.grant_nonce,
            });
            let result = ControlResponse::ToolResult {
                result: json!({
                    "isError": false, "structuredContent": { "cursor": offset.to_string() },
                }),
            };
            cursors.retain(&result, "list_files", scope.clone(), grant, &hold);
        }
        assert_eq!(*revoked.lock().unwrap(), [Incarnation::from_bytes([0; 16])]);
        let issued = json!(MAX_CURSORS.to_string());
        assert!(
            cursors
                .lookup(Some(&json!("0")), "list_files", &scope, &grant)
                .is_none()
        );
        assert!(
            cursors
                .lookup(Some(&issued), "outline", &scope, &grant)
                .is_none()
        );
        let mut foreign = scope.clone();
        foreign.namespace = Incarnation::from_bytes([5; 16]);
        assert!(
            cursors
                .lookup(Some(&issued), "list_files", &foreign, &grant)
                .is_none()
        );
        assert_eq!(
            cursors
                .lookup(Some(&issued), "list_files", &scope, &grant)
                .unwrap()
                .0,
            grant
        );
    }
}
