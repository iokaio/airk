// SPDX-License-Identifier: Apache-2.0
//! Public management commands: `folder`, `group`, `index`, `job`, `service`,
//! `open`, `doctor`, `mcp`, `skills`, `help` and `completion` (read contract
//! section 7, row 21).
//!
//! Each command returns one [`Answer`] or one [`CliFailure`], and [`finish`]
//! writes it once: a single `airk.cli/1` document with `--json`, otherwise
//! text. A command that names several folders checks all of them before it
//! changes any.
use super::{Context, Located, Selection, VERSION, reads};
use crate::{
    contract::{
        ErrorLine, ExitClass,
        literal::printable,
        reads::ReadBase,
        reply::{CliError, CliFailure, CliReply, Format, NativeData},
    },
    service::ServiceControl,
};
use airk_core::{
    agent_availability::AgentAvailability,
    agent_scope::{self, CatalogListing},
    catalog_management::{
        CatalogCursor, CatalogItem, CatalogKind, CatalogPageRequest, CatalogRevisionChanged,
        CatalogSource, MAX_PAGE_BYTES,
    },
    group_rules::{GroupMember, GroupReviewRequired, RuleMode},
    identity::Incarnation,
    index_catalog::{
        CatalogRevision, IndexDefinition, IndexId, MAX_SELECTION, QueryProject, QueryProjectId,
    },
    service::{ControlMethod, ControlResponse, ProjectBinding},
    service_http::open_refusal,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Instant};

pub(super) mod completion;
pub(super) mod doctor;
pub(super) mod folder;
mod generated;
pub(super) mod group;
pub(super) mod help;
pub(super) mod index;
pub(super) mod job;
pub(super) mod mcp;
mod missing_exclusions;
pub(super) mod open;
pub(super) mod review;
pub(super) mod service;
mod sizes;
pub(super) mod skills;

#[cfg(test)]
pub(super) mod tests;

/// The output option of every management command.
#[derive(Clone, Copy, Debug, Default, clap::Args)]
pub(super) struct JsonOutput {
    /// Write one airk.cli/1 JSON document to stdout.
    #[arg(long)]
    pub json: bool,
}

impl JsonOutput {
    pub fn format(self) -> Format {
        if self.json {
            Format::Json
        } else {
            Format::Text
        }
    }
}

/// Whether a reviewed change may ask its question here. A script, a pipe and
/// an editor session never get one.
pub(super) fn can_ask(cx: &Context, output: JsonOutput) -> bool {
    #[cfg(test)]
    if let Some(terminal) = tests::TERMINAL.get() {
        return terminal && !output.json;
    }
    use std::io::IsTerminal;
    !output.json
        && cx.native_owner
        && std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
}

/// A command's complete result: its document, and the same facts as text.
#[derive(Debug, PartialEq)]
pub(super) struct Answer {
    pub data: NativeData,
    pub text: String,
}

pub(super) type Outcome = Result<Answer, CliFailure>;

impl Answer {
    pub fn new(document: Value, text: impl Into<String>) -> Outcome {
        Ok(Self {
            data: NativeData::document(document)?,
            text: text.into(),
        })
    }
}

/// Write the one reply of a management command and return its exit code.
pub(super) fn finish(cx: &mut Context, command: &str, output: JsonOutput, outcome: Outcome) -> u8 {
    match outcome {
        Ok(answer) => {
            let written = match output.format() {
                Format::Json => CliReply::success(command, answer.data).write(cx.io.stdout),
                Format::Text | Format::Markdown => {
                    let end = if answer.text.is_empty() || answer.text.ends_with('\n') {
                        ""
                    } else {
                        "\n"
                    };
                    write!(cx.io.stdout, "{}{end}", printable(&answer.text))
                }
            };
            super::written(cx, written)
        }
        Err(failure) => reads::fail(cx, command, output.format(), &failure),
    }
}

/// The running service as a command asks it. Tests script it.
pub(super) trait Native {
    fn ask_until(
        &self,
        method: ControlMethod,
        until: Option<Instant>,
    ) -> Result<ControlResponse, CliFailure>;

    fn ask(&self, method: ControlMethod) -> Result<ControlResponse, CliFailure> {
        self.ask_until(method, None)
    }

    /// A request that changes something. When its answer is lost, the change
    /// may have happened: exit 6, and `check` names the read that settles it.
    fn change(&self, method: ControlMethod, check: &str) -> Result<ControlResponse, CliFailure> {
        self.ask(method)
            .map_err(|failure| uncertain(failure, check))
    }
}

