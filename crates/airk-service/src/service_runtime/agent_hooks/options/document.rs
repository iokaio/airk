// SPDX-License-Identifier: Apache-2.0
//! Mechanical Markdown subset for N31. An observation belongs to one named
//! subject or one verified numeric table column.

use super::{At, Measurement, Mention, Report, ScanBudget};
use std::collections::BTreeSet;

const MAX_COLUMNS: usize = 12;

#[derive(Clone, Copy, Default)]
pub(super) struct Conditions([Option<&'static str>; 5]);

impl Conditions {
    fn with(mut self, word: &str) -> Option<Self> {
        let (dimension, value) = match word {
            "linux" => (0, "linux"),
            "windows" => (0, "windows"),
            "macos" => (0, "macos"),
            "docker" => (1, "docker"),
            "cluster" => (1, "cluster"),
            "kubernetes" => (1, "kubernetes"),
            "load" => (2, "load"),
            "quiet" => (2, "quiet"),
            "cold" => (3, "cold"),
            "warm" => (3, "warm"),
            "synthetic" => (4, "synthetic"),
            "public" => (4, "public"),
            _ => return Some(self),
        };
        if self.0[dimension].is_some_and(|prior| prior != value) {
            return None;
        }
        self.0[dimension] = Some(value);
        Some(self)
    }

    fn merge(mut self, other: Self) -> Option<Self> {
        for (prior, later) in self.0.iter_mut().zip(other.0) {
            if prior.zip(later).is_some_and(|(a, b)| a != b) {
                return None;
            }
            *prior = prior.or(later);
        }
        Some(self)
    }

    pub(super) fn differs(self, other: Self) -> bool {
        self.0
            .into_iter()
            .zip(other.0)
            .any(|(a, b)| super::known_difference(a, b))
    }
}

struct Heading {
    level: usize,
    conditions: Option<Conditions>,
    inert: bool,
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
}

fn inert_label(text: &str) -> bool {
    words(text).any(|word| {
        matches!(
            word,
            "target"
                | "targets"
                | "budget"
                | "budgets"
                | "limit"
                | "limits"
                | "estimate"
                | "estimated"
                | "expected"
                | "example"
                | "examples"
                | "proposed"
                | "planned"
                | "template"
                | "hypothetical"
                | "threshold"
        )
    })
}

fn heading(line: &str) -> Option<Heading> {
    let level = line.bytes().take_while(|&byte| byte == b'#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let label = line.get(level..)?.strip_prefix(' ')?;
    let conditions = words(label).try_fold(Conditions::default(), |all, word| all.with(word));
    let inert = inert_label(label);
    Some(Heading {
        level,
        conditions,
        inert,
    })
}

fn unit(value: &str) -> Option<&'static str> {
    [
        "ms", "s", "mb", "mib", "gb", "gib", "kb", "kib", "%", "x", "ops/s",
    ]
    .into_iter()
    .find(|&unit| unit == value)
}

fn metric(value: &str) -> Option<&'static str> {
    [
        "wall",
        "latency",
        "cpu",
        "memory",
        "throughput",
        "output",
        "ratio",
        "factor",
    ]
    .into_iter()
    .find(|&metric| metric == value)
}

fn compatible_unit(metric: &str, unit: &str) -> bool {
    match metric {
        "wall" | "latency" | "cpu" => matches!(unit, "ms" | "s"),
        "memory" | "output" => matches!(unit, "kb" | "kib" | "mb" | "mib" | "gb" | "gib"),
        "throughput" => unit == "ops/s",
        "ratio" => unit == "%",
        "factor" => unit == "x",
        _ => false,
    }
}

fn number(value: &str) -> bool {
    fn digits(s: &str) -> bool {
        !s.is_empty() && s.bytes().all(|byte| byte.is_ascii_digit())
    }
    value.len() <= 16
        && value
            .split_once('.')
            .map_or_else(|| digits(value), |(a, b)| digits(a) && digits(b))
}

fn amount<'a>(
    mut words: impl Iterator<Item = &'a str>,
) -> Option<(&'static str, impl Iterator<Item = &'a str>)> {
    let first = words.next()?;
    let split = first
        .find(|ch: char| !(ch.is_ascii_digit() || ch == '.'))
        .unwrap_or(first.len());
    let (value, suffix) = first.split_at(split);
    if !number(value) {
        return None;
    }
    let unit = unit(if suffix.is_empty() {
        words.next()?
    } else {
        suffix
    })?;
    Some((unit, words))
}

fn option(names: &[String], name: &str) -> Option<usize> {
    names.iter().position(|option| option == name)
}

