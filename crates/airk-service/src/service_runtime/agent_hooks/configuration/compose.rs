// SPDX-License-Identifier: Apache-2.0
use super::{
    Blocker, Document, Evidence, KEY, Launch, Layer, Location, Presence, Provider, SELECTOR,
    unknown_layer,
};
use crate::service_runtime::agent_hooks::budget::ScanBudget;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
struct Row<'a> {
    indent: usize,
    line: usize,
    text: &'a str,
}

struct Field<'a, 'r> {
    name: String,
    row: Row<'a>,
    value: &'a str,
    children: &'r [Row<'a>],
}

// Split only outside quotes. Inline comments require preceding whitespace.
// A colon is a block mapping separator only before whitespace or end of line.
fn separators(
    text: &str,
    delimiter: u8,
    first_only: bool,
    scan: &ScanBudget<'_>,
) -> Result<Vec<usize>, Blocker> {
    let mut result = Vec::new();
    let mut bytes = text.bytes().enumerate().peekable();
    let mut quote = None;
    while let Some((i, b)) = bytes.next() {
        scan.checkpoint().map_err(|_| Blocker::TotalLimit)?;
        if let Some(mark) = quote {
            if (mark == b'"' && b == b'\\')
                || (mark == b'\'' && b == mark && bytes.peek().is_some_and(|&(_, n)| n == mark))
            {
                bytes.next();
            } else if b == mark {
                quote = None;
            }
            continue;
        }
        let previous = i.checked_sub(1).map(|i| text.as_bytes()[i]);
        let token_start = previous.is_none_or(|p| b" [,:".contains(&p));
        if token_start && matches!(b, b'\'' | b'"') {
            quote = Some(b);
            continue;
        }
        if b == delimiter
            && match b {
                b'#' => previous.is_none_or(|p| p == b' '),
                b':' => bytes.peek().is_none_or(|&(_, n)| n == b' '),
                _ => true,
            }
        {
            result.push(i);
            if first_only {
                return Ok(result);
            }
        }
    }
    if quote.is_some() {
        return Err(Blocker::MultilineScalar);
    }
    Ok(result)
}

fn rows<'a>(text: &'a str, scan: &ScanBudget<'_>) -> Result<Vec<Row<'a>>, Blocker> {
    let mut rows = Vec::new();
    let mut indents = vec![0];
    for indexed in scan.iter(text.lines().enumerate()) {
        let (index, line) = indexed.map_err(|_| Blocker::TotalLimit)?;
        if line.len() > 1024 {
            return Err(Blocker::FileLimit);
        }
        scan.charge_bytes(line.len())
            .map_err(|_| Blocker::TotalLimit)?;
        if line.contains('\t') {
            return Err(Blocker::Indentation);
        }
        let text = line.trim_start_matches(' ');
        let indent = line.len() - text.len();
        let comment = separators(text, b'#', true, scan)?
            .first()
            .copied()
            .unwrap_or(text.len());
        let text = text[..comment].trim_end_matches(' ');
        if text.is_empty() {
            continue;
        }
        if rows.is_empty() && indent != 0 {
            return Err(Blocker::Indentation);
        }
        let previous = indents.last().copied().unwrap_or(0);
        if indent > previous {
            indents.push(indent);
        } else if indent < previous {
            while indents.last().is_some_and(|&old| old > indent) {
                indents.pop();
            }
            if indents.last() != Some(&indent) {
                return Err(Blocker::Indentation);
            }
        }
        rows.push(Row {
            indent,
            line: index + 1,
            text,
        });
    }
    Ok(rows)
}

fn scalar(text: &str, scan: &ScanBudget<'_>) -> Result<String, Blocker> {
    scan.checkpoint().map_err(|_| Blocker::TotalLimit)?;
    let text = text.trim();
    let first = text.as_bytes().first().copied();
    match first {
        Some(b'&' | b'*' | b'!') => Err(Blocker::YamlExtension),
        Some(b'{' | b'}') => Err(Blocker::FlowMapping),
        Some(b'|' | b'>') => Err(Blocker::MultilineScalar),
        Some(b'[' | b']') | None => Err(Blocker::ComposeStructure),
        Some(b'"') => serde_json::from_str(text).map_err(|_| Blocker::ComposeStructure),
        Some(b'\'') => {
            let body = text[1..]
                .strip_suffix('\'')
                .ok_or(Blocker::MultilineScalar)?;
            let mut chunks = body.split('\'');
            let mut value = chunks.next().unwrap_or_default().to_owned();
            while let Some(gap) = chunks.next() {
                scan.checkpoint().map_err(|_| Blocker::TotalLimit)?;
                if !gap.is_empty() {
                    return Err(Blocker::ComposeStructure);
                }
                value.push('\'');
                value.push_str(chunks.next().ok_or(Blocker::ComposeStructure)?);
            }
            Ok(value)
        }
        _ if text == "-"
            || text.starts_with("- ")
            || text.contains(['[', ']'])
            || !separators(text, b':', true, scan)?.is_empty() =>
        {
            Err(Blocker::ComposeStructure)
        }
        _ => Ok(text.to_owned()),
    }
}

