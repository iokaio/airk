// SPDX-License-Identifier: Apache-2.0
//! `airk folder`: the folders in the library, their setup and their settings.
use super::{
    super::{
        Context, Selection,
        printed::{Shell, next_page},
        reads,
    },
    Answer, Catalog, JsonOutput, Native, Outcome, Pages, connect, finish,
    generated::{GeneratedEdit, GeneratedOptions},
    index, internal, refused,
    review::{self, Change, Edit, ReviewOptions, SetupChange, Step, Terminal},
    shown_path, value,
};
use crate::contract::{
    literal::literal,
    markdown::total_text,
    reads::{ScopeOptions, location_selector, parse_timeout},
    reply::{CliFailure, NativeData},
};
use airk_core::{
    agent_availability::AgentAvailability,
    catalog_management::{CatalogOperation, CatalogSource},
    catalog_setup::{IndexMoveSelection, IndexSetupSelection, SetupExclusionSelection},
    catalog_source_draft::SourceMutationSelection,
    index_catalog::{IndexDefinition, IndexId, PathScope, ScopeAtom, SourceRootId, label},
    location_selection::Location,
    location_tree::{
        LocationKind, LocationTreeInput, LocationTreeReply, MAX_TREE_DEPTH, MAX_TREE_ROWS,
        RowCoverage, TREE_ROWS, TreeRoot, split,
    },
    service::{ControlMethod, ControlResponse},
};
use clap::Subcommand;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
pub(in crate::cli) enum FolderCommand {
    /// List every folder in the library.
    List {
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Show one folder, its source roots and what MCP clients may read.
    Show {
        /// The folder's name or stable ID.
        folder: String,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Add a folder to the library and index it.
    ///
    /// AIRK keeps the index current after edits unless --watch is off.
    Add(AddFolder),
    /// Change one thing about a folder: its name, watching, an excluded path,
    /// generated files, the storage of its index or MCP access.
    Edit(Box<EditFolder>),
    /// Remove a folder from the library. Your files and the stored index stay on disk.
    Remove {
        /// The folder's name or stable ID.
        folder: String,
        #[command(flatten)]
        review: ReviewOptions,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Show the indexed directories and repositories of a scope.
    Tree(TreeCommand),
}

#[derive(clap::Args)]
pub(in crate::cli) struct AddFolder {
    /// The folder on disk.
    path: PathBuf,
    /// The name shown in AIRK.
    #[arg(long)]
    name: String,
    /// Where AIRK keeps the index (default: the installation's data folder).
    #[arg(long, value_name = "PATH")]
    storage: Option<PathBuf>,
    /// Leave this path of the folder out of the index (repeatable). End it with / for a directory.
    #[arg(long, value_name = "PATH")]
    exclude: Vec<String>,
    #[command(flatten)]
    generated: GeneratedOptions,
    /// Keep the index current after edits.
    #[arg(long, value_parser = ["on", "off"], default_value = "on")]
    watch: String,
    #[command(flatten)]
    review: ReviewOptions,
    #[command(flatten)]
    output: JsonOutput,
}

/// What the private I4 journey may add: its own source and storage.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
impl AddFolder {
    pub(in crate::cli) fn is_unwatched(&self, source: &Path, data: &Path) -> bool {
        self.path == source
            && self.watch == "off"
            && self.storage.as_deref().is_none_or(|path| path == data)
    }

    pub(in crate::cli) fn default_storage(&mut self, data: &Path) {
        self.storage.get_or_insert_with(|| data.to_owned());
    }
}

#[derive(clap::Args)]
pub(in crate::cli) struct EditFolder {
    /// The folder's name or stable ID.
    folder: String,
    /// Give the folder a new name.
    #[arg(long, value_name = "NAME")]
    rename: Option<String>,
    /// Leave this path out of the index. End it with / for a directory. Repeatable only with --replace-size-exclusion.
    #[arg(long, value_name = "PATH")]
    exclude: Vec<String>,
    /// Index this folder again, which AIRK left out because of a size limit, and leave out the --exclude paths instead (repeatable). A folder above several of them stands for all of them.
    #[arg(long, value_name = "DIRECTORY", requires = "exclude")]
    replace_size_exclusion: Vec<String>,
    #[command(flatten)]
    generated: GeneratedOptions,
    /// Leave out the generated files of this directory again (repeatable). Write it as the index status shows it.
    #[arg(long, value_name = "DIRECTORY")]
    stop_keeping_generated: Vec<String>,
    /// Keep the index in this empty or new folder. AIRK builds it again there.
    #[arg(long, value_name = "PATH")]
    storage: Option<PathBuf>,
    /// Keep the index current after edits. Needs no review.
    #[arg(long, value_parser = ["on", "off"])]
    watch: Option<String>,
    /// Let MCP clients read this folder.
    #[arg(long, value_parser = ["on", "off"])]
    mcp: Option<String>,
    /// Withhold this directory from MCP clients (repeatable).
    #[arg(long, value_name = "DIRECTORY")]
    mcp_exclude: Vec<String>,
    /// Stop withholding this directory from MCP clients (repeatable).
    #[arg(long, value_name = "DIRECTORY")]
    mcp_remove_exclusion: Vec<String>,
    #[command(flatten)]
    review: ReviewOptions,
    #[command(flatten)]
    output: JsonOutput,
}

#[derive(clap::Args)]
pub(in crate::cli) struct TreeCommand {
    #[command(flatten)]
    scope: ScopeOptions,
    /// Show what lies below this directory: PATH or FOLDER:PATH.
    #[arg(long, value_name = "DIRECTORY")]
    parent: Option<String>,
    /// Show detected repositories only, at any depth.
    #[arg(long)]
    repos_only: bool,
    /// Levels below each start, 1 to 16.
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..=i64::from(MAX_TREE_DEPTH)))]
    depth: u32,
    /// Rows on one page, 1 to 500.
    #[arg(long, default_value_t = TREE_ROWS, value_parser = clap::value_parser!(u32).range(1..=i64::from(MAX_TREE_ROWS)))]
    limit: u32,
    /// Continue after the page that printed this token.
    #[arg(long = "continue", value_name = "TOKEN")]
    continuation: Option<String>,
    /// Lower the time limit, such as 500ms, 30s or 2m (at most 120s).
    #[arg(long, value_name = "DURATION")]
    timeout: Option<String>,
    #[command(flatten)]
    output: JsonOutput,
}

