// SPDX-License-Identifier: Apache-2.0
//! Builds `release/` from the maintained sources in `skills/`, and checks a
//! built release. Test code only: the program embeds the result.
//!
//! `AIRK_WRITE_SKILL_CATALOG=1` with the drift test writes the release.
use super::{SCHEMA, is_name};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

/// Relative path, with `/`, to text with LF line endings.
pub(super) type Files = BTreeMap<String, String>;

/// The six public reads. `airk_help` explains the others and is not listed as
/// a requirement of a skill.
const READS: [&str; 5] = [
    "project_overview",
    "search",
    "map_change",
    "related_code",
    "read_source",
];
const HELP: &str = "airk_help";
/// The public command families of the 1.10 command line.
const COMMANDS: [&str; 18] = [
    "overview",
    "search",
    "map",
    "read",
    "verify",
    "open",
    "folder",
    "group",
    "index",
    "job",
    "service",
    "doctor",
    "batch",
    "mcp",
    "skills",
    "help",
    "version",
    "completion",
];
/// The skills are for one person with one agent of any kind.
const FORBIDDEN: [&str; 17] = [
    "orca",
    "peer",
    "subagent",
    "sub-agent",
    "second agent",
    "another agent",
    "other agent",
    "reviewer agent",
    "claude",
    "codex",
    "copilot",
    "gemini",
    "antigravity",
    "grok",
    "gpt",
    "opus",
    "sonnet",
];
/// Serialized size of what one guide reply carries: release, name,
/// requirements and guide. The default `airk_help` budget is 8,192 bytes, so
/// 1,192 bytes stay for the envelope.
const MAX_GUIDE_DATA_BYTES: usize = 7_000;
const MAX_DESCRIPTION_BYTES: usize = 1_024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceCatalog {
    skills: Vec<SourceSkill>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceSkill {
    name: String,
    title: String,
    group: String,
    recommended: bool,
    summary: String,
    description: String,
    example: String,
    /// Further requests, shown only in the guide.
    #[serde(default)]
    more_examples: Vec<String>,
    inputs: Vec<String>,
    /// Why this skill is not offered yet. It then appears in no output, and
    /// nothing else has to change.
    #[serde(default)]
    withheld: Option<String>,
}

pub(super) fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub(super) fn release_folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/skill_catalog/release")
}

/// Every file below `root`, whatever its name.
pub(super) fn read_folder(root: &Path) -> Result<Files> {
    fn walk(root: &Path, folder: &Path, files: &mut Files) -> Result<()> {
        for entry in fs::read_dir(folder).with_context(|| folder.display().to_string())? {
            let path = entry?.path();
            let kind = fs::symlink_metadata(&path)?.file_type();
            if kind.is_dir() {
                walk(root, &path, files)?;
                continue;
            }
            ensure!(kind.is_file(), "{} is not a plain file", path.display());
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                ensure!(
                    fs::metadata(&path)?.permissions().mode() & 0o111 == 0,
                    "{} is executable",
                    path.display()
                );
            }
            let relative = path
                .strip_prefix(root)?
                .components()
                .map(|part| part.as_os_str().to_str().context("a path is not UTF-8"))
                .collect::<Result<Vec<_>>>()?
                .join("/");
            let text = fs::read_to_string(&path).with_context(|| path.display().to_string())?;
            files.insert(relative, text.replace("\r\n", "\n"));
        }
        Ok(())
    }
    let mut files = Files::new();
    walk(root, root, &mut files)?;
    Ok(files)
}

