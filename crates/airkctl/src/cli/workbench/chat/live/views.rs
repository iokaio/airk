// SPDX-License-Identifier: Apache-2.0
//! Read-only projections and focused rows for the foreground console.
use super::{
    COMMANDS, Chat, draft,
    search::SearchPage,
    terminal::{Region, Screen},
};
use std::fmt::Write;

#[derive(Default)]
pub(super) struct Panels {
    pub label: &'static str,
    pub body: String,
    pub side: Option<(&'static str, String)>,
    pub footer: Option<&'static str>,
    pub choices: Vec<Choice>,
    pub main_lines: Vec<PanelLine>,
    pub side_lines: Vec<PanelLine>,
    pub revision_notice: Option<&'static str>,
}

#[derive(Clone)]
pub(super) struct PanelLine {
    pub badge: Option<&'static str>,
    pub could_not_verify: bool,
    pub text: String,
}

impl PanelLine {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            badge: None,
            text: text.into(),
            could_not_verify: false,
        }
    }

    pub fn tagged(badge: &'static str, text: impl Into<String>) -> Self {
        Self {
            badge: Some(badge),
            text: text.into(),
            could_not_verify: false,
        }
    }

    pub fn plain(lines: &[Self]) -> String {
        lines
            .iter()
            .map(|line| match line.badge {
                Some(badge) if line.could_not_verify => {
                    format!("{badge} · Could not verify · {}", line.text)
                }
                Some(badge) => format!("{badge} · {}", line.text),
                None => line.text.clone(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub(super) struct Choice {
    pub label: String,
    pub detail: String,
    pub command: String,
}

fn permission_target<'a>(path: Option<&'a str>, root: Option<&str>) -> &'a str {
    path.map(|path| {
        root.and_then(|root| std::path::Path::new(path).strip_prefix(root).ok())
            .filter(|p| !p.as_os_str().is_empty())
            .and_then(|p| p.to_str())
            .unwrap_or(path)
    })
    .unwrap_or("Target unavailable")
}

fn permission_boundary(outside: Option<bool>) -> &'static str {
    match outside {
        Some(true) => "Outside the intended write folder",
        Some(false) => "Inside the intended write folder",
        None => "Target scope unknown",
    }
}

impl Panels {
    pub fn screen<'a>(
        &'a self,
        view: &'a str,
        header: &'a str,
        body: &'a str,
        selected: usize,
    ) -> Screen<'a> {
        let mut screen = Screen::new(view, header, self.label, body);
        screen.main_lines = &self.main_lines;
        screen.side_lines = &self.side_lines;
        screen.revision_notice = self.revision_notice;
        screen.side = self
            .side
            .as_ref()
            .map(|(label, text)| Region { label, text });
        screen.detail = self
            .choices
            .get(selected)
            .and_then(|item| item.detail.split_once('\n'))
            .map(|(label, text)| Region { label, text });
        if let Some(footer) = self.footer {
            screen.footer = footer;
        }
        screen
    }

    pub fn list(&self, selected: usize) -> String {
        if self.choices.is_empty() {
            return self.body.clone();
        }
        let mut out = self.body.clone();
        let start = selected.saturating_sub(1);
        let end = (start + 4).min(self.choices.len());
        let _ = writeln!(
            out,
            "\nShowing {}–{} of {} · Up/Down selects",
            start + 1,
            end,
            self.choices.len()
        );
        for (index, item) in self.choices.iter().enumerate().take(end).skip(start) {
            let marker = if index == selected { ">" } else { " " };
            let _ = writeln!(out, "{marker} {}  {}", index + 1, item.label);
        }
        if let Some(item) = self.choices.get(selected)
            && !item.detail.contains('\n')
        {
            let _ = write!(out, "\n{}", item.detail);
        }
        out
    }

    pub fn permissions(chat: &Chat) -> Self {
        use super::WorkbenchOwnerEvent::PermissionRequest;
        let mut choices = Vec::new();
        let multiple = chat.pending.len() > 1;
        for event in chat.pending.values() {
            if let PermissionRequest {
                permission_id,
                action,
                target_path,
                target_root,
                outside_write_root,
                options,
                ..
            } = event
            {
                let name = permission_target(target_path.as_deref(), target_root.as_deref());
                let boundary = permission_boundary(*outside_write_root);
                for opt in options {
                    choices.push(Choice {
                        label: opt.label.clone(),
                        detail: if multiple {
                            format!("Selected request\n{action} · {name}\n{boundary}")
                        } else {
                            String::new()
                        },
                        command: format!("/permission {permission_id} {}", opt.choice_id),
                    });
                }
            }
        }
        Self {
            label: "Permission request",
            body: if chat.pending.is_empty() {
                "No current permission requests.".into()
            } else {
                "Choose a response for the request.".into()
            },
            side: Some((
                "Permission level",
                chat.permission
                    .as_ref()
                    .map(|review| {
                        format!(
                            "{}\nRevision {:.8}",
                            super::permissions::summary(review),
                            review.policy.settings_revision
                        )
                    })
                    .unwrap_or_else(|| "Permission unavailable.".into()),
            )),
            choices,
            footer: Some("Up/Down Select  Enter Stage answer  F2 Run  F3 Full result  F1 Actions"),
            ..Self::default()
        }
    }

    pub fn children(chat: &Chat) -> Self {
        use crate::contract::workbench_agent::ChildDisplayState;
        let choices: Vec<_> = chat
            .children
            .values()
            .map(|child| {
                let state = match ChildDisplayState::for_child(child) {
                    ChildDisplayState::Working => "Working",
                    ChildDisplayState::NeedsYou => "Needs you",
                    ChildDisplayState::Done => "Done",
                    ChildDisplayState::Blocked => "Blocked",
                    ChildDisplayState::Idle => "Idle",
                };
                Choice {
                    label: format!("{} · {state}", super::agent_name(&child.adapter_id)),
                    detail: format!(
                        "Selected sub-agent\n{} · {state}\nParent turn {:.8}",
                        child.child_id,
                        child.parent_click_id.to_string()
                    ),
                    command: if matches!(
                        child.stop_status,
                        super::WorkbenchStopStatus::Running | super::WorkbenchStopStatus::Stopping
                    ) {
                        format!("/stop {}", child.child_id)
                    } else {
                        "/subagents".into()
                    },
                }
            })
            .collect();
        Self {
            label: "Sub-agents",
            body: if choices.is_empty() {
                "No sub-agents started.".into()
            } else {
                format!("{} observed sub-agents", choices.len())
            },
            side: Some((
                "Parent and admission",
                format!(
                    "Parent client: {}\nAllow sub-agents: {}\nOnly the selected client can start a child during its admitted turn.",
                    super::agent_name(&chat.adapter),
                    if chat.allow_subagents { "On" } else { "Off" }
                ),
            )),
            choices,
            footer: Some("Up/Down Select  Enter Stage action  F2 Run  F3 Full result  F1 Actions"),
            ..Self::default()
        }
    }

    pub fn palette(filter: &str) -> Self {
        let filter = filter.trim_start_matches('/').to_lowercase();
        let choices = COMMANDS
            .lines()
            .chain(draft::COMMANDS.lines())
            .filter(|line| line.starts_with('/') && line.to_lowercase().contains(&filter))
            .map(|line| {
                let (syntax, description) = line.split_once("  ").unwrap_or((line, ""));
                let command = syntax
                    .split_whitespace()
                    .take_while(|word| !word.contains(['<', '[', '|']))
                    .collect::<Vec<_>>()
                    .join(" ");
                Choice {
                    label: syntax.trim().to_owned(),
                    detail: description.trim().to_owned(),
                    command,
                }
            })
            .collect::<Vec<_>>();
        Self {
            label: "Commands",
            body: if choices.is_empty() {
                "No matching commands."
            } else {
                "Type to filter commands and descriptions."
            }
            .into(),
            footer: Some("Up/Down Select   Enter Place in composer   Esc Back   F10 Exit"),
            choices,
            ..Self::default()
        }
    }

    pub fn search(
        page: &SearchPage,
        unverified: &std::collections::BTreeSet<airk_core::index_catalog::IndexId>,
    ) -> Self {
        let mut body = format!(
            "Query: {}\n{} selectable passages",
            page.query,
            page.passages.len()
        );
        if page.cursor.is_some() {
            body.push_str(" · More results available (/more)");
        }
        if let Some(scoring) = &page.scoring {
            let _ = write!(
                body,
                "\n{}",
                super::super::super::scoring_order_text(scoring)
            );
        }
        let choices = page
            .display_positions()
            .into_iter()
            .map(|i| {
                let passage = &page.passages[i];
                let hit = &passage.hit;
                let location = format!(
                    "{}:{}–{}",
                    passage.origin.source_relative_path,
                    hit.citation.start_line,
                    hit.citation.end_line
                );
                Choice {
                    label: format!(
                        "{location}  ·  {:.8}{}",
                        passage.origin.publication.revision.to_string(),
                        if hit.truncated {
                            " · Excerpt truncated"
                        } else {
                            ""
                        }
                    ),
                    detail: format!(
                        "Selected passage · {}\n{}",
                        passage.index_name,
                        hit.text.trim_end()
                    ),
                    command: format!("/excerpt {}", i + 1),
                }
            })
            .collect();
        Self {
            label: "Indexed passages",
            body,
            choices,
            side: Some(("Search scope", page.coverage_with(unverified))),
            footer: Some(
                "Up/Down Select  Enter Open  F2 Run  F3 Full result  F1 Actions  PgUp/PgDn",
            ),
            ..Self::default()
        }
    }

    pub fn evidence(chat: &Chat) -> Self {
        use airk_core::workbench_packet::EvidenceOrigin;
        let choices = chat
            .draft
            .evidence
            .iter()
            .map(|item| {
                let origin = match &item.origin {
                    EvidenceOrigin::Source(source) => source.source_relative_path.clone(),
                    EvidenceOrigin::Screen(source) => {
                        source.screen_context.operation.tool().to_owned()
                    }
                };
                let state = if item.removed {
                    "Removed"
                } else if item.pinned {
                    "Pinned"
                } else {
                    "Selected"
                };
                Choice {
                    label: format!("{state} · {origin}"),
                    detail: format!("Evidence {}\n{}", item.id, item.original_text),
                    command: format!(
                        "/evidence {} {}",
                        if item.removed {
                            "restore"
                        } else if item.pinned {
                            "unpin"
                        } else {
                            "pin"
                        },
                        item.id
                    ),
                }
            })
            .collect();
        Self {
            label: "Evidence",
            side: Some(("Draft and destination", Self::draft_summary(chat))),
            body: format!(
                "Include context: {} · {} items",
                if chat.draft.context_enabled {
                    "On"
                } else {
                    "Off"
                },
                chat.draft.evidence.len()
            ),
            choices,
            footer: Some(
                "Up/Down Select  Enter Stage pin/restore action  F2 Run  F3 Full result  F1 Actions",
            ),
            ..Self::default()
        }
    }

    fn draft_summary(chat: &Chat) -> String {
        let mode = chat.edit_mode_label();
        let mut text = format!(
            "{} · {mode}\n{}",
            super::agent_name(&chat.adapter),
            chat.draft.destination
        );
        if let Some(skill) = &chat.draft.skill {
            let _ = write!(text, "\nSkill: {}", skill.name);
        }
        if let Some(review) = &chat.review {
            let _ = write!(
                text,
                "\nReady preview · {} / {} UTF-8 attachment bytes\n{} omitted locally",
                review.receipt.attachment_bytes,
                review.receipt.attachment_budget_bytes,
                review.receipt.omissions.len()
            );
        } else {
            text.push_str("\nNo ready preview");
        }
        if chat.active.is_none() {
            text.push_str("\nNo active turn");
        }
        if !chat.draft.prompt.is_empty() {
            let _ = write!(text, "\n\nPrompt\n{}", chat.draft.prompt);
        }
        text
    }

    pub fn preview(chat: &Chat) -> Self {
        use airk_core::workbench_packet::{EvidenceOrigin, OmissionReason};
        let Some(review) = &chat.review else {
            return Self::default();
        };
        let receipt = &review.receipt;
        let mut body = format!(
            "Destination: {}\n{}\nClient: {}\nPermission: {}\nBilling: unknown\nHistory: {:?}",
            review.binding.destination,
            chat.write_boundary(
                review.binding.intended_write_folder.as_deref(),
                Some(review.binding.effective_edit_mode)
            ),
            super::agent_name(&review.binding.adapter_id),
            chat.edit_mode_label(),
            review.binding.history
        );
        if let Some(skill) = review.packet.skill() {
            let _ = write!(body, "\nSkill: {}", skill.name);
        }
        let _ = write!(
            body,
            "\nChildren: {}\n\nPrompt\n{}",
            if review.allow_subagents { "On" } else { "Off" },
            review.packet.prompt()
        );
        let header = format!(
            "Include context: {}\n{} / {} UTF-8 attachment bytes\nPacket SHA-256 {:.8}\n\nIncluded in this packet",
            if receipt.context_enabled { "On" } else { "Off" },
            receipt.attachment_bytes,
            receipt.attachment_budget_bytes,
            receipt.packet_sha256.to_string()
        );
        let evidence = |id| chat.draft.evidence.iter().find(|item| item.id == id);
        fn origin(item: &airk_core::workbench_packet::EvidenceDraft) -> &str {
            match &item.origin {
                EvidenceOrigin::Source(src) => src.source_relative_path.as_str(),
                EvidenceOrigin::Screen(src) => src.screen_context.operation.tool(),
            }
        }
        let mut lines = Vec::new();
        if let Some(selection) = &review.screen_context_scoring {
            lines.push(PanelLine::text(super::context_scoring_text(
                selection,
                &chat.draft.evidence,
            )));
        }
        lines.push(PanelLine::text(header));
        for id in &receipt.included_item_ids {
            if let Some(item) = evidence(*id) {
                let mut label = origin(item).to_owned();
                if let airk_core::workbench_packet::EvidenceEdit::Trim { start, end } = item.edit {
                    let _ = write!(label, " · Trimmed to {} bytes", end - start);
                }
                let notice = review
                    .evidence_warnings
                    .iter()
                    .find(|warning| warning.item_id == *id)
                    .and_then(|warning| super::case::snapshot_notice(warning.status));
                lines.push(PanelLine {
                    badge: notice,
                    text: label,
                    could_not_verify: false,
                });
            }
        }
        let mut omissions = format!("\nLocal omissions: {}", receipt.omissions.len());
        for omitted in &receipt.omissions {
            match omitted.reason {
                OmissionReason::UserRemoved => {
                    let label = evidence(omitted.item_id).map(origin).unwrap_or("Evidence");
                    let _ = write!(omissions, "\n{label} · Removed locally");
                }
                OmissionReason::Budget => omissions.push_str("\nOmitted by the attachment budget"),
                OmissionReason::SecretRedaction => omissions.push_str("\nRedacted item"),
            }
        }
        lines.push(PanelLine::text(omissions));
        let context = PanelLine::plain(&lines);
        if lines.iter().all(|line| line.badge.is_none()) {
            lines.clear();
        }
        Self {
            side_lines: lines,
            label: "Outgoing draft",
            body,
            side: Some(("Attachment and context", context)),
            footer: Some("F3 Exact packet  F6 Confirm Send  F1 Actions  PgUp/PgDn"),
            ..Self::default()
        }
    }

    pub fn clients(detail: &str) -> Self {
        use airk_core::workbench_owner::WorkbenchClientCapability;
        let clients =
            serde_json::from_str::<Vec<WorkbenchClientCapability>>(detail).unwrap_or_default();
        let choices = clients
            .iter()
            .map(|client| Choice {
                label: format!(
                    "{} · {}",
                    super::agent_name(&client.adapter_id),
                    if client.available {
                        "Available"
                    } else {
                        "Unavailable"
                    }
                ),
                detail: format!(
                    "Destination: {}\n{}",
                    client.destination,
                    client.status_label.as_deref().unwrap_or_default()
                ),
                command: format!("/client {}", client.adapter_id),
            })
            .collect();
        Self {
            label: "Agent clients",
            body: "Select a client for the next draft.".into(),
            choices,
            footer: Some("Up/Down Select  Enter Stage client  F2 Run  F3 Full result  F1 Actions"),
            ..Self::default()
        }
    }
}

