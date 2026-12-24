// SPDX-License-Identifier: Apache-2.0
//! `airk skills`: the skills of this release, and their copies in a client's
//! personal folder. `airk_ipc::personal_skills` makes every change; this
//! module asks, and shows what it answers. No option accepts a path.
use super::{
    super::{Context, Selection, printed::visible_json},
    Answer, JsonOutput, Outcome, can_ask, finish, internal, refused,
    review::{ReviewOptions, Terminal, review_required},
    service::installed_control,
    shown_path, value,
};
use crate::contract::{
    ExitClass,
    literal::{literal, quoted, visible},
    reply::{CliError, CliFailure, CliReply, NativeData},
};
use airk_core::{
    personal_skills::{
        SkillAction, SkillApply, SkillClient, SkillCompare, SkillComparison, SkillDestination,
        SkillFileState, SkillFolder, SkillFolderSource, SkillInventory, SkillOperation,
        SkillOutcome, SkillOutcomeRow, SkillPlan, SkillPrecedence, SkillReason, SkillRefusal,
        SkillResult, SkillReview, SkillRow, SkillSelection, SkillState,
    },
    skill_catalog::{Skill, SkillCatalog, catalog},
};
use airk_ipc::personal_skills::{PersonalSkills, Profile};
use clap::{
    Subcommand,
    builder::{PossibleValuesParser, TypedValueParser},
};
use serde_json::json;
use std::{
    fmt::Write as _,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Subcommand)]
#[command(disable_help_subcommand = true)]
pub(in crate::cli) enum SkillsCommand {
    /// List the skills of this release, or their state in a client's personal folder. Changes nothing.
    List {
        /// Look into this client's personal folder.
        #[arg(long, value_parser = client_name())]
        client: Option<SkillClient>,
        /// Look into ~/.agents/skills, which several clients read.
        #[arg(long, requires = "client")]
        shared: bool,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Show what a skill does, its complete guide or its files. Changes nothing.
    Show {
        /// The exact name, such as airk-review.
        name: String,
        /// Print the complete procedure, to use once without installing it.
        #[arg(long, conflicts_with = "files")]
        guide: bool,
        /// Print the text of every file of the skill.
        #[arg(long)]
        files: bool,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Compare the files of a skill in a client's personal folder with this release. Changes nothing.
    Compare {
        /// The client whose personal folder has the skill.
        #[arg(value_parser = client_name())]
        client: SkillClient,
        /// The exact name, such as airk-review.
        name: String,
        /// Look into ~/.agents/skills, which several clients read.
        #[arg(long)]
        shared: bool,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Print how to add, check and remove a client's skills by hand. Changes nothing.
    Guide {
        /// The client, or other for one that AIRK does not know.
        #[arg(value_parser = guide_client())]
        client: GuideClient,
        /// Print the steps for this skill.
        name: Option<String>,
        /// Use ~/.agents/skills, which several clients read.
        #[arg(long)]
        shared: bool,
        #[command(flatten)]
        output: JsonOutput,
    },
    /// Add skills that the client's personal folder does not have yet.
    #[command(
        override_usage = "airk skills install <CLIENT> <--all|--recommended|NAME...> [OPTIONS]"
    )]
    Install(ChangeCommand),
    /// Replace unchanged copies that an earlier AIRK installed.
    #[command(
        override_usage = "airk skills update <CLIENT> <--all|--recommended|NAME...> [OPTIONS]"
    )]
    Update(ChangeCommand),
    /// Remove unchanged copies that AIRK installed.
    #[command(
        override_usage = "airk skills remove <CLIENT> <--all|--recommended|NAME...> [OPTIONS]"
    )]
    Remove(ChangeCommand),
}

