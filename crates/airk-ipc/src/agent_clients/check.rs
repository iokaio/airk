// SPDX-License-Identifier: Apache-2.0
//! The test of a client's connection, the way the client itself would use it.
//!
//! [`ClientSettings::check`] reads AIRK's entry in the client's settings,
//! compares its address with the service's own, and only then asks that address
//! with exactly the scope of the entry. The first stage that does not pass ends
//! the test. It writes nothing, starts nothing, asks no other route and never
//! tries another scope.
use super::{
    Agent,
    edit::{MAX_SCOPE_BYTES, SCOPE},
    recognize::{self, Declaration, Parser, Recognized},
    setup::{ClientSettings, SettingsFile, disabled, ours, seen},
};
use airk_core::{
    DocumentLocation,
    agent_assist::document::DocumentOutcome,
    agent_clients::{
        check::{
            ClientStatus, ConnectionReport, LineRange, OpenedCitation, Stage, StageReport,
            StageState, TestedLocation,
        },
        setup::{Client, LocationKind, NOT_OBSERVED, SetupRefusal},
    },
    evidence_read::{EvidenceRefused, EvidenceResult, LineSpan, ReadOutput},
    evidence_report::{CoverageGap, EvidenceCitation, ReadStatus},
    index_catalog::IndexId,
    index_freshness::IndexFreshness,
    service_resources::WORKER_START_EXHAUSTED,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{
    path::Path,
    time::{Duration, Instant},
};
use transport::{Fault, Session};

mod transport;
pub use transport::Cancellation;

/// The time of the whole test, from the start of the command. A worker that must
/// start needs most of it.
pub const TIME: Duration = Duration::from_secs(45);
/// An overview can cite folders that the test cannot name by path.
const MAX_CITATIONS: usize = 3;
const OVERVIEW: &str = "project_overview";
const READ: &str = "read_source";

/// Why a stage did not pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    state: StageState,
    code: String,
    message: String,
    next: Option<String>,
}

impl Ended {
    /// `next` is what the user can do.
    pub fn failed(code: &str, message: impl Into<String>, next: &str) -> Self {
        Self {
            state: StageState::Failed,
            code: code.into(),
            message: message.into(),
            next: Some(next.into()),
        }
    }

    fn not_testable(code: &str, message: impl Into<String>, next: &str) -> Self {
        Self {
            state: StageState::NotTestable,
            ..Self::failed(code, message, next)
        }
    }
}

/// Why a folder gave no evidence, as the user may know it. The agent route
/// says only that it gave none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexCause {
    /// Nothing was indexed, and no work on it waits.
    Missing,
    /// Work on its index waits or runs.
    Pending,
}

/// One test.
pub struct Test<'a> {
    pub client: Client,
    pub project: Option<&'a Path>,
    /// The verified address of the running service. `None` when it runs and has
    /// none, and an error when it does not run.
    pub service: Result<Option<String>, Ended>,
    /// Asked only for a folder that the agent route itself named as one
    /// without evidence. It chooses words and never the result of a stage.
    pub cause: &'a dyn Fn(IndexId) -> Option<IndexCause>,
    /// The end of the whole test. The caller sets it before it looks for the
    /// service, so its own questions count too.
    pub deadline: Instant,
}

impl ClientSettings {
    /// Only a client whose settings AIRK does not know is refused. Every other
    /// outcome is a report.
    pub fn check(&self, test: Test<'_>) -> Result<ConnectionReport, SetupRefusal> {
        self.check_while(test, Cancellation::default())
    }

    pub fn check_while(
        &self,
        test: Test<'_>,
        cancellation: Cancellation,
    ) -> Result<ConnectionReport, SetupRefusal> {
        let file = self.file(test.client, test.project)?;
        let mut check = Check::new(&file, test.project, test.deadline, cancellation);
        let ended = check.run(&file, test.service, test.cause).err();
        Ok(check.finish(ended))
    }

