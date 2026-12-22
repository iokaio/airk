// SPDX-License-Identifier: Apache-2.0
//! Connect and disconnect: one reviewed change of AIRK's own entry in one
//! settings file of a client.
//!
//! [`ClientSettings::preview`] reads the file and shows the change. It writes
//! nothing. [`ClientSettings::apply`] reads the file again inside the writer
//! and makes the change in the text that is there now, so every other change
//! since the review is kept. It refuses when AIRK's entry, the place, the
//! default search location or the outcome differs from the review.
//!
//! [`write`] is the only way from here to the settings file.
use super::{
    Agent, EditFailure, EditFailureKind, Scope, Target,
    edit::{self, SCOPE},
    io,
    locations::{Platform, UserEnv, user_file, user_locations},
    outside,
    recognize::{self, Declaration, Parser, Recognized},
    toml,
};
use airk_core::{
    agent_clients::setup::{
        Client, ClientAction, ClientChange, ClientConfig, ClientResult, ClientReview,
        DefaultLocation, EntryChange, FileChosenBy, NOT_OBSERVED, OtherEntry, SetupRefusal,
        SetupWarning,
    },
    identity::{Sha256Digest, framed_digest},
};
use serde_json::{Map, Value, json};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
};

/// The key of a new entry. An entry that AIRK finds keeps its own key.
const SERVER_KEY: &str = "airk";
const REVIEW_LASTS_MS: u64 = 60 * 60 * 1000;
const REVIEW_PREFIX: &str = "mcp_";
/// Stands for the value of a field that AIRK does not write.
const NOT_SHOWN: &str = "(not shown)";

fn refused(code: &str, message: impl Into<String>) -> SetupRefusal {
    SetupRefusal::new(code, message)
}

/// How this client is called in the reports about settings files.
pub fn agent(client: Client) -> Agent {
    match client {
        Client::Codex => Agent::Codex,
        Client::Claude => Agent::Claude,
        Client::Vscode => Agent::Copilot,
        Client::Copilot => Agent::CopilotCli,
        Client::Grok => Agent::Grok,
        Client::Antigravity => Agent::Antigravity,
    }
}

/// What a connect writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connection {
    pub url: String,
    pub default: DefaultLocation,
}

/// One requested change. Only the CLI can name a project folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub client: Client,
    /// The explicit project folder after the caller resolved it.
    pub project: Option<PathBuf>,
    /// `None` disconnects.
    pub connect: Option<Connection>,
}

impl Request {
    fn action(&self) -> ClientAction {
        if self.connect.is_some() {
            ClientAction::Connect
        } else {
            ClientAction::Disconnect
        }
    }
}

/// One known settings file of a client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsFile {
    pub client: Client,
    pub path: PathBuf,
    pub chosen_by: FileChosenBy,
    project: Option<PathBuf>,
}

impl SettingsFile {
    pub fn scope(&self) -> Scope {
        if self.project.is_some() {
            Scope::Project
        } else {
            Scope::User
        }
    }

    fn agent(&self) -> Agent {
        agent(self.client)
    }

    fn shown(&self) -> String {
        self.path.display().to_string()
    }

    /// The present text, read without following a link; `None` when the file
    /// is absent.
    pub fn read(&self) -> Result<Option<String>, SetupRefusal> {
        io::read(&self.path).map_err(|reason| self.unreadable(&reason))
    }

    /// Nothing is read or changed while a file of another change stands beside
    /// the settings.
    fn require_no_other_change(&self) -> Result<(), SetupRefusal> {
        io::require_no_other_change(&self.path).map_err(|failure| self.not_edited(&failure))
    }

    fn not_edited(&self, failure: &EditFailure) -> SetupRefusal {
        let message = failure.to_string();
        match failure.kind {
            EditFailureKind::Refused => refused("client_edit_refused", message),
            EditFailureKind::Unfinished => refused("client_change_unfinished", message),
            EditFailureKind::Changed => refused("client_file_changed", message).retryable(),
            EditFailureKind::OutcomeUnknown => refused(SetupRefusal::OUTCOME_UNKNOWN, message),
        }
    }