#[derive(clap::Args)]
pub(in crate::cli) struct ChangeCommand {
    /// The client whose personal folder changes.
    #[arg(value_parser = client_name())]
    client: SkillClient,
    #[command(flatten)]
    selection: Selected,
    /// Use ~/.agents/skills, which several clients read.
    #[arg(long)]
    shared: bool,
    #[command(flatten)]
    review: ReviewOptions,
    #[command(flatten)]
    output: JsonOutput,
}

/// Exactly one way to select.
#[derive(clap::Args)]
#[group(required = true, multiple = false)]
struct Selected {
    /// Every skill. An update or removal covers only those that AIRK installed.
    #[arg(long)]
    all: bool,
    /// The recommended skills. An update or removal covers only those that AIRK installed.
    #[arg(long)]
    recommended: bool,
    /// Exact names, such as airk-plan airk-review.
    #[arg(value_name = "NAME")]
    names: Vec<String>,
}

impl From<Selected> for SkillSelection {
    fn from(selected: Selected) -> Self {
        if selected.all {
            Self::All {}
        } else if selected.recommended {
            Self::Recommended {}
        } else {
            Self::Names {
                names: selected.names,
            }
        }
    }
}

/// A client of the guide. `None` is `other`: a client that AIRK does not know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::cli) struct GuideClient(Option<SkillClient>);

const OTHER: &str = "other";

pub(super) fn client_name() -> impl TypedValueParser<Value = SkillClient> {
    PossibleValuesParser::new(SkillClient::ALL.map(SkillClient::id))
        .try_map(|name| name.parse::<SkillClient>())
}

fn guide_client() -> impl TypedValueParser<Value = GuideClient> {
    let known = SkillClient::ALL.map(SkillClient::id);
    PossibleValuesParser::new(known.into_iter().chain([OTHER])).try_map(|name| {
        if name == OTHER {
            return Ok(GuideClient(None));
        }
        name.parse().map(|client| GuideClient(Some(client)))
    })
}

impl SkillsCommand {
    /// Whether the command needs only the catalog inside this program. The
    /// others look into a client's personal folder.
    pub const fn reads_catalog(&self) -> bool {
        matches!(
            self,
            Self::List { client: None, .. } | Self::Show { .. } | Self::Guide { .. }
        )
    }

    const fn name(&self) -> &'static str {
        match self {
            Self::List { .. } => "skills list",
            Self::Show { .. } => "skills show",
            Self::Compare { .. } => "skills compare",
            Self::Guide { .. } => "skills guide",
            Self::Install(_) => "skills install",
            Self::Update(_) => "skills update",
            Self::Remove(_) => "skills remove",
        }
    }

    const fn output(&self) -> JsonOutput {
        match self {
            Self::List { output, .. }
            | Self::Show { output, .. }
            | Self::Compare { output, .. }
            | Self::Guide { output, .. } => *output,
            Self::Install(command) | Self::Update(command) | Self::Remove(command) => {
                command.output
            }
        }
    }
}

pub(in crate::cli) fn run(cx: &mut Context, selection: &Selection, command: SkillsCommand) -> u8 {
    if selection.control.is_some() && !command.reads_catalog() {
        // The records in a state folder prove which copies AIRK installed.
        let refusal = CliFailure::usage(
            "usage",
            "--service-runtime-dir does not go with this command. It uses the records of the installed AIRK.",
        );
        return write(cx, command.name(), command.output(), Err(refusal));
    }
    run_for(cx, selection, command, &Profile::of_account)
}