impl Native for ServiceControl {
    fn ask_until(
        &self,
        method: ControlMethod,
        until: Option<Instant>,
    ) -> Result<ControlResponse, CliFailure> {
        crate::service::request_fenced_until(self, method, VERSION, None, until)
            .map_err(CliFailure::from)
    }
}

/// The service of a command that has one deadline for everything it asks.
pub(super) struct Until<N>(pub N, pub Instant);

impl<N: Native> Native for Until<N> {
    fn ask_until(
        &self,
        method: ControlMethod,
        until: Option<Instant>,
    ) -> Result<ControlResponse, CliFailure> {
        let until = until.map_or(self.1, |until| until.min(self.1));
        self.0.ask_until(method, Some(until))
    }
}

/// The installed service, started first when it is down.
pub(super) fn connect(selection: &Selection) -> Result<ServiceControl, CliFailure> {
    Located::installed(selection)
        .and_then(Located::admitted)
        .map_err(CliFailure::from)
}

/// The installed service only while it runs. Never starts it.
pub(super) fn observe(selection: &Selection) -> Result<ServiceControl, CliFailure> {
    Located::installed(selection)
        .and_then(|located| located.observe(None))
        .map_err(CliFailure::from)
}

/// As [`observe`], with one deadline for this and every later question.
pub(super) fn observe_until(
    selection: &Selection,
    until: Instant,
) -> Result<Until<ServiceControl>, CliFailure> {
    Located::installed(selection)
        .and_then(|located| located.observe(Some(until)))
        .map(|control| Until(control, until))
        .map_err(CliFailure::from)
}

/// A stored path as people write it, without the Windows `\\?\` prefix on drive
/// and UNC paths. Volume GUID paths (`\\?\Volume{...}\`) stay whole, and JSON
/// keeps the stored form.
pub(super) fn shown_path(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\") {
        if rest.len() >= 4 && rest.as_bytes()[..4].eq_ignore_ascii_case(br"UNC\") {
            return format!(r"\\{}", &rest[4..]);
        }
        let bytes = rest.as_bytes();
        if bytes.len() >= 2
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes.len() == 2 || bytes[2] == b'\\' || bytes[2] == b'/')
        {
            return rest.to_owned();
        }
    }
    path.to_owned()
}

pub(super) fn refused(code: &str, message: &str) -> CliFailure {
    CliFailure::new(ExitClass::Refused, CliError::new(code, false, message))
}

/// The failure an unexpected or refusing native answer carries.
pub(super) fn refusal(response: &ControlResponse) -> CliFailure {
    let mut line: ErrorLine = crate::service::refusal(response);
    match response {
        ControlResponse::CatalogOutcomeUnknown { code, .. } => {
            line.class = ExitClass::OutcomeUnknown;
            line.code.clone_from(code);
            line.message = "The service did not confirm whether the change was applied.".into();
        }
        ControlResponse::SourceChangeBusy { code, busy } => {
            line.class = ExitClass::Refused;
            line.code.clone_from(code);
            line.retryable = true;
            line.message = busy.summary();
            let mut failure = CliFailure::from(line).with_hint(&busy.action_guidance());
            if busy.jobs.len() == 1 && !busy.jobs_truncated {
                failure.error.job_id = Some(busy.jobs[0].id.to_string());
            }
            if let Ok(data) = NativeData::document(json!({ "busy": busy })) {
                failure = failure.with_data(data);
            }
            return failure;
        }
        ControlResponse::Failure { code } => {
            if let Some(guidance) = crate::journal::refusal_guidance(code) {
                line.message = guidance.into();
            }
        }
        _ => {}
    }
    line.into()
}

/// A transport failure of a request that may have taken effect.
pub(super) fn uncertain(mut failure: CliFailure, check: &str) -> CliFailure {
    if failure.class == ExitClass::Internal || failure.error.code == "service_channel_disconnected"
    {
        failure.class = ExitClass::OutcomeUnknown;
        failure.error.code = "service_request_outcome_unknown".into();
        failure.error.retryable = false;
    }
    if failure.class == ExitClass::OutcomeUnknown {
        failure = failure.with_hint(check);
    }
    failure
}

/// One indexed folder a command acts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Folder {
    pub id: IndexId,
    pub name: String,
    pub binding: ProjectBinding,
    /// The catalog that `binding` was read from.
    pub namespace: Incarnation,
}

impl Folder {
    /// `{index_id, name}` with this command's own members.
    pub fn row(&self, members: Value) -> Value {
        let mut row = json!({"index_id": self.id, "name": self.name});
        if let (Value::Object(row), Value::Object(members)) = (&mut row, members) {
            row.extend(members);
        }
        row
    }
}

