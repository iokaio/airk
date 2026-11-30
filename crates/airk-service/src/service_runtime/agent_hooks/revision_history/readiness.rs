// SPDX-License-Identifier: Apache-2.0
//! Bearing N33. Release and rollback evidence scoped to one committed component.

mod catalog;

use super::{
    RESOLUTION,
    recognizers::{Comparison, compare, compare_json, normalized},
    stable_version,
    store::{self, Error, Id, Migration, Ref, Store},
};
use crate::service_runtime::agent_hooks::{
    Context, HookReason, HookReply, Wording, admit_after_read,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits, Stop},
    evidence::{Evidence, ReadFailure, ReadLimits},
    render::{
        CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
    },
};
use airk_core::{
    agent_assist::{
        history_receipt_selector,
        hook::{Observation, line_sha256},
        readiness_version,
        session::{ReadinessRequest, SessionKey, Sessions, TaskId, TaskKind, TaskPayload, Ticket},
    },
    identity::framed_digest,
};
use catalog::{Document, Gate};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};
use tokio::time::Instant;

const MAX_OBSERVED_DOCUMENTS: usize = 4;
const MAX_UNKNOWN_IDS: usize = 8;
const MAX_RECEIPTS: usize = 4;
const SCAN_LIMITS: ScanLimits = ScanLimits {
    matches: 64 * 1024,
    bytes: 1024 * 1024,
};
const READ_LIMITS: ReadLimits = ReadLimits {
    files: MAX_OBSERVED_DOCUMENTS + MAX_RECEIPTS + 1,
    file_bytes: 128 * 1024,
    total_bytes: 512 * 1024,
};

fn checked<T>(item: Result<T, Stop>) -> Result<T, Error> {
    item.map_err(|error| {
        if error == Stop::Limit {
            Error::Limit
        } else {
            Error::Late
        }
    })
}

fn safe_value(text: &str) -> bool {
    render_token(TokenKind::Value, text).is_some()
}

fn request_for<'a>(
    enabled: bool,
    sessions: &'a Sessions,
    key: &SessionKey,
    root: &str,
    ticket: &Ticket,
) -> Option<(TaskId, &'a ReadinessRequest)> {
    if !enabled || sessions.ticket(key).as_ref() != Some(ticket) {
        return None;
    }
    let slot = sessions.task_slot(key, TaskKind::ReleaseReadiness, root)?;
    let TaskPayload::ReleaseReadiness(request) = slot.payload else {
        return None;
    };
    Some((slot.id, request))
}

pub(in crate::service_runtime::agent_hooks) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let (id, request, gate) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        let (id, request) = request_for(
            cx.s.fact_release_readiness,
            &hooks.sessions,
            cx.key,
            root,
            ticket,
        )?;
        (id, request.clone(), hooks.generated.clone())
    };
    if returned.is_empty() {
        return None;
    }
    let ordinary = || Some(Ok(HookReply::nothing(HookReason::NothingToAdd)));
    let deadline = deadline.min(Instant::now() + RESOLUTION + FALLBACK_RESERVE);
    let Ok(mut resolution) =
        Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE)
    else {
        return ordinary();
    };
    let cutoff = resolution.deadline();
    let root_path = PathBuf::from(root);
    let anchors = returned.to_vec();
    let wording = cx.wording;
    let Ok(Ok(fact)) = resolution
        .blocking(SCAN_LIMITS, move |scan| {
            prepare(&root_path, &request, &anchors, scan, cutoff, wording)
        })
        .await
    else {
        return ordinary();
    };
    let reply = admit_after_read(cx, &fact.id(index), fact.text, cutoff, |sessions| {
        sessions
            .task_slot(cx.key, TaskKind::ReleaseReadiness, root)
            .is_some_and(|slot| slot.id == id)
    });
    if reply.reason == HookReason::Late {
        ordinary()
    } else {
        Some(Ok(reply))
    }
}

