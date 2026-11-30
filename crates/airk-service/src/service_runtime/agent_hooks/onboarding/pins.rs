// SPDX-License-Identifier: Apache-2.0
use super::{Evidence, ScanBudget, Site, load, secret_marker};
use std::collections::{BTreeMap, BTreeSet};

const MANIFESTS: [&str; 8] = [
    "rust-toolchain",
    "rust-toolchain.toml",
    "global.json",
    ".nvmrc",
    "package.json",
    ".python-version",
    "pyproject.toml",
    "Directory.Build.props",
];

#[derive(Clone, Debug)]
pub(super) struct Pin {
    pub(super) tool: &'static str,
    pub(super) value: String,
    pub(super) site: Site,
    pub(super) required: bool,
}

impl Pin {
    pub(super) fn mentioned(&self, doc: &str, scan: &ScanBudget<'_>) -> Option<bool> {
        let aliases: &[&str] = match self.tool {
            "Rust" => &["rust", "rustup", "cargo"],
            "PowerShell" => &["powershell", "pwsh"],
            "Python" => &["python"],
            "Node" => &["node", "nodejs"],
            "npm" => &["npm"],
            "pnpm" => &["pnpm"],
            "Yarn" => &["yarn"],
            ".NET SDK" | ".NET TargetFramework" => &[".net", "dotnet"],
            _ => return Some(false),
        };
        let value = self.value.to_ascii_lowercase();
        let value = value.strip_prefix(">=").unwrap_or(&value).trim();
        let version_word = |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '+');
        // Match the tool and version in the same prose line. Exact version boundaries
        // keep a longer version or an unrelated component from proving this mention.
        for line in scan.iter(doc.lines()) {
            let line = line.ok()?;
            if line
                .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '.')
                .any(|word| aliases.contains(&word))
                && line.match_indices(value).any(|(at, _)| {
                    !line[..at].chars().next_back().is_some_and(version_word)
                        && !line[at + value.len()..]
                            .chars()
                            .next()
                            .is_some_and(version_word)
                })
            {
                return Some(true);
            }
        }
        Some(false)
    }
}

fn version_atom(atom: &str) -> bool {
    if matches!(atom, "stable" | "beta" | "nightly" | "lts/*") {
        return true;
    }
    if let Some(name) = atom.strip_prefix("lts/") {
        return !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase());
    }
    let version = ["netstandard", "netcoreapp", "net", "nightly-", "v"]
        .into_iter()
        .find_map(|prefix| atom.strip_prefix(prefix))
        .unwrap_or(atom);
    let (base, suffix) = version.split_once(['-', '+']).unwrap_or((version, ""));
    let mut parts = base.split('.');
    let Some(first) = parts.next() else {
        return false;
    };
    !first.is_empty()
        && first.bytes().all(|b| b.is_ascii_digit())
        && parts.all(|part| {
            matches!(part, "*" | "x" | "X")
                || (!part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
        })
        && (base == version
            || (!suffix.is_empty()
                && suffix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))))
}

pub(super) fn safe_value(value: &str) -> bool {
    (1..=88).contains(&value.len())
        && !secret_marker(value)
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" ._-,*<>=!^~+/".contains(&b))
        && !value
            .split(|ch: char| !ch.is_ascii_alphanumeric())
            .any(super::secret_word)
        && value.bytes().any(|b| b.is_ascii_alphanumeric())
        && value
            .split([' ', ',', '<', '>', '=', '!', '^', '~'])
            .filter(|atom| !atom.is_empty())
            .all(version_atom)
}

fn pin(
    out: &mut Vec<Pin>,
    tool: &'static str,
    value: &str,
    path: &str,
    line: usize,
    required: bool,
) -> Option<()> {
    if !safe_value(value) {
        return None;
    }
    out.push(Pin {
        tool,
        value: value.into(),
        site: Site::new(path, line),
        required,
    });
    Some(())
}

fn text_pin(body: &str) -> Option<(&str, usize)> {
    let mut material = body.lines().enumerate().filter_map(|(n, line)| {
        let line = line.trim_start_matches('\u{feff}').trim();
        (!line.starts_with('#') && !line.is_empty()).then_some((line, n + 1))
    });
    let first = material.next()?;
    material.next().is_none().then_some(first)
}

