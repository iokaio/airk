// SPDX-License-Identifier: Apache-2.0
//! Bearing N33. Resolve release evidence without recommending a decision.

use super::{
    Observation, Path, SessionKey, Sessions, Ticket, framed_digest,
    recognizers::{Comparison, ReceiptEvidence, normalized, read_anchor, read_receipt},
    store::{self, Error, Id, Migration, Ref, Store},
};
use airk_core::agent_assist::{
    history_receipt_selector, readiness_version, secret_marker, valid_history_ref,
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    sync::atomic::AtomicBool,
};
use tokio::time::Instant;

const MAX_OBSERVED_DOCUMENTS: usize = 4;
const MAX_GATES: usize = 32;
const MAX_UNKNOWN_IDS: usize = 8;
const MAX_RECEIPTS: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Request {
    pub(super) candidate: String,
    pub(super) rollback: Option<String>,
}

impl Request {
    pub(super) fn still_requested(
        &self,
        sessions: &Sessions,
        key: &SessionKey,
        root: &str,
    ) -> bool {
        sessions.release_readiness(key, root)
            == Some((self.candidate.as_str(), self.rollback.as_deref()))
    }
}

pub(super) fn request_for(
    enabled: bool,
    sessions: &Sessions,
    key: &SessionKey,
    root: &str,
    ticket: &Ticket,
) -> Option<Request> {
    if !enabled || sessions.ticket(key).as_ref() != Some(ticket) {
        return None;
    }
    let (candidate, rollback) = sessions.release_readiness(key, root)?;
    Some(Request {
        candidate: candidate.to_owned(),
        rollback: rollback.map(str::to_owned),
    })
}

pub(super) fn eligible(path: &str) -> bool {
    !path.starts_with("refs/") && valid_history_ref(path)
}

#[derive(Deserialize)]
struct Gate {
    #[serde(alias = "gate_id", alias = "name", alias = "key")]
    id: String,
    required: Option<bool>,
    #[serde(alias = "state")]
    status: Option<String>,
    receipt: Option<String>,
}

fn json_gates(store: &Store<'_>, live: &str) -> Result<Vec<Gate>, Error> {
    use serde_json::Value;
    let value: Value = serde_json::from_str(live).map_err(|_| Error::Corrupt)?;
    let mut catalog = None;
    let mut inspect = |entries: Vec<Value>| {
        store.tick()?;
        if entries.is_empty()
            || !entries.iter().all(|entry| {
                entry.as_object().is_some_and(|entry| {
                    ["id", "gate_id", "name", "key"]
                        .iter()
                        .any(|key| entry.contains_key(*key))
                        && ["required", "status", "state"]
                            .iter()
                            .any(|key| entry.contains_key(*key))
                })
            })
        {
            return Ok(());
        }
        if catalog.is_some() {
            return Err(Error::AmbiguousRef);
        }
        if entries.len() > MAX_GATES {
            return Err(Error::Limit);
        }
        let gates = serde_json::from_value(Value::Array(entries)).map_err(|_| Error::Corrupt)?;
        catalog = Some(validate_gates(gates)?);
        Ok(())
    };
    match value {
        Value::Array(entries) => inspect(entries)?,
        Value::Object(fields) => {
            for value in fields.into_values() {
                store.tick()?;
                if let Value::Array(entries) = value {
                    inspect(entries)?;
                }
            }
        }
        _ => return Err(Error::IncompleteHistory),
    }
    catalog.ok_or(Error::IncompleteHistory)
}

fn status_marker(text: &str) -> bool {
    let text = text.trim();
    (1..=48).contains(&text.len()) && !text.chars().any(char::is_control)
}

fn gate_id(id: &str) -> bool {
    (1..=48).contains(&id.len())
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        && !secret_marker(id)
}

fn validate_gates(gates: Vec<Gate>) -> Result<Vec<Gate>, Error> {
    if gates.len() > MAX_GATES {
        return Err(Error::Limit);
    }
    let mut seen = BTreeSet::new();
    if gates.is_empty()
        || gates.iter().any(|gate| {
            !gate_id(&gate.id)
                || (gate.required.is_none() && gate.status.is_none())
                || gate
                    .status
                    .as_deref()
                    .is_some_and(|status| !status_marker(status))
                || !seen.insert(gate.id.as_str())
                || gate
                    .receipt
                    .as_deref()
                    .is_some_and(|name| history_receipt_selector(name).is_none())
        })
    {
        return Err(Error::IncompleteHistory);
    }
    Ok(gates)
}