impl Chat {
    pub(super) fn disclosures(
        &self,
        view: &str,
        selected: usize,
        current: Option<&super::search::SearchBinding>,
    ) -> String {
        // The status header owns permission, recording, requests and Send confirmation.
        let mut out = String::new();
        if view == "Review decision" {
            out.push_str(&self.decision.status);
            if let Some(activity) = &self.turn_activity
                && !activity.notices.is_empty()
            {
                let _ = write!(out, "\n{}", activity.notices);
            }
        }
        if view == "Permissions" && !self.pending.is_empty() {
            let _ = write!(
                out,
                "Pending permission decisions: {}\n{}",
                self.pending.len(),
                self.write_boundary(Some(&self.working_directory), self.edit_mode())
            );
            for event in self.pending.values() {
                if let super::WorkbenchOwnerEvent::PermissionRequest {
                    action,
                    target_path,
                    target_root,
                    outside_write_root,
                    ..
                } = event
                {
                    let target = permission_target(target_path.as_deref(), target_root.as_deref());
                    let _ = write!(
                        out,
                        "\n{action} · {target} · {}",
                        permission_boundary(*outside_write_root)
                    );
                }
            }
        }
        if view == "Turn activity"
            && let Some(activity) = &self.turn_activity
        {
            out.push_str(&activity.notices);
        }
        if view == "Projects and scope"
            && let Some(current) = current
        {
            let (ready, total) = current.published();
            let _ = write!(out, "\nIndex coverage: {ready} of {total} published");
        }
        if view == "Draft evidence"
            && let Some(item) = self.draft.evidence.get(selected)
        {
            let _ = write!(
                out,
                "\nSelected evidence {} of {}",
                selected + 1,
                self.draft.evidence.len()
            );
            if let airk_core::workbench_packet::EvidenceOrigin::Source(source) = &item.origin {
                let _ = write!(
                    out,
                    " · Indexed revision {:.8}",
                    source.publication.revision.to_string()
                );
            }
        }
        if view == "Search" && self.search.binding.is_some() {
            let page = &self.search;
            let total = page.passages.len();
            let start = selected.saturating_sub(1);
            let end = (start + 4).min(total);
            let _ = write!(
                out,
                "\nCoverage: {} · Showing {}–{} of {}",
                if page.partial { "partial" } else { "complete" },
                if total == 0 { 0 } else { start + 1 },
                end,
                total
            );
            if page.truncated {
                out.push_str(" · Results truncated");
            }
            if page.cursor.is_some() {
                out.push_str(" · More available");
            }
            if let Some(item) = page.passages.get(selected) {
                let _ = write!(
                    out,
                    " · Selected revision {:.8}",
                    item.origin.publication.revision.to_string()
                );
                if item.hit.truncated {
                    out.push_str(" · Excerpt truncated");
                }
            }
        }
        if (matches!(view, "Outgoing preview" | "Confirm Send") || self.confirmation.is_some())
            && let Some(ready) = &self.review
        {
            let _ = write!(
                out,
                "\n{}",
                self.write_boundary(
                    ready.binding.intended_write_folder.as_deref(),
                    Some(ready.binding.effective_edit_mode)
                )
            );
        }
        if matches!(view, "Outgoing preview" | "Draft evidence") || self.confirmation.is_some() {
            let _ = write!(out, "\nDestination: {}", self.draft.destination);
            if let Some(ready) = &self.review {
                let _ = write!(
                    out,
                    " · {} / {} attachment bytes · {} omitted",
                    ready.receipt.attachment_bytes,
                    ready.receipt.attachment_budget_bytes,
                    ready.receipt.omissions.len()
                );
            } else {
                out.push_str(" · No ready preview");
            }
        }
        out.trim_start_matches('\n').to_owned()
    }
}
