// SPDX-License-Identifier: Apache-2.0
//! `airk library` (split completion M4; U6, U97, U98): the index library
//! through the same catalog `ControlMethod`s the admin pages call, each
//! answer kept complete in the CLI output. `airk index` keeps
//! its pre-split meaning (queue indexing for a project), so the management
//! group is named after the admin page.
//!
//! Index setup is the reviewed native flow: `setup` prints the service's
//! draft (`CatalogIndexSetupDraft`), and `setup-apply --draft-file` applies
//! exactly that draft; `setup --apply` does both in one run. The request
//! identity is generated here from `RequestEpoch`, as every keyed `airk`
//! request is, and stays in the printed draft so a later apply or receipt
//! read can name it.
//!
//! Catalog changes (`change` and its convenience commands) print
//! the service's preview; `--yes` applies it under the same request identity.
//! JSON output groups the observed replies into one document.
//! A change that removes or retires something needs `--confirm <name>`
//! (U98), checked against the target's current name with the core rule the
//! admin pages use (`CatalogOperation::confirmation_target`).
use super::{
    Context, Located, Output, Selection, VERSION, fail, installed, json_line, print_control,
    report_control_error, usage,
};
use crate::{
    contract::{CatalogChangeStep, ErrorLine, ExitClass, IndexSetReused, LibraryDocument},
    service::ServiceControl,
};
use airk_core::{
    catalog_management::{
        CatalogCursor, CatalogEntity, CatalogItem, CatalogKind, CatalogOperation,
        CatalogPageRequest, CatalogRequest, CatalogSource, ConfirmationTarget, MAX_PAGE_BYTES,
    },
    catalog_setup::{IndexSetupDraft, IndexSetupSelection, SetupAdditionalRoot},
    catalog_source_change::IndexRetirementReason,
    catalog_source_draft::{SourceMutationDraftSelection, SourceMutationSelection},
    index_catalog::{
        CatalogRevision, IndexDefinition, IndexId, MAX_SELECTION, Membership, PathScope,
        QueryProject, QueryProjectId, ScopeAtom,
    },
    service::{ControlMethod, ControlResponse, RequestKey},
};
use clap::Subcommand;
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
pub(super) enum FolderCommand {
    /// Preview native setup for one folder.
    Add {
        #[arg(conflicts_with_all = ["root", "collection", "service_project", "project"])]
        path: PathBuf,
        #[arg(long)]
        name: String,
        #[arg(long, conflicts_with = "data_dir")]
        storage: Option<PathBuf>,
        #[arg(long, value_parser = ["on", "off"], default_value = "off")]
        watch: String,
    },
    /// Apply the exact folder setup draft after review.
    Approve {
        #[arg(long)]
        draft_file: PathBuf,
    },
    /// Observe the outcome for the original folder setup draft.
    Receipt {
        #[arg(long)]
        draft_file: PathBuf,
    },
}

pub(super) fn run_folder(cx: &mut Context, mut selection: Selection, command: FolderCommand) -> u8 {
    let result = match command {
        FolderCommand::Add {
            path,
            name,
            storage,
            watch,
        } => {
            if let Err(error) = airk_core::index_catalog::label(&name) {
                return usage(cx, &format!("invalid folder name: {error}"));
            }
            let path = match std::path::absolute(path) {
                Ok(path) => path,
                Err(error) => return usage(cx, &format!("invalid folder path: {error}")),
            };
            selection.root = path;
            if let Some(storage) = storage {
                match std::path::absolute(storage) {
                    Ok(path) => selection.data_dir = Some(path),
                    Err(error) => return usage(cx, &format!("invalid storage path: {error}")),
                }
            }
            if selection.control.is_some() && selection.data_dir.is_none() {
                return usage(
                    cx,
                    "An explicit --service-runtime-dir requires --storage or --data-dir.",
                );
            }
            setup(
                cx,
                &selection,
                Setup {
                    name,
                    index_collection: None,
                    additional: Vec::new(),
                    watch: watch == "on",
                    revision: None,
                    apply: false,
                    start_if_missing: selection.control.is_none(),
                },
                None,
            )
        }
        FolderCommand::Approve { draft_file } => (|| {
            let draft = setup_draft_file(cx, &draft_file)?;
            let target = match &selection.control {
                Some(explicit) => ServiceControl::explicit(explicit.clone()),
                None => control(cx, &selection, None)?,
            };
            apply_setup(cx, &target, draft, FOLDER_OUTCOME_GUIDANCE)
        })(),
        FolderCommand::Receipt { draft_file } => (|| {
            let draft = setup_draft_file(cx, &draft_file)?;
            let control = resolve_control(cx, &selection, None)?
                .observe()
                .map_err(|line| fail(cx, &line))?;
            let response = request(
                cx,
                &control,
                ControlMethod::CatalogIndexSetupReceipt {
                    caller: draft.request.caller,
                    key: draft.request.key.clone(),
                },
            )?;
            Ok(print_folder_receipt(cx, &draft, &response))
        })(),
    };
    result.unwrap_or_else(|code| code)
}

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
pub(super) enum LibraryCommand {
    /// List indexes, projects, memberships, sources, grants or contexts.
    /// Use --all to follow every page.
    List(LibraryList),
    /// Show one index or project. Use --set to select a project.
    Show {
        #[arg(long, conflicts_with = "set", required_unless_present = "set")]
        index: Option<String>,
        #[arg(long)]
        set: Option<String>,
        /// Refuse unless the catalog is at this revision.
        #[arg(long)]
        revision: Option<u64>,
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
    },
    /// Draft a new index for --root (and --data-dir) and print the service's
    /// review; --apply also creates it.
    Setup {
        /// The index's display name.
        #[arg(long)]
        name: String,
        /// The index's collection (default: from the name, lowercase letters, digits and dashes).
        #[arg(long)]
        index_collection: Option<String>,
        /// An additional source root as ALIAS=PATH (repeatable).
        #[arg(long = "additional")]
        additional: Vec<String>,
        /// Keep the index current after edits (native source watching).
        #[arg(long, value_parser = ["on", "off"], default_value = "on")]
        watch: String,
        /// Draft against this catalog revision (default: the current one).
        #[arg(long)]
        revision: Option<u64>,
        /// Apply the draft. JSON output contains the complete draft and outcome in one document.
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
    },
    /// Apply a draft `setup` printed. Accepts the bare draft or a full setup result.
    SetupApply {
        #[arg(long)]
        draft_file: PathBuf,
        #[arg(long)]
        runtime_dir: Option<PathBuf>,
    },
    /// Preview any catalog operation (JSON, as the admin pages send it);
    /// --yes applies the preview.
    Change {
        /// The `CatalogOperation` JSON, for example {"operation":"rename_index",…}.
        #[arg(long)]
        operation: String,
        #[command(flatten)]
        apply: ApplyArgs,
    },
    /// Create an index set; with --index, add each index with every enabled source root, whole
    /// (an empty set with the same name is reused instead of creating another).
    SetCreate {
        #[arg(long)]
        name: String,
        /// An index (`idx_…`) to add to the set (repeatable); the memberships apply with --yes.
        #[arg(long = "index")]
        indexes: Vec<String>,
        #[command(flatten)]
        apply: ApplyArgs,
    },
    /// Rename an index set.
    SetRename {
        #[arg(long)]
        set: String,
        #[arg(long)]
        name: String,
        #[command(flatten)]
        apply: ApplyArgs,
    },
    /// Delete an index set (its indexes stay); needs --confirm <set name>.
    SetDelete {
        #[arg(long)]
        set: String,
        #[command(flatten)]
        apply: ApplyArgs,
    },
    /// Rename an index.
    Rename {
        #[arg(long)]
        index: String,
        #[arg(long)]
        name: String,
        #[command(flatten)]
        apply: ApplyArgs,
    },
    /// Retire an index (stop tracking it); needs --confirm <index name>.
    Retire {
        #[arg(long)]
        index: String,
        #[command(flatten)]
        apply: ApplyArgs,
    },
    /// Set or clear the description of an index or an index set; agents read it in
    /// list_scopes (without one, a description is generated from the name and paths).
    Describe {
        /// The index (`idx_…`).
        #[arg(long, conflicts_with = "set", required_unless_present = "set")]
        index: Option<String>,
        /// The index set (`prj_…`).
        #[arg(long)]
        set: Option<String>,
        /// The description: at most 1 KiB, newlines allowed, no other control characters.
        #[arg(long, conflicts_with = "clear", required_unless_present = "clear")]
        text: Option<String>,
        /// Remove the stored description.
        #[arg(long)]
        clear: bool,
        #[command(flatten)]
        apply: ApplyArgs,
    },
}