fn line_at(body: &str, offset: usize) -> usize {
    body.as_bytes()[..offset]
        .iter()
        .filter(|&&byte| byte == b'\n')
        .count()
        + 1
}

#[derive(serde::Deserialize)]
struct RustManifest {
    toolchain: Option<RustToolchain>,
}

#[derive(serde::Deserialize)]
struct RustToolchain {
    channel: Option<toml::Spanned<String>>,
    components: Option<toml::Spanned<Vec<String>>>,
    targets: Option<toml::Spanned<Vec<String>>>,
}

#[derive(serde::Deserialize)]
struct PythonManifest {
    project: Option<PythonProject>,
}

#[derive(serde::Deserialize)]
struct PythonProject {
    #[serde(rename = "requires-python")]
    requires_python: Option<toml::Spanned<String>>,
}

fn toolchain(path: &str, body: &str, out: &mut Vec<Pin>) -> Option<()> {
    let body = body.trim_start_matches('\u{feff}');
    let manifest: RustManifest = toml::from_str(body).ok()?;
    let Some(toolchain) = manifest.toolchain else {
        return Some(());
    };
    if let Some(channel) = toolchain.channel {
        pin(
            out,
            "Rust",
            channel.get_ref(),
            path,
            line_at(body, channel.span().start),
            true,
        )?;
    }
    for (values, tool) in [
        (toolchain.components, "Rust components"),
        (toolchain.targets, "Rust targets"),
    ] {
        let Some(values) = values.filter(|part| !part.get_ref().is_empty()) else {
            continue;
        };
        let value = values.get_ref().join(", ");
        if value.len() > 88
            || !values.get_ref().iter().all(|item| {
                !item.is_empty()
                    && item
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                    && !secret_marker(item)
                    && !item.split(['-', '_']).any(super::secret_word)
            })
        {
            return None;
        }
        out.push(Pin {
            tool,
            value,
            site: Site::new(path, line_at(body, values.span().start)),
            required: false,
        });
    }
    Some(())
}

fn json_line(body: &str, key: &str) -> Option<usize> {
    // A Unicode escape can hide a duplicate key from the location check.
    if body.contains("\\u") {
        return None;
    }
    let quoted = format!("\"{key}\"");
    let mut matches = body
        .match_indices(&quoted)
        .filter(|(at, _)| body[*at + quoted.len()..].trim_start().starts_with(':'));
    let (at, _) = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    Some(line_at(body, at))
}

fn powershell(path: &str, body: &str, out: &mut Vec<Pin>, scan: &ScanBudget<'_>) -> Option<()> {
    let mut comment = false;
    for (line, entry) in scan.iter(body.lines()).enumerate() {
        let entry = entry.ok()?;
        let entry = entry.trim_start_matches('\u{feff}').trim();
        if comment || entry.contains("<#") {
            comment = !entry.contains("#>");
            continue;
        }
        // Header directives have an unambiguous lexical context. Script bodies
        // can also contain here-strings and generated text.
        if !entry.is_empty() && !entry.starts_with('#') {
            break;
        }
        let words: Vec<_> = entry.split_ascii_whitespace().collect();
        if let [requires, option, value, ..] = words.as_slice()
            && requires.eq_ignore_ascii_case("#requires")
            && option.eq_ignore_ascii_case("-version")
        {
            pin(
                out,
                "PowerShell",
                &format!(">={value}"),
                path,
                line + 1,
                true,
            )?;
        }
    }
    Some(())
}