fn markdown_lines<'a>(store: &Store<'_>, input: &'a str) -> Result<Vec<(usize, &'a str)>, Error> {
    let mut fence = None;
    let mut lines = Vec::new();
    for (index, line) in input.lines().enumerate() {
        store.tick()?;
        if index >= 16_384 {
            return Err(Error::Limit);
        }
        if line.starts_with("    ") || line.starts_with('\t') {
            continue;
        }
        let line = line.trim();
        if let Some(mark @ (b'\x60' | b'~')) = line.as_bytes().first().copied() {
            let width = line.bytes().take_while(|byte| *byte == mark).count();
            if width >= 3 {
                match fence {
                    None => fence = Some((mark, width)),
                    Some((opening, count))
                        if mark == opening && width >= count && line[width..].trim().is_empty() =>
                    {
                        fence = None
                    }
                    _ => {}
                }
                continue;
            }
        }
        if fence.is_none() {
            lines.push((index + 1, line));
        }
    }
    Ok(lines)
}

fn table_cells(line: &str) -> Option<Vec<&str>> {
    if !line.contains('|') {
        return None;
    }
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = line.strip_suffix('|').unwrap_or(line);
    Some(line.split('|').map(str::trim).collect())
}

fn inline_value(value: &str) -> &str {
    value
        .strip_prefix('\x60')
        .and_then(|value| value.strip_suffix('\x60'))
        .unwrap_or(value)
}

fn column(header: &[&str], names: &[&str]) -> Result<Option<usize>, Error> {
    let mut matches = header.iter().enumerate().filter_map(|(index, value)| {
        names
            .iter()
            .any(|name| value.eq_ignore_ascii_case(name))
            .then_some(index)
    });
    let first = matches.next();
    if matches.next().is_some() {
        return Err(Error::AmbiguousRef);
    }
    Ok(first)
}

fn markdown_gates(store: &Store<'_>, lines: &[(usize, &str)]) -> Result<Option<Vec<Gate>>, Error> {
    let mut catalog = None;
    for (index, &(_, line)) in lines.iter().enumerate() {
        store.tick()?;
        let Some(header) = table_cells(line) else {
            continue;
        };
        let Some(divider) = lines.get(index + 1).and_then(|(_, line)| table_cells(line)) else {
            continue;
        };
        if !divider.iter().all(|cell| {
            let dashes = cell.trim_matches(':');
            dashes.len() >= 3 && dashes.bytes().all(|byte| byte == b'-')
        }) {
            continue;
        }
        let Some(id) = column(&header, &["id", "gate id", "gate_id", "name", "key"])? else {
            continue;
        };
        let required = column(&header, &["required"])?;
        let status = column(&header, &["status", "state"])?;
        if required.is_none() && status.is_none() {
            continue;
        }
        let receipt = column(&header, &["receipt"])?;
        if catalog.is_some() {
            return Err(Error::AmbiguousRef);
        }
        if divider.len() != header.len() {
            return Err(Error::Corrupt);
        }
        let mut gates = Vec::new();
        for &(_, row) in &lines[index + 2..] {
            let Some(row) = table_cells(row) else { break };
            if gates.len() >= MAX_GATES {
                return Err(Error::Limit);
            }
            if row.len() != header.len() {
                return Err(Error::Corrupt);
            }
            let required = required
                .map(|column| match row[column].to_ascii_lowercase().as_str() {
                    "true" | "yes" => Ok(Some(true)),
                    "false" | "no" => Ok(Some(false)),
                    "" | "-" => Ok(None),
                    _ => Err(Error::Corrupt),
                })
                .transpose()?
                .flatten();
            let field = |column: Option<usize>| {
                column
                    .map(|column| inline_value(row[column]))
                    .filter(|name| !matches!(*name, "" | "-"))
                    .map(str::to_owned)
            };
            gates.push(Gate {
                id: inline_value(row[id]).to_owned(),
                required,
                status: field(status),
                receipt: field(receipt),
            });
        }
        catalog = Some(validate_gates(gates)?);
    }
    Ok(catalog)
}