    /// One observation per known client. A foreign address is never returned.
    pub fn status(&self, endpoint: &str) -> Vec<ClientStatus> {
        Client::ALL
            .into_iter()
            .map(|client| {
                let mut status = ClientStatus {
                    client,
                    file: None,
                    chosen_by: None,
                    in_settings_file: false,
                    configured_scope: None,
                    default: None,
                    issue: None,
                };
                let file = match self.file(client, None) {
                    Ok(file) => file,
                    Err(refused) => {
                        status.issue = Some(refused.code);
                        return status;
                    }
                };
                let mut check = Check::new(&file, None, Instant::now(), Cancellation::default());
                status.issue = check.way(&file, endpoint).err().map(|fault| fault.code);
                status.file = Some(check.report.file);
                status.chosen_by = Some(file.chosen_by);
                status.in_settings_file = check.report.server_key.is_some();
                status.configured_scope = check.report.configured_scope;
                status
            })
            .collect()
    }
}

struct Check {
    report: ConnectionReport,
    deadline: Instant,
    cancellation: Cancellation,
    /// The project folder as an argument, for the commands in the texts.
    place: String,
}

impl Check {
    fn new(
        file: &SettingsFile,
        project: Option<&Path>,
        deadline: Instant,
        cancellation: Cancellation,
    ) -> Self {
        Self {
            deadline,
            cancellation,
            place: match project {
                Some(folder) => format!(" --project-folder \"{}\"", folder.display()),
                None => String::new(),
            },
            report: ConnectionReport {
                client: file.client,
                scope: file.scope(),
                file: file.path.display().to_string(),
                server_key: None,
                url: None,
                configured_scope: None,
                location: None,
                tools: None,
                verified: false,
                stages: Vec::new(),
                citation: None,
                note: NOT_OBSERVED.into(),
            },
        }
    }
}

/// AIRK's entry, as the client sends it.
struct Way {
    port: u16,
    scope: Option<String>,
    /// The setting of the client that hides a tool of this test.
    hidden_by: Option<&'static str>,
}

#[derive(Deserialize)]
struct Answer {
    status: ReadStatus,
    result: EvidenceResult,
}

impl Check {
    fn run(
        &mut self,
        file: &SettingsFile,
        service: Result<Option<String>, Ended>,
        cause: &dyn Fn(IndexId) -> Option<IndexCause>,
    ) -> Result<(), Ended> {
        let expected = service?;
        self.pass("service_running", "AIRK is running.", None);
        if Instant::now() >= self.deadline {
            return Err(self.unanswered(Fault::Deadline));
        }
        let expected = expected.ok_or_else(|| {
            Ended::failed(
                "endpoint_unanswered",
                "AIRK runs, but it has no address for agents now.",
                "Read why with: airk service logs",
            )
        })?;
        let way = self.way(file, &expected)?;
        let mut session = Session::open(
            way.port,
            way.scope.as_deref(),
            self.deadline,
            self.cancellation.clone(),
        )
        .map_err(|fault| self.unanswered(fault))?;
        let tools = session.tools().map_err(|fault| self.unanswered(fault))?;
        self.report.tools = u32::try_from(tools.len()).ok();
        let label = self.report.client.label();
        if ![OVERVIEW, READ]
            .iter()
            .all(|tool| tools.iter().any(|name| name == tool))
        {
            session.close();
            return Err(Ended::failed(
                "endpoint_tools_missing",
                format!("This AIRK does not offer {OVERVIEW} and {READ} to {label}."),
                "Start AIRK again with: airk service restart",
            ));
        }
        self.pass(
            "endpoint_matched",
            format!("The entry in the settings of {label} leads to this AIRK."),
            None,
        );
        let ended = self.evidence(&mut session, &way, cause);
        session.close();
        ended
    }

    fn pass(&mut self, code: &str, message: impl Into<String>, next: Option<String>) {
        self.report.stages.push(StageReport {
            stage: Stage::ALL[self.report.stages.len()],
            state: StageState::Passed,
            code: code.into(),
            message: message.into(),
            next,
        });
    }