fn live_text(
    evidence: &mut Evidence<'_>,
    scan: &ScanBudget<'_>,
    path: &str,
) -> Result<Option<String>, Error> {
    render_token(TokenKind::Path, path).ok_or(Error::IncompleteHistory)?;
    let text = evidence.load(path).map_err(|failure| match failure {
        ReadFailure::Limit | ReadFailure::PerFile => Error::Limit,
        ReadFailure::Stopped => Error::Late,
        ReadFailure::Unusable => Error::IncompleteHistory,
    })?;
    if let Some(text) = &text {
        checked(scan.charge_bytes(text.len()))?;
    }
    Ok(text)
}

fn observed_document<'a>(
    evidence: &mut Evidence<'_>,
    scan: &ScanBudget<'_>,
    observed: &'a [Observation],
) -> Result<(&'a Observation, String, Document), Error> {
    let mut distinct = BTreeSet::new();
    let mut selected = None;
    for item in scan.iter(observed) {
        let anchor = checked(item)?;
        if !anchor.valid()
            || anchor.line_sha256.is_empty()
            || !distinct.insert(anchor.path.as_str())
        {
            continue;
        }
        if distinct.len() > MAX_OBSERVED_DOCUMENTS {
            return Err(Error::Limit);
        }
        let text = live_text(evidence, scan, &anchor.path)?.ok_or(Error::IncompleteHistory)?;
        let first = anchor.first_line.ok_or(Error::IncompleteHistory)? as usize;
        let last = anchor.last_line.ok_or(Error::IncompleteHistory)? as usize;
        let mut hashes = anchor.line_sha256.iter();
        for line in scan.iter(text.split('\n').enumerate().take(last)) {
            let (offset, line) = checked(line)?;
            if offset + 1 >= first && hashes.next().is_none_or(|hash| line_sha256(line) != *hash) {
                return Err(Error::IncompleteHistory);
            }
        }
        if hashes.next().is_some() {
            return Err(Error::IncompleteHistory);
        }
        match catalog::document(&text, scan) {
            Ok(document) => {
                if selected.replace((anchor, text, document)).is_some() {
                    return Err(Error::AmbiguousRef);
                }
            }
            Err(Error::IncompleteHistory) => {}
            Err(error) => return Err(error),
        }
    }
    selected.ok_or(Error::IncompleteHistory)
}

fn tag_for(
    store: &mut Store<'_>,
    selector: &str,
    tags: &BTreeMap<String, Id>,
    scan: &ScanBudget<'_>,
) -> Result<Option<Ref>, Error> {
    if let Some(exact) = selector.strip_prefix("tag=") {
        return tags
            .contains_key(exact)
            .then(|| store.release_tag(exact, tags))
            .transpose();
    }
    let version = selector
        .strip_prefix("version=")
        .ok_or(Error::Unsupported)?;
    let mut selected = None;
    for name in scan.iter(tags.keys()) {
        let name = checked(name)?;
        if readiness_version(name) == Some(version) && selected.replace(name).is_some() {
            return Err(Error::AmbiguousRef);
        }
    }
    selected
        .map(|name| store.release_tag(name, tags))
        .transpose()
}

#[derive(PartialEq, Eq)]
struct Package {
    name: Option<String>,
    version: String,
}

struct Component {
    directory: String,
    manifest: String,
    package: Package,
}

fn package(data: &[u8]) -> Result<Option<Package>, Error> {
    let utf8 = std::str::from_utf8(data).map_err(|_| Error::Corrupt)?;
    let parsed: toml::Table = toml::from_str(utf8).map_err(|_| Error::Corrupt)?;
    let package = parsed
        .get("package")
        .or_else(|| parsed.get("workspace")?.get("package"));
    let Some(package) = package else {
        return Ok(None);
    };
    let Some(version) = package.get("version").and_then(toml::Value::as_str) else {
        return Ok(None);
    };
    Ok(Some(Package {
        name: package
            .get("name")
            .and_then(toml::Value::as_str)
            .map(str::to_owned),
        version: version.to_owned(),
    }))
}