    /// `reason` never quotes the file: a parser may name only a position or
    /// one of its own codes.
    fn unreadable(&self, reason: &str) -> SetupRefusal {
        refused(
            "client_file_unreadable",
            format!(
                "AIRK cannot use the settings file {}: {reason}",
                self.path.display()
            ),
        )
    }

    /// What the writer would refuse for certain, so that a review never offers it.
    fn require_writable(&self, exists: bool) -> Result<(), SetupRefusal> {
        if exists {
            return io::preflight_edit(&self.path).map_err(|failure| self.not_edited(&failure));
        }
        let Some(folder) = self.path.parent().filter(|_| self.project.is_none()) else {
            return Ok(());
        };
        match io::has_folder(&self.path) {
            Ok(true) => Ok(()),
            Ok(false) => Err(refused(
                "client_folder_missing",
                format!(
                    "The folder {} does not exist. Start {} once, so that it makes its own folder.",
                    folder.display(),
                    self.client.label()
                ),
            )),
            Err(reason) => Err(self.unreadable(&reason)),
        }
    }
}

/// The settings files of the account that runs this program.
#[derive(Clone, Debug)]
pub struct ClientSettings {
    platform: Platform,
    env: UserEnv,
}

impl ClientSettings {
    pub fn of_process() -> Self {
        Self::new(UserEnv::of_process())
    }

    pub fn new(env: UserEnv) -> Self {
        Self {
            platform: Platform::host(),
            env,
        }
    }

    /// The file that this client reads.
    pub fn file(
        &self,
        client: Client,
        project: Option<&Path>,
    ) -> Result<SettingsFile, SetupRefusal> {
        if let Some(root) = project {
            let parts: &[&str] = match client {
                Client::Codex => &[".codex", "config.toml"],
                Client::Claude => &[".mcp.json"],
                Client::Vscode => &[".vscode", "mcp.json"],
                Client::Copilot | Client::Grok | Client::Antigravity => {
                    return Err(refused(
                        "client_project_unsupported",
                        format!(
                            "AIRK knows no project settings file for {}. Leave out --project-folder.",
                            client.label()
                        ),
                    ));
                }
            };
            return Ok(SettingsFile {
                client,
                path: parts
                    .iter()
                    .fold(root.to_owned(), |path, part| path.join(part)),
                chosen_by: FileChosenBy::ProjectFolder,
                project: Some(root.to_owned()),
            });
        }
        let (path, chosen_by) = user_file(self.platform, &self.env, client).map_err(|problem| {
            refused(
                "client_settings_unavailable",
                format!(
                    "AIRK cannot tell where {} keeps its settings: {problem}.",
                    client.label()
                ),
            )
        })?;
        Ok(SettingsFile {
            client,
            path: PathBuf::from(path),
            chosen_by,
            project: None,
        })
    }

    /// AIRK's entries in the client's other user files, such as VS Code
    /// profiles. A file that cannot be read is left out here; `airk mcp
    /// status` reports it.
    fn elsewhere(&self, file: &SettingsFile) -> Vec<OtherEntry> {
        if file.project.is_some() {
            return Vec::new();
        }
        let agent = file.agent();
        let (files, _) = io::expand_user_files(&user_locations(self.platform, &self.env));
        files
            .into_iter()
            .filter(|(known, path)| *known == agent && *path != file.path)
            .filter_map(|(_, path)| {
                let source = io::read_config(&path).ok().flatten()?;
                let rows = recognize::declarations(Parser::of(agent), &source).ok()?;
                Some((path, ours(agent, Scope::User, &rows)))
            })
            .flat_map(|(path, rows)| {
                let path = path.display().to_string();
                rows.into_iter().map(move |row| other(&path, &row))
            })
            .collect()
    }