/// The folder library at one catalog revision.
pub(super) struct Catalog {
    listing: CatalogListing,
    pub revision: CatalogRevision,
}

/// What `--in` names.
pub(super) enum Scope<'a> {
    Folder(&'a IndexDefinition),
    Group(&'a QueryProject),
}

impl Catalog {
    /// Every folder, group and membership, all at one revision.
    pub fn read(native: &dyn Native) -> Result<Self, CliFailure> {
        Self::read_until(native, None)
    }

    fn read_until(native: &dyn Native, until: Option<Instant>) -> Result<Self, CliFailure> {
        let mut pages = Pages::new(native);
        let (mut indexes, mut projects, mut memberships) = (Vec::new(), Vec::new(), Vec::new());
        for kind in [
            CatalogKind::Indexes,
            CatalogKind::Projects,
            CatalogKind::Memberships,
        ] {
            for item in pages.filtered(kind, None, None, until)? {
                match item {
                    CatalogItem::Index(index) => indexes.push(index),
                    CatalogItem::Project(group) => projects.push(group),
                    CatalogItem::Membership(member) => memberships.push(member),
                    _ => return Err(unexpected_row()),
                }
            }
        }
        let (Some(revision), Some(namespace)) = (pages.revision, pages.namespace) else {
            return Err(unexpected_row());
        };
        Ok(Self {
            listing: CatalogListing {
                namespace,
                revision: Some(revision),
                indexes,
                projects,
                memberships,
                sources: Vec::new(),
            },
            revision,
        })
    }

    /// The folders in the library. A removed one is not listed.
    pub fn agent_places(
        &self,
        native: &dyn Native,
    ) -> Result<Vec<airk_core::agent_clients::setup::DefaultLocation>, CliFailure> {
        let available = Pages::at(native, self.revision).availability()?;
        Ok(airk_core::agent_clients::admin::choices(
            &self.listing.indexes,
            &self.listing.projects,
            &self.listing.memberships,
            |id| {
                available
                    .get(id)
                    .is_some_and(|row| row.enabled && row.review.is_none())
            },
        ))
    }

    pub fn folders(&self) -> impl Iterator<Item = &IndexDefinition> {
        self.listing.indexes.iter().filter(|index| !index.tombstone)
    }

    /// The removed folder that `name` means: its ID, or a name that exactly one
    /// removed folder has.
    pub fn removed(&self, name: &str) -> Result<&IndexDefinition, CliFailure> {
        let name = name.strip_prefix("folder:").unwrap_or(name);
        let named: Vec<_> = (self.listing.indexes.iter())
            .filter(|index| index.tombstone && (index.id.to_string() == name || index.name == name))
            .collect();
        match named[..] {
            [index] => Ok(index),
            [] if self.folder(name).is_ok() => Err(refused(
                "index_not_removed",
                "This folder is still in the library. Remove it before you delete its index.",
            )
            .with_hint(&format!("airk folder remove {name:?} --preview"))),
            [] => Err(refused(
                open_refusal::SCOPE_NAME_UNKNOWN,
                "No removed folder has the given name or ID.",
            )
            .with_hint("airk folder list")),
            _ => {
                let ids: Vec<_> = named.iter().map(|index| index.id.to_string()).collect();
                Err(refused(
                    open_refusal::SCOPE_NAME_AMBIGUOUS,
                    &format!(
                        "More than one removed folder has this name. Use one of these IDs: {}.",
                        ids.join(", ")
                    ),
                ))
            }
        }
    }

    pub fn entry(&self, index: &IndexDefinition) -> Folder {
        Folder {
            id: index.id,
            name: index.name.clone(),
            binding: index.backing.binding,
            namespace: self.listing.namespace,
        }
    }

    pub fn groups(&self) -> &[QueryProject] {
        &self.listing.projects
    }

    pub fn members(&self, group: QueryProjectId) -> impl Iterator<Item = &GroupMember> {
        self.listing
            .memberships
            .iter()
            .filter(move |member| member.project_id == group)
    }

    pub fn by_id(&self, id: IndexId) -> Option<&IndexDefinition> {
        self.folders().find(|index| index.id == id)
    }

    /// A folder's name for text, also of a removed one, or its ID when the
    /// library does not know it.
    pub fn name_of(&self, id: IndexId) -> String {
        (self.listing.indexes.iter())
            .find(|index| index.id == id)
            .map_or_else(|| id.to_string(), |index| index.name.clone())
    }

    pub fn folder(&self, name: &str) -> Result<&IndexDefinition, CliFailure> {
        agent_scope::index_by_name(&self.listing, name)
            .and_then(|id| self.by_id(id).ok_or(open_refusal::SCOPE_NAME_UNKNOWN))
            .map_err(|code| name_refused(code, "folder"))
    }

    pub fn group(&self, name: &str) -> Result<&QueryProject, CliFailure> {
        agent_scope::set_by_name(&self.listing, name)
            .and_then(|id| {
                self.groups()
                    .iter()
                    .find(|group| group.id == id)
                    .ok_or(open_refusal::SCOPE_NAME_UNKNOWN)
            })
            .map_err(|code| name_refused(code, "group"))
    }

    /// The folder or group that `--in` names. A bare name that means both is
    /// refused.
    pub fn scope(&self, base: &ReadBase) -> Result<Scope<'_>, CliFailure> {
        let name = match base {
            ReadBase::Folder(name) => return self.folder(name).map(Scope::Folder),
            ReadBase::Group(name) => return self.group(name).map(Scope::Group),
            ReadBase::Name(name) => name,
        };
        match (self.folder(name), self.group(name)) {
            (Ok(_), Ok(_)) => Err(refused(
                open_refusal::SCOPE_NAME_AMBIGUOUS,
                "A folder and a group both have the given name. Write folder:<name> or group:<name>.",
            )),
            (Ok(folder), Err(_)) => Ok(Scope::Folder(folder)),
            (Err(_), Ok(group)) => Ok(Scope::Group(group)),
            (Err(folder), Err(_)) if folder.error.code == open_refusal::SCOPE_NAME_AMBIGUOUS => {
                Err(folder)
            }
            (Err(_), Err(group)) if group.error.code == open_refusal::SCOPE_NAME_AMBIGUOUS => {
                Err(group)
            }
            _ => Err(refused(
                open_refusal::SCOPE_NAME_UNKNOWN,
                "No folder or group has the given name or ID.",
            )
            .with_hint("airk folder list")),
        }
    }

    /// The whole folders that `--in` names. A group must hold whole folders
    /// only: index work always covers a complete folder.
    pub fn whole_folders(
        &self,
        native: &dyn Native,
        base: &ReadBase,
    ) -> Result<Vec<Folder>, CliFailure> {
        let group = match self.scope(base)? {
            Scope::Folder(folder) => return Ok(vec![self.entry(folder)]),
            Scope::Group(group) => group,
        };
        if !group.group.review.is_empty() {
            return Err(refused(
                GroupReviewRequired::CODE,
                &format!("Review the group {:?} before using it.", group.name),
            )
            .with_hint(&format!("airk group show {}", group.id)));
        }
        let mut pages = Pages::at(native, self.revision);
        let (mut folders, mut partial) = (Vec::new(), Vec::new());
        for member in self.members(group.id) {
            match self.by_id(member.index_id) {
                Some(index) if whole(member, &pages.sources(member.index_id)?) => {
                    folders.push(self.entry(index));
                }
                _ => partial.push(member.index_id),
            }
        }
        if let Some(first) = partial.first() {
            let names: Vec<_> = partial.iter().map(|id| self.name_of(*id)).collect();
            return Err(refused(
                "partial_group",
                &format!(
                    "The group {:?} holds only parts of {}. This command covers whole folders, so name each folder with --in.",
                    group.name,
                    names.join(", ")
                ),
            )
            .with_hint(&format!("airk index status --in {first}")));
        }
        if folders.is_empty() {
            return Err(refused(
                "selection_empty",
                &format!("The group {:?} holds no folder.", group.name),
            ));
        }
        Ok(folders)
    }
}