fn component(store: &mut Store<'_>, commit: Id, path: &str) -> Result<Component, Error> {
    let mut directory = path.rsplit_once('/').map_or("", |(directory, _)| directory);
    for _ in 0..8 {
        let manifest = if directory.is_empty() {
            "Cargo.toml".to_owned()
        } else {
            format!("{directory}/Cargo.toml")
        };
        if let Some(blob) = store.handoff_blob(commit, &manifest)?
            && let Some(package) = package(&blob)?
        {
            return Ok(Component {
                directory: directory.to_owned(),
                manifest,
                package,
            });
        }
        if directory.is_empty() {
            return Err(Error::IncompleteHistory);
        }
        directory = directory.rsplit_once('/').map_or("", |(parent, _)| parent);
    }
    Err(Error::Limit)
}

fn package_at(
    store: &mut Store<'_>,
    tag: &Ref,
    component: &Component,
) -> Result<Option<Package>, Error> {
    store
        .handoff_blob(tag.commit, &component.manifest)?
        .map(|bytes| package(&bytes))
        .transpose()
        .map(Option::flatten)
}

fn baseline(
    store: &mut Store<'_>,
    candidate: &Ref,
    component: &Component,
    tags: &BTreeMap<String, Id>,
    scan: &ScanBudget<'_>,
) -> Result<Ref, Error> {
    let current = stable_version(&component.package.version).ok_or(Error::IncompleteHistory)?;
    let mut eligible = BTreeMap::new();
    for item in scan.iter(tags) {
        let (name, raw) = checked(item)?;
        let Some(version) = readiness_version(name) else {
            continue;
        };
        if stable_version(version).is_none_or(|stable| stable >= current) {
            continue;
        }
        let tag = store.release_tag(name, tags)?;
        if package_at(store, &tag, component)?.is_some_and(|package| {
            package.name == component.package.name && package.version == version
        }) {
            eligible.insert(name.clone(), *raw);
        }
    }
    store.previous_tag_matching(candidate, &eligible, |_| true)
}

fn receipts(
    evidence: &mut Evidence<'_>,
    gates: Option<&[Gate]>,
    head: &str,
    scan: &ScanBudget<'_>,
) -> Result<BTreeMap<String, Comparison>, Error> {
    let mut receipts = BTreeMap::new();
    for item in scan.iter(
        gates
            .into_iter()
            .flatten()
            .filter_map(|gate| gate.receipt.as_deref()),
    ) {
        let name = checked(item)?;
        if receipts.contains_key(name) {
            continue;
        }
        if receipts.len() >= MAX_RECEIPTS {
            return Err(Error::Limit);
        }
        let (path, line) = history_receipt_selector(name).ok_or(Error::IncompleteHistory)?;
        let mut status = Comparison::Unknown;
        if let Some(text) = live_text(evidence, scan, path)? {
            if path.ends_with(".json") {
                status = compare_json(&text, head).unwrap_or(Comparison::Unknown);
            } else if let Some(line) = line {
                let lines = catalog::visible_lines(&text, scan)?;
                for pair in scan.iter(lines.windows(2)) {
                    let [label, value] = checked(pair)? else {
                        continue;
                    };
                    if value.0 == u64::from(line)
                        && label.0 + 1 == value.0
                        && ["Built from:", "Source commit:", "Tested commit:"]
                            .iter()
                            .any(|word| label.1.eq_ignore_ascii_case(word))
                        && let Some(oid) = value
                            .1
                            .strip_prefix('\x60')
                            .and_then(|token| token.strip_suffix('\x60'))
                    {
                        status = compare(oid, false, head);
                    }
                }
            }
        }
        receipts.insert(name.to_owned(), status);
    }
    Ok(receipts)
}

fn owner_handle(handle: &str) -> Option<&str> {
    let handle = handle.strip_prefix('@')?;
    ((1..=64).contains(&handle.len())
        && safe_value(handle)
        && handle.split('/').count() <= 2
        && handle.split('/').all(|part| {
            part.as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        }))
    .then_some(handle)
}

struct Owner {
    handle: String,
    path: String,
    line: u64,
    declared: bool,
}