/// `catalog.json`, `common/` and `guides/`. The README and the behavior cases
/// belong to the maintainers and are in no package.
pub(super) fn read_sources() -> Result<Files> {
    let mut files = read_folder(&repository().join("skills"))?;
    files.retain(|path, _| path != "README.md" && !path.starts_with("cases/"));
    Ok(files)
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a str> {
    value[name]
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .with_context(|| format!("{name} is missing or empty"))
}

/// The text of one common part, and the link text that stands for it.
fn common<'a>(sources: &'a Files, id: &str) -> Result<(&'a str, &'a str)> {
    let text = sources
        .get(&format!("common/{id}.md"))
        .with_context(|| format!("common part {id} does not exist"))?;
    let title = text
        .strip_prefix("# ")
        .and_then(|rest| rest.split_once('\n'))
        .with_context(|| format!("common part {id} has no title"))?
        .0;
    Ok((title, text.trim_end()))
}

/// Replace each `{{id}}` and return the ids in order of first use.
fn expand(
    text: &str,
    mut with: impl FnMut(&str) -> Result<String>,
) -> Result<(String, Vec<String>)> {
    let (mut out, mut used, mut rest) = (String::new(), Vec::new(), text);
    while let Some((before, after)) = rest.split_once("{{") {
        let (id, tail) = after.split_once("}}").context("an open {{ mark")?;
        out.push_str(before);
        out.push_str(&with(id)?);
        if !used.iter().any(|known| known == id) {
            used.push(id.to_owned());
        }
        rest = tail;
    }
    out.push_str(rest);
    Ok((out, used))
}

fn encode(value: &Value) -> Result<String> {
    Ok(serde_json::to_string_pretty(value)? + "\n")
}

/// The whole release: `catalog.json` and `packages/<name>/…`.
pub(super) fn build(sources: &Files) -> Result<Files> {
    let source: SourceCatalog = serde_json::from_str(
        sources
            .get("catalog.json")
            .context("catalog.json is missing")?,
    )?;
    let ground = sources
        .get("common/ground-rules.md")
        .context("the ground rules are missing")?
        .trim_end();
    let mut unused: BTreeSet<&str> = sources.keys().map(String::as_str).collect();
    unused.remove("catalog.json");
    unused.remove("common/ground-rules.md");
    let mut entries = BTreeSet::new();

    let mut release = Files::new();
    let mut skills = Vec::new();
    for skill in &source.skills {
        let name = &skill.name;
        let guide_path = format!("guides/{name}.md");
        let body = sources
            .get(&guide_path)
            .with_context(|| format!("{guide_path} is missing"))?
            .trim_end();
        ensure!(entries.insert(name), "{name} is listed more than once");
        unused.remove(guide_path.as_str());
        // A skill that is held back still accounts for the parts it uses.
        let examples: Vec<_> = std::iter::once(&skill.example)
            .chain(&skill.more_examples)
            .map(|example| format!("- {example}"))
            .collect();
        let text = format!(
            "{body}\n\n## Example requests\n\n{}\n\n{ground}\n",
            examples.join("\n")
        );
        let (package, parts) = expand(&text, |id| {
            Ok(format!("[{}](references/{id}.md)", common(sources, id)?.0))
        })?;
        for id in &parts {
            unused.remove(format!("common/{id}.md").as_str());
        }
        if let Some(reason) = &skill.withheld {
            ensure!(
                !reason.trim().is_empty(),
                "{name} is withheld without a reason"
            );
            continue;
        }
        ensure!(
            plain_yaml(&skill.description),
            "{name}: the description is not plain front matter"
        );
        let (mut guide, _) = expand(&text, |id| {
            Ok(format!("\"{}\" below", common(sources, id)?.0))
        })?;

        let mut files = Files::new();
        files.insert(
            "SKILL.md".into(),
            format!(
                "---\nname: {name}\ndescription: {}\nlicense: Apache-2.0\n---\n\n{package}",
                skill.description
            ),
        );
        for id in &parts {
            let part = common(sources, id)?.1;
            files.insert(format!("references/{id}.md"), format!("{part}\n"));
            // The title of the part becomes a section of the guide.
            guide.push_str(&format!("\n#{part}\n"));
        }
        skills.push(json!({
            "name": name,
            "title": skill.title,
            "group": skill.group,
            "recommended": skill.recommended,
            "summary": skill.summary,
            "description": skill.description,
            "example": skill.example,
            "requirements": {
                "inputs": skill.inputs,
                "tools": READS.iter().filter(|tool| names(body, tool)).collect::<Vec<_>>(),
            },
            "files": files.iter().map(|(path, text)| json!({
                "path": path,
                "bytes": text.len(),
                "sha256": digest(text),
                "text": text,
            })).collect::<Vec<_>>(),
            "guide": guide,
        }));
        for (path, text) in files {
            release.insert(format!("packages/{name}/{path}"), text);
        }
    }
    ensure!(unused.is_empty(), "unused sources: {unused:?}");
    release.insert(
        "catalog.json".into(),
        encode(&json!({"schema": SCHEMA, "skills": skills}))?,
    );
    check(&release)?;
    Ok(release)
}

