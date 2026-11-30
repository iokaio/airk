// SPDX-License-Identifier: Apache-2.0
use super::{Command, MAX_COMMANDS, ScanBudget, Site, command, directory, safe_path};
use std::collections::BTreeSet;

pub(super) struct Doc {
    pub(super) source: Site,
    pub(super) component: Option<String>,
    pub(super) commands: Vec<Command>,
    pub(super) full_text: String,
    pub(super) workflow_names: BTreeSet<String>,
}

pub(super) fn eligible(path: &str) -> bool {
    if !safe_path(path) {
        return false;
    }
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    if matches!(name.as_str(), "contributing.md" | "readme.md") {
        return true;
    }
    let Some((stem, suffix)) = name.rsplit_once('.') else {
        return false;
    };
    matches!(suffix, "ps1" | "sh")
        && stem.split(['-', '_']).any(|word| {
            matches!(
                word,
                "build" | "bootstrap" | "test" | "validate" | "validation" | "gate" | "gates"
            )
        })
}

fn spans<'a>(mut text: &'a str, scan: &ScanBudget<'_>) -> Option<Vec<&'a str>> {
    let mut result = Vec::new();
    while let Some((_, opened)) = text.split_once('\x60') {
        scan.token().checkpoint().ok()?;
        let Some((value, rest)) = opened.split_once('\x60') else {
            break;
        };
        if !value.is_empty() {
            scan.charge_matches(1).ok()?;
            result.push(value);
        }
        text = rest;
    }
    Some(result)
}

fn first_cell(line: &str) -> Option<&str> {
    let (cell, _) = line.strip_prefix('|')?.split_once('|')?;
    Some(cell.trim())
}

fn table_component(cell: &str) -> Option<String> {
    let path = cell
        .strip_prefix('\x60')?
        .strip_suffix('\x60')?
        .trim_end_matches('/');
    if path.contains('.') || !safe_path(path) || path.split('/').count() > 3 {
        return None;
    }
    Some(path.to_owned())
}

fn component_matches(candidate: &str, requested: &str) -> bool {
    candidate.eq_ignore_ascii_case(requested)
        || candidate
            .rsplit('/')
            .next()
            .is_some_and(|leaf| leaf.eq_ignore_ascii_case(requested))
}

fn development_heading(line: &str) -> bool {
    let label = line.trim_start_matches('#').trim().to_ascii_lowercase();
    matches!(
        label.as_str(),
        "development"
            | "contributing"
            | "building"
            | "build"
            | "build and test"
            | "building from source"
            | "local development"
            | "developer setup"
            | "development setup"
            | "validation"
            | "building and testing"
    )
}

