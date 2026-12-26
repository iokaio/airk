// SPDX-License-Identifier: Apache-2.0
//! `airk group`: named scopes over folders, directories and repositories.
use super::{
    super::{Context, Selection},
    Answer, Catalog, JsonOutput, Native, Outcome, Pages, Scope, connect, finish, folder, refusal,
    refused,
    review::{self, Change, Edit, ReviewOptions, Terminal},
    value,
};
use crate::contract::{
    reads::{location_selector, read_base},
    reply::CliFailure,
};
use airk_core::{
    agent_workspace::WorkspaceScopeDefaultRequest,
    catalog_management::{CatalogItem, CatalogOperation, CatalogSource},
    group_rules::{GroupMember, GroupRuleDraft, GroupSummary, RuleId, RuleMode},
    index_catalog::{IndexId, QueryProject, QueryProjectId, label},
    location_selection::Location,
    service::{ControlMethod, ControlResponse},
};
use clap::Subcommand;
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::PathBuf, time::Instant};

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
pub(in crate::cli) enum GroupCommand {
    /// List every group with its members.
    List {
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Show one group and the rules that define it.
    #[command(
        after_long_help = "AIRK lists confirmed missing exclusions. Exclude a renamed or moved path under its new name. JSON includes missing_exclusions when AIRK confirms at least one missing path."
    )]
    Show {
        /// The group's name or stable ID.
        group: String,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Create a group from whole folders, directories and repositories.
    Create {
        /// The group's name.
        name: String,
        /// Include a whole folder (repeatable).
        #[arg(long = "member", value_name = "FOLDER")]
        members: Vec<String>,
        #[command(flatten)]
        rules: AddRules,
        #[command(flatten)]
        review: ReviewOptions,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Rename a group, or change what it covers.
    Edit(Box<EditGroup>),
    /// Remove a group. Its folders stay in the library.
    Remove {
        /// The group's name or stable ID.
        group: String,
        #[command(flatten)]
        review: ReviewOptions,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Choose the scope that reads use in a workspace when they name none.
    Default {
        /// The workspace folder (repeatable).
        #[arg(long = "workspace", value_name = "PATH", required = true)]
        workspaces: Vec<PathBuf>,
        /// The folder or group: NAME, folder:NAME, group:NAME or a stable ID.
        #[arg(
            long = "in",
            value_name = "FOLDER-OR-GROUP",
            required_unless_present = "clear"
        )]
        base: Option<String>,
        /// Remove the workspace's default.
        #[arg(long, conflicts_with = "base")]
        clear: bool,
        #[command(flatten)]
        output: JsonOutput,
    },
}

/// The locations a rule set gains.
#[derive(Clone, Debug, Default, clap::Args)]
pub(in crate::cli) struct AddRules {
    /// Include a directory and everything below it: FOLDER:DIRECTORY (repeatable).
    #[arg(long = "path", value_name = "FOLDER:DIRECTORY")]
    paths: Vec<String>,
    /// Include one detected repository without repositories inside it: FOLDER:DIRECTORY (repeatable).
    #[arg(long = "repo", value_name = "FOLDER:DIRECTORY")]
    repos: Vec<String>,
    /// Leave a directory out: FOLDER:DIRECTORY (repeatable).
    #[arg(long = "exclude-path", value_name = "FOLDER:DIRECTORY")]
    exclude_paths: Vec<String>,
}

#[derive(clap::Args)]
pub(in crate::cli) struct EditGroup {
    /// The group's name or stable ID.
    group: String,
    /// Give the group a new name.
    #[arg(long, value_name = "NAME")]
    rename: Option<String>,
    /// Include a whole folder (repeatable).
    #[arg(long = "add", value_name = "FOLDER")]
    members: Vec<String>,
    #[command(flatten)]
    rules: AddRules,
    /// Remove the rule with this ID, as airk group show prints it (repeatable).
    #[arg(long = "remove", value_name = "RULE-ID")]
    remove: Vec<String>,
    #[command(flatten)]
    review: ReviewOptions,
    #[command(flatten)]
    output: JsonOutput,
}