fn prose_measurement(assertion: &str, context: Conditions) -> Option<Measurement> {
    let mut tokens = assertion.split_ascii_whitespace();
    let metric = match tokens.next()? {
        "took" => "wall",
        "measured" | "recorded" => metric(tokens.next()?)?,
        _ => return None,
    };
    let (unit, mut tail) = amount(tokens)?;
    if !compatible_unit(metric, unit) {
        return None;
    }
    let mut conditions = context;
    while let Some(relation) = tail.next() {
        let value = tail.next()?;
        match (relation, value) {
            ("on", "linux" | "windows" | "macos" | "docker" | "cluster" | "kubernetes")
            | ("under", "load" | "quiet")
            | ("with", "cold" | "warm" | "synthetic" | "public") => {
                conditions = conditions.with(value)?;
            }
            _ => return None,
        }
    }
    Some(Measurement {
        unit,
        metric: Some(metric),
        conditions,
        workload: None,
    })
}

fn qualified_mention(assertion: &str) -> Option<Mention> {
    let positive = |detail: &str| {
        !detail.is_empty()
            && !words(detail).any(|word| {
                matches!(
                    word,
                    "no" | "not" | "never" | "without" | "may" | "might" | "if" | "hypothetical"
                )
            })
    };
    if assertion == "is not supported"
        || [
            "requires ",
            "runs only on ",
            "works only on ",
            "is not supported on ",
            "has a limit of ",
            "has a license requirement for ",
        ]
        .iter()
        .any(|prefix| assertion.strip_prefix(prefix).is_some_and(positive))
    {
        return Some(Mention::Constraint);
    }
    if [
        "fails",
        "is slower",
        "is worse",
        "has a regression",
        "has an issue",
    ]
    .iter()
    .any(|prefix| {
        assertion == *prefix
            || assertion
                .strip_prefix(prefix)
                .and_then(|tail| tail.strip_prefix(' '))
                .is_some_and(positive)
    }) {
        return Some(Mention::Counter);
    }
    None
}

fn prose(
    line: &str,
    at: At,
    context: Conditions,
    names: &[String],
    reports: &mut [Report],
    scan: &ScanBudget<'_>,
) -> Option<()> {
    // A "while" clause gets its own subject. An unrelated suffix remains
    // part of the assertion and must satisfy the measurement grammar.
    let clauses = line.split_once(" while ").filter(|(_, after)| {
        after
            .split_ascii_whitespace()
            .next()
            .is_some_and(|subject| option(names, subject).is_some())
    });
    let assertions = match clauses {
        Some((first, second)) => [Some(first), Some(second)],
        None => [Some(line), None],
    };
    for item in scan.iter(assertions.into_iter().flatten()) {
        let assertion = item.ok()?.trim().trim_end_matches('.');
        let Some((subject, predicate)) = assertion.split_once(' ') else {
            continue;
        };
        let Some(index) = option(names, subject) else {
            continue;
        };
        let found = prose_measurement(predicate, context)
            .map(Mention::Measurement)
            .or_else(|| qualified_mention(predicate));
        if let Some(mention) = found {
            reports[index].record(at, mention, scan)?;
        }
    }
    Some(())
}

fn cells(line: &str) -> Option<Vec<&str>> {
    let row = line.strip_prefix('|')?.strip_suffix('|')?;
    if row.contains(['\\', '`', '<', '>']) {
        return None;
    }
    let cells: Vec<_> = row
        .split('|')
        .map(str::trim)
        .take(MAX_COLUMNS + 1)
        .collect();
    (2..=MAX_COLUMNS).contains(&cells.len()).then_some(cells)
}

fn separator(cells: &[&str]) -> bool {
    cells.iter().all(|cell| {
        let cell = cell.trim_matches(':');
        cell.len() >= 3 && cell.bytes().all(|byte| byte == b'-')
    })
}

#[derive(Clone, Copy)]
struct Column {
    option: usize,
    unit: &'static str,
    metric: Option<&'static str>,
}

struct Table {
    columns: Vec<Option<Column>>,
    workload: Option<usize>,
}

impl Table {
    fn header(cells: &[&str], names: &[String]) -> Option<Self> {
        let mut columns = Vec::new();
        let mut workload = None;
        for (index, cell) in cells.iter().enumerate() {
            if matches!(
                *cell,
                "workload" | "case" | "input" | "dataset" | "document"
            ) && workload.replace(index).is_some()
            {
                return None;
            }
            let words: Vec<_> = cell.split_ascii_whitespace().take(4).collect();
            let column = match words.as_slice() {
                [name, measure] => option(names, name)
                    .zip(unit(measure))
                    .map(|(option, unit)| Column {
                        option,
                        unit,
                        metric: None,
                    }),
                [name, label, measure] => option(names, name)
                    .zip(unit(measure))
                    .zip(metric(label))
                    .map(|((option, unit), metric)| Column {
                        option,
                        unit,
                        metric: Some(metric),
                    }),
                _ => None,
            };
            columns.push(column.filter(|column| {
                column
                    .metric
                    .is_none_or(|metric| compatible_unit(metric, column.unit))
            }));
        }
        columns
            .iter()
            .any(Option::is_some)
            .then_some(Self { columns, workload })
    }

