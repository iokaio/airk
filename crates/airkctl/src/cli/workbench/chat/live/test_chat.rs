// SPDX-License-Identifier: Apache-2.0
//! A console with an isolated owner and scope for permission and turn tests.

use super::*;
use std::{path::Path, time::Instant};

pub(super) fn console_with_active_turn(
    root: &Path,
    cursor: &WorkbenchTurnCursor,
    packet: Incarnation,
) -> Chat {
    let renew_at = Instant::now() + Duration::from_secs(3600);
    Chat {
        owner: Owner::fixture(cursor.owner_id),
        scope: Scope::fixture(root.join("no-service"), renew_at),
        conversation: cursor.conversation_id,
        draft: TurnDraft {
            revision: Incarnation::from_bytes([5; 16]),
            read_scope_id: "ab".repeat(32).parse().unwrap(),
            destination: "Fictional chat route".into(),
            prompt: "Keep this chat draft".into(),
            context_enabled: false,
            attachment_budget_bytes: Some(512),
            history: Vec::new(),
            skill: None,
            evidence: Vec::new(),
        },
        edits: DraftEdits::default(),
        project: QueryProject {
            id: "prj_11111111111111111111111111111111".parse().unwrap(),
            name: "Fixture project".into(),
            definition_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
            scope_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
            defaults_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
            default_indexes: Vec::new(),
            description: None,
        },
        indexes: Vec::new(),
        adapter: "fixture".into(),
        permission: None,
        startup_notice: None,
        scope_notice: None,
        mode: Some(ConsoleEditMode::ReadOnly),
        allow_subagents: false,
        pending: BTreeMap::new(),
        permission_menu: Vec::new(),
        record_query: None,
        trail_query: None,
        record_addresses: Vec::new(),
        transfer_pending: None,
        children: BTreeMap::new(),
        clients: Vec::new(),
        retained_result: None,
        cases: cases::CaseReview::default(),
        turn_activity: None,
        decision: Default::default(),
        search: search::SearchPage::default(),
        search_scoring_disabled: false,
        help: help::Help::default(),
        unverified: Default::default(),
        screen: None,
        working_directory: root.display().to_string(),
        folder_name: None,
        write_root_enforced: false,
        review: None,
        confirmation: None,
        active: Some(Active {
            click: cursor.click_id,
            packet,
            cursor: Some(cursor.clone()),
            recorded: false,
        }),
    }
}
