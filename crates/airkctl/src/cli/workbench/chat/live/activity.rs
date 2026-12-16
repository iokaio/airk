// SPDX-License-Identifier: Apache-2.0
//! Display this console's bound click and its canonical, outline-only recording.
use super::views::{Choice, PanelLine, agent_decision_summary};
use super::{
    Chat, Context, ControlResponse, ErrorLine, Panels, Review, WorkbenchTurnPhase,
    WorkbenchTurnSnapshot, append_activity, native_arguments, owner_error, search::SearchBinding,
    show_value,
};
use airk_core::workbench_records::{GapKind, reads::TrailReadGapKind};
use airk_core::{
    agent_assist::receipt::Termination,
    identity::Sha256Digest,
    service_events::workbench_lifecycle::WorkbenchTerminalKind,
    workbench_packet::EvidenceOrigin,
    workbench_records::{
        Capture, Observation, WitnessKind, WorkbenchId,
        reads::{
            Recording, SessionSelector, TRAIL_QUERY_TOOL, TrailPage, TrailQuery, TrailQueryOutcome,
            TrailQueryResult, TrailStatus,
        },
    },
};
use serde_json::json;

pub(super) struct TurnActivity {
    binding: SearchBinding,
    digest: Sha256Digest,
    snapshot: Box<WorkbenchTurnSnapshot>,
    context: String,
    reply: String,
    rows: Vec<(Option<airk_core::index_catalog::IndexId>, PanelLine)>,
    pub(super) unverified: std::collections::BTreeSet<airk_core::index_catalog::IndexId>,
    pub revision_notice: Option<&'static str>,
    observed_page: bool,
    next_cursor: Option<String>,
    pub notices: String,
}

impl TurnActivity {
    pub fn begin(
        chat: &Chat,
        review: &Review,
        snapshot: &WorkbenchTurnSnapshot,
    ) -> Result<Self, ErrorLine> {
        chat.check_turn(snapshot)?;
        let receipt = &snapshot.receipt;
        if receipt.packet_id != review.receipt.packet_id
            || receipt.packet_id != review.packet.packet_id()
            || receipt.packet_sha256 != review.receipt.packet_sha256
            || receipt.packet_sha256 != review.packet.packet_sha256()
            || receipt.read_scope_id != review.read_binding.scope.selection.scope_identity
            || receipt.read_scope_id != review.packet.read_scope_id()
        {
            return Err(super::invalid_owner_reply());
        }
        let context = packet_summary(&review.packet, review.receipt.included_item_ids.len())?;
        Ok(Self {
            binding: review.read_binding.clone(),
            digest: receipt.packet_sha256,
            snapshot: Box::new(snapshot.clone()),
            context,
            observed_page: false,
            revision_notice: None,
            next_cursor: None,
            reply: String::new(),
            rows: Vec::new(),
            unverified: chat.unverified.clone(),
            notices: String::new(),
        })
    }

    pub fn observe(&mut self, snapshot: &WorkbenchTurnSnapshot) -> Result<(), ErrorLine> {
        if snapshot.receipt != self.snapshot.receipt
            || snapshot.receipt.packet_sha256 != self.digest
        {
            return Err(super::invalid_owner_reply());
        }
        (*self.snapshot).clone_from(snapshot);
        Ok(())
    }

    pub fn output(&mut self, text: &str) {
        append_activity(&mut self.reply, &super::safe(text, true));
    }

    fn sent_summary(&self) -> Option<&str> {
        (matches!(
            self.snapshot.phase,
            WorkbenchTurnPhase::Acknowledged
                | WorkbenchTurnPhase::Streaming
                | WorkbenchTurnPhase::WaitingForApproval
        ) || (self.snapshot.phase == WorkbenchTurnPhase::Terminal
            && self.snapshot.terminal_kind == Some(WorkbenchTerminalKind::Completed)))
        .then_some(self.context.as_str())
    }

    pub fn panel_lines(&self) -> Vec<PanelLine> {
        let mut lines = Vec::new();
        if let Some(summary) = self.sent_summary() {
            lines.push(PanelLine::text(summary));
        }
        lines.push(PanelLine::text("Recorded tool activity"));
        if let Some(notice) = self.revision_notice {
            lines.push(PanelLine::text(notice));
        }
        lines.extend(self.rows.iter().map(|(index, row)| {
            let mut row = row.clone();
            row.could_not_verify |= index.is_some_and(|id| self.unverified.contains(&id));
            row
        }));
        if self.rows.is_empty() {
            lines.push(PanelLine::text(if self.observed_page {
                "No recorded activity"
            } else {
                "Recording unavailable for this turn"
            }));
        }
        if self.next_cursor.is_some() {
            lines.push(PanelLine::text(
                "Load more recorded activity with /turn-activity more.",
            ));
        }
        lines
    }