    /// The exact text of a new entry and its place. Reads and writes nothing.
    pub fn config(
        &self,
        client: Client,
        project: Option<&Path>,
        url: &str,
        location: Option<&str>,
    ) -> Result<ClientConfig, SetupRefusal> {
        let file = self.file(client, project)?;
        let agent = file.agent();
        let text = edit::connect_scoped(agent, file.scope(), None, SERVER_KEY, url, location)
            .map_err(|reason| refused("client_entry_unsupported", reason))?;
        Ok(ClientConfig {
            client,
            scope: file.scope(),
            file: file.shown(),
            chosen_by: file.chosen_by,
            format: if Parser::of(agent) == Parser::Codex {
                "toml".into()
            } else {
                "json".into()
            },
            text,
            command: vendor_command(client, file.scope(), url, location),
            note: NOT_OBSERVED.into(),
        })
    }

    /// Show the change. Does not change the settings.
    pub fn preview(
        &self,
        request: &Request,
        now_unix_ms: u64,
    ) -> Result<ClientReview, SetupRefusal> {
        self.preview_at(request, now_unix_ms, None)
    }

    /// A browser review binds the whole present file and exposes only AIRK's entry.
    pub fn preview_for_browser(
        &self,
        request: &Request,
        now_unix_ms: u64,
        endpoint: &str,
    ) -> Result<ClientReview, SetupRefusal> {
        self.preview_at(request, now_unix_ms, Some(endpoint))
    }

    fn preview_at(
        &self,
        request: &Request,
        now_unix_ms: u64,
        endpoint: Option<&str>,
    ) -> Result<ClientReview, SetupRefusal> {
        let file = self.file(request.client, request.project.as_deref())?;
        file.require_no_other_change()?;
        let source = file.read()?;
        let plan = Plan::new(&file, request, source.as_deref())?;
        if plan.change != EntryChange::None {
            file.require_writable(source.is_some())?;
        }
        let expires_at_unix_ms = now_unix_ms.saturating_add(REVIEW_LASTS_MS);
        let change = self.shown(&file, request, source.is_some(), &plan, endpoint.is_none());
        let digest = identity(
            &change,
            &plan,
            expires_at_unix_ms,
            endpoint,
            source.as_deref(),
        )?;
        Ok(ClientReview {
            request_id: format!("{REVIEW_PREFIX}{expires_at_unix_ms:016x}{digest}"),
            expires_at_unix_ms,
            change,
        })
    }

    /// Make the change that `request_id` approved, and no other.
    pub fn apply(
        &self,
        request: &Request,
        request_id: &str,
        now_unix_ms: u64,
    ) -> Result<ClientResult, SetupRefusal> {
        self.apply_at(request, request_id, now_unix_ms, None, &|| true)
    }

    pub fn apply_for_browser(
        &self,
        request: &Request,
        request_id: &str,
        now_unix_ms: u64,
        endpoint: &str,
        allowed: &dyn Fn() -> bool,
    ) -> Result<ClientResult, SetupRefusal> {
        self.apply_at(request, request_id, now_unix_ms, Some(endpoint), allowed)
    }

    fn apply_at(
        &self,
        request: &Request,
        request_id: &str,
        now_unix_ms: u64,
        endpoint: Option<&str>,
        allowed: &dyn Fn() -> bool,
    ) -> Result<ClientResult, SetupRefusal> {
        let approved = Approval::parse(request_id)?;
        if now_unix_ms >= approved.expires_at_unix_ms {
            return Err(refused(
                "review_expired",
                "This review is too old. Nothing was changed. Review it again.",
            ));
        }
        let file = self.file(request.client, request.project.as_deref())?;
        file.require_no_other_change()?;
        let review = |source: Option<&str>| -> Result<(ClientChange, Plan), SetupRefusal> {
            let plan = Plan::new(&file, request, source)?;
            let change = self.shown(&file, request, source.is_some(), &plan, endpoint.is_none());
            if identity(
                &change,
                &plan,
                approved.expires_at_unix_ms,
                endpoint,
                source,
            )?
            .to_string()
                != approved.digest
            {
                return Err(refused(
                    "review_changed",
                    "Something is different from this review. Nothing was changed. Review it again.",
                ));
            }
            Ok((change, plan))
        };
        let source = file.read()?;
        let (change, plan) = review(source.as_deref())?;
        if plan.change != EntryChange::None {
            file.require_writable(source.is_some())?;
            write(&file, request.action(), allowed, |present| {
                review(present).map(|(_, plan)| plan.text)
            })?;
        }
        Ok(ClientResult {
            changed: change.change != EntryChange::None,
            change,
            note: NOT_OBSERVED.into(),
        })
    }

