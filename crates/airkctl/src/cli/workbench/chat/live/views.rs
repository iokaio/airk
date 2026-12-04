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
}

pub(super) struct Choice {
    pub label: String,
    pub detail: String,
    pub command: String,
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

    pub fn search(page: &SearchPage) -> Self {
        let mut body = format!(
            "Query: {}\n{} selectable passages",
            page.query,
            page.passages.len()
        );
        if page.cursor.is_some() {
            body.push_str(" · More results available (/more)");
        }
        let choices = page
            .passages
            .iter()
            .enumerate()
            .map(|(i, passage)| {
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
            side: Some(("Search scope", page.coverage.clone())),
            footer: Some(
                "Up/Down Select  Enter Open  F2 Run  F3 Full result  F1 Actions  PgUp/PgDn",
            ),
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
        let mut context = format!(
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
        for id in &receipt.included_item_ids {
            if let Some(item) = evidence(*id) {
                let _ = write!(context, "\n{}", origin(item));
                if let airk_core::workbench_packet::EvidenceEdit::Trim { start, end } = item.edit {
                    let _ = write!(context, " · Trimmed to {} bytes", end - start);
                }
            }
        }
        let _ = write!(context, "\n\nLocal omissions: {}", receipt.omissions.len());
        for omitted in &receipt.omissions {
            match omitted.reason {
                OmissionReason::UserRemoved => {
                    let label = evidence(omitted.item_id).map(origin).unwrap_or("Evidence");
                    let _ = write!(context, "\n{label} · Removed locally");
                }
                OmissionReason::Budget => context.push_str("\nOmitted by the attachment budget"),
                OmissionReason::SecretRedaction => context.push_str("\nRedacted item"),
            }
        }
        Self {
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
        let recording = match &self.active {
            None => "Recording idle",
            Some(turn) if turn.recorded => "Recording active",
            Some(_) => "Recording unavailable",
        };
        let mut out = format!(
            "Permission: {} · {recording} · Pending requests: {}",
            self.edit_mode_label(),
            self.pending.len()
        );
        if self.confirmation.is_some() {
            out.push_str(" · Confirm Send");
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
        out
    }
}