    fn finish(mut self, ended: Option<Ended>) -> ConnectionReport {
        let stages = &mut self.report.stages;
        if let Some(ended) = ended {
            stages.push(StageReport {
                stage: Stage::ALL[stages.len()],
                state: ended.state,
                code: ended.code,
                message: ended.message,
                next: ended.next,
            });
        }
        self.report.verified = stages.len() == Stage::ALL.len()
            && stages.iter().all(|stage| stage.state == StageState::Passed);
        for stage in &Stage::ALL[stages.len()..] {
            stages.push(StageReport {
                stage: *stage,
                state: StageState::Skipped,
                code: "not_reached".into(),
                message: "Not tested, because an earlier stage did not pass.".into(),
                next: None,
            });
        }
        self.report
    }

    fn connect(&self) -> String {
        format!(
            "airk mcp connect {}{} --in NAME",
            self.report.client.id(),
            self.place
        )
    }

    fn disconnect(&self) -> String {
        format!(
            "airk mcp disconnect {}{}",
            self.report.client.id(),
            self.place
        )
    }

    fn reconnect(&self) -> String {
        format!("Write the entry again: {}", self.connect())
    }

    /// The entry, compared with the service's address. Nothing is sent.
    fn way(&mut self, file: &SettingsFile, expected: &str) -> Result<Way, Ended> {
        let agent = super::setup::agent(file.client);
        let label = file.client.label();
        let shown = file.path.display();
        let unreadable = |message: String| {
            Ended::failed(
                "client_file_unreadable",
                message,
                "Correct the settings file, then test again.",
            )
        };
        let source = file.read().map_err(|refusal| unreadable(refusal.message))?;
        let source = source.filter(|text| !text.trim().is_empty());
        let rows = match &source {
            None => Vec::new(),
            Some(text) => recognize::declarations(Parser::of(agent), text).map_err(|reason| {
                unreadable(format!(
                    "AIRK cannot use the settings file {shown}: {reason}"
                ))
            })?,
        };
        let own: Vec<_> = ours(agent, file.scope(), &rows)
            .into_iter()
            .filter(|row| row.container == [agent.container()])
            .collect();
        let entry = match &own[..] {
            [entry] => entry,
            [] => {
                return Err(Ended::failed(
                    "client_entry_missing",
                    format!("{label} has no AIRK entry in {shown}."),
                    &format!("Add it: {}", self.connect()),
                ));
            }
            several => {
                return Err(Ended::failed(
                    "client_entry_ambiguous",
                    format!("{shown} has {} AIRK entries.", several.len()),
                    &format!(
                        "Remove all of them with {}, then connect again.",
                        self.disconnect()
                    ),
                ));
            }
        };
        self.report.server_key = Some(entry.server_key.clone());
        if disabled(&entry.fields) {
            return Err(Ended::failed(
                "client_entry_disabled",
                format!("The entry {} is turned off in {shown}.", entry.server_key),
                &format!("Turn it on in {label}, then test again."),
            ));
        }
        let reconnect = self.reconnect();
        let outdated = |what: &str| {
            Ended::failed(
                "client_entry_outdated",
                format!("The entry {} in {shown} {what}.", entry.server_key),
                &reconnect,
            )
        };
        let url = match seen(agent, file.scope(), entry) {
            Some(Recognized::Https { url, stale, .. }) if stale.is_empty() => url,
            _ => return Err(outdated("has the form of an earlier AIRK")),
        };
        if recognize::legacy_url(&url) {
            return Err(outdated("has the address of an earlier AIRK"));
        }
        let scope = match scopes(agent, entry)[..] {
            [] => None,
            [scope] => match scope.as_str().filter(|scope| sendable(scope)) {
                Some(scope) => Some(scope.to_owned()),
                None => return Err(outdated("names no valid default search location")),
            },
            _ => return Err(outdated("names its default search location twice")),
        };
        self.report.url = Some(url.clone());
        self.report.configured_scope = scope.clone();
        if url != expected {
            return Err(Ended::failed(
                "endpoint_mismatch",
                format!(
                    "The entry leads to {url}, but this AIRK is at {expected}. Nothing was sent there."
                ),
                &reconnect,
            ));
        }
        let port = url
            .strip_prefix("http://127.0.0.1:")
            .and_then(|rest| rest.strip_suffix("/mcp"))
            .and_then(|port| port.parse().ok())
            .ok_or_else(|| outdated("has no valid address"))?;
        Ok(Way {
            port,
            scope,
            hidden_by: hidden_by(agent, &entry.fields),
        })
    }