    pub fn panels(&self) -> Panels {
        let side_lines = self.panel_lines();
        Panels {
            label: "Agent reply",
            body: if super::starting_antigravity(&self.snapshot) {
                "Starting Antigravity...".into()
            } else if super::waiting_for_acp_reply(&self.snapshot) {
                "Waiting for agent · delivery unconfirmed".into()
            } else {
                self.reply.clone()
            },
            side: Some(("Turn details", PanelLine::plain(&side_lines))),
            side_lines,
            revision_notice: self.revision_notice,
            choices: if self.next_cursor.is_some() {
                vec![Choice {
                    label: "Load more".into(),
                    detail: "Continue reading this turn.".into(),
                    command: "/turn-activity more".into(),
                }]
            } else {
                Vec::new()
            },
            footer: Some("F2 Run  F3 Full result  F1 Actions  PgUp/PgDn"),
            ..Default::default()
        }
    }

    pub(super) fn request(&mut self, input: &str) -> Result<Option<TrailQuery>, ErrorLine> {
        let Some(address) = &self.snapshot.recording_address else {
            return Ok(None);
        };
        let cursor = if input == "more" {
            Some(self.next_cursor.clone().ok_or_else(|| owner_error("usage",
                "There is no next page for this turn. Enter /turn-activity to read the first page."))?)
        } else {
            self.next_cursor = None;
            (!input.is_empty()).then(|| input.to_owned())
        };
        Ok(Some(TrailQuery {
            recording_index: Some(address.index_id),
            session: Some(SessionSelector::Exact(address.session_id)),
            capture: Some(Capture::Outline),
            cursor,
            ..Default::default()
        }))
    }

