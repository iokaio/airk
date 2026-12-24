// SPDX-License-Identifier: Apache-2.0
//! Every `airk` command that a message, a Help topic or a setup finish text names must be
//! one that this program serves. The real command parser decides.
use super::*;
use clap::error::ErrorKind;
use std::path::{Path, PathBuf};

/// Words before an unquoted `airk` that tell a person to run what follows.
const ASKS: [&str; 9] = [
    "run", "use", "try", "with", "inspect", "before", "through", "then", "by",
];
/// Text that only looks like a command.
const PROSE: [&str; 5] = [
    "airk admin I3 contract",
    "airk is already on PATH",
    "case or problem",
    "service lifecycle operations",
    "settings profiles?",
];

struct Named {
    place: String,
    command: String,
    problem: Option<String>,
}

/// The string literals of one Rust source file, without its comments and test modules.
fn literals(source: &str) -> Vec<(usize, String)> {
    let text: Vec<char> = source.chars().collect();
    let starts = |at: usize, word: &str| {
        word.chars()
            .enumerate()
            .all(|(step, expected)| text.get(at + step) == Some(&expected))
    };
    let (mut found, mut at, mut line) = (Vec::new(), 0, 1);
    let (mut depth, mut tests) = (0_usize, None);
    while at < text.len() {
        let from = at;
        match text[at] {
            '/' if starts(at, "//") => {
                while at < text.len() && text[at] != '\n' {
                    at += 1;
                }
            }
            '/' if starts(at, "/*") => {
                while at < text.len() && !starts(at, "*/") {
                    at += 1;
                }
                at += 2;
            }
            '#' if starts(at, "#[cfg(test)]") => {
                at += "#[cfg(test)]".len();
                let item: String = text[at..].iter().take(80).collect();
                let item = item.trim_start();
                if item.starts_with("mod ") && item.lines().next().unwrap().ends_with('{') {
                    tests.get_or_insert(depth);
                }
            }
            '{' => (depth, at) = (depth + 1, at + 1),
            '}' => {
                (depth, at) = (depth.saturating_sub(1), at + 1);
                if tests == Some(depth) {
                    tests = None;
                }
            }
            '\'' if text.get(at + 1) == Some(&'\\') => {
                at += 3;
                while at < text.len() && text[at] != '\'' {
                    at += 1;
                }
                at += 1;
            }
            '\'' if text.get(at + 2) == Some(&'\'') => at += 3,
            'r' if (starts(at, "r\"") || starts(at, "r#"))
                && (at == 0 || !(text[at - 1].is_alphanumeric() || text[at - 1] == '_')) =>
            {
                let hashes = text[at + 1..].iter().take_while(|c| **c == '#').count();
                at += 1 + hashes;
                if text.get(at) != Some(&'"') {
                    continue;
                }
                let close = format!("\"{}", "#".repeat(hashes));
                at += 1;
                let begin = at;
                while at < text.len() && !starts(at, &close) {
                    at += 1;
                }
                if tests.is_none() {
                    found.push((line, text[begin..at.min(text.len())].iter().collect()));
                }
                at += close.len();
            }
            '"' => {
                let mut value = String::new();
                at += 1;
                while at < text.len() && text[at] != '"' {
                    if text[at] != '\\' {
                        value.push(text[at]);
                        at += 1;
                        continue;
                    }
                    match text.get(at + 1) {
                        Some('\n' | '\r') => {
                            at += 1;
                            while text.get(at).is_some_and(|c| c.is_whitespace()) {
                                at += 1;
                            }
                            continue;
                        }
                        Some('n') => value.push('\n'),
                        Some(other) => value.push(*other),
                        None => {}
                    }
                    at += 2;
                }
                at += 1;
                if tests.is_none() {
                    found.push((line, value));
                }
            }
            _ => at += 1,
        }
        line += text[from..at.min(text.len())]
            .iter()
            .filter(|c| **c == '\n')
            .count();
    }
    found
}

