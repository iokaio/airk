// SPDX-License-Identifier: Apache-2.0
//! Read-only projections and focused rows for the foreground console.
use super::{
    Chat, PAGE_TITLES, console_commands,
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
    pub scroll_choice_detail: bool,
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

fn permission_proposal(
    review: Option<&airk_core::service_events::workbench_lifecycle::WorkbenchProposedChange>,
) -> String {
    use airk_core::service_events::workbench_lifecycle::WorkbenchChangeLabel;
    let Some(review) = review else {
        return "The agent did not send the proposed change.".into();
    };
    let mut text = String::new();
    if let Some(files) = &review.files {
        for path in &files.paths {
            let _ = writeln!(text, "  {}", super::safe(path, false));
        }
    }
    if review.sections.is_empty() && review.total_bytes == 0 {
        let _ = writeln!(text, "The agent did not send the proposed change.");
    }
    if review.shown_bytes < review.total_bytes {
        let _ = writeln!(
            text,
            "Showing {} of {} bytes.",
            review.shown_bytes, review.total_bytes
        );
    }
    for part in &review.sections {
        let name = match part.label {
            WorkbenchChangeLabel::Before => "Before",
            WorkbenchChangeLabel::After => "After",
            WorkbenchChangeLabel::Content => "New content",
            WorkbenchChangeLabel::Patch => "Proposed patch",
        };
        let path = part
            .file_index
            .and_then(|index| review.files.as_ref()?.paths.get(index as usize));
        let title = path
            .map(|path| super::safe(path, false))
            .unwrap_or(std::borrow::Cow::Borrowed(name));
        let _ = writeln!(text, "{title}\n{}", super::safe(&part.text, true));
    }
    text
}

pub(super) fn child_summary(child: &super::WorkbenchChildSnapshot) -> String {
    use super::WorkbenchStopStatus::*;
    let status = match child.stop_status {
        NotStarted => "Waiting to start",
        Running => "Running",
        Stopping => "Stop requested",
        Stopped => "Stopped",
        StopUnconfirmed => "Stop could not be confirmed",
    };
    format!(
        "Sub-agent\nClient: {}\nStatus: {status}",
        super::agent_name(&child.adapter_id)
    )
}

pub(super) fn screen_name(operation: airk_core::workbench_packet::ScreenOperation) -> &'static str {
    use airk_core::workbench_packet::ScreenOperation;
    match operation {
        ScreenOperation::ReviewChanges => "Changed files",
        ScreenOperation::RelatedCode => "Related code",
        ScreenOperation::SessionMap => "Session map",
        ScreenOperation::CoveringTests => "Covering tests",
    }
}

pub(super) fn skills(inventory: &airk_core::workbench_skills::AgentSkillInventory) -> String {
    use airk_core::workbench_skills::SkillStatus::*;
    let mut out = format!(
        "Personal AIRK skills\nClient: {}\nSkill folder: {}",
        super::agent_name(inventory.agent.id()),
        inventory.home
    );
    for skill in &inventory.skills {
        let state = match skill.status {
            Absent => "Not installed",
            Current => "Up to date",
            Outdated => "Update available",
            LocallyModified => "Locally edited",
            Unmanaged => "Managed outside AIRK",
            Removed => "Removed",
            Unavailable => "Unavailable",
        };
        let _ = writeln!(out, "\n{} · {state}", skill.activity);
        if let Some(release) = &skill.installed_release {
            let _ = write!(out, "Installed release: {release}");
        }
    }
    out
}

pub(super) fn scoring(status: &super::ScoringStatus) -> String {
    use airk_core::workbench_scoring::Verification::*;
    let verification = match status.verification {
        Unchecked => "Verification pending",
        Verified => "Verified",
        Missing => "Built-in files missing",
        IntegrityFailed => "Could not verify the built-in files",
    };
    let setting = |enabled| if enabled { "On" } else { "Off" };
    format!(
        "Local scoring\nBuilt-in model: {}\nModel files: {verification}\nSearch ordering: {}\nScreen context selection: {}",
        status.model,
        setting(status.search_enabled),
        setting(status.screen_context_enabled)
    )
}