    fn unanswered(&self, fault: Fault) -> Ended {
        let address = self.report.url.as_deref().unwrap_or_default();
        let check = "Check AIRK with: airk service status";
        match fault {
            Fault::Foreign => Ended::failed(
                "endpoint_foreign",
                format!(
                    "A program of another account answers at {address}. Nothing was sent there."
                ),
                check,
            ),
            Fault::NotAirk => Ended::failed(
                "endpoint_foreign",
                format!("Something that is not this AIRK answers at {address}."),
                check,
            ),
            Fault::Silent => Ended::failed(
                "endpoint_unanswered",
                format!("Nothing useful answers at {address}."),
                check,
            ),
            Fault::Deadline => Ended::failed(
                "endpoint_unanswered",
                format!(
                    "{} did not answer in the time of this test.",
                    self.report
                        .url
                        .as_deref()
                        .unwrap_or("AIRK's agent endpoint")
                ),
                check,
            ),
        }
    }

    fn evidence(
        &mut self,
        session: &mut Session,
        way: &Way,
        cause: &dyn Fn(IndexId) -> Option<IndexCause>,
    ) -> Result<(), Ended> {
        const AGAIN: &str = "Test again. If it stays, look at: airk service logs";
        let broken = |fault: Fault| {
            Ended::not_testable(
                "read_failed",
                match fault {
                    Fault::Deadline => "The time of this test ended before AIRK had answered.",
                    _ => "AIRK stopped answering.",
                },
                AGAIN,
            )
        };
        if let Some(setting) = way.hidden_by {
            let label = self.report.client.label();
            return Err(Ended::not_testable(
                "client_hides_tools",
                format!(
                    "The setting {setting} of the entry does not let {label} use {OVERVIEW} and {READ}. This test needs both."
                ),
                &format!("Allow both tools in {setting}, then test again."),
            ));
        }
        if way.scope.is_none() {
            return Err(Ended::not_testable(
                "default_not_set",
                "The entry names no default search location. The client then uses the default of its working folder, which this test does not know.",
                &self.reconnect(),
            ));
        }
        let mut overview = session
            .call(OVERVIEW, json!({"brief": true}))
            .map_err(broken)?;
        if overview
            .as_ref()
            .is_err_and(|error| error["code"] == EvidenceRefused::BriefScopeTooLarge.code())
        {
            overview = session.call(OVERVIEW, json!({})).map_err(broken)?;
        }
        let answer = match overview {
            Ok(content) => serde_json::from_value::<Answer>(content).ok(),
            Err(error) if error["code"] == EvidenceRefused::ScopedReadUnavailable.code() => {
                return Err(Ended::failed(
                    "default_unavailable",
                    "Agents may not read the default search location of this entry, or it no longer exists.",
                    "In Admin, check \"Default search location\" and \"Available to AI agents\".",
                ));
            }
            Err(error) if error["code"] == WORKER_START_EXHAUSTED => {
                self.pass("default_available", AVAILABLE, None);
                return Err(unreadable_index());
            }
            Err(error) => {
                return Err(Ended::not_testable(
                    "read_failed",
                    format!("AIRK could not read now{}.", code_of(&error)),
                    AGAIN,
                ));
            }
        };
        let Some(Answer {
            status,
            result: EvidenceResult::Overview(profile),
        }) = answer
        else {
            return Err(Ended::not_testable(
                "read_failed",
                "AIRK's answer has a form that this command does not know.",
                "Update AIRK, so that its command and its service have the same version.",
            ));
        };
        self.access(&status);
        self.index(&status, cause)?;
        let mut citations: Vec<_> = profile
            .claims
            .iter()
            .flat_map(|claim| &claim.citations)
            .collect();
        // Lines prove more than a place in a document.
        citations.sort_by_key(|citation| lines(&citation.location).is_none());
        self.retrieval(session, &status, citations)
    }