fn owner(
    store: &mut Store<'_>,
    evidence: &mut Evidence<'_>,
    scan: &ScanBudget<'_>,
    head: Id,
    path: &str,
    declared: &[(u64, String)],
) -> Result<Option<Owner>, Error> {
    let declared = match declared {
        [] => None,
        [(line, handle)] => Some(Owner {
            handle: handle.clone(),
            path: path.to_owned(),
            line: *line,
            declared: true,
        }),
        _ => return Ok(None),
    };
    let Some((path, bytes)) = store.codeowners_blob(head)? else {
        return Ok(declared);
    };
    let Some(live) = live_text(evidence, scan, path)? else {
        return Ok(None);
    };
    if normalized(&bytes).as_deref() != Some(&live.replace("\r\n", "\n")) {
        return Ok(None);
    }
    let mut found = None;
    for item in scan.iter(live.lines().enumerate()) {
        let (line, raw) = checked(item)?;
        let rule = raw.trim();
        if rule.is_empty() || rule.starts_with('#') {
            continue;
        }
        let mut fields = rule.split_ascii_whitespace();
        let (Some("*"), Some(handle), None) = (fields.next(), fields.next(), fields.next()) else {
            return Ok(declared);
        };
        let Some(handle) = owner_handle(handle) else {
            return Ok(declared);
        };
        if found.replace((line, handle)).is_some() {
            return Ok(None);
        }
    }
    Ok(match (declared, found) {
        (Some(declared), None) => Some(declared),
        (None, Some((line, handle))) => Some(Owner {
            handle: handle.to_owned(),
            path: path.to_owned(),
            line: line as u64 + 1,
            declared: false,
        }),
        _ => None,
    })
}

fn value(text: &mut FactText, input: &str) -> Option<()> {
    text.push(&render_token(TokenKind::Value, input)?)
}

fn count(text: &mut FactText, input: usize) -> Option<()> {
    value(text, &input.to_string())
}

fn commit(text: &mut FactText, store: &Store<'_>, id: Id) -> Option<()> {
    let hex = store::hex(id);
    text.push(&render_token(
        TokenKind::GitCommit(store.commit_proof(id)?),
        &hex,
    )?)
}

fn citation(text: &mut FactText, path: &str, line: u64, style: CitationStyle) -> Option<()> {
    text.push(&render_citation(
        path,
        Some(LineAnchor {
            first: line,
            through: None,
            outside: false,
        }),
        style,
    )?)
}

fn render_gates(
    text: &mut FactText,
    anchor: &Observation,
    style: CitationStyle,
    gates: Option<&[Gate]>,
    receipts: &BTreeMap<String, Comparison>,
    scan: &ScanBudget<'_>,
) -> Option<()> {
    let line = u64::from(anchor.first_line?);
    let Some(gates) = gates else {
        text.literal("\nGate catalog not observed at ")?;
        citation(text, &anchor.path, line, style)?;
        return text.literal(".");
    };
    let mut matching = 0;
    let mut different = 0;
    let mut required = 0;
    let mut unspecified = 0;
    let mut unknown = Vec::new();
    for gate in scan.iter(gates) {
        let gate = gate.ok()?;
        required += usize::from(gate.required == Some(true));
        unspecified += usize::from(gate.required.is_none());
        match gate
            .receipt
            .as_ref()
            .and_then(|name| receipts.get(name))
            .copied()
            .unwrap_or(Comparison::Unknown)
        {
            Comparison::Same => matching += 1,
            Comparison::Different => different += 1,
            Comparison::Unknown => unknown.push(gate.id.as_str()),
        }
    }
    text.literal("\nGates at ")?;
    citation(text, &anchor.path, line, style)?;
    text.literal(": ")?;
    count(text, gates.len())?;
    text.literal(" declared, ")?;
    count(text, required)?;
    text.literal(" required. Receipt source: ")?;
    count(text, matching)?;
    text.literal(" same, ")?;
    count(text, different)?;
    text.literal(" different, ")?;
    count(text, unknown.len())?;
    text.literal(" unknown.")?;
    if unspecified != 0 {
        text.literal(" Required flag unspecified for ")?;
        count(text, unspecified)?;
        text.literal(".")?;
    }
    if !unknown.is_empty() {
        text.literal("\nUnknown gates: ")?;
        for item in scan.iter(unknown.iter().take(MAX_UNKNOWN_IDS).enumerate()) {
            let (index, id) = item.ok()?;
            if index != 0 {
                text.literal(", ")?;
            }
            value(text, id)?;
        }
        text.literal(".")?;
        if unknown.len() > MAX_UNKNOWN_IDS {
            text.literal(" ")?;
            count(text, unknown.len() - MAX_UNKNOWN_IDS)?;
            text.literal(" more unknown.")?;
        }
    }
    Some(())
}