pub(super) fn record_operation(
    request: &airk_core::workbench_records::transfer::owner::Request,
    result: &serde_json::Value,
) -> String {
    use airk_core::workbench_records::{
        RecipeMutation, Retention, reads::WorkReadClass, transfer::owner::Request,
    };
    if let Some(summary) = super::transfer::compatibility_summary(request, result) {
        return summary;
    }
    let status = result["status"].as_str();
    if matches!(status, Some("recording_off" | "missing" | "expired")) {
        return match status {
            Some("recording_off") => "Recording is off. No record was saved.",
            Some("missing") => {
                "The saved record is unavailable. Open /records to see what is retained."
            }
            _ => "The saved record has expired. Open /records to see what is retained.",
        }
        .into();
    }
    let saved = match (request, status) {
        (
            Request::Recipe {
                request: RecipeMutation::SaveQuery { recipe, .. },
                ..
            },
            Some("saved"),
        ) => Some(format!("Saved search · {}", recipe.title)),
        (
            Request::Recipe {
                request: RecipeMutation::SaveReadPlan { recipe, .. },
                ..
            },
            Some("saved"),
        ) => Some(format!("Workflow guide saved · {}", recipe.title)),
        (Request::SaveReport { input, .. }, Some("saved")) => {
            Some(format!("Change report saved from {}", input.display()))
        }
        _ => None,
    };
    if let Some(mut summary) = saved {
        if let Ok(retention) = serde_json::from_value::<Retention>(result["retention"].clone()) {
            let _ = write!(summary, "\n{}", super::cases::retention_summary(retention));
        }
        summary.push_str("\nOpen /records to find the saved item.");
        return summary;
    }
    match (request, status) {
        (
            Request::Recipe {
                request: RecipeMutation::PreviewRemoval { class, .. },
                ..
            },
            Some("previewed"),
        ) => format!(
            "Review removal · {}\n{}\nThe record is still saved.",
            WorkReadClass::of(*class).map_or("Saved item", record_class),
            result["preview"]["title"]
                .as_str()
                .unwrap_or("Title unavailable")
        ),
        (
            Request::Recipe {
                request: RecipeMutation::Remove { class, .. },
                ..
            },
            Some("removed"),
        ) => format!(
            "{} removed. Open /records to see the remaining saved items.",
            WorkReadClass::of(*class).map_or("Saved item", record_class)
        ),
        (Request::RemoveImport { .. }, Some("removed")) => {
            "Imported record removed. Open /records to see what remains.".into()
        }
        (Request::PreviewTrailRemoval { .. }, Some("previewed")) => format!(
            "Review removal of a recorded session\n{}\nIndividual event details were not included in the review.",
            result["plan"]["event_count"].as_u64().map_or_else(
                || "Recorded event count unavailable".into(),
                |count| format!("Recorded events in the session: {count}")
            )
        ),
        (Request::ApplyTrailRemoval { .. }, Some("applied")) => {
            result["removed"].as_u64().map_or_else(
                || "Recorded session removal completed.".into(),
                |count| format!("Recorded session removal completed. Events removed: {count}"),
            )
        }
        (Request::ReopenReport { .. }, Some("found")) => {
            use airk_core::workbench_records::WorkRecord;
            let mut summary = String::from("Saved change report");
            if let Ok(record) =
                serde_json::from_value::<WorkRecord>(result["result"]["report"].clone())
                && let Some(questions) = record.body.report_questions()
            {
                for (label, statements) in [
                    "Requested changes",
                    "Decision owners",
                    "Reasons",
                    "Changes made",
                    "Evidence",
                    "Remaining work",
                ]
                .into_iter()
                .zip(questions)
                {
                    for statement in statements {
                        let _ = write!(summary, "\n{label} · {}", statement.text);
                    }
                }
                let _ = write!(
                    summary,
                    "\n{}",
                    super::cases::retention_summary(record.retention)
                );
            } else {
                summary.push_str("\nThe individual report details could not be displayed.");
            }
            summary
        }
        (Request::TrailSessions { .. }, _) if result["sessions"].is_array() => {
            let count = result["sessions"].as_array().map_or(0, Vec::len);
            let mut summary = format!("Recorded sessions loaded: {count}");
            if count > 0 {
                summary.push_str("\nThis list did not supply session names or dates. Open /activity to inspect recordings.");
            }
            if !result["next_after"].is_null() {
                summary.push_str("\nMore recorded sessions are available.");
            }
            if result["scan_limited"] == true {
                summary.push_str("\nThe recording scan was limited.");
            }
            summary
        }
        (Request::ProjectDisposition { .. }, _) => disposition_operation(result),
        _ => "Open /records to inspect saved work or /transfer to review a bundle.".into(),
    }
}

fn disposition_operation(result: &serde_json::Value) -> String {
    use airk_core::workbench_records::ProjectDispositionOutcome as Outcome;
    match serde_json::from_value(result.clone()) {
        Ok(Outcome::Saved {
            retention,
            evidence_omitted,
            ..
        }) => format!(
            "Decision saved\n{}\n{}Open /records to review it.",
            super::cases::retention_summary(retention),
            if evidence_omitted {
                "Some evidence was withheld. "
            } else {
                ""
            }
        ),
        Ok(Outcome::Found {
            author,
            disposition,
            retention,
            citations,
            ..
        }) => {
            use airk_core::workbench_records::Disposition;
            use airk_core::workbench_records::DispositionCitation;
            let action = match disposition {
                Disposition::RequestOwnerApproval => "Request owner approval",
                Disposition::OfferPatch => "Offer patch",
                Disposition::HoldSignOff => "Hold sign-off",
                Disposition::AcceptWording => "Accept wording",
            };
            let mut summary = format!(
                "Saved decision · {author}\nDecision: {action}\n{}",
                super::cases::retention_summary(retention)
            );
            for citation in citations {
                match citation {
                    DispositionCitation::Available { locator, .. } => {
                        let _ = write!(summary, "\nCitation · {}", retained_location(&locator));
                    }
                    DispositionCitation::Unavailable { .. } => {
                        summary.push_str("\nA retained citation is unavailable.")
                    }
                }
            }
            summary
        }
        Ok(Outcome::NoteDetail { text, .. }) => format!("Saved note\n{text}"),
        Ok(Outcome::EvidenceDetail {
            locator, excerpt, ..
        }) => format!(
            "Retained evidence · {}\n{}",
            retained_location(&locator),
            excerpt
                .as_deref()
                .unwrap_or("The recorded excerpt is unavailable.")
        ),
        Ok(outcome) => super::cases::decision_summary(&outcome),
        Err(_) => {
            "The decision could not be displayed. Open /records to inspect saved work.".into()
        }
    }
}

pub(super) fn draft_display(chat: &Chat, verb: &str, arg: &str) -> String {
    use airk_core::workbench_packet::{HistoryChoice, HistoryRole};
    match (verb, arg) {
        ("/context", "list") => Panels::evidence(chat).summary(),
        ("/history", "list") => {
            let mut out = String::from("Conversation history");
            if chat.draft.history.is_empty() {
                out.push_str("\nNo history selected.");
            }
            for (index, row) in chat.draft.history.iter().enumerate() {
                let role = match row.entry.role {
                    HistoryRole::User => "You",
                    HistoryRole::Assistant => "Agent",
                };
                let state = match row.choice {
                    HistoryChoice::Keep => "Included",
                    HistoryChoice::Exclude => "Excluded",
                };
                let _ = write!(
                    out,
                    "\n\n{}  {role} · {state}\n{}",
                    index + 1,
                    row.entry.text
                );
            }
            out
        }
        ("/skill", "list") => {
            let (_, choices) = crate::agents::skills::release_skills();
            let mut out = String::from("Available AIRK skills");
            for (index, skill) in choices.iter().enumerate() {
                let _ = write!(out, "\n{}  {}", index + 1, skill.name);
            }
            out
        }
        ("/skill", "show") => chat.draft.skill.as_ref().map_or_else(
            || "No skill selected.".into(),
            |skill| format!("Selected skill · {}\n{}", skill.name, skill.text),
        ),
        _ => Panels::draft_summary(chat),
    }
}