    fn shown(
        &self,
        file: &SettingsFile,
        request: &Request,
        file_exists: bool,
        plan: &Plan,
        include_other_entries: bool,
    ) -> ClientChange {
        let agent = file.agent();
        let shown_file = file.shown();
        let connect = request.connect.as_ref();
        let mut warnings = Vec::new();
        if connect.is_some_and(|wanted| wanted.default.available < wanted.default.folders) {
            warnings.push(SetupWarning::DefaultPartial);
        }
        if plan.after.iter().any(|row| disabled(&row.fields)) {
            warnings.push(SetupWarning::EntryDisabled);
        }
        let mut other_entries = Vec::new();
        if include_other_entries {
            other_entries.extend(plan.left.iter().map(|row| other(&shown_file, row)));
            other_entries.extend(self.elsewhere(file));
        }
        let key = match (&plan.after[..], &plan.before[..]) {
            ([only], _) | ([], [only]) => Some(only.server_key.clone()),
            _ => None,
        };
        ClientChange {
            action: request.action(),
            client: file.client,
            scope: file.scope(),
            project_folder: request
                .project
                .as_ref()
                .map(|path| path.display().to_string()),
            file: shown_file,
            file_exists,
            chosen_by: file.chosen_by,
            server_key: key,
            url: connect.map(|wanted| wanted.url.clone()),
            default: connect.map(|wanted| wanted.default.clone()),
            change: plan.change,
            before: text_of(agent, &plan.before),
            after: text_of(agent, &plan.after),
            warnings,
            other_entries,
        }
    }
}

/// Write one change of a settings file.
///
/// `edit` gets the present text and answers with the complete new text. Its
/// refusal is the outcome, and then nothing was written.
fn write(
    file: &SettingsFile,
    action: ClientAction,
    allowed: &dyn Fn() -> bool,
    edit: impl FnOnce(Option<&str>) -> Result<String, SetupRefusal>,
) -> Result<(), SetupRefusal> {
    let mut own = None;
    let ended = Cell::new(false);
    let outcome = io::edit_file_while(
        &file.path,
        file.project.as_deref(),
        action == ClientAction::Connect,
        &|| {
            ended.set(ended.get() || !allowed());
            !ended.get()
        },
        |source| {
            edit(source).map_err(|refusal| {
                let message = refusal.message.clone();
                own = Some(refusal);
                message
            })
        },
    );
    match (outcome, own) {
        (_, Some(refusal)) => Err(refusal),
        (Ok(_), None) => Ok(()),
        (Err(failure), None) if ended.get() && failure.kind == EditFailureKind::Refused => {
            Err(refused("admin_session_invalid", failure.to_string()))
        }
        (Err(failure), None) => Err(file.not_edited(&failure)),
    }
}

/// The complete effect on one text.
struct Plan {
    change: EntryChange,
    /// AIRK's entries that the change covers, as they are now.
    before: Vec<Declaration>,
    /// The same entries after it.
    after: Vec<Declaration>,
    /// AIRK's entries in this file that the change does not cover.
    left: Vec<Declaration>,
    text: String,
}

