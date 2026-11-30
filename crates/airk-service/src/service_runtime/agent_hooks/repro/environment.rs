// SPDX-License-Identifier: Apache-2.0
//! Literal project settings and attributed CI command sites.

use super::source::safe_token;
use super::{Evidence, ScanBudget, load, receipts::ReproTest};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Os {
    Any,
    Windows,
    Other,
}

impl Os {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Any => "unconditional",
            Self::Windows => "Windows",
            Self::Other => "non-Windows",
        }
    }
}

#[derive(Debug)]
pub(super) struct Framework {
    pub(super) name: String,
    pub(super) line: u32,
    pub(super) os: Os,
}

pub(super) struct Project {
    pub(super) path: String,
    pub(super) frameworks: Vec<Framework>,
    pub(super) cargo: Option<ReproTest>,
}

fn framework(value: &str) -> bool {
    safe_token(value, 23)
        && value.strip_prefix("net").is_some_and(|suffix| {
            (1..=20).contains(&suffix.len())
                && suffix.starts_with(|ch: char| ch.is_ascii_digit())
                && suffix
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-".contains(&b))
        })
}

fn group(line: &str) -> Option<Os> {
    if line == "<PropertyGroup>" {
        return Some(Os::Any);
    }
    let condition = line
        .strip_prefix("<PropertyGroup Condition=\"")?
        .strip_suffix("\">")?;
    let compact: String = condition
        .chars()
        .filter(|ch| !ch.is_ascii_whitespace())
        .collect();
    if compact.eq_ignore_ascii_case("'$(OS)'=='Windows_NT'") {
        Some(Os::Windows)
    } else if compact.eq_ignore_ascii_case("'$(OS)'!='Windows_NT'") {
        Some(Os::Other)
    } else {
        None
    }
}

fn target_frameworks(text: &str, scan: &ScanBudget<'_>) -> Option<Vec<Framework>> {
    let mut groups = None;
    let mut rows = Vec::<Framework>::new();
    let mut comment = false;
    for item in scan.iter(text.lines().enumerate()) {
        let (offset, raw) = item.ok()?;
        let line = raw.trim_start_matches('\u{feff}').trim();
        if line.starts_with("<!--") {
            comment = !line.ends_with("-->");
            continue;
        }
        if comment {
            comment = !line.ends_with("-->");
            continue;
        }
        if line.starts_with("<PropertyGroup") {
            if groups.is_some() {
                return None;
            }
            groups = Some(group(line));
        } else if line == "</PropertyGroup>" {
            groups.take()?;
        }
        if !line.starts_with("<TargetFramework") {
            continue;
        }
        let os = groups.flatten()?;
        let values = line
            .strip_prefix("<TargetFrameworks>")
            .and_then(|tail| tail.strip_suffix("</TargetFrameworks>"))
            .or_else(|| {
                line.strip_prefix("<TargetFramework>")
                    .and_then(|tail| tail.strip_suffix("</TargetFramework>"))
            })?;
        if line.starts_with("<TargetFramework>") && values.contains(';') {
            return None;
        }
        for name in values.split(';').map(str::trim) {
            if rows.len() == 6
                || !framework(name)
                || rows.iter().any(|row| row.name == name && row.os == os)
            {
                return None;
            }
            rows.push(Framework {
                name: name.to_owned(),
                line: offset as u32 + 1,
                os,
            });
        }
    }
    (!rows.is_empty() && groups.is_none() && !comment).then_some(rows)
}

pub(super) fn project(
    evidence: &mut Evidence<'_>,
    test: &str,
    name: &str,
    rust: bool,
    scan: &ScanBudget<'_>,
) -> Option<Project> {
    let (parent, leaf) = test.rsplit_once('/').unwrap_or(("", test));
    if !rust {
        let folder = parent.rsplit('/').next()?;
        if folder.is_empty() || !safe_token(folder, 64) {
            return None;
        }
        let path = format!("{parent}/{folder}.csproj");
        let text = load(evidence, &path, scan)?;
        if text.contains("EnableDefaultCompileItems")
            || text.contains("<Compile ")
            || text.contains("<Import ")
        {
            return None;
        }
        return Some(Project {
            frameworks: target_frameworks(&text, scan)?,
            path,
            cargo: None,
        });
    }
    let (folder, lib) = if parent == "src" || parent.ends_with("/src") {
        (parent.strip_suffix("src")?, true)
    } else {
        (parent.strip_suffix("tests")?, false)
    };
    if !folder.is_empty() && !folder.ends_with('/') || lib && leaf != "lib.rs" {
        return None;
    }
    let path = format!("{folder}Cargo.toml");
    let text = load(evidence, &path, scan)?;
    scan.charge_matches(1).ok()?;
    let manifest = toml::from_str::<toml::Value>(&text).ok()?;
    let package = manifest.get("package")?;
    let package_name = package.get("name")?.as_str()?;
    let target = if lib {
        let library = manifest.get("lib");
        if library.is_some_and(|lib| {
            lib.get("path").is_some()
                || lib.get("test").and_then(toml::Value::as_bool) == Some(false)
        }) {
            return None;
        }
        match library.and_then(|lib| lib.get("name")) {
            Some(name) => name.as_str()?.to_owned(),
            None => package_name.replace('-', "_"),
        }
    } else {
        if package.get("autotests").and_then(toml::Value::as_bool) == Some(false)
            || manifest.get("test").is_some()
        {
            return None;
        }
        leaf.strip_suffix(".rs")?.to_owned()
    };
    if !safe_token(package_name, 64)
        || !safe_token(&target, 64)
        || !name.split("::").all(|part| safe_token(part, 64))
    {
        return None;
    }
    Some(Project {
        path,
        frameworks: Vec::new(),
        cargo: Some(ReproTest {
            package: package_name.to_owned(),
            target,
            name: name.to_owned(),
            directory: folder.trim_end_matches('/').to_owned(),
            lib,
        }),
    })
}

