// SPDX-License-Identifier: Apache-2.0
//! The foreground terminal owns the reviewed preview and the human Send.

mod activity;
mod cases;
mod decisions;
mod help;
mod index_setup;
mod link;
#[cfg(test)]
mod permission_tests;
mod permissions;
mod project;
mod reconnect;
mod scope;
mod search;
#[cfg(test)]
mod search_fixture;
mod terminal;
#[cfg(test)]
mod test_chat;
mod transfer;
mod views;

use super::{
    Context, ErrorLine, ExitClass, Incarnation, Selection, TurnDraft, TurnOutcome,
    draft::{self, Action, DraftEdits},
    fail, id,
};
use crate::{
    cli::{Io, case, feedback},
    contract::workbench_owner::{
        WorkbenchBilling, WorkbenchOwnerOutcome as Outcome, WorkbenchOwnerRequest as Request,
        WorkbenchPrepareTurn, WorkbenchSendTurn,
    },
    workbench::{ConsoleEditMode, ConsoleOptions, HELP_CHAT_SKILL},
};
use airk_core::{
    agent_assist::settings::workbench_permissions::PermissionReview,
    combined_reads::SelectedScopeObservation,
    index_catalog::QueryProject,
    service::ControlResponse,
    service_events::workbench_lifecycle::{
        WorkbenchChildSnapshot, WorkbenchEditMode, WorkbenchOwnerEvent, WorkbenchStopStatus,
        WorkbenchTerminalKind, WorkbenchTurnCursor, WorkbenchTurnPhase, WorkbenchTurnSnapshot,
    },
    workbench_admission::{
        EditMode, History, TurnKind, WorkbenchAdmissionBinding, WorkbenchAdmissionControl,
        WorkbenchEvidenceWarning, WorkbenchSnapshotWarning,
    },
    workbench_packet::{EvidenceDraft, EvidenceOrigin, TurnRequest, TurnResult, VisibleSkill},
    workbench_records::{
        SnapshotStatus,
        reads::{
            ProjectWorkList, ProjectWorkListItem, ProjectWorkListOutcome, ProjectWorkListResult,
            READ_WORK_TOOL, WorkReadRef,
        },
    },
    workbench_scoring::{
        ContextScoring, ContextSelection, Request as ScoringRequest, ScoringUse,
        Status as ScoringStatus,
    },
};
use link::Owner;
use scope::Scope;
use serde_json::{Map, Value, value::to_raw_value};
use std::{
    collections::BTreeMap,
    io,
    sync::{
        LazyLock,
        mpsc::{RecvTimeoutError, sync_channel},
    },
    thread,
    time::Duration,
};
use terminal::{Input, Screen, Terminal};
use views::Panels;

use super::super::super::{CLI_NAME, Output, VERSION, json_line, window_control_path};

#[derive(serde::Deserialize)]
struct WorkbenchPageTitles {
    search: &'static str,
    evidence: &'static str,
    activity: &'static str,
    records: &'static str,
    help: &'static str,
}

static PAGE_TITLES: LazyLock<WorkbenchPageTitles> = LazyLock::new(|| {
    serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packages/ui/src/workbench-page-titles.json"
    )))
    .expect("bundled Workbench page titles")
});

const TICK: Duration = Duration::from_millis(125);
const SEARCH_SCORING_STATUS_BUDGET: Duration = Duration::from_millis(500);
const INPUT_LIMIT: usize = 65_536;
const ACTIVITY_LIMIT: usize = 128 * 1024;
const EVIDENCE_EVICTED: &str = "Removed evidence limit reached. ";
const COMMANDS: &str = concat!(
    "Enter runs a typed /command or previews text. F2 also runs typed commands.\n",
    "/search <query>      Search indexed passages\n",
    "/more                Continue the most recent Search page\n",
    "/index-setup <number>  Open index management for an unpublished Search member\n",
    "/excerpt <number>    Inspect a returned indexed passage\n",
    "/find <query>        Find code definitions or uses\n",
    "/read-document <file>  Read a document by path or Search passage number\n",
    "/impact <paths>      Review changed paths or paste a unified diff\n",
    "/related <symbol or file>  Read related code or enter change followed by a description\n",
    "/map [focus]         Read all relationships, components or testing\n",
    "/tests <file>        Find candidate tests for an indexed file\n",
    "/evidence            Inspect the draft evidence\n",
    "/evidence add <screen or number>  Attach the current read or a Search passage\n",
    "/evidence pin|remove|restore <number>  Change an attachment in the draft\n",
    "/evidence forget [number]  Forget one item or clear all removed evidence\n",
    "/evidence trim <number> | <text>  Keep unique text from an attachment\n",
    "/evidence trim <number> <start> <end>  Keep a range of UTF-8 bytes, for example /evidence trim 1 12 28\n",
    "/evidence original <number>  Restore the original excerpt\n",
    "/export <file>      Save the complete last result to a new JSON file\n",
    "/preview             Review the exact outgoing packet\n",
    "/retry               Prepare a fresh preview after agent feedback\n",
    "/send                Request a fresh Send confirmation\n",
    "/permission          Inspect pending requests and offered choices\n",
    "/permission <number>  Answer the reviewed permission request\n",
    "/subagents          Show current children and their status\n",
    "/subagents on|off   Set child admission on a draft\n",
    "/stop [child-id]    Stop an active turn or child\n",
    "/records             Browse saved records\n",
    "/records more        Open the next page of records\n",
    "/record <number>     Open a record from the displayed page\n",
    "/transfer            Review an export or import of saved records\n",
    "/turn-activity [more]  Read the current turn's recorded outline and agent reply\n",
    "/trail [current|more]  Reopen recorded activity or load its next page\n",
    "/clients            List installed client capabilities\n",
    "/skills [agent [install|update|remove|restore skill revision]]   Manage personal AIRK skills\n",
    "/client <adapter>   Select a client for subsequent previews\n",
    "/mode [full|auto|ask|inherit|read-only]   Inspect or change the draft permission\n",
    "/mode save|clear|revoke   Save the selected level, clear it, or revoke Full access acknowledgement\n",
    "/mode acknowledge    Acknowledge the warning you reviewed\n",
    "/help [question]    Search the release guides in plain words\n",
    "/help-chat <question>  Preview a read-only Help chat turn\n",
    "/feedback           Review a public issue before posting\n",
    "/scoring [on|off|screen on|screen off]  Inspect or change local scoring\n",
    "/worksheet <present source> <absent source> | <present> | <absent>   Check indexed output excerpts\n",
    "/review new <approval|patch|hold|wording> [evidence number]   Start a local role decision\n",
    "/review subject|first|second|basis|author <text>   Edit a review field\n",
    "/review save|confirm  Review and confirm a scoped save\n",
    "/review reopen <number>  Reopen a decision from the Records page\n",
    "/review note|citation [number]   Read a single reopened detail\n",
    "/case open [number]   Browse or open a witnessed QA run\n",
    "/case check <present> | <absent>  Check the build and fixture from the selected run\n",
    "/case accept <author> | <note>  Accept this case after qualification\n",
    "/case reopen <number>  Reopen a case decision from the Records page\n",
    "/case note|receipt   Read one detail of the reopened decision\n",
    "/activity           Show live output and outcomes\n",
    "/exit               Close this console owner\n",
);

fn console_commands() -> impl Iterator<Item = &'static str> {
    COMMANDS.lines().chain(draft::COMMANDS.lines())
}

struct ScreenRead {
    item: EvidenceDraft,
    summary: String,
}

struct Review {
    packet: Box<TurnRequest>,
    receipt: airk_core::workbench_packet::PacketReceipt,
    read_binding: search::SearchBinding,
    evidence_warnings: Vec<WorkbenchEvidenceWarning>,
    screen_context_scoring: Option<ContextSelection>,
    binding: WorkbenchAdmissionBinding,
    allow_subagents: bool,
    send_anyway: bool,
}