fn mapping<'a, 'r>(
    mut rows: &'r [Row<'a>],
    scan: &ScanBudget<'_>,
) -> Result<Vec<Field<'a, 'r>>, Blocker> {
    let mut fields = Vec::new();
    let mut seen = BTreeSet::new();
    while let Some((&row, rest)) = rows.split_first() {
        let at = separators(row.text, b':', true, scan)?
            .first()
            .copied()
            .ok_or(Blocker::ComposeStructure)?;
        let name = scalar(&row.text[..at], scan)?;
        if name == "<<" {
            return Err(Blocker::YamlExtension);
        }
        if name.is_empty() || !seen.insert(name.clone()) {
            return Err(Blocker::DuplicateKey);
        }
        let child_count = rest
            .iter()
            .take_while(|next| next.indent > row.indent)
            .count();
        let (children, next) = rest.split_at(child_count);
        let value = row.text[at + 1..].trim();
        if !value.is_empty() && !children.is_empty() {
            return Err(match value.as_bytes()[0] {
                b'&' | b'*' | b'!' => Blocker::YamlExtension,
                b'{' => Blocker::FlowMapping,
                _ => Blocker::MultilineScalar,
            });
        }
        fields.push(Field {
            name,
            row,
            value,
            children,
        });
        rows = next;
    }
    Ok(fields)
}

fn block<'a, 'r>(field: &Field<'a, 'r>, scan: &ScanBudget<'_>) -> Result<&'r [Row<'a>], Blocker> {
    if field.value.is_empty() && !field.children.is_empty() {
        Ok(field.children)
    } else {
        if !field.value.is_empty() {
            scalar(field.value, scan)?;
        }
        Err(Blocker::ComposeStructure)
    }
}

fn list_item(text: &str) -> Option<&str> {
    text.strip_prefix("- ").map(str::trim)
}

#[derive(Clone)]
struct Atom<'a> {
    value: String,
    at: Location<'a>,
}

fn argv<'a>(
    path: &'a str,
    field: &Field<'_, '_>,
    scan: &ScanBudget<'_>,
) -> Result<Vec<Atom<'a>>, Blocker> {
    let mut atoms = Vec::new();
    if let Some(flow) = field.value.strip_prefix('[') {
        let body = flow
            .strip_suffix(']')
            .ok_or(Blocker::ComposeStructure)?
            .trim();
        if !field.children.is_empty() {
            return Err(Blocker::MultilineScalar);
        }
        if !body.is_empty() {
            let mut start = 0;
            for end in separators(body, b',', false, scan)?
                .into_iter()
                .chain([body.len()])
            {
                atoms.push(Atom {
                    value: scalar(&body[start..end], scan)?,
                    at: Location {
                        path,
                        line: field.row.line,
                    },
                });
                start = end + 1;
            }
        }
    } else {
        let rows = block(field, scan)?;
        let indent = rows[0].indent;
        for row in rows {
            if row.indent != indent {
                return Err(Blocker::Indentation);
            }
            atoms.push(Atom {
                value: scalar(list_item(row.text).ok_or(Blocker::Arguments)?, scan)?,
                at: Location {
                    path,
                    line: row.line,
                },
            });
        }
    }
    if atoms.iter().any(|atom| atom.value.contains('$')) {
        return Err(Blocker::Interpolation);
    }
    Ok(atoms)
}

fn relevant(key: &str) -> bool {
    key.eq_ignore_ascii_case(KEY) || key.eq_ignore_ascii_case(SELECTOR)
}

struct Variable<'a> {
    value: Result<String, Blocker>,
    at: Location<'a>,
}

type Variables<'a> = BTreeMap<String, Variable<'a>>;

