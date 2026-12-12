// SPDX-License-Identifier: Apache-2.0
use super::{MAX_NAME, MAX_TEST_NAME, TargetIdentity, count, relative_path};
use std::collections::BTreeSet;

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
    let totals = run_totals(banner(footer).unwrap_or(footer))?;
    let preceding = lines.collect::<Vec<_>>();
    let mut summaries = preceding
        .iter()
        .enumerate()
        .filter(|(_, line)| banner(line) == Some(SUMMARY));
    let (index, _) = summaries.next()?;
    if summaries.next().is_some() || !finished_run(&preceding[..index], &totals) {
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
    (totals.failed > 0 && names.len() == totals.failed).then_some(names)
}

fn banner(line: &str) -> Option<&str> {
    (line.starts_with("==") && line.ends_with("==")).then(|| line.trim_matches('=').trim())
}

#[derive(Default)]
struct RunTotals {
    failed: usize,
    reported: usize,
    deselected: usize,
}

fn run_totals(footer: &str) -> Option<RunTotals> {
    let (fields, seconds) = footer.rsplit_once(" in ")?;
    let (seconds, fraction) = seconds.strip_suffix('s')?.split_once('.')?;
    count(seconds)?;
    count(fraction)?;
    let mut totals = RunTotals::default();
    let mut seen = BTreeSet::new();
    for field in fields.split(", ") {
        let (value, status) = field.split_once(' ')?;
        let value = count(value)?;
        let status = if status == "warning" {
            "warnings"
        } else {
            status
        };
        if !seen.insert(status) {
            return None;
        }
        match status {
            "failed" | "passed" | "skipped" | "xfailed" | "xpassed" => {
                totals.reported = totals.reported.checked_add(value)?;
                if status == "failed" {
                    totals.failed = value;
                }
            }
            "deselected" => totals.deselected = value,
            "warnings" => {}
            _ => return None,
        }
    }
    Some(totals)
}

fn finished_run(lines: &[&str], totals: &RunTotals) -> bool {
    if !lines.iter().any(|line| banner(line) == Some(SESSION_START)) {
        return quiet_outcomes(lines) == Some((totals.reported, totals.failed));
    }
    let prelude_end = lines
        .iter()
        .position(|line| banner(line) == Some("FAILURES"))
        .unwrap_or(lines.len());
    let prelude = &lines[..prelude_end];
    let mut collections = prelude
        .iter()
        .enumerate()
        .filter_map(|(index, line)| line.strip_prefix("collected ").map(|line| (index, line)));
    let Some((index, collection)) = collections.next() else {
        return false;
    };
    selected_counts(collection) == Some((totals.reported, totals.deselected))
        && collections.next().is_none()
        && prelude[index + 1..].iter().any(|line| {
            progress_line(line).is_some_and(|(prefix, percent)| {
                percent == 100
                    && prefix.rsplit_once(' ').is_some_and(|(file, marks)| {
                        file.trim_end().ends_with(".py") && test_marks(marks)
                    })
            })
        })
}

fn selected_counts(line: &str) -> Option<(usize, usize)> {
    let mut fields = line.split(" / ");
    let (items, label) = fields.next()?.split_once(' ')?;
    if !matches!(label, "item" | "items") {
        return None;
    }
    let items = count(items)?;
    let Some(deselected) = fields.next() else {
        return Some((items, 0));
    };
    let deselected = count(deselected.strip_suffix(" deselected")?)?;
    let selected = count(fields.next()?.strip_suffix(" selected")?)?;
    (fields.next().is_none() && selected.checked_add(deselected)? == items)
        .then_some((selected, deselected))
}

fn quiet_outcomes(lines: &[&str]) -> Option<(usize, usize)> {
    let mut reported = 0;
    let mut failed = 0;
    for line in lines {
        let (marks, percent) = progress_line(line)?;
        if !test_marks(marks) {
            return None;
        }
        reported += marks.len();
        failed += marks.bytes().filter(|mark| *mark == b'F').count();
        if percent == 100 {
            return Some((reported, failed));
        }
    }
    None
}

fn progress_line(line: &str) -> Option<(&str, usize)> {
    let (prefix, percent) = line.rsplit_once('[')?;
    let percent = count(percent.strip_suffix("%]")?.trim())?;
    (percent <= 100).then_some((prefix.trim_end(), percent))
}

fn test_marks(marks: &str) -> bool {
    !marks.is_empty() && marks.bytes().all(|mark| b".FsxX".contains(&mark))
}

fn failure_node(record: &str) -> Option<&str> {
    // Pytest leaves brackets and separators in parameter IDs unescaped. A
    // possible closing bracket within an ID cannot settle where the node ends.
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
        && parameters.is_none_or(|params| params.ends_with(']'))
        && !node.chars().any(char::is_control)
}