pub(in crate::cli) fn run(cx: &mut Context, selection: &Selection, command: FolderCommand) -> u8 {
    match command {
        FolderCommand::List { output } => {
            let outcome = connect(selection).and_then(|native| list(&native));
            finish(cx, "folder list", output, outcome)
        }
        FolderCommand::Show { folder, output } => {
            let outcome = connect(selection).and_then(|native| show(&native, &folder));
            finish(cx, "folder show", output, outcome)
        }
        FolderCommand::Add(command) => {
            let output = command.output;
            let outcome = add(cx, selection, command);
            finish(cx, "folder add", output, outcome)
        }
        FolderCommand::Edit(command) => {
            let output = command.output;
            let outcome = edit(cx, selection, *command);
            finish(cx, "folder edit", output, outcome)
        }
        FolderCommand::Remove {
            folder,
            review,
            output,
        } => {
            let outcome = remove(cx, selection, &folder, &review, output);
            finish(cx, "folder remove", output, outcome)
        }
        FolderCommand::Tree(command) => {
            let output = command.output;
            let outcome = tree(cx, selection, command);
            finish(cx, "folder tree", output, outcome)
        }
    }
}

/// One folder with everything the library keeps about it.
fn row(
    index: &IndexDefinition,
    sources: &[CatalogSource],
    availability: Option<&AgentAvailability>,
) -> Result<Value, CliFailure> {
    Ok(json!({
        "index": value(index)?,
        "sources": value(&sources)?,
        "availability": value(&availability)?,
    }))
}

pub(super) fn list(native: &dyn Native) -> Outcome {
    let library = Catalog::read(native)?;
    let mut pages = Pages::at(native, library.revision);
    let availability = pages.availability()?;
    let (mut rows, mut text) = (Vec::new(), String::new());
    for index in library.folders() {
        let sources = pages.sources(index.id)?;
        let access = availability.get(&index.id);
        rows.push(row(index, &sources, access)?);
        text.push_str(&format!(
            "{}  {}  {}{}\n",
            index.name,
            index.id,
            shown_path(&index.backing.root),
            if access.is_some_and(|access| access.enabled) {
                "  MCP on"
            } else {
                ""
            }
        ));
    }
    if text.is_empty() {
        text = "No folders. Add one with: airk folder add <path> --name <name>".into();
    }
    Answer::new(
        json!({"catalog_revision": library.revision, "folders": rows}),
        text,
    )
}