fn variable<'a>(
    into: &mut Variables<'a>,
    key: String,
    value: Result<String, Blocker>,
    at: Location<'a>,
    is_relevant: &impl Fn(&str) -> bool,
) -> Result<(), Blocker> {
    if is_relevant(&key) {
        let value = value.and_then(|value| {
            if value.contains('$') {
                return Err(Blocker::Interpolation);
            }
            Ok(value)
        });
        if into.insert(key, Variable { value, at }).is_some() {
            return Err(Blocker::DuplicateKey);
        }
    } else if key.contains('$') {
        // An interpolated list entry can produce either relevant key.
        return Err(Blocker::Interpolation);
    }
    Ok(())
}

fn environment<'a>(
    path: &'a str,
    field: &Field<'_, '_>,
    is_relevant: impl Fn(&str) -> bool,
    scan: &ScanBudget<'_>,
) -> Result<Variables<'a>, Blocker> {
    let rows = block(field, scan)?;
    let mut values = BTreeMap::new();
    let mut seen = BTreeSet::new();
    if let Some(first) = rows.first().filter(|row| list_item(row.text).is_some()) {
        for row in rows {
            if row.indent != first.indent {
                return Err(Blocker::Indentation);
            }
            let item = scalar(list_item(row.text).ok_or(Blocker::ComposeStructure)?, scan)?;
            let (key, value) = item
                .split_once('=')
                .map_or((item.as_str(), None), |(k, v)| (k, Some(v)));
            if key.is_empty() || !seen.insert(key.to_owned()) {
                return Err(Blocker::DuplicateKey);
            }
            variable(
                &mut values,
                key.to_owned(),
                value.map(str::to_owned).ok_or(Blocker::Interpolation),
                Location {
                    path,
                    line: row.line,
                },
                &is_relevant,
            )?;
        }
    } else {
        for field in mapping(rows, scan)? {
            if !field.children.is_empty() {
                return Err(Blocker::MultilineScalar);
            }
            let value = match field.value {
                "" | "~" | "null" | "Null" | "NULL" => Err(Blocker::Interpolation),
                value => scalar(value, scan),
            };
            if !is_relevant(&field.name)
                && let Err(blocker) = value
                && blocker != Blocker::Interpolation
            {
                return Err(blocker);
            }
            variable(
                &mut values,
                field.name,
                value,
                Location {
                    path,
                    line: field.row.line,
                },
                &is_relevant,
            )?;
        }
    }
    Ok(values)
}

/// An observed Compose document can supply a process environment setting.
/// Expose only assignment lines and blockers; values may be sensitive.
pub(in crate::service_runtime::agent_hooks) fn environment_locations(
    path: &str,
    text: &str,
    setting: &str,
    scan: &ScanBudget<'_>,
) -> Result<Vec<u32>, &'static str> {
    fn inspect(
        path: &str,
        text: &str,
        setting: &str,
        scan: &ScanBudget<'_>,
    ) -> Result<Vec<u32>, Blocker> {
        let root = rows(text, scan)?;
        let mut locations = Vec::new();
        for field in scan.iter(mapping(&root, scan)?) {
            let field = field.map_err(|_| Blocker::TotalLimit)?;
            if matches!(field.name.as_str(), "include" | "extends") {
                return Err(Blocker::ExternalCompose);
            }
            if field.name != "services" {
                continue;
            }
            for service in scan.iter(mapping(block(&field, scan)?, scan)?) {
                let service = service.map_err(|_| Blocker::TotalLimit)?;
                for field in scan.iter(mapping(block(&service, scan)?, scan)?) {
                    let field = field.map_err(|_| Blocker::TotalLimit)?;
                    match field.name.as_str() {
                        "extends" | "include" => return Err(Blocker::ExternalCompose),
                        "env_file" => return Err(Blocker::EnvFile),
                        "environment" => {
                            let variables = environment(
                                path,
                                &field,
                                |key| key.eq_ignore_ascii_case(setting),
                                scan,
                            )?;
                            for variable in scan.iter(variables.values()) {
                                let variable = variable.map_err(|_| Blocker::TotalLimit)?;
                                locations.push(
                                    u32::try_from(variable.at.line)
                                        .map_err(|_| Blocker::SourceLocation)?,
                                );
                            }
                        }
                        _ => (),
                    }
                }
            }
        }
        Ok(locations)
    }
    inspect(path, text, setting, scan).map_err(Blocker::name)
}

