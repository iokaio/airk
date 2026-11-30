// SPDX-License-Identifier: Apache-2.0
use super::{Command, ScanBudget, Site, command, directory, document::Doc, pins};
use std::{collections::BTreeSet, ops::Range};

const MAX_LINES: usize = 2048;
const MAX_CI_COMMANDS: usize = 192;

#[derive(Default)]
pub(super) struct Evidence {
    pub(super) commands: Vec<Command>,
    pub(super) directories: Vec<(String, Site)>,
    pub(super) setups: Vec<pins::Pin>,
}

#[derive(Clone, Copy)]
struct Line<'a> {
    number: usize,
    indent: usize,
    raw: &'a str,
}

fn value(text: &str) -> &str {
    let text = text.trim();
    if let Some(last) = text
        .strip_prefix('\'')
        .and_then(|part| part.rsplit_once('\''))
    {
        return last.0;
    }
    if let Some(last) = text
        .strip_prefix('"')
        .and_then(|part| part.rsplit_once('"'))
    {
        return last.0;
    }
    text.split_once(" #")
        .map_or(text, |(plain, _)| plain.trim_end())
}

struct Yaml<'a> {
    lines: Vec<Line<'a>>,
}

impl<'a> Yaml<'a> {
    fn parse(body: &'a str, scan: &ScanBudget<'_>) -> Option<Self> {
        let mut lines = Vec::new();
        for (n, raw) in scan.iter(body.lines()).enumerate() {
            let raw = raw.ok()?;
            if n >= MAX_LINES {
                return None;
            }
            let raw = raw.trim_start_matches('\u{feff}');
            let indent = raw.bytes().take_while(|b| *b == b' ').count();
            let content = raw[indent..].trim_end();
            if content.starts_with('\t') {
                return None;
            }
            if !content.is_empty() && !content.starts_with('#') {
                lines.push(Line {
                    number: n + 1,
                    indent,
                    raw: content,
                });
            }
        }
        Some(Self { lines })
    }

    fn children(&self, parent: usize, limit: usize) -> Range<usize> {
        let from = parent + 1;
        let end = (from..limit)
            .find(|&i| self.lines[i].indent <= self.lines[parent].indent)
            .unwrap_or(limit);
        from..end
    }

    fn at(&self, item: usize, key: &str) -> Option<&'a str> {
        let raw = self.lines.get(item)?.raw;
        let (name, rest) = raw.split_once(':')?;
        (name == key).then_some(value(rest))
    }

    fn fields(&self, block: Range<usize>) -> impl Iterator<Item = usize> + '_ {
        let indent = self.lines[block.clone()]
            .iter()
            .map(|line| line.indent)
            .min();
        block.filter(move |&i| Some(self.lines[i].indent) == indent)
    }

    fn field(&self, block: Range<usize>, key: &str) -> Option<Option<usize>> {
        let mut matches = self.fields(block).filter(|at| self.at(*at, key).is_some());
        let first = matches.next();
        matches.next().is_none().then_some(first)
    }

    fn defaults(&self, block: Range<usize>) -> Option<Option<usize>> {
        let Some(defaults) = self.field(block.clone(), "defaults")? else {
            return Some(None);
        };
        if !self.at(defaults, "defaults")?.is_empty() {
            return None;
        }
        let Some(run) = self.field(self.children(defaults, block.end), "run")? else {
            return Some(None);
        };
        if !self.at(run, "run")?.is_empty() {
            return None;
        }
        self.field(self.children(run, block.end), "working-directory")
    }

    fn steps(
        &self,
        anchor: usize,
        limit: usize,
        scan: &ScanBudget<'_>,
    ) -> Option<Vec<Range<usize>>> {
        let children = self.children(anchor, limit);
        let indent = self.lines[children.clone()]
            .iter()
            .map(|line| line.indent)
            .min();
        let mut starts = Vec::new();
        for at in scan.iter(children.clone()) {
            let at = at.ok()?;
            let line = self.lines[at];
            if Some(line.indent) == indent {
                if !(line.raw == "-" || line.raw.starts_with("- ")) {
                    return None;
                }
                starts.push(at);
            }
        }
        starts.push(children.end);
        Some(starts.windows(2).map(|pair| pair[0]..pair[1]).collect())
    }

    fn step_field(&self, step: Range<usize>, key: &str) -> Option<Option<(usize, &'a str)>> {
        let head = self.lines[step.start]
            .raw
            .strip_prefix("-")
            .unwrap_or("")
            .trim_start();
        let opening = head
            .split_once(':')
            .and_then(|(name, val)| (name == key).then(|| (step.start, value(val))));
        let indent = self.lines[step.start].indent + 2;
        let mut existing = (step.start + 1..step.end)
            .filter(|&at| self.lines[at].indent == indent)
            .filter_map(|at| self.at(at, key).map(|value| (at, value)));
        let first = existing.next();
        if existing.next().is_some() {
            return None;
        }
        match (opening, first) {
            (Some(_), Some(_)) => None,
            _ => Some(first.or(opening)),
        }
    }

    fn step_children(&self, step: &Range<usize>, at: usize) -> Range<usize> {
        let from = at + 1;
        let field_indent = self.lines[step.start].indent + 2;
        let end = (from..step.end)
            .find(|&line| self.lines[line].indent <= field_indent)
            .unwrap_or(step.end);
        from..end
    }
}

fn owns_directory(doc: &Doc, working: Option<&str>) -> bool {
    match (doc.component.as_deref(), working) {
        (None, Some(_)) => true,
        (Some(component), Some(working)) => {
            working == component
                || working
                    .strip_prefix(component)
                    .is_some_and(|rest| rest.starts_with('/'))
        }
        _ => false,
    }
}

