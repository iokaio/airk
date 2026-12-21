// SPDX-License-Identifier: Apache-2.0
//! Public commands that AIRK 1.10 removed (read contract section 7, row 21).
//!
//! A removed name exits 2 with `command_removed` and the current command as
//! a hint. So does a removed option of a command that stays. Both are
//! recognized from the raw arguments, before the parser and its Help and
//! before any service contact, and run nothing. No adapter accepts them.
use super::reply::CliFailure;
use std::ffi::OsString;

/// Each removed command path and the command that replaces it. The longest
/// path that matches decides, and among equal paths an option of
/// [`RETIRED_OPTIONS`]. `None` means that nothing replaces it.
pub const RETIRED_COMMANDS: &[(&str, Option<&str>)] = &[
    ("admin", Some("airk open admin")),
    ("admin url", Some("airk open admin --url")),
    ("agents", Some("airk mcp status")),
    (
        "agents connect",
        Some("airk mcp connect <client> --in <folder-or-group>"),
    ),
    ("agents hooks", None),
    ("agents manual", Some("airk mcp config <client>")),
    ("agents remove", Some("airk mcp disconnect <client>")),
    (
        "agents repair",
        Some("airk mcp connect <client> --in <folder-or-group>"),
    ),
    ("agents sessions", None),
    ("agents silence", None),
    ("agents skills", Some("airk skills list")),
    ("case", None),
    ("citation", Some("airk verify <citation>")),
    ("citation open", Some("airk read <path>")),
    ("citation snapshot", None),
    (
        "code-facts",
        Some("airk search <name> --match exact --kind definition --detail"),
    ),
    ("configure", None),
    ("context", Some("airk read <path> --lines <start>:<end>")),
    ("facts", Some("airk overview --focus requirements")),
    ("feedback", None),
    ("files", Some("airk search <name> --kind file")),
    ("find", Some("airk search <query>")),
    (
        "folder approve",
        Some("airk folder add <path> --name <name> --apply <request-id>"),
    ),
    ("folder receipt", Some("airk doctor --request <request-id>")),
    ("folders", Some("airk folder tree --in <folder-or-group>")),
    ("imports", Some("airk overview --focus dependencies")),
    ("info", Some("airk read <path> --outline --detail")),
    ("init", Some("airk folder add <path> --name <name>")),
    (
        "index watch status",
        Some("airk index status --in <folder-or-group>"),
    ),
    ("inspect", Some("airk index status --in <folder-or-group>")),
    ("jobs", Some("airk job list")),
    ("jobs cancel", Some("airk job cancel <job-id>")),
    ("jobs get", Some("airk job show <job-id>")),
    ("jobs retry", Some("airk index refresh --in <folder>")),
    ("library", Some("airk folder list")),
    ("library change", Some("airk folder edit <folder>")),
    ("library describe", None),
    (
        "library rename",
        Some("airk folder edit <folder> --rename <name>"),
    ),
    ("library retire", Some("airk folder remove <folder>")),
    (
        "library set-create",
        Some("airk group create <name> --member <folder>"),
    ),
    ("library set-delete", Some("airk group remove <group>")),
    (
        "library set-rename",
        Some("airk group edit <group> --rename <name>"),
    ),
    (
        "library setup",
        Some("airk folder add <path> --name <name>"),
    ),
    (
        "library setup-apply",
        Some("airk folder add <path> --name <name> --apply <request-id>"),
    ),
    ("library show", Some("airk folder show <folder>")),
    ("outline", Some("airk read <path> --outline")),
    ("parse", Some("airk batch --input <file>")),
    ("progress", Some("airk index status --in <folder-or-group>")),
    ("project", Some("airk group show <group>")),
    ("projects", Some("airk folder list")),
    (
        "read-document",
        Some("airk read <path> --sheet <name> --range <cells>"),
    ),
    ("records", None),
    (
        "refs",
        Some("airk search <name> --match exact --kind reference"),
    ),
    ("related", Some("airk map <target>")),
    ("relationships", Some("airk map <target> --focus trace")),
    ("result", None),
    ("rotate", None),
    ("scope", Some("airk search <query> --in <folder-or-group>")),
    (
        "scope default",
        Some("airk group default --workspace <path> --in <folder-or-group>"),
    ),
    ("scope defaults", Some("airk mcp status")),
    ("scope resolve", Some("airk search <query> --json")),
    ("service inventory", Some("airk doctor")),
    ("service login", Some("airk service settings")),
    ("service purge", Some("airk open diagnostics")),
    ("service purge-plan", Some("airk open diagnostics")),
    ("settings", Some("airk open admin")),
    (
        "symbol",
        Some("airk search <name> --match exact --kind definition"),
    ),
    ("tests", Some("airk map <target> --focus tests")),
    ("tools", Some("airk help --all")),
    (
        "tools call",
        Some("airk search <query> --in <folder-or-group>"),
    ),
    ("tools shell", Some("airk batch --input <file>")),
    ("trail", None),
    ("usage", None),
    ("workbench", Some("airk open workbench")),
];

