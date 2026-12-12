// SPDX-License-Identifier: Apache-2.0
//! Literal project settings and attributed CI command sites.

use super::super::text::{DataKey, TextFormat, XmlElementSpan, XmlSegment, structural_spans};
use super::source::safe_token;
use super::{Evidence, ScanBudget, load, receipts::ReproTest};
use std::collections::BTreeMap;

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

fn property_scope(group: &XmlElementSpan<'_>, scan: &ScanBudget<'_>) -> Option<Os> {
    let condition = match group.attributes.as_slice() {
        [] => return Some(Os::Any),
        [attr] if attr.name == "Condition" => attr.text,
        _ => return None,
    };
    let mut compact = String::new();
    for ch in scan.iter(condition.chars()) {
        let ch = ch.ok()?;
        if !ch.is_ascii_whitespace() {
            compact.push(ch);
        }
    }
    if compact.eq_ignore_ascii_case("'$(OS)'=='Windows_NT'") {
        Some(Os::Windows)
    } else if compact.eq_ignore_ascii_case("'$(OS)'!='Windows_NT'") {
        Some(Os::Other)
    } else {
        None
    }
}

fn target_frameworks(text: &str, scan: &ScanBudget<'_>) -> Option<Vec<Framework>> {
    let spans = structural_spans(text.as_bytes(), TextFormat::Xml, scan).ok()?;
    let root = spans.elements.first()?;
    if root.path.as_slice()
        != [XmlSegment {
            name: "Project",
            child: 0,
        }]
        || root.value.is_some()
    {
        return None;
    }
    for attr in scan.iter(&root.attributes) {
        let attr = attr.ok()?;
        if !matches!(attr.name, "Sdk" | "ToolsVersion")
            && !(attr.name == "xmlns"
                && attr.text == "http://schemas.microsoft.com/developer/msbuild/2003")
        {
            return None;
        }
    }
    let mut active_group = None;
    let mut rows = Vec::<Framework>::new();
    for element in scan.iter(spans.elements.iter().skip(1)) {
        let element = element.ok()?;
        let tag = element.path.last()?.name;
        if matches!(
            tag,
            "EnableDefaultCompileItems" | "DefaultItemExcludes" | "Compile" | "Import"
        ) {
            return None;
        }
        for attr in scan.iter(&element.attributes) {
            if attr.ok()?.name == "xmlns" {
                return None;
            }
        }
        if element.path.len() == 2 {
            active_group = (tag == "PropertyGroup").then_some(element);
        }
        if !matches!(tag, "TargetFramework" | "TargetFrameworks") {
            continue;
        }
        let group = active_group?;
        if element.path.len() != 3
            || !element.path.starts_with(&group.path)
            || !element.attributes.is_empty()
        {
            return None;
        }
        let os = property_scope(group, scan)?;
        let value = element.value.as_ref()?;
        if tag == "TargetFramework" && value.text.contains(';') {
            return None;
        }
        for name in scan.iter(value.text.split(';').map(str::trim)) {
            let name = name.ok()?;
            if rows.len() == 6 || !framework(name) {
                return None;
            }
            for prior in scan.iter(&rows) {
                let prior = prior.ok()?;
                if prior.name == name && prior.os == os {
                    return None;
                }
            }
            rows.push(Framework {
                name: name.to_owned(),
                line: u32::try_from(value.line).ok()?,
                os,
            });
        }
    }
    (!rows.is_empty()).then_some(rows)
}