/// Whether a one-line text is a YAML plain scalar without quoting.
fn plain_yaml(text: &str) -> bool {
    text.trim() == text
        && text.starts_with(|first: char| first.is_ascii_alphabetic())
        && !text.contains(['\n', '\r', '\t'])
        && !text.contains(": ")
        && !text.contains(" #")
        && !text.ends_with(':')
}

fn digest(text: &str) -> String {
    crate::identity::Sha256Digest::from_bytes(Sha256::digest(text.as_bytes()).into()).to_string()
}

/// The names and the withheld state of every maintained skill.
pub(super) fn maintained(sources: &Files) -> Vec<(String, bool, bool)> {
    let source: SourceCatalog = serde_json::from_str(&sources["catalog.json"]).unwrap();
    source
        .skills
        .into_iter()
        .map(|skill| (skill.name, skill.recommended, skill.withheld.is_some()))
        .collect()
}

fn names(text: &str, tool: &str) -> bool {
    code_spans(text).any(|span| span == tool)
}

/// Inline code. `check_markdown` makes sure that every span ends on its line.
fn code_spans(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .flat_map(|line| line.split('`').skip(1).step_by(2))
}

/// The guides use a small part of Markdown, so that no form of link, image,
/// HTML or code block needs a parser to be found. Returns the targets of the
/// generated links, which are the only links there are.
fn check_markdown<'a>(text: &'a str, parts: &[(&'a str, &'a str)]) -> Result<BTreeSet<&'a str>> {
    let mut linked = BTreeSet::new();
    for line in text.lines() {
        ensure!(
            line.matches('`').count() % 2 == 0 && !line.contains("``"),
            "unbalanced code in {line:?}"
        );
        ensure!(!line.contains('\\'), "an escape in {line:?}");
        let mut prose: String = line.split('`').step_by(2).collect::<Vec<_>>().join("`");
        for (title, path) in parts {
            let link = format!("[{title}]({path})");
            ensure!(!prose.contains(&format!("!{link}")), "an image in {line:?}");
            if prose.contains(&link) {
                linked.insert(*path);
                prose = prose.replace(&link, "");
            }
        }
        ensure!(!prose.contains("~~~"), "a code block in {line:?}");
        ensure!(
            !prose.contains(['[', ']', '<', '&']),
            "a link or HTML outside the generated ones in {line:?}"
        );
    }
    Ok(linked)
}