pub(super) fn show(native: &dyn Native, name: &str) -> Outcome {
    let library = Catalog::read(native)?;
    let index = library.folder(name)?;
    let mut pages = Pages::at(native, library.revision);
    let sources = pages.sources(index.id)?;
    let availability = pages.availability()?;
    let access = availability.get(&index.id);
    let mut text = format!(
        "{} ({})\n  Path: {}{}\n  Storage: {}{}\n",
        index.name,
        index.id,
        shown_path(&index.backing.root),
        gone(&index.backing.root),
        shown_path(&index.backing.data_root),
        gone(&index.backing.data_root)
    );
    for source in sources.iter().filter(|source| !source.owner) {
        text.push_str(&format!(
            "  Also: @{} {}{}{}\n",
            source.aliases.first().map_or("", String::as_str),
            shown_path(&source.canonical_path),
            gone(&source.canonical_path),
            if source.enabled { "" } else { " (off)" }
        ));
    }
    text.push_str(&format!("  MCP access: {}\n", access_text(access)));
    Answer::new(
        json!({
            "catalog_revision": library.revision,
            "folder": row(index, &sources, access)?,
        }),
        text,
    )
}

/// Says that a registered directory is not there now. The folder keeps its
/// place in the library until its owner removes it or brings it back.
fn gone(path: &str) -> &'static str {
    if std::path::Path::new(path)
        .try_exists()
        .is_ok_and(|exists| !exists)
    {
        " (not found)"
    } else {
        ""
    }
}