fn context_scoring_text(selection: &ContextSelection, draft: &[EvidenceDraft]) -> String {
    let names = |ids: &[Incarnation]| {
        if ids.is_empty() {
            return "None".to_owned();
        }
        ids.iter()
            .map(|id| {
                let label =
                    draft
                        .iter()
                        .find(|item| item.id == *id)
                        .map(|item| match &item.origin {
                            EvidenceOrigin::Source(src) => src.source_relative_path.as_str(),
                            EvidenceOrigin::Screen(src) => {
                                views::screen_name(src.screen_context.operation)
                            }
                        });
                match label {
                    Some(name) => safe(name, false),
                    None => "Evidence unavailable".into(),
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let detail = match &selection.scoring {
        ContextScoring::Disabled => "Screen context scoring is off.".into(),
        ContextScoring::Ordinary { reason } => {
            use airk_core::workbench_scoring::ReadRefusal;
            let reason = match reason {
                ReadRefusal::ModelAbsent => "the local scoring model is unavailable",
                ReadRefusal::Integrity => "the local scoring model could not be verified",
                ReadRefusal::InsufficientHostMemory => {
                    "the machine has too little memory for local scoring"
                }
                ReadRefusal::Budget | ReadRefusal::TimedOut => {
                    "local scoring reached its time or work limit"
                }
                ReadRefusal::Busy => "local scoring was busy",
                ReadRefusal::ConfigurationChanged => "the scoring settings changed",
                ReadRefusal::Unsupported | ReadRefusal::Runtime => "local scoring was unavailable",
            };
            format!("Using the unscored selection because {reason}.")
        }
        ContextScoring::Scored {
            ranked_item_ids,
            ordinary_count,
            eligible_count,
            truncated,
            scored_query_tokens,
            ..
        } => {
            let mut text = format!(
                "Scored {} of {ordinary_count} eligible screen items, in relevance order: {}.",
                ranked_item_ids.len(),
                names(ranked_item_ids)
            );
            let shortened: Vec<_> = truncated
                .iter()
                .map(|row| (names(&[row.item_id]), row.scored_passage_tokens))
                .collect();
            for note in airk_core::workbench_scoring::coverage_notes(
                ScoringUse::ScreenContext,
                ranked_item_ids.len(),
                *eligible_count,
                &shortened,
                *scored_query_tokens,
            ) {
                text.push(' ');
                text.push_str(&note);
            }
            text
        }
    };
    format!(
        "{detail}\nUnscored selection: {}.",
        names(&selection.ordinary_selected_item_ids)
    )
}

struct Active {
    click: Incarnation,
    packet: Incarnation,
    cursor: Option<WorkbenchTurnCursor>,
    recorded: bool,
}

enum ScopeRefresh {
    Current,
    Renewed,
    Changed(String),
}

struct Chat {
    owner: Owner,
    scope: Scope,
    conversation: Incarnation,
    draft: TurnDraft,
    edits: DraftEdits,
    project: QueryProject,
    indexes: Vec<airk_core::index_catalog::IndexId>,
    adapter: String,
    permission: Option<PermissionReview>,
    startup_notice: Option<String>,
    /// What a project without saved defaults left out of this read scope.
    scope_notice: Option<String>,
    /// Chosen for this conversation. None follows the agent's saved or factory preference.
    mode: Option<ConsoleEditMode>,
    allow_subagents: bool,
    pending: BTreeMap<Incarnation, WorkbenchOwnerEvent>,
    permission_menu: Vec<(Incarnation, String)>,
    record_query: Option<ProjectWorkList>,
    trail_query: Option<airk_core::workbench_records::reads::TrailQuery>,
    record_addresses: Vec<(airk_core::index_catalog::IndexId, WorkReadRef)>,
    transfer_pending: Option<transfer::Pending>,
    children: BTreeMap<Incarnation, WorkbenchChildSnapshot>,
    clients: Vec<airk_core::workbench_owner::WorkbenchClientCapability>,
    retained_result: Option<Value>,
    cases: cases::CaseReview,
    turn_activity: Option<activity::TurnActivity>,
    decision: decisions::DecisionReview,
    search: search::SearchPage,
    search_scoring_disabled: bool,
    help: help::Help,
    unverified: std::collections::BTreeSet<airk_core::index_catalog::IndexId>,
    screen: Option<ScreenRead>,
    working_directory: String,
    folder_name: Option<String>,
    write_root_enforced: bool,
    review: Option<Review>,
    confirmation: Option<Incarnation>,
    active: Option<Active>,
}

pub(super) fn run(cx: &mut Context, selection: Selection, options: ConsoleOptions) -> u8 {
    let outcome = (|| {
        let control = window_control_path(&selection)?;
        let mut terminal = Terminal::open()?;
        let mut editor = terminal::Editor::default();
        let Some(project) = project::select(&control, &mut terminal, options.project)? else {
            return Ok(());
        };
        let opening = Screen::new("Workbench", &project.name, "Project", "Opening Workbench…");
        terminal.paint(&opening, "", 0)?;
        let project_id = project.id;
        let mut chat = match Chat::open(control.clone(), &selection, project, options.clone(), None)
        {
            Ok(chat) => chat,
            Err(error) if reconnect::interrupted(&error) => {
                if reconnect::protocol_error(&error) && cx.output == Output::Json {
                    check_output(json_line(cx, &error))?;
                }
                let Some(mut fresh) =
                    reconnect::reconnect(&mut terminal, &mut editor, &error, false, || {
                        let project = project::selected(&control, project_id, None)?;
                        Chat::open(control.clone(), &selection, project, options.clone(), None)
                    })?
                else {
                    return Ok(());
                };
                if let Some(class) = reconnect::drop_class(&error) {
                    let _ = fresh.scope.report_connection(Some(class));
                }
                fresh
            }
            Err(error) => return Err(error),
        };
        chat.run(cx, &mut terminal, &selection, &mut editor)
    })();
    match outcome {
        Ok(()) => ExitClass::Success.code(),
        Err(error) => fail(cx, &with_recovery(error)),
    }
}

impl Chat {
    fn open(
        control: std::path::PathBuf,
        selection: &Selection,
        project: QueryProject,
        options: ConsoleOptions,
        returning: Option<(&Scope, &SelectedScopeObservation)>,
    ) -> Result<Self, ErrorLine> {
        let working_directory = selection
            .root
            .canonicalize()
            .ok()
            .filter(|path| path.is_dir())
            .and_then(|path| path.to_str().map(str::to_owned))
            .ok_or_else(|| {
                owner_error(
                    "workbench_route_unavailable",
                    "The intended working folder is unavailable.",
                )
            })?;
        let explicit_indexes = (!options.index.is_empty()).then(|| options.index.clone());
        let (indexes, scope_notice) = project::indexes(&project, options.index, || {
            crate::admin::describe_project(&control, VERSION, project.id)
        })?;
        let scope = Scope::open(
            control,
            project.id,
            indexes.clone(),
            explicit_indexes,
            returning,
        )?;
        let observed = scope.observe()?;
        let folder_name = scope.folder_name(&working_directory);
        let mut owner = Owner::open(&scope)?;
        let requested = permissions::draft(options.edit_mode);
        let clients = crate::workbench::client_routes();
        let mut selected = None;
        let mut startup_notice = None;
        // An empty retained adapter explicitly keeps Search only across a
        // reconnect or index setup, even if a new agent becomes available.
        for client in &clients {
            let explicit = options.adapter.as_deref();
            if explicit.map_or(!client.available, |id| id != client.adapter_id) {
                continue;
            }
            match permissions::query(&mut owner, &scope, &client.adapter_id, requested) {
                Ok(review) if explicit.is_some() || review.effective.is_some() => {
                    selected = Some((client, Some(review)));
                    break;
                }
                Err(error) if reconnect::interrupted(&error) => return Err(error),
                Err(error) => {
                    startup_notice.get_or_insert_with(|| {
                        format!("{}: {}", agent_name(&client.adapter_id), error.message)
                    });
                }
                Ok(review) => {
                    startup_notice.get_or_insert_with(|| {
                        format!(
                            "{}: {}",
                            agent_name(&client.adapter_id),
                            permissions::summary(&review)
                        )
                    });
                }
            }
            if explicit.is_some() {
                selected = Some((client, None));
                break;
            }
        }
        if let Some(id) = options.adapter.as_deref().filter(|id| !id.is_empty())
            && selected.is_none()
        {
            return Err(owner_error(
                "workbench_route_unavailable",
                &format!("The agent {id} is unknown. Use /clients to choose a known client."),
            ));
        }
        let (adapter, destination, write_root_enforced, permission) = selected.map_or_else(
            || (String::new(), "Search only".into(), false, None),
            |(client, permission)| {
                (
                    client.adapter_id.clone(),
                    client.destination.clone(),
                    client.write_root_enforced,
                    permission,
                )
            },
        );
        Ok(Self {
            owner,
            scope,
            conversation: id()?,
            draft: TurnDraft {
                revision: id()?,
                read_scope_id: observed.selection.scope_identity,
                destination,
                prompt: String::new(),
                history: Vec::new(),
                skill: None,
                context_enabled: true,
                attachment_budget_bytes: None,
                evidence: Vec::new(),
            },
            edits: DraftEdits::default(),
            project,
            indexes,
            adapter,
            permission,
            startup_notice,
            scope_notice,
            mode: options.edit_mode,
            allow_subagents: false,
            pending: BTreeMap::new(),
            permission_menu: Vec::new(),
            record_query: None,
            trail_query: None,
            record_addresses: Vec::new(),
            transfer_pending: None,
            children: BTreeMap::new(),
            clients,
            retained_result: None,
            cases: cases::CaseReview::default(),
            turn_activity: None,
            decision: Default::default(),
            search: search::SearchPage::default(),
            search_scoring_disabled: false,
            help: help::Help::default(),
            unverified: Default::default(),
            screen: None,
            working_directory,
            folder_name,
            write_root_enforced,
            review: None,
            confirmation: None,
            active: None,
        })
    }

    fn connected(
        &mut self,
        cx: &mut Context,
        terminal: &mut Terminal,
        selection: &Selection,
        editor: &mut terminal::Editor,
        reconnected: Option<(bool, String)>,
    ) -> Result<(), ErrorLine> {
        let (mut view, mut detail, mut panels, mut observed_binding) =
            if let Some((unknown_outcome, permission)) = reconnected {
                // Reopen already admitted the replacement grant and checked its
                // destination. Show the retained draft immediately. Commands
                // and lease refreshes still observe publication state.
                let mut detail =
                    "Connection restored. Preview again before Send. Press F5 to review the draft."
                        .to_owned();
                if !permission.is_empty() {
                    detail.push('\n');
                    detail.push_str(&permission);
                }
                if unknown_outcome {
                    detail.push_str(
                        "\nThe interrupted turn outcome is unknown. Check it before sending again.",
                    );
                }
                let panels = Panels {
                    label: "Draft kept",
                    body: detail.clone(),
                    footer: Some("F5 Preview draft  F1 Actions  F10 Exit"),
                    ..Panels::default()
                };
                ("Reconnected", detail, panels, None)
            } else {
                let view = "Projects and scope";
                let binding = self.scope_with_notice(
                    terminal,
                    view,
                    "Checking project scope…",
                    editor.visible(),
                )??;
                let panels = Panels {
                    label: "Project and client",
                    body: self.introduction(terminal::color_mode()),
                    side: Some(("Index coverage", binding.coverage())),
                    ..Panels::default()
                };
                (view, self.introduction(false), panels, Some(binding))
            };
        let mut reported_grant_refusal = None;
        let mut selected = 0usize;
        let mut raw = false;
        let mut case_note = None;
        let mut palette_all = false;
        let mut activity = String::new();
        let mut scroll = 0;
        let mut follow = true;
        let mut search_replaced = false;
        let mut stale_passage_input = false;
        loop {
            let refresh = self.scope.renewal_due();
            let (events, observed) = capture(cx, |cx| {
                self.renew()?;
                self.read_active(cx)
            });
            if let Err(error) = observed {
                match error.code.as_str() {
                    crate::workbench::broker::BUSY => self.scope.report_busy(),
                    crate::workbench::broker::CAPACITY => {}
                    _ => return Err(unknown_if_active(error, self.active.is_some())),
                }
                if cx.output == Output::Json {
                    check_output(json_line(cx, &error))?;
                }
                view = "Workbench response";
                detail = error.message;
                panels = Panels::default();
            }
            append_activity(&mut activity, &events);
            if !events.is_empty() {
                match (view, panels.label) {
                    ("Permissions", "Permission request") => panels = Panels::permissions(self),
                    ("Sub-agents", "Sub-agents") => panels = Panels::children(self),
                    _ => {}
                }
            }
            // Edits buffered during admission still belong to the disconnected screen.
            if std::mem::take(&mut editor.resuming)
                && !editor.drain_offline(|| terminal.read_pending())?
            {
                return Ok(());
            }
            let terminal::Editor {
                composer: input,
                filter,
                pasted,
                limited,
                returned,
                idle_exit,
                ..
            } = &mut *editor;
            let palette = filter.as_deref().map(|query| {
                Panels::actions(
                    query,
                    palette_all,
                    self.review.is_some(),
                    !self.pending.is_empty(),
                )
            });
            let observed_panels = match view {
                title if title == PAGE_TITLES.search && self.search.binding.is_some() => {
                    Some(Panels::search(&self.search, &self.unverified))
                }
                "Turn activity" => self
                    .turn_activity
                    .as_ref()
                    .map(activity::TurnActivity::panels),
                _ => None,
            };
            let display = palette
                .as_ref()
                .or(observed_panels.as_ref())
                .unwrap_or(&panels);
            selected = selected.min(display.choices.len().saturating_sub(1));
            let full_case;
            let rows;
            let body = if palette.is_none() && raw && view == "QA case review" {
                full_case = self.cases.full_result(&detail);
                full_case.as_ref()
            } else if palette.is_some() || (!raw && !display.label.is_empty()) {
                rows = display.list(selected);
                &rows
            } else if view == PAGE_TITLES.activity {
                &activity
            } else {
                &detail
            };
            let header = self.project.name.as_str();
            let mut screen = if palette.is_some() {
                display.screen("Commands", header, body, selected)
            } else if raw || display.label.is_empty() {
                Screen::new(view, header, if raw { "Full result" } else { view }, body)
            } else {
                display.screen(view, header, body, selected)
            };
            if filter.is_none() && case_note.is_none() {
                screen.footer = if self.confirmation.is_some() {
                    "Type SEND code then Enter or F2 · Empty Enter cancels"
                } else {
                    terminal::COMMAND_FOOTER
                };
            }
            screen.disclosures = self.disclosures(view, selected, observed_binding.as_ref());
            if raw && view == PAGE_TITLES.search && palette.is_none() {
                screen.disclosures = screen
                    .disclosures
                    .lines()
                    .filter(|notice| !body.lines().any(|line| line == *notice))
                    .collect::<Vec<_>>()
                    .join("\n");
            }
            if filter.is_some() {
                let notice = match view {
                    "Reconnected" => Some(detail.as_str()),
                    "Workbench response" => detail.lines().next(),
                    _ => None,
                };
                if let Some(notice) = notice {
                    screen.disclosures.push('\n');
                    screen.disclosures.push_str(notice);
                }
            }
            screen.status = Some(self.terminal_status());
            if *limited {
                screen
                    .disclosures
                    .push_str("\nInput limit reached (64 KiB). Additional text was dropped.");
            }
            if filter.is_none() && case_note.is_none() && *pasted && typed_slash_command(input) {
                screen
                    .disclosures
                    .push_str("\nPasted text: F2 runs the command; Enter previews it.");
            }
            if idle_exit.armed(std::time::Instant::now()) {
                screen.disclosures.push('\n');
                screen.disclosures.push_str(terminal::EXIT_NOTICE);
            }
            if filter.is_none() && !raw && view == "QA case review" {
                screen.qualified_case = self.cases.qualified_view();
            }
            if view == "Accept this case" && case_note.is_some() {
                screen.disclosures = format!(
                    "Decision ready · Recorded by Local QA\n{}",
                    self.cases
                        .qualified_view()
                        .map_or("", |(metadata, _)| metadata)
                );
            }
            if view == "Projects and scope" && !raw && filter.is_none() {
                screen.published = observed_binding
                    .as_ref()
                    .map(search::SearchBinding::published);
            }
            if view == PAGE_TITLES.search
                && self.search.binding.is_some()
                && !raw
                && filter.is_none()
            {
                screen.results = Some((&self.search, selected));
            }
            let (page, offset) = terminal.paint(
                &screen,
                filter.as_deref().unwrap_or(input),
                if view == PAGE_TITLES.activity && follow && filter.is_none() {
                    usize::MAX
                } else {
                    scroll
                },
            )?;
            scroll = offset;
            let composer =
                (filter.is_none() && !*pasted && case_note.is_none()).then_some(&mut *input);
            // Keys already buffered at a Search replacement were entered against
            // the previous display. Keep their text, but do not run its numbers.
            search_replaced = search_replaced && terminal.has_pending_input()?;
            let event =
                terminal::Event::poll(refresh, composer, self.confirmation, || terminal.read())?;
            let mut catalog_refreshed = false;
            if event.checks_scope() {
                let notice = match &event {
                    terminal::Event::Run(line) => Some(command_notice(line)),
                    terminal::Event::Key(_) if filter.is_some() => Some("Checking project scope…"),
                    terminal::Event::Key(Input::Preview) if self.confirmation.is_none() => {
                        Some("Preparing preview…")
                    }
                    terminal::Event::Key(Input::Command) if case_note.is_some() => {
                        Some("Saving case decision…")
                    }
                    terminal::Event::Key(Input::Command) => Some(command_notice(input)),
                    terminal::Event::Key(Input::Enter) if self.confirmation.is_some() => {
                        Some("Checking project scope…")
                    }
                    terminal::Event::Key(Input::Enter)
                        if view == PAGE_TITLES.search
                            && input.is_empty()
                            && !raw
                            && !panels.choices.is_empty() =>
                    {
                        Some("Reading passage…")
                    }
                    terminal::Event::Key(Input::Enter) => Some("Preparing preview…"),
                    terminal::Event::Key(_) => Some("Checking project scope…"),
                    // Periodic lease and scope maintenance leaves the current view in place.
                    terminal::Event::Refresh | terminal::Event::Idle => None,
                };
                let text = match &event {
                    terminal::Event::Run(line) => line,
                    _ => filter.as_deref().unwrap_or(input),
                };
                let pending =
                    notice.map(|notice| Screen::new(view, &self.project.name, "Workbench", notice));
                let mut current = event.before_scope_check(
                    pending.as_ref(),
                    |screen| terminal.paint(screen, text, 0).map(|_| ()),
                    || self.scope.search_binding(),
                )?;
                if let Err(error) = &current
                    && reconnect::drop_class(error).is_some()
                {
                    if let terminal::Event::Run(line) = event {
                        returned.put_back(input, line);
                    }
                    return Err(error.clone());
                }
                if let Err(error) = &current
                    && scope::catalog_refusal(error)
                {
                    // Keep the current turn owner and Stop usable. Regrant only
                    // on a foreground request, once it can be fenced safely.
                    if matches!(event, terminal::Event::Refresh) {
                        continue;
                    }
                    if self.active.is_none() {
                        let confirming_send = self.confirmation.is_some()
                            || matches!(event, terminal::Event::Key(Input::Send))
                            || matches!(&event, terminal::Event::Run(line) if line.split_whitespace().next() == Some("/send"));
                        let confirming_write = confirming_send
                            || matches!(&event, terminal::Event::Run(line) if catalog_write_command(line))
                            || (case_note.is_some()
                                && matches!(event, terminal::Event::Key(Input::Command)));
                        let previous = self.draft.read_scope_id;
                        let refreshed = self.refresh_catalog();
                        catalog_refreshed = self.draft.read_scope_id != previous;
                        let notice = match refreshed {
                            Ok(ScopeRefresh::Current) => Some(error.message.clone()),
                            Ok(ScopeRefresh::Renewed) if !confirming_write => {
                                current = self.scope.search_binding().map_err(scoped_again);
                                current.as_ref().err().map(|error| error.message.clone())
                            }
                            Ok(ScopeRefresh::Renewed) if confirming_send => Some(
                                "Nothing was sent. Run /preview and confirm Send again.".into(),
                            ),
                            Ok(ScopeRefresh::Renewed) => Some("Nothing was saved or changed. Review the action and confirm again.".into()),
                            Ok(ScopeRefresh::Changed(notice)) => Some(notice),
                            Err(error) => Some(error.message),
                        };
                        if let Some(notice) = notice {
                            if let terminal::Event::Run(line) = event {
                                returned.put_back(input, line);
                            }
                            observed_binding = None;
                            view = "Workbench response";
                            detail = notice;
                            panels = Panels::default();
                            scroll = 0;
                            continue;
                        }
                    }
                }
                let changed = match &current {
                    Ok(new) if !catalog_refreshed => observed_binding
                        .as_ref()
                        .filter(|old| {
                            old.scope.selection.scope_identity == self.draft.read_scope_id
                        })
                        .and_then(|old| old.verify_scope(new).err()),
                    Ok(_) => None,
                    Err(err) if self.active.is_some() && scope::catalog_refusal(err) => None,
                    Err(err)
                        if err.code == airk_core::workbench_admission::PUBLICATION_UNVERIFIED =>
                    {
                        None
                    }
                    Err(err) => Some(err.clone()),
                };
                // A revoked window stays unusable. Report the transition once so the
                // person can still operate local commands or explicitly reopen the project.
                let changed = match changed {
                    Some(error) if reported_grant_refusal.as_ref() == Some(&error.code) => None,
                    Some(error) => {
                        reported_grant_refusal = Some(error.code.clone());
                        Some(error)
                    }
                    None => {
                        reported_grant_refusal = None;
                        self.observe_read_status(current.as_ref().ok());
                        None
                    }
                };
                observed_binding = current.ok();
                if let Some(error) = changed {
                    // Closing an active owner also settles its children and pending permissions.
                    if self.active.is_some() {
                        return Err(error);
                    }
                    self.reset_scope_state()?;
                    case_note = None;
                    if cx.output == Output::Json {
                        check_output(json_line(cx, &error))?;
                    }
                    panels = Panels::default();
                    activity.clear();
                    selected = 0;
                    scroll = 0;
                    view = "Workbench response";
                    detail = error.message;
                    if !self.search.query.is_empty() {
                        detail.push_str(&format!(
                            "\nQuery: {}\nRun /search to refresh this query.",
                            self.search.query
                        ));
                    }
                    if let terminal::Event::Run(line) = event {
                        returned.put_back(input, line);
                        detail.push_str("\nThe command was not run. It is still in the input.");
                    }
                    continue;
                }
            }
            let (key, mut submitted) = match event {
                terminal::Event::Key(key) => (key, None),
                terminal::Event::Run(line) => (Input::Command, Some(line)),
                terminal::Event::Refresh | terminal::Event::Idle => continue,
            };
            let key = terminal::stop_running(key, self.active.is_some(), filter, idle_exit);
            if matches!(key, Input::Interrupt) {
                if idle_exit.press(std::time::Instant::now()) {
                    return Ok(());
                }
                continue;
            }
            if matches!(key, Input::Stop) && self.active.is_some() {
                // The case note stays in the composer while Stop shows its result.
                case_note = None;
            }
            if let Some(query) = filter.as_mut() {
                match key {
                    _ if terminal::edit_filter(query, &key) => selected = 0,
                    Input::Up => selected = selected.saturating_sub(1),
                    Input::Down => selected = selected.saturating_add(1),
                    Input::Clear if palette_all => {
                        palette_all = false;
                        selected = 0;
                    }
                    Input::Clear | Input::Commands => {
                        *filter = None;
                        selected = 0;
                    }
                    Input::Enter => {
                        if let Some(item) = display.choices.get(selected) {
                            if item.command.is_empty() {
                                palette_all = true;
                            } else {
                                *input = format!("{} ", item.command);
                                *pasted = false;
                                *limited = false;
                                *filter = None;
                            }
                            selected = 0;
                        }
                    }
                    Input::PageUp => {
                        scroll = scroll.saturating_sub(page);
                        continue;
                    }
                    Input::PageDown => {
                        scroll = scroll.saturating_add(page);
                        continue;
                    }
                    Input::Quit => return Ok(()),
                    _ => {}
                }
                scroll = 0;
                continue;
            }
            let key = if view == "Review decision"
                && submitted.as_deref().unwrap_or(input).is_empty()
                && !raw
                && let Some((armed, decision)) = self.decision.save_action()
            {
                match key {
                    Input::Character('s' | 'S') if !armed => {
                        *input = "/review save".into();
                        Input::Command
                    }
                    Input::Command if armed => {
                        submitted = Some(format!("/review confirm {decision}"));
                        Input::Command
                    }
                    Input::Clear if armed => {
                        self.decision.cancel_save();
                        panels = self.decision.panels(self.turn_activity.as_ref());
                        continue;
                    }
                    Input::Enter if armed => continue,
                    other => other,
                }
            } else {
                key
            };
            if view == "QA case review"
                && !raw
                && input.is_empty()
                && self.cases.qualified_view().is_some()
                && matches!(key, Input::Character('a' | 'A'))
            {
                case_note = Some(id()?);
                view = "Accept this case";
                panels = Panels {
                    label: "Decision note",
                    body:
                        "Describe what this case establishes. F2 saves the note and linked receipt."
                            .into(),
                    footer: Some("F2 Confirm acceptance  Esc Cancel  PgUp/PgDn  F10 Exit"),
                    ..Default::default()
                };
                scroll = 0;
                continue;
            }
            if let Some(decision) = case_note {
                match &key {
                    Input::Clear => {
                        input.clear();
                        *pasted = false;
                        *limited = false;
                        case_note = None;
                        panels = self.cases.panel();
                        view = "QA case review";
                        scroll = 0;
                        continue;
                    }
                    Input::Command => {
                        let note = submitted.as_deref().unwrap_or(input).trim();
                        if note.is_empty() {
                            continue;
                        }
                        submitted = Some(format!("/case accept {decision} Local QA | {note}"));
                        input.clear();
                        *pasted = false;
                        *limited = false;
                        case_note = None;
                    }
                    Input::Character(_)
                    | Input::Backspace
                    | Input::PageUp
                    | Input::PageDown
                    | Input::Quit => {}
                    Input::Paste { .. } => {}
                    _ => continue,
                }
            }
            let key = match key {
                Input::Enter
                    if input.is_empty() && !*pasted && !raw && !panels.choices.is_empty() =>
                {
                    input.clone_from(&panels.choices[selected].command);
                    if view == PAGE_TITLES.search {
                        Input::Command
                    } else {
                        continue;
                    }
                }
                other => terminal::compose_key(other, *pasted, input),
            };
            match key {
                Input::Enter | Input::Interrupt => {
                    unreachable!("Enter and Ctrl+C are resolved for the focused view")
                }
                Input::Up => {
                    selected = selected.saturating_sub(1);
                    scroll = 0;
                }
                Input::Down => {
                    selected = selected.saturating_add(1);
                    scroll = 0;
                }
                Input::Full => {
                    raw = !raw;
                    scroll = 0;
                }
                Input::Quit => return Ok(()),
                Input::AddFolder => {}
                #[cfg(windows)]
                Input::Resize => {}
                Input::Character(_) | Input::Backspace | Input::Newline => {
                    *limited |= returned.edit(input, &key);
                    *pasted &= !input.is_empty();
                    stale_passage_input =
                        (stale_passage_input || search_replaced) && !input.is_empty();
                }
                Input::Paste { .. } => {
                    self.confirmation = None;
                    *pasted = true;
                    *limited |= returned.edit(input, &key);
                    stale_passage_input |= search_replaced;
                }
                Input::Clear => {
                    stale_passage_input = false;
                    input.clear();
                    *pasted = false;
                    *limited = false;
                    self.confirmation = None;
                    panels = Panels::default();
                    view = PAGE_TITLES.activity;
                    follow = true;
                }
                Input::Commands => {
                    *filter = Some(String::new());
                    palette_all = false;
                    selected = 0;
                    scroll = 0;
                }
                Input::Top => {
                    follow = false;
                    scroll = 0;
                }
                Input::Bottom => {
                    follow = true;
                    scroll = usize::MAX;
                }
                Input::PageUp => {
                    follow = false;
                    scroll = scroll.saturating_sub(page);
                }
                Input::PageDown => {
                    follow = false;
                    scroll = scroll.saturating_add(page);
                }
                Input::Preview if self.confirmation.take().is_some() => {
                    panels = Panels::default();
                    input.clear();
                    *pasted = false;
                    *limited = false;
                    view = "Workbench response";
                    detail = "Send cancelled. Press F5 to review the existing draft.".into();
                    scroll = 0;
                }
                Input::Preview | Input::Command | Input::Send | Input::Stop => {
                    raw = false;
                    panels = Panels::default();
                    selected = 0;
                    let mut command = String::new();
                    if matches!(key, Input::Command) {
                        command = submitted.unwrap_or_else(|| std::mem::take(input));
                        let stale = std::mem::take(&mut stale_passage_input) || search_replaced;
                        if let Err(error) = check_numbered_search_command(&command, stale) {
                            *pasted = false;
                            *limited = false;
                            view = "Workbench response";
                            detail = error.message;
                            scroll = 0;
                            returned.put_back(input, command);
                            continue;
                        }
                        *pasted = false;
                        *limited = false;
                    } else if matches!(key, Input::Send) && input.is_empty() {
                        command.push_str("/send");
                    } else if matches!(key, Input::Stop) {
                        self.confirmation = None;
                        command.push_str("/stop");
                    }
                    match command.as_str() {
                        "/exit" => return Ok(()),
                        "/activity" => {
                            view = PAGE_TITLES.activity;
                            follow = true;
                            continue;
                        }
                        line if line.split_whitespace().next() == Some("/index-setup")
                            && self.confirmation.is_none() =>
                        {
                            let query = self.search.query.clone();
                            let result = index_setup::open(self, terminal, line, cx);
                            match result {
                                Ok(true) => {
                                    terminal.paint(
                                        &Screen::new(
                                            PAGE_TITLES.search,
                                            &self.project.name,
                                            "Project",
                                            "Reopening project…",
                                        ),
                                        input,
                                        0,
                                    )?;
                                    let past = self.edit_mode();
                                    let mut kept_scroll: usize = 0;
                                    let mut reported = false;
                                    if !index_setup::return_to_search(
                                        self,
                                        |chat| chat.reacquire_after_management(selection),
                                        |chat, refusal, text| {
                                            if cx.output == Output::Json && !reported {
                                                check_output(json_line(cx, refusal))?;
                                                reported = true;
                                            }
                                            index_setup::ask_about_draft(
                                                chat,
                                                terminal,
                                                refusal,
                                                text,
                                                &mut kept_scroll,
                                            )
                                        },
                                    )? {
                                        return Ok(());
                                    }
                                    activity.clear();
                                    // Search reports an unread publication. The draft stays.
                                    observed_binding = match self.scope.search_binding() {
                                        Err(error) if reconnect::interrupted(&error) => {
                                            return Err(error);
                                        }
                                        current => current.ok(),
                                    };
                                    self.search.query = query;
                                    if self.edit_mode() != past {
                                        view = "Workbench response";
                                        detail = format!(
                                            "{}\nRun /search to refresh this query.",
                                            self.permission_after(past)
                                        );
                                        scroll = 0;
                                        continue;
                                    }
                                    command = "/search".into();
                                    terminal.paint(
                                        &Screen::new(
                                            PAGE_TITLES.search,
                                            &self.project.name,
                                            "Workbench",
                                            "Searching…",
                                        ),
                                        input,
                                        0,
                                    )?;
                                }
                                Ok(false) => return Ok(()),
                                Err(error) => {
                                    if reconnect::interrupted(&error) {
                                        return Err(error);
                                    }
                                    if cx.output == Output::Json {
                                        check_output(json_line(cx, &error))?;
                                    }
                                    view = "Workbench response";
                                    detail = error.message;
                                    scroll = 0;
                                    continue;
                                }
                            }
                        }
                        "/feedback" if self.confirmation.is_none() => {
                            terminal.suspend();
                            let result = self.line(cx, command, feedback::run);
                            terminal.resume()?;
                            result?;
                            continue;
                        }
                        _ => {}
                    }
                    if matches!(key, Input::Stop) && self.active.is_some() {
                        terminal.paint(
                            &Screen::new(view, &self.project.name, "Workbench", "Requesting Stop…"),
                            input,
                            0,
                        )?;
                    }
                    let permission_list = command.trim() == "/permission";
                    let children_list = command.trim() == "/subagents";
                    let mut next = PAGE_TITLES.activity;
                    let (text, result) = capture(cx, |cx| match key {
                        Input::Preview => {
                            self.confirmation = None;
                            next = "Outgoing preview";
                            let prompt = terminal::take_preview_edit(
                                input,
                                pasted,
                                limited,
                                &self.draft.prompt,
                            );
                            self.run_scoped(cx, true, catalog_refreshed, |chat, cx| {
                                if let Some(prompt) = &prompt
                                    && &chat.draft.prompt != prompt
                                {
                                    chat.draft.prompt.clone_from(prompt);
                                    chat.edit(cx)
                                } else {
                                    chat.prepare(cx)
                                }
                            })
                        }
                        Input::Send if command.is_empty() => Err(owner_error(
                            "workbench_preview_required",
                            "Preview or clear the input before asking to Send.",
                        )),
                        _ => {
                            if matches!(key, Input::Stop) && self.active.is_some() {
                                write_stop_notice(cx, &activity)?;
                            }
                            next = match command.split_whitespace().next() {
                                Some("/send") => "Confirm Send",
                                Some(
                                    "/preview" | "/retry" | "/draft" | "/context" | "/history"
                                    | "/skill" | "/help-chat",
                                ) => "Outgoing preview",
                                Some("/clients") => "Clients",
                                Some("/evidence") if command.trim() == "/evidence" => {
                                    "Draft evidence"
                                }
                                Some("/search" | "/more") => PAGE_TITLES.search,
                                Some("/evidence") => "Outgoing preview",
                                Some("/permission" | "/mode") => "Permissions",
                                Some("/subagents") => "Sub-agents",
                                Some("/records" | "/record") => PAGE_TITLES.records,
                                Some("/transfer") => "Record transfer",
                                Some("/worksheet" | "/review") => "Review decision",
                                Some("/case") => "QA case review",
                                Some("/turn-activity") => "Turn activity",
                                Some("/trail") => "Trail",
                                Some("/find" | "/read-document" | "/excerpt") => {
                                    PAGE_TITLES.evidence
                                }
                                Some("/related") => "Related code",
                                Some("/impact") => "Impact",
                                Some("/map") => "Session map",
                                Some("/tests") => "Covering tests",
                                Some("/help") => PAGE_TITLES.help,
                                Some("/scoring") => "Local scoring",
                                _ => PAGE_TITLES.activity,
                            };
                            search_replaced |= next == PAGE_TITLES.search;
                            let replay_safe =
                                self.confirmation.is_none() && catalog_read_command(&command);
                            self.run_scoped(cx, replay_safe, catalog_refreshed, |chat, cx| {
                                chat.line(cx, command.clone(), feedback::run)
                            })
                        }
                    });
                    if let Err(error) = result {
                        if reconnect::interrupted(&error)
                            || error.code == "workbench_terminal_output"
                        {
                            return Err(error);
                        }
                        if cx.output == Output::Json {
                            check_output(json_line(cx, &error))?;
                        }
                        if error.code == crate::workbench::broker::BUSY {
                            self.scope.report_busy();
                        }
                        detail = if text.starts_with("Evidence added (item ") {
                            format!("{text}{}", error.message)
                        } else {
                            format!("{}\n{text}", error.message)
                        };
                        view = "Workbench response";
                    } else if next == PAGE_TITLES.activity {
                        append_activity(&mut activity, &text);
                        view = next;
                        follow = true;
                    } else {
                        panels = match next {
                            title
                                if title == PAGE_TITLES.search && self.search.binding.is_some() =>
                            {
                                Panels::search(&self.search, &self.unverified)
                            }
                            "Outgoing preview" if terminal::color_mode() => {
                                let mut preview = Panels::preview(self);
                                if !preview.label.is_empty() {
                                    let notices = text
                                        .lines()
                                        .take_while(|line| {
                                            line.starts_with("Evidence added (item ")
                                                || line.starts_with(EVIDENCE_EVICTED)
                                        })
                                        .collect::<Vec<_>>()
                                        .join("\n");
                                    if !notices.is_empty() {
                                        preview.body.insert_str(0, &format!("{notices}\n"));
                                    }
                                }
                                preview
                            }
                            "Turn activity" => self
                                .turn_activity
                                .as_ref()
                                .map_or_else(Panels::default, activity::TurnActivity::panels),
                            "Trail" => Panels::trail(text.clone(), self.trail_query.is_some()),
                            "Review decision" => self.decision.panels(self.turn_activity.as_ref()),
                            "QA case review" => self.cases.panel(),
                            "Permissions" if permission_list => Panels::permissions(self),
                            "Sub-agents" if children_list => Panels::children(self),
                            "Clients" => Panels::clients(&self.clients),
                            "Draft evidence" => Panels::evidence(self),
                            _ => Panels::default(),
                        };
                        detail = text;
                        view = next;
                    }
                    scroll = 0;
                }
            }
        }
    }

    fn exchange(&mut self, request: Request) -> Result<Outcome, ErrorLine> {
        self.owner.exchange(&self.scope, request)
    }

    fn owner_id(&self) -> Option<Incarnation> {
        Some(self.owner.owner_id)
    }

    fn write_boundary(&self, folder: Option<&str>, mode: Option<EditMode>) -> String {
        if mode == Some(EditMode::ReadOnly) {
            return "Write access: Read only".into();
        }
        let Some(path) = folder else {
            return "Write folder: Unavailable".into();
        };
        let name = if path == self.working_directory {
            self.folder_name.as_deref().unwrap_or(path)
        } else {
            path
        };
        let name = display_working_path(name);
        if self.write_root_enforced {
            format!("Writes to: {name}")
        } else {
            format!("Intended write folder: {name}\nThis client can write elsewhere.")
        }
    }

    fn scope_with_notice(
        &self,
        terminal: &mut Terminal,
        view: &str,
        notice: &str,
        input: &str,
    ) -> Result<Result<search::SearchBinding, ErrorLine>, ErrorLine> {
        let screen = Screen::new(view, &self.project.name, "Workbench", notice);
        terminal::before_read(
            &screen,
            |screen| terminal.paint(screen, input, 0).map(|_| ()),
            || self.scope.search_binding(),
        )
    }

    fn terminal_status(&self) -> terminal::Status<'_> {
        terminal::Status {
            project: &self.project.name,
            client: agent_name(&self.adapter),
            permission: self.edit_mode_label(),
            active: self.active.is_some(),
            recorded: self.active.as_ref().is_some_and(|turn| turn.recorded),
            requests: self.pending.len(),
            confirming: self.confirmation.is_some(),
        }
    }

    fn search_only_guidance(&self) -> &'static str {
        if self.clients.iter().any(|client| client.available) {
            "No installed agent is ready to use. Search works now; run /clients to see why."
        } else {
            "No agent is installed or signed in. Search works now; run /clients to see why."
        }
    }

    fn introduction(&self, compact: bool) -> String {
        let project = if compact {
            self.project.name.clone()
        } else {
            format!("{} ({})", self.project.name, self.project.id)
        };
        let mut detail = format!(
            "Project: {project}\n{}\nClient: {}\nPermission: {}\nAllow sub-agents: Off\n",
            self.write_boundary(Some(&self.working_directory), self.edit_mode()),
            agent_name(&self.adapter),
            self.edit_mode_label(),
        );
        detail.push_str(&self.permission_label());
        if self.adapter.is_empty() {
            detail.push('\n');
            detail.push_str(self.search_only_guidance());
            detail.push('\n');
        }
        if let Some(notice) = &self.startup_notice {
            detail.push_str(notice);
            detail.push('\n');
        }
        if !compact && !self.indexes.is_empty() {
            use std::fmt::Write;
            let total = self.indexes.len();
            let _ = writeln!(
                detail,
                "Read scope: {}",
                search::selected_index_count(total)
            );
        }
        if let Some(notice) = &self.scope_notice {
            detail.push_str(notice);
            detail.push('\n');
        }
        detail.push_str("\nGetting started\n/search <query>  Find indexed passages.\n/excerpt 1  Read the first passage.\n/evidence add 1  Keep the first passage in the draft.\n/preview  Review the outgoing message and evidence.\n/send  Review Send confirmation.");
        detail
    }

    fn renew(&mut self) -> Result<(), ErrorLine> {
        self.owner
            .check_renewal()
            .map_err(|error| unknown_if_active(error, self.active.is_some()))?;
        self.scope.renew()
    }

    fn line(
        &mut self,
        cx: &mut Context,
        line: String,
        feedback_form: impl FnOnce(&mut Context) -> u8,
    ) -> Result<(), ErrorLine> {
        if let Some(confirmed) = consume_confirmation(&mut self.confirmation, &line) {
            if confirmed {
                return self.send(cx);
            }
            return console_write(writeln!(cx.io.stderr, "Send cancelled."));
        }
        if self.active.is_some() && line.is_empty() {
            return Ok(());
        }
        let (verb, arg) = line.split_once(' ').unwrap_or((&line, ""));
        match verb {
            "/preview" | "/retry" if arg.is_empty() => self.prepare(cx),
            "/send" if self.review.is_some() && self.active.is_none() => {
                let challenge = id()?;
                console_write(writeln!(
                    cx.io.stderr,
                    "Type SEND {} and press Enter or F2 to confirm this preview. Empty Enter cancels.",
                    challenge_text(&challenge)
                ))?;
                self.confirmation = Some(challenge);
                Ok(())
            }
            "/send" => Err(owner_error(
                "workbench_preview_required",
                "Review a native preview before Send. Finish or stop any active turn.",
            )),
            "/stop" => self.stop(cx, arg),
            "/permission" if arg.is_empty() => {
                self.permission_menu = self
                    .pending
                    .iter()
                    .flat_map(|(id, event)| match event {
                        WorkbenchOwnerEvent::PermissionRequest { options, .. } => options
                            .iter()
                            .map(|choice| (*id, choice.choice_id.clone()))
                            .collect::<Vec<_>>(),
                        _ => Vec::new(),
                    })
                    .collect();
                let panel = Panels::permissions(self);
                console_write(writeln!(cx.io.stderr, "{}", safe(&panel.summary(), true)))
            }
            "/permission" => self.permission(cx, arg),
            "/mode" => self.permission_mode(cx, arg),
            "/feedback" if arg.is_empty() => with_feedback_renewal(
                || self.renew(),
                || {
                    feedback_form(cx);
                },
            ),
            "/search" if !arg.is_empty() => self.search(cx, arg.into(), None),
            "/search" if !self.search.query.is_empty() => {
                self.search(cx, self.search.query.clone(), None)
            }
            "/more" if arg.is_empty() => {
                self.check_search_scope()?;
                let cursor = self.search.cursor.clone().ok_or_else(|| {
                    owner_error("usage", "The current Search page has no continuation.")
                })?;
                self.search(cx, self.search.query.clone(), Some(cursor))
            }
            "/excerpt" => {
                self.check_search_scope()?;
                let entry = self.search.passage(arg).ok_or_else(|| {
                    owner_error(
                        "usage",
                        "Select the number of a passage from the current Search page.",
                    )
                })?;
                let stale = match self.scope.search_binding() {
                    Ok(current) => {
                        self.search
                            .binding
                            .as_ref()
                            .expect("checked Search scope")
                            .verify_scope(&current)?;
                        !current.includes(&entry.origin)
                    }
                    Err(error)
                        if error.code == airk_core::workbench_admission::PUBLICATION_UNVERIFIED =>
                    {
                        true
                    }
                    Err(error) => return Err(error),
                };
                let warning = if stale {
                    "\nThis excerpt may be out of date. Run /search for the current indexed text."
                } else {
                    ""
                };
                let summary = format!(
                    "{} · {} · Lines {}–{}{}{warning}\n{}",
                    entry.index_name,
                    entry.origin.source_relative_path,
                    entry.hit.citation.start_line,
                    entry.hit.citation.end_line,
                    if entry.hit.truncated {
                        " · Excerpt truncated"
                    } else {
                        ""
                    },
                    entry.hit.text
                );
                show_value(
                    cx,
                    &mut self.retained_result,
                    &serde_json::json!({"origin":entry.origin,"hit":entry.hit}),
                    &summary,
                )
            }

            "/find" if !arg.is_empty() => self.read_tool(cx, "find_code", "query", arg),
            "/read-document" if arg.starts_with('{') => {
                let arguments = serde_json::from_str(arg).map_err(|_| {
                    owner_error("usage", "Enter the native document argument object.")
                })?;
                self.read_args(cx, "read_document", arguments)
            }
            "/read-document" if !arg.is_empty() => {
                let path = if arg.parse::<usize>().is_ok() {
                    self.check_search_scope()?;
                    self.search
                        .passage(arg)
                        .ok_or_else(|| {
                            owner_error(
                                "usage",
                                "Select the number of a passage from the current Search page.",
                            )
                        })?
                        .origin
                        .source_relative_path
                        .clone()
                } else {
                    arg.to_owned()
                };
                self.read_tool(cx, "read_document", "path", &path)
            }
            "/impact" | "/related" | "/map" | "/tests" => {
                use airk_core::workbench_packet::ScreenOperation;
                let operation = match verb {
                    "/impact" => ScreenOperation::ReviewChanges,
                    "/related" => ScreenOperation::RelatedCode,
                    "/map" => ScreenOperation::SessionMap,
                    _ => ScreenOperation::CoveringTests,
                };
                self.read_screen(cx, operation, arg)
            }
            "/help" if arg.trim() == "commands" => {
                self.retained_result = None;
                console_write(writeln!(
                    cx.io.stderr,
                    "Workbench command reference\nF2 runs a command · F6 opens Send confirmation · F8 stops a turn · Ctrl+Q or F10 exits."
                ))?;
                for command in console_commands() {
                    console_write(writeln!(cx.io.stderr, "{command}"))?;
                }
                Ok(())
            }
            "/help" => {
                self.retained_result = None;
                if arg.is_empty() {
                    console_write(writeln!(
                        cx.io.stderr,
                        "F2 runs a command · F6 opens Send confirmation · F8 stops a turn · Ctrl+Q or F10 exits. Use /help commands for the command list."
                    ))?;
                }
                self.help.run(cx, &self.scope, arg)
            }
            "/help-chat" if !arg.trim().is_empty() => {
                set_help_question(&mut self.draft, arg);
                self.edits = DraftEdits::default();
                self.edit(cx)
            }
            "/help-chat" => Err(owner_error(
                "usage",
                "Enter /help-chat followed by the question.",
            )),
            "/export" => self.export_result(cx, arg),
            "/evidence" => self.evidence(cx, arg),
            "/skills" => {
                use airk_core::agent_assist::settings::workbench_permissions::AgentCli;
                use airk_core::workbench_skills::{SkillAction, SkillChange};
                let words: Vec<_> = arg.split_whitespace().collect();
                let agent = AgentCli::parse_id(words.first().copied().unwrap_or(&self.adapter))
                    .ok_or_else(|| owner_error("usage", "Choose a known agent."))?;
                let request = match words.as_slice() {
                    [] | [_] => Request::ReviewSkills { agent },
                    [_, action, skill, revision] => Request::ChangeSkill(SkillChange {
                        agent,
                        skill: (*skill).into(),
                        expected_revision: (*revision).into(),
                        action: match *action {
                            "install" => SkillAction::Install,
                            "update" => SkillAction::Update,
                            "remove" => SkillAction::Remove,
                            "restore" => SkillAction::Restore,
                            _ => {
                                return Err(owner_error(
                                    "usage",
                                    "Choose install, update, remove or restore.",
                                ));
                            }
                        },
                    }),
                    _ => {
                        return Err(owner_error(
                            "usage",
                            "Use /skills <agent> to review its home, skills and revisions.",
                        ));
                    }
                };
                match self.exchange(request)? {
                    Outcome::SkillsReviewed { inventory } => show_value(
                        cx,
                        &mut self.retained_result,
                        &inventory,
                        &views::skills(&inventory),
                    ),
                    Outcome::SkillRefused { skill_error } => {
                        Err(crate::agents::skills::error_line(skill_error))
                    }
                    _ => Err(invalid_owner_reply()),
                }
            }
            "/clients" if arg.is_empty() => {
                self.clients = crate::workbench::client_routes();
                let panel = Panels::clients(&self.clients);
                show_value(
                    cx,
                    &mut self.retained_result,
                    &self.clients,
                    &panel.summary(),
                )
            }
            "/client" if !arg.is_empty() => self.select_client(cx, arg),
            "/records" => self.read_records(cx, arg),
            "/record" => {
                let reference = if let Some((class, id)) = arg.split_once(' ') {
                    serde_json::json!({"class": class, "id": id})
                } else {
                    let (index, selected) = self.record_choice(arg)?;
                    self.scope.live_read_grant()?;
                    if self.indexes.as_slice() != [index] {
                        return Err(owner_error(
                            "usage",
                            "Choose the record's folder in Projects and scope, then browse the records again.",
                        ));
                    }
                    serde_json::to_value(selected).map_err(|_| output_error())?
                };
                self.read_args(
                    cx,
                    READ_WORK_TOOL,
                    native_arguments(serde_json::json!({"ref":reference}))?,
                )
            }
            "/turn-activity" => self.turn_activity(cx, arg),
            "/trail" => self.trail(cx, arg),
            "/scoring" if matches!(arg, "on" | "off" | "screen on" | "screen off") => {
                let status = self.scoring_status(None)?;
                let purpose = if arg.starts_with("screen ") {
                    ScoringUse::ScreenContext
                } else {
                    ScoringUse::Search
                };
                let enabled = arg.ends_with("on");
                let change = super::super::scoring_setting(&status, purpose, enabled);
                match self.scope.request(change)? {
                    ControlResponse::AgentSettings { .. } => {
                        if purpose == ScoringUse::Search {
                            self.search_scoring_disabled = !enabled;
                        }
                        self.scoring(cx)
                    }
                    response => Err(crate::service::refusal(&response)),
                }
            }
            "/scoring" if arg.is_empty() => self.scoring(cx),
            "/worksheet" => self.worksheet(cx, arg),
            "/review" => self.decision(cx, arg),
            "/case" => self.case_action(cx, arg),
            "/transfer" => self.transfer(cx, arg),
            "/record-action" => self.record_owner(cx, arg),
            "/subagents" if matches!(arg, "on" | "off") => self.child_policy(cx, arg == "on"),
            "/subagents" if arg.is_empty() => {
                let panel = Panels::children(self);
                show_value(
                    cx,
                    &mut self.retained_result,
                    &self.children.values().collect::<Vec<_>>(),
                    &panel.summary(),
                )
            }
            _ => {
                let text = if verb.starts_with('/') { arg } else { &line };
                match self.edits.apply(&mut self.draft, verb, text)? {
                    Action::Changed => self.draft_edited(cx),
                    Action::Display(value) => {
                        let summary = views::draft_display(self, verb, text);
                        show_value(cx, &mut self.retained_result, &value, &summary)
                    }
                    Action::Unhandled => Err(owner_error(
                        "usage",
                        "Unknown command. Press F1 for actions.",
                    )),
                }
            }
        }
    }

    fn client_route(
        adapter: &str,
    ) -> Result<airk_core::workbench_owner::WorkbenchClientCapability, ErrorLine> {
        crate::workbench::client_routes()
            .into_iter()
            .find(|client| client.adapter_id == adapter)
            .ok_or_else(|| {
                owner_error(
                    "workbench_route_unavailable",
                    "Use /clients to choose a known client.",
                )
            })
    }

    fn select_client(&mut self, cx: &mut Context, adapter: &str) -> Result<(), ErrorLine> {
        if self.active.is_some() {
            return Err(owner_error(
                "workbench_active_turn_conflict",
                "Settle the current turn before changing clients.",
            ));
        }
        self.use_client(cx, Self::client_route(adapter)?)
    }

    fn use_client(
        &mut self,
        cx: &mut Context,
        client: airk_core::workbench_owner::WorkbenchClientCapability,
    ) -> Result<(), ErrorLine> {
        let (first, past) = (self.adapter.is_empty(), self.edit_mode());
        self.permission = if client.edit_modes.is_empty() {
            None
        } else {
            Some(permissions::query(
                &mut self.owner,
                &self.scope,
                &client.adapter_id,
                None,
            )?)
        };
        // A level belongs to its agent. Read only belongs to the conversation.
        self.mode = self.mode.filter(|mode| *mode == ConsoleEditMode::ReadOnly);
        self.write_root_enforced = client.write_root_enforced;
        if let Some(known) = self
            .clients
            .iter_mut()
            .find(|known| known.adapter_id == client.adapter_id)
        {
            known.edit_modes.clone_from(&client.edit_modes);
        }
        self.adapter = client.adapter_id;
        self.draft.destination = client.destination;
        self.allow_subagents = false;
        let previewed = self.edit(cx);
        // Said last, so that a long preview does not push it out of view.
        if first || self.edit_mode() != past {
            console_write(writeln!(cx.io.stderr, "{}", self.permission_after(past)))?;
        }
        previewed
    }

    fn child_policy(&mut self, cx: &mut Context, enable: bool) -> Result<(), ErrorLine> {
        if enable && self.adapter == "claude" {
            return Err(owner_error(
                "workbench_claude_children_unavailable",
                crate::workbench::owner_refusal_message("workbench_claude_children_unavailable"),
            ));
        }
        if enable
            && (is_help_draft(&self.draft)
                || self
                    .edit_mode()
                    .is_none_or(|mode| mode == EditMode::ReadOnly)
                || !Self::client_route(&self.adapter)?.children_available)
        {
            return Err(owner_error(
                "workbench_subagents_off",
                "The selected client or edit mode cannot admit children.",
            ));
        }
        self.allow_subagents = enable;
        self.edit(cx)
    }

    fn evidence(&mut self, cx: &mut Context, arg: &str) -> Result<(), ErrorLine> {
        if arg.is_empty() {
            let summary = Panels::evidence(self).summary();
            return show_value(
                cx,
                &mut self.retained_result,
                &self.edits.evidence(&self.draft).collect::<Vec<_>>(),
                &summary,
            );
        }
        if arg == "forget" {
            self.edits.forget_removed();
            return self.edit(cx);
        }
        let (verb, data) = arg.split_once(' ').ok_or_else(evidence_usage)?;
        if verb == "trim"
            && let Some((number, excerpt)) = data.split_once('|')
        {
            let item = self.evidence_item(number.trim())?;
            let excerpt = excerpt.strip_prefix(' ').unwrap_or(excerpt);
            let (start, end) = excerpt_selection(&item.original_text, excerpt)?;
            let key = item.id;
            self.edits
                .change_evidence(&mut self.draft, key, "trim", &format!("{start} {end}"))?;
            return self.edit(cx);
        }
        if verb == "add" {
            if data.parse::<usize>().is_ok() {
                self.check_search_scope()?;
            }
            let mut cut_notice = None;
            let (item, screen_summary) = if data == "screen" {
                let read = self.screen.as_ref().ok_or_else(|| {
                    owner_error(
                        "workbench_screen_context_unavailable",
                        "Read a screen before attaching its context.",
                    )
                })?;
                let EvidenceOrigin::Screen(origin) = &read.item.origin else {
                    return Err(evidence_usage());
                };
                if self.scope.observe()?.selection.scope_identity
                    != origin.screen_context.read_scope_id
                {
                    return Err(owner_error(
                        "workbench_scope_changed",
                        "Read the screen again in the current scope.",
                    ));
                }
                let mut item = read.item.clone();
                item.id = id()?;
                (item, Some(read.summary.clone()))
            } else if let Some(passage) = self.search.passage(data) {
                DraftEdits::require_evidence_room(&self.draft)?;
                let item_id = id()?;
                // An indexed passage can begin or end inside a line without
                // being marked as cut, so every one is read again as lines.
                let budget = self
                    .draft
                    .attachment_budget_bytes
                    .unwrap_or(airk_core::workbench_packet::DEFAULT_ATTACHMENT_BYTES)
                    .min(8192);
                let complete = self
                    .scope
                    .complete_passage(passage, budget)
                    .map(|complete| complete.evidence(item_id))
                    .filter(|item| self.restored_excerpt_fits(item));
                let item = if let Some(complete) = complete {
                    complete
                } else {
                    if passage.hit.truncated {
                        self.scope.live_read_grant()?;
                    }
                    match passage.complete_lines(item_id) {
                        Ok(fallback) => {
                            cut_notice = fallback
                                .lines
                                .and_then(|lines| passage.omitted_edges(lines));
                            fallback
                        }
                        Err(error) if passage.hit.truncated => return Err(error),
                        Err(_) => {
                            cut_notice = Some("First and last lines can be cut");
                            passage.evidence(item_id)
                        }
                    }
                };
                (item, None)
            } else {
                let mut item: EvidenceDraft =
                    serde_json::from_str(data).map_err(|_| evidence_usage())?;
                item.id = id()?;
                (item, None)
            };
            let item_was_removed = item.removed;
            if !item_was_removed {
                DraftEdits::require_evidence_room(&self.draft)?;
            }
            airk_core::workbench_packet::validate_evidence_draft(&item)
                .map_err(|_| evidence_usage())?;
            if let Some(passage) = self.search.passage(data)
                && let Ok(hash) = passage.hit.citation.content_hash.parse()
            {
                self.edits
                    .source_hashes
                    .insert(item.id, (passage.origin.clone(), hash));
            }
            if let Some(summary) = screen_summary {
                self.edits.screen_summaries.insert(item.id, summary);
            }
            if let Some(notice) = cut_notice {
                self.edits.cut_excerpt_notices.insert(item.id, notice);
            }
            if item.removed {
                self.edits.keep_removed(item);
            } else {
                self.draft.evidence.push(item);
            }
            let number = if item_was_removed {
                self.draft.evidence.len() + self.edits.removed_evidence.len()
            } else {
                self.draft.evidence.len()
            };
            console_write(writeln!(cx.io.stderr, "Evidence added (item {number})."))?;
            return match self.edit(cx) {
                Err(error)
                    if self.search.passage(data).is_some()
                        && error.code == airk_core::workbench_admission::PUBLICATION_UNVERIFIED =>
                {
                    self.check_search_scope()?;
                    self.observe_read_status(None);
                    self.confirmation = None;
                    console_write(writeln!(
                        cx.io.stderr,
                        "Preview not ready: Could not verify sources. The recorded revision was kept. Press F5 to preview."
                    ))
                }
                Err(mut error) if !reconnect::interrupted(&error) => {
                    error.message = format!("Preview not ready: {}", error.message);
                    Err(error)
                }
                result => result,
            };
        }

        let (selector, action) = data.split_once(' ').unwrap_or((data, ""));
        let key = self.evidence_item(selector)?.id;
        self.edits
            .change_evidence(&mut self.draft, key, verb, action.trim())?;
        self.edit(cx)
    }

    fn restored_excerpt_fits(&self, item: &EvidenceDraft) -> bool {
        use airk_core::workbench_packet::{OmissionReason, freeze_turn};

        // The source read counts text bytes. The attachment also counts the
        // serialized origin, range, and escaped text with the other evidence.
        let mut draft = self.draft.clone();
        draft.context_enabled = true;
        draft.evidence.push(item.clone());
        !matches!(
            freeze_turn(&draft, draft.revision, item.id).outcome,
            TurnOutcome::Ready { receipt, .. }
                if receipt.omissions.iter().any(|omission|
                    omission.item_id == item.id && omission.reason == OmissionReason::Budget
                )
        )
    }

    fn attachment_label(&self, item: &EvidenceDraft) -> String {
        let mut label = views::attachment_evidence_label(item);
        if let Some(notice) = self.edits.cut_excerpt_notices.get(&item.id) {
            label.push_str(" · ");
            label.push_str(notice);
        }
        label
    }

    fn evidence_item(&self, selector: &str) -> Result<&EvidenceDraft, ErrorLine> {
        let mut items = self.edits.evidence(&self.draft);
        if let Ok(key) = selector.parse::<Incarnation>() {
            items.find(|item| item.id == key).ok_or_else(evidence_usage)
        } else {
            let index = selector
                .parse::<usize>()
                .ok()
                .and_then(|number| number.checked_sub(1))
                .ok_or_else(evidence_usage)?;
            items.nth(index).ok_or_else(evidence_usage)
        }
    }

    fn read_records(&mut self, cx: &mut Context, input: &str) -> Result<(), ErrorLine> {
        use clap::Parser;

        #[derive(Parser)]
        #[command(name = "/records", no_binary_name = true, disable_help_flag = true)]
        struct List {
            #[command(flatten)]
            options: crate::workbench::RecordListOptions,
        }

        let request = if input == "more" {
            self.record_query
                .clone()
                .filter(|query| query.cursor.is_some())
                .ok_or_else(|| {
                    owner_error(
                        "usage",
                        "There is no next page. Enter /records to read the first page.",
                    )
                })?
        } else {
            let arguments: Vec<_> = input.split_whitespace().collect();
            let parsed = match arguments.as_slice() {
                [cursor] if !cursor.starts_with('-') => List::try_parse_from(["--cursor", *cursor]),
                _ => List::try_parse_from(arguments),
            }
            .map_err(|error| owner_error("usage", &error.to_string()))?;
            parsed.options.request(self.project.id)
        };
        let response = self
            .scope
            .tool(READ_WORK_TOOL, native_arguments(&request)?)?;
        let page = if let ControlResponse::ToolResult { result } = &response {
            let body = super::super::native_body(result);
            views::read_body::<ProjectWorkListResult>(&body).ok()
        } else {
            None
        };
        self.show_read(cx, READ_WORK_TOOL, response)?;
        self.record_query = None;
        self.record_addresses.clear();
        if let Some(page) = page
            && let ProjectWorkListOutcome::Page(page) = page.result
            && page.project_id == self.project.id
        {
            self.record_query = Some(ProjectWorkList {
                cursor: page.next_cursor,
                ..request
            });
            self.record_addresses = page
                .records
                .into_iter()
                .filter_map(|item| match item {
                    ProjectWorkListItem::Found {
                        index_id,
                        reference,
                        ..
                    } if self.indexes.contains(&index_id) => Some((index_id, reference)),
                    _ => None,
                })
                .collect();
            if !self.record_addresses.is_empty() {
                console_write(writeln!(
                    cx.io.stderr,
                    "Enter /record followed by a record number to open it."
                ))?;
            }
            if self
                .record_query
                .as_ref()
                .is_some_and(|query| query.cursor.is_some())
            {
                console_write(writeln!(
                    cx.io.stderr,
                    "Enter /records more to continue with the same selection."
                ))?;
            }
        }
        Ok(())
    }

    fn record_choice(
        &self,
        input: &str,
    ) -> Result<(airk_core::index_catalog::IndexId, WorkReadRef), ErrorLine> {
        input
            .trim()
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|i| self.record_addresses.get(i).copied())
            .ok_or_else(|| {
                owner_error(
                    "usage",
                    "Choose a record number from the current Records page.",
                )
            })
    }

    fn record_owner(&mut self, cx: &mut Context, text: &str) -> Result<(), ErrorLine> {
        use airk_core::{service::ControlMethod, workbench_records::transfer::owner::Request};
        let choose_task = || owner_error("usage", RECORD_OWNER_GUIDANCE);
        airk_core::workbench_records::require_unique_json_keys(text.as_bytes())
            .map_err(|_| choose_task())?;
        let mut request: Request = serde_json::from_str(text).map_err(|_| choose_task())?;
        if let Request::ProjectDisposition {
            request: input,
            window,
            ..
        } = &mut request
        {
            let authority = self.scope.authority();
            if authority.scope.map(|scope| &scope.selection) != Some(&input.selection) {
                if input.request.is_case() {
                    use airk_core::workbench_records::{CaseRefusal, ProjectDispositionOutcome};
                    return show_value(
                        cx,
                        &mut self.retained_result,
                        &ProjectDispositionOutcome::CaseUnavailable {
                            reason: CaseRefusal::Stale,
                        },
                        "Case unavailable. Reopen the current project and select the evidence again.",
                    );
                }
                return Err(owner_error(
                    "workbench_disposition_scope_changed",
                    "Reopen the current project and select the evidence again.",
                ));
            }
            *window = Some(
                airk_core::workbench_records::transfer::owner::DispositionWindow {
                    id: authority.window_id,
                    lease: authority.lease.clone(),
                },
            );
        }
        if let Request::ProjectTransfer { scope, .. } = &mut request {
            let authority = self.scope.authority();
            if authority.scope.map(|grant| &grant.selection) != Some(&scope.selection) {
                return Err(owner_error(
                    "preview_changed",
                    "Review the record transfer in the current project scope.",
                ));
            }
            scope.window = Some(
                airk_core::workbench_records::transfer::owner::DispositionWindow {
                    id: authority.window_id,
                    lease: authority.lease.clone(),
                },
            );
        }
        if request
            .native_scope()
            .is_some_and(|scope| !self.indexes.contains(&scope.index_id))
        {
            return Err(owner_error(
                "workbench_record_scope_required",
                "Select the record's index in this console first.",
            ));
        }
        match self.scope.request(ControlMethod::WorkbenchRecordsOwner {
            request: request.clone(),
        })? {
            ControlResponse::WorkbenchRecords { result } => {
                let summary = views::record_operation(&request, &result);
                for notice in case::snapshot_notices(&result) {
                    console_write(writeln!(cx.io.stderr, "{}", safe(&notice, false)))?;
                }
                show_value(cx, &mut self.retained_result, &result, &summary)
            }
            other => Err(crate::service::refusal(&other)),
        }
    }

    fn scoring(&mut self, cx: &mut Context) -> Result<(), ErrorLine> {
        let status = self.scoring_status(None)?;
        self.search_scoring_disabled = !status.search_enabled;
        show_value(
            cx,
            &mut self.retained_result,
            &status,
            &views::scoring(&status),
        )
    }

    fn export_result(&self, cx: &mut Context, path: &str) -> Result<(), ErrorLine> {
        if path.trim().is_empty() {
            return Err(owner_error(
                "usage",
                "Enter /export followed by a new file path.",
            ));
        }
        let result = self.retained_result.as_ref().ok_or_else(|| {
            owner_error(
                "usage",
                "There is no result to export. Run a Workbench task first.",
            )
        })?;
        self.scope.live_read_grant()?;
        let target = std::path::absolute(path.trim())
            .map_err(|_| owner_error("workbench_export_failed", "Choose a valid file path."))?;
        crate::cli::capture(&target, |file| {
            serde_json::to_writer_pretty(&mut *file, result)?;
            std::io::Write::write_all(file, b"\n")?;
            Ok(())
        })
        .map_err(|_| {
            owner_error(
                "workbench_export_failed",
                "Could not save the result. Choose a writable folder and a new file name.",
            )
        })?;
        console_write(writeln!(
            cx.io.stderr,
            "Saved the complete result to {}.",
            safe(&target.display().to_string(), false)
        ))
    }

    fn scoring_status(
        &self,
        deadline: Option<std::time::Instant>,
    ) -> Result<ScoringStatus, ErrorLine> {
        use airk_core::service::ControlMethod;
        let response = self.scope.request_until(
            ControlMethod::WorkbenchScoring {
                request: ScoringRequest::Status,
            },
            deadline,
        )?;
        super::super::scoring_status(response)
    }

    fn search_scoring_off_notice(&self) -> Option<&'static str> {
        (self.search_scoring_disabled && self.search.scoring.is_none())
            .then_some("Showing index order because local scoring is off.")
    }

    fn edit(&mut self, cx: &mut Context) -> Result<(), ErrorLine> {
        self.draft.revision = id()?;
        self.draft_edited(cx)
    }

    fn draft_edited(&mut self, cx: &mut Context) -> Result<(), ErrorLine> {
        if let Some(item) = self.edits.last_evicted.take() {
            console_write(writeln!(
                cx.io.stderr,
                "{EVIDENCE_EVICTED}{} can no longer be restored.",
                safe(&views::attachment_evidence_label(&item), false)
            ))?;
        }
        self.cases = Default::default();
        self.decision = Default::default();
        self.review = None;
        if self.active.is_some() {
            return console_write(writeln!(
                cx.io.stderr,
                "Draft edited. Preview after the current turn settles."
            ));
        }
        self.prepare(cx)
    }

    fn prepare(&mut self, cx: &mut Context) -> Result<(), ErrorLine> {
        self.review = None;
        if self.active.is_some() {
            return Err(owner_error(
                "workbench_active_turn_conflict",
                "Wait for the current turn to settle or use /stop.",
            ));
        }
        let help = is_help_draft(&self.draft);
        if !help && self.adapter.is_empty() {
            return Err(owner_error(
                "workbench_edit_mode_unavailable",
                self.search_only_guidance(),
            ));
        }
        let read_binding = self.scope.search_binding()?;
        let captured_scope = &read_binding.scope;
        self.draft.read_scope_id = captured_scope.selection.scope_identity;
        let edit_mode = if help {
            EditMode::ReadOnly
        } else {
            self.edit_mode().ok_or_else(|| owner_error("workbench_edit_mode_unavailable",
                "The selected agent has no verified permission level. Check /mode or choose another client."))?
        };
        let allow_subagents = !help && self.allow_subagents;
        if help {
            console_write(writeln!(
                cx.io.stderr,
                "Help chat uses release documentation. Claude API usage may be billed."
            ))?;
        }
        let turn_kind = if edit_mode == EditMode::ReadOnly {
            TurnKind::ReadOnly
        } else {
            TurnKind::Work
        };
        let request = Request::PrepareTurn(Box::new(WorkbenchPrepareTurn {
            conversation_id: self.conversation,
            draft: self.draft.clone(),
            viewed_revision: self.draft.revision,
            captured_scope: captured_scope.clone(),
            preview_binding: None,
            adapter_id: self.adapter.clone(),
            working_directory: self.working_directory.clone(),
            history: History::Fresh,
            turn_kind,
            edit_mode,
            permission_revision: self
                .permission
                .as_ref()
                .map(|p| p.policy.settings_revision.clone()),
        }));
        let Outcome::TurnPrepared {
            result,
            binding,
            billing,
            evidence_warnings,
            screen_context_scoring,
            ..
        } = self.exchange(request)?
        else {
            return Err(invalid_owner_reply());
        };
        let prepared = serde_json::json!({"status":"turn_prepared","result":result,"binding":binding,"billing":billing,"evidence_warnings":evidence_warnings,"screen_context_scoring":screen_context_scoring});
        if cx.output == Output::Json {
            check_output(json_line(cx, &prepared))?;
        }
        self.retained_result = Some(prepared);
        render_preview(
            cx,
            &result,
            &binding,
            billing,
            &read_binding,
            allow_subagents,
            self,
        )?;
        if cx.output != Output::Json
            && let Some(selection) = &screen_context_scoring
        {
            console_write(writeln!(
                cx.io.stderr,
                "{}",
                context_scoring_text(selection, &self.draft.evidence)
            ))?;
        }
        for warning in &evidence_warnings {
            if let Some(item) = self
                .draft
                .evidence
                .iter()
                .find(|item| item.id == warning.item_id)
                && let EvidenceOrigin::Source(source) = &item.origin
                && let Some(notice) = case::snapshot_notice(warning.status)
            {
                console_write(writeln!(
                    cx.io.stderr,
                    "{} · {notice}",
                    safe(&source.source_relative_path, false)
                ))?;
            }
        }
        match result.outcome {
            TurnOutcome::Ready { request, receipt }
                if request.prompt() == self.draft.prompt
                    && request.read_scope_id() == self.draft.read_scope_id
                    && request.destination() == binding.destination
                    && binding.adapter_id == self.adapter
                    && (!help
                        || request.skill() == self.draft.skill.as_ref()
                            && !request.context_enabled())
                    && binding.effective_edit_mode == edit_mode
                    && binding.turn_kind == turn_kind =>
            {
                self.review = Some(Review {
                    packet: request,
                    receipt,
                    read_binding,
                    evidence_warnings,
                    screen_context_scoring,
                    binding: *binding,
                    allow_subagents,
                    send_anyway: false,
                });
                Ok(())
            }
            TurnOutcome::Blocked { .. } => Ok(()),
            _ => Err(owner_error(
                "workbench_packet_binding_mismatch",
                "The native preview changed the reviewed turn binding.",
            )),
        }
    }

    fn send(&mut self, cx: &mut Context) -> Result<(), ErrorLine> {
        if self.edit_mode() == Some(EditMode::FullAccess)
            && self
                .permission
                .as_ref()
                .is_none_or(|r| !r.policy.full_access_acknowledged)
        {
            return Err(owner_error(
                "workbench_full_access_acknowledgement_required",
                "Read and acknowledge the Full access warning in /mode before Send.",
            ));
        }
        let review = self.review.take().ok_or_else(|| {
            owner_error(
                "workbench_preview_required",
                "Review a native preview before Send.",
            )
        })?;
        let click = id()?;
        let packet = review.packet.packet_id();
        let request = to_raw_value(&review.packet).map_err(|_| invalid_owner_reply())?;
        let claim =
            Request::WorkbenchAdmissionClaim(Box::new(WorkbenchAdmissionControl::Prepared {
                conversation_id: self.conversation,
                click_id: click,
                packet_id: packet,
                current_scope: Box::new(review.read_binding.scope.clone()),
                preview_binding: None,
                current_binding: None,
                send_anyway: review.send_anyway,
            }));
        match self.exchange(claim)? {
            Outcome::WorkbenchAdmissionHeld {} => {}
            Outcome::SnapshotWarning { sources } => {
                if cx.output == Output::Json {
                    self.review = Some(Review {
                        send_anyway: true,
                        ..review
                    });
                    return check_output(json_line(
                        cx,
                        &serde_json::json!({
                            "status":"snapshot_warning","sources":sources
                        }),
                    ));
                }
                let warning = send_warning(&sources, &review.read_binding);
                self.review = Some(Review {
                    send_anyway: true,
                    ..review
                });
                console_write(writeln!(cx.io.stderr, "{warning}"))?;
                return console_write(writeln!(
                    cx.io.stderr,
                    "/send to send anyway, or /preview to refresh preview."
                ));
            }
            _ => return Err(invalid_owner_reply()),
        }
        let recording_gap = self.owner.take_recording_refusal();
        let Outcome::Turn { turn } = self
            .exchange(Request::Send(Box::new(WorkbenchSendTurn {
                conversation_id: self.conversation,
                click_id: click,
                packet: request,
                adapter_id: review.binding.adapter_id.clone(),
                history: review.binding.history.clone(),
                turn_kind: review.binding.turn_kind,
                edit_mode: review.binding.effective_edit_mode,
                allow_subagents: review.allow_subagents,
            })))
            .map_err(|mut error| {
                if error.code == crate::workbench::broker::BUSY {
                    error.message = "The Workbench service is busy. Send may have started. Check the turn before sending again.".into();
                }
                unknown_if_active(error, true)
            })?
        else {
            return Err(unknown_if_active(invalid_owner_reply(), true));
        };
        self.pending.clear();
        self.children.clear();
        self.active = Some(Active {
            click,
            packet,
            cursor: None,
            recorded: turn.recording_address.is_some() && recording_gap.is_none(),
        });
        self.turn_activity = Some(activity::TurnActivity::begin(self, &review, &turn)?);
        if cx.output != Output::Json && !turn.snapshot_warnings.is_empty() {
            let warning = send_warning(&turn.snapshot_warnings, &review.read_binding);
            console_write(writeln!(cx.io.stderr, "{warning}"))?;
        }
        if let Some(code) = recording_gap {
            if cx.output == Output::Json {
                check_output(json_line(
                    cx,
                    &serde_json::json!({"status":"recording_gap","code":code}),
                ))?;
            } else {
                console_write(writeln!(
                    cx.io.stderr,
                    "Recording unavailable ({})",
                    serde_json::to_string(&code).expect("typed recording code")
                ))?;
            }
        }
        render_turn(cx, &turn)
    }

    fn stop(&mut self, cx: &mut Context, arg: &str) -> Result<(), ErrorLine> {
        let Some(active) = &self.active else {
            return Err(owner_error(
                "workbench_turn_unavailable",
                "There is no active turn to stop.",
            ));
        };
        let child_id = if arg.is_empty() {
            None
        } else {
            Some(
                arg.parse()
                    .map_err(|_| owner_error("usage", "Use /stop or /stop <child-id>."))?,
            )
        };
        let reply = self.exchange(Request::Stop {
            conversation_id: self.conversation,
            click_id: active.click,
            child_id,
        })?;
        match reply {
            Outcome::Turn { turn } => {
                self.check_turn(&turn)?;
                render_turn(cx, &turn)
            }
            Outcome::Child { child } if Some(child.child_id) == child_id => {
                self.children.insert(child.child_id, (*child).clone());
                show_value(
                    cx,
                    &mut self.retained_result,
                    &child,
                    &views::child_summary(&child),
                )
            }
            _ => Err(invalid_owner_reply()),
        }
    }

    fn permission(&mut self, cx: &mut Context, arg: &str) -> Result<(), ErrorLine> {
        let Some(active) = &self.active else {
            return Err(owner_error(
                "workbench_permission_stale",
                "There is no active permission request.",
            ));
        };
        let selected = arg
            .parse::<usize>()
            .ok()
            .and_then(|number| number.checked_sub(1))
            .and_then(|index| self.permission_menu.get(index))
            .map(|(id, choice)| (*id, choice.as_str()));
        let (permission, choice) = selected
            .or_else(|| {
                arg.split_once(' ')
                    .and_then(|(id, choice)| Some((id.parse().ok()?, choice)))
                    .filter(|(_, choice)| !choice.is_empty())
            })
            .ok_or_else(|| {
                owner_error(
                    "usage",
                    "Open /permission and choose one of its response numbers.",
                )
            })?;
        if !matches!(self.pending.get(&permission), Some(WorkbenchOwnerEvent::PermissionRequest { options, .. })
            if options.iter().any(|option| option.choice_id == choice))
        {
            return Err(owner_error(
                "workbench_permission_stale",
                "Review an observed pending request and choose one of its offered options.",
            ));
        }
        let reply = self.exchange(Request::DecidePermission {
            conversation_id: self.conversation,
            click_id: active.click,
            permission_id: permission,
            choice_id: choice.to_owned(),
        })?;
        if !matches!(&reply, Outcome::PermissionRelayed { permission_id } if *permission_id == permission)
        {
            return Err(invalid_owner_reply());
        }
        self.pending.remove(&permission);
        if cx.output == Output::Json {
            check_output(json_line(cx, &reply))?;
        }
        console_write(writeln!(cx.io.stderr, "Permission answer relayed."))
    }

    fn check_turn(&self, turn: &WorkbenchTurnSnapshot) -> Result<(), ErrorLine> {
        let active = self.active.as_ref().ok_or_else(invalid_owner_reply)?;
        if Some(turn.receipt.owner_id) != self.owner_id()
            || turn.receipt.conversation_id != self.conversation
            || turn.receipt.click_id != active.click
            || turn.receipt.packet_id != active.packet
        {
            return Err(invalid_owner_reply());
        }
        Ok(())
    }

    fn read_active(&mut self, cx: &mut Context) -> Result<(), ErrorLine> {
        let Some(active) = &self.active else {
            return Ok(());
        };
        let reply = self.exchange(Request::Read {
            conversation_id: self.conversation,
            click_id: active.click,
            cursor: active.cursor.clone(),
        })?;
        let Outcome::TurnRead {
            turn,
            events,
            next_cursor,
            gap,
        } = &reply
        else {
            return Err(invalid_owner_reply());
        };
        self.check_turn(turn)?;
        if let Some(activity) = &mut self.turn_activity {
            activity.observe(turn)?;
            if *gap {
                activity.output("\nSome Workbench events are unavailable.\n");
            }
        }
        if *gap {
            self.pending.clear();
            console_write(writeln!(
                cx.io.stderr,
                "Some Workbench events are unavailable."
            ))?;
        }
        if let Some(active) = &mut self.active {
            active.recorded = turn.recording_address.is_some();
        }
        let finished_read_only_copilot = turn.phase == WorkbenchTurnPhase::Terminal
            && turn.terminal_kind == Some(WorkbenchTerminalKind::Completed)
            && turn.receipt.adapter_id == "copilot"
            && turn.receipt.effective_edit_mode == WorkbenchEditMode::ReadOnly
            && turn.stop_status == WorkbenchStopStatus::Stopping;
        let settled = finished_read_only_copilot
            || (matches!(
                turn.phase,
                WorkbenchTurnPhase::Terminal | WorkbenchTurnPhase::Uncertain
            ) && !matches!(
                turn.stop_status,
                WorkbenchStopStatus::Running | WorkbenchStopStatus::Stopping
            ));
        if cx.output == Output::Json && (!events.is_empty() || *gap || settled) {
            check_output(json_line(cx, &reply))?;
        }
        for event in events {
            match event {
                WorkbenchOwnerEvent::Output { text, .. } => {
                    if let Some(activity) = &mut self.turn_activity {
                        activity.output(text);
                    }
                }
                WorkbenchOwnerEvent::PermissionRequest { permission_id, .. } => {
                    self.pending.insert(*permission_id, event.clone());
                }
                WorkbenchOwnerEvent::PermissionResolved { permission_id, .. } => {
                    self.pending.remove(permission_id);
                }
                WorkbenchOwnerEvent::Child { child, .. } => {
                    self.children.insert(child.child_id, child.clone());
                }
                _ => {}
            }
            render_event(cx, event)?;
        }
        if settled {
            render_turn_status(cx, turn)?;
            self.pending.clear();
            self.active = None;
        } else if let (Some(active), Some(next_cursor)) = (&mut self.active, next_cursor) {
            active.cursor = Some(next_cursor.clone());
        }
        Ok(())
    }

    fn refresh_catalog(&mut self) -> Result<ScopeRefresh, ErrorLine> {
        let Some(refreshed) = self.scope.refresh_catalog(self.project.id).map_err(|error| {
            match error.code.as_str() {
                "workbench_project_not_found" => owner_error(
                    "workbench_project_not_found",
                    "This project is gone. Exit Workbench and run airk workbench to open the project picker.",
                ),
                "workbench_scope_changed" => scoped_again(error),
                "workbench_project_empty" => error,
                _ => owner_error(
                    "workbench_project_unavailable",
                    "The project folders could not be confirmed. Run /preview to check again.",
                ),
            }
        })? else {
            return Ok(ScopeRefresh::Current);
        };
        let new_scope = self
            .scope
            .authority()
            .scope
            .expect("refreshed grant")
            .identity;
        self.draft.read_scope_id = new_scope;
        self.project = refreshed.project;
        self.indexes = refreshed.indexes;
        self.review = None;
        self.confirmation = None;

        if let Some(changes) = refreshed.changed {
            // Old screen results have no source-level scope proof.
            let catalog = self.scope.catalog().expect("refreshed catalog");
            let keep = |item: &EvidenceDraft| matches!(&item.origin, EvidenceOrigin::Source(origin) if catalog.includes(&self.indexes, origin));
            let before = self.draft.evidence.len() + self.edits.removed_evidence.len();
            self.draft.evidence.retain(keep);
            self.edits.removed_evidence.retain(keep);
            let kept = self
                .edits
                .evidence(&self.draft)
                .map(|item| item.id)
                .collect::<std::collections::BTreeSet<_>>();
            self.edits.source_hashes.retain(|key, _| kept.contains(key));
            self.edits
                .screen_summaries
                .retain(|key, _| kept.contains(key));
            self.edits
                .cut_excerpt_notices
                .retain(|key, _| kept.contains(key));
            self.draft.revision = id()?;
            self.search.invalidate();
            self.cases = Default::default();
            self.decision = Default::default();
            self.screen = None;
            self.retained_result = None;
            self.record_query = None;
            self.record_addresses.clear();
            self.transfer_pending = None;
            self.scope_notice = None;
            self.folder_name = self.scope.folder_name(&self.working_directory);
            let dropped = before - kept.len();
            return Ok(ScopeRefresh::Changed(format!(
                "{changes}\nEvidence items dropped: {dropped}. Draft kept. Run /search again."
            )));
        }

        let update_screen = |item: &mut EvidenceDraft| {
            if let EvidenceOrigin::Screen(origin) = &mut item.origin {
                origin.screen_context.read_scope_id = new_scope;
            }
        };
        self.draft.evidence.iter_mut().for_each(update_screen);
        self.edits
            .removed_evidence
            .iter_mut()
            .for_each(update_screen);
        if let Some(screen) = &mut self.screen {
            update_screen(&mut screen.item);
        }
        if let Some(old) = &mut self.search.binding {
            let current = self.scope.search_binding().map_err(scoped_again)?;
            old.rebind(&current);
        }
        Ok(ScopeRefresh::Renewed)
    }

    fn run_scoped(
        &mut self,
        cx: &mut Context,
        replay_safe: bool,
        already_refreshed: bool,
        mut run: impl FnMut(&mut Self, &mut Context) -> Result<(), ErrorLine>,
    ) -> Result<(), ErrorLine> {
        match run(self, cx) {
            Err(error) if scope::catalog_refusal(&error) && self.active.is_none() => {
                if already_refreshed {
                    return Err(scoped_again(error));
                }
                match self.refresh_catalog()? {
                    ScopeRefresh::Current => Err(error),
                    ScopeRefresh::Changed(notice) => {
                        Err(owner_error("workbench_scope_changed", &notice))
                    }
                    ScopeRefresh::Renewed if replay_safe => run(self, cx).map_err(|error| {
                        if scope::catalog_refusal(&error) {
                            scoped_again(error)
                        } else {
                            error
                        }
                    }),
                    ScopeRefresh::Renewed => Err(owner_error(
                        "workbench_scope_changed",
                        "The project changed before this action was admitted. Your draft was kept. Review the action and confirm again. For Send, run /preview first.",
                    )),
                }
            }
            other => other,
        }
    }

    fn reset_scope_state(&mut self) -> Result<(), ErrorLine> {
        let owner_generation = self.owner.owner_id;
        let request = WorkbenchAdmissionControl::ScopeChanged {
            owner_generation,
            conversation_id: self.conversation,
        };
        if !matches!(
            self.exchange(Request::WorkbenchAdmissionClaim(Box::new(request)))?,
            Outcome::WorkbenchAdmissionRevoked {}
        ) {
            return Err(invalid_owner_reply());
        }
        self.search.invalidate();
        self.turn_activity = None;
        self.cases = Default::default();
        self.decision = Default::default();
        self.folder_name = self.scope.folder_name(&self.working_directory);
        self.unverified.clear();
        self.screen = None;
        self.retained_result = None;
        self.review = None;
        self.confirmation = None;
        self.children.clear();
        self.pending.clear();
        self.permission_menu.clear();
        self.record_query = None;
        self.record_addresses.clear();
        self.transfer_pending = None;
        self.help = help::Help::default();
        self.draft.evidence.clear();
        self.draft.history.clear();
        self.draft.prompt.clear();
        self.draft.skill = None;
        self.draft.attachment_budget_bytes = None;
        self.draft.context_enabled = true;
        self.draft.revision = id()?;
        self.edits = DraftEdits::default();
        self.allow_subagents = false;
        Ok(())
    }

    fn observe_read_status(&mut self, current: Option<&search::SearchBinding>) {
        self.unverified = current.map_or_else(
            || {
                self.scope
                    .authority()
                    .scope
                    .into_iter()
                    .flat_map(|g| g.selection.index_ids.iter().copied())
                    .collect()
            },
            search::SearchBinding::unverified_members,
        );
        if let Some(activity) = &mut self.turn_activity {
            activity.unverified.clone_from(&self.unverified);
        }
    }

    fn check_search_scope(&mut self) -> Result<(), ErrorLine> {
        let Some(binding) = &self.search.binding else {
            return Err(owner_error(
                "workbench_search_unavailable",
                "Search before selecting a passage.",
            ));
        };
        let check = self.scope.confirm_read_scope(binding, &[]);
        if let Err(error) = &check
            && (self.scope.catalog().is_none() || !scope::catalog_refusal(error))
        {
            self.search.invalidate();
        }
        check
    }

    fn search(
        &mut self,
        cx: &mut Context,
        query: String,
        cursor: Option<String>,
    ) -> Result<(), ErrorLine> {
        let continuing = cursor.is_some();
        let response = self.scope.search(&query, cursor)?;
        if let ControlResponse::ToolResult { result } = &response
            && result["isError"] == true
        {
            let error = super::super::native_read_failure(&super::super::native_body(result));
            if scope::catalog_refusal(&error) {
                return Err(error);
            }
        }
        let previous = self.search.binding.clone();
        if let ControlResponse::ToolResult { result } = &response
            && result["isError"] != true
        {
            let page = search::SearchPage::read(&query, &super::super::native_body(result))
                .and_then(|page| page.with_scoring(result))
                .ok_or_else(|| {
                    owner_error(
                        "workbench_search_unavailable",
                        "The ranked search response has invalid scope or provenance.",
                    )
                })?;
            let binding = page.binding.as_ref().expect("read binds the search page");
            self.scope.confirm_read_scope(binding, &page.passages)?;
            if continuing
                && let Some(previous) = previous
                && let Err(error) = previous.verify(binding)
            {
                if !scope::catalog_refusal(&error) {
                    self.search.invalidate();
                }
                return Err(error);
            }
            if binding.scope.selection.scope_identity != self.draft.read_scope_id {
                return Err(owner_error(
                    "workbench_scope_changed",
                    "Search again in the current scope.",
                ));
            }
            self.search = page;
        } else {
            self.search.invalidate();
            self.search.query = query;
        }
        self.show_read(cx, "search", response)?;
        if self.search.scoring.is_some() {
            // An annotation means scoring was enabled when this search ran.
            self.search_scoring_disabled = false;
        }
        let deadline = std::time::Instant::now() + SEARCH_SCORING_STATUS_BUDGET;
        if let Ok(status) = self.scoring_status(Some(deadline)) {
            self.search_scoring_disabled = !status.search_enabled;
            super::super::scoring_console_status(cx, &status)?;
        }
        if let Some(notice) = self.search_scoring_off_notice() {
            console_write(writeln!(cx.io.stderr, "{notice}"))?;
        }
        Ok(())
    }

    fn read_tool(
        &mut self,
        cx: &mut Context,
        tool: &str,
        key: &str,
        value: &str,
    ) -> Result<(), ErrorLine> {
        self.read_args(cx, tool, Map::from_iter([(key.into(), value.into())]))
    }

    fn read_screen(
        &mut self,
        cx: &mut Context,
        operation: airk_core::workbench_packet::ScreenOperation,
        arg: &str,
    ) -> Result<(), ErrorLine> {
        self.screen = None;
        let mut arguments = screen_arguments(operation, arg)?;
        arguments.insert("response_mode".into(), Value::String("full".into()));
        let scope = self.scope.observe()?.selection.scope_identity;
        let response = self.scope.tool(operation.tool(), arguments.clone())?;
        let evidence = if let ControlResponse::ToolResult { result } = &response
            && result["isError"] == false
            && self.scope.observe()?.selection.scope_identity == scope
        {
            let body = super::super::native_body(result);
            let text = serde_json::to_string_pretty(&serde_json::json!({
                "arguments": arguments, "result": body,
            }))
            .map_err(|_| output_error())?;
            EvidenceDraft::screen(id()?, operation, scope, text).ok()
        } else {
            None
        };
        let summary = self.show_read(cx, operation.tool(), response)?;
        self.screen = evidence.map(|item| ScreenRead { item, summary });
        if self.screen.is_some() {
            console_write(writeln!(
                cx.io.stderr,
                "/evidence add screen attaches this result."
            ))?;
        } else {
            console_write(writeln!(
                cx.io.stderr,
                "This result is unavailable for screen context. Narrow the read if it exceeds the evidence item limit."
            ))?;
        }
        Ok(())
    }
    fn read_args(
        &mut self,
        cx: &mut Context,
        tool: &str,
        arguments: Map<String, Value>,
    ) -> Result<(), ErrorLine> {
        let response = self.scope.tool(tool, arguments)?;
        self.show_read(cx, tool, response).map(drop)
    }

    fn show_read(
        &mut self,
        cx: &mut Context,
        tool: &str,
        response: ControlResponse,
    ) -> Result<String, ErrorLine> {
        let ControlResponse::ToolResult { result } = response else {
            return Err(crate::service::refusal(&response));
        };
        let body = super::super::native_body(&result);
        if result["isError"] == true {
            let error = super::super::native_read_failure(&body);
            if scope::catalog_refusal(&error) {
                return Err(error);
            }
            self.retained_result = Some(result.clone());
            if cx.output == Output::Json {
                check_output(json_line(cx, &result))?;
            }
            return Err(error);
        }
        let summary = if tool == "search" {
            self.search.summary()
        } else {
            views::read_summary(tool, &body)?
        };
        show_value(cx, &mut self.retained_result, &result, &summary)?;
        Ok(summary)
    }
}