fn render_migrations(
    text: &mut FactText,
    migrations: &[Migration],
    scan: &ScanBudget<'_>,
) -> Option<()> {
    let mut ordinals = BTreeSet::new();
    let mut unpaired = Vec::new();
    for item in scan.iter(migrations) {
        let migration = item.ok()?;
        render_token(TokenKind::Path, &migration.path)?;
        let basename = migration.path.rsplit('/').next()?;
        let (ordinal, _) = basename.split_once(['_', '-'])?;
        if ordinal.is_empty()
            || !ordinal.bytes().all(|byte| byte.is_ascii_digit())
            || !ordinals.insert(ordinal)
        {
            return None;
        }
        if !migration.has_reverse {
            unpaired.push(ordinal);
        }
    }
    text.literal("\nCommitted ordinal SQL migrations: ")?;
    count(text, migrations.len())?;
    text.literal(" added.")?;
    if !unpaired.is_empty() {
        text.literal("\nNo paired down or revert filename for migration ordinals: ")?;
        for item in scan.iter(unpaired.iter().enumerate()) {
            let (index, ordinal) = item.ok()?;
            if index != 0 {
                text.literal(", ")?;
            }
            value(text, ordinal)?;
        }
        text.literal(".")?;
    }
    Some(())
}

fn render_owner(text: &mut FactText, owner: Owner, style: CitationStyle) -> Option<()> {
    text.literal(if owner.declared {
        "\nDeclared release owner @"
    } else {
        "\nCode owner @"
    })?;
    value(text, &owner.handle)?;
    text.literal(" at ")?;
    citation(text, &owner.path, owner.line, style)?;
    text.literal(if owner.declared {
        "."
    } else {
        " (release authority unverified)."
    })
}

struct Fact {
    head: Id,
    text: VerifiedFact,
}

impl Fact {
    fn id(&self, index: &str) -> String {
        format!(
            "n33:{}",
            framed_digest(
                b"airk.bearing.n33/1",
                &[
                    index.as_bytes(),
                    self.text.root().as_os_str().as_encoded_bytes(),
                    &self.head,
                    self.text.text().as_bytes()
                ],
            )
        )
    }
}

struct Candidate<'a> {
    head: &'a Ref,
    untagged: Option<&'a str>,
    latest: &'a Ref,
    distance: usize,
    rollback: Option<Option<Ref>>,
}

fn render_candidate(
    text: &mut FactText,
    store: &Store<'_>,
    candidate: Candidate<'_>,
) -> Option<()> {
    if let Some(version) = candidate.untagged {
        text.literal("Candidate ")?;
        value(text, version)?;
        text.literal(" not tagged. Source HEAD ")?;
    } else {
        text.literal("Candidate tag ")?;
        value(text, candidate.head.tag_name())?;
        text.literal(" at ")?;
    }
    commit(text, store, candidate.head.commit)?;
    text.literal(".\nLatest release tag ")?;
    value(text, candidate.latest.tag_name())?;
    text.literal(" at ")?;
    commit(text, store, candidate.latest.commit)?;
    text.literal(". Candidate is ")?;
    count(text, candidate.distance)?;
    text.literal(if candidate.distance == 1 {
        " commit ahead."
    } else {
        " commits ahead."
    })?;
    if let Some(rollback) = candidate.rollback {
        if let Some(rollback) = rollback {
            text.literal("\nRollback target tag ")?;
            value(text, rollback.tag_name())?;
            text.literal(" at ")?;
            commit(text, store, rollback.commit)?;
            text.literal(".")?;
        } else {
            text.literal("\nNamed rollback target has no verified tag for this component.")?;
        }
    }
    text.literal("\nCandidate and migration counts describe committed revisions. Uncommitted and untracked changes are outside the assessment.")
}