/// What MCP clients may read, in words.
pub(super) fn access_text(access: Option<&AgentAvailability>) -> String {
    let Some(access) = access.filter(|access| access.enabled) else {
        return "off".into();
    };
    let mut text = String::from("on");
    if !access.exclusions.is_empty() {
        let withheld: Vec<_> = access
            .exclusions
            .iter()
            .map(|row| row.at.path.as_str())
            .collect();
        text.push_str(&format!(", without {}", withheld.join(", ")));
    }
    if access.review.is_some() {
        text.push_str(" (needs a new review)");
    }
    text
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

fn named(option: &str, name: &str) -> Result<(), CliFailure> {
    label(name).map_err(|error| {
        CliFailure::usage(
            "invalid_name",
            &format!("{option} is not a valid name: {error}."),
        )
    })
}

fn absolute(option: &str, path: &Path) -> Result<String, CliFailure> {
    std::path::absolute(path)
        .ok()
        .and_then(|path| path.to_str().map(str::to_owned))
        .ok_or_else(|| {
            CliFailure::usage(
                "invalid_argument",
                &format!("{option} is not a usable path."),
            )
        })
}

fn add(cx: &mut Context, selection: &Selection, command: AddFolder) -> Outcome {
    named("--name", &command.name)?;
    let root = absolute("The folder", &command.path)?;
    let storage = command
        .storage
        .as_deref()
        .map(|path| absolute("--storage", path))
        .transpose()?;
    let exclusions = command
        .exclude
        .iter()
        .map(|path| setup_exclusion(path))
        .collect::<Result<Vec<_>, _>>()?;
    let generated_files = command.generated.setup()?;
    let step = command.review.step(super::can_ask(cx, command.output))?;
    let change = Change {
        command: "folder add",
        typed: json!({
            "path": root, "name": command.name, "storage": storage, "watch": command.watch,
            "exclude": command.exclude, "generated": command.generated.typed(),
        }),
    };
    let automatic_collection = storage.is_none();
    let (native, data_root) = match storage {
        Some(storage) => (connect(selection)?, storage),
        None if selection.control.is_some() => {
            return Err(CliFailure::usage(
                "invalid_argument",
                "With an explicit service control directory, name the index storage with --storage.",
            ));
        }
        // The installation's own record names the default storage, so this
        // takes the full check of the installation first.
        None => super::super::installed_data(selection)?,
    };
    let mut terminal = Terminal {
        input: cx.io.stdin,
        output: cx.io.stdout,
    };
    review::setup(&native, &change, step, &mut terminal, |key, revision| {
        Ok(SetupChange {
            automatic_collection,
            method: ControlMethod::CatalogIndexSetupDraft {
                selection: IndexSetupSelection {
                    key,
                    expected_catalog_revision: revision,
                    collection: collection_from(&command.name),
                    name: command.name,
                    primary_root: root,
                    data_root,
                    additional_roots: Vec::new(),
                    setup_watch: command.watch == "on",
                    exclusions,
                    generated_files,
                },
            },
            from: None,
        })
    })
}

/// A path that a new folder leaves out from the start. The service checks it
/// against the folder on disk.
pub(super) fn setup_exclusion(path: &str) -> Result<SetupExclusionSelection, CliFailure> {
    let below = spelled("--exclude", path)?;
    if below.contains(['*', '?']) {
        return Err(CliFailure::usage(
            "invalid_location",
            "--exclude takes the exact path of one file or directory. Patterns belong in a .airkignore file.",
        )
        .with_hint("airk help index-exclude"));
    }
    Ok(SetupExclusionSelection {
        root: None,
        kind: reach(path),
        path: below.to_owned(),
    })
}

/// A path that ends with `/` is a directory with everything below it.
fn reach(path: &str) -> PathScope {
    if path.ends_with('/') {
        PathScope::Subtree
    } else {
        PathScope::Exact
    }
}

/// The one change an edit makes.
enum FolderEdit {
    Rename(String),
    Exclude(String),
    /// Take back what AIRK left out for size, and leave out these paths.
    Replace {
        removed: Vec<String>,
        added: Vec<String>,
    },
    Generated(GeneratedEdit),
    /// The absolute path of the new storage.
    Storage(String),
    Watch(bool),
    Mcp {
        enabled: Option<bool>,
        add: Vec<String>,
        remove: Vec<String>,
    },
}

impl EditFolder {
    fn change(&self) -> Result<FolderEdit, CliFailure> {
        let mcp = self.mcp.is_some()
            || !self.mcp_exclude.is_empty()
            || !self.mcp_remove_exclusion.is_empty();
        let generated = self.generated.given() || !self.stop_keeping_generated.is_empty();
        let kinds = usize::from(self.rename.is_some())
            + usize::from(!self.exclude.is_empty())
            + usize::from(generated)
            + usize::from(self.storage.is_some())
            + usize::from(self.watch.is_some())
            + usize::from(mcp);
        if kinds != 1 {
            return Err(CliFailure::usage(
                "invalid_argument",
                "Make one change at a time: --rename, --exclude, --storage, --watch, the options for generated files together, or the --mcp options together.",
            )
            .with_hint("airk folder edit <folder> --rename <name> --preview"));
        }
        if let Some(name) = &self.rename {
            named("--rename", name)?;
            return Ok(FolderEdit::Rename(name.clone()));
        }
        for path in &self.exclude {
            spelled("--exclude", path)?;
        }
        for path in &self.replace_size_exclusion {
            spelled("--replace-size-exclusion", path)?;
        }
        match self.exclude.as_slice() {
            [] => {}
            added if !self.replace_size_exclusion.is_empty() => {
                return Ok(FolderEdit::Replace {
                    removed: self.replace_size_exclusion.clone(),
                    added: added.to_vec(),
                });
            }
            [path] => return Ok(FolderEdit::Exclude(path.clone())),
            _ => {
                return Err(CliFailure::usage(
                    "invalid_argument",
                    "Leave out one path at a time. Only --replace-size-exclusion takes several --exclude options.",
                ));
            }
        }
        if generated {
            return (self.generated)
                .edit(&self.stop_keeping_generated)
                .map(FolderEdit::Generated);
        }
        if let Some(path) = &self.storage {
            return absolute("--storage", path).map(FolderEdit::Storage);
        }
        if let Some(watch) = &self.watch {
            if self.review.given() {
                return Err(CliFailure::usage(
                    "invalid_argument",
                    "--watch applies at once and takes no review option.",
                ));
            }
            return Ok(FolderEdit::Watch(watch == "on"));
        }
        for path in self.mcp_exclude.iter().chain(&self.mcp_remove_exclusion) {
            spelled("--mcp-exclude", path)?;
        }
        Ok(FolderEdit::Mcp {
            enabled: self.mcp.as_ref().map(|mcp| mcp == "on"),
            add: self.mcp_exclude.clone(),
            remove: self.mcp_remove_exclusion.clone(),
        })
    }
}

/// A path as the index spells it, without the `/` that marks a directory.
/// `.` is the folder itself.
pub(super) fn spelled<'a>(option: &str, value: &'a str) -> Result<&'a str, CliFailure> {
    let path = value.strip_suffix('/').unwrap_or(value);
    match location_selector(path) {
        Ok(selector) if selector.folder.is_none() => Ok(path),
        Ok(_) => Err(CliFailure::usage(
            "invalid_location",
            &format!("{option}: give the path inside the folder, without a folder name."),
        )),
        Err(error) => Err(CliFailure::usage(
            "invalid_location",
            &format!("{option}: {error}. For example: docs/old/"),
        )),
    }
}