#[derive(clap::Args)]
pub(super) struct LibraryList {
    #[arg(long, default_value = "indexes", value_parser = ["indexes", "projects", "memberships", "sources", "grants", "contexts"])]
    kind: String,
    /// Limit memberships or sources to one index (`idx_…`).
    #[arg(long)]
    index: Option<String>,
    /// Limit memberships to one project (`prj_…`).
    #[arg(long)]
    set: Option<String>,
    /// A continuation cursor a previous page printed (JSON).
    #[arg(long)]
    after: Option<String>,
    /// Pin the page to this catalog revision (defaults to the continuation's revision).
    #[arg(long)]
    revision: Option<u64>,
    /// Maximum rows returned in one page.
    #[arg(long, default_value_t = MAX_SELECTION)]
    limit: usize,
    /// Maximum serialized bytes in one page.
    #[arg(long, default_value_t = MAX_PAGE_BYTES)]
    max_bytes: usize,
    /// Follow every continuation at the first page's revision. JSON output contains all pages in one document.
    #[arg(long)]
    all: bool,
    /// The service's control directory (default: --service-runtime-dir, else the installation's).
    #[arg(long)]
    runtime_dir: Option<PathBuf>,
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
impl LibraryList {
    pub(super) fn fixture_runtime_dir(&self) -> Option<&Path> {
        self.runtime_dir.as_deref()
    }
}

/// Preview, then apply only with --yes; destructive changes need --confirm.
#[derive(clap::Args)]
pub(super) struct ApplyArgs {
    /// Apply the previewed change.
    #[arg(long)]
    yes: bool,
    /// The target's current name (or a context's id), typed to
    /// confirm a delete, removal or retirement (U98).
    #[arg(long)]
    confirm: Option<String>,
    #[arg(long)]
    runtime_dir: Option<PathBuf>,
}

/// The service, as `projects` resolves it.
fn control(
    cx: &mut Context,
    selection: &Selection,
    runtime_dir: Option<PathBuf>,
) -> Result<ServiceControl, u8> {
    resolve_control(cx, selection, runtime_dir)?.admit(cx)
}

fn resolve_control(
    cx: &mut Context,
    selection: &Selection,
    runtime_dir: Option<PathBuf>,
) -> Result<Located, u8> {
    Located::installed(cx, selection, runtime_dir)
}

fn request(
    cx: &mut Context,
    control: &ServiceControl,
    method: ControlMethod,
) -> Result<ControlResponse, u8> {
    crate::service::request(control, method, VERSION).map_err(|line| fail(cx, &line))
}

fn parse<T: std::str::FromStr>(
    cx: &mut Context,
    flag: &str,
    value: Option<String>,
) -> Result<Option<T>, u8> {
    value
        .map(|text| {
            text.parse::<T>()
                .map_err(|_| usage(cx, &format!("invalid {flag}: {text}")))
        })
        .transpose()
}

fn revision(cx: &mut Context, value: Option<u64>) -> Result<Option<CatalogRevision>, u8> {
    value
        .map(|value| CatalogRevision::try_from(value).map_err(|_| usage(cx, "invalid --revision")))
        .transpose()
}

enum CatalogOutput {
    Direct,
    Pages(Vec<ControlResponse>),
    Changes(Vec<CatalogChangeStep>),
}

impl CatalogOutput {
    fn response(&mut self, cx: &mut Context, response: ControlResponse) -> u8 {
        if matches!(self, Self::Direct) {
            return print_control(cx, &response);
        }
        let code = report_control_error(cx, &response).unwrap_or(0);
        match self {
            Self::Pages(pages) => pages.push(response),
            Self::Changes(steps) => steps.push(CatalogChangeStep::Control(Box::new(response))),
            Self::Direct => unreachable!("direct output returned above"),
        }
        code
    }

    fn reused(&mut self, cx: &mut Context, reused: IndexSetReused) -> u8 {
        let step = CatalogChangeStep::Reused(reused);
        if let Self::Changes(steps) = self {
            steps.push(step);
            0
        } else {
            json_line(cx, &step)
        }
    }