    pub(super) fn project(&mut self, page: &TrailPage) -> Result<serde_json::Value, ErrorLine> {
        let address = self
            .snapshot
            .recording_address
            .as_ref()
            .ok_or_else(unavailable)?;
        if page.index_id != Some(address.index_id)
            || page.session_id != Some(address.session_id)
            || page.disclosed_capture != Capture::Outline
        {
            return Err(unavailable());
        }
        let click = Some(
            self.snapshot
                .receipt
                .click_id
                .try_into()
                .map_err(|_| unavailable())?,
        );
        let mut rows = Vec::new();
        let mut notices = std::collections::BTreeSet::new();
        let mut raw = Vec::new();
        let mut missing_revision = false;
        // Decision 88: change paths display relative to the turn's write folder.
        let write_folder = page.events.iter().find_map(|item| match &item.row.event {
            Observation::WorkspaceCoverage(coverage) => coverage.write_folder.clone(),
            _ => None,
        });
        for item in &page.events {
            let row = &item.row;
            if item.disclosed_capture != Capture::Outline
                || row.index_id != address.index_id
                || row.session_id != address.session_id
            {
                return Err(unavailable());
            }
            if row.turn_id != click {
                continue;
            }
            let evidence_index = row
                .event
                .locator()
                .map_or(row.index_id, |source| source.index_id);
            if !self.binding.scope.index_ids.contains(&evidence_index)
                || row
                    .draft()
                    .validate_evidence(Capture::Outline, evidence_index)
                    .is_err()
            {
                return Err(unavailable());
            }
            let witness = match row.witness.kind {
                WitnessKind::WorkbenchHost => "Workbench",
                WitnessKind::ClientStream | WitnessKind::ClientHook => "Client reported",
                WitnessKind::TypedReceipt => "Typed receipt",
                WitnessKind::Agent => "Agent statement",
            };
            let event = match &row.event {
                Observation::CommandLaunch { .. } => "Command started".into(),
                Observation::CommandExit { termination, .. } => match termination {
                    Termination::Signal { number } => format!("Command ended on signal {number}"),
                    Termination::Cancellation => "Command cancelled".into(),
                    Termination::Timeout => "Command timed out".into(),
                    Termination::Unknown => "Command outcome unknown".into(),
                    Termination::Exit { code } => format!("Command exited with code {code}"),
                },
                Observation::AgentStatement { .. } => "Agent statement recorded".into(),
                Observation::AgentDecision(row) => agent_decision_summary(&row.decision),
                Observation::FileAction { action, source } => {
                    format!("{action:?} · {}", source.source_relative_path)
                }
                Observation::OutputAssertion {
                    outcome, output, ..
                } => format!(
                    "Output check {} · {}",
                    readable(outcome),
                    output.source_relative_path
                ),
                Observation::TestReceipt {
                    runner,
                    completion,
                    counts,
                    capture_state,
                    ..
                } => {
                    let receipt = format!("{} · {}", readable(runner), readable(completion));
                    if !matches!(
                        capture_state,
                        airk_core::agent_assist::receipt::CaptureState::Complete
                    ) {
                        notices.insert(format!(
                            "Test receipt · capture {}",
                            readable(capture_state)
                        ));
                    }
                    if let Some(c) = counts {
                        format!(
                            "{receipt} · {} passed, {} failed, {} ignored",
                            c.passed, c.failed, c.ignored
                        )
                    } else {
                        receipt
                    }
                }
                Observation::McpRead(read) => {
                    let paths = read
                        .citations
                        .iter()
                        .map(|source| source.source_relative_path.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    if matches!(
                        read.outcome,
                        Some(airk_core::workbench_records::McpOutcome::Refused { .. })
                    ) {
                        format!("AIRK · {} · Refused", read.tool)
                    } else if paths.is_empty() {
                        format!("AIRK · {}", read.tool)
                    } else {
                        format!("AIRK · {} · {paths}", read.tool)
                    }
                }
                Observation::Gap => "Some activity could not be recorded".into(),
                Observation::CaseWitness(_) => return Err(unavailable()),
                Observation::WorkspaceChange(change) => change.summary(write_folder.as_deref()),
                Observation::WorkspaceCoverage(coverage) => coverage.summary(),
            };
            let summary = match row.publication {
                Some(revision) => format!("{event} · Indexed version {}", revision.generation),
                None => {
                    missing_revision = true;
                    event
                }
            };
            let mut line = PanelLine::tagged(witness, summary);
            line.could_not_verify = item.snapshot_status
                == Some(airk_core::workbench_records::SnapshotStatus::CouldNotVerify);
            rows.push((row.event.locator().map(|source| source.index_id), line));
            notices.extend(
                row.gaps
                    .iter()
                    .filter(|gap| gap.kind != GapKind::RevisionUnavailable)
                    .map(|gap| readable(gap.kind)),
            );
            raw.push(item);
        }
        let revision_gap = TrailReadGapKind::Recorded(GapKind::RevisionUnavailable);
        notices.extend(
            page.gaps
                .iter()
                .filter(|gap| gap.kind != revision_gap)
                .map(|gap| readable(gap.kind)),
        );
        let revision_notice =
            if !raw.is_empty() && raw.iter().all(|item| item.row.publication.is_none()) {
                Some("Revision unavailable for this turn")
            } else if missing_revision || page.gaps.iter().any(|gap| gap.kind == revision_gap) {
                Some("Some revisions are unavailable")
            } else {
                None
            };
        let withheld: Vec<_> = page
            .unavailable
            .iter()
            .filter(|row| row.turn_id == click)
            .collect();
        for row in &withheld {
            notices.insert(format!(
                "Activity {} unavailable · {}",
                row.sequence,
                readable(row.reason)
            ));
        }
        if page.recording == Recording::Off {
            notices.insert("Activity recording is off".into());
        }
        if page.status != TrailStatus::Found {
            notices.insert(format!("Activity · {}", readable(page.status)));
        }
        if address.write_folder_outside_project || page.write_folder_outside_project {
            notices.insert("Write folder is outside the indexed project".into());
        }
        self.next_cursor.clone_from(&page.next_cursor);
        self.rows = rows;
        self.observed_page = true;
        self.revision_notice = revision_notice;
        self.notices = notices.into_iter().collect::<Vec<_>>().join(" · ");
        Ok(
            json!({"click":click,"session":address.session_id,"index":address.index_id,
            "packet_summary":self.sent_summary(),"events":raw,"unavailable":withheld,"next_cursor":page.next_cursor,
            "revision_notice":self.revision_notice,"disclosures":self.notices}),
        )
    }
}

// Read display labels from the exact reviewed bytes. The next draft can change independently.
fn packet_summary(packet: &super::TurnRequest, count: usize) -> Result<String, ErrorLine> {
    let mut names = Vec::new();
    if !packet.attachment_bytes().is_empty() {
        let attachment: serde_json::Value = serde_json::from_slice(packet.attachment_bytes())
            .map_err(|_| super::invalid_owner_reply())?;
        let items = attachment["items"]
            .as_array()
            .ok_or_else(super::invalid_owner_reply)?;
        if items.len() != count {
            return Err(super::invalid_owner_reply());
        }
        for item in items {
            let origin: EvidenceOrigin = serde_json::from_value(item["origin"].clone())
                .map_err(|_| super::invalid_owner_reply())?;
            names.push(match origin {
                EvidenceOrigin::Source(source) => source
                    .source_relative_path
                    .rsplit('/')
                    .next()
                    .unwrap_or(&source.source_relative_path)
                    .to_owned(),
                EvidenceOrigin::Screen(source) => {
                    super::views::screen_name(source.screen_context.operation).to_owned()
                }
            });
        }
    } else if count != 0 {
        return Err(super::invalid_owner_reply());
    }
    let suffix = if names.is_empty() {
        String::new()
    } else {
        format!(" · {}", names.join(", "))
    };
    let noun = if count == 1 { "item" } else { "items" };
    Ok(format!(
        "Sent with this turn · {count} {noun}{suffix} (from the packet receipt)"
    ))
}

fn readable(value: impl serde::Serialize) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(|s| s.replace('_', " ")))
        .unwrap_or_else(|| "unavailable".into())
}