/// [`run`] for the profile that `profile` names. It is asked only by a command
/// that needs a personal folder.
fn run_for(
    cx: &mut Context,
    selection: &Selection,
    command: SkillsCommand,
    profile: &dyn Fn() -> Result<Profile, SkillRefusal>,
) -> u8 {
    let (name, output) = (command.name(), command.output());
    let personal = || -> Result<_, CliFailure> {
        let profile = profile().map_err(failure)?;
        Ok(PersonalSkills::of_release(
            profile,
            installed_control(selection)?,
        ))
    };
    let mut change = |action, command| personal().and_then(|of| change(cx, &of, action, command));
    let outcome = match command {
        SkillsCommand::List { client: None, .. } => listing(catalog()),
        SkillsCommand::List {
            client: Some(client),
            shared,
            ..
        } => personal()
            .and_then(|skills| {
                skills
                    .inventory(SkillFolder { client, shared })
                    .map_err(failure)
            })
            .and_then(|found| Answer::new(value(&found)?, inventory_text(&found))),
        SkillsCommand::Show {
            name, guide, files, ..
        } => show(&name, guide, files),
        SkillsCommand::Compare {
            client,
            name,
            shared,
            ..
        } => personal()
            .and_then(|skills| {
                skills
                    .compare(&SkillCompare {
                        client,
                        shared,
                        name,
                    })
                    .map_err(failure)
            })
            .and_then(|found| Answer::new(value(&found)?, comparison_text(&found))),
        SkillsCommand::Guide {
            client,
            name,
            shared,
            ..
        } => by_hand(client, name.as_deref(), shared, profile),
        SkillsCommand::Install(command) => change(SkillAction::Install, command),
        SkillsCommand::Update(command) => change(SkillAction::Update, command),
        SkillsCommand::Remove(command) => change(SkillAction::Remove, command),
    };
    write(cx, name, output, outcome)
}

/// Write the answer. A name of the user keeps its exact value in JSON, with
/// `\u` escapes for hidden characters. The message of a failure for a person
/// shows them as escapes too.
pub(super) fn write(cx: &mut Context, name: &str, output: JsonOutput, mut outcome: Outcome) -> u8 {
    if let Err(failure) = &mut outcome
        && !output.json
    {
        failure.error.message = visible(&failure.error.message);
    }
    if !output.json {
        return finish(cx, name, output, outcome);
    }
    let (code, reply) = match outcome {
        Ok(answer) => (0, CliReply::success(name, answer.data)),
        Err(failure) => (failure.class.code(), failure.reply(name)),
    };
    let written = writeln!(cx.io.stdout, "{}", visible_json(&reply.to_line()))
        .and_then(|()| cx.io.stdout.flush());
    match written {
        Ok(()) => code,
        Err(_) => ExitClass::Internal.code(),
    }
}

fn failure(refusal: SkillRefusal) -> CliFailure {
    let class = if refusal.is_usage() {
        ExitClass::Usage
    } else {
        ExitClass::Refused
    };
    CliFailure::new(
        class,
        CliError::new(&refusal.code, refusal.retryable, &refusal.message),
    )
}

/// The skill of this release with exactly this name.
fn released(name: &str) -> Result<&'static Skill, CliFailure> {
    catalog().skill(name).map_err(|refusal| {
        CliFailure::usage(refusal.code(), &format!("This names no skill: {refusal}."))
            .with_hint("airk skills list")
    })
}

pub(super) fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|time| u64::try_from(time.as_millis()).ok())
        .unwrap_or_default()
}