/// The enabled source root an indexed spelling lies in, and the path below
/// it. The primary root has no alias; the others are spelled `@alias/path`.
pub(super) fn place(
    sources: &[CatalogSource],
    path: &str,
) -> Result<(SourceRootId, String), CliFailure> {
    let roots: Vec<TreeRoot> = sources
        .iter()
        .filter(|source| source.enabled)
        .map(|source| TreeRoot {
            source_root_id: source.id,
            aliases: if source.owner {
                Vec::new()
            } else {
                source.aliases.clone()
            },
        })
        .collect();
    split(&roots, path)
        .map(|(root, path)| (root.source_root_id, path.to_owned()))
        .ok_or_else(|| {
            refused(
                "location_not_found",
                "The folder has no enabled source root for the given location. Write a path of its first root as docs/old, and one of another root as @alias/docs.",
            )
        })
}

fn edit(cx: &mut Context, selection: &Selection, command: EditFolder) -> Outcome {
    let kind = command.change()?;
    if let FolderEdit::Watch(on) = kind {
        let native = connect(selection)?;
        let library = Catalog::read(&native)?;
        let folder = library.entry(library.folder(&command.folder)?);
        return index::set_watch(&native, &folder, on);
    }
    let step = command.review.step(super::can_ask(cx, command.output))?;
    let storage = match &kind {
        FolderEdit::Storage(path) => Some(path.clone()),
        _ => None,
    };
    let change = Change {
        command: "folder edit",
        typed: json!({
            "folder": command.folder,
            "rename": command.rename,
            "exclude": command.exclude,
            "replace_size_exclusion": command.replace_size_exclusion,
            "generated": command.generated.typed(),
            "stop_keeping_generated": command.stop_keeping_generated,
            "storage": storage,
            "mcp": command.mcp,
            "mcp_exclude": command.mcp_exclude,
            "mcp_remove_exclusion": command.mcp_remove_exclusion,
        }),
    };
    let native = connect(selection)?;
    let mut terminal = Terminal {
        input: cx.io.stdin,
        output: cx.io.stdout,
    };
    if let Some(data_root) = storage {
        return move_index(
            &native,
            &change,
            step,
            &mut terminal,
            &command.folder,
            data_root,
        );
    }
    review::catalog(&native, &change, step, &mut terminal, |library, _| {
        folder_edit(&native, library, &command.folder, kind)
    })
}

/// Give the index of one folder other storage. The service answers with a
/// setup review, as for a new folder.
fn move_index(
    native: &dyn Native,
    change: &Change,
    step: Step,
    terminal: &mut Terminal,
    folder: &str,
    data_root: String,
) -> Outcome {
    review::setup(native, change, step, terminal, |key, revision| {
        let library = Catalog::read(native)?;
        if library.revision != revision {
            return Err(review::review_changed());
        }
        let folder = library.folder(folder)?;
        Ok(SetupChange {
            automatic_collection: false,
            from: Some(folder.backing.data_root.clone()),
            method: ControlMethod::CatalogIndexMoveDraft {
                selection: IndexMoveSelection {
                    key,
                    expected_catalog_revision: revision,
                    index_id: folder.id,
                    data_root,
                },
            },
        })
    })
}