fn unavailable() -> ErrorLine {
    owner_error(
        "workbench_recording_unavailable",
        "Recorded tool activity is unavailable for this turn in the live scope.",
    )
}

impl Chat {
    pub(super) fn trail(&mut self, cx: &mut Context, input: &str) -> Result<(), ErrorLine> {
        if input == "more" {
            let request = self.trail_query.clone().ok_or_else(|| {
                owner_error(
                    "usage",
                    "There is no next page. Enter /trail to read a recording.",
                )
            })?;
            return self.read_trail(cx, request);
        }
        self.trail_query = None;
        fn usage() -> ErrorLine {
            owner_error(
                "usage",
                "Enter /trail to open recorded activity. Use /trail more for the next page.",
            )
        }

        let mut words = input.split_whitespace();
        let first = words.next();
        let second = words.next();
        if words.next().is_some() {
            return Err(usage());
        }

        let address = self
            .turn_activity
            .as_ref()
            .and_then(|turn| turn.snapshot.recording_address.as_ref());
        let (session, cursor) = match first {
            None => (
                Some(SessionSelector::Exact(
                    address
                        .ok_or_else(|| {
                            owner_error(
                                "workbench_recording_unavailable",
                                "There is no current recording to read. Open a saved activity record in Records.",
                            )
                        })?
                        .session_id,
                )),
                None,
            ),
            Some("current") => (None, second),
            Some(session) => match session.parse::<WorkbenchId>() {
                Ok(session) => (Some(SessionSelector::Exact(session)), second),
                // Preserve the existing current-session continuation form.
                Err(_) if second.is_none() => (None, Some(session)),
                Err(_) => return Err(usage()),
            },
        };
        let recording_index = address
            .filter(|address| session == Some(SessionSelector::Exact(address.session_id)))
            .map(|address| address.index_id);
        self.read_trail(
            cx,
            TrailQuery {
                recording_index,
                session,
                capture: session.map(|_| Capture::FullText),
                cursor: cursor.map(str::to_owned),
                ..Default::default()
            },
        )
    }

    fn read_trail(&mut self, cx: &mut Context, request: TrailQuery) -> Result<(), ErrorLine> {
        let response = self
            .scope
            .tool(TRAIL_QUERY_TOOL, native_arguments(&request)?)?;
        let next = if let ControlResponse::ToolResult { result } = &response {
            match super::views::read_body::<TrailQueryResult>(&super::super::super::native_body(
                result,
            ))
            .ok()
            .map(|reply| reply.result)
            {
                Some(TrailQueryOutcome::Page(page)) => page.next_cursor,
                _ => None,
            }
        } else {
            None
        };
        self.show_read(cx, TRAIL_QUERY_TOOL, response)?;
        self.trail_query = next.map(|cursor| TrailQuery {
            cursor: Some(cursor),
            ..request
        });
        Ok(())
    }

    pub fn turn_activity(&mut self, cx: &mut Context, input: &str) -> Result<(), ErrorLine> {
        let activity = self.turn_activity.as_mut().ok_or_else(unavailable)?;
        let request = activity.request(input)?;
        activity.rows.clear();
        activity.notices.clear();
        activity.revision_notice = None;
        activity.observed_page = false;
        self.scope.confirm_read_scope(&activity.binding, &[])?;
        let Some(request) = request else {
            activity.notices = "Recording unavailable for this turn".into();
            return show_value(
                cx,
                &mut self.retained_result,
                &activity.notices,
                &activity.notices,
            );
        };
        let response = self
            .scope
            .tool(TRAIL_QUERY_TOOL, native_arguments(request)?)?;
        let ControlResponse::ToolResult { result } = response else {
            return Err(crate::service::refusal(&response));
        };
        let body = super::super::super::native_body(&result);
        if result["isError"] == true {
            return Err(super::super::super::native_read_failure(&body));
        }
        let result: TrailQueryResult =
            serde_json::from_value(body.into_owned()).map_err(|_| unavailable())?;
        let TrailQueryOutcome::Page(page) = result.result else {
            return Err(unavailable());
        };
        self.scope.confirm_read_scope(&activity.binding, &[])?;
        let result = activity.project(&page)?;
        let summary = PanelLine::plain(&activity.panel_lines());
        show_value(cx, &mut self.retained_result, &result, &summary)
    }
}