    fn access(&mut self, status: &ReadStatus) {
        let folders = status.members.len() + unread(status).count();
        self.report.location = status
            .scope
            .split_once(':')
            .and_then(|(kind, name)| {
                let kind = match kind {
                    "folder" => LocationKind::Folder,
                    "group" => LocationKind::Group,
                    _ => return None,
                };
                Some((kind, name.to_owned()))
            })
            .map(|(kind, name)| TestedLocation {
                kind,
                name,
                folders: u32::try_from(folders).unwrap_or(u32::MAX),
            });
        if status.coverage_gaps.contains(&CoverageGap::Restricted {}) {
            self.pass(
                "default_partial",
                "Agents may read a part of the default search location.",
                Some("If they need more, check \"Available to AI agents\" in Admin.".into()),
            );
        } else {
            self.pass("default_available", AVAILABLE, None);
        }
    }

    fn index(
        &mut self,
        status: &ReadStatus,
        cause: &dyn Fn(IndexId) -> Option<IndexCause>,
    ) -> Result<(), Ended> {
        const LOOK: &str = "Look at the index with: airk index status --in NAME";
        let without: Vec<_> = unread(status).collect();
        if status.members.is_empty() {
            let causes: Vec<_> = without.iter().map(|id| cause(*id)).collect();
            return Err(if causes.contains(&Some(IndexCause::Pending)) {
                Ended::failed(
                    "index_pending",
                    "The index is not ready yet.",
                    "Wait until it is ready, then test again. See: airk job list",
                )
            } else if !causes.is_empty()
                && causes
                    .iter()
                    .all(|cause| *cause == Some(IndexCause::Missing))
            {
                Ended::failed(
                    "index_missing",
                    "The default search location has no index.",
                    "Make one with: airk index refresh --in NAME",
                )
            } else {
                unreadable_index()
            });
        }
        let folders = status.members.len() + without.len();
        // Some(true): files are left out. Some(false): that is not known.
        let left_out = status
            .coverage_gaps
            .iter()
            .filter_map(|gap| match gap {
                CoverageGap::UnsupportedFormat { files, .. }
                | CoverageGap::FilesInUse { files, .. }
                | CoverageGap::GeneratedFiles { files, .. } => Some(files.is_some()),
                CoverageGap::SkippedLinks { links, .. } => Some(links.is_some()),
                CoverageGap::LeftOutForSize { .. }
                | CoverageGap::ScanIncomplete { .. }
                | CoverageGap::ExtractionFailed { .. }
                | CoverageGap::RepositoryUncertain { .. } => Some(true),
                _ => None,
            })
            .max();
        match (left_out, status.index_freshness) {
            _ if !without.is_empty() => self.pass(
                "index_partial",
                format!(
                    "{} of {folders} folders have an index that AIRK can read.",
                    status.members.len()
                ),
                Some(LOOK.into()),
            ),
            (Some(known), _) => self.pass(
                "index_partial",
                if known {
                    "Some files are not in the index."
                } else {
                    "The index may leave out some files."
                },
                Some(LOOK.into()),
            ),
            (None, Some(IndexFreshness::Current)) => self.pass(
                "index_ready",
                "AIRK knows of no change since the index was made.",
                None,
            ),
            (None, Some(IndexFreshness::Refreshing)) => self.pass(
                "index_outdated",
                "Files have changed, and AIRK is updating the index now.",
                Some(LOOK.into()),
            ),
            (None, Some(IndexFreshness::ChangesDetected)) => self.pass(
                "index_outdated",
                "Files have changed since the index was made.",
                Some("Update it with: airk index refresh --in NAME".into()),
            ),
            (None, Some(IndexFreshness::Unknown) | None) => self.pass(
                "index_unverified",
                "AIRK does not know whether files have changed since the index was made.",
                Some("Update it with: airk index refresh --in NAME".into()),
            ),
        }
        Ok(())
    }