#[derive(Debug)]
pub(super) struct Command {
    pub(super) line: u32,
    pub(super) framework: Option<(String, u32)>,
    pub(super) runners: Vec<(String, u32)>,
}

fn runner(word: &str) -> bool {
    ["windows-", "ubuntu-", "macos-"]
        .iter()
        .any(|prefix| word.starts_with(prefix))
        && safe_token(word, 32)
}

type RunnerSites = Vec<(String, u32)>;

fn ci_runners(run: Option<(&str, u32)>, matrix: Option<(&str, RunnerSites)>) -> RunnerSites {
    let Some((value, line)) = run else {
        return Vec::new();
    };
    if runner(value) {
        return vec![(value.to_owned(), line)];
    }
    let Some((key, entries)) = matrix else {
        return Vec::new();
    };
    if value
        .strip_prefix("\x24{{ matrix.")
        .and_then(|tail| tail.strip_suffix(" }}"))
        == Some(key)
    {
        entries
    } else {
        Vec::new()
    }
}

fn matrix_row(text: &str, line: u32) -> Option<(&str, RunnerSites)> {
    let (key, items) = text.split_once(": [")?;
    let mut entries = Vec::new();
    for raw in items.strip_suffix(']')?.split(',') {
        let name = raw.trim().trim_matches(['"', '\'']);
        if entries.len() == 4 || !runner(name) {
            return None;
        }
        entries.push((name.to_owned(), line));
    }
    (!entries.is_empty() && safe_token(key, 32)).then_some((key, entries))
}

fn target_match(words: &[&str], project: &Project, cwd: &str) -> bool {
    if let Some(test) = &project.cargo {
        let Some(mut args) = words.strip_prefix(&["cargo", "test"]) else {
            return false;
        };
        let mut package = false;
        let mut target = false;
        let mut manifest = None;
        loop {
            args = match args {
                [] => break,
                ["-p" | "--package", name, rest @ ..] if !package && *name == test.package => {
                    package = true;
                    rest
                }
                ["--lib", rest @ ..] if test.lib && !target => {
                    target = true;
                    rest
                }
                ["--test", name, rest @ ..] if !test.lib && !target && *name == test.target => {
                    target = true;
                    rest
                }
                ["--manifest-path", path, rest @ ..] if manifest.is_none() => {
                    manifest = Some(*path);
                    rest
                }
                ["--locked" | "--offline", rest @ ..] => rest,
                _ => return false,
            };
        }
        return package
            && target
            && project_path_matches(manifest.unwrap_or("Cargo.toml"), cwd, &project.path);
    }
    let ["dotnet", "test", file, args @ ..] = words else {
        return false;
    };
    if !project_path_matches(file, cwd, &project.path) {
        return false;
    }
    let mut args = args;
    let mut selected_framework = false;
    loop {
        args = match args {
            [] => return true,
            ["-f" | "--framework", name, rest @ ..]
                if !selected_framework
                    && project.frameworks.iter().any(|item| item.name == *name) =>
            {
                selected_framework = true;
                rest
            }
            ["--no-build" | "--no-restore", rest @ ..] => rest,
            [
                "-v" | "--verbosity",
                "quiet" | "minimal" | "normal" | "detailed",
                rest @ ..,
            ] => rest,
            ["-c" | "--configuration", "Debug" | "Release", rest @ ..] => rest,
            _ => return false,
        };
    }
}

fn project_path_matches(file: &str, cwd: &str, project: &str) -> bool {
    let path = file.trim_matches(['"', '\'']).replace('\\', "/");
    let relative = path.strip_prefix("./").unwrap_or(&path);
    if cwd.is_empty() {
        relative == project
    } else {
        format!("{cwd}/{relative}") == project
    }
}