/// Check a built release by itself: the packages, the manifest and the guides
/// have to agree, and each package has to work alone.
pub(super) fn check(release: &Files) -> Result<()> {
    let manifest: Value =
        serde_json::from_str(release.get("catalog.json").context("no catalog.json")?)?;
    ensure!(manifest["schema"] == SCHEMA, "unknown catalog schema");
    let skills = manifest["skills"].as_array().context("no skills")?;
    ensure!(!skills.is_empty(), "the catalog is empty");

    let mut listed = BTreeSet::new();
    let mut titles = BTreeSet::new();
    let mut described = BTreeSet::new();
    let mut expected: BTreeSet<String> = ["catalog.json".to_owned()].into();
    for skill in skills {
        let name = field(skill, "name")?;
        ensure!(
            is_name(name) && name.starts_with("airk-"),
            "{name} is not a skill name"
        );
        ensure!(listed.insert(name), "{name} is listed more than once");
        for key in ["title", "group", "summary", "description", "example"] {
            let text = field(skill, key).with_context(|| name.to_owned())?;
            check_plain(name, text).with_context(|| format!("{name}: {key}"))?;
        }
        ensure!(
            titles.insert(field(skill, "title")?),
            "{name}: title repeats"
        );
        let description = field(skill, "description")?;
        ensure!(described.insert(description), "{name}: description repeats");
        ensure!(
            description.len() <= MAX_DESCRIPTION_BYTES,
            "{name}: the description is too long"
        );
        let inputs = skill["requirements"]["inputs"]
            .as_array()
            .filter(|inputs| !inputs.is_empty())
            .with_context(|| format!("{name}: no required input"))?;
        for input in inputs {
            let text = input
                .as_str()
                .filter(|text| !text.trim().is_empty())
                .with_context(|| format!("{name}: a required input is not a text"))?;
            check_plain(name, text).with_context(|| format!("{name}: inputs"))?;
        }

        let package = format!("packages/{name}/");
        let files = skill["files"].as_array().context("no files")?;
        let mut paths = BTreeSet::new();
        for file in files {
            let path = field(file, "path")?;
            let whole = format!("{package}{path}");
            let text = release
                .get(&whole)
                .with_context(|| format!("{whole} is listed and missing"))?;
            ensure!(file["text"] == **text, "{whole} differs from the manifest");
            ensure!(file["bytes"] == text.len(), "{whole}: wrong size");
            ensure!(file["sha256"] == digest(text), "{whole}: wrong digest");
            ensure!(paths.insert(path), "{whole} is listed twice");
            expected.insert(whole);
        }
        check_package(name, description, &paths, release)
            .with_context(|| format!("package {name}"))?;
        check_guide(name, field(skill, "guide")?, skill, release)
            .with_context(|| format!("guide {name}"))?;
    }
    let present: BTreeSet<String> = release.keys().cloned().collect();
    ensure!(
        present == expected,
        "files and manifest differ: {:?}",
        present.symmetric_difference(&expected).collect::<Vec<_>>()
    );
    Ok(())
}

fn check_package(
    name: &str,
    description: &str,
    paths: &BTreeSet<&str>,
    release: &Files,
) -> Result<()> {
    let text = |path: &str| &release[&format!("packages/{name}/{path}")];
    ensure!(paths.contains("SKILL.md"), "SKILL.md is missing");
    ensure!(
        text("SKILL.md").starts_with(&format!(
            "---\nname: {name}\ndescription: {description}\nlicense: Apache-2.0\n---\n\n# "
        )),
        "the front matter differs from the manifest"
    );
    let mut parts = Vec::new();
    for path in paths.iter().filter(|path| **path != "SKILL.md") {
        let title = text(path)
            .strip_prefix("# ")
            .and_then(|rest| rest.split_once('\n'))
            .with_context(|| format!("{path} has no title"))?
            .0;
        parts.push((title, *path));
    }
    let mut linked: BTreeSet<&str> = ["SKILL.md"].into();
    for path in paths {
        // Instructions only. Anything else could run or carry a dependency.
        ensure!(
            *path == "SKILL.md"
                || path
                    .strip_prefix("references/")
                    .and_then(|file| file.strip_suffix(".md"))
                    .is_some_and(is_name),
            "{path} is not an instruction file"
        );
        let text = text(path);
        check_text(name, text).with_context(|| (*path).to_owned())?;
        // Only SKILL.md links, so every target is relative to the package.
        let allowed = if *path == "SKILL.md" { &parts[..] } else { &[] };
        linked.extend(check_markdown(text, allowed).with_context(|| (*path).to_owned())?);
    }
    ensure!(linked == *paths, "a file is never linked: {paths:?}");
    Ok(())
}