/// One removed option of a command path, of a removed one or of one that
/// stays.
pub struct RetiredOption {
    pub path: &'static str,
    pub option: &'static str,
    /// The one value that is meant. `None` means any use of the option.
    pub value: Option<&'static str>,
    pub replacement: Option<&'static str>,
}

const fn option(
    path: &'static str,
    option: &'static str,
    value: Option<&'static str>,
    replacement: Option<&'static str>,
) -> RetiredOption {
    RetiredOption {
        path,
        option,
        value,
        replacement,
    }
}

const REFRESH: Option<&str> = Some("airk index refresh --in <folder-or-group>");
const GROUPS: Option<&str> = Some("airk group list");
const EXPORT: Option<&str> = Some("airk service logs --export <file>");

/// The removed options that need another replacement than their command.
pub const RETIRED_OPTIONS: &[RetiredOption] = &[
    option("help", "--args", None, Some("airk help <command>")),
    option("index", "--full", None, REFRESH),
    option("library list", "--kind", Some("projects"), GROUPS),
    option("library list", "--kind", Some("memberships"), GROUPS),
    option(
        "library list",
        "--kind",
        Some("sources"),
        Some("airk folder show <folder>"),
    ),
    option("library list", "--kind", Some("contexts"), None),
    option("library list", "--kind", Some("grants"), None),
    option(
        "library show",
        "--set",
        None,
        Some("airk group show <group>"),
    ),
    option("open", "--for-folder", None, Some("airk open admin")),
    option("open", "--page", None, Some("airk open admin")),
    option(
        "open",
        "--page",
        Some("diagnostics"),
        Some("airk open diagnostics"),
    ),
    option("open", "--page", Some("help"), Some("airk open help")),
    option("open", "--page", Some("overview"), Some("airk open")),
    option("open", "--path", None, None),
    option("open", "--show-index", None, Some("airk open admin")),
    option("service logs", "--all", None, EXPORT),
    option("service logs", "--output-file", None, EXPORT),
    option("service logs", "--raw", None, Some("airk open diagnostics")),
];

/// Selection and output options that every public command had. A command that
/// defines one of them itself keeps it.
const RETIRED_EVERYWHERE: &[&str] = &[
    "--output",
    "--root",
    "--collection",
    "--service-project",
    "--data-dir",
    "--index",
    "--set",
    "--project",
    "--workspace",
    "--runtime-dir",
    "--format",
    "--project-binding",
];

/// Private commands below a removed name. AIRK's own installer and processes
/// start them.
const PRIVATE: &[&[&str]] = &[
    &["agents", "hooks", "remove-all"],
    &["workbench", "owner-stdio"],
    &["workbench", "child-mcp"],
    &["workbench", "evidence-mcp"],
];

/// Global options that take a separate value, so their value is never read
/// as the command word.
const GLOBAL_VALUE_OPTIONS: &[&str] = &[
    "--output",
    "--service-runtime-dir",
    "--service-project",
    "--root",
    "--data-dir",
    "--collection",
    "--fixture-i4-root",
];

const HELP: [&str; 2] = ["--help", "-h"];

/// The leading command words of `arguments` (the program name excluded), up
/// to the first argument the global options, `--json` and the Help switch do
/// not explain.
pub fn words(arguments: &[OsString]) -> Vec<&str> {
    let mut words = Vec::new();
    let mut rest = arguments.iter().map(|argument| argument.to_str());
    while let Some(Some(word)) = rest.next() {
        if GLOBAL_VALUE_OPTIONS.contains(&word) {
            rest.next();
            continue;
        }
        let joined = GLOBAL_VALUE_OPTIONS.iter().any(|option| {
            word.strip_prefix(option)
                .is_some_and(|value| value.starts_with('='))
        });
        if joined || word == "--json" || HELP.contains(&word) {
            continue;
        }
        if word.starts_with('-') {
            break;
        }
        words.push(word);
    }
    words
}

/// The first command word, if one precedes any other argument.
pub fn command_word(arguments: &[OsString]) -> Option<&str> {
    words(arguments).first().copied()
}

/// The command that `words` names in `grammar`, and its path. `None` for a
/// private command, which keeps its own options.
fn current<'a>(grammar: &'a clap::Command, words: &[&str]) -> Option<(&'a clap::Command, String)> {
    let (mut command, mut path) = (grammar, String::from("airk"));
    for word in words {
        let Some(next) = command.find_subcommand(word) else {
            break;
        };
        if next.is_hide_set() {
            return None;
        }
        path.push(' ');
        path.push_str(next.get_name());
        command = next;
    }
    Some((command, path))
}