    fn finish(self, cx: &mut Context, result: Result<u8, u8>) -> u8 {
        let printed = match &self {
            Self::Pages(pages) if !pages.is_empty() => {
                json_line(cx, &LibraryDocument::List { pages })
            }
            Self::Changes(steps) if !steps.is_empty() => {
                json_line(cx, &LibraryDocument::Change { steps })
            }
            _ => 0,
        };
        match result {
            Ok(0) => printed,
            Ok(code) | Err(code) => code,
        }
    }
}

pub(super) fn run(cx: &mut Context, selection: Selection, command: LibraryCommand) -> u8 {
    let mut output = match (&command, cx.output) {
        (LibraryCommand::List(options), Output::Json) if options.all => {
            CatalogOutput::Pages(Vec::new())
        }
        (
            LibraryCommand::Change { apply, .. }
            | LibraryCommand::SetCreate { apply, .. }
            | LibraryCommand::SetRename { apply, .. }
            | LibraryCommand::SetDelete { apply, .. }
            | LibraryCommand::Rename { apply, .. }
            | LibraryCommand::Retire { apply, .. }
            | LibraryCommand::Describe { apply, .. },
            Output::Json,
        ) if apply.yes => CatalogOutput::Changes(Vec::new()),
        _ => CatalogOutput::Direct,
    };
    let result = match command {
        LibraryCommand::List(options) => list(cx, &selection, options, &mut output),
        LibraryCommand::Show {
            index,
            set,
            revision,
            runtime_dir,
        } => show(cx, &selection, index, set, revision, runtime_dir),
        LibraryCommand::Setup {
            name,
            index_collection,
            additional,
            watch,
            revision,
            apply,
            runtime_dir,
        } => setup(
            cx,
            &selection,
            Setup {
                name,
                index_collection,
                additional,
                watch: watch == "on",
                revision,
                apply,
                start_if_missing: true,
            },
            runtime_dir,
        ),
        LibraryCommand::SetupApply {
            draft_file,
            runtime_dir,
        } => setup_apply(cx, &selection, &draft_file, runtime_dir),
        LibraryCommand::Change { operation, apply } => {
            match serde_json::from_str::<CatalogOperation>(&operation) {
                Ok(operation) => {
                    change(cx, &selection, apply, &mut output, |_, _, _| Ok(operation))
                }
                Err(error) => Err(usage(cx, &format!("invalid --operation: {error}"))),
            }
        }
        LibraryCommand::SetCreate {
            name,
            indexes,
            apply,
        } if !indexes.is_empty() => {
            set_create_with(cx, &selection, name, indexes, apply, &mut output)
        }
        LibraryCommand::SetCreate { name, apply, .. } => {
            change(cx, &selection, apply, &mut output, |cx, _, _| {
                let id = new_set_id(cx)?;
                Ok(CatalogOperation::CreateProject { id, name })
            })
        }
        LibraryCommand::SetRename { set, name, apply } => {
            change(cx, &selection, apply, &mut output, |cx, control, output| {
                let project = project(cx, control, &set, output)?;
                Ok(CatalogOperation::RenameProject {
                    id: project.id,
                    expected_definition_revision: project.definition_revision,
                    name,
                })
            })
        }
        LibraryCommand::SetDelete { set, apply } => {
            change(cx, &selection, apply, &mut output, |cx, control, output| {
                let project = project(cx, control, &set, output)?;
                Ok(CatalogOperation::DeleteProject {
                    id: project.id,
                    expected_definition_revision: project.definition_revision,
                    expected_scope_revision: project.scope_revision,
                    expected_defaults_revision: project.defaults_revision,
                })
            })
        }
        LibraryCommand::Rename { index, name, apply } => {
            change(cx, &selection, apply, &mut output, |cx, control, output| {
                let index = index_definition(cx, control, &index, output)?;
                Ok(CatalogOperation::RenameIndex {
                    id: index.id,
                    expected_definition_revision: index.definition_revision,
                    name,
                })
            })
        }
        LibraryCommand::Describe {
            index,
            set,
            text,
            apply,
            ..
        } => change(cx, &selection, apply, &mut output, |cx, control, output| {
            // `--clear` (required when `--text` is absent) stores `None`.
            match (index, set) {
                (Some(index), _) => {
                    let index = index_definition(cx, control, &index, output)?;
                    Ok(CatalogOperation::SetIndexDescription {
                        id: index.id,
                        expected_definition_revision: index.definition_revision,
                        description: text,
                    })
                }
                (None, Some(set)) => {
                    let project = project(cx, control, &set, output)?;
                    Ok(CatalogOperation::SetProjectDescription {
                        id: project.id,
                        expected_definition_revision: project.definition_revision,
                        description: text,
                    })
                }
                (None, None) => Err(usage(cx, "name --index or --set")),
            }
        }),
        LibraryCommand::Retire { index, apply } => {
            change(cx, &selection, apply, &mut output, |cx, control, output| {
                let index = index_definition(cx, control, &index, output)?;
                Ok(CatalogOperation::RetireIndex {
                    id: index.id,
                    expected_definition_revision: index.definition_revision,
                    expected_source_revision: index.source_revision,
                    reason: IndexRetirementReason::Explicit,
                })
            })
        }
    };
    output.finish(cx, result)
}

fn list(
    cx: &mut Context,
    selection: &Selection,
    options: LibraryList,
    output: &mut CatalogOutput,
) -> Result<u8, u8> {
    let LibraryList {
        kind,
        index,
        set,
        after,
        revision: expected_revision,
        limit,
        max_bytes,
        all,
        runtime_dir,
    } = options;
    let kind: CatalogKind = serde_json::from_value(serde_json::Value::String(kind))
        .map_err(|_| usage(cx, "invalid --kind"))?;
    let index_id = parse(cx, "--index", index)?;
    let project_id = parse(cx, "--set", set)?;
    let mut after: Option<CatalogCursor> = match after {
        Some(text) => {
            Some(serde_json::from_str(&text).map_err(|_| usage(cx, "invalid --after cursor"))?)
        }
        None => None,
    };
    let mut expected =
        revision(cx, expected_revision)?.or_else(|| after.as_ref().map(|cursor| cursor.revision));
    let control = control(cx, selection, runtime_dir)?;
    loop {
        let method = ControlMethod::CatalogPage {
            request: CatalogPageRequest {
                kind,
                index_id,
                project_id,
                after: after.take(),
                expected_catalog_revision: expected,
                limit,
                max_bytes,
            },
        };
        let response = request(cx, &control, method)?;
        let next = match &response {
            ControlResponse::CatalogPage { page, .. } if all => page
                .continuation
                .clone()
                .map(|cursor| (cursor, page.revision)),
            _ => None,
        };
        let code = output.response(cx, response);
        let Some((cursor, revision)) = next.filter(|_| code == 0) else {
            return Ok(code);
        };
        after = Some(cursor);
        expected = Some(revision);
    }
}

fn show(
    cx: &mut Context,
    selection: &Selection,
    index: Option<String>,
    set: Option<String>,
    expected: Option<u64>,
    runtime_dir: Option<PathBuf>,
) -> Result<u8, u8> {
    let control = control(cx, selection, runtime_dir)?;
    let entity = match (parse(cx, "--index", index)?, parse(cx, "--set", set)?) {
        (Some(id), None) => CatalogEntity::Index { id },
        (None, Some(id)) => CatalogEntity::Project { id },
        _ => return Err(usage(cx, "name exactly one of --index or --set")),
    };
    let expected_catalog_revision = revision(cx, expected)?;
    let response = request(
        cx,
        &control,
        ControlMethod::CatalogDetail {
            entity,
            expected_catalog_revision,
        },
    )?;
    Ok(print_control(cx, &response))
}

struct Setup {
    name: String,
    index_collection: Option<String>,
    additional: Vec<String>,
    watch: bool,
    revision: Option<u64>,
    apply: bool,
    start_if_missing: bool,
}

/// The collection a name suggests: lowercase ASCII letters and digits, other
/// runs as one dash, at most 64 characters; `index` when nothing is left.
fn collection_from(name: &str) -> String {
    let mut out = String::new();
    for character in name.chars() {
        if character.is_ascii_alphanumeric() {
            out.push(character.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let trimmed: String = out.trim_end_matches('-').chars().take(64).collect();
    if trimmed.is_empty() {
        "index".into()
    } else {
        trimmed
    }
}

fn plain(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

const SETUP_OUTCOME_GUIDANCE: &str = "Index setup outcome unknown. Read `catalog_index_setup_receipt` with `airk service rpc --stdin` using the original caller and key. Run `airk library list --all` to check whether the index is present.";

const FOLDER_OUTCOME_GUIDANCE: &str = "Folder approval outcome unknown. Run airk folder receipt --draft-file with the original review file and the same service runtime directory.";

fn setup(
    cx: &mut Context,
    selection: &Selection,
    choice: Setup,
    runtime_dir: Option<PathBuf>,
) -> Result<u8, u8> {
    // A draft in the installation's default storage takes the full check, and
    // the same snapshot names both that storage and the service asked.
    let (located, data_root) = match &selection.data_dir {
        Some(data) => (resolve_control(cx, selection, runtime_dir)?, data.clone()),
        None => {
            let verified = installed(cx)?;
            let data = PathBuf::from(&verified.record.locations.data);
            let located = match runtime_dir.or_else(|| selection.control.clone()) {
                Some(explicit) => Located::Explicit(explicit),
                None => Located::managed(selection, *verified),
            };
            (located, data)
        }
    };
    let control = if choice.start_if_missing {
        located.admit(cx)?
    } else {
        located.observe().map_err(|line| fail(cx, &line))?
    };
    let additional_roots = choice
        .additional
        .iter()
        .map(|entry| match entry.split_once('=') {
            Some((alias, path)) if !alias.is_empty() && !path.is_empty() => {
                Ok(SetupAdditionalRoot {
                    alias: alias.to_owned(),
                    path: path.to_owned(),
                })
            }
            _ => Err(entry.clone()),
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|entry| usage(cx, &format!("--additional takes ALIAS=PATH, not {entry}")))?;
    let expected_catalog_revision = match revision(cx, choice.revision)? {
        Some(revision) => revision,
        None => current_revision(cx, &control, &mut CatalogOutput::Direct)?,
    };
    let (namespace, epoch) =
        crate::journal::epoch(&control, VERSION).map_err(|line| fail(cx, &line))?;
    let nonce = crate::journal::mint().map_err(|line| fail(cx, &line))?;
    let selection = IndexSetupSelection {
        key: RequestKey {
            namespace,
            epoch,
            nonce,
        },
        expected_catalog_revision,
        name: choice.name.clone(),
        primary_root: plain(&selection.root),
        data_root: plain(&data_root),
        collection: choice
            .index_collection
            .unwrap_or_else(|| collection_from(&choice.name)),
        additional_roots,
        setup_watch: choice.watch,
    };
    let response = request(
        cx,
        &control,
        ControlMethod::CatalogIndexSetupDraft { selection },
    )?;
    let ControlResponse::CatalogIndexSetupDraft { draft, .. } = &response else {
        return Ok(print_control(cx, &response));
    };
    if !choice.apply {
        return Ok(print_control(cx, &response));
    }
    if cx.output == Output::Text {
        let code = print_control(cx, &response);
        return if code == 0 {
            apply_setup(cx, &control, draft.clone(), SETUP_OUTCOME_GUIDANCE)
        } else {
            Ok(code)
        };
    }
    let outcome = request(
        cx,
        &control,
        ControlMethod::CatalogIndexSetupApply {
            draft: draft.clone(),
        },
    );
    let printed = json_line(
        cx,
        &LibraryDocument::IndexSetup {
            draft: &response,
            outcome: outcome.as_ref().ok(),
        },
    );
    outcome
        .map(|response| setup_apply_error(cx, &response, SETUP_OUTCOME_GUIDANCE).unwrap_or(printed))
}

/// The catalog revision a draft is reviewed against: the first index page's.
fn current_revision(
    cx: &mut Context,
    control: &ServiceControl,
    output: &mut CatalogOutput,
) -> Result<CatalogRevision, u8> {
    let method = ControlMethod::CatalogPage {
        request: CatalogPageRequest {
            kind: CatalogKind::Indexes,
            index_id: None,
            project_id: None,
            after: None,
            expected_catalog_revision: None,
            limit: 1,
            max_bytes: MAX_PAGE_BYTES,
        },
    };
    match request(cx, control, method)? {
        ControlResponse::CatalogPage { page, .. } => Ok(page.revision),
        other => Err(output.response(cx, other).max(1)),
    }
}

fn setup_apply(
    cx: &mut Context,
    selection: &Selection,
    file: &Path,
    runtime_dir: Option<PathBuf>,
) -> Result<u8, u8> {
    let draft = setup_draft_file(cx, file)?;
    let control = control(cx, selection, runtime_dir)?;
    apply_setup(cx, &control, draft, SETUP_OUTCOME_GUIDANCE)
}

fn setup_draft_file(cx: &mut Context, path: &Path) -> Result<IndexSetupDraft, u8> {
    let unreadable =
        |cx: &mut Context, error| usage(cx, &format!("--draft-file {}: {error}", path.display()));
    let metadata = std::fs::metadata(path).map_err(|error| unreadable(cx, error))?;
    if !metadata.is_file() {
        return Err(usage(cx, "--draft-file must be a regular file"));
    }
    let mut file = std::fs::File::open(path).map_err(|error| unreadable(cx, error))?;
    if !file
        .metadata()
        .map_err(|error| unreadable(cx, error))?
        .is_file()
    {
        return Err(usage(cx, "--draft-file must be a regular file"));
    }
    let bytes = super::bounded(
        &mut file,
        airk_core::service::MAX_CONTROL_REQUEST_BYTES as u64,
    )
    .map_err(|error| usage(cx, &error.message))?;
    parse_setup_draft(&bytes).map_err(|message| usage(cx, message))
}

fn parse_setup_draft(bytes: &[u8]) -> Result<IndexSetupDraft, &'static str> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| "--draft-file is not JSON")?;
    // Accept the standalone draft response, the combined result, or the draft itself.
    let review = if value["status"] == "catalog_index_setup" {
        &value["draft"]
    } else {
        &value
    };
    let draft = review.get("draft").unwrap_or(review);
    let draft = IndexSetupDraft::deserialize(draft)
        .map_err(|_| "--draft-file holds no index setup draft")?;
    draft
        .validate()
        .map_err(|_| "--draft-file holds an invalid index setup draft")?;
    Ok(draft)
}

fn print_folder_receipt(
    cx: &mut Context,
    draft: &IndexSetupDraft,
    response: &ControlResponse,
) -> u8 {
    let ControlResponse::CatalogIndexSetupReceipt {
        receipt: Some(receipt),
    } = response
    else {
        return print_control(cx, response);
    };
    if receipt.request == draft.request
        && draft
            .request
            .identity()
            .is_ok_and(|digest| digest == receipt.request_digest)
    {
        return print_control(cx, response);
    }
    let mut line = ErrorLine::new(
        ExitClass::Refused,
        "index_setup_receipt_mismatch",
        false,
        "The saved receipt belongs to a different review. Use the original folder setup draft. Use --output json to inspect the returned receipt.",
    );
    line.native = serde_json::to_value(response).ok();
    fail(cx, &line)
}

fn apply_setup(
    cx: &mut Context,
    control: &ServiceControl,
    draft: IndexSetupDraft,
    recovery_hint: &str,
) -> Result<u8, u8> {
    let response = request(cx, control, ControlMethod::CatalogIndexSetupApply { draft })?;
    Ok(print_setup_apply(cx, &response, recovery_hint))
}

fn print_setup_apply(cx: &mut Context, response: &ControlResponse, recovery_hint: &str) -> u8 {
    let printed = super::print_compact(cx, response);
    setup_apply_error(cx, response, recovery_hint).unwrap_or(printed)
}

fn setup_apply_error(
    cx: &mut Context,
    response: &ControlResponse,
    recovery_hint: &str,
) -> Option<u8> {
    let ControlResponse::CatalogOutcomeUnknown { code, .. } = response else {
        return report_control_error(cx, response);
    };
    let mut line = ErrorLine::new(ExitClass::OutcomeUnknown, code, false, recovery_hint);
    line.native = serde_json::to_value(response).ok();
    Some(fail(cx, &line))
}

/// The current detail of `entity` (at any revision).
fn detail(
    cx: &mut Context,
    control: &ServiceControl,
    entity: CatalogEntity,
    revision: Option<CatalogRevision>,
    output: &mut CatalogOutput,
) -> Result<Option<CatalogItem>, u8> {
    match request(
        cx,
        control,
        ControlMethod::CatalogDetail {
            entity,
            expected_catalog_revision: revision,
        },
    )? {
        ControlResponse::CatalogDetail { detail, .. } => Ok(detail.item),
        other => Err(output.response(cx, other).max(1)),
    }
}

fn project(
    cx: &mut Context,
    control: &ServiceControl,
    set: &str,
    output: &mut CatalogOutput,
) -> Result<QueryProject, u8> {
    let id = parse(cx, "--set", Some(set.to_owned()))?.ok_or(2u8)?;
    match detail(cx, control, CatalogEntity::Project { id }, None, output)? {
        Some(CatalogItem::Project(project)) if project.id == id => Ok(project),
        _ => Err(fail(
            cx,
            &refused("catalog_entity_unknown", "no such index set"),
        )),
    }
}

fn index_definition(
    cx: &mut Context,
    control: &ServiceControl,
    index: &str,
    output: &mut CatalogOutput,
) -> Result<IndexDefinition, u8> {
    let id = parse(cx, "--index", Some(index.to_owned()))?.ok_or(2u8)?;
    match detail(cx, control, CatalogEntity::Index { id }, None, output)? {
        Some(CatalogItem::Index(index)) if index.id == id && !index.tombstone => Ok(index),
        _ => Err(fail(
            cx,
            &refused("catalog_entity_unknown", "no such live index"),
        )),
    }
}

fn refused(code: &str, message: &str) -> ErrorLine {
    ErrorLine::new(ExitClass::Refused, code, false, message)
}

/// The text `--confirm` must equal for `operation` at `revision`, if any.
fn confirmation(
    cx: &mut Context,
    control: &ServiceControl,
    operation: &CatalogOperation,
    revision: CatalogRevision,
    output: &mut CatalogOutput,
) -> Result<Option<String>, u8> {
    let missing = |cx: &mut Context| {
        fail(
            cx,
            &refused(
                "confirmation_mismatch",
                "the target is no longer in the catalog",
            ),
        )
    };
    match operation.confirmation_target() {
        None => Ok(None),
        Some(ConfirmationTarget::Id(id)) => Ok(Some(id)),
        Some(ConfirmationTarget::ProjectName(id)) => {
            match detail(
                cx,
                control,
                CatalogEntity::Project { id },
                Some(revision),
                output,
            )? {
                Some(CatalogItem::Project(project)) if project.id == id => Ok(Some(project.name)),
                _ => Err(missing(cx)),
            }
        }
        Some(ConfirmationTarget::IndexName(id)) => {
            match detail(
                cx,
                control,
                CatalogEntity::Index { id },
                Some(revision),
                output,
            )? {
                Some(CatalogItem::Index(index)) if index.id == id => Ok(Some(index.name)),
                _ => Err(missing(cx)),
            }
        }
    }
}

/// Preview `build`'s operation at the current revision; with --yes, check
/// the typed confirmation and apply under the same request identity.
fn change(
    cx: &mut Context,
    selection: &Selection,
    apply: ApplyArgs,
    output: &mut CatalogOutput,
    build: impl FnOnce(
        &mut Context,
        &ServiceControl,
        &mut CatalogOutput,
    ) -> Result<CatalogOperation, u8>,
) -> Result<u8, u8> {
    let control = control(cx, selection, apply.runtime_dir)?;
    let operation = build(cx, &control, output)?;
    reviewed(
        cx,
        &control,
        operation,
        apply.yes,
        apply.confirm.as_deref(),
        output,
    )
    .map(|(code, _)| code)
}

/// Preview `operation` at the current revision and print the preview; when
/// `yes`, check the typed confirmation and apply under the same request
/// identity, printing the answer. Returns the exit code and whether the
/// service answered with a receipt.
fn reviewed(
    cx: &mut Context,
    control: &ServiceControl,
    operation: CatalogOperation,
    yes: bool,
    confirm: Option<&str>,
    output: &mut CatalogOutput,
) -> Result<(u8, bool), u8> {
    let revision = current_revision(cx, control, output)?;
    reviewed_at(cx, control, revision, operation, yes, confirm, output)
}

fn reviewed_at(
    cx: &mut Context,
    control: &ServiceControl,
    expected_catalog_revision: CatalogRevision,
    operation: CatalogOperation,
    yes: bool,
    confirm: Option<&str>,
    output: &mut CatalogOutput,
) -> Result<(u8, bool), u8> {
    let (namespace, epoch) =
        crate::journal::epoch(control, VERSION).map_err(|line| fail(cx, &line))?;
    let key = RequestKey {
        namespace,
        epoch,
        nonce: crate::journal::mint().map_err(|line| fail(cx, &line))?,
    };
    let (request, response) = if let CatalogOperation::RetireIndex {
        id,
        reason: IndexRetirementReason::Explicit,
        ..
    } = &operation
    {
        // Source mutations are bound to the service-authenticated caller.
        // Obtain that identity and preview from the native draft owner.
        let selection = SourceMutationDraftSelection {
            key: key.clone(),
            expected_catalog_revision,
            index_id: *id,
            change: SourceMutationSelection::RetireIndex,
        };
        match self::request(
            cx,
            control,
            ControlMethod::CatalogSourceMutationDraft { selection },
        )? {
            ControlResponse::CatalogSourceMutationDraft { draft } => {
                if draft.validate().is_err()
                    || draft.request.key != key
                    || draft.request.expected_catalog_revision != expected_catalog_revision
                    || draft.request.operation != operation
                {
                    return Err(fail(
                        cx,
                        &refused(
                            "catalog_changed",
                            "the reviewed retirement differs from the selected index; run the command again",
                        ),
                    ));
                }
                (
                    draft.request,
                    ControlResponse::CatalogPreview {
                        preview: draft.preview,
                        preview_digest: draft.preview_digest,
                    },
                )
            }
            other => return Ok((output.response(cx, other).max(1), false)),
        }
    } else {
        let request = CatalogRequest {
            caller: crate::journal::mint().map_err(|line| fail(cx, &line))?,
            key,
            expected_catalog_revision,
            operation,
        };
        let response = self::request(
            cx,
            control,
            ControlMethod::CatalogPreview {
                request: request.clone(),
            },
        )?;
        (request, response)
    };
    let preview_digest = match &response {
        ControlResponse::CatalogPreview { preview_digest, .. } => Some(*preview_digest),
        _ => None,
    };
    let code = output.response(cx, response);
    let Some(preview_digest) = preview_digest.filter(|_| code == 0 && yes) else {
        return Ok((code, false));
    };
    // U98: the same rule and the same current name the admin pages check.
    if let Some(name) = confirmation(
        cx,
        control,
        &request.operation,
        expected_catalog_revision,
        output,
    )? && confirm != Some(name.as_str())
    {
        return Err(fail(
            cx,
            &refused(
                "confirmation_mismatch",
                &format!("type --confirm \"{name}\" to apply this change"),
            ),
        ));
    }
    let apply = ControlMethod::CatalogApply {
        request,
        preview_digest,
    };
    // A fenced apply can outlast the service's reply window and still commit.
    // The coordinator returns the saved receipt for the exact keyed replay.
    let applied = replay_unknown_apply(
        |until| crate::service::request_fenced_until(control, apply.clone(), VERSION, None, until),
        std::time::Instant::now() + APPLY_REPLAY_BUDGET,
        std::time::Instant::now,
        std::thread::sleep,
    )
    .map_err(|line| fail(cx, &line))?;
    let has_receipt = matches!(applied, ControlResponse::CatalogApplied { .. });
    let code = output.response(cx, applied);
    Ok((code, code == 0 && has_receipt))
}

const APPLY_REPLAY_BUDGET: std::time::Duration = std::time::Duration::from_secs(15);
const RESPONSE_UNKNOWN: &str = "registry_response_unknown_retry_with_key";

/// Replays the identical keyed apply while only its outcome is unknown. The
/// first send is unbounded, as before. A replay starts only while the clock
/// reads before `deadline`, checked again after each pause, and its own wait
/// ends at `deadline`. A replay that ends in error once the deadline has
/// passed leaves the outcome unknown, so the last unknown answer is returned.
fn replay_unknown_apply<E>(
    mut send: impl FnMut(Option<std::time::Instant>) -> Result<ControlResponse, E>,
    deadline: std::time::Instant,
    mut clock: impl FnMut() -> std::time::Instant,
    mut pause: impl FnMut(std::time::Duration),
) -> Result<ControlResponse, E> {
    const PAUSE: std::time::Duration = std::time::Duration::from_millis(200);
    let unknown = |response: &ControlResponse| matches!(response, ControlResponse::Failure { code } if code == RESPONSE_UNKNOWN);
    let mut response = send(None)?;
    while unknown(&response) && clock() + PAUSE < deadline {
        pause(PAUSE);
        if clock() >= deadline {
            break;
        }
        match send(Some(deadline)) {
            Ok(next) => response = next,
            Err(_) if clock() >= deadline => break,
            Err(error) => return Err(error),
        }
    }
    Ok(response)
}

fn new_set_id(cx: &mut Context) -> Result<QueryProjectId, u8> {
    let id = crate::journal::mint().map_err(|line| fail(cx, &line))?;
    format!("prj_{id}")
        .parse()
        .map_err(|_| usage(cx, "index set id"))
}

/// Every page of `kind` (for one index or set) at one catalog revision.
fn pages(
    cx: &mut Context,
    control: &ServiceControl,
    kind: CatalogKind,
    index_id: Option<IndexId>,
    project_id: Option<QueryProjectId>,
    revision: CatalogRevision,
    output: &mut CatalogOutput,
) -> Result<Vec<CatalogItem>, u8> {
    let mut after: Option<CatalogCursor> = None;
    let mut items = Vec::new();
    loop {
        let method = ControlMethod::CatalogPage {
            request: CatalogPageRequest {
                kind,
                index_id,
                project_id,
                after: after.clone(),
                expected_catalog_revision: Some(revision),
                limit: MAX_SELECTION,
                max_bytes: MAX_PAGE_BYTES,
            },
        };
        let page = match request(cx, control, method)? {
            ControlResponse::CatalogPage { page, .. } => page,
            other => return Err(output.response(cx, other).max(1)),
        };
        if page.revision != revision {
            return Err(fail(
                cx,
                &refused(
                    "catalog_changed",
                    "the catalog changed while it was read; run the command again",
                ),
            ));
        }
        items.extend(page.items);
        match page.continuation {
            Some(next)
                if after
                    .as_ref()
                    .is_none_or(|previous| previous.after < next.after) =>
            {
                after = Some(next);
            }
            Some(_) => {
                return Err(fail(
                    cx,
                    &refused("catalog_changed", "catalog continuation did not advance"),
                ));
            }
            None => return Ok(items),
        }
    }
}

/// The membership scope that reads all of `index`: one whole-subtree atom per
/// enabled source root of that index, as index setup and the admin's Make
/// readable build it.
fn whole_scope(index: IndexId, sources: &[CatalogSource]) -> Vec<ScopeAtom> {
    sources
        .iter()
        .filter(|source| source.index_id == index && source.enabled)
        .map(|source| ScopeAtom {
            source_root_id: source.id,
            kind: PathScope::Subtree,
            path: String::new(),
        })
        .collect()
}

/// `set-create --index` (U104): read each whole scope at one revision and
/// add the memberships using reviewed changes. A failed add discards a set
/// created by this run while its last confirmed catalog revision still holds.
fn set_create_with(
    cx: &mut Context,
    selection: &Selection,
    name: String,
    indexes: Vec<String>,
    apply: ApplyArgs,
    output: &mut CatalogOutput,
) -> Result<u8, u8> {
    // Pure caller validation must precede automatic service admission: invalid
    // local input cannot probe/start an installation or change its failure.
    let mut ids: Vec<IndexId> = Vec::new();
    for text in indexes {
        let id = parse(cx, "--index", Some(text))?.ok_or(2u8)?;
        if ids.contains(&id) {
            return Err(usage(cx, &format!("--index {id} is named twice")));
        }
        ids.push(id);
    }
    let control = control(cx, selection, apply.runtime_dir)?;
    let revision = current_revision(cx, &control, output)?;
    let mut scopes = Vec::new();
    for index in &ids {
        let sources = pages(
            cx,
            &control,
            CatalogKind::Sources,
            Some(*index),
            None,
            revision,
            output,
        )?
        .into_iter()
        .filter_map(|item| match item {
            CatalogItem::Source(source) => Some(source),
            _ => None,
        })
        .collect::<Vec<_>>();
        let scope = whole_scope(*index, &sources);
        if scope.is_empty() {
            return Err(fail(
                cx,
                &refused(
                    "index_set_scope_empty",
                    &format!(
                        "index {index} has no enabled source root, so a membership would grant nothing"
                    ),
                ),
            ));
        }
        scopes.push((*index, scope));
    }
    // Only an EMPTY set with this name is reused (one an interrupted run
    // left); a set that already holds indexes is never merged into.
    let mut reused = None;
    for item in pages(
        cx,
        &control,
        CatalogKind::Projects,
        None,
        None,
        revision,
        output,
    )? {
        let CatalogItem::Project(project) = item else {
            continue;
        };
        if project.name != name {
            continue;
        }
        let members = pages(
            cx,
            &control,
            CatalogKind::Memberships,
            None,
            Some(project.id),
            revision,
            output,
        )?;
        if members.is_empty() {
            reused = Some(project);
            break;
        }
    }
    let created = reused.is_none();
    let mut revision = revision;
    let (id, mut scope_revision) = match reused {
        Some(project) => {
            let code = output.reused(
                cx,
                IndexSetReused {
                    id: project.id,
                    name: name.clone(),
                },
            );
            if code != 0 {
                return Ok(code);
            }
            (project.id, project.scope_revision)
        }
        None => {
            let id = new_set_id(cx)?;
            let operation = CatalogOperation::CreateProject {
                id,
                name: name.clone(),
            };
            let next = revision.next().map_err(|_| usage(cx, "catalog revision"))?;
            let (code, applied) =
                reviewed_at(cx, &control, revision, operation, apply.yes, None, output)?;
            if code != 0 || !applied {
                return Ok(if apply.yes { code.max(1) } else { code });
            }
            revision = next;
            (id, CatalogRevision::INITIAL)
        }
    };
    if !apply.yes {
        return Ok(0);
    }
    for (index, scope) in scopes {
        let operation = CatalogOperation::SetMembership {
            membership: Membership {
                project_id: id,
                index_id: index,
                revision: CatalogRevision::INITIAL,
                scope,
            },
            expected_scope_revision: scope_revision,
            expected_membership_revision: None,
        };
        let outcome = (|| {
            let next_revision = revision.next().map_err(|_| usage(cx, "catalog revision"))?;
            let next_scope = scope_revision
                .next()
                .map_err(|_| usage(cx, "scope revision"))?;
            match reviewed_at(cx, &control, revision, operation, true, None, output)? {
                (0, true) => Ok((next_revision, next_scope)),
                (code, _) => Err(code.max(1)),
            }
        })();
        match outcome {
            Ok((next_revision, next_scope)) => {
                revision = next_revision;
                scope_revision = next_scope;
            }
            Err(code) => {
                if created {
                    let rollback = CatalogOperation::DeleteProject {
                        id,
                        expected_definition_revision: CatalogRevision::INITIAL,
                        expected_scope_revision: scope_revision,
                        expected_defaults_revision: CatalogRevision::INITIAL,
                    };
                    if !matches!(
                        reviewed_at(cx, &control, revision, rollback, true, Some(&name), output),
                        Ok((0, true))
                    ) {
                        fail(
                            cx,
                            &refused(
                                "index_set_cleanup_incomplete",
                                &format!(
                                    "cleanup of the newly created set {id} could not be confirmed"
                                ),
                            ),
                        );
                    }
                }
                return Err(code);
            }
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn unknown_apply_outcome_replays_the_same_request_until_a_receipt() {
        use airk_core::service::ControlResponse;
        use std::time::Instant;
        let failure = |code: &str| ControlResponse::Failure { code: code.into() };
        let far = Instant::now() + std::time::Duration::from_secs(30);
        // Two unknown outcomes, then the saved answer: three identical sends.
        // The first is unbounded; each replay's wait ends at the deadline.
        let mut replies = vec![
            failure("registry_response_unknown_retry_with_key"),
            failure("registry_response_unknown_retry_with_key"),
            failure("fixture_saved_answer"),
        ]
        .into_iter();
        let mut bounds = Vec::new();
        let last = super::replay_unknown_apply(
            |until| -> Result<_, ()> {
                bounds.push(until);
                Ok(replies.next().expect("no extra replay"))
            },
            far,
            Instant::now,
            |_| {},
        )
        .unwrap();
        assert_eq!(bounds, vec![None, Some(far), Some(far)]);
        assert!(
            matches!(last, ControlResponse::Failure { code } if code == "fixture_saved_answer")
        );
        // Any other refusal is final and never resent.
        for code in ["registry_busy", "catalog_changed", "confirmation_mismatch"] {
            let mut sends = 0;
            let last = super::replay_unknown_apply(
                |_| -> Result<_, ()> {
                    sends += 1;
                    Ok(failure(code))
                },
                far,
                Instant::now,
                |_| {},
            )
            .unwrap();
            assert_eq!(sends, 1, "{code}");
            assert!(matches!(last, ControlResponse::Failure { code: got } if got == code));
        }
        // The budget bounds an outcome that stays unknown.
        let mut sends = 0;
        let last = super::replay_unknown_apply(
            |_| -> Result<_, ()> {
                sends += 1;
                Ok(failure("registry_response_unknown_retry_with_key"))
            },
            Instant::now(),
            Instant::now,
            |_| {},
        )
        .unwrap();
        assert_eq!(sends, 1);
        assert!(matches!(last, ControlResponse::Failure { code }
            if code == "registry_response_unknown_retry_with_key"));
    }

    #[test]
    fn unknown_apply_replay_never_starts_or_runs_past_the_deadline() {
        use airk_core::service::ControlResponse;
        use std::{
            cell::Cell,
            time::{Duration, Instant},
        };
        let unknown = || ControlResponse::Failure {
            code: "registry_response_unknown_retry_with_key".into(),
        };
        let start = Instant::now();
        let deadline = start + Duration::from_secs(15);
        // A pause that overruns: the scheduler wakes the CLI past the deadline.
        let now = Cell::new(start);
        let mut sends = 0;
        let last = super::replay_unknown_apply(
            |_| -> Result<_, ()> {
                sends += 1;
                Ok(unknown())
            },
            deadline,
            || now.get(),
            |_| now.set(deadline + Duration::from_millis(1)),
        )
        .unwrap();
        assert_eq!(sends, 1, "no replay after an overrun pause");
        assert!(matches!(last, ControlResponse::Failure { code }
            if code == "registry_response_unknown_retry_with_key"));
        // A replay whose bounded wait expires keeps the outcome unknown; it is
        // not reported as a transport failure and nothing is sent after it.
        let now = Cell::new(start);
        let mut bounds = Vec::new();
        let last = super::replay_unknown_apply(
            |until| -> Result<_, &str> {
                bounds.push(until);
                if until.is_none() {
                    return Ok(unknown());
                }
                now.set(deadline);
                Err("fixture_wait_expired")
            },
            deadline,
            || now.get(),
            |pause| now.set(now.get() + pause),
        )
        .unwrap();
        assert_eq!(bounds, vec![None, Some(deadline)]);
        assert!(matches!(last, ControlResponse::Failure { code }
            if code == "registry_response_unknown_retry_with_key"));
        // A replay error before the deadline is still reported.
        let now = Cell::new(start);
        let error = super::replay_unknown_apply(
            |until| -> Result<_, &str> {
                match until {
                    None => Ok(unknown()),
                    Some(_) => Err("fixture_service_unavailable"),
                }
            },
            deadline,
            || now.get(),
            |pause| now.set(now.get() + pause),
        )
        .err();
        assert_eq!(error, Some("fixture_service_unavailable"));
    }

    use super::{collection_from, whole_scope};
    use airk_core::{
        catalog_management::CatalogSource,
        identity::Incarnation,
        index_catalog::{IndexId, PathScope, ScopeAtom, SourceRootId},
    };

    #[test]
    fn a_new_membership_reads_every_enabled_root_of_its_index_whole() {
        let index: IndexId = "idx_01010101010101010101010101010101".parse().unwrap();
        let other: IndexId = "idx_02020202020202020202020202020202".parse().unwrap();
        let root = |byte: u8| SourceRootId::from_identity(Incarnation::from_bytes([byte; 16]));
        let source = |id: u8, of: IndexId, enabled: bool| CatalogSource {
            id: root(id),
            index_id: of,
            canonical_path: format!("/src/{id}"),
            owner: id == 3,
            enabled,
            aliases: Vec::new(),
        };
        let sources = [
            source(3, index, true),
            source(4, index, false),
            source(5, other, true),
            source(6, index, true),
        ];
        let whole = |id: u8| ScopeAtom {
            source_root_id: root(id),
            kind: PathScope::Subtree,
            path: String::new(),
        };
        assert_eq!(whole_scope(index, &sources), vec![whole(3), whole(6)]);
        assert_eq!(whole_scope(index, &sources[1..3]), Vec::<ScopeAtom>::new());
    }

    fn folder_draft() -> anyhow::Result<super::IndexSetupDraft> {
        use airk_core::{
            catalog_setup::{IndexSetupRequest, SetupSource, SetupStorageAction},
            identity::Sha256Digest,
            service::{ProjectRegistration, RequestKey},
        };

        let root = "/fixture/source";
        super::IndexSetupDraft::new(
            IndexSetupRequest {
                caller: Incarnation::from_bytes([1; 16]),
                key: RequestKey {
                    namespace: Incarnation::from_bytes([2; 16]),
                    epoch: 3,
                    nonce: Incarnation::from_bytes([4; 16]),
                },
                expected_catalog_revision: 1_u64.try_into()?,
                name: "Fixture".into(),
                registration: ProjectRegistration::new(
                    root.into(),
                    "/fixture/storage".into(),
                    "fixture".into(),
                )?,
                sources: vec![SetupSource {
                    canonical_path: root.into(),
                    aliases: Vec::new(),
                    owner: true,
                }],
                setup_watch: false,
            },
            SetupStorageAction::CreateMissingLeaf,
            Sha256Digest::from_bytes([5; 32]),
        )
    }

    #[test]
    fn trim_folder_draft_preserves_supported_wrappers_and_rejects_invalid_reviews()
    -> anyhow::Result<()> {
        let draft = folder_draft()?;
        for value in [
            serde_json::to_value(&draft)?,
            serde_json::json!({"status": "catalog_index_setup_draft", "draft": draft}),
            serde_json::json!({"status": "catalog_index_setup", "draft": {"draft": draft}}),
        ] {
            assert_eq!(
                super::parse_setup_draft(&serde_json::to_vec(&value)?),
                Ok(draft.clone())
            );
        }
        assert_eq!(
            super::parse_setup_draft(b"{"),
            Err("--draft-file is not JSON")
        );
        let mut draft = draft;
        draft.schema = 0;
        assert_eq!(
            super::parse_setup_draft(&serde_json::to_vec(&draft)?),
            Err("--draft-file holds an invalid index setup draft")
        );
        Ok(())
    }

    fn run_isolated_folder(args: &[&str]) -> (u8, Vec<u8>, Vec<u8>) {
        use super::super::Io;
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let mut io = Io {
            read_attempt: None,
            stdin: &mut std::io::empty(),
            stdout: &mut stdout,
            stderr: &mut stderr,
            full_responses: false,
            window: None,
        };
        let code = crate::install::with_fixture_discovery(
            || panic!("explicit folder target must never discover an installation"),
            || {
                super::super::online_admission::with_probe(
                    |_| panic!("explicit folder target must never enter automatic admission"),
                    || {
                        crate::cli::run(
                            std::iter::once("airk")
                                .chain(args.iter().copied())
                                .map(Into::into)
                                .collect(),
                            &mut io,
                        )
                    },
                )
            },
        );
        (code, stdout, stderr)
    }

    #[test]
    fn trim_folder_explicit_control_never_uses_installed_fallback() -> anyhow::Result<()> {
        let scratch = tempfile::tempdir()?;
        let control = scratch.path().join("absent-control");
        let control_text = control.to_str().unwrap();
        let prefix = ["--service-runtime-dir", control_text, "folder"];
        let add = ["add", "Fixture", "--name", "Fixture"];
        let (code, stdout, stderr) = run_isolated_folder(&[prefix.as_slice(), &add].concat());
        assert_eq!(code, 2);
        assert!(stdout.is_empty());
        assert!(String::from_utf8(stderr)?.contains("requires --storage or --data-dir"));
        let (code, _, stderr) =
            run_isolated_folder(&[prefix.as_slice(), &["add", "Fixture", "--name", ""]].concat());
        assert_eq!(code, 2);
        assert!(String::from_utf8(stderr)?.contains("invalid folder name"));
        let storage = scratch.path().join("isolated-storage");
        let (code, _, _) = run_isolated_folder(
            &[
                prefix.as_slice(),
                &add,
                &["--storage", storage.to_str().unwrap()],
            ]
            .concat(),
        );
        assert_eq!(code, super::ExitClass::ServiceMissing.code());

        let file = scratch.path().join("setup-draft.json");
        std::fs::write(&file, serde_json::to_vec(&folder_draft()?)?)?;
        for command in ["approve", "receipt"] {
            let (code, stdout, _) = run_isolated_folder(
                &[
                    prefix.as_slice(),
                    &[command, "--draft-file", file.to_str().unwrap()],
                ]
                .concat(),
            );
            assert_eq!(code, super::ExitClass::ServiceMissing.code(), "{command}");
            assert!(stdout.is_empty(), "{command}");
        }
        assert!(!control.exists());
        assert!(!storage.exists());
        Ok(())
    }

    #[test]
    fn trim_folder_draft_refuses_nonregular_and_oversize_files_before_admission()
    -> anyhow::Result<()> {
        let scratch = tempfile::tempdir()?;
        let control = scratch.path().join("absent-control");
        let prefix = [
            "--service-runtime-dir",
            control.to_str().unwrap(),
            "folder",
            "approve",
            "--draft-file",
        ];
        let base = scratch.path().to_str().unwrap();
        let (code, _, stderr) = run_isolated_folder(&[prefix.as_slice(), &[base]].concat());
        assert_eq!(code, 2);
        assert!(String::from_utf8(stderr)?.contains("regular file"));

        let file = scratch.path().join("large-draft.json");
        std::fs::File::create(&file)?
            .set_len(airk_core::service::MAX_CONTROL_REQUEST_BYTES as u64 + 1)?;
        let (code, _, stderr) =
            run_isolated_folder(&[prefix.as_slice(), &[file.to_str().unwrap()]].concat());
        assert_eq!(code, 2);
        assert!(String::from_utf8(stderr)?.contains("exceeds byte budget"));
        Ok(())
    }

    #[test]
    fn trim_folder_receipt_distinguishes_absence_match_and_mismatched_request() -> anyhow::Result<()>
    {
        use super::super::{Context, Io, Output};
        use airk_core::catalog_setup::{IndexSetupReceipt, SetupStage};
        use airk_core::identity::Sha256Digest;
        use airk_core::service::ControlResponse;

        let draft = folder_draft()?;
        let fid = Incarnation::from_bytes([6; 16]);
        let receipt = IndexSetupReceipt {
            schema: 1,
            operation_id: fid,
            request: draft.request.clone(),
            request_digest: draft.request.identity()?,
            index_id: IndexId::from_identity(fid),
            source_ids: vec![SourceRootId::from_identity(fid)],
            stage: SetupStage::Reserved,
            catalog_revision: 1_u64.try_into()?,
            source_revision: 1_u64.try_into()?,
            preparation: None,
            completion: None,
            legacy_adoption: None,
        };
        let mut different_request = receipt.clone();
        different_request.request.name = "Other folder".into();
        different_request.request_digest = different_request.request.identity()?;
        let mut bad_digest = receipt.clone();
        bad_digest.request_digest = Sha256Digest::from_bytes([7; 32]);
        for (value, expected) in [
            (None, 0),
            (Some(receipt), 0),
            (Some(different_request), 1),
            (Some(bad_digest), 1),
        ] {
            let response = ControlResponse::CatalogIndexSetupReceipt { receipt: value };
            let native = serde_json::to_value(&response)?;
            let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
            let mut io = Io {
                read_attempt: None,
                stdin: &mut std::io::empty(),
                stdout: &mut stdout,
                stderr: &mut stderr,
                full_responses: false,
                window: None,
            };
            let mut cx = Context {
                output: Output::Json,
                io: &mut io,
            };
            let code = super::print_folder_receipt(&mut cx, &draft, &response);
            if expected == 0 {
                assert_eq!(code, 0);
                assert_eq!(
                    serde_json::from_slice::<serde_json::Value>(&stdout)?,
                    native
                );
                assert!(stderr.is_empty());
            } else {
                assert_eq!(code, super::ExitClass::Refused.code());
                let error: serde_json::Value = serde_json::from_slice(&stderr)?;
                assert_eq!(error["code"], "index_setup_receipt_mismatch");
                assert_eq!(error["native"], native);
                assert!(stdout.is_empty());
            }
        }
        Ok(())
    }

    #[test]
    fn setup_unknown_prints_reconciliation_guidance_and_keeps_json() -> anyhow::Result<()> {
        use super::super::{Context, Io, Output};
        use super::print_setup_apply;
        use airk_core::{
            identity::Sha256Digest,
            service::{ControlResponse, RequestKey},
        };

        let response = ControlResponse::CatalogOutcomeUnknown {
            code: "catalog_index_setup_outcome_unknown".into(),
            caller: Incarnation::from_bytes([1; 16]),
            key: RequestKey {
                namespace: Incarnation::from_bytes([2; 16]),
                epoch: 3,
                nonce: Incarnation::from_bytes([4; 16]),
            },
            request_digest: Sha256Digest::from_bytes([5; 32]),
            observation: None,
        };
        for (output, guidance, expected_command) in [
            (
                Output::Text,
                super::SETUP_OUTCOME_GUIDANCE,
                "airk service rpc",
            ),
            (
                Output::Json,
                super::SETUP_OUTCOME_GUIDANCE,
                "airk library list --all",
            ),
            (
                Output::Text,
                super::FOLDER_OUTCOME_GUIDANCE,
                "airk folder receipt --draft-file",
            ),
            (
                Output::Json,
                super::FOLDER_OUTCOME_GUIDANCE,
                "airk folder receipt --draft-file",
            ),
        ] {
            let mut stdout = Vec::new();
            let mut stderr = Vec::new();
            let mut io = Io {
                read_attempt: None,
                stdin: &mut std::io::empty(),
                stdout: &mut stdout,
                stderr: &mut stderr,
                full_responses: false,
                window: None,
            };
            let mut cx = Context {
                output,
                io: &mut io,
            };
            assert_eq!(print_setup_apply(&mut cx, &response, guidance), 6);

            let native: serde_json::Value = serde_json::from_slice(&stdout)?;
            assert_eq!(
                native,
                serde_json::json!({
                    "status": "catalog_outcome_unknown",
                    "code": "catalog_index_setup_outcome_unknown",
                    "caller": "01".repeat(16),
                    "key": {"namespace": "02".repeat(16), "epoch": 3, "nonce": "04".repeat(16)},
                    "request_digest": "05".repeat(32)
                })
            );
            let message = match output {
                Output::Text => String::from_utf8(stderr)?,
                Output::Json => {
                    let error: serde_json::Value = serde_json::from_slice(&stderr)?;
                    assert_eq!(error["class"], "outcome_unknown");
                    assert_eq!(error["native"], native);
                    error["message"].as_str().unwrap().to_owned()
                }
            };
            assert!(message.contains(expected_command), "{message}");
        }
        Ok(())
    }

    #[test]
    fn collections_follow_the_name() {
        assert_eq!(collection_from("My Docs (2026)"), "my-docs-2026");
        assert_eq!(collection_from("  AIRK  "), "airk");
        assert_eq!(collection_from("!!!"), "index");
    }
}