impl AddRules {
    fn is_empty(&self) -> bool {
        self.paths.is_empty() && self.repos.is_empty() && self.exclude_paths.is_empty()
    }

    fn typed(&self) -> Value {
        json!({
            "path": self.paths, "repo": self.repos, "exclude_path": self.exclude_paths,
        })
    }

    /// Refuse a malformed location before any service contact.
    fn check(&self) -> Result<(), CliFailure> {
        for (option, values) in [
            ("--path", &self.paths),
            ("--repo", &self.repos),
            ("--exclude-path", &self.exclude_paths),
        ] {
            for value in values {
                location(option, value)?;
            }
        }
        Ok(())
    }

    /// The rules these options stand for in the current library.
    fn drafts(
        &self,
        members: &[String],
        native: &dyn Native,
        library: &Catalog,
    ) -> Result<Vec<GroupRuleDraft>, CliFailure> {
        let mut pages = Pages::at(native, library.revision);
        let mut known: BTreeMap<IndexId, Vec<CatalogSource>> = BTreeMap::new();
        let mut sources = |name: &str| -> Result<(IndexId, Vec<CatalogSource>), CliFailure> {
            let id = library.folder(name)?.id;
            if let Some(sources) = known.get(&id) {
                return Ok((id, sources.clone()));
            }
            let sources = pages.sources(id)?;
            known.insert(id, sources.clone());
            Ok((id, sources))
        };
        let mut drafts = Vec::new();
        for name in members {
            let (id, sources) = sources(name)?;
            let whole = whole_rules(id, &sources);
            if whole.is_empty() {
                return Err(refused(
                    "selection_empty",
                    "A folder given with --member has no enabled source root.",
                ));
            }
            drafts.extend(whole);
        }
        for (option, values, mode) in [
            ("--path", &self.paths, RuleMode::Subtree),
            ("--repo", &self.repos, RuleMode::Repository),
            ("--exclude-path", &self.exclude_paths, RuleMode::Exclude),
        ] {
            for value in values {
                let (name, path) = location(option, value)?;
                let (index_id, sources) = sources(&name)?;
                let (source_root_id, path) = folder::place(&sources, &path)?;
                drafts.push(GroupRuleDraft {
                    at: Location {
                        index_id,
                        source_root_id,
                        path,
                    },
                    mode,
                });
            }
        }
        Ok(drafts)
    }
}

/// `FOLDER:DIRECTORY`. A group rule always names its folder.
fn location(option: &str, value: &str) -> Result<(String, String), CliFailure> {
    let invalid = |reason: &str| {
        CliFailure::usage("invalid_location", &format!("{option}: {reason}."))
            .with_hint("airk group edit <group> --path <folder>:<directory> --preview")
    };
    let selector = location_selector(value.strip_suffix('/').unwrap_or(value))
        .map_err(|error| invalid(&error))?;
    let folder = selector
        .folder
        .ok_or_else(|| invalid("name the folder first, as FOLDER:DIRECTORY"))?;
    Ok((folder, selector.path))
}

/// The rules that read all of `index`: one whole subtree for each enabled
/// source root.
fn whole_rules(index: IndexId, sources: &[CatalogSource]) -> Vec<GroupRuleDraft> {
    sources
        .iter()
        .filter(|source| source.index_id == index && source.enabled)
        .map(|source| GroupRuleDraft {
            at: Location {
                index_id: index,
                source_root_id: source.id,
                path: String::new(),
            },
            mode: RuleMode::Subtree,
        })
        .collect()
}