/// The parser's answer for the words after `airk`. `None` means that the command works.
fn problem(words: &[String], open: bool) -> Option<String> {
    let mut placeholder = open;
    let mut arguments = vec!["airk".to_owned()];
    for word in words {
        // `[--json]` is optional, `on|off` and `list/retry` are choices.
        let word = word.trim_matches(['[', ']']);
        let choice = word.split(['|', '/']).next().unwrap_or_default();
        let blank = |c: char| matches!(c, '<' | '{' | '…' | '$' | '%' | '@') || c == '.';
        if word.is_empty() || word == "\\" {
            continue;
        }
        if word.starts_with(blank) || word.chars().all(|c| c.is_ascii_uppercase() || c == '_') {
            placeholder = true;
            if word.contains("COMMAND") {
                return None;
            }
            arguments.push("x".into());
        } else {
            arguments.push(choice.to_owned());
        }
    }
    let given: Vec<_> = arguments[1..].iter().map(OsString::from).collect();
    if let Some((name, _)) = crate::contract::retired::removed(&given, &Cli::command()) {
        return Some(format!("{name} was removed"));
    }
    let error = match Cli::try_parse_from(&arguments) {
        Ok(_) => return None,
        Err(error) => error,
    };
    match error.kind() {
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion | ErrorKind::MissingRequiredArgument => {
            None
        }
        ErrorKind::InvalidSubcommand
        | ErrorKind::UnknownArgument
        | ErrorKind::MissingSubcommand
        | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
            Some(format!("{:?}: {arguments:?}", error.kind()))
        }
        _ if placeholder => None,
        kind => Some(format!("{kind:?}: {arguments:?}")),
    }
}

/// The commands that `text` names, with the parser's answer for each of them.
fn named(root: &clap::Command, place: &str, text: &str) -> Vec<Named> {
    let mut found = Vec::new();
    for (at, word) in text
        .match_indices("airk")
        .chain(text.match_indices("{CLI_NAME}"))
    {
        let before = &text[..at];
        let rest = &text[at + word.len()..];
        if before.ends_with(|c: char| c.is_alphanumeric() || "/\\.-_".contains(c))
            || !rest.starts_with(' ')
            || PROSE.iter().any(|prose| text[at..].starts_with(prose))
        {
            continue;
        }
        let quote = before.chars().last().filter(|c| "`'\"".contains(*c));
        let end = rest
            .find(|c: char| c == '\n' || quote.map_or("`'\"".contains(c), |quote| c == quote))
            .unwrap_or(rest.len());
        let mut words = Vec::new();
        // `"what to change"` is one value.
        let rest = rest[..end]
            .split('"')
            .enumerate()
            .map(|(part, text)| if part % 2 == 0 { text } else { "<text>" })
            .collect::<String>();
        for word in rest.split_whitespace() {
            let trimmed = word.trim_end_matches(['.', ',', ';', ':', ')']);
            // An ellipsis stands for the rest of the command.
            let whole = quote.is_some() || trimmed.is_empty();
            words.push(if whole { word } else { trimmed }.to_owned());
            if !whole && trimmed != word {
                break;
            }
        }
        let asked = before
            .split_whitespace()
            .next_back()
            .is_some_and(|last| ASKS.contains(&last.to_lowercase().as_str()))
            || before.ends_with('\n');
        let mut node = root;
        let mut length = 0;
        while let Some(next) = words
            .get(length)
            .and_then(|word| node.find_subcommand(word))
        {
            (node, length) = (next, length + 1);
        }
        let command = quote.is_some() || asked;
        let article = before.ends_with("the ") || before.ends_with("this ");
        if !command && (length == 0 || article) {
            continue;
        }
        if quote.is_none() {
            // The sentence goes on after the command and its flags.
            let mut end = length;
            while let Some(word) = words.get(end) {
                let next = node.find_subcommand(word);
                if next.is_none()
                    && !word.starts_with(['-', '<', '{'])
                    && (end > length || !node.is_subcommand_required_set())
                {
                    break;
                }
                (node, end) = (next.unwrap_or(node), end + 1);
            }
            words.truncate(end.max(1));
        }
        // Names the product and a fact about it, such as a version, not a command.
        if length == 0
            && words
                .first()
                .is_none_or(|word| word.starts_with(['{', '$', '%']))
        {
            continue;
        }
        let open = words.last().is_some_and(|word| word.starts_with("--"));
        found.push(Named {
            place: place.into(),
            command: format!("airk {}", words.join(" ")),
            problem: problem(&words, open),
        });
    }
    // `Use workbench search` and "`citation open`" name a command without the program.
    for (at, mark) in text.match_indices([' ', '`']) {
        let after = &text[at + 1..];
        let verb = text[..at]
            .rsplit(|c: char| !c.is_alphanumeric())
            .next()
            .unwrap_or_default();
        if (mark == " " && !["Use", "use", "Run", "run"].contains(&verb))
            || PROSE.iter().any(|prose| after.starts_with(prose))
        {
            continue;
        }
        let mut words = after.split([' ', '\n', ',', '.']);
        let (Some(group), Some(next)) = (words.next(), words.next()) else {
            continue;
        };
        if !next.is_empty()
            && !group.contains('`')
            && root
                .find_subcommand(group)
                .is_some_and(clap::Command::has_subcommands)
        {
            found.push(Named {
                place: place.into(),
                command: format!("{group} {next}"),
                problem: Some("write the whole command, with airk".into()),
            });
        }
    }
    found
}