#[derive(Default)]
pub(super) struct Merged<'a> {
    seen_service: bool,
    environment: Variables<'a>,
    command: Option<Vec<Atom<'a>>>,
    entrypoint: Option<Vec<Atom<'a>>>,
    image: Option<String>,
    has_mounts: bool,
    build: Option<bool>,
    blockers: BTreeSet<Blocker>,
}

pub(super) fn read<'a>(
    doc: Document<'a>,
    service: &str,
    scan: &ScanBudget<'_>,
) -> Result<Merged<'a>, Blocker> {
    let mut found = Merged::default();
    for field in mapping(&rows(doc.text, scan)?, scan)? {
        match field.name.as_str() {
            "include" | "extends" => {
                found.blockers.insert(Blocker::ExternalCompose);
            }
            "services" => {
                for field in mapping(block(&field, scan)?, scan)? {
                    if field.name == service {
                        found.seen_service = true;
                        read_service(doc.path, block(&field, scan)?, &mut found, scan)?;
                    }
                }
            }
            "name" | "version" | "volumes" | "networks" | "configs" | "secrets" => (),
            name if name.starts_with("x-") => (),
            _ => {
                found.blockers.insert(Blocker::ComposeStructure);
            }
        }
    }
    Ok(found)
}

fn read_service<'a>(
    path: &'a str,
    rows: &[Row<'_>],
    found: &mut Merged<'a>,
    scan: &ScanBudget<'_>,
) -> Result<(), Blocker> {
    for field in mapping(rows, scan)? {
        let result = match field.name.as_str() {
            "environment" => {
                environment(path, &field, |key| relevant(&key.replace("__", ":")), scan).map(
                    |values| {
                        found.blockers.extend(
                            values
                                .values()
                                .filter_map(|var| var.value.as_ref().err().copied()),
                        );
                        found.environment = values;
                    },
                )
            }
            "command" => argv(path, &field, scan).map(|args| found.command = Some(args)),
            "entrypoint" => argv(path, &field, scan).map(|args| found.entrypoint = Some(args)),
            "image" | "platform" => scalar(field.value, scan).and_then(|text| {
                if text.contains('$') {
                    return Err(Blocker::Interpolation);
                }
                if field.name == "image" {
                    found.image = Some(text);
                }
                Ok(())
            }),
            "env_file" => Err(Blocker::EnvFile),
            "extends" | "include" => Err(Blocker::ExternalCompose),
            "volumes" | "configs" | "secrets" => {
                found.has_mounts = true;
                Ok(())
            }
            "build" => {
                found.build = Some(root_dockerfile(&field, scan).unwrap_or(false));
                Ok(())
            }
            "ports" | "expose" | "networks" | "depends_on" | "restart" | "read_only" | "user"
            | "tmpfs" | "cap_add" | "cap_drop" | "security_opt" | "mem_limit" | "cpus"
            | "pids_limit" | "healthcheck" | "labels" => Ok(()),
            _ => Err(Blocker::UnsupportedServiceField),
        };
        if let Err(blocker) = result {
            found.blockers.insert(blocker);
        }
    }
    Ok(())
}

// Compose resolves build.context relative to the first file in deploy/.
// Prove only a single literal build mapping selecting the repository Dockerfile.
fn root_dockerfile(field: &Field<'_, '_>, scan: &ScanBudget<'_>) -> Result<bool, Blocker> {
    let fields = mapping(block(field, scan)?, scan)?;
    let mut context = false;
    let mut dockerfile = false;
    for field in fields {
        if !field.children.is_empty() {
            return Ok(false);
        }
        match (field.name.as_str(), scalar(field.value, scan)?.as_str()) {
            ("context", "..") => context = true,
            ("dockerfile", "Dockerfile") => dockerfile = true,
            _ => return Ok(false),
        }
    }
    Ok(context && dockerfile)
}

pub(super) fn profile_line(doc: Document<'_>, service: &str, scan: &ScanBudget<'_>) -> Option<u32> {
    let layer = read(doc, service, scan).ok()?;
    let (_, variable) = layer
        .environment
        .iter()
        .find(|(key, _)| key.replace("__", ":").eq_ignore_ascii_case(KEY))?;
    u32::try_from(variable.at.line).ok()
}

impl<'a> Merged<'a> {
    pub(super) fn image_reference(&self) -> Option<&str> {
        self.image.as_deref()
    }