/// Preview, or make the change that the user approved.
fn change(
    cx: &mut Context,
    personal: &PersonalSkills<'_>,
    action: SkillAction,
    command: ChangeCommand,
) -> Outcome {
    let ChangeCommand {
        client,
        selection,
        shared,
        review: options,
        output,
    } = command;
    let operation = SkillOperation {
        client,
        shared,
        action,
        selection: selection.into(),
    };
    let (request_id, confirm) = if let Some(id) = options.apply {
        (id, options.confirm)
    } else {
        if !options.preview && !can_ask(cx, output) {
            return Err(review_required());
        }
        let review = personal
            .preview(&operation, now_unix_ms())
            .map_err(failure)?;
        let mut text = review_text(&review);
        text.push_str(&left_behind(
            personal,
            operation.folder(),
            &review.left_behind,
        ));
        if options.preview {
            text.push_str(&next(&review));
            return Answer::new(value(&review)?, text);
        }
        if writes(&review) > 0 {
            Terminal {
                input: cx.io.stdin,
                output: cx.io.stdout,
            }
            .agrees(&text, review.confirm.as_deref())?;
        }
        (review.request_id, review.confirm)
    };
    let folder = operation.folder();
    // The user's own process needs no session.
    let result = personal
        .apply(
            &SkillApply::new(operation, request_id, confirm),
            &now_unix_ms,
            &|| true,
        )
        .map_err(failure)?;
    let mut text = result_text(&result);
    text.push_str(&left_behind(personal, folder, &result.left_behind));
    if result.complete {
        return Answer::new(value(&result)?, text);
    }
    // A failure prints only its message, and a person needs each outcome.
    if !output.json {
        cx.io
            .stdout
            .write_all(text.as_bytes())
            .and_then(|()| cx.io.stdout.flush())
            .map_err(|error| internal(&format!("terminal: {error}")))?;
    }
    let shared = if shared { " --shared" } else { "" };
    Err(refused(
        "skills_incomplete",
        "Not every selected skill has the requested state. The result names each one.",
    )
    .with_data(NativeData::document(value(&result)?)?)
    .with_hint(&format!(
        "airk skills list --client {}{shared}",
        client.id()
    )))
}

fn writes(review: &SkillReview) -> usize {
    review.counts.install + review.counts.update + review.counts.remove
}

fn show(name: &str, guide: bool, files: bool) -> Outcome {
    let skill = released(name)?;
    let release = catalog().release;
    if guide {
        return Answer::new(
            json!({
                "release": release, "name": skill.name,
                "requirements": value(&skill.requirements)?, "guide": skill.guide,
            }),
            skill.guide.clone(),
        );
    }
    if files {
        let mut text = String::new();
        let mut rows = Vec::new();
        for file in &skill.files {
            let _ = writeln!(text, "==> {}/{} <==\n{}", skill.name, file.path, file.text);
            rows.push(json!({
                "path": file.path, "bytes": file.bytes, "sha256": file.sha256, "text": file.text,
            }));
        }
        return Answer::new(
            json!({"release": release, "name": skill.name, "files": rows}),
            text,
        );
    }
    let mut text = format!(
        "{}  {}{}\n{}\n\nExample        {}\n",
        skill.name,
        skill.title,
        recommended(skill.recommended),
        skill.description,
        skill.example
    );
    let mut heading = "You supply";
    for input in &skill.requirements.inputs {
        let _ = writeln!(text, "{heading:<15}{input}");
        heading = "";
    }
    let _ = writeln!(
        text,
        "AIRK reads     {}",
        skill.requirements.tools.join(", ")
    );
    let mut heading = "Files";
    for file in &skill.files {
        let _ = writeln!(
            text,
            "{heading:<15}{}  {} bytes  SHA-256 {}",
            file.path, file.bytes, file.sha256
        );
        heading = "";
    }
    let _ = writeln!(
        text,
        "\nTo use it once: airk skills show {} --guide",
        skill.name
    );
    Answer::new(json!({"release": release, "skill": value(skill)?}), text)
}

const fn recommended(yes: bool) -> &'static str {
    if yes { "  (recommended)" } else { "" }
}

fn listing(catalog: &SkillCatalog) -> Outcome {
    let mut text = format!(
        "AIRK {}  /  {}\n",
        catalog.release,
        counted(catalog.skills.len())
    );
    let mut group = "";
    for skill in &catalog.skills {
        if skill.group != group {
            group = &skill.group;
            let _ = writeln!(text, "\n{group}");
        }
        let _ = writeln!(
            text,
            "  {:<20}{}{}",
            skill.name,
            skill.summary,
            recommended(skill.recommended)
        );
    }
    text.push_str(
        "\nUse one once   airk skills show <name> --guide\nInstall        airk skills install <client> --recommended\nInstalled      airk skills list --client <client>\n",
    );
    Answer::new(value(catalog)?, text)
}