/// The long options of `arguments` before `--`, each with the value that is
/// joined to it or follows it. What an option of `command` takes as its value
/// is not an option.
fn options<'a>(
    arguments: &'a [OsString],
    command: Option<&clap::Command>,
) -> Vec<(&'a str, Option<&'a str>)> {
    let takes_value = |name: &str| {
        GLOBAL_VALUE_OPTIONS.contains(&name)
            || command.is_some_and(|command| {
                command.get_arguments().any(|argument| {
                    argument.get_action().takes_values()
                        && argument.get_long() == name.strip_prefix("--")
                })
            })
    };
    let mut found = Vec::new();
    let mut rest = arguments
        .iter()
        .map(|argument| argument.to_str().unwrap_or_default())
        .take_while(|argument| *argument != "--")
        .peekable();
    while let Some(argument) = rest.next() {
        if !argument.starts_with("--") {
            continue;
        }
        match argument.split_once('=') {
            Some((name, value)) => found.push((name, Some(value))),
            None => {
                found.push((argument, rest.peek().copied()));
                if takes_value(argument) {
                    rest.next();
                }
            }
        }
    }
    found
}

/// The refusal for a removed command or option, if `arguments` names one.
/// `grammar` is the parser as it is now.
pub fn removed(arguments: &[OsString], grammar: &clap::Command) -> Option<(String, CliFailure)> {
    let words = words(arguments);
    if PRIVATE.iter().any(|private| words.starts_with(private)) {
        return None;
    }
    let command = current(grammar, &words);
    let options = options(arguments, command.as_ref().map(|(command, _)| *command));
    let below = |path: &str| {
        let path: Vec<_> = path.split(' ').collect();
        words.starts_with(&path).then_some(path.len())
    };
    let commands = RETIRED_COMMANDS.iter().filter_map(|(path, replacement)| {
        Some(((below(path)?, 0), *path, (*path).to_owned(), *replacement))
    });
    let forms = RETIRED_OPTIONS.iter().filter_map(|form| {
        let length = below(form.path)?;
        options
            .iter()
            .any(|(name, value)| {
                *name == form.option && (form.value.is_none() || form.value == *value)
            })
            .then(|| match form.value {
                Some(value) => (
                    (length, 2),
                    form.path,
                    format!("{} {} {value}", form.path, form.option),
                    form.replacement,
                ),
                None => (
                    (length, 1),
                    form.path,
                    format!("{} {}", form.path, form.option),
                    form.replacement,
                ),
            })
    });
    // Without a subcommand, `airk index` indexed. Its Help stays.
    let asks_help = arguments
        .iter()
        .take_while(|argument| *argument != "--")
        .any(|argument| HELP.iter().any(|help| argument == help));
    let bare =
        (words == ["index"] && !asks_help).then(|| ((1, 0), "index", "index".to_owned(), REFRESH));
    let longest = commands
        .chain(forms)
        .chain(bare)
        .max_by_key(|(length, ..)| *length);
    if let Some((_, path, name, replacement)) = longest {
        let message = match replacement {
            Some(hint) => {
                format!("\"airk {name}\" was removed in AIRK 1.10. Use \"{hint}\" instead.")
            }
            None => format!("\"airk {name}\" was removed in AIRK 1.10. Nothing replaces it."),
        };
        let failure = CliFailure::usage("command_removed", &message)
            .with_hint(replacement.unwrap_or("airk help"));
        return Some((path.to_owned(), failure));
    }
    let (command, path) = command?;
    let defines = |command: &clap::Command, name: &str| {
        command.get_arguments().any(|argument| {
            !argument.is_global_set() && argument.get_long() == name.strip_prefix("--")
        })
    };
    let (option, _) = options
        .into_iter()
        .find(|(name, _)| RETIRED_EVERYWHERE.contains(name) && !defines(command, name))?;
    let (what, hint) = if option == "--output" || option == "--format" {
        ("Get JSON with --json.", format!("{path} --json"))
    } else if defines(command, "--in") {
        (
            "Choose the scope with --in.",
            format!("{path} --in <folder-or-group>"),
        )
    } else {
        ("See the options of this command.", format!("{path} --help"))
    };
    let failure = CliFailure::usage(
        "usage",
        &format!("{option} was removed in AIRK 1.10. {what}"),
    )
    .with_hint(&hint);
    let name = path.strip_prefix("airk ").unwrap_or("airk");
    Some((name.to_owned(), failure))
}