fn catalog_read_command(command: &str) -> bool {
    matches!(
        command.split_whitespace().next(),
        Some(
            "/preview"
                | "/retry"
                | "/search"
                | "/more"
                | "/excerpt"
                | "/find"
                | "/read-document"
                | "/impact"
                | "/related"
                | "/map"
                | "/tests"
                | "/records"
                | "/record"
        )
    )
}

fn catalog_write_command(command: &str) -> bool {
    matches!(
        command.split_whitespace().next(),
        Some(
            "/review"
                | "/case"
                | "/transfer"
                | "/record-action"
                | "/export"
                | "/skills"
                | "/scoring"
        )
    )
}

fn display_working_path(path: &str) -> String {
    if cfg!(windows) {
        if let Some(share) = path.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{share}");
        }
        return super::super::super::plain(path.into())
            .display()
            .to_string();
    }
    path.into()
}

fn scoped_again(mut error: ErrorLine) -> ErrorLine {
    error.message = "The project scope could not be refreshed. Run /preview to check again, or reopen this project from the Workbench project picker.".into();
    error
}

fn screen_arguments(
    operation: airk_core::workbench_packet::ScreenOperation,
    arg: &str,
) -> Result<Map<String, Value>, ErrorLine> {
    use airk_core::workbench_packet::ScreenOperation::*;
    use serde_json::json;
    let arg = arg.trim();
    if arg.starts_with('{') {
        return serde_json::from_str(arg)
            .map_err(|_| owner_error("usage", "The requested read arguments could not be read."));
    }
    let arguments = match operation {
        ReviewChanges if !arg.is_empty() => {
            let format = if arg.starts_with("diff --git ") || arg.starts_with("--- ") {
                "diff"
            } else {
                "paths"
            };
            json!({"input": {"format": format, "text": arg}, "view": "impact"})
        }
        RelatedCode if !arg.is_empty() => match arg.strip_prefix("change ") {
            Some(change) => json!({"change": change}),
            None => json!({"target": arg}),
        },
        CoveringTests if !arg.is_empty() => json!({"path": arg}),
        SessionMap => {
            let focus = match arg {
                "" | "all" | "full" => "full",
                "components" => "components",
                "tests" | "testing" => "testing",
                _ => {
                    return Err(owner_error(
                        "usage",
                        "Choose /map all, /map components or /map testing.",
                    ));
                }
            };
            json!({"focus": focus})
        }
        ReviewChanges => {
            return Err(owner_error(
                "usage",
                "Enter the changed paths or paste a unified diff after /impact.",
            ));
        }
        RelatedCode => {
            return Err(owner_error(
                "usage",
                "Enter a file, symbol or change description after /related.",
            ));
        }
        CoveringTests => {
            return Err(owner_error(
                "usage",
                "Enter an indexed file path after /tests.",
            ));
        }
    };
    native_arguments(arguments)
}