pub(super) fn parse(
    path: &str,
    text: String,
    observed: &BTreeSet<u32>,
    requested: Option<&str>,
    scan: &ScanBudget<'_>,
) -> Option<Doc> {
    let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
    let mut selected = None;
    let mut commands = Vec::new();
    let mut workflow_names = BTreeSet::new();
    let source = *observed.first()? as usize;
    if !name.ends_with(".md") {
        if requested.is_some_and(|expected| !component_matches(parent, expected)) {
            return None;
        }
        let site = Site::new(path, source);
        commands.push(command(
            &format!("./{name}"),
            Some(if parent.is_empty() { "." } else { parent }.to_owned()),
            site,
        )?);
        selected = (!parent.is_empty()).then(|| parent.to_owned());
    } else {
        let readme = name.eq_ignore_ascii_case("readme.md");
        let mut dev = (!readme).then_some(0);
        let mut absences = false;
        let mut fence = None;
        let mut component_rows = BTreeSet::new();
        for (offset, line) in scan.iter(text.lines()).enumerate() {
            let line = line.ok()?;
            let line = line.trim_start();
            let opened = ["\x60\x60\x60", "~~~"]
                .into_iter()
                .find(|marker| line.starts_with(marker));
            if let Some(marker) = fence {
                if opened == Some(marker) {
                    fence = None;
                }
                continue;
            }
            if opened.is_some() {
                fence = opened;
                continue;
            }
            if absences || line.contains("<!--") {
                absences = !line.contains("-->");
                continue;
            }
            if line.starts_with('>') {
                continue;
            }
            let number = (offset + 1) as u32;
            if observed.contains(&number)
                && let Some(path) = first_cell(line).and_then(table_component)
            {
                scan.charge_matches(1).ok()?;
                component_rows.insert(path);
            }
        }
        let mut relevant = component_rows
            .iter()
            .filter(|path| requested.is_none_or(|expected| component_matches(path, expected)));
        if let Some(path) = relevant.next() {
            if relevant.next().is_some() {
                return None;
            }
            selected = Some(path.clone());
        } else if component_rows.is_empty()
            && !parent.is_empty()
            && requested.is_none_or(|expected| component_matches(parent, expected))
        {
            selected = Some(parent.to_owned());
        } else if !component_rows.is_empty() || requested.is_some() {
            return None;
        }

        let mut cwd = None;
        let mut comment = false;
        let mut fence = None;
        for (offset, line) in scan.iter(text.lines()).enumerate() {
            let line = line.ok()?;
            let number = (offset + 1) as u32;
            let line = line.trim_start();
            if comment || line.contains("<!--") {
                comment = !line.contains("-->");
                continue;
            }
            let opened = ["\x60\x60\x60", "~~~"]
                .into_iter()
                .find(|marker| line.starts_with(marker));
            let values = if let Some((marker, shell)) = fence {
                if opened == Some(marker) {
                    fence = None;
                    continue;
                }
                if shell { vec![line] } else { continue }
            } else {
                if let Some(marker) = opened {
                    let lang = line.strip_prefix(marker)?.trim();
                    fence = Some((
                        marker,
                        matches!(
                            lang,
                            "" | "sh" | "bash" | "powershell" | "pwsh" | "ps1" | "console"
                        ),
                    ));
                    continue;
                }
                if line.starts_with('>') {
                    continue;
                }
                let level = line.bytes().take_while(|&b| b == b'#').count();
                if readme && level > 0 && line.as_bytes().get(level) == Some(&b' ') {
                    if development_heading(line) {
                        dev = Some(level);
                        cwd = None;
                    } else if dev.is_some_and(|depth| level <= depth) {
                        dev = None;
                        cwd = None;
                    }
                }
                // For table rows inspect only the instructions column.
                spans(
                    line.strip_prefix('|')
                        .and_then(|tail| tail.split_once('|').map(|(_, instructions)| instructions))
                        .unwrap_or(line),
                    scan,
                )?
            };
            if dev.is_none() || !observed.contains(&number) {
                continue;
            }
            let mut local = cwd.clone();
            let cell = first_cell(line);
            let mut component_row = None;
            if let Some(cell) = cell {
                if let Some(path) = table_component(cell) {
                    if selected.as_ref() != Some(&path) {
                        continue;
                    }
                    component_row = Some(path);
                } else if !matches!(cell.to_ascii_lowercase().as_str(), "everything" | "all") {
                    continue;
                }
            }
            if line
                .to_ascii_lowercase()
                .contains("from the repository root")
            {
                local = Some(".".into());
                if cell.is_none() {
                    cwd.clone_from(&local);
                }
            }
            for value in scan.iter(values) {
                let value = value.ok()?;
                if let Some(name) = value.strip_prefix(".github/workflows/")
                    && safe_path(name)
                    && !name.contains('/')
                    && (name.ends_with(".yml") || name.ends_with(".yaml"))
                {
                    workflow_names.insert(name.to_owned());
                    continue;
                }
                if let Some(path) = value.strip_prefix("cd ") {
                    local = directory(&path.replace('\\', "/"));
                    if cell.is_none() {
                        cwd.clone_from(&local);
                    }
                    continue;
                }
                // A component row locates its relative script. It alone does
                // not establish the current directory of a bare tool command.
                let relative_script = component_row
                    .as_ref()
                    .filter(|_| value.starts_with("./") || value.starts_with(".\\"));
                let working = local.as_ref().or(relative_script);
                if let Some(command) =
                    command(value, working.cloned(), Site::new(path, number as usize))
                    && !commands.iter().any(|prior: &Command| {
                        prior.key == command.key && prior.directory == command.directory
                    })
                {
                    scan.charge_matches(1).ok()?;
                    commands.push(command);
                    if commands.len() > MAX_COMMANDS {
                        return None;
                    }
                }
            }
        }
    }
    (!commands.is_empty()).then_some(Doc {
        source: Site::new(path, source),
        component: selected,
        commands,
        full_text: text,
        workflow_names,
    })
}