impl Plan {
    fn new(
        file: &SettingsFile,
        request: &Request,
        source: Option<&str>,
    ) -> Result<Self, SetupRefusal> {
        let agent = file.agent();
        let parser = Parser::of(agent);
        let text = source.unwrap_or_default();
        // A new or empty JSON file holds no object yet.
        let blank = parser != Parser::Codex && text.trim().is_empty();
        let rows = if blank {
            Vec::new()
        } else {
            recognize::declarations(parser, text).map_err(|reason| file.unreadable(&reason))?
        };
        let found = ours(agent, file.scope(), &rows);
        let top = |row: &Declaration| row.container == [agent.container()];
        let plan = match &request.connect {
            Some(wanted) => {
                let (own, left): (Vec<_>, Vec<_>) = found.into_iter().partition(top);
                Self::connect(file, wanted, source, &rows, own, left)?
            }
            None => {
                // The TOML editor changes only top-level tables.
                let (own, left): (Vec<_>, Vec<_>) = found
                    .into_iter()
                    .partition(|row| parser != Parser::Codex || top(row));
                Self::disconnect(file, text, own, left)?
            }
        };
        if plan.change != EntryChange::None && !blank {
            let rows = recognize::declarations(parser, &plan.text)
                .map_err(|reason| file.unreadable(&reason))?;
            let same = outside::is_unchanged(
                agent,
                file.scope(),
                (text, &plan.before),
                (&plan.text, &rows_at(&rows, &plan.before, &plan.after)),
            )
            .map_err(|reason| refused("client_entry_unsupported", reason))?;
            if !same {
                return Err(refused(
                    "client_edit_refused",
                    format!(
                        "AIRK cannot change only its own entry in {}. Nothing was changed.",
                        file.path.display()
                    ),
                ));
            }
        }
        Ok(plan)
    }

    fn connect(
        file: &SettingsFile,
        wanted: &Connection,
        source: Option<&str>,
        rows: &[Declaration],
        before: Vec<Declaration>,
        left: Vec<Declaration>,
    ) -> Result<Self, SetupRefusal> {
        let (agent, scope) = (file.agent(), file.scope());
        let location = &wanted.default;
        if location.available == 0 {
            return Err(refused(
                "default_unusable",
                format!(
                    "Agents may not read any folder of {:?}. Nothing was changed. Choose another default search location, or turn on \"Available to AI agents\" for a folder first.",
                    location.name
                ),
            ));
        }
        let key = match &before[..] {
            [] => {
                let foreign = rows.iter().any(|row| {
                    row.server_key == SERVER_KEY && row.container == [agent.container()]
                });
                if foreign {
                    return Err(refused(
                        "client_entry_foreign",
                        format!(
                            "The file {} has a server named {SERVER_KEY} that AIRK did not write. Rename or remove it first.",
                            file.path.display()
                        ),
                    ));
                }
                SERVER_KEY.to_owned()
            }
            [only] => only.server_key.clone(),
            several => {
                let keys: Vec<_> = several.iter().map(|row| row.server_key.as_str()).collect();
                return Err(refused(
                    "client_entry_ambiguous",
                    format!(
                        "The file {} has several AIRK entries: {}. Disconnect the client first; that removes all of them.",
                        file.path.display(),
                        keys.join(", ")
                    ),
                ));
            }
        };
        let unsupported = |reason| refused("client_entry_unsupported", reason);
        // A retired command entry has no field that the current form keeps.
        let retired = before
            .iter()
            .any(|row| matches!(seen(agent, scope, row), Some(Recognized::Stdio { .. })));
        let base = if retired {
            let target = target(agent, &key);
            Some(
                edit::remove(agent, scope, source.unwrap_or_default(), &target)
                    .map_err(unsupported)?,
            )
        } else {
            source.map(str::to_owned)
        };
        let text = edit::connect_scoped(
            agent,
            scope,
            base.as_deref(),
            &key,
            &wanted.url,
            Some(&location.id),
        )
        .map_err(unsupported)?;
        let after: Vec<_> = recognize::declarations(Parser::of(agent), &text)
            .map_err(|reason| file.unreadable(&reason))?
            .into_iter()
            .filter(|row| row.server_key == key && row.container == [agent.container()])
            .collect();
        let change = if source == Some(text.as_str()) {
            EntryChange::None
        } else if before.is_empty() {
            EntryChange::Add
        } else {
            EntryChange::Update
        };
        Ok(Self {
            change,
            before,
            after,
            left,
            text,
        })
    }