fn rust_files(folder: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        // Test support and the setup journey fixture are never shown to a person.
        if name.contains("test") || name.contains("fixture") || name == "in_place_journey.rs" {
            continue;
        }
        if path.is_dir() {
            rust_files(&path, files);
        } else if name.ends_with(".rs") {
            files.push(path);
        }
    }
}

fn survey() -> Vec<Named> {
    let mut root = Cli::command();
    root.build();
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |path: &Path| {
        std::fs::read_to_string(path)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
            .replace("\r\n", "\n")
    };
    let mut found = Vec::new();

    let mut files = Vec::new();
    for entry in std::fs::read_dir(repository.join("crates")).unwrap() {
        let source = entry.unwrap().path().join("src");
        if source.is_dir() {
            rust_files(&source, &mut files);
        }
    }
    assert!(files.len() > 200, "{} source files", files.len());
    files.sort();
    for path in files {
        let shown = path
            .strip_prefix(&repository)
            .unwrap()
            .display()
            .to_string();
        for (line, text) in literals(&read(&path)) {
            // A command often stands on its own line of a longer message.
            let text = text.replace("\\n", "\n");
            found.extend(named(&root, &format!("{shown}:{line}"), &text));
        }
    }

    let topics = "crates/airk-mcp/src/help/docs.md";
    for (line, text) in read(&repository.join(topics)).lines().enumerate() {
        // Search words are what a person might type, not advice.
        if !text.starts_with("words:") {
            found.extend(named(&root, &format!("{topics}:{}", line + 1), text));
        }
    }
    for (command, help) in help_catalog() {
        for text in help.lines().map(str::trim) {
            if !text.starts_with("Usage:") && !text.starts_with("airk ") {
                found.extend(named(&root, &format!("help of `airk {command}`"), text));
            }
        }
    }

    // The container build has no installer sources.
    if repository.join(".github").is_dir() {
        for path in [
            "installers/unix-finish.sh.in",
            "installers/linux/README.txt.in",
            "installers/linux/install.sh.in",
            "installers/macos/README.txt.in",
            "installers/macos/Install AIRK.command.in",
            "installers/windows/airk-service.iss",
        ] {
            for (line, text) in read(&repository.join(path)).lines().enumerate() {
                if !text.trim_start().starts_with(['#', ';']) {
                    found.extend(named(&root, &format!("{path}:{}", line + 1), text));
                }
            }
        }
    }
    found
}

#[test]
fn every_named_airk_command_is_one_that_the_program_serves() {
    // Clap builds the whole tree; give it a thread with room to do so.
    let found = std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(survey)
        .unwrap()
        .join()
        .unwrap();
    for expected in [
        "airk open",
        "airk service start",
        "airk folder add <path> --name <name>",
    ] {
        assert!(
            found.iter().any(|named| named.command == expected),
            "the survey no longer reads {expected}"
        );
    }
    let refused: Vec<_> = found
        .iter()
        .filter_map(|named| {
            let problem = named.problem.as_ref()?;
            Some(format!("{}: `{}`: {problem}", named.place, named.command))
        })
        .collect();
    assert!(
        refused.is_empty(),
        "{} of {} named commands do not work:\n{}",
        refused.len(),
        found.len(),
        refused.join("\n")
    );
}

#[test]
fn the_survey_tells_a_command_from_other_text() {
    let mut root = Cli::command();
    root.build();
    let refused = |text: &str| {
        named(&root, "", text)
            .iter()
            .map(|named| named.problem.is_some())
            .collect::<Vec<_>>()
    };
    for text in [
        "Run `airk coverage`.",
        "inspect airk coverage",
        "Run `airk library setup --root <folder>`.",
        "rebuild the index with airk index --full",
        "use `airk runtime ensure` instead",
        "Run airk service frobnicate now.",
        "Use `airk search --nonsense`.",
        "Use folder add, edit or remove.",
        "Use it, or `job show` for one job.",
    ] {
        assert_eq!(refused(text), [true], "{text}");
    }
    for text in [
        "Run airk open to add your first folder.",
        "Use `airk open workbench` for the browser.",
        "Run `airk folder add <path> --name <name>`.",
        "airk service status reports it",
        "Use airk service requests --runtime-dir <control> retry {nonce} with it.",
        "Run `airk search \"what to find\"`.",
    ] {
        assert_eq!(refused(text), [false], "{text}");
    }
    for text in [
        "This airk image is not installed.",
        "the airk link was left",
    ] {
        assert!(refused(text).is_empty(), "{text}");
    }
    let source = "// \"airk a\"\nlet x = \"one \\\n   two\";\n#[cfg(test)]\nmod t {\n \"no\"; { '}' }\n}\nr#\"th\"ree\"#;";
    assert_eq!(
        literals(source),
        [(2, "one two".to_owned()), (8, "th\"ree".to_owned())]
    );
}