/// The native change of one edit, built from the library as it is now.
fn folder_edit(
    native: &dyn Native,
    library: &Catalog,
    name: &str,
    edit: FolderEdit,
) -> Result<Edit, CliFailure> {
    let folder = library.folder(name)?;
    let mut pages = Pages::at(native, library.revision);
    Ok(match edit {
        FolderEdit::Watch(_) | FolderEdit::Storage(_) => {
            return Err(internal("this edit is not a catalog change"));
        }
        FolderEdit::Rename(name) => Edit::Operation(CatalogOperation::RenameIndex {
            id: folder.id,
            expected_definition_revision: folder.definition_revision,
            name,
        }),
        FolderEdit::Exclude(path) => {
            let sources = pages.sources(folder.id)?;
            let (source_root_id, below) = place(&sources, spelled("--exclude", &path)?)?;
            Edit::Source(
                folder.id,
                SourceMutationSelection::TrimPath {
                    source_root_id,
                    kind: reach(&path),
                    path: below,
                },
            )
        }
        FolderEdit::Replace { removed, added } => {
            let sources = pages.sources(folder.id)?;
            let response = native.ask(ControlMethod::CatalogPolicyStatus {
                index_id: folder.id,
            })?;
            let ControlResponse::CatalogPolicyStatus { snapshot, .. } = &response else {
                return Err(super::refusal(&response));
            };
            let rules: Vec<_> = (snapshot.iter())
                .flat_map(|snapshot| &snapshot.policy.denies)
                .filter(|rule| rule.size.is_some())
                .collect();
            let mut taken = Vec::new();
            for path in &removed {
                let (source_root_id, below) =
                    place(&sources, spelled("--replace-size-exclusion", path)?)?;
                let named = ScopeAtom {
                    source_root_id,
                    kind: PathScope::Subtree,
                    path: below,
                };
                let before = taken.len();
                for rule in &rules {
                    if named.matches_canonical(rule.source_root_id, &rule.path)
                        && !taken.contains(&rule.rule_id)
                    {
                        taken.push(rule.rule_id);
                    }
                }
                if taken.len() == before {
                    return Err(refused(
                        "location_not_found",
                        "A folder given with --replace-size-exclusion is not one that AIRK left out because of a size limit, and holds none.",
                    )
                    .with_hint(&format!("airk index status --in {}", folder.id)));
                }
            }
            let mut atoms = Vec::new();
            for path in &added {
                let (source_root_id, below) = place(&sources, spelled("--exclude", path)?)?;
                let atom = ScopeAtom {
                    source_root_id,
                    kind: reach(path),
                    path: below,
                };
                if !atoms.contains(&atom) {
                    atoms.push(atom);
                }
            }
            Edit::Source(
                folder.id,
                SourceMutationSelection::ReplaceSizeExclusions {
                    removed: taken,
                    added: atoms,
                },
            )
        }
        FolderEdit::Generated(change) => Edit::Source(
            folder.id,
            change.selection(native, &library.entry(folder), &pages.sources(folder.id)?)?,
        ),
        FolderEdit::Mcp {
            enabled,
            add,
            remove,
        } => {
            let availability = pages.availability()?;
            let current = availability.get(&folder.id);
            let sources = pages.sources(folder.id)?;
            let mut exclusions: Vec<Location> = current
                .map(|record| record.exclusions.iter().map(|row| row.at.clone()).collect())
                .unwrap_or_default();
            let at = |path: &str| {
                let (source_root_id, path) = place(&sources, spelled("--mcp-exclude", path)?)?;
                Ok::<_, CliFailure>(Location {
                    index_id: folder.id,
                    source_root_id,
                    path,
                })
            };
            for path in &remove {
                let gone = at(path)?;
                let before = exclusions.len();
                exclusions.retain(|at| *at != gone);
                if exclusions.len() == before {
                    return Err(refused(
                        "location_not_found",
                        "The location given with --mcp-remove-exclusion is not withheld from MCP clients.",
                    )
                    .with_hint(&format!("airk folder show {}", folder.id)));
                }
            }
            for path in &add {
                let at = at(path)?;
                if !exclusions.contains(&at) {
                    exclusions.push(at);
                }
            }
            Edit::Operation(CatalogOperation::SetAgentAvailability {
                id: folder.id,
                expected_revision: current.map(|record| record.revision),
                enabled: enabled.unwrap_or(current.is_some_and(|record| record.enabled)),
                exclusions,
            })
        }
    })
}