    fn disconnect(
        file: &SettingsFile,
        source: &str,
        before: Vec<Declaration>,
        left: Vec<Declaration>,
    ) -> Result<Self, SetupRefusal> {
        let mut text = source.to_owned();
        for row in &before {
            let target = Target {
                container_path: row.container.clone(),
                server_key: row.server_key.clone(),
            };
            text = edit::remove(file.agent(), file.scope(), &text, &target)
                .map_err(|reason| refused("client_entry_unsupported", reason))?;
        }
        Ok(Self {
            change: if before.is_empty() {
                EntryChange::None
            } else {
                EntryChange::Remove
            },
            before,
            after: Vec::new(),
            left,
            text,
        })
    }
}

fn target(agent: Agent, key: &str) -> Target {
    Target {
        container_path: vec![agent.container().into()],
        server_key: key.into(),
    }
}

pub(super) fn seen(agent: Agent, scope: Scope, row: &Declaration) -> Option<Recognized> {
    recognize::recognize(agent, scope, row, &[], cfg!(windows))
}

/// AIRK's entries. A project file counts only at the client's own container.
pub(super) fn ours(agent: Agent, scope: Scope, rows: &[Declaration]) -> Vec<Declaration> {
    rows.iter()
        .filter(|row| scope == Scope::User || row.container == [agent.container()])
        .filter(|row| seen(agent, scope, row).is_some())
        .cloned()
        .collect()
}

fn other(file: &str, row: &Declaration) -> OtherEntry {
    OtherEntry {
        file: file.into(),
        container_path: row.container.clone(),
        server_key: row.server_key.clone(),
    }
}

/// The entries of the change that the new text still has.
fn rows_at(
    rows: &[Declaration],
    before: &[Declaration],
    after: &[Declaration],
) -> Vec<Declaration> {
    let changed = |row: &&Declaration| {
        before
            .iter()
            .chain(after)
            .any(|known| known.container == row.container && known.server_key == row.server_key)
    };
    rows.iter().filter(changed).cloned().collect()
}

/// Turned off by the user in the client.
pub(super) fn disabled(fields: &Map<String, Value>) -> bool {
    fields.get("enabled") == Some(&Value::Bool(false))
        || fields.get("disabled") == Some(&Value::Bool(true))
}

/// The entries as text of the client's own format. The values of fields that
/// AIRK does not write stay hidden, because a user may keep a secret there.
/// So does any value that AIRK would not write in its own fields.
fn text_of(agent: Agent, rows: &[Declaration]) -> Option<String> {
    if rows.is_empty() {
        return None;
    }
    let parts: Vec<String> = rows
        .iter()
        .map(|row| {
            let fields = visible(agent, &row.fields);
            if Parser::of(agent) == Parser::Codex {
                toml::shown(&row.container, &row.server_key, &fields)
            } else {
                let entry = json!({ row.server_key.as_str(): fields });
                let nested = row
                    .container
                    .iter()
                    .rev()
                    .fold(entry, |inner, part| json!({ part.as_str(): inner }));
                format!("{nested:#}\n")
            }
        })
        .collect();
    Some(parts.join("\n"))
}

fn visible(agent: Agent, fields: &Map<String, Value>) -> Map<String, Value> {
    let shown = |name: &str, value: &Value| match (name, value) {
        ("type", Value::String(kind)) => matches!(kind.as_str(), "http" | "stdio" | "local"),
        ("url" | "serverUrl", Value::String(url)) => recognize::http_url(url),
        ("tools", tools) => *tools == json!(["*"]),
        ("tool_timeout_sec", value) => value.is_number(),
        ("enabled" | "disabled", value) => value.is_boolean(),
        ("command", Value::String(command)) => recognize::is_airk_program(command),
        _ => false,
    };
    let header = |name: &str, value: &Value| {
        name.eq_ignore_ascii_case(SCOPE) && value.as_str().is_some_and(edit::valid_scope)
    };
    let kept = |known: bool, value: &Value| {
        if known {
            value.clone()
        } else {
            NOT_SHOWN.into()
        }
    };
    fields
        .iter()
        .map(|(name, value)| {
            let value = match value {
                Value::Object(headers) if name == recognize::header_table(agent) => headers
                    .iter()
                    .map(|(name, value)| (name.clone(), kept(header(name, value), value)))
                    .collect::<Map<_, _>>()
                    .into(),
                _ => kept(shown(name, value), value),
            };
            (name.clone(), value)
        })
        .collect()
}