    fn row(
        &self,
        cells: &[&str],
        at: At,
        context: Conditions,
        reports: &mut [Report],
        scan: &ScanBudget<'_>,
    ) -> Option<()> {
        let workload = self
            .workload
            .and_then(|index| cells.get(index).copied())
            .filter(|cell| !cell.is_empty() && cell.len() <= 96 && cell.is_ascii());
        if cells
            .iter()
            .zip(&self.columns)
            .any(|(cell, column)| column.is_none() && inert_label(cell))
        {
            return Some(());
        }
        for item in scan.iter(cells.iter().zip(&self.columns)) {
            let (cell, column) = item.ok()?;
            if let Some(column) = column {
                let numeric = number(cell)
                    || amount(cell.split_ascii_whitespace()).is_some_and(|(unit, mut tail)| {
                        unit == column.unit && tail.next().is_none()
                    });
                if numeric {
                    reports[column.option].record(
                        at,
                        Mention::Measurement(Measurement {
                            unit: column.unit,
                            metric: column.metric,
                            conditions: context,
                            workload: workload.map(str::to_owned),
                        }),
                        scan,
                    )?;
                }
            }
        }
        Some(())
    }
}

#[derive(Default)]
struct Markup {
    fence: Option<(u8, usize)>,
    comment: bool,
    html_end: Option<&'static str>,
}

impl Markup {
    fn visible(&mut self, raw: &str) -> bool {
        if self.comment {
            self.comment = !raw.contains("-->");
            return false;
        }
        let line = raw.trim_start_matches(' ');
        if let Some(closing) = self.html_end {
            if line.to_ascii_lowercase().contains(closing) {
                self.html_end = None;
            }
            return false;
        }
        let indented = raw.len() - line.len() > 3 || line.starts_with('\t');
        let first = line.as_bytes().first().copied();
        let marker = first
            .filter(|&first| matches!(first, b'`' | b'~'))
            .map(|byte| {
                let count = line.bytes().take_while(|&ch| ch == byte).count();
                (byte, count)
            });
        if let Some((opener, minimum)) = self.fence {
            if !indented
                && marker.is_some_and(|(byte, count)| {
                    byte == opener && count >= minimum && line[count..].trim().is_empty()
                })
            {
                self.fence = None;
            }
            return false;
        }
        if !indented && marker.is_some_and(|(_, count)| count >= 3) {
            self.fence = marker;
            return false;
        }
        if line.starts_with('<') {
            let lower = line.to_ascii_lowercase();
            for (opening, closing) in [
                ("<pre", "</pre>"),
                ("<code", "</code>"),
                ("<script", "</script>"),
                ("<style", "</style>"),
                ("<template", "</template>"),
            ] {
                if lower.starts_with(opening) {
                    self.html_end = (!lower.contains(closing)).then_some(closing);
                    return false;
                }
            }
        }
        if let Some(start) = line.find("<!--") {
            self.comment = !line[start + 4..].contains("-->");
            return false;
        }
        !indented && !line.starts_with(['>', '<'])
    }
}

pub(super) fn scan(
    source: &str,
    doc: usize,
    observed: Option<&BTreeSet<u32>>,
    names: &[String],
    reports: &mut [Report],
    scan: &ScanBudget<'_>,
) -> Option<()> {
    let mut markup = Markup::default();
    let mut headings: Vec<Heading> = Vec::new();
    let mut context = Some(Conditions::default());
    let mut pending: Option<Table> = None;
    let mut active: Option<Table> = None;
    for item in scan.iter(source.lines().enumerate()) {
        let (position, raw) = item.ok()?;
        if raw.len() > 4096 {
            return None;
        }
        let line = u32::try_from(position + 1).ok()?;
        if !markup.visible(raw) {
            pending = None;
            active = None;
            continue;
        }
        let lower = raw.trim().to_ascii_lowercase();
        if let Some(heading) = heading(&lower) {
            while headings
                .last()
                .is_some_and(|old| old.level >= heading.level)
            {
                headings.pop();
            }
            headings.push(heading);
            context = headings
                .iter()
                .try_fold(Conditions::default(), |all, heading| {
                    if heading.inert {
                        None
                    } else {
                        all.merge(heading.conditions?)
                    }
                });
            pending = None;
            active = None;
            continue;
        }
        let Some(context) = context else { continue };
        let at = At { doc, line };
        let read = observed.is_none_or(|lines| lines.contains(&line));
        if let Some(cells) = cells(&lower) {
            if separator(&cells) {
                active = pending
                    .take()
                    .filter(|header| header.columns.len() == cells.len());
            } else if let Some(table) = &active {
                if table.columns.len() != cells.len() {
                    active = None;
                } else if read {
                    table.row(&cells, at, context, reports, scan)?;
                }
            } else {
                pending = Table::header(&cells, names);
            }
            continue;
        }
        pending = None;
        active = None;
        if read && !lower.starts_with('|') {
            prose(&lower, at, context, names, reports, scan)?;
        }
    }
    Some(())
}