fn prepare(
    root: &Path,
    request: &ReadinessRequest,
    observed: &[Observation],
    scan: &ScanBudget<'_>,
    deadline: Instant,
    wording: Wording,
) -> Result<Fact, Error> {
    let token = scan.token();
    let mut evidence =
        Evidence::open(root, token, READ_LIMITS).map_err(|_| Error::IncompleteHistory)?;
    let (anchor, live, document) = observed_document(&mut evidence, scan, observed)?;
    let mut store = Store::open_verified(root, token.flag(), deadline)?;
    let tags = store.tags()?;
    let mut folded = BTreeSet::new();
    for tag in scan.iter(tags.keys()) {
        if !folded.insert(checked(tag)?.to_ascii_lowercase()) {
            return Err(Error::AmbiguousRef);
        }
    }
    let resolved = tag_for(&mut store, &request.candidate, &tags, scan)?;
    let version = request.candidate.strip_prefix("version=");
    let (head, untagged) = match &resolved {
        Some(tag) => (tag.clone(), None),
        None => (
            store.resolve("HEAD")?,
            Some(version.ok_or(Error::MissingRef)?),
        ),
    };
    let component = component(&mut store, head.commit, &anchor.path)?;
    if version
        .or_else(|| readiness_version(head.tag_name()))
        .is_some_and(|version| version != component.package.version)
    {
        return Err(Error::IncompleteHistory);
    }
    render_token(TokenKind::Path, &component.manifest).ok_or(Error::IncompleteHistory)?;
    let committed = store
        .observed_blob(head.commit, &anchor.path)?
        .ok_or(Error::IncompleteHistory)?;
    checked(scan.charge_bytes(committed.len()))?;
    if normalized(&committed).as_deref() != Some(&live.replace("\r\n", "\n")) {
        return Err(Error::IncompleteHistory);
    }
    let latest = baseline(&mut store, &head, &component, &tags, scan)?;
    let distance = store.range(&latest, &head)?.commits.len();
    let migrations = store.added_migrations(latest.commit, head.commit, &component.directory)?;
    let rollback = request
        .rollback
        .as_deref()
        .map(|selector| {
            let Some(tag) = tag_for(&mut store, selector, &tags, scan)? else {
                return Ok(None);
            };
            let verified = package_at(&mut store, &tag, &component)?.is_some_and(|package| {
                package.name == component.package.name
                    && readiness_version(tag.tag_name())
                        .is_none_or(|version| package.version == version)
            });
            Ok(verified.then_some(tag))
        })
        .transpose()?;
    let receipts = receipts(
        &mut evidence,
        document.gates.as_deref(),
        &store::hex(head.commit),
        scan,
    )?;
    let owner = owner(
        &mut store,
        &mut evidence,
        scan,
        head.commit,
        &anchor.path,
        &document.owners,
    )?;
    let style = if wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Plain
    };
    let mut text = FactText::new(wording.max_bytes);
    let built = || -> Option<()> {
        render_candidate(
            &mut text,
            &store,
            Candidate {
                head: &head,
                untagged,
                latest: &latest,
                distance,
                rollback,
            },
        )?;
        render_gates(
            &mut text,
            anchor,
            style,
            document.gates.as_deref(),
            &receipts,
            scan,
        )?;
        render_migrations(&mut text, &migrations, scan)?;
        if let Some(owner) = owner {
            render_owner(&mut text, owner, style)?;
        }
        text.literal("\nAn older signed artifact does not establish this candidate's readiness.")
    };
    built().ok_or(Error::IncompleteHistory)?;
    if !store.same_root(root)?
        || store.tags()? != tags
        || (untagged.is_some() && store.resolve("HEAD")? != head)
    {
        return Err(Error::IncompleteHistory);
    }
    let text = text
        .finish(
            evidence
                .verify_cited(root)
                .ok_or(Error::IncompleteHistory)?,
        )
        .ok_or(Error::IncompleteHistory)?;
    checked(scan.charge_bytes(text.text().len()))?;
    Ok(Fact {
        head: head.commit,
        text,
    })
}

#[cfg(test)]
mod tests;