pub(super) fn read_summary(
    tool: &str,
    body: &serde_json::Value,
) -> Result<String, super::ErrorLine> {
    use airk_core::{
        agent_assist::{
            CoveringTests,
            document::DocumentReply,
            map::SessionMap,
            tools::{FindReply, RelatedReply},
        },
        workbench_records::reads::{TrailQueryOutcome, TrailQueryResult},
    };
    let mut text = String::new();
    match tool {
        "read_document" => {
            let reply: DocumentReply = read_body(body)?;
            let _ = write!(text, "Indexed document · {}", reply.path);
            if reply.locations.is_empty() {
                text.push_str("\nNo matching excerpts were returned.");
            }
            for row in reply.locations {
                let _ = write!(text, "\n\nLines {}–{}", row.start_line, row.end_line);
                if !row.heading_path.is_empty() {
                    let _ = write!(text, " · {}", row.heading_path.join(" › "));
                }
                if let Some(cell) = row.cell {
                    let _ = write!(text, " · {cell}");
                }
                let _ = write!(text, "\n{}", row.text);
            }
            if reply.truncated || reply.continuation.is_some() {
                text.push_str("\nMore excerpts are available.");
            }
            if reply.indexed_detail_limited {
                text.push_str("\nSome document details were unavailable in the index.");
            }
        }
        "review_changes" => {
            use airk_core::changes::review::{ChangeKind, ChangedFile};
            text.push_str("Changed files and impact candidates");
            if let Some(files) = body["files"].as_array() {
                if files.is_empty() {
                    text.push_str("\nNo changed files supplied.");
                }
                for file in files {
                    let change: ChangedFile = read_body(&file["change"])?;
                    let kind = match change.change {
                        ChangeKind::Added => "Added",
                        ChangeKind::Modified => "Modified",
                        ChangeKind::Deleted => "Deleted",
                        ChangeKind::Renamed => "Renamed",
                        ChangeKind::Untracked => "Untracked",
                        ChangeKind::Conflicted => "Conflicted",
                    };
                    let _ = write!(text, "\n\n{kind} · {}", change.path);
                    if let Some(original) = change.original_path {
                        let _ = write!(text, "\nOriginal path: {original}");
                    }
                    if let Some(reads) = file["reads"].as_array() {
                        for read in reads {
                            let response = &read["response"];
                            if response["isError"] == true {
                                text.push_str("\nSome evidence could not be read for this file.");
                            } else if let Some(tool) = read["request"]["tool"].as_str()
                                && matches!(tool, "related_code" | "covering_tests")
                            {
                                let native = super::super::super::native_body(response);
                                match read_summary(tool, &native) {
                                    Ok(summary) => {
                                        let _ = write!(text, "\n{summary}");
                                    }
                                    Err(_) => text
                                        .push_str("\nThe candidate read could not be displayed."),
                                }
                            }
                        }
                    }
                }
            }
            text.push_str("\n\nCandidates are based on indexed evidence. No tests were run.");
            if body["next_offset"].is_number() {
                text.push_str("\nOnly part of the changed-file set was returned.");
            }
        }
        "related_code" => {
            let reply: RelatedReply = read_body(body)?;
            text.push_str("Related code");
            if let Some(target) = reply.target {
                let _ = write!(text, "\nTarget: {}:{}", target.path, target.range.start);
            }
            for row in reply.locations {
                let _ = write!(text, "\n{}:{} · {}", row.path, row.range.start, row.why);
            }
            for row in reply.tests {
                let _ = write!(text, "\nTest candidate · {}", row.path);
            }
            if let Some(note) = reply.note {
                let _ = write!(text, "\n{note}");
            }
            if reply.more > 0 {
                let _ = write!(text, "\n{} more locations available.", reply.more);
            }
        }
        "covering_tests" => {
            let reply: CoveringTests = read_body(body)?;
            let _ = write!(text, "Test candidates for {}", reply.target.path);
            for row in reply.links {
                let _ = write!(text, "\n{}", row.path);
                if !row.tests.is_empty() {
                    let _ = write!(text, " · {}", row.tests.join(", "));
                }
            }
            if let Some(note) = reply.note {
                let _ = write!(text, "\n{note}");
            }
            for command in reply.commands {
                let _ = write!(text, "\nSuggested command: {}", command.command);
            }
            if reply.examination_truncated || reply.more_links > 0 {
                text.push_str("\nOnly part of the test evidence was returned.");
            }
        }
        "session_map" => {
            let reply: SessionMap = read_body(body)?;
            let _ = write!(
                text,
                "Session map · {} indexed files\n{}",
                reply.files, reply.text
            );
        }
        "find_code" => {
            let reply: FindReply = read_body(body)?;
            let _ = write!(text, "Code matches for {}", reply.query);
            if reply.results.is_empty() {
                text.push_str("\nNo matching locations were returned.");
            }
            for row in reply.results {
                let _ = write!(
                    text,
                    "\n{}:{} · {}",
                    row.path,
                    row.line,
                    row.name.as_deref().unwrap_or("Indexed location")
                );
            }
            if reply.limit_reached.is_some() || reply.dropped > 0 {
                text.push_str("\nOnly part of the matching evidence was returned.");
            }
        }
        "trail_query" => {
            let reply: TrailQueryResult = read_body(body)?;
            match reply.result {
                TrailQueryOutcome::Page(page) => {
                    let event_count = page.events.len();
                    let event_label = if event_count == 1 { "event" } else { "events" };
                    let _ = write!(text, "{event_count} {event_label} returned");
                    let notices = page.gaps.len() + page.unavailable.len();
                    if notices > 0 {
                        let label = if notices == 1 { "notice" } else { "notices" };
                        let _ = write!(text, " · {notices} coverage {label}");
                    }
                    for event in &page.events {
                        let _ = write!(
                            text,
                            "\nEvent {} · {}",
                            event.row.sequence,
                            trail_event(&event.row.event)
                        );
                    }
                    for row in page.unavailable {
                        use airk_core::workbench_records::CitationRefusal::*;
                        let reason = match row.reason {
                            OutOfScope => "outside the selected folders",
                            InvalidSnapshot => "the recorded source could not be verified",
                            Missing => "the recording could not be found",
                            Expired => "the recording has expired",
                        };
                        let _ = write!(text, "\nEvent {} withheld · {reason}", row.sequence);
                    }
                    for gap in page.gaps {
                        use airk_core::workbench_records::{
                            GapKind::*,
                            reads::{ReadGapKind::*, TrailReadGapKind::*},
                        };
                        let reason = match gap.kind {
                            Recorded(Unsupported) => "The client could not record this activity.",
                            Recorded(CompletionUnknown) => "Completion could not be confirmed.",
                            Recorded(StreamInterrupted) => "The activity stream ended early.",
                            Recorded(CaptureTruncated) => "Recording reached its size limit.",
                            Recorded(OutOfRoot) => {
                                "Activity concerns files outside the recorded folders."
                            }
                            Recorded(RevisionUnavailable) => {
                                "The indexed version could not be verified."
                            }
                            Projected(UndisclosedText) => {
                                "The current recording detail does not include the text."
                            }
                            Projected(SourceScopeOmitted) => {
                                "Some activity concerns files outside the selected folders."
                            }
                            Projected(ScanLimited) => {
                                "The scan ended before all activity was examined."
                            }
                        };
                        let _ = write!(text, "\nCoverage · {reason}");
                        if let Some(count) = gap.count {
                            let _ = write!(
                                text,
                                " Affected items: {count}. Individual details were not recorded."
                            );
                        }
                    }
                    if page.next_cursor.is_some() {
                        text.push_str("\nLoad more recorded activity with /trail more.");
                    }
                }
                TrailQueryOutcome::Refused(reason) => return Err(record_read_refusal(reason)),
            }
        }
        "read_work" => return record_summary(body),
        _ => text.push_str("Result ready. Export the complete result to inspect its contents."),
    }
    Ok(text)
}