fn disabled(test: &str) -> bool {
    let expression = test
        .strip_prefix("${{")
        .and_then(|value| value.strip_suffix("}}"));
    expression.unwrap_or(test).trim() == "false"
}

fn setup_tool(action: &str, key: &str) -> Option<&'static str> {
    Some(match (action, key) {
        ("dtolnay/rust-toolchain", "toolchain") | ("actions/setup-rust", "rust-version") => "Rust",
        ("actions/setup-python", "python-version") => "Python",
        ("actions/setup-node", "node-version") => "Node",
        ("actions/setup-dotnet", "dotnet-version") => ".NET SDK",
        ("actions/setup-go", "go-version") => "Go",
        ("actions/setup-java", "java-version") => "Java",
        ("actions/setup-ruby", "ruby-version") => "Ruby",
        _ => return None,
    })
}

fn run_commands(
    yaml: &Yaml<'_>,
    step: Range<usize>,
    run: (usize, &str),
    working: Option<&str>,
    path: &str,
    scan: &ScanBudget<'_>,
) -> Option<Vec<Command>> {
    let (at, script) = run;
    if !matches!(script, "|" | "|-" | "|+") {
        return Some(
            command(
                script,
                working.map(str::to_owned),
                Site::new(path, yaml.lines[at].number),
            )
            .into_iter()
            .collect(),
        );
    }
    // A mixed shell block may change directory or contain commands as data.
    // Only accept blocks made entirely of standalone literal commands.
    let children = yaml.step_children(&step, at);
    let mut found = Vec::new();
    for line in scan.iter(&yaml.lines[children.clone()]) {
        let line = line.ok()?;
        if line.indent != yaml.lines[children.start].indent {
            return Some(Vec::new());
        }
        let Some(command) = command(
            line.raw,
            working.map(str::to_owned),
            Site::new(path, line.number),
        ) else {
            return Some(Vec::new());
        };
        found.push(command);
    }
    Some(found)
}

pub(super) fn collect(
    path: &str,
    text: &str,
    doc: &Doc,
    scan: &ScanBudget<'_>,
    result: &mut Evidence,
) -> Option<()> {
    let yaml = Yaml::parse(text, scan)?;
    let all = 0..yaml.lines.len();
    let defaults = yaml.defaults(all.clone())?;
    let Some(jobs) = yaml.field(all.clone(), "jobs")? else {
        return Some(());
    };
    let jobs = yaml.children(jobs, all.end);
    for job in scan.iter(yaml.fields(jobs.clone())) {
        let job = job.ok()?;
        let children = yaml.children(job, jobs.end);
        if let Some(at) = yaml.field(children.clone(), "if")?
            && yaml.at(at, "if").is_some_and(disabled)
        {
            continue;
        }
        let job_default = yaml.defaults(children.clone())?.or(defaults);
        let Some(steps) = yaml.field(children.clone(), "steps")? else {
            continue;
        };
        let mut setups = Vec::new();
        let mut relevant = false;
        for step in scan.iter(yaml.steps(steps, children.end, scan)?) {
            let step = step.ok()?;
            if yaml
                .step_field(step.clone(), "if")?
                .is_some_and(|(_, test)| disabled(test))
            {
                continue;
            }
            if let Some((_, uses)) = yaml.step_field(step.clone(), "uses")?
                && let Some((action, _)) = uses.split_once('@')
                && let Some((config, _)) = yaml.step_field(step.clone(), "with")?
            {
                let mut version_keys = BTreeSet::new();
                for setting in scan.iter(yaml.fields(yaml.step_children(&step, config))) {
                    let setting_line = yaml.lines[setting.ok()?];
                    if let Some((key, raw)) = setting_line.raw.split_once(':')
                        && let Some(tool) = setup_tool(action, key)
                    {
                        if !version_keys.insert(key) {
                            return None;
                        }
                        if !pins::safe_value(value(raw)) {
                            continue;
                        }
                        scan.charge_matches(1).ok()?;
                        setups.push(pins::Pin {
                            tool,
                            value: value(raw).to_owned(),
                            site: Site::new(path, setting_line.number),
                            required: false,
                        });
                    }
                }
            }
            let Some(run) = yaml.step_field(step.clone(), "run")? else {
                continue;
            };
            let explicit = yaml.step_field(step.clone(), "working-directory")?;
            let working = if let Some((_, val)) = explicit {
                directory(val)
            } else if let Some(default) = job_default {
                yaml.at(default, "working-directory").and_then(directory)
            } else {
                Some(".".into())
            };
            let commands = run_commands(&yaml, step, run, working.as_deref(), path, scan)?;
            for command in scan.iter(commands) {
                let command = command.ok()?;
                scan.charge_matches(1).ok()?;
                if !owns_directory(doc, working.as_deref())
                    && !doc.commands.iter().any(|named| named.key == command.key)
                {
                    continue;
                }
                relevant = true;
                let location = explicit
                    .map(|(line, _)| line)
                    .or(job_default)
                    .unwrap_or(run.0);
                if let Some(directory) = &working
                    && (explicit.is_some() || job_default.is_some())
                    && !result
                        .directories
                        .iter()
                        .any(|(known, site)| known == directory && site.path == path)
                {
                    result.directories.push((
                        directory.clone(),
                        Site::new(path, yaml.lines[location].number),
                    ));
                }
                if !result.commands.iter().any(|known| {
                    known.key == command.key
                        && known.directory == command.directory
                        && known.site.path == path
                }) {
                    result.commands.push(command);
                    if result.commands.len() > MAX_CI_COMMANDS {
                        return None;
                    }
                }
            }
        }
        if relevant {
            result.setups.extend(setups);
        }
    }
    Some(())
}