fn toml_name(raw: &str) -> Option<&str> {
    let quote = raw.chars().next().filter(|ch| matches!(ch, '\'' | '"'))?;
    let word = raw.strip_prefix(quote)?.strip_suffix(quote)?;
    safe_token(word, 64).then_some(word)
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
    let spans = structural_spans(text.as_bytes(), TextFormat::Toml, scan).ok()?;
    let mut package_name = None;
    let mut lib_name = None;
    for value in scan.iter(&spans.values) {
        let value = value.ok()?;
        match value.path.as_slice() {
            [DataKey::Key(table), DataKey::Key(field)] if table == "package" && field == "name" => {
                package_name = Some(toml_name(value.text)?);
            }
            [DataKey::Key(table), DataKey::Key(field)]
                if table == "package" && field == "autotests" && !lib && value.text == "false" =>
            {
                return None;
            }
            [DataKey::Key(table), DataKey::Key(field)] if table == "lib" && lib => {
                match field.as_str() {
                    "path" => return None,
                    "test" if value.text == "false" => return None,
                    "name" => lib_name = Some(toml_name(value.text)?),
                    _ => {}
                }
            }
            [DataKey::Key(table), ..] if table == "test" && !lib => return None,
            _ => {}
        }
    }
    let package_name = package_name?;
    let target = if lib {
        lib_name.map_or_else(|| package_name.replace('-', "_"), str::to_owned)
    } else {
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

fn target_match(words: &[&str], project: &Project, cwd: &str, scan: &ScanBudget<'_>) -> bool {
    if let Some(test) = &project.cargo {
        let Some(mut args) = words.strip_prefix(&["cargo", "test"]) else {
            return false;
        };
        let mut package = false;
        let mut target = false;
        let mut manifest = None;
        loop {
            if scan.charge_matches(1).is_err() {
                return false;
            }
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
        if scan.charge_matches(1).is_err() {
            return false;
        }
        args = match args {
            [] => return true,
            ["-f" | "--framework", name, rest @ ..]
                if !selected_framework
                    && scan.charge_matches(project.frameworks.len()).is_ok()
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

fn scalar(value: &str) -> Option<&str> {
    let value = value.trim();
    if let Some(quote @ ('"' | '\'')) = value.chars().next() {
        let body = value.strip_prefix(quote)?.strip_suffix(quote)?;
        (!body.contains([quote, '\\', '\r', '\n'])).then_some(body)
    } else {
        (!value.contains(['\r', '\n'])).then_some(value)
    }
}

type CommandSite = (u32, Option<(String, u32)>);

fn command_at(
    text: &str,
    line: u32,
    project: &Project,
    cwd: &str,
    scan: &ScanBudget<'_>,
) -> Option<CommandSite> {
    let mut argv = Vec::new();
    for row in scan.iter(text.lines().enumerate()) {
        let (index, content) = row.ok()?;
        let site = line.checked_add(u32::try_from(index).ok()?)?;
        for word in scan.iter(content.split_ascii_whitespace()) {
            let word = word.ok()?;
            if argv.len() == 48 {
                return None;
            }
            argv.push((word, site));
        }
    }
    let words = scan
        .iter(argv.iter().map(|&(arg, _)| arg))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    if !target_match(&words, project, cwd, scan) {
        return None;
    }
    let mut found = None;
    for window in scan.iter(argv.windows(2)) {
        let window = window.ok()?;
        if matches!(window[0].0, "-f" | "--framework") && framework(window[1].0) {
            found = Some((window[1].0.to_owned(), window[1].1));
            break;
        }
    }
    Some((line, found))
}

#[derive(Default)]
struct Job<'s> {
    runner: Option<(&'s str, u32)>,
    matrix: Option<(&'s str, RunnerSites)>,
}

pub(super) fn workflow(
    text: &str,
    project: &Project,
    scan: &ScanBudget<'_>,
) -> Option<Vec<Command>> {
    let spans = structural_spans(text.as_bytes(), TextFormat::YamlSequences, scan).ok()?;
    let mut jobs = BTreeMap::<&str, Job<'_>>::new();
    let mut cwd = "";
    for item in scan.iter(spans.values.iter().chain(&spans.folded)) {
        let value = item.ok()?;
        let path = value.path.as_slice();
        for key in scan.iter(path.iter().skip(2)) {
            if let DataKey::Key(key) = key.ok()?
                && matches!(
                    key.as_str(),
                    "if" | "continue-on-error" | "include" | "exclude"
                )
            {
                return Some(Vec::new());
            }
        }
        if let [DataKey::Key(defaults), DataKey::Key(run), DataKey::Key(key)] = path
            && defaults == "defaults"
            && run == "run"
            && key == "working-directory"
        {
            let directory = scalar(value.text)?;
            cwd = directory.strip_prefix("./").unwrap_or(directory);
            for part in scan.iter(cwd.split('/')) {
                let part = part.ok()?;
                if !safe_token(part, 64) || matches!(part, "." | "..") {
                    return None;
                }
            }
        }
        let [DataKey::Key(root), DataKey::Key(job), tail @ ..] = path else {
            continue;
        };
        if root != "jobs" {
            continue;
        }
        for key in scan.iter(tail) {
            if let DataKey::Key(key) = key.ok()?
                && key == "working-directory"
            {
                return Some(Vec::new());
            }
        }
        if jobs.len() == 16 && !jobs.contains_key(job.as_str()) {
            return None;
        }
        let job = jobs.entry(job.as_str()).or_default();
        let site = u32::try_from(value.line).ok()?;
        match tail {
            [DataKey::Key(key)] if key == "runs-on" => {
                job.runner = Some((scalar(value.text)?, site));
            }
            [
                DataKey::Key(strategy),
                DataKey::Key(matrix),
                DataKey::Key(key),
                DataKey::Index(index),
            ] if strategy == "strategy" && matrix == "matrix" => {
                let (prior, entries) = job.matrix.get_or_insert_with(|| (key.as_str(), Vec::new()));
                let label = scalar(value.text)?;
                if *prior != key.as_str()
                    || entries.len() != *index
                    || entries.len() == 4
                    || !runner(label)
                {
                    return Some(Vec::new());
                }
                entries.push((label.to_owned(), site));
            }
            _ => {}
        }
    }
    let mut commands = Vec::new();
    for item in scan.iter(
        spans
            .values
            .iter()
            .map(|value| (false, value))
            .chain(spans.folded.iter().map(|value| (true, value))),
    ) {
        let (folded, value) = item.ok()?;
        let [
            DataKey::Key(root),
            DataKey::Key(job),
            DataKey::Key(steps),
            DataKey::Index(_),
            DataKey::Key(run),
        ] = value.path.as_slice()
        else {
            continue;
        };
        if root != "jobs" || steps != "steps" || run != "run" {
            continue;
        }
        let command = if folded {
            value.text
        } else {
            scalar(value.text)?
        };
        if let Some((line, framework)) =
            command_at(command, u32::try_from(value.line).ok()?, project, cwd, scan)
        {
            if commands.len() == 6 {
                return None;
            }
            let job = jobs.get(job.as_str())?;
            commands.push(Command {
                line,
                framework,
                runners: ci_runners(job.runner, job.matrix.clone()),
            });
        }
    }
    scan.checkpoint().ok()?;
    commands.sort_by_key(|command| command.line);
    Some(commands)
}