/// Whether a group takes all of a folder: every enabled root as one subtree,
/// and nothing excluded.
fn whole(member: &GroupMember, sources: &[CatalogSource]) -> bool {
    let mut enabled = sources.iter().filter(|source| source.enabled).peekable();
    enabled.peek().is_some()
        && member.rules.iter().all(|rule| rule.mode.includes())
        && enabled.all(|source| {
            member.rules.iter().any(|rule| {
                rule.mode == RuleMode::Subtree
                    && rule.at.source_root_id == source.id
                    && rule.at.path.is_empty()
            })
        })
}

fn name_refused(code: &str, kind: &str) -> CliFailure {
    let message = if code == open_refusal::SCOPE_NAME_AMBIGUOUS {
        format!("More than one {kind} has the given name. Use its stable ID.")
    } else {
        format!("No {kind} has the given name or ID.")
    };
    refused(code, &message).with_hint(&format!("airk {kind} list"))
}

pub(super) fn internal(message: &str) -> CliFailure {
    CliFailure::new(
        ExitClass::Internal,
        CliError::new("unexpected_response", false, message),
    )
}

fn unexpected_row() -> CliFailure {
    internal("The AIRK service answered a folder library page with other rows.")
}

/// Complete catalog pages, all at the revision the first page had.
pub(super) struct Pages<'a> {
    native: &'a dyn Native,
    pub revision: Option<CatalogRevision>,
    namespace: Option<Incarnation>,
    pub missing_exclusions: Option<airk_core::missing_exclusions::MissingExclusions>,
}