fn check_guide(name: &str, guide: &str, skill: &Value, release: &Files) -> Result<()> {
    check_plain(name, guide)?;
    ensure!(guide.starts_with("# "), "no title");
    for section in [
        "You need",
        "Steps",
        "Stop when",
        "Answer with",
        "Ground rules",
    ] {
        ensure!(
            guide.matches(&format!("\n## {section}\n")).count() == 1,
            "section {section} is missing or repeated"
        );
    }
    let limits = guide
        .split_once("\n## Steps\n\n**Limit: ")
        .and_then(|(_, rest)| rest.split_once(" reads.**"))
        .is_some_and(|(number, _)| number.parse::<u8>().is_ok_and(|limit| limit > 0));
    ensure!(limits, "the steps do not start with a limit of reads");
    let size = serde_json::to_vec(&json!({
        "release": env!("CARGO_PKG_VERSION"),
        "name": name,
        "requirements": skill["requirements"],
        "guide": guide,
    }))?
    .len();
    ensure!(
        size <= MAX_GUIDE_DATA_BYTES,
        "{size} bytes do not fit one reply"
    );
    // The guide and the package carry the same instructions, line by line. A
    // line with a link differs only in that link.
    for file in skill["files"].as_array().context("no files")? {
        let path = field(file, "path")?;
        let text = &release[&format!("packages/{name}/{path}")];
        let body = if path == "SKILL.md" {
            text.splitn(3, "---\n").nth(2).context("no front matter")?
        } else {
            text
        };
        for line in body.lines().filter(|line| !line.contains("](")) {
            ensure!(
                guide
                    .lines()
                    .any(|known| known.trim_start_matches('#').trim()
                        == line.trim_start_matches('#').trim()),
                "the guide lacks {line:?}"
            );
        }
    }
    let tools: Vec<_> = READS.iter().filter(|tool| names(guide, tool)).collect();
    for tool in skill["requirements"]["tools"]
        .as_array()
        .context("no tools")?
    {
        ensure!(
            tools.iter().any(|known| tool == **known),
            "{tool} is required and never named"
        );
    }
    Ok(())
}

/// A text that stands alone and has no link.
fn check_plain(name: &str, text: &str) -> Result<()> {
    check_text(name, text)?;
    check_markdown(text, &[]).map(drop)
}

/// Rules for every delivered text.
fn check_text(name: &str, text: &str) -> Result<()> {
    ensure!(!text.contains('\r'), "CR line ending");
    ensure!(!text.contains("{{"), "an open {{ mark");
    ensure!(!text.contains("```"), "a code block");
    ensure!(
        !["://", "www.", "mailto:", "file:", "../", "..\\"]
            .iter()
            .any(|address| text.contains(address)),
        "an address outside the package"
    );
    let lower = text.to_lowercase();
    for word in FORBIDDEN {
        ensure!(
            !lower.match_indices(word).any(|(at, _)| {
                // `peer` must not reject a word such as `appeared`.
                !lower[..at].ends_with(|before: char| before.is_alphanumeric())
            }),
            "the text names {word:?}"
        );
    }
    // A package that names another skill would depend on it.
    for (at, _) in lower.match_indices("airk-") {
        let other: String = lower[at..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        ensure!(
            other.trim_end_matches('-') == name,
            "the text names {other:?}"
        );
    }
    for span in code_spans(text) {
        if let Some(command) = span.strip_prefix("airk ") {
            let family = command.split(' ').next().unwrap_or_default();
            ensure!(
                COMMANDS.contains(&family),
                "`{span}` is not a public command"
            );
        } else if span.contains('_') && !READS.contains(&span) && span != HELP {
            bail!("`{span}` is not a public tool");
        }
    }
    Ok(())
}