struct Document {
    gates: Option<Vec<Gate>>,
    owners: Vec<(usize, String)>,
}

fn owner_handle(handle: &str) -> bool {
    let Some(handle) = handle.strip_prefix('@') else {
        return false;
    };
    (1..=64).contains(&handle.len())
        && !secret_marker(handle)
        && handle.split('/').count() <= 2
        && handle.split('/').all(|part| {
            part.as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

fn document(store: &Store<'_>, live: &str) -> Result<Document, Error> {
    if live.trim_start().starts_with(['[', '{']) {
        return Ok(Document {
            gates: Some(json_gates(store, live)?),
            owners: Vec::new(),
        });
    }
    let lines = markdown_lines(store, live)?;
    let mut owners = Vec::new();
    let mut eligible = false;
    for &(line, content) in &lines {
        store.tick()?;
        if let Some(heading) = content.strip_prefix('#') {
            let heading = heading.trim_start_matches('#').trim().to_ascii_lowercase();
            eligible |= heading.contains("release checklist")
                || matches!(
                    heading.as_str(),
                    "migrations" | "schema migrations" | "rollback plan"
                );
        }
        let content = content.strip_prefix("- ").unwrap_or(content);
        if let Some((label, owner)) = content.split_once(':')
            && label.eq_ignore_ascii_case("release owner")
            && owner_handle(inline_value(owner.trim()))
        {
            owners.push((line, inline_value(owner.trim()).to_owned()));
        }
    }
    let gates = markdown_gates(store, &lines)?;
    if !eligible && gates.is_none() {
        return Err(Error::IncompleteHistory);
    }
    Ok(Document { gates, owners })
}

fn tag_for(
    store: &mut Store<'_>,
    selector: &str,
    tags: &BTreeMap<String, Id>,
) -> Result<Option<Ref>, Error> {
    let name = if let Some(exact) = selector.strip_prefix("tag=") {
        tags.contains_key(exact).then_some(exact)
    } else {
        let version = selector
            .strip_prefix("version=")
            .ok_or(Error::Unsupported)?;
        let mut matches = tags
            .keys()
            .filter(|tag| readiness_version(tag) == Some(version));
        let first = matches.next();
        if matches.next().is_some() {
            return Err(Error::AmbiguousRef);
        }
        first.map(String::as_str)
    };
    name.map(|name| store.release_tag(name, tags)).transpose()
}

fn component_version(data: &[u8]) -> Result<Option<String>, Error> {
    let utf8 = std::str::from_utf8(data).map_err(|_| Error::Corrupt)?;
    let parsed: toml::Table = toml::from_str(utf8).map_err(|_| Error::Corrupt)?;
    Ok(parsed
        .get("package")
        .and_then(|package| package.get("version"))
        .and_then(toml::Value::as_str)
        .or_else(|| {
            parsed
                .get("workspace")?
                .get("package")?
                .get("version")?
                .as_str()
        })
        .map(str::to_owned))
}

fn release_scope(
    store: &mut Store<'_>,
    commit: Id,
    path: &str,
    version: Option<&str>,
) -> Result<String, Error> {
    let mut directory = path.rsplit_once('/').map_or("", |(directory, _)| directory);
    loop {
        let path = if directory.is_empty() {
            "Cargo.toml".into()
        } else {
            format!("{directory}/Cargo.toml")
        };
        if let Some(blob) = store.handoff_blob(commit, &path)? {
            if version.is_none() {
                return Ok(directory.to_owned());
            }
            if let Some(declared) = component_version(&blob)? {
                return (Some(declared.as_str()) == version)
                    .then(|| directory.to_owned())
                    .ok_or(Error::IncompleteHistory);
            }
        }
        if directory.is_empty() {
            return if version.is_none() {
                Ok(String::new())
            } else {
                Err(Error::IncompleteHistory)
            };
        }
        directory = directory.rsplit_once('/').map_or("", |(parent, _)| parent);
    }
}

fn receipts(
    store: &mut Store<'_>,
    gates: Option<&[Gate]>,
    head: &str,
) -> Result<BTreeMap<String, ReceiptEvidence>, Error> {
    let mut evidence = BTreeMap::new();
    for name in gates
        .into_iter()
        .flatten()
        .filter_map(|gate| gate.receipt.as_deref())
    {
        if evidence.contains_key(name) {
            continue;
        }
        if evidence.len() >= MAX_RECEIPTS {
            return Err(Error::Limit);
        }
        store.tick()?;
        evidence.insert(name.to_owned(), read_receipt(store, name, head));
    }
    Ok(evidence)
}

fn render_gates(
    text: &mut String,
    path: &str,
    at: u32,
    catalog: Option<&[Gate]>,
    receipts: &BTreeMap<String, ReceiptEvidence>,
) {
    let Some(gates) = catalog else {
        let _ = write!(text, "\nGate catalog not observed at {path}:{at}.");
        return;
    };
    let mut matching = 0;
    let mut different = 0;
    let mut unknown = Vec::new();
    for gate in gates {
        let comparison = gate
            .receipt
            .as_ref()
            .and_then(|name| receipts.get(name))
            .map_or(Comparison::Unknown, |evidence| evidence.comparison);
        match comparison {
            Comparison::Same => matching += 1,
            Comparison::Different => different += 1,
            Comparison::Unknown => unknown.push(gate.id.as_str()),
        }
    }
    let required = gates
        .iter()
        .filter(|gate| gate.required == Some(true))
        .count();
    let unspecified = gates.iter().filter(|gate| gate.required.is_none()).count();
    let _ = write!(
        text,
        "\nGates at {path}:{at}: {} declared, {required} required. Receipt source: {matching} same, {different} different, {} unknown.",
        gates.len(),
        unknown.len()
    );
    if unspecified > 0 {
        let _ = write!(text, " Required flag unspecified for {unspecified}.");
    }
    if !unknown.is_empty() {
        let count = unknown.len();
        unknown.truncate(MAX_UNKNOWN_IDS);
        let _ = write!(text, "\nUnknown gates: {}.", unknown.join(", "));
        if count > unknown.len() {
            let _ = write!(text, " {} more unknown.", count - unknown.len());
        }
    }
}

fn render_migrations(text: &mut String, migrations: &[Migration], scope: &str) {
    let where_at = if scope.is_empty() { "." } else { scope };
    let _ = write!(
        text,
        "\nMigrations in {where_at}: {} added.",
        migrations.len()
    );
    let mut unpaired: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for migration in migrations.iter().filter(|migration| !migration.has_reverse) {
        if let Some((dir, name)) = migration.path.rsplit_once('/') {
            unpaired.entry(dir).or_default().push(name);
        }
    }
    if !unpaired.is_empty() {
        text.push_str("\nIrreversible by file evidence (no paired down or revert filename):");
        for (directory, names) in unpaired {
            let _ = write!(text, "\n- {directory}/ {}", names.join(", "));
        }
    }
}

fn owner(
    store: &mut Store<'_>,
    head: Id,
    source: &str,
    declared: &[(usize, String)],
) -> Result<Option<String>, Error> {
    let code = store.codeowners_blob(head)?;
    let mut matches = Vec::new();
    if let Some((path, bytes)) = &code {
        let body = std::str::from_utf8(bytes).map_err(|_| Error::Corrupt)?;
        let entries: Vec<_> = body
            .lines()
            .enumerate()
            .filter(|(_, line)| {
                let line = line.trim();
                !line.is_empty() && !line.starts_with('#')
            })
            .collect();
        if let [(line, rule)] = entries.as_slice()
            && let ["*", handle] = rule.split_whitespace().collect::<Vec<_>>().as_slice()
            && owner_handle(handle)
        {
            matches.push(format!(
                "Code owner {handle} at {path}:{} (release authority unverified).",
                line + 1
            ));
        }
    }
    for (line, handle) in declared {
        matches.push(format!(
            "Declared release owner {handle} at {source}:{line}."
        ));
    }
    Ok(if matches.len() == 1 {
        matches.pop()
    } else {
        None
    })
}

pub(super) struct Fact {
    head: Id,
    pub(super) text: String,
}

impl Fact {
    pub(super) fn id(&self, index: &str, root: &str) -> String {
        format!(
            "n33:{}",
            framed_digest(
                b"airk.bearing.n33/1",
                &[
                    index.as_bytes(),
                    root.as_bytes(),
                    &self.head,
                    self.text.as_bytes()
                ]
            )
        )
    }
}

pub(super) fn prepare(
    root: &Path,
    request: &Request,
    observed: &[Observation],
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<Fact, Error> {
    let mut store = Store::open(root, cancel, deadline)?;
    let mut failure = Error::IncompleteHistory;
    for anchor in observed
        .iter()
        .filter(|item| eligible(&item.path))
        .take(MAX_OBSERVED_DOCUMENTS)
    {
        store.tick()?;
        match prepare_at(&mut store, root, request, anchor) {
            Ok(fact) => return Ok(fact),
            Err(error @ (Error::Late | Error::Limit)) => return Err(error),
            Err(error) => failure = error,
        }
    }
    Err(failure)
}

fn prepare_at(
    store: &mut Store<'_>,
    root: &Path,
    request: &Request,
    anchor: &Observation,
) -> Result<Fact, Error> {
    let live = read_anchor(store, anchor).ok_or(Error::IncompleteHistory)?;
    let document = document(store, &live)?;
    let tags = store.tags()?;
    let resolved = tag_for(store, &request.candidate, &tags)?;
    let checkout = if resolved.is_none() {
        Some(store.resolve("HEAD")?)
    } else {
        None
    };
    let candidate = resolved
        .as_ref()
        .or(checkout.as_ref())
        .ok_or(Error::MissingRef)?;
    let required_version = if resolved.is_none() {
        Some(
            request
                .candidate
                .strip_prefix("version=")
                .ok_or(Error::MissingRef)?,
        )
    } else {
        None
    };
    let scope = release_scope(store, candidate.commit, &anchor.path, required_version)?;
    if store
        .observed_blob(candidate.commit, &anchor.path)?
        .and_then(|blob| normalized(&blob))
        .as_ref()
        != Some(&live)
    {
        return Err(Error::IncompleteHistory);
    }

    let latest =
        store.previous_tag_matching(candidate, &tags, |tag| readiness_version(tag).is_some())?;
    let commits = store.range(&latest, candidate)?.commits.len();
    let migrations = store.added_migrations(latest.commit, candidate.commit, &scope)?;
    let head = store::hex(candidate.commit);
    let receipt_evidence = receipts(store, document.gates.as_deref(), &head)?;
    let owner = owner(store, candidate.commit, &anchor.path, &document.owners)?;
    let mut text = match required_version {
        Some(version) => format!("Candidate {version} not tagged. Source HEAD {head}."),
        None => format!("Candidate tag {} at {head}.", candidate.tag_name()),
    };
    let unit = if commits == 1 { "commit" } else { "commits" };
    let _ = write!(
        text,
        "\nLatest release tag {} at {}. Candidate is {commits} {unit} ahead.",
        latest.tag_name(),
        store::hex(latest.commit)
    );
    if let Some(requested) = &request.rollback {
        if let Some(rollback) = tag_for(store, requested, &tags)? {
            let _ = write!(
                text,
                "\nRollback target tag {} at {}.",
                rollback.tag_name(),
                store::hex(rollback.commit)
            );
        } else {
            text.push_str("\nNamed rollback target has no verified tag.");
        }
    }
    render_gates(
        &mut text,
        &anchor.path,
        anchor.first_line.ok_or(Error::IncompleteHistory)?,
        document.gates.as_deref(),
        &receipt_evidence,
    );
    render_migrations(&mut text, &migrations, &scope);
    if let Some(owner) = owner {
        text.push('\n');
        text.push_str(&owner);
    }
    text.push_str("\nAn older signed artifact does not establish this candidate's readiness.");

    if !store.same_root(root)?
        || store.tags()? != tags
        || read_anchor(store, anchor).as_ref() != Some(&live)
        || receipts(store, document.gates.as_deref(), &head)? != receipt_evidence
    {
        return Err(Error::IncompleteHistory);
    }
    if let Some(checkout) = &checkout
        && store.resolve("HEAD")? != *checkout
    {
        return Err(Error::IncompleteHistory);
    }
    store.tick()?;
    Ok(Fact {
        head: candidate.commit,
        text,
    })
}

#[cfg(test)]
mod tests;
