// SPDX-License-Identifier: Apache-2.0
use super::{TargetIdentity, code_token, count};

const TEST_RUN: &str = "Test run for ";
const SINGLE_ASSEMBLY: &str = "A total of 1 test files matched the specified pattern.";

pub(super) fn target<'a>(lines: &'a [&'a str]) -> Option<(TargetIdentity, &'a [&'a str])> {
    let mut headers = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| Some((index, line.strip_prefix(TEST_RUN)?)));
    let (index, header) = headers.next()?;
    if headers.next().is_some() {
        return None;
    }
    let body = &lines[index + 1..];
    if body.iter().copied().find(|line| !line.is_empty())? != SINGLE_ASSEMBLY {
        return None;
    }
    let (path, runtime) = header.rsplit_once(" (")?;
    let runtime = runtime.strip_suffix(')')?;
    if !runtime.starts_with(".NET") || !runtime.contains(",Version=v") {
        return None;
    }
    let assembly = path.rsplit(['/', '\\']).next()?;
    let target = assembly.strip_suffix(".dll")?;
    let identity = TargetIdentity {
        package: "unknown".into(),
        target: target.into(),
        executable: format!("reported/{assembly}"),
    };
    valid_identity(&identity).then_some((identity, body))
}

pub(super) fn valid_identity(identity: &TargetIdentity) -> bool {
    identity.valid()
        && identity.package == "unknown"
        && identity
            .executable
            .strip_prefix("reported/")
            .and_then(|file| file.strip_suffix(".dll"))
            == Some(identity.target.as_str())
}

pub(super) fn failures<'a>(lines: &[&'a str], identity: &TargetIdentity) -> Option<Vec<&'a str>> {
    let mut lines = lines.iter().copied().filter(|line| !line.trim().is_empty());
    let footer = lines.next_back()?;
    let expected = compact_failure(footer, identity)?;
    let preceding = lines.collect::<Vec<_>>();
    let mut names = Vec::new();
    for (index, line) in preceding.iter().enumerate() {
        if line.starts_with("Failed!")
            || line.starts_with("Passed!")
            || line.starts_with("Test Run ")
            || line.starts_with("The active test run was aborted.")
        {
            return None;
        }
        if let Some(record) = line.strip_prefix("  Failed ") {
            let name = failed_name(record)?;
            if preceding.get(index + 1) != Some(&"  Error Message:") {
                return None;
            }
            names.push(name);
        }
    }
    (names.len() == expected && expected > 0).then_some(names)
}

fn compact_failure(line: &str, identity: &TargetIdentity) -> Option<usize> {
    let (counts, tail) = line
        .strip_prefix("Failed!")?
        .trim_start()
        .strip_prefix("- ")?
        .split_once(", Duration:")?;
    let mut fields = counts.split(", ");
    let failed = count(fields.next()?.strip_prefix("Failed:")?.trim())?;
    let passed = count(fields.next()?.strip_prefix("Passed:")?.trim())?;
    let skipped = count(fields.next()?.strip_prefix("Skipped:")?.trim())?;
    let total = count(fields.next()?.strip_prefix("Total:")?.trim())?;
    if fields.next().is_some() || failed.checked_add(passed)?.checked_add(skipped)? != total {
        return None;
    }
    let (elapsed, label) = tail.trim_start().split_once(" - ")?;
    let (assembly, framework) = label.rsplit_once(" (")?;
    if !duration(elapsed)
        || identity.executable.strip_prefix("reported/") != Some(assembly)
        || !code_token(framework.strip_suffix(')')?, 48)
    {
        return None;
    }
    Some(failed)
}

fn failed_name(record: &str) -> Option<&str> {
    let (name, elapsed) = record.strip_suffix(']')?.rsplit_once(" [")?;
    duration(elapsed).then_some(name)
}

fn duration(text: &str) -> bool {
    let mut parts = text
        .strip_prefix("< ")
        .unwrap_or(text)
        .split_ascii_whitespace()
        .peekable();
    if parts.peek().is_none() {
        return false;
    }
    while let Some(value) = parts.next() {
        if count(value).is_none() || !matches!(parts.next(), Some("ms" | "s" | "m" | "h")) {
            return false;
        }
    }
    true
}