impl<'a> Pages<'a> {
    pub fn new(native: &'a dyn Native) -> Self {
        Self {
            native,
            revision: None,
            namespace: None,
            missing_exclusions: None,
        }
    }

    pub fn at(native: &'a dyn Native, revision: CatalogRevision) -> Self {
        Self {
            revision: Some(revision),
            ..Self::new(native)
        }
    }

    pub fn all(
        &mut self,
        kind: CatalogKind,
        index_id: Option<IndexId>,
    ) -> Result<Vec<CatalogItem>, CliFailure> {
        self.filtered(kind, index_id, None, None)
    }

    pub fn group_members(
        &mut self,
        group: QueryProjectId,
        until: Instant,
    ) -> Result<Vec<CatalogItem>, CliFailure> {
        self.filtered(CatalogKind::Memberships, None, Some(group), Some(until))
    }

    fn filtered(
        &mut self,
        kind: CatalogKind,
        index_id: Option<IndexId>,
        project_id: Option<QueryProjectId>,
        until: Option<Instant>,
    ) -> Result<Vec<CatalogItem>, CliFailure> {
        let changed = || {
            refused(
                CatalogRevisionChanged::CODE,
                "The folder library changed while it was read. Run the command again.",
            )
        };
        let mut after: Option<CatalogCursor> = None;
        let mut items = Vec::new();
        loop {
            let response = self.native.ask_until(
                ControlMethod::CatalogPage {
                    request: CatalogPageRequest {
                        kind,
                        index_id,
                        project_id,
                        after: after.clone(),
                        expected_catalog_revision: self.revision,
                        limit: MAX_SELECTION,
                        max_bytes: MAX_PAGE_BYTES,
                    },
                },
                until,
            )?;
            let ControlResponse::CatalogPage { page, .. } = response else {
                return Err(refusal(&response));
            };
            if *self.revision.get_or_insert(page.revision) != page.revision
                || *self.namespace.get_or_insert(page.namespace) != page.namespace
            {
                return Err(changed());
            }
            if project_id.is_some() && after.is_none() {
                self.missing_exclusions = page.missing_exclusions;
            }
            items.extend(page.items);
            match page.continuation {
                // A cursor that does not advance would never end.
                Some(next) if after.as_ref().is_none_or(|last| last.after < next.after) => {
                    after = Some(next);
                }
                Some(_) => return Err(changed()),
                None => return Ok(items),
            }
        }
    }

    pub fn sources(&mut self, index: IndexId) -> Result<Vec<CatalogSource>, CliFailure> {
        self.all(CatalogKind::Sources, Some(index))?
            .into_iter()
            .map(|item| match item {
                CatalogItem::Source(source) => Ok(source),
                _ => Err(unexpected_row()),
            })
            .collect()
    }

    /// What MCP clients may read, by folder. A folder without a row is off.
    pub fn availability(&mut self) -> Result<BTreeMap<IndexId, AgentAvailability>, CliFailure> {
        self.all(CatalogKind::Availability, None)?
            .into_iter()
            .map(|item| match item {
                CatalogItem::Availability(row) => Ok((row.index_id, row)),
                _ => Err(unexpected_row()),
            })
            .collect()
    }
}

/// `--in` of a management command: required, and never narrowed.
#[derive(Clone, Debug, clap::Args)]
pub(super) struct InScope {
    /// The folder or group: NAME, folder:NAME, group:NAME or a stable ID.
    #[arg(long = "in", value_name = "FOLDER-OR-GROUP")]
    pub base: String,
}

impl InScope {
    pub fn parse(&self) -> Result<ReadBase, CliFailure> {
        crate::contract::reads::read_base(&self.base)
    }
}

/// The JSON of a native value, for a member of a document.
pub(super) fn value(native: &impl serde::Serialize) -> Result<Value, CliFailure> {
    serde_json::to_value(native).map_err(|error| internal(&error.to_string()))
}