fn counted(skills: usize) -> String {
    match skills {
        1 => "1 skill".into(),
        count => format!("{count} skills"),
    }
}

/// Where the user looks for the skills in a client and how a request names
/// one, as each vendor documents it.
const fn in_client(client: SkillClient) -> (&'static str, char) {
    match client {
        SkillClient::Codex => ("check /skills", '$'),
        SkillClient::Claude => ("check /skills", '/'),
        SkillClient::Copilot => ("check /skills list", '/'),
        SkillClient::Vscode | SkillClient::Antigravity => ("type / to see the skills", '/'),
        // Its other programs read other folders.
        SkillClient::Grok => ("type / in the terminal to see the skills", '/'),
    }
}

fn by_hand(
    client: GuideClient,
    name: Option<&str>,
    shared: bool,
    profile: &dyn Fn() -> Result<Profile, SkillRefusal>,
) -> Outcome {
    let skill = name.map(released).transpose()?;
    let shown = skill.map_or("<name>", |skill| &skill.name);
    let place = client
        .0
        .map(|client| {
            profile()
                .and_then(|profile| profile.named(SkillFolder { client, shared }))
                .map_err(failure)
        })
        .transpose()?;
    if client.0.is_none() && shared {
        return Err(CliFailure::usage(
            "skill_shared_unsupported",
            "AIRK does not know whether this client reads ~/.agents/skills. Leave out --shared.",
        ));
    }
    let label = client.0.map_or("your client", SkillClient::label);
    let mut text = format!("AIRK skills for {label}, by hand\n");
    let folder = match &place {
        Some((path, chosen_by)) => {
            let _ = writeln!(
                text,
                "Folder    {}{}",
                shown_place(path),
                because(*chosen_by)
            );
            shown_place(&format!("{path}{}{shown}", std::path::MAIN_SEPARATOR))
        }
        None => {
            text.push_str(
                "Folder    the personal skills folder that your client's documentation names\n",
            );
            format!("{shown} in that folder")
        }
    };
    let _ = writeln!(
        text,
        "\n1. Look at {folder}. Through a link, your files go where the link leads. If something is there already, keep your own changes and other files.\n2. Copy only the files that this prints, under the same names:\n   airk skills show {shown} --files\n   If you may not write there, use the skill once instead: airk skills show {shown} --guide"
    );
    let (check, mark) = client.0.map_or(("look for the skill", None), |client| {
        let (check, mark) = in_client(client);
        (check, Some(mark))
    });
    let _ = writeln!(text, "3. Open a new session in {label} and {check}.");
    let example = skill.map_or("<your request>", |skill| &skill.example);
    let _ = match mark {
        Some(mark) => writeln!(text, "4. Try it: {mark}{shown} {example}"),
        None => writeln!(text, "4. Try it: Use the skill {shown}. {example}"),
    };
    let _ = writeln!(
        text,
        "\nTo remove the skill, delete the files that you copied, and the folder if nothing else is in it. AIRK does not update or remove a copy that you made."
    );
    if let Some(client) = client.0 {
        let _ = writeln!(
            text,
            "AIRK can do this for you: airk skills install {} {}{}",
            client.id(),
            skill.map_or("--recommended", |skill| &skill.name),
            if shared { " --shared" } else { "" }
        );
    }
    text.push_str(
        "A skill reads your folders through AIRK. airk mcp status shows the connected clients.\n",
    );
    if skill.is_none() {
        let names: Vec<_> = catalog().skills.iter().map(|skill| &*skill.name).collect();
        let _ = writeln!(text, "Names: {}", names.join(", "));
    }
    let (path, chosen_by) = place.unzip();
    Answer::new(
        json!({
            "release": catalog().release,
            "client": client.0.map_or(OTHER, SkillClient::id),
            "shared": shared, "path": path, "chosen_by": chosen_by,
            "name": skill.map(|skill| &skill.name), "instructions": text,
        }),
        text,
    )
}