fn remove(
    cx: &mut Context,
    selection: &Selection,
    folder: &str,
    review: &ReviewOptions,
    output: JsonOutput,
) -> Outcome {
    let step = review.step(super::can_ask(cx, output))?;
    let change = Change {
        command: "folder remove",
        typed: json!({"folder": folder}),
    };
    let native = connect(selection)?;
    let mut terminal = Terminal {
        input: cx.io.stdin,
        output: cx.io.stdout,
    };
    remove_folder(&native, &change, step, &mut terminal, folder)
}

/// Remove one folder, and say what its index still takes on disk.
fn remove_folder(
    native: &dyn Native,
    change: &Change,
    step: Step,
    terminal: &mut Terminal,
    folder: &str,
) -> Outcome {
    let previewed = step == Step::Preview;
    let removed = std::cell::Cell::new(None);
    let mut answer = review::catalog(native, change, step, terminal, |library, _| {
        let id = library.folder(folder)?.id;
        removed.set(Some(id));
        Ok(Edit::Source(id, SourceMutationSelection::RetireIndex))
    })?;
    if !previewed {
        // The folder is removed. A failure to count its files changes nothing
        // about that, so the answer then only names the next command.
        let removed = (removed.get()).map_or_else(|| folder.to_owned(), |id| id.to_string());
        answer.text.push_str(&index::kept(native, &removed));
    }
    Ok(answer)
}

/// The command that [`tree`] runs.
const TREE: &str = "folder tree";

fn tree(cx: &mut Context, selection: &Selection, command: TreeCommand) -> Outcome {
    let scope = command.scope.parse()?;
    let timeout = command.timeout.as_deref().map(parse_timeout).transpose()?;
    let parent = command
        .parent
        .as_deref()
        .map(location_selector)
        .transpose()
        .map_err(|error| CliFailure::usage("invalid_location", &format!("--parent: {error}.")))?;
    let request = reads::tree_request(
        cx,
        TREE,
        &scope,
        LocationTreeInput {
            parent,
            depth: command.depth,
            repositories_only: command.repos_only,
            limit: command.limit,
        },
        timeout,
        command.continuation,
    )?;
    let native = connect(selection)?;
    let response = native.ask(ControlMethod::LocationTree {
        request: Box::new(request),
    })?;
    let ControlResponse::LocationTree { reply } = response else {
        return Err(reads::scoped(super::refusal(&response), TREE));
    };
    let folder_names = if command.output.json {
        std::collections::BTreeMap::new()
    } else {
        reads::policy_folder_names(|| &native, &reply.status)
    };
    tree_answer_with_names(&reply, &folder_names, |token| {
        next_page(&selection.arguments, token, Shell::host())
    })
}

/// The tree page as one document, and as indented rows.
#[cfg(test)]
fn tree_answer(reply: &LocationTreeReply, next: impl Fn(&str) -> String) -> Outcome {
    tree_answer_with_names(reply, &std::collections::BTreeMap::new(), next)
}

fn tree_answer_with_names(
    reply: &LocationTreeReply,
    folder_names: &std::collections::BTreeMap<IndexId, String>,
    next: impl Fn(&str) -> String,
) -> Outcome {
    let data = NativeData::project(
        &reply.status,
        json!({"rows": value(&reply.rows)?, "total": value(&reply.total)?}),
        reply.continuation.as_deref(),
    )?;
    let several = reply.status.members.len() > 1;
    let mut text = reads::header_with_names(&reply.status, folder_names);
    text.push('\n');
    for row in &reply.rows {
        let folder = reply
            .status
            .members
            .iter()
            .find(|member| several && member.index_id == row.at.index_id)
            .map_or_else(String::new, |member| format!("{}:", member.name));
        text.push_str(&format!(
            "{}{}{}{}\n",
            "  ".repeat(row.level as usize),
            literal(&format!("{folder}{}", row.path)),
            match row.kind {
                LocationKind::Repository => "  [repository]",
                LocationKind::Root => "  [root]",
                LocationKind::Directory => "",
            },
            match row.coverage {
                RowCoverage::Complete => "",
                RowCoverage::RepositoryUncertain => "  (repository not settled)",
            }
        ));
    }
    text.push_str(&format!(
        "\nDirectories on this page: {}\nTotal {}\n",
        reply.rows.len(),
        total_text(reply.total)
    ));
    if let Some(next) = reply.continuation.as_deref().map(next) {
        text.push_str(&format!("Next page: {next}\n"));
    }
    Ok(Answer { data, text })
}

#[cfg(test)]
mod tests;