fn manifest(
    name: &str,
    path: &str,
    body: &str,
    out: &mut Vec<Pin>,
    scan: &ScanBudget<'_>,
) -> Option<()> {
    match name {
        "rust-toolchain"
            if !body
                .lines()
                .map(|line| line.trim_start_matches('\u{feff}').trim())
                .find(|line| !line.is_empty() && !line.starts_with('#'))
                .is_some_and(|line| line.starts_with('[')) =>
        {
            let (value, line) = text_pin(body)?;
            pin(out, "Rust", value, path, line, true)?;
        }
        "rust-toolchain" | "rust-toolchain.toml" => toolchain(path, body, out)?,
        "pyproject.toml" => {
            let body = body.trim_start_matches('\u{feff}');
            let manifest: PythonManifest = toml::from_str(body).ok()?;
            if let Some(version) = manifest.project.and_then(|project| project.requires_python) {
                pin(
                    out,
                    "Python",
                    version.get_ref(),
                    path,
                    line_at(body, version.span().start),
                    true,
                )?;
            }
        }
        ".nvmrc" | ".python-version" => {
            let (value, line) = text_pin(body)?;
            pin(
                out,
                if name == ".nvmrc" { "Node" } else { "Python" },
                value,
                path,
                line,
                true,
            )?;
        }
        "global.json" | "package.json" => {
            let parsed: serde_json::Map<String, serde_json::Value> =
                serde_json::from_str(body.trim_start_matches('\u{feff}')).ok()?;
            if name == "global.json" {
                if let Some(sdk) = parsed.get("sdk") {
                    let sdk = sdk.as_object()?;
                    if let Some(version) = sdk.get("version") {
                        pin(
                            out,
                            ".NET SDK",
                            version.as_str()?,
                            path,
                            json_line(body, "version")?,
                            true,
                        )?;
                    }
                    if let Some(policy) = sdk.get("rollForward") {
                        let value = policy.as_str()?;
                        if !matches!(
                            value,
                            "patch"
                                | "feature"
                                | "minor"
                                | "major"
                                | "latestPatch"
                                | "latestFeature"
                                | "latestMinor"
                                | "latestMajor"
                                | "disable"
                        ) {
                            return None;
                        }
                        out.push(Pin {
                            tool: ".NET SDK rollForward",
                            value: value.into(),
                            site: Site::new(path, json_line(body, "rollForward")?),
                            required: false,
                        });
                    }
                }
            } else if let Some(engines) = parsed.get("engines") {
                let engines = engines.as_object()?;
                for entry in scan.iter(engines) {
                    let (key, value) = entry.ok()?;
                    let tool = match key.as_str() {
                        "node" => "Node",
                        "npm" => "npm",
                        "pnpm" => "pnpm",
                        "yarn" => "Yarn",
                        _ => continue,
                    };
                    pin(
                        out,
                        tool,
                        value.as_str()?,
                        path,
                        json_line(body, key)?,
                        true,
                    )?;
                }
            }
        }
        "Directory.Build.props" => {
            if body.contains("<![CDATA[") {
                return None;
            }
            let mut comment = false;
            for (line, entry) in scan.iter(body.lines()).enumerate() {
                let entry = entry.ok()?;
                if comment || entry.contains("<!--") {
                    comment = !entry.contains("-->");
                    continue;
                }
                if let Some((_, span)) = entry.split_once("<TargetFramework>") {
                    let (value, tail) = span.split_once("</TargetFramework>")?;
                    if tail.contains("<TargetFramework>") {
                        return None;
                    }
                    pin(
                        out,
                        ".NET TargetFramework",
                        value.trim(),
                        path,
                        line + 1,
                        false,
                    )?;
                }
            }
        }
        _ => return None,
    }
    Some(())
}

pub(super) fn collect(
    files: &mut Evidence<'_>,
    doc: &super::document::Doc,
    scripts: &BTreeSet<String>,
    scan: &ScanBudget<'_>,
) -> Option<Vec<Pin>> {
    let mut paths = BTreeMap::new();
    for directory in std::iter::once("").chain(doc.component.as_deref()) {
        for name in MANIFESTS {
            let path = if directory.is_empty() {
                name.to_owned()
            } else {
                format!("{directory}/{name}")
            };
            paths.insert(path, name);
        }
    }
    let mut out = Vec::new();
    for entry in scan.iter(paths) {
        let (path, name) = entry.ok()?;
        if let Some(body) = load(files, &path, scan)? {
            let before = out.len();
            manifest(name, &path, &body, &mut out, scan)?;
            scan.charge_matches(out.len() - before).ok()?;
        }
    }
    for path in scan.iter(scripts) {
        let path = path.ok()?;
        let before = out.len();
        // The anchor may itself be a named build script. Reuse its single read.
        if path == &doc.source.path {
            powershell(path, &doc.full_text, &mut out, scan)?;
        } else {
            let body = load(files, path, scan)??;
            powershell(path, &body, &mut out, scan)?;
        }
        scan.charge_matches(out.len() - before).ok()?;
    }
    Some(out)
}