fn trail_event(event: &airk_core::workbench_records::Observation) -> String {
    use airk_core::{
        agent_assist::receipt::{Completion, Termination},
        workbench_records::{Action, AssertionOutcome, McpOutcome, Observation::*},
    };
    match event {
        CommandLaunch { command_text, .. } => format!(
            "Command started · {}",
            command_text
                .as_deref()
                .unwrap_or("Command text is unavailable.")
        ),
        CommandExit { termination, .. } => match termination {
            Termination::Exit { code: 0 } => "Command completed successfully".into(),
            Termination::Exit { .. } => "Command ended unsuccessfully".into(),
            Termination::Timeout => "Command timed out".into(),
            Termination::Cancellation => "Command was interrupted".into(),
            Termination::Signal { .. } => "Command was interrupted".into(),
            Termination::Unknown => "Command outcome could not be confirmed".into(),
        },
        AgentStatement { statement_text } => format!(
            "Agent statement · {}",
            statement_text
                .as_deref()
                .unwrap_or("Reply text is unavailable.")
        ),
        OutputAssertion {
            output, outcome, ..
        } => format!(
            "Output check {} · {}",
            if *outcome == AssertionOutcome::Passed {
                "passed"
            } else {
                "failed"
            },
            retained_location(output)
        ),
        FileAction { source, action } => format!(
            "Observed file activity · {} · {}",
            retained_location(source),
            match action {
                Action::Read => "Read",
                Action::Edit => "Edited",
                Action::Search => "Searched",
            },
        ),
        TestReceipt {
            completion,
            counts,
            failing_names,
            ..
        } => {
            let completion = match completion {
                Completion::FinishedTests => "Tests finished",
                Completion::BuildFailed => "Build failed",
                Completion::BuildOnly => "Build only",
                Completion::DiscoveryOnly => "Test discovery only",
                Completion::Interrupted => "Test run interrupted",
                Completion::Unknown => "Test completion unknown",
            };
            let mut summary = completion.to_owned();
            if let Some(counts) = counts {
                let _ = write!(
                    summary,
                    " · {} passed, {} failed, {} ignored",
                    counts.passed, counts.failed, counts.ignored
                );
            }
            for name in failing_names {
                let _ = write!(summary, "\n  Failing test · {name}");
            }
            summary
        }
        CaseWitness(case) => {
            let status = if case.exit_code == 0 {
                "Command succeeded"
            } else {
                "Command failed"
            };
            let mut summary = format!(
                "Witnessed test case · {} · {status}",
                retained_location(&case.fixture)
            );
            for (index, assertion) in case.assertions.iter().enumerate() {
                let outcome = if assertion.outcome == AssertionOutcome::Passed {
                    "passed"
                } else {
                    "failed"
                };
                let _ = write!(summary, "\n  Check {} {outcome}", index + 1);
            }
            summary
        }
        McpRead(read) if matches!(read.outcome, Some(McpOutcome::Refused { .. })) => {
            "Source read · The service refused the read".into()
        }
        McpRead(read) if read.citations.is_empty() => {
            "Source read · No source location was recorded".into()
        }
        McpRead(read) => format!(
            "Read indexed code · {}",
            read.citations
                .iter()
                .map(retained_location)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        AgentDecision(decision) => agent_decision_summary(&decision.decision),
        Gap => "Some activity could not be recorded".into(),
        WorkspaceChange(change) => change.summary(None),
        WorkspaceCoverage(coverage) => coverage.summary(),
    }
}

pub(super) fn agent_decision_summary(
    decision: &airk_core::workbench_records::AgentDecisionStage,
) -> String {
    use airk_core::workbench_records::{
        AgentDecisionStage, WorkbenchPermissionResolution as Resolution,
    };
    match decision {
        AgentDecisionStage::Prompt {
            text,
            choices,
            labels,
        } => {
            let options = labels
                .as_ref()
                .filter(|labels| !labels.is_empty())
                .map_or_else(
                    || {
                        choices
                            .iter()
                            .map(|choice| choice.label())
                            .collect::<Vec<_>>()
                            .join(" / ")
                    },
                    |labels| labels.join(" / "),
                );
            match text.as_deref() {
                Some(text) => format!("Permission requested · {text}"),
                None if !options.is_empty() => format!("Permission requested · {options}"),
                None => "Permission requested".into(),
            }
        }
        AgentDecisionStage::Resolved { answer, outcome } => match (answer, outcome) {
            (Some(choice), Resolution::Answered) => {
                format!("Permission decision · {}", choice.label())
            }
            (Some(choice), _) => format!(
                "Permission decision · {} · Delivery could not be confirmed",
                choice.label()
            ),
            (None, Resolution::Expired) => "Permission request expired".into(),
            (None, _) => "No permission decision was recorded".into(),
        },
        AgentDecisionStage::Feedback { reason, message } => format!(
            "Agent feedback · {}",
            message.clone().unwrap_or_else(|| reason.to_string())
        ),
    }
}

fn retained_location(source: &airk_core::workbench_records::SourceLocator) -> String {
    let path = &source.source_relative_path;
    match source.lines {
        Some(lines) if lines.first != lines.last => {
            format!("{path}:{}–{}", lines.first, lines.last)
        }
        Some(lines) => format!("{path}:{}", lines.first),
        None => path.clone(),
    }
}

pub(super) fn attachment_evidence_label(
    item: &airk_core::workbench_packet::EvidenceDraft,
) -> String {
    let mut label = evidence_origin(item).to_owned();
    if let Some(lines) = &item.lines {
        let _ = write!(label, " · Lines {}–{}", lines.first, lines.last);
    }
    if let airk_core::workbench_packet::EvidenceEdit::Trim { start, end } = item.edit {
        let _ = write!(label, " · Trimmed to {} bytes", end - start);
    }
    label
}

pub(super) fn evidence_origin(item: &airk_core::workbench_packet::EvidenceDraft) -> &str {
    use airk_core::workbench_packet::EvidenceOrigin;
    match &item.origin {
        EvidenceOrigin::Source(source) => &source.source_relative_path,
        EvidenceOrigin::Screen(source) => screen_name(source.screen_context.operation),
    }
}

pub(super) fn preview_omissions(
    chat: &Chat,
    receipt: &airk_core::workbench_packet::PacketReceipt,
) -> String {
    use airk_core::workbench_packet::OmissionReason;
    let mut text = format!(
        "Local omissions: {}",
        receipt.omissions.len() + chat.edits.removed_evidence.len()
    );
    for item in &chat.edits.removed_evidence {
        let _ = write!(text, "\n{} · Removed from the draft", evidence_origin(item));
    }
    for (position, omitted) in receipt.omissions.iter().enumerate() {
        let numbered = || format!("Evidence {}", position + 1);
        let (label, reason) = if omitted.reason == OmissionReason::SecretRedaction {
            (numbered(), "Details withheld to protect sensitive content")
        } else {
            let label = chat
                .edits
                .evidence(&chat.draft)
                .find(|item| item.id == omitted.item_id)
                .map_or_else(numbered, |item| evidence_origin(item).to_owned());
            let reason = if omitted.reason == OmissionReason::UserRemoved {
                "Removed locally"
            } else {
                "Omitted by the attachment budget"
            };
            (label, reason)
        };
        let _ = write!(text, "\n{label} · {reason}");
    }
    text
}

fn reference_target(reference: &airk_core::workbench_records::RecordReference) -> &'static str {
    airk_core::workbench_records::reads::WorkReadClass::of(reference.class)
        .map_or("Conversation", record_class)
}