pub(in crate::cli) fn run(cx: &mut Context, selection: &Selection, command: GroupCommand) -> u8 {
    match command {
        GroupCommand::List { output } => {
            let outcome = connect(selection).and_then(|native| list(&native));
            finish(cx, "group list", output, outcome)
        }
        GroupCommand::Show { group, output } => {
            let outcome = connect(selection).and_then(|native| show(&native, &group));
            finish(cx, "group show", output, outcome)
        }
        GroupCommand::Create {
            name,
            members,
            rules,
            review,
            output,
        } => {
            let outcome = create(cx, selection, name, (&members, &rules), &review, output);
            finish(cx, "group create", output, outcome)
        }
        GroupCommand::Edit(command) => {
            let output = command.output;
            let outcome = edit(cx, selection, &command);
            finish(cx, "group edit", output, outcome)
        }
        GroupCommand::Remove {
            group,
            review,
            output,
        } => {
            let outcome = remove(cx, selection, &group, &review, output);
            finish(cx, "group remove", output, outcome)
        }
        GroupCommand::Default {
            workspaces,
            base,
            clear: _,
            output,
        } => {
            let outcome =
                check_default(&workspaces, base.as_deref()).and_then(|(folders, base)| {
                    set_default(&connect(selection)?, folders, base.as_ref())
                });
            finish(cx, "group default", output, outcome)
        }
    }
}

fn member_lines(library: &Catalog, group: &QueryProject, members: &[&GroupMember]) -> String {
    let mut text = format!("{} ({})\n", group.name, group.id);
    for member in members {
        let name = library.name_of(member.index_id);
        for rule in &member.rules {
            let path = if rule.at.path.is_empty() {
                "."
            } else {
                &rule.at.path
            };
            text.push_str(&format!(
                "  {} {name}:{path}  {}{}\n",
                rule.mode.as_str(),
                rule.id,
                if rule.review.is_some() {
                    "  needs review"
                } else {
                    ""
                }
            ));
        }
    }
    text
}

pub(super) fn list(native: &dyn Native) -> Outcome {
    let library = Catalog::read(native)?;
    let (mut rows, mut text) = (Vec::new(), String::new());
    for group in library.groups() {
        let members: Vec<_> = library.members(group.id).collect();
        rows.push(json!({"group": value(group)?, "members": value(&members)?}));
        text.push_str(&member_lines(&library, group, &members));
    }
    if text.is_empty() {
        text = "No groups. Create one with: airk group create <name> --member <folder>".into();
    }
    Answer::new(
        json!({"catalog_revision": library.revision, "groups": rows}),
        text,
    )
}

pub(super) fn show(native: &dyn Native, name: &str) -> Outcome {
    let until = Instant::now() + airk_core::service::REGISTRY_OBSERVATION_REPLY_BUDGET;
    let unfinished = |mut failure: CliFailure| {
        if failure.error.code == "registry_busy" || Instant::now() >= until {
            failure.error.message =
                "The live review of the group did not finish. Try again.".into();
        }
        failure
    };
    let library = Catalog::read_until(native, Some(until)).map_err(unfinished)?;
    let mut group = library.group(name)?.clone();
    let mut pages = Pages::at(native, library.revision);
    pages.namespace = Some(library.listing.namespace);
    let members = pages.group_members(group.id, until).map_err(unfinished)?;
    let members = members
        .into_iter()
        .map(|item| match item {
            CatalogItem::Membership(member) if member.project_id == group.id => Ok(member),
            _ => Err(super::unexpected_row()),
        })
        .collect::<Result<Vec<_>, _>>()?;
    group.group.review = GroupSummary::of(members.iter().flat_map(|member| &member.rules)).review;
    let members: Vec<_> = members.iter().collect();
    let mut document = json!({
        "catalog_revision": library.revision,
        "group": value(&group)?,
        "members": value(&members)?,
    });
    let mut text = member_lines(&library, &group, &members);
    if let Some(report) = pages.missing_exclusions {
        let roots = super::missing_exclusions::source_labels(native, &report);
        text.push_str(&super::missing_exclusions::text(
            &report,
            |at| {
                let folder = library.name_of(at.index_id);
                if let Some(alias) = super::missing_exclusions::source_alias(&roots, at) {
                    format!("{folder}: {alias}")
                } else {
                    folder
                }
            },
            "Edit the group locations to exclude the new path or remove the old exclusion.",
            true,
        ));
        document["missing_exclusions"] = value(&report)?;
    }
    Answer::new(document, text)
}

