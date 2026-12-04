// SPDX-License-Identifier: Apache-2.0
//! Display this console's bound click and its canonical, outline-only recording.
use super::{
    Chat, Context, ControlResponse, ErrorLine, Panels, Review, WorkbenchTurnPhase,
    WorkbenchTurnSnapshot, append_activity, native_arguments, owner_error, search::SearchBinding,
    show_value,
};
use airk_core::{
    agent_assist::receipt::Termination,
    identity::Sha256Digest,
    service_events::workbench_lifecycle::WorkbenchTerminalKind,
    workbench_packet::EvidenceOrigin,
    workbench_records::{
        Capture, Observation, WitnessKind,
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
    pub rows: String,
    pub notices: String,
}

impl TurnActivity {
    pub fn begin(
        chat: &Chat,
        review: &Review,
        snapshot: &WorkbenchTurnSnapshot,
    ) -> Result<Self, ErrorLine> {
        let receipt = &snapshot.receipt;
        if receipt.packet_sha256 != review.receipt.packet_sha256
            || receipt.read_scope_id != review.read_binding.scope.selection.scope_identity
        {
            return Err(super::owner_lost());
        }
        let paths = review
            .receipt
            .included_item_ids
            .iter()
            .map(|id| {
                let item = chat
                    .draft
                    .evidence
                    .iter()
                    .find(|item| &item.id == id)
                    .ok_or_else(super::owner_lost)?;
                Ok(match &item.origin {
                    EvidenceOrigin::Source(source) => source.source_relative_path.as_str(),
                    EvidenceOrigin::Screen(source) => source.screen_context.operation.tool(),
                })
            })
            .collect::<Result<Vec<_>, ErrorLine>>()?;
        Ok(Self {
            binding: review.read_binding.clone(),
            digest: receipt.packet_sha256,
            snapshot: Box::new(snapshot.clone()),
            context: format!(
                "Context sent · {} items{}",
                paths.len(),
                if paths.is_empty() {
                    String::new()
                } else {
                    format!(" · {}", paths.join(", "))
                }
            ),
            reply: String::new(),
            rows: String::new(),
            notices: String::new(),
        })
    }

    pub fn observe(&mut self, snapshot: &WorkbenchTurnSnapshot) -> Result<(), ErrorLine> {
        if snapshot.receipt != self.snapshot.receipt
            || snapshot.receipt.packet_sha256 != self.digest
        {
            return Err(super::owner_lost());
        }
        (*self.snapshot).clone_from(snapshot);
        Ok(())
    }

    pub fn output(&mut self, text: &str) {
        append_activity(&mut self.reply, &super::safe(text, true));
    }

    pub fn panels(&self) -> Panels {
        Panels {
            label: "Agent reply",
            body: self.reply.clone(),
            side: Some(("Recorded tool activity", self.rows.clone())),
            footer: Some("F2 Run  F3 Full result  F1 Actions  PgUp/PgDn"),
            ..Default::default()
        }
    }

    fn project(&mut self, page: &TrailPage) -> Result<serde_json::Value, ErrorLine> {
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
                Observation::Gap => "Some activity could not be recorded".into(),
                Observation::CaseWitness(_) => return Err(unavailable()),
            };
            rows.push(format!("{witness}\n{event}"));
            missing_revision |= row.publication.is_none();
            if let Some(revision) = row.publication {
                rows.push(format!("Indexed revision {:.8}", revision.to_string()));
            }
            notices.extend(row.gaps.iter().map(|gap| readable(gap.kind)));
            raw.push(item);
        }
        notices.extend(page.gaps.iter().map(|gap| readable(gap.kind)));
        if missing_revision {
            notices.insert("revision unavailable".into());
        }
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
        if page.next_cursor.is_some() {
            notices.insert("More recorded activity available · /turn-activity <cursor>".into());
        }
        if matches!(
            self.snapshot.phase,
            WorkbenchTurnPhase::Acknowledged
                | WorkbenchTurnPhase::Streaming
                | WorkbenchTurnPhase::WaitingForApproval
        ) || matches!(
            self.snapshot.terminal_kind,
            Some(WorkbenchTerminalKind::Completed)
        ) {
            rows.insert(
                usize::from(
                    !rows.is_empty()
                        && matches!(raw[0].row.event, Observation::CommandLaunch { .. }),
                ),
                format!("Workbench · {}", self.context),
            );
        }
        self.rows = rows.join("\n");
        self.notices = notices.into_iter().collect::<Vec<_>>().join(" · ");
        Ok(
            json!({"click":click,"session":address.session_id,"index":address.index_id,
            "events":raw,"unavailable":withheld,"next_cursor":page.next_cursor,"disclosures":self.notices}),
        )
    }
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
    pub fn turn_activity(&mut self, cx: &mut Context, cursor: &str) -> Result<(), ErrorLine> {
        let activity = self.turn_activity.as_mut().ok_or_else(unavailable)?;
        activity.rows.clear();
        activity.notices.clear();
        activity.binding.verify(&self.scope.search_binding()?)?;
        let Some(address) = &activity.snapshot.recording_address else {
            activity.notices = "Recording unavailable for this turn".into();
            return show_value(cx, &activity.notices);
        };
        let request = TrailQuery {
            recording_index: Some(address.index_id),
            session: Some(SessionSelector::Exact(address.session_id)),
            capture: Some(Capture::Outline),
            cursor: (!cursor.is_empty()).then(|| cursor.to_owned()),
            ..Default::default()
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
        activity.binding.verify(&self.scope.search_binding()?)?;
        let result = activity.project(&page)?;
        show_value(cx, &result)
    }
}