pub(super) fn read_body<T: serde::de::DeserializeOwned>(
    body: &serde_json::Value,
) -> Result<T, super::ErrorLine> {
    let mut body = body.clone();
    if let Some(fields) = body.as_object_mut() {
        fields.remove("scope_observation");
        fields.remove("request_id");
    }
    serde_json::from_value(body).map_err(|_| {
        super::owner_error(
            "workbench_result_unavailable",
            "The result could not be displayed. Review the current scope and try again.",
        )
    })
}

fn record_read_refusal(
    reason: airk_core::workbench_records::reads::ReadRefusal,
) -> super::ErrorLine {
    use airk_core::workbench_records::reads::ReadRefusal::*;
    match reason {
        ByteLimit { .. } => super::owner_error(
            "byte_limit",
            "This result is too large to display. Narrow the selection.",
        ),
        CursorExpired => super::owner_error(
            "cursor_expired",
            "This page expired. Start again from the first page.",
        ),
    }
}

pub(super) fn record_class(
    class: airk_core::workbench_records::reads::WorkReadClass,
) -> &'static str {
    use airk_core::workbench_records::reads::WorkReadClass::*;
    match class {
        Decision => "Decision",
        Brief => "Brief",
        ReviewNote => "Review note",
        SelectedEvidence => "Selected evidence",
        ChangeReport => "Change report",
        Activity => "Activity",
        SavedQuery => "Saved search",
        ReusableReadPlan => "Workflow guide",
    }
}

const RECORDS_MORE: &str = include_str!("records-more-label.txt");