type CommandSite = (u32, Option<(String, u32)>);

fn command_at(
    lines: &[&str],
    row: usize,
    project: &Project,
    cwd: &str,
    scan: &ScanBudget<'_>,
) -> Option<CommandSite> {
    let line = lines[row];
    let trimmed = line.trim_start();
    let run = trimmed
        .strip_prefix("- ")
        .unwrap_or(trimmed)
        .strip_prefix("run: ")?;
    let indent = |text: &str| text.len() - text.trim_start().len();
    let mut command = Vec::new();
    if matches!(run, ">" | ">-" | ">+") {
        for item in scan.iter(lines.iter().enumerate().skip(row + 1)) {
            let (i, next) = item.ok()?;
            if indent(next) <= indent(line) {
                break;
            }
            if command.len() == 5 || next.trim().is_empty() {
                return None;
            }
            command.push((i as u32 + 1, *next));
        }
    } else {
        command.push((row as u32 + 1, run));
    }
    let (first, _) = command.first()?;
    let mut argv = Vec::new();
    for (site, portion) in command.iter().copied() {
        for word in scan.iter(portion.split_ascii_whitespace()) {
            if argv.len() == 48 {
                return None;
            }
            argv.push((word.ok()?, site));
        }
    }
    let words: Vec<_> = argv.iter().map(|&(arg, _)| arg).collect();
    if !target_match(&words, project, cwd) {
        return None;
    }
    let found = argv.windows(2).find_map(|w| {
        (matches!(w[0].0, "-f" | "--framework") && framework(w[1].0))
            .then(|| (w[1].0.to_owned(), w[1].1))
    });
    Some((*first, found))
}

pub(super) fn workflow(
    text: &str,
    project: &Project,
    scan: &ScanBudget<'_>,
) -> Option<Vec<Command>> {
    let lines = scan
        .iter(text.lines())
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    for raw in scan.iter(&lines) {
        let line = raw.ok()?.trim_start();
        let line = line.strip_prefix("- ").unwrap_or(line);
        if let Some((key, _)) = line.split_once(':')
            && matches!(
                key.trim_matches([' ', '\x27', '\x22']),
                "if" | "continue-on-error" | "exclude" | "include"
            )
        {
            return Some(Vec::new());
        }
    }
    let mut jobs = false;
    let mut job = false;
    let mut run = None;
    let mut matrix = None;
    let mut in_matrix = false;
    let (mut defaults, mut default_run) = (false, false);
    let (mut in_steps, mut step) = (false, false);
    let mut cwd = "";
    let mut commands = Vec::new();
    for item in scan.iter(lines.iter().enumerate()) {
        let (row, raw) = item.ok()?;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let space = raw.len() - raw.trim_start().len();
        if space == 0 {
            jobs = line == "jobs:";
            defaults = line == "defaults:";
            default_run = false;
            job = false;
        }
        if !jobs {
            if defaults && space == 2 {
                default_run = line == "run:";
            }
            if defaults
                && default_run
                && space == 4
                && let Some(path) = line.strip_prefix("working-directory: ")
            {
                let path = path.strip_prefix("./").unwrap_or(path);
                if !cwd.is_empty()
                    || !path
                        .split('/')
                        .all(|part| safe_token(part, 64) && !matches!(part, "." | ".."))
                {
                    return None;
                }
                cwd = path;
            }
            continue;
        }
        if space == 2 && line.ends_with(':') {
            job = true;
            run = None;
            matrix = None;
            in_matrix = false;
            in_steps = false;
            step = false;
        }
        if !job {
            continue;
        }
        if line.starts_with("working-directory:") {
            // Local overrides need a full workflow evaluator to resolve.
            return Some(Vec::new());
        }
        if space == 4 {
            if line == "steps:" {
                in_steps = true;
            } else if line.starts_with("- ") {
                step = in_steps;
            } else {
                in_steps = false;
                step = false;
            }
            if let Some(label) = line.strip_prefix("runs-on: ") {
                run = Some((label.trim_matches(['"', '\'']), row as u32 + 1));
            }
            in_matrix = false;
        } else if space == 6 {
            in_matrix = line == "matrix:";
        } else if space == 8 && in_matrix && matrix.is_none() {
            matrix = matrix_row(line, row as u32 + 1);
        }
        let step_run =
            in_steps && step && (space == 4 && line.starts_with("- run: ") || space == 6);
        if step_run && let Some((line, framework)) = command_at(&lines, row, project, cwd, scan) {
            if commands.len() == 6 {
                return None;
            }
            commands.push(Command {
                line,
                framework,
                runners: ci_runners(run, matrix.clone()),
            });
        }
    }
    Some(commands)
}