/// A path on the page, by the rules of [`literal`]. The separator of a Windows
/// path stays as people write it.
fn shown_place(path: &str) -> String {
    let path = shown_path(path);
    let plain = if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.clone()
    };
    if literal(&plain) == plain {
        path
    } else {
        quoted(&path)
    }
}

const fn because(chosen_by: SkillFolderSource) -> &'static str {
    match chosen_by {
        SkillFolderSource::Default => "",
        SkillFolderSource::ClaudeConfigDir => "    (from CLAUDE_CONFIG_DIR)",
        SkillFolderSource::CopilotHome => "    (from COPILOT_HOME)",
    }
}

fn destination_text(folder: &SkillDestination) -> String {
    let mut text = format!(
        "Client         {}\nDestination    {}{}{}\n",
        folder.client.label(),
        shown_place(&folder.path),
        because(folder.chosen_by),
        if folder.exists {
            ""
        } else {
            "    (does not exist yet)"
        }
    );
    if folder.shared && folder.client == SkillClient::Codex {
        text.push_str(
            "               Codex always uses this shared folder, also without --shared.\n",
        );
    }
    let others: Vec<_> = folder
        .readers
        .iter()
        .filter(|reader| **reader != folder.client)
        .map(|reader| reader.label())
        .collect();
    let _ = match others.as_slice() {
        [] => writeln!(text, "Also read by   Other programs may read this folder."),
        others => writeln!(
            text,
            "Also read by   {}. Other programs may read it too.",
            others.join(", ")
        ),
    };
    for path in &folder.not_checked {
        let _ = writeln!(
            text,
            "Not checked    {}. {} reads this folder too, and a second copy can be there.",
            shown_place(path),
            folder.client.label()
        );
    }
    text
}

/// The state of a skill in words, with what differs.
fn state_text(row: &SkillRow) -> String {
    const SHOWN: usize = 5;
    let release = literal(row.installed_release.as_deref().unwrap_or("unknown"));
    let mut text = match (row.state, row.reason) {
        (SkillState::Missing, _) => "not installed".into(),
        (SkillState::Current, _) if row.managed => "installed".into(),
        (SkillState::Current, _) => "the same files, not installed by AIRK".into(),
        (SkillState::Older, _) => format!("older, installed by AIRK {release}"),
        (SkillState::Modified, _) => "changed after AIRK installed it".into(),
        (_, Some(SkillReason::Linked)) => "a link, which AIRK does not follow".into(),
        (_, Some(SkillReason::Unreadable)) => "cannot be read completely".into(),
        (_, Some(SkillReason::WritableByOthers)) => {
            "another account can change it, so AIRK leaves it alone".into()
        }
        (_, Some(SkillReason::NotAFolder)) => "something else has this name".into(),
        (_, Some(SkillReason::ReceiptUnreadable)) => {
            "AIRK cannot read its record of this copy".into()
        }
        (_, Some(SkillReason::NewerRelease)) => format!("installed by the newer AIRK {release}"),
        (_, Some(SkillReason::NotInRelease)) => {
            format!("installed by AIRK {release}, and not a skill of this release")
        }
        (SkillState::Conflicting | SkillState::Unsupported, _) => {
            "a folder that AIRK did not install".into()
        }
    };
    if !row.files.is_empty() {
        let files: Vec<_> = row
            .files
            .iter()
            .take(SHOWN)
            .map(|file| format!("{} {}", literal(&file.path), file_text(file.state)))
            .collect();
        let _ = write!(text, " ({}", files.join(", "));
        if let Some(more) = row.files.len().checked_sub(SHOWN).filter(|more| *more > 0) {
            let _ = write!(text, " and {more} more");
        }
        text.push(')');
    }
    text
}

const fn file_text(state: SkillFileState) -> &'static str {
    match state {
        SkillFileState::Changed => "changed",
        SkillFileState::Missing => "missing",
        SkillFileState::Extra => "extra",
    }
}