    pub(super) fn merge(&mut self, layer: Self) {
        self.seen_service |= layer.seen_service;
        self.environment.extend(layer.environment);
        self.command = layer.command.or(self.command.take());
        self.entrypoint = layer.entrypoint.or(self.entrypoint.take());
        self.image = layer.image.or(self.image.take());
        self.has_mounts |= layer.has_mounts;
        self.build = match (self.build, layer.build) {
            (Some(_), Some(_)) => Some(false),
            (existing, incoming) => incoming.or(existing),
        };
        self.blockers.extend(layer.blockers);
    }

    pub(super) fn layers(
        self,
        launch: &Launch<'_>,
        blockers: &mut BTreeSet<Blocker>,
    ) -> (Layer<'a>, Layer<'a>) {
        let image = launch.image.as_ref().filter(|image| {
            !image.reference.is_empty()
                && Some(image.reference) == self.image.as_deref()
                && (!image.requires_root_dockerfile || self.build == Some(true))
        });
        blockers.extend(self.blockers);
        if !self.seen_service {
            blockers.insert(Blocker::MissingService);
        }
        if image.is_none() {
            blockers.insert(Blocker::ImageDefaults);
        }
        if self.build.is_some() && image.is_none() {
            blockers.insert(Blocker::Build);
        }
        if self.has_mounts && matches!(launch.mounts, Presence::Unobserved) {
            blockers.insert(Blocker::Mounts);
        }

        let explicit = self.entrypoint.is_some();
        let app_entrypoint = self.entrypoint.as_deref().map_or_else(
            || image.is_some_and(|image| image.dotnet_entrypoint),
            |words| matches!(words, [program, assembly, ..] if program.value == "dotnet" && assembly.value == launch.application),
        );
        let has_command =
            self.command.is_some() || explicit || image.is_some_and(|image| image.empty_command);
        let args = if app_entrypoint && has_command {
            let mut argv = self
                .entrypoint
                .unwrap_or_default()
                .into_iter()
                .skip(2)
                .collect::<Vec<_>>();
            argv.extend(self.command.unwrap_or_default());
            args_layer(&argv)
        } else {
            unknown_layer(Blocker::Arguments)
        };
        let env = environment_layer(self.environment, blockers);
        (args, env)
    }
}

fn environment_layer<'a>(variables: Variables<'a>, blockers: &mut BTreeSet<Blocker>) -> Layer<'a> {
    let mut result = Layer::default();
    let mut seen = BTreeSet::new();
    for (key, variable) in variables {
        let key = key.replace("__", ":").to_ascii_lowercase();
        if !seen.insert(key.clone()) {
            blockers.insert(Blocker::DuplicateKey);
            if key.eq_ignore_ascii_case(KEY) {
                result.setting = Evidence::Unknown(Blocker::DuplicateKey);
            } else {
                result.selector = Evidence::Unknown(Blocker::DuplicateKey);
            }
            continue;
        }
        match variable.value {
            Ok(value) => result.set(&key, &value, Provider::Environment, variable.at),
            Err(blocker) => {
                blockers.insert(blocker);
                if key.eq_ignore_ascii_case(KEY) {
                    result.setting = Evidence::Unknown(blocker);
                } else {
                    result.selector = Evidence::Unknown(blocker);
                }
            }
        }
    }
    result
}

fn args_layer<'a>(mut words: &[Atom<'a>]) -> Layer<'a> {
    let mut found = Layer::default();
    let mut seen = BTreeSet::new();
    while let Some((arg, rest)) = words.split_first() {
        let text = arg.value.as_str();
        let switch = text.strip_prefix("--").or_else(|| text.strip_prefix('/'));
        let (key, value) = if let Some((key, value)) = switch.unwrap_or(text).split_once('=') {
            words = rest;
            (key, value)
        } else if let Some(key) = switch
            && let Some((value, rest)) = rest.split_first()
            && !value.value.starts_with("--")
        {
            words = rest;
            (key, value.value.as_str())
        } else {
            return unknown_layer(Blocker::Arguments);
        };
        if key.is_empty() || key.starts_with('-') {
            return unknown_layer(Blocker::Arguments);
        }
        if relevant(key) {
            if !seen.insert(key.to_ascii_lowercase()) {
                return unknown_layer(Blocker::DuplicateKey);
            }
            found.set(key, value, Provider::Arguments, arg.at);
        } else if ["environment", "applicationName", "contentRoot"]
            .iter()
            .any(|name| key.eq_ignore_ascii_case(name))
        {
            return unknown_layer(Blocker::Arguments);
        }
    }
    found
}