fn native_arguments(value: impl serde::Serialize) -> Result<Map<String, Value>, ErrorLine> {
    match serde_json::to_value(value) {
        Ok(Value::Object(arguments)) => Ok(arguments),
        _ => Err(owner_error("usage", "Expected native object arguments.")),
    }
}

const RECORD_OWNER_GUIDANCE: &str =
    "Open /records to browse saved work or /transfer to preview an import or export.";

fn show_value<T: serde::Serialize>(
    cx: &mut Context,
    retained: &mut Option<Value>,
    value: &T,
    summary: &str,
) -> Result<(), ErrorLine> {
    if cx.output == Output::Json {
        check_output(json_line(cx, value))?;
    }
    *retained = Some(serde_json::to_value(value).map_err(|_| output_error())?);
    console_write(writeln!(cx.io.stderr, "{}", safe(summary, true)))
}

fn check_numbered_search_command(input: &str, stale: bool) -> Result<(), ErrorLine> {
    if stale {
        let mut words = input.split_whitespace();
        let number = match words.next() {
            Some("/excerpt" | "/read-document") => words.next(),
            Some("/evidence") if words.next() == Some("add") => words.next(),
            _ => None,
        };
        if number.is_some_and(|number| number.parse::<usize>().is_ok()) {
            return Err(owner_error(
                "workbench_search_page_changed",
                "The Search list changed. Check the new passage numbers and enter the command again.",
            ));
        }
    }
    Ok(())
}