/// The state of each file. The texts of both sides are only in JSON.
fn comparison_text(found: &SkillComparison) -> String {
    let mut text = format!("AIRK {}\n", found.release) + &destination_text(&found.destination);
    let name = literal(&found.skill.name);
    let _ = writeln!(text, "\n  {name:<20}{}", state_text(&found.skill));
    for file in &found.files {
        let state = match file.state {
            Some(state) => file_text(state),
            None if found.skill.state == SkillState::Missing => "in this release",
            None => "the same",
        };
        let _ = writeln!(text, "    {:<18}{state}", literal(&file.path));
    }
    text.push_str("\nWith --json you get the text of both sides.\n");
    text
}

fn other_copies(client: SkillClient, rows: &[&SkillRow]) -> String {
    let mut text = String::new();
    for copy in rows.iter().flat_map(|row| &row.other_copies) {
        let wins = match copy.wins {
            SkillPrecedence::This => {
                format!("{} uses the copy in the folder above", client.label())
            }
            SkillPrecedence::Other => format!("{} uses that copy instead", client.label()),
            SkillPrecedence::Unknown => {
                format!("{} does not say which copy it uses", client.label())
            }
        };
        let _ = writeln!(text, "Second copy    {}. {wins}.", shown_place(&copy.path));
    }
    text
}

fn inventory_text(found: &SkillInventory) -> String {
    let mut text = format!("AIRK {}\n", found.release) + &destination_text(&found.destination);
    text.push('\n');
    for row in &found.skills {
        let _ = writeln!(text, "  {:<20}{}", literal(&row.name), state_text(row));
    }
    text.push('\n');
    let client = found.destination.client;
    text.push_str(&other_copies(
        client,
        &found.skills.iter().collect::<Vec<_>>(),
    ));
    text.push_str(&left_text(found.running, &found.left_behind));
    text.push_str(&discovery(client));
    text
}

/// What AIRK cannot know from files.
fn discovery(client: SkillClient) -> String {
    format!(
        "AIRK cannot see whether {} found the skills. Open a new session and {}.\n",
        client.label(),
        in_client(client).0
    )
}

/// Every leftover, with what the user may do about it. While another program
/// works, a path can be the one that it uses.
fn left_text(running: bool, paths: &[String]) -> String {
    if running && paths.is_empty() {
        return "Another AIRK program is changing skills now. List them again when it has finished.\n"
            .into();
    }
    let advice = if running {
        "Another AIRK program is changing skills now and can be using it. List the skills again when it has finished."
    } else {
        "It can hold copies of skills that AIRK moved there. Look into it before you delete it."
    };
    let mut text = String::new();
    for path in paths {
        let _ = writeln!(
            text,
            "Left behind    {}\n               {advice}",
            shown_place(path)
        );
    }
    text
}

/// The leftovers that a review or result names. Only the advice depends on
/// what an inventory sees afterwards.
fn left_behind(personal: &PersonalSkills<'_>, folder: SkillFolder, paths: &[String]) -> String {
    if paths.is_empty() {
        return String::new();
    }
    let running = personal.inventory(folder).is_ok_and(|found| found.running);
    left_text(running, paths)
}