/// Everything that the user saw, and the complete entries behind it. The rest
/// of the file is not part of it: some clients rewrite their file all the time.
fn identity(
    change: &ClientChange,
    plan: &Plan,
    expires_at_unix_ms: u64,
    endpoint: Option<&str>,
    source: Option<&str>,
) -> Result<Sha256Digest, SetupRefusal> {
    let account = crate::endpoint::caller_identity().map_err(|error| {
        refused(
            "client_settings_unavailable",
            format!("Your account cannot be identified: {error:#}"),
        )
    })?;
    let complete = |rows: &[Declaration]| -> Vec<Value> {
        rows.iter()
            .map(|row| json!([row.container, row.server_key, row.fields]))
            .collect()
    };
    let bound = json!([
        change,
        account.to_string(),
        expires_at_unix_ms,
        complete(&plan.before),
        complete(&plan.after),
    ]);
    let bound = bound.to_string();
    if let Some(endpoint) = endpoint {
        let file = source.map_or_else(
            || framed_digest(b"airk.client-settings.absent/1", &[]),
            |text| framed_digest(b"airk.client-settings.present/1", &[text.as_bytes()]),
        );
        return Ok(framed_digest(
            b"airk.client-settings.browser-review/1",
            &[
                bound.as_bytes(),
                endpoint.as_bytes(),
                file.as_bytes(),
                plan.text.as_bytes(),
            ],
        ));
    }
    Ok(framed_digest(
        b"airk.client-settings.review/1",
        &[bound.as_bytes()],
    ))
}

struct Approval {
    expires_at_unix_ms: u64,
    digest: String,
}

impl Approval {
    fn parse(text: &str) -> Result<Self, SetupRefusal> {
        let parse = || {
            let digits = text.strip_prefix(REVIEW_PREFIX)?;
            let plain = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
            if digits.len() != 80 || !digits.bytes().all(plain) {
                return None;
            }
            let (expiry, digest) = digits.split_at(16);
            Some(Self {
                expires_at_unix_ms: u64::from_str_radix(expiry, 16).ok()?,
                digest: digest.into(),
            })
        };
        parse().ok_or_else(|| {
            refused(
                "invalid_request_id",
                "This is not the identity of a review of client settings.",
            )
        })
    }
}

/// The client's own command that writes the same entry, where its vendor
/// documents one that can set the header.
fn vendor_command(
    client: Client,
    scope: Scope,
    url: &str,
    location: Option<&str>,
) -> Option<String> {
    let header = |flag: &str| match location {
        Some(id) => format!(" {flag} \"{SCOPE}: {id}\""),
        None => String::new(),
    };
    match (client, scope) {
        (Client::Claude, _) => {
            let scope = if scope == Scope::Project {
                "project"
            } else {
                "user"
            };
            Some(format!(
                "claude mcp add --transport http --scope {scope} {SERVER_KEY} {url}{}",
                header("--header")
            ))
        }
        // The command has no option for a header.
        (Client::Codex, Scope::User) if location.is_none() => {
            Some(format!("codex mcp add {SERVER_KEY} --url {url}"))
        }
        (Client::Copilot, Scope::User) => Some(format!(
            "copilot mcp add --transport http {SERVER_KEY} {url}{}",
            header("--header")
        )),
        (Client::Grok, Scope::User) => Some(format!(
            "grok mcp add --transport http {SERVER_KEY} {url}{}",
            header("--header")
        )),
        (Client::Antigravity, Scope::User) => Some(format!(
            "agy mcp add --type http{} {SERVER_KEY} {url}",
            header("-H")
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