fn record_summary(body: &serde_json::Value) -> Result<String, super::ErrorLine> {
    use airk_core::workbench_records::reads::{
        CitationRelation, NativeReadWorkResponse, ProjectWorkListItem, ProjectWorkListOutcome,
        ProjectWorkOmission, ReadWorkOutcome, ReadWorkResponse, SavedWorkBody, WorkListOutcome,
        WorkTraceStatus,
    };
    let reply: NativeReadWorkResponse = read_body(body)?;
    let mut text = String::new();
    let (rows, more) = match reply {
        NativeReadWorkResponse::Legacy(ReadWorkResponse::List(result)) => match result.result {
            WorkListOutcome::Page(page) => (
                page.records
                    .into_iter()
                    .map(|row| (row.reference, row.record.title))
                    .collect::<Vec<_>>(),
                page.next_cursor.is_some(),
            ),
            WorkListOutcome::Refused(reason) => return Err(record_read_refusal(reason)),
        },
        NativeReadWorkResponse::ProjectList(result) => match result.result {
            ProjectWorkListOutcome::Page(page) => {
                let mut rows = Vec::new();
                let mut omitted = Vec::new();
                for (index, item) in page.records.into_iter().enumerate() {
                    match item {
                        ProjectWorkListItem::Found {
                            reference, record, ..
                        } => rows.push((reference, record.title)),
                        ProjectWorkListItem::Omitted { reason } => {
                            omitted.push((index + 1, reason))
                        }
                    }
                }
                if !omitted.is_empty() {
                    let _ = write!(text, "\nRecords withheld: {}", omitted.len());
                    for (position, reason) in omitted {
                        let reason = match reason {
                            ProjectWorkOmission::OutsideScope => "Outside the selected folders",
                            ProjectWorkOmission::ScopeUnverifiable => {
                                "The service could not verify folder scope"
                            }
                        };
                        let _ = write!(text, "\nRecord {position} · {reason}");
                    }
                }
                (rows, page.next_cursor.is_some())
            }
            ProjectWorkListOutcome::Refused(reason) => return Err(record_read_refusal(reason)),
        },
        NativeReadWorkResponse::Legacy(ReadWorkResponse::Record(result)) => {
            let page = match result.result {
                ReadWorkOutcome::Page(page) => page,
                ReadWorkOutcome::Refused(reason) => return Err(record_read_refusal(reason)),
            };
            let continuation = page.next_cursor.as_ref().map(|_| {
                format!(
                    "\n{} linked records loaded. {}",
                    page.references.len(),
                    RECORDS_MORE.trim_end()
                )
            });
            let Some(record) = page.record else {
                return Ok(format!(
                    "The selected record is unavailable in this scope.{}",
                    continuation.as_deref().unwrap_or("")
                ));
            };
            let class = record_class(page.reference.class);
            let _ = write!(text, "\n{}", record.title);
            if record.title != class {
                let _ = write!(text, " · {class}");
            }
            let _ = write!(text, "\nCitations: {}", record.citations.len());
            for (index, citation) in record.citations.iter().enumerate() {
                let relation = match citation.relation {
                    CitationRelation::Reference => "Reference",
                    CitationRelation::Correction => "Correction",
                };
                let target = reference_target(&citation.reference);
                let location = citation.reference.locator.as_ref().map(retained_location);
                let _ = write!(
                    text,
                    "\nCitation {} · {relation} · {target} · {}",
                    index + 1,
                    location
                        .as_deref()
                        .unwrap_or("Source location is unavailable")
                );
            }
            for (index, link) in page.references.iter().enumerate() {
                let status = match link.status {
                    WorkTraceStatus::Resolved => "Verified",
                    WorkTraceStatus::Expired => "Expired",
                    WorkTraceStatus::Missing => "Missing",
                    WorkTraceStatus::Unresolved => "Could not be verified",
                };
                let target = reference_target(&link.reference);
                let _ = write!(text, "\nLinked record {} · {target} · {status}", index + 1);
                if let Some(source) = &link.retained_locator {
                    let _ = write!(text, " · {}", retained_location(source));
                }
            }
            if let Some(owner) = record.decision_owner {
                let _ = write!(text, "\nRecorded by {owner}");
            }
            if let Some(locator) = record.locator {
                let _ = write!(text, "\nSource: {}", locator.source_relative_path);
            }
            if let Some(full) = record.full_text {
                match full.body {
                    SavedWorkBody::Decision { text: body, .. }
                    | SavedWorkBody::Brief { text: body, .. }
                    | SavedWorkBody::ReviewNote { text: body, .. }
                    | SavedWorkBody::SelectedEvidence {
                        excerpt: Some(body),
                        ..
                    } => {
                        let _ = write!(text, "\n\n{body}");
                    }
                    _ => {}
                }
            }
            if let Some(continuation) = continuation {
                text.push_str(&continuation);
            }
            return Ok(text.trim_start().to_owned());
        }
    };
    if more {
        let _ = write!(text, "\n{} loaded. {}", rows.len(), RECORDS_MORE.trim_end());
    }
    if rows.is_empty() && !more {
        text.push_str("\nNo records were returned.");
    }
    for (index, (reference, title)) in rows.iter().enumerate() {
        let _ = write!(
            text,
            "\n{}  {title} · {}",
            index + 1,
            record_class(reference.class)
        );
    }
    Ok(text.trim_start().to_owned())
}

fn permission_scope<'a>(
    review: Option<&'a airk_core::service_events::workbench_lifecycle::WorkbenchProposedChange>,
    path: Option<&str>,
    root: Option<&str>,
    outside: Option<bool>,
) -> (String, &'a str) {
    match review.and_then(|review| review.files.as_ref()) {
        Some(files) => (
            format!("{} files", files.paths.len()),
            files
                .refusal
                .as_deref()
                .unwrap_or("Inside the intended write folder"),
        ),
        None => (
            permission_target(path, root).to_owned(),
            permission_boundary(outside),
        ),
    }
}

fn permission_boundary(outside: Option<bool>) -> &'static str {
    match outside {
        Some(true) => "Outside the intended write folder",
        Some(false) => "Inside the intended write folder",
        None => "Target scope unknown",
    }
}