fn review_text(review: &SkillReview) -> String {
    let mut text = format!("AIRK {}\n", review.release) + &destination_text(&review.destination);
    let of = |plan| {
        let changes = review.changes.iter();
        changes
            .filter(move |change| change.plan == plan)
            .map(|change| &change.skill)
    };
    for (heading, plan) in [
        ("Install", SkillPlan::Install),
        ("Update", SkillPlan::Update),
        ("Remove", SkillPlan::Remove),
        ("Unchanged", SkillPlan::Unchanged),
    ] {
        let names: Vec<_> = of(plan).map(|skill| literal(&skill.name)).collect();
        if !names.is_empty() {
            let _ = writeln!(text, "{heading:<15}{}", names.join(", "));
        }
    }
    for skill in of(SkillPlan::Kept) {
        text.push_str(&kept(review.action, skill));
    }
    let changed: Vec<_> = [SkillPlan::Install, SkillPlan::Update, SkillPlan::Remove]
        .into_iter()
        .flat_map(of)
        .collect();
    text.push_str(&other_copies(review.destination.client, &changed));
    let verb = match review.action {
        SkillAction::Install => "Install",
        SkillAction::Update => "Update",
        SkillAction::Remove => "Remove",
    };
    let _ = match writes(review) {
        0 => writeln!(text, "Nothing to change."),
        count => writeln!(text, "{verb} {} in this folder.", counted(count)),
    };
    text
}

fn kept(action: SkillAction, skill: &SkillRow) -> String {
    format!(
        "Left alone     {}: {}\n",
        literal(&skill.name),
        kept_text(action, skill)
    )
}

fn kept_text(action: SkillAction, skill: &SkillRow) -> String {
    let next = if action == SkillAction::Install && skill.state == SkillState::Older {
        ". airk skills update replaces it"
    } else {
        ""
    };
    state_text(skill) + next
}

/// How a script applies this review.
fn next(review: &SkillReview) -> String {
    if writes(review) == 0 {
        return String::new();
    }
    let confirm = review
        .confirm
        .as_ref()
        .map_or_else(String::new, |name| format!(" --confirm {name}"));
    format!(
        "Request ID: {id}\nTo apply it, run the same command with --apply {id}{confirm} instead of --preview.\n",
        id = review.request_id
    )
}

/// The totals, the exact folder, and one line for each selected skill.
fn result_text(result: &SkillResult) -> String {
    let counts = &result.counts;
    let (done, count) = match result.action {
        SkillAction::Install => ("installed", counts.installed),
        SkillAction::Update => ("updated", counts.updated),
        SkillAction::Remove => ("removed", counts.removed),
    };
    let mut text = format!("{count} {done}");
    // An update can install a skill that an earlier, stopped update took away.
    if result.action == SkillAction::Update && counts.installed > 0 {
        let _ = write!(text, "    {} installed", counts.installed);
    }
    for (name, count) in [
        ("unchanged", counts.unchanged),
        ("left alone", counts.kept),
        ("failed", counts.failed),
        ("not attempted", counts.pending),
    ] {
        if count > 0 {
            let _ = write!(text, "    {count} {name}");
        }
    }
    text.push_str("    MCP settings unchanged\n");
    let client = result.destination.client;
    let _ = writeln!(
        text,
        "Client         {}\nDestination    {}{}",
        client.label(),
        shown_place(&result.destination.path),
        because(result.destination.chosen_by)
    );
    for row in &result.results {
        let _ = writeln!(
            text,
            "  {:<20}{}",
            literal(&row.skill.name),
            outcome_text(result.action, row)
        );
    }
    if counts.removed > 0 {
        let _ = writeln!(
            text,
            "A session in {} that is already open can still use them.",
            client.label()
        );
    } else if counts.installed + counts.updated > 0 {
        text.push_str(&discovery(client));
    }
    text
}

fn outcome_text(action: SkillAction, row: &SkillOutcomeRow) -> String {
    let mut text: String = match row.outcome {
        SkillOutcome::Installed => "installed".into(),
        SkillOutcome::Updated => "updated".into(),
        SkillOutcome::Removed => "removed".into(),
        SkillOutcome::Unchanged => format!("unchanged: {}", state_text(&row.skill)),
        SkillOutcome::Kept => format!("left alone: {}", kept_text(action, &row.skill)),
        SkillOutcome::Failed => "failed".into(),
        SkillOutcome::Pending => "not attempted".into(),
    };
    if let Some(error) = &row.error {
        let _ = write!(text, ". {}", visible(&error.message));
    }
    text
}

#[cfg(test)]
mod tests;