fn typed_slash_command(input: &str) -> bool {
    input.starts_with('/') && !input.contains('\n')
}

fn excerpt_selection(text: &str, excerpt: &str) -> Result<(usize, usize), ErrorLine> {
    if !excerpt.is_empty()
        && let Some(start) = text.find(excerpt)
        && let Some(first) = excerpt.chars().next()
        && !text[start + first.len_utf8()..].contains(excerpt)
    {
        return Ok((start, start + excerpt.len()));
    }
    Err(owner_error(
        "usage",
        "Choose text that appears once, or keep a byte range with /evidence trim <number> <start> <end>.",
    ))
}

fn evidence_usage() -> ErrorLine {
    owner_error(
        "usage",
        "Open /evidence and use the attachment number to select an action.",
    )
}

fn command_notice(line: &str) -> &'static str {
    let mut words = line.split_whitespace();
    match (words.next(), words.next()) {
        (Some("/search" | "/more"), _) => "Searching…",
        (Some("/excerpt"), _) => "Reading passage…",
        (Some("/find"), _) => "Finding code…",
        (Some("/read-document"), _) => "Reading document…",
        (Some("/related"), _) => "Finding related code…",
        (Some("/impact"), _) => "Checking impact…",
        (Some("/map"), _) => "Reading session map…",
        (Some("/tests"), _) => "Finding covering tests…",
        (Some("/records" | "/record"), _) => "Reading records…",
        (Some("/record-action"), _) => "Updating record…",
        (Some("/trail"), _) => "Reading trail…",
        (Some("/turn-activity"), _) => "Reading turn activity…",
        (Some("/worksheet" | "/review"), _) => "Opening decision review…",
        (Some("/case"), Some("accept")) => "Saving case decision…",
        (Some("/case"), Some("check")) => "Checking case evidence…",
        (Some("/case"), _) => "Reading case evidence…",
        (Some("/transfer"), _) => "Preparing record transfer…",
        (Some("/clients" | "/client"), _) => "Checking agents…",
        (Some("/help"), arg) if arg != Some("commands") => "Loading Help…",
        (Some("/skills"), _) => "Checking agent skills…",
        (Some("/scoring"), _) => "Checking scoring settings…",
        (Some("/index-setup"), _) => "Opening index setup…",
        (Some("/evidence"), Some(_)) => "Updating draft evidence…",
        (Some("/draft" | "/context" | "/history" | "/skill"), Some("show") | None) => {
            "Checking project scope…"
        }
        (
            Some(
                "/preview" | "/retry" | "/draft" | "/context" | "/history" | "/skill"
                | "/help-chat",
            ),
            _,
        ) => "Preparing preview…",
        (Some("/mode" | "/permission" | "/subagents"), _) => "Checking agent settings…",
        (Some("SEND"), _) => "Sending reviewed message…",
        (Some("/stop"), _) => "Requesting Stop…",
        _ => "Checking project scope…",
    }
}