impl Panels {
    pub fn trail(text: String, more: bool) -> Self {
        Self {
            label: "Recorded activity",
            body: text,
            choices: if more {
                vec![Choice {
                    label: "Load more".into(),
                    detail: "Continue reading this recording.".into(),
                    command: "/trail more".into(),
                }]
            } else {
                Vec::new()
            },
            ..Self::default()
        }
    }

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
        if !self.scroll_choice_detail {
            screen.detail = self
                .choices
                .get(selected)
                .and_then(|item| item.detail.split_once('\n'))
                .map(|(label, text)| Region { label, text });
        }
        if let Some(footer) = self.footer {
            screen.footer = footer;
        }
        screen
    }

    pub fn summary(&self) -> String {
        let mut out = format!("{}\n{}", self.label, self.body);
        for (index, row) in self.choices.iter().enumerate() {
            let _ = write!(out, "\n{}  {}", index + 1, row.label);
            if !row.detail.is_empty() {
                let _ = write!(out, "\n{}", row.detail);
            }
        }
        if let Some((label, body)) = &self.side
            && !body.is_empty()
        {
            let _ = write!(out, "\n\n{label}\n{body}");
        }
        out
    }

    pub fn list(&self, selected: usize) -> String {
        if self.choices.is_empty() {
            return self.body.clone();
        }
        let mut out = self.body.clone();
        if self.scroll_choice_detail
            && let Some(item) = self.choices.get(selected)
        {
            let _ = writeln!(out, "\n{}", item.detail);
        }
        let grouped = self.label == "Commands";
        let start = if grouped {
            0
        } else {
            selected.saturating_sub(1)
        };
        let end = if grouped {
            self.choices.len()
        } else {
            (start + 4).min(self.choices.len())
        };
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
        let choices = chat.permission_menu.iter().enumerate().map(|(index, (request, choice))| {
            if let Some(PermissionRequest { action, target_path, target_root, outside_write_root, review, options, .. }) =
                chat.pending.get(request)
                && let Some(option) = options.iter().find(|option| option.choice_id == *choice)
            {
                let (name, boundary) = permission_scope(
                    review.as_ref(), target_path.as_deref(), target_root.as_deref(), *outside_write_root,
                );
                let proposal = permission_proposal(review.as_ref());
                Choice {
                    label: option.label.clone(),
                    detail: format!("Selected request\n{action} · {name}\n{boundary}\n{proposal}\nUse /permission {} to answer.", index + 1),
                    command: format!("/permission {}", index + 1),
                }
            } else {
                Choice {
                    label: "That permission request ended".into(),
                    detail: "Refresh requests with /permission.".into(),
                    command: "/permission".into(),
                }
            }
        }).collect::<Vec<_>>();
        Self {
            label: "Permission request",
            body: if chat.pending.is_empty() {
                "No current permission requests.".into()
            } else {
                "Choose a response for the request.".into()
            },
            side: Some((
                "Permission level",
                chat.permission_summary()
                    .unwrap_or_else(|| "Permission unavailable.".into()),
            )),
            choices,
            footer: Some("Page Up/Down Scroll  Up/Down Select  Enter Stage answer  F2 Run"),
            scroll_choice_detail: true,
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
                    detail: child_summary(child),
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

    pub fn actions(filter: &str, all: bool, review: bool, pending: bool) -> Self {
        if all || !filter.is_empty() {
            let mut panel = Self::palette(filter);
            if all {
                panel.label = "All commands";
            }
            for item in &mut panel.choices {
                if item.command == "/send" && !review {
                    item.label
                        .push_str(" · Needs a reviewed preview. Run /preview first.");
                }
                if item.command.starts_with("/permission ") && !pending {
                    item.label.push_str(" · No permission request is waiting.");
                }
            }
            return panel;
        }
        let choices = [
            ("Search · Search indexed passages", "/search"),
            ("Search · Open a passage", "/excerpt"),
            ("Search · Find code", "/find"),
            ("Draft and send · Review evidence", "/evidence"),
            ("Draft and send · Check agents", "/clients"),
            ("Draft and send · Review permission", "/mode"),
            ("Draft and send · Preview", "/preview"),
            (
                if review {
                    "Draft and send · Send"
                } else {
                    "Draft and send · Send needs a reviewed preview. Run /preview first."
                },
                "/send",
            ),
            ("Records · Browse records", "/records"),
            ("Records · Open a record", "/record"),
            ("Help · Search release guides", "/help"),
            ("Help · Prepare read-only Help chat", "/help-chat"),
            ("Help · Review feedback before posting", "/feedback"),
            ("All commands", ""),
        ]
        .into_iter()
        .map(|(label, command)| Choice {
            label: label.into(),
            command: command.into(),
            detail: String::new(),
        })
        .collect::<Vec<_>>();
        Self {
            label: "Commands",
            body: "Type to filter commands.".into(),
            choices,
            footer: Some(
                "Up/Down select · Enter stage or open · Esc back · F5 preview · Ctrl+C stop/exit · F1 commands",
            ),
            ..Self::default()
        }
    }

    fn palette(filter: &str) -> Self {
        let filter = filter.trim_start_matches('/').to_lowercase();
        let choices = console_commands()
            .filter(|line| line.starts_with('/') && line.to_lowercase().contains(&filter))
            .map(|line| {
                let (syntax, description) = line.split_once("  ").unwrap_or((line, ""));
                let command = syntax
                    .split_whitespace()
                    .take_while(|word| !word.contains(['<', '[', '|']))
                    .collect::<Vec<_>>()
                    .join(" ");
                Choice {
                    label: description.trim().to_owned(),
                    detail: String::new(),
                    command,
                }
            })
            .collect::<Vec<_>>();
        Self {
            label: "Workbench tasks",
            body: if choices.is_empty() {
                "No matching tasks."
            } else {
                "Type to filter commands."
            }
            .into(),
            footer: Some(
                "Up/Down select · Enter stage · Esc back · F5 preview · Ctrl+C stop/exit · F1 commands",
            ),
            choices,
            ..Self::default()
        }
    }

    pub fn search(
        page: &SearchPage,
        unverified: &std::collections::BTreeSet<airk_core::index_catalog::IndexId>,
    ) -> Self {
        let count = page.passages.len();
        let mut body = if page.cursor.is_some() {
            format!(
                "Query: {}\n{count} loaded · More available (/more)",
                page.query
            )
        } else {
            let noun = if count == 1 { "passage" } else { "passages" };
            format!("Query: {}\n{count} selectable {noun}", page.query)
        };
        if let Some(scoring) = &page.scoring {
            let _ = write!(
                body,
                "\n{}",
                super::super::super::scoring_order_text(scoring, true)
            );
        }
        let choices = page
            .display_positions()
            .into_iter()
            .enumerate()
            .map(|(offset, i)| {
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
                        "{location} · {}{}",
                        passage.index_name,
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
                    command: format!("/excerpt {}", offset + 1),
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
        let choices: Vec<_> = chat.edits.evidence(&chat.draft)
            .enumerate()
            .map(|(index, item)| {
                let origin = evidence_origin(item);
                let detail = match &item.origin {
                    EvidenceOrigin::Source(_) => {
                        let description = chat.attachment_label(item);
                        let text = item.reviewed_excerpt().unwrap_or("The reviewed text is unavailable.");
                        format!("Evidence {} · {description}\n{text}", index + 1)
                    }
                    EvidenceOrigin::Screen(_) => {
                        use airk_core::workbench_packet::EvidenceEdit;
                        let size = item.reviewed_excerpt().map_or_else(
                            |_| "Attachment size is unavailable.".into(),
                            |text| format!("Attachment text: {} UTF-8 bytes", text.len()),
                        );
                        let summary = match item.edit {
                            EvidenceEdit::Original => chat.edits.screen_summaries.get(&item.id)
                                .map_or("The screen observations are unavailable for this attachment.", String::as_str),
                            _ => "This screen attachment was edited. Export the context to inspect its retained text.",
                        };
                        let observed = summary.strip_prefix(origin)
                            .and_then(|rest| rest.strip_prefix('\n')).unwrap_or(summary);
                        format!("Evidence {} · {origin}\n{size}\n{observed}", index + 1)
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
                    detail,
                    command: format!(
                        "/evidence {} {}",
                        if item.removed {
                            "restore"
                        } else if item.pinned {
                            "unpin"
                        } else {
                            "pin"
                        },
                        index + 1
                    ),
                }
            })
            .collect();
        Self {
            label: "Evidence",
            side: Some(("Draft and destination", Self::draft_summary(chat))),
            body: format!(
                "Include context: {}\n{} in context · {} removed (restorable)",
                if chat.draft.context_enabled {
                    "On"
                } else {
                    "Off"
                },
                chat.draft.evidence.len(),
                chat.edits.removed_evidence.len()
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
        let Some(review) = &chat.review else {
            return Self::default();
        };
        let receipt = &review.receipt;
        let mut body = format!(
            "Destination: {}\n{}\nClient: {}\nPermission: {}\nBilling: unknown\nHistory: {}",
            review.binding.destination,
            chat.write_boundary(
                review.binding.intended_write_folder.as_deref(),
                Some(review.binding.effective_edit_mode)
            ),
            super::agent_name(&review.binding.adapter_id),
            chat.edit_mode_label(),
            match review.binding.history {
                super::History::Fresh => "New conversation",
                super::History::Resume { .. } => "Continue the existing conversation",
            }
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
            "Include context: {}\n{} / {} UTF-8 attachment bytes\n\nIncluded in this packet",
            if receipt.context_enabled { "On" } else { "Off" },
            receipt.attachment_bytes,
            receipt.attachment_budget_bytes
        );
        let evidence = |id| chat.draft.evidence.iter().find(|item| item.id == id);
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
                let label = chat.attachment_label(item);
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
        lines.push(PanelLine::text(format!(
            "\n{}",
            preview_omissions(chat, receipt)
        )));
        let context = PanelLine::plain(&lines);
        if lines.iter().all(|line| line.badge.is_none()) {
            lines.clear();
        }
        Self {
            side_lines: lines,
            label: "Outgoing draft",
            body,
            side: Some(("Attachment and context", context)),
            footer: Some("F3 Draft details  F6 Confirm Send  F1 Actions  PgUp/PgDn"),
            ..Self::default()
        }
    }

    pub fn clients(clients: &[airk_core::workbench_owner::WorkbenchClientCapability]) -> Self {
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
                    review,
                    ..
                } = event
                {
                    let (target, boundary) = permission_scope(
                        review.as_ref(),
                        target_path.as_deref(),
                        target_root.as_deref(),
                        *outside_write_root,
                    );
                    let _ = write!(out, "\n{action} · {target} · {boundary}");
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
            && let Some(item) = self.edits.evidence(&self.draft).nth(selected)
        {
            let _ = write!(
                out,
                "\nSelected evidence {} of {}",
                selected + 1,
                self.draft.evidence.len() + self.edits.removed_evidence.len()
            );
            if let airk_core::workbench_packet::EvidenceOrigin::Source(source) = &item.origin {
                let _ = write!(out, " · Indexed version {}", source.publication.generation);
            }
        }
        if view == PAGE_TITLES.search && self.search.binding.is_some() {
            let page = &self.search;
            let count = page.passages.len();
            let _ = write!(
                out,
                "\nCoverage: {}",
                if page.partial { "partial" } else { "complete" }
            );
            if page.cursor.is_some() {
                let _ = write!(out, " · {count} loaded · More available");
            } else {
                let start = selected.saturating_sub(1).min(count.saturating_sub(1));
                let end = (start + 4).min(count);
                let _ = write!(
                    out,
                    " · Showing {}–{end} of {count}",
                    if count == 0 { 0 } else { start + 1 }
                );
            }
            if page.truncated {
                out.push_str(" · Results truncated");
            }
            if let Some(item) = page.displayed_passage(selected) {
                let _ = write!(
                    out,
                    " · Selected indexed version {}",
                    item.origin.publication.generation
                );
                if item.hit.truncated {
                    out.push_str(" · Excerpt truncated");
                }
            }
            if !page.coverage_notice.is_empty() {
                let _ = write!(out, "\n{}", page.coverage_notice);
            }
            if let Some(notice) = self.search_scoring_off_notice() {
                let _ = write!(out, "\n{notice}");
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