    fn retrieval(
        &mut self,
        session: &mut Session,
        status: &ReadStatus,
        citations: Vec<&EvidenceCitation>,
    ) -> Result<(), Ended> {
        const AGAIN: &str =
            "Test again. If it stays, make the index again with: airk index rebuild --in NAME";
        let mut tried = Vec::new();
        let mut last = None;
        for citation in citations {
            let root = (citation.at.index_id, citation.at.source_root_id);
            if tried.contains(&root) || tried.len() == MAX_CITATIONS {
                continue;
            }
            let Some(member) = status
                .members
                .iter()
                .find(|member| member.index_id == citation.at.index_id)
            else {
                continue;
            };
            let Some(mut arguments) = place(&citation.location) else {
                continue;
            };
            tried.push(root);
            // The name decides between equal paths of several folders.
            let path = if status.members.len() + unread(status).count() == 1 {
                citation.at.path.clone()
            } else {
                format!("{}:{}", member.name, citation.at.path)
            };
            arguments.insert("path".into(), path.into());
            let read = match session.call(READ, arguments.into()) {
                Ok(Ok(content)) => serde_json::from_value::<Answer>(content).ok(),
                Ok(Err(error)) => {
                    last = Some(Ended::failed(
                        "read_failed",
                        format!(
                            "AIRK could not open a place that it cited{}.",
                            code_of(&error)
                        ),
                        AGAIN,
                    ));
                    continue;
                }
                Err(fault) => {
                    let message = match fault {
                        Fault::Deadline => "The time of this test ended while AIRK read.",
                        _ => "AIRK stopped answering while it read.",
                    };
                    return Err(Ended::failed("read_failed", message, AGAIN));
                }
            };
            // The publication that the overview named, and no later one.
            if citation.revision == member.revision
                && let Some(lines) = read.and_then(|read| opened(&read.result, citation))
            {
                match lines {
                    Some(_) => self.pass(
                        "citation_read",
                        "AIRK opened a place that it had cited, and found the same text.",
                        None,
                    ),
                    None => self.pass(
                        "citation_located",
                        "AIRK opened a place with this path in the index that the overview named.",
                        None,
                    ),
                }
                self.report.citation = Some(OpenedCitation {
                    path: citation.at.path.clone(),
                    lines,
                });
                return Ok(());
            }
            last = Some(Ended::failed(
                "citation_failed",
                "A place that AIRK cited did not open again as the same text of the same index.",
                "The index may have changed during the test. Test again.",
            ));
        }
        Err(last.unwrap_or_else(|| {
            Ended::not_testable(
                "no_citation",
                "The overview of this location cites no place that the test can open. This does not mean that something is wrong.",
                "Ask your agent about a file that you know.",
            )
        }))
    }
}

const AVAILABLE: &str = "Agents may read the default search location.";

fn unreadable_index() -> Ended {
    Ended::failed(
        "index_unreadable",
        "AIRK gave no evidence from the index of the default search location.",
        "Look at the index with: airk index status --in NAME",
    )
}

/// The code of a refusal of this AIRK, if it has the form of one.
fn code_of(error: &Value) -> String {
    match error["code"].as_str() {
        Some(code)
            if code.len() <= 64
                && !code.is_empty()
                && code
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte == b'_') =>
        {
            format!(" ({code})")
        }
        _ => String::new(),
    }
}