fn capture<R>(cx: &mut Context, action: impl FnOnce(&mut Context) -> R) -> (String, R) {
    let mut data = Vec::new();
    let mut diagnostics = Vec::new();
    let stdout = if cx.output == Output::Json {
        &mut *cx.io.stdout
    } else {
        &mut data
    };
    let mut io = Io {
        read_attempt: None,
        stdin: &mut *cx.io.stdin,
        stdout,
        stderr: &mut diagnostics,
        full_responses: cx.io.full_responses,
        window: None,
    };
    let result = action(&mut Context {
        output: cx.output,
        io: &mut io,
    });
    diagnostics.extend_from_slice(&data);
    (String::from_utf8_lossy(&diagnostics).into_owned(), result)
}

fn write_stop_notice(cx: &mut Context, activity: &str) -> Result<(), ErrorLine> {
    if !activity.is_empty() && !activity.ends_with('\n') {
        console_write(writeln!(cx.io.stderr))?;
    }
    console_write(writeln!(
        cx.io.stderr,
        "Stop requested. Ctrl+C requests Stop while a turn is active. After it settles, press Ctrl+C twice to exit."
    ))
}

fn append_activity(activity: &mut String, text: &str) {
    activity.push_str(text);
    if activity.len() > ACTIVITY_LIMIT {
        let first = activity.ceil_char_boundary(activity.len() - ACTIVITY_LIMIT + 64);
        let _ = activity.drain(..first);
        activity.insert_str(
            0,
            "[Earlier terminal output omitted. Inspect retained records.]\n",
        );
    }
}