fn named(option: &str, name: &str) -> Result<(), CliFailure> {
    label(name).map_err(|error| {
        CliFailure::usage(
            "invalid_name",
            &format!("{option} is not a valid name: {error}."),
        )
    })
}

fn create(
    cx: &mut Context,
    selection: &Selection,
    name: String,
    (members, rules): (&[String], &AddRules),
    review: &ReviewOptions,
    output: JsonOutput,
) -> Outcome {
    named("The group name", &name)?;
    if members.is_empty() && rules.paths.is_empty() && rules.repos.is_empty() {
        return Err(CliFailure::usage(
            "invalid_argument",
            "A group needs at least one --member, --path or --repo.",
        )
        .with_hint("airk group create <name> --member <folder> --preview"));
    }
    rules.check()?;
    let step = review.step(super::can_ask(cx, output))?;
    let change = Change {
        command: "group create",
        typed: json!({"name": name, "member": members, "rules": rules.typed()}),
    };
    let native = connect(selection)?;
    let mut terminal = Terminal {
        input: cx.io.stdin,
        output: cx.io.stdout,
    };
    review::catalog(&native, &change, step, &mut terminal, |library, nonce| {
        // The new ID comes from the request, so an apply names the same group.
        let id: QueryProjectId = format!("prj_{nonce}")
            .parse()
            .map_err(|error| super::internal(&format!("group identity: {error}")))?;
        Ok(Edit::Operation(CatalogOperation::CreateGroup {
            id,
            rules: rules.drafts(members, &native, library)?,
            name,
        }))
    })
}

impl EditGroup {
    fn check(&self) -> Result<Vec<RuleId>, CliFailure> {
        let rules = !self.members.is_empty() || !self.rules.is_empty() || !self.remove.is_empty();
        if self.rename.is_some() == rules {
            return Err(CliFailure::usage(
                "invalid_argument",
                "Change either the name with --rename, or the rules with --add, --path, --repo, --exclude-path and --remove.",
            )
            .with_hint("airk group edit <group> --add <folder> --preview"));
        }
        if let Some(name) = &self.rename {
            named("--rename", name)?;
        }
        self.rules.check()?;
        self.remove
            .iter()
            .map(|id| {
                RuleId::try_from(id.clone()).map_err(|_| {
                    CliFailure::usage("invalid_argument", "--remove is not a rule ID.")
                        .with_hint("airk group show <group>")
                })
            })
            .collect()
    }
}

fn edit(cx: &mut Context, selection: &Selection, command: &EditGroup) -> Outcome {
    let removed = command.check()?;
    let step = command.review.step(super::can_ask(cx, command.output))?;
    let change = Change {
        command: "group edit",
        typed: json!({
            "group": command.group, "rename": command.rename, "add": command.members,
            "rules": command.rules.typed(), "remove": command.remove,
        }),
    };
    let native = connect(selection)?;
    let mut terminal = Terminal {
        input: cx.io.stdin,
        output: cx.io.stdout,
    };
    review::catalog(&native, &change, step, &mut terminal, |library, _| {
        let group = library.group(&command.group)?;
        Ok(Edit::Operation(match &command.rename {
            Some(name) => CatalogOperation::RenameProject {
                id: group.id,
                expected_definition_revision: group.definition_revision,
                name: name.clone(),
            },
            None => CatalogOperation::SetGroupRules {
                id: group.id,
                expected_scope_revision: group.scope_revision,
                rules: edited_rules(
                    group,
                    library,
                    command.rules.drafts(&command.members, &native, library)?,
                    &removed,
                )?,
            },
        }))
    })
}