/// The documented setting of this client that keeps a tool of this test from
/// it. A list that is no list of names lets nothing through. A setting that
/// AIRK does not know is no reason: the report never speaks for the client.
fn hidden_by(agent: Agent, fields: &Map<String, Value>) -> Option<&'static str> {
    let names = |setting: &str| -> Option<Option<Vec<&str>>> {
        let list = fields.get(setting)?.as_array();
        Some(list.and_then(|list| list.iter().map(Value::as_str).collect()))
    };
    let every = |setting: &str, all: Option<&str>| {
        names(setting).is_none_or(|names| {
            names.is_some_and(|names| {
                all.is_some_and(|all| names.contains(&all))
                    || (names.contains(&OVERVIEW) && names.contains(&READ))
            })
        })
    };
    let none = |setting: &str| {
        names(setting).is_none_or(|names| {
            names.is_some_and(|names| !names.contains(&OVERVIEW) && !names.contains(&READ))
        })
    };
    let (allowed, denied) = match agent {
        Agent::Codex => ("enabled_tools", "disabled_tools"),
        Agent::Antigravity => ("enabledTools", "disabledTools"),
        // Without this list, the Copilot CLI offers no tool.
        Agent::CopilotCli => {
            let offered = fields.contains_key("tools") && every("tools", Some("*"));
            return (!offered).then_some("tools");
        }
        _ => return None,
    };
    if !every(allowed, None) {
        Some(allowed)
    } else if !none(denied) {
        Some(denied)
    } else {
        None
    }
}

/// Every value that the entry gives for the scope header.
fn scopes(agent: Agent, entry: &Declaration) -> Vec<&Value> {
    entry
        .fields
        .get(recognize::header_table(agent))
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(name, _)| name.eq_ignore_ascii_case(SCOPE))
        .map(|(_, value)| value)
        .collect()
}

/// A value that the service accepts, so that it cannot add a header line.
fn sendable(scope: &str) -> bool {
    !scope.is_empty()
        && scope.len() <= MAX_SCOPE_BYTES
        && scope.trim() == scope
        && !scope.chars().any(char::is_control)
}

fn unread(status: &ReadStatus) -> impl Iterator<Item = IndexId> + '_ {
    status.coverage_gaps.iter().filter_map(|gap| match gap {
        CoverageGap::MemberUnavailable { index_id, .. } => Some(*index_id),
        _ => None,
    })
}

/// The place in the arguments of `read_source`.
fn place(location: &DocumentLocation) -> Option<Map<String, Value>> {
    let arguments = match location {
        DocumentLocation::Lines { start, end } => (LineSpan {
            start: *start,
            end: *end,
        })
        .validate()
        .then(|| json!({"lines": format!("{start}:{end}")}))?,
        DocumentLocation::Block { number } => json!({"block": number}),
        DocumentLocation::Slide { number } => json!({"slide": number}),
        DocumentLocation::TableRow { table, row } => json!({"table": table, "row": row}),
        DocumentLocation::WorksheetRow { sheet, row } => json!({"sheet": sheet, "row": row}),
        DocumentLocation::Mapped { .. } => return None,
    };
    match arguments {
        Value::Object(arguments) => Some(arguments),
        _ => None,
    }
}

fn lines(location: &DocumentLocation) -> Option<LineRange> {
    match location {
        DocumentLocation::Lines { start, end } => Some(LineRange {
            start: *start as u64,
            end: *end as u64,
        }),
        _ => None,
    }
}

/// What the read returned of the cited place, with text, at the cited state.
/// Code gives the lines that came back: a long passage may end earlier, at the
/// byte limit of a reply. A document reply names no source root and no hash of
/// its text, so it proves only the path and the place in that index.
fn opened(result: &EvidenceResult, cited: &EvidenceCitation) -> Option<Option<LineRange>> {
    let EvidenceResult::Read(output) = result else {
        return None;
    };
    match output.as_ref() {
        ReadOutput::Code(read) => {
            let asked = lines(&cited.location)?;
            let came = LineRange {
                start: read.lines.start as u64,
                end: read.lines.end as u64,
            };
            (read.citation.at == cited.at
                && read.citation.revision == cited.revision
                && read.citation.content_hash == cited.content_hash
                && came.start == asked.start
                && (came.start..=asked.end).contains(&came.end)
                && !read.text.is_empty())
            .then_some(Some(came))
        }
        ReadOutput::Document(read) => (read.revision == cited.revision
            && read.path == cited.at.path
            && matches!(read.outcome, DocumentOutcome::Found)
            && read
                .locations
                .iter()
                .any(|part| part.location == cited.location && !part.text.is_empty()))
        .then_some(None),
        ReadOutput::Outline(_) => None,
    }
}

#[cfg(test)]
mod tests;
