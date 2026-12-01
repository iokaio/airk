// SPDX-License-Identifier: Apache-2.0
use super::{MAX_NAME, MAX_TEST_NAME, TargetIdentity, count, relative_path};

const SESSION_START: &str = "test session starts";
const SUMMARY: &str = "short test summary info";

pub(super) fn project<'a>(lines: &[&'a str]) -> Option<Option<&'a str>> {
    let mut starts = lines
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, line)| banner(line) == Some(SESSION_START));
    let Some((index, _)) = starts.next() else {
        return Some(None);
    };
    if starts.next().is_some() {
        return None;
    }
    let mut header = lines[index + 1..].iter().copied();
    let platform = header.next()?;
    if !platform.starts_with("platform ") || !platform.contains(", pytest-") {
        return None;
    }
    let path = header.next()?.strip_prefix("rootdir: ")?;
    let label = path.rsplit(['/', '\\']).next()?;
    valid_label(label).then_some(Some(label))
}

pub(super) fn identity(name: &str) -> TargetIdentity {
    TargetIdentity {
        package: "unknown".into(),
        target: name.into(),
        executable: "pytest".into(),
    }
}

pub(super) fn valid_identity(identity: &TargetIdentity) -> bool {
    identity.package == "unknown"
        && identity.executable == "pytest"
        && valid_label(&identity.target)
}

fn valid_label(label: &str) -> bool {
    relative_path(label, MAX_NAME) && !label.contains(['/', '<', '>', '|', '?', '*', '"'])
}

pub(super) fn failures<'a>(lines: &[&'a str]) -> Option<Vec<&'a str>> {
    let mut lines = lines.iter().copied().filter(|line| !line.trim().is_empty());
    let footer = lines.next_back()?;
    let expected = failed_count(banner(footer).unwrap_or(footer))?;
    let preceding = lines.collect::<Vec<_>>();
    let mut summaries = preceding
        .iter()
        .enumerate()
        .filter(|(_, line)| banner(line) == Some(SUMMARY));
    let (index, _) = summaries.next()?;
    if summaries.next().is_some() {
        return None;
    }
    let mut names = Vec::new();
    for line in &preceding[index + 1..] {
        if let Some(record) = line.strip_prefix("FAILED ") {
            let name = failure_node(record)?;
            names.push(name);
        } else if !["SKIPPED ", "XFAIL ", "XPASS ", "PASSED "]
            .iter()
            .any(|prefix| line.starts_with(prefix))
        {
            return None;
        }
    }
    (names.len() == expected && expected > 0).then_some(names)
}

fn banner(line: &str) -> Option<&str> {
    (line.starts_with("==") && line.ends_with("==")).then(|| line.trim_matches('=').trim())
}

fn failed_count(footer: &str) -> Option<usize> {
    let (fields, seconds) = footer.rsplit_once(" in ")?;
    let (seconds, fraction) = seconds.strip_suffix('s')?.split_once('.')?;
    count(seconds)?;
    count(fraction)?;
    let mut failed = None;
    for field in fields.split(", ") {
        let (value, status) = field.split_once(' ')?;
        let value = count(value)?;
        match status {
            "failed" if failed.is_none() => failed = Some(value),
            "passed" | "skipped" | "deselected" | "xfailed" | "xpassed" | "warning"
            | "warnings" => {}
            _ => return None,
        }
    }
    failed
}

fn failure_node(record: &str) -> Option<&str> {
    // A fixture name or parameter ID can itself contain the message separator.
    // The reporter adds it after the node, so accept only a unique viable split.
    let mut nodes = record
        .match_indices(" - ")
        .map(|(index, _)| &record[..index])
        .chain(std::iter::once(record))
        .filter(|name| valid_node(name));
    let node = nodes.next()?;
    nodes.next().is_none().then_some(node)
}

pub(super) fn valid_node(node: &str) -> bool {
    let Some((file, selectors)) = node.split_once("::") else {
        return false;
    };
    let (selectors, parameters) = selectors
        .split_once('[')
        .map_or((selectors, None), |(id, params)| (id, Some(params)));
    relative_path(file, MAX_TEST_NAME)
        && file.ends_with(".py")
        && !file.contains(['<', '>', '|', '?', '*', '"'])
        && selectors.split("::").all(|selector| {
            !selector.is_empty() && selector.chars().all(|c| c == '_' || c.is_alphanumeric())
        })
        && parameters.is_none_or(closed_parameters)
        && !node.chars().any(char::is_control)
}

fn closed_parameters(parameters: &str) -> bool {
    let Some(nested) = parameters.strip_suffix(']') else {
        return false;
    };
    let mut depth = 0usize;
    for c in nested.chars() {
        match c {
            '[' => depth += 1,
            ']' if depth == 0 => return false,
            ']' => depth -= 1,
            _ => {}
        }
    }
    depth == 0
}