/// The group's complete rule set after the edit. A rule that exists is not
/// added twice, and a rule to remove must exist.
fn edited_rules(
    group: &QueryProject,
    library: &Catalog,
    add: Vec<GroupRuleDraft>,
    removed: &[RuleId],
) -> Result<Vec<GroupRuleDraft>, CliFailure> {
    let current: Vec<_> = library
        .members(group.id)
        .flat_map(|member| &member.rules)
        .collect();
    if let Some(missing) = removed
        .iter()
        .find(|id| !current.iter().any(|rule| rule.id == **id))
    {
        return Err(refused(
            "rule_not_found",
            &format!("The group {:?} has no rule {missing}.", group.name),
        )
        .with_hint(&format!("airk group show {}", group.id)));
    }
    let mut rules: Vec<_> = current
        .into_iter()
        .filter(|rule| !removed.contains(&rule.id))
        .map(|rule| GroupRuleDraft {
            at: rule.at.clone(),
            mode: rule.mode,
        })
        .collect();
    for rule in add {
        if !rules.contains(&rule) {
            rules.push(rule);
        }
    }
    Ok(rules)
}

fn remove(
    cx: &mut Context,
    selection: &Selection,
    group: &str,
    review: &ReviewOptions,
    output: JsonOutput,
) -> Outcome {
    let step = review.step(super::can_ask(cx, output))?;
    let change = Change {
        command: "group remove",
        typed: json!({"group": group}),
    };
    let native = connect(selection)?;
    let mut terminal = Terminal {
        input: cx.io.stdin,
        output: cx.io.stdout,
    };
    review::catalog(&native, &change, step, &mut terminal, |library, _| {
        let group = library.group(group)?;
        Ok(Edit::Operation(CatalogOperation::DeleteProject {
            id: group.id,
            expected_definition_revision: group.definition_revision,
            expected_scope_revision: group.scope_revision,
            expected_defaults_revision: group.defaults_revision,
        }))
    })
}

type DefaultRequest = (Vec<String>, Option<crate::contract::reads::ReadBase>);

fn check_default(workspaces: &[PathBuf], base: Option<&str>) -> Result<DefaultRequest, CliFailure> {
    let folders = workspaces
        .iter()
        .map(|path| {
            std::path::absolute(path)
                .ok()
                .and_then(|path| path.to_str().map(str::to_owned))
                .filter(|path| airk_core::agent_workspace::validate_path(path).is_ok())
                .ok_or_else(|| {
                    CliFailure::usage("invalid_argument", "--workspace is not a usable path.")
                })
        })
        .collect::<Result<_, _>>()?;
    Ok((folders, base.map(read_base).transpose()?))
}

/// Save or clear the default of each workspace, and print every default.
fn set_default(
    native: &dyn Native,
    folders: Vec<String>,
    base: Option<&crate::contract::reads::ReadBase>,
) -> Outcome {
    let (mut index_ids, mut index_set_ids) = (Vec::new(), Vec::new());
    if let Some(base) = base {
        match Catalog::read(native)?.scope(base)? {
            Scope::Folder(folder) => index_ids.push(folder.id),
            Scope::Group(group) => index_set_ids.push(group.id),
        }
    }
    let text = match base {
        Some(_) => format!("Saved the default scope of {}.", folders.join(", ")),
        None => format!("Removed the default scope of {}.", folders.join(", ")),
    };
    let response = native.change(
        ControlMethod::WorkspaceScopeDefault(WorkspaceScopeDefaultRequest {
            folders,
            index_ids,
            index_set_ids,
        }),
        "airk mcp status --json",
    )?;
    let ControlResponse::WorkspaceScopeDefaults(defaults) = &response else {
        return Err(refusal(&response));
    };
    Answer::new(
        json!({"schema": 1, "entries": value(&defaults.entries)?}),
        text,
    )
}

#[cfg(test)]
mod tests;