fn consume_confirmation(pending: &mut Option<Incarnation>, line: &str) -> Option<bool> {
    pending
        .take()
        .map(|challenge| matches_confirmation(&challenge, line))
}

fn matches_confirmation(challenge: &Incarnation, line: &str) -> bool {
    line.strip_prefix("SEND ") == Some(challenge_text(challenge).as_str())
}

fn challenge_text(challenge: &Incarnation) -> String {
    challenge.to_string()[..8].to_owned()
}

// Keep both leases alive while the feedback form owns the console. Chat
// output resumes from the turn's existing event cursor after the form closes.
fn with_feedback_renewal(
    mut renew: impl FnMut() -> Result<(), ErrorLine> + Send,
    form: impl FnOnce(),
) -> Result<(), ErrorLine> {
    thread::scope(|scope| {
        let (done, closed) = sync_channel::<()>(0);
        let renewals = thread::Builder::new()
            .name("workbench-feedback-renewal".into())
            .spawn_scoped(scope, move || {
                while closed.recv_timeout(TICK) == Err(RecvTimeoutError::Timeout) {
                    renew()?;
                }
                Ok(())
            })
            .map_err(|_| owner_error("workbench_terminal_input", "Could not open feedback."))?;
        form();
        drop(done);
        renewals
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

fn set_help_question(draft: &mut TurnDraft, question: &str) {
    draft.prompt = question.to_owned();
    draft.context_enabled = false;
    draft.evidence.clear();
    draft.history.clear();
    draft.skill = Some(VisibleSkill {
        name: HELP_CHAT_SKILL.into(),
        text: "Use AIRK release Help to answer the question and cite relevant topics.".into(),
    });
}

fn is_help_draft(draft: &TurnDraft) -> bool {
    draft
        .skill
        .as_ref()
        .is_some_and(|skill| skill.name == HELP_CHAT_SKILL)
}

fn agent_name(id: &str) -> &str {
    match id {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "copilot" => "GitHub Copilot",
        "grok" => "Grok",
        "agy" => "Google Antigravity",
        "gemini" => "Gemini CLI",
        "" => "Search only",
        _ => id,
    }
}

fn send_warning(sources: &[WorkbenchSnapshotWarning], binding: &search::SearchBinding) -> String {
    let names = |status| {
        sources
            .iter()
            .filter(|source| source.status == status)
            .map(|source| safe(&binding.name(source.index_id), false).into_owned())
            .collect::<Vec<_>>()
    };
    let changed = names(SnapshotStatus::Changed);
    let unverified = names(SnapshotStatus::CouldNotVerify);
    let mut lines = Vec::new();
    if !changed.is_empty() {
        let noun = if changed.len() == 1 {
            "source"
        } else {
            "sources"
        };
        lines.push(format!(
            "{} {noun} changed since this preview. {}",
            changed.len(),
            changed.join(", ")
        ));
    }
    if !unverified.is_empty() {
        lines.push(format!("Could not verify {}.", unverified.join(", ")));
    }
    lines.join("\n")
}

fn render_preview(
    cx: &mut Context,
    result: &TurnResult,
    binding: &WorkbenchAdmissionBinding,
    billing: WorkbenchBilling,
    scope: &search::SearchBinding,
    allow_subagents: bool,
    chat: &Chat,
) -> Result<(), ErrorLine> {
    let (request, receipt) = match &result.outcome {
        TurnOutcome::Ready { request, receipt } => (request, receipt),
        TurnOutcome::Blocked { reason, .. } => {
            use airk_core::workbench_packet::BlockReason;
            let message = match reason {
                BlockReason::StalePreview => "The draft changed. Review a fresh preview.",
                BlockReason::InvalidDraft => "The draft needs attention before it can be sent.",
                BlockReason::OversizedPins => {
                    "Pinned context exceeds the attachment budget. Unpin or trim an item."
                }
                BlockReason::RequestTooLarge => {
                    "The outgoing draft is too large. Shorten it and preview again."
                }
            };
            return console_write(writeln!(cx.io.stderr, "{message}"));
        }
    };
    let permission = match binding.effective_edit_mode {
        EditMode::FullAccess => "Full access",
        EditMode::Automatic => "Edit automatically",
        EditMode::AskBeforeEditing => "Ask before editing",
        EditMode::ReadOnly => "Read only",
    };
    let billing = match billing {
        WorkbenchBilling::Unknown => "unknown",
    };
    let output = &mut cx.io.stderr;
    console_write(writeln!(
        output,
        "\nDestination: {}\nWorking folder: {}\nClient: {}\nPermission: {permission}\nBilling: {billing}",
        safe(&binding.destination, false),
        safe(&display_working_path(&binding.working_directory), false),
        safe(agent_name(&binding.adapter_id), false),
    ))?;
    let boundary = chat.write_boundary(
        binding.intended_write_folder.as_deref(),
        Some(binding.effective_edit_mode),
    );
    console_write(writeln!(output, "{}", safe(&boundary, true)))?;
    for index in &scope.scope.index_ids {
        console_write(writeln!(
            output,
            "Read index: {}",
            safe(&scope.name(*index), false)
        ))?;
    }
    console_write(writeln!(output, "Prompt\n{}", safe(request.prompt(), true)))?;
    console_write(writeln!(
        output,
        "Allow sub-agents: {}",
        if allow_subagents {
            "On. Children inherit this client and vendor destination."
        } else {
            "Off"
        }
    ))?;
    let history = match binding.history {
        History::Fresh => "New conversation",
        History::Resume { .. } => "Continue the existing conversation",
    };
    console_write(writeln!(output, "History: {history}"))?;
    for entry in request.history() {
        let role = match entry.role {
            airk_core::workbench_packet::HistoryRole::User => "You",
            airk_core::workbench_packet::HistoryRole::Assistant => "Agent",
        };
        console_write(writeln!(output, "{role}\n{}", safe(&entry.text, true)))?;
    }
    if let Some(skill) = request.skill() {
        console_write(writeln!(
            output,
            "Skill: {}\n{}",
            safe(&skill.name, false),
            safe(&skill.text, true)
        ))?;
    }
    console_write(writeln!(
        output,
        "Included evidence: {} {}.",
        receipt.included_item_ids.len(),
        if receipt.included_item_ids.len() == 1 {
            "item"
        } else {
            "items"
        },
    ))?;
    for (position, id) in receipt.included_item_ids.iter().enumerate() {
        let label = chat
            .draft
            .evidence
            .iter()
            .find(|item| item.id == *id)
            .map(|item| chat.attachment_label(item));
        match label {
            Some(label) => console_write(writeln!(output, "{} · Included", safe(&label, false)))?,
            None => console_write(writeln!(
                output,
                "Evidence {} · Included; name unavailable",
                position + 1
            ))?,
        }
    }
    let omissions = views::preview_omissions(chat, receipt);
    console_write(writeln!(
        output,
        "{}.\nAttachment: {} of {} UTF-8 bytes.\nEnter /export followed by a file path to review the complete packet. Use /send to confirm.",
        safe(&omissions, true),
        receipt.attachment_bytes,
        receipt.attachment_budget_bytes,
    ))?;
    console_write(output.flush())
}

impl Drop for Chat {
    fn drop(&mut self) {
        self.owner.close(&self.scope);
    }
}

fn render_turn(cx: &mut Context, turn: &WorkbenchTurnSnapshot) -> Result<(), ErrorLine> {
    if cx.output == Output::Json {
        check_output(json_line(
            cx,
            &serde_json::json!({"status":"turn","turn":turn}),
        ))?;
    }
    render_turn_status(cx, turn)
}

fn starting_antigravity(turn: &WorkbenchTurnSnapshot) -> bool {
    turn.phase == WorkbenchTurnPhase::Admitted
        && turn.receipt.adapter_id == "agy"
        && turn.vendor_session_id.is_none()
}

fn waiting_for_acp_reply(turn: &WorkbenchTurnSnapshot) -> bool {
    turn.phase == WorkbenchTurnPhase::Admitted
        && turn.vendor_session_id.is_some()
        && matches!(turn.receipt.adapter_id.as_str(), "copilot" | "grok" | "agy")
}

fn render_turn_status(cx: &mut Context, turn: &WorkbenchTurnSnapshot) -> Result<(), ErrorLine> {
    let phase = match turn.phase {
        WorkbenchTurnPhase::Admitted if starting_antigravity(turn) => "Starting Antigravity...",
        WorkbenchTurnPhase::Admitted if waiting_for_acp_reply(turn) => {
            "Waiting for the first reply"
        }
        WorkbenchTurnPhase::Admitted => "Turn admitted",
        WorkbenchTurnPhase::Acknowledged => "Turn acknowledged",
        WorkbenchTurnPhase::Streaming => "Turn streaming",
        WorkbenchTurnPhase::WaitingForApproval => "Turn awaiting permission",
        WorkbenchTurnPhase::Terminal => "Turn settled",
        WorkbenchTurnPhase::Uncertain => "Turn outcome unknown",
    };
    let settlement = match turn.stop_status {
        WorkbenchStopStatus::NotStarted => "process not started",
        WorkbenchStopStatus::Running => "process running",
        WorkbenchStopStatus::Stopping => "process stopping",
        WorkbenchStopStatus::Stopped => "process stopped",
        WorkbenchStopStatus::StopUnconfirmed => "process cleanup unconfirmed",
    };
    console_write(writeln!(cx.io.stderr, "\n{phase} · {settlement}."))?;
    if let Some(failure) = &turn.agent_failure {
        console_write(writeln!(
            cx.io.stderr,
            "{}\n{}",
            failure.reason,
            safe(&failure.message, false),
        ))?;
        for line in failure.recovery_lines() {
            console_write(writeln!(cx.io.stderr, "{}", safe(&line, false)))?;
        }
        if matches!(
            turn.stop_status,
            WorkbenchStopStatus::Stopped | WorkbenchStopStatus::NotStarted
        ) {
            console_write(writeln!(
                cx.io.stderr,
                "Retry: type /retry to review a fresh preview."
            ))?;
        }
    }
    if let Some(address) = &turn.recording_address {
        if address.write_folder_outside_project {
            console_write(writeln!(
                cx.io.stderr,
                "Write folder is outside the indexed project"
            ))?;
        }
        console_write(writeln!(
            cx.io.stderr,
            "Recorded activity is available. Enter /trail to read it."
        ))?;
    }
    Ok(())
}

fn render_event(cx: &mut Context, event: &WorkbenchOwnerEvent) -> Result<(), ErrorLine> {
    match event {
        WorkbenchOwnerEvent::Output { text, .. } => {
            console_write(write!(cx.io.stderr, "{}", safe(text, true)))?;
            console_write(cx.io.stderr.flush())
        }
        WorkbenchOwnerEvent::PermissionResolved { resolution, .. } => {
            use airk_core::service_events::workbench_lifecycle::WorkbenchPermissionResolution;
            let status = match resolution {
                WorkbenchPermissionResolution::Answered => "answered",
                WorkbenchPermissionResolution::Expired => "expired",
                WorkbenchPermissionResolution::Unresolved => "unresolved",
            };
            console_write(writeln!(cx.io.stderr, "\nPermission request {status}."))
        }
        WorkbenchOwnerEvent::Child { child, .. } => {
            use crate::contract::workbench_agent::ChildDisplayState;
            let state = match ChildDisplayState::for_child(child) {
                ChildDisplayState::Working => "Working",
                ChildDisplayState::NeedsYou => "Needs you",
                ChildDisplayState::Done => "Done",
                ChildDisplayState::Blocked => "Blocked",
                ChildDisplayState::Idle => "Idle",
            };
            console_write(writeln!(
                cx.io.stderr,
                "Sub-agent {} · {state}",
                agent_name(&child.adapter_id)
            ))
        }
        WorkbenchOwnerEvent::PermissionRequest {
            child_id,
            action,
            target_path,
            target_root,
            outside_write_root,
            ..
        } => {
            if child_id.is_some() {
                console_write(writeln!(cx.io.stderr, "A sub-agent needs a decision."))?;
            }
            console_write(writeln!(
                cx.io.stderr,
                "Permission requested: {}",
                safe(action, false)
            ))?;
            if let Some(path) = target_path {
                console_write(writeln!(cx.io.stderr, "Path: {}", safe(path, false)))?;
            }
            if let Some(root) = target_root {
                console_write(writeln!(cx.io.stderr, "Write root: {}", safe(root, false)))?;
            }
            let scope = match outside_write_root {
                Some(false) => "inside write root",
                Some(true) => "outside write root",
                None => "scope unknown",
            };
            console_write(writeln!(cx.io.stderr, "Target scope: {scope}"))?;
            console_write(writeln!(
                cx.io.stderr,
                "Open /permission to review the offered responses."
            ))?;
            console_write(cx.io.stderr.flush())
        }
        _ => Ok(()),
    }
}

fn safe(text: &str, multiline: bool) -> std::borrow::Cow<'_, str> {
    super::super::record_text::safe(text, multiline)
}

fn check_output(code: u8) -> Result<(), ErrorLine> {
    if code == 0 {
        Ok(())
    } else {
        Err(output_error())
    }
}

fn console_write(result: io::Result<()>) -> Result<(), ErrorLine> {
    result.map_err(|_| output_error())
}

fn output_error() -> ErrorLine {
    ErrorLine::new(
        ExitClass::Internal,
        "workbench_terminal_output",
        false,
        "Could not display terminal output.",
    )
}

fn owner_error(code: &str, message: &str) -> ErrorLine {
    ErrorLine::new(ExitClass::Refused, code, false, message)
}

fn invalid_owner_reply() -> ErrorLine {
    owner_error(
        "workbench_terminal_owner_unverified",
        "The reply did not match the verified terminal owner or request.",
    )
}

fn channel_lost() -> ErrorLine {
    owner_error(
        "workbench_terminal_owner_lost",
        "The verified terminal owner channel closed.",
    )
}

fn service_start_hint() -> String {
    format!("If the service is stopped, run {CLI_NAME} service start.")
}

fn with_recovery(mut error: ErrorLine) -> ErrorLine {
    if matches!(
        error.code.as_str(),
        "service_unavailable"
            | "installation_not_found"
            | "workbench_project_not_found"
            | "workbench_project_empty"
    ) {
        error.message.push(' ');
        error.message.push_str(&service_start_hint());
    }
    error
}

#[cfg(test)]
#[test]
fn console_stopped_service_preserves_the_refusal_and_explains_recovery() {
    let root = tempfile::tempdir().unwrap();
    let Err(original) = crate::service::request(
        root.path(),
        airk_core::service::ControlMethod::Health,
        VERSION,
    ) else {
        panic!("a fresh runtime root must not contain a service");
    };
    assert_eq!(original.code, "service_unavailable");
    let guidance = with_recovery(original.clone());
    assert_eq!(guidance.class, original.class);
    assert_eq!(guidance.code, original.code);
    assert_eq!(guidance.retryable, original.retryable);
    assert!(guidance.message.starts_with(&original.message));
    assert!(guidance.message.contains("airk service start"));
    let unrelated = owner_error("workbench_permission_stale", "The permission expired.");
    assert_eq!(with_recovery(unrelated.clone()), unrelated);
}

fn unknown_if_active(error: ErrorLine, active: bool) -> ErrorLine {
    if active && error.code == "workbench_terminal_owner_lost" {
        owner_error(
            "workbench_send_outcome_unknown",
            "The owner channel closed after Send may have started. The turn was not retried.",
        )
    } else {
        error
    }
}

#[cfg(all(test, windows))]
mod tests;
