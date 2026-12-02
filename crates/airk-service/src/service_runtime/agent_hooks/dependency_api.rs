// SPDX-License-Identifier: Apache-2.0
//! Bearing C4. Match a fingerprinted Rust read to one Cargo dependency edge.

mod manifests;
mod rust_uses;
#[cfg(test)]
mod tests;

use super::{
    Context, HookReason, HookReply, Wording, admit_after_read,
    behavior::syntax,
    budget::{FALLBACK_RESERVE, Resolution, ScanBudget, ScanLimits},
    contention::search_reply,
    evidence::{Evidence, ReadLimits},
    generated, read_within,
    render::{
        CitationStyle, FactText, LineAnchor, TokenKind, VerifiedFact, render_citation, render_token,
    },
};
use airk_core::{
    Hit,
    agent_assist::{
        hook::Observation,
        session::{TaskKind, TaskPayload},
    },
    identity::framed_digest,
};
use manifests::{Entry, LockFile, Manifest, Workspace, atom};
use serde_json::json;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
use tokio::time::Instant;

const MAX_LOCK_BYTES: usize = 256 * 1024;
const MAX_MANIFEST_BYTES: usize = 64 * 1024;
const MAX_ANCESTORS: usize = 8;
const MAX_USE_SITES: usize = 4;
const MAX_EXTRA_RUST: usize = 2;
const READ_LIMITS: ReadLimits = ReadLimits {
    files: 16,
    file_bytes: MAX_LOCK_BYTES as u64,
    total_bytes: 512 * 1024,
};
const SCAN_LIMITS: ScanLimits = ScanLimits {
    matches: 256 * 1024,
    bytes: 512 * 1024,
};

#[derive(Clone)]
struct Request<'a> {
    selector: &'a str,
    package: Option<&'a str>,
    file: Option<&'a str>,
}

fn safe_path(path: &str) -> bool {
    path.len() <= 240 && render_token(TokenKind::Path, path).is_some()
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn join(dir: &str, leaf: &str) -> String {
    if dir.is_empty() {
        leaf.to_owned()
    } else {
        format!("{dir}/{leaf}")
    }
}

fn inside<'a>(path: &'a str, root: &str) -> Option<&'a str> {
    if root.is_empty() {
        Some(path)
    } else {
        path.strip_prefix(root)?.strip_prefix('/')
    }
}

fn requested_path(path: &str, request: &Request<'_>) -> bool {
    path.ends_with(".rs")
        && safe_path(path)
        && request.file.is_none_or(|selected| {
            path == selected
                || path
                    .strip_suffix(selected)
                    .is_some_and(|prefix| prefix.ends_with('/'))
        })
}

fn eligible(enabled: bool, returned: &[Observation]) -> bool {
    enabled
        && returned
            .iter()
            .any(|item| item.path.ends_with(".rs") && safe_path(&item.path))
}

struct ManifestFile<'a> {
    path: String,
    directory: &'a str,
    text: String,
    value: Manifest,
}

fn manifest<'a>(
    files: &mut Evidence<'_>,
    start: &'a str,
    scan: &ScanBudget<'_>,
) -> Option<Option<ManifestFile<'a>>> {
    let mut directory = start;
    for step in scan.iter(0..MAX_ANCESTORS) {
        step.ok()?;
        let path = join(directory, "Cargo.toml");
        if let Some(text) = files.load(&path).ok()? {
            scan.charge_bytes(text.len()).ok()?;
            if text.len() > MAX_MANIFEST_BYTES {
                return None;
            }
            let value = toml::from_str(&text).ok()?;
            return Some(Some(ManifestFile {
                path,
                directory,
                text,
                value,
            }));
        }
        if directory.is_empty() {
            return Some(None);
        }
        directory = parent(directory);
    }
    None
}

fn effective_workspace<'a>(
    consumer: &'a ManifestFile<'_>,
    ancestor: Option<&'a ManifestFile<'_>>,
) -> Option<(&'a ManifestFile<'a>, Option<&'a Workspace>)> {
    let scope = ancestor.unwrap_or(consumer);
    let workspace = scope.value.workspace.as_ref();
    if !consumer
        .value
        .declares_workspace(consumer.directory, scope.directory)
    {
        return None;
    }
    if ancestor.is_some() && !workspace?.includes(inside(consumer.directory, scope.directory)?) {
        return None;
    }
    Some((scope, workspace))
}

fn matches_selector(entry: &Entry, selector: &str) -> bool {
    let name = selector.split("::").next().unwrap_or(selector);
    [entry.alias.as_str(), entry.name.as_str()]
        .into_iter()
        .any(|candidate| name == candidate || name == candidate.replace('-', "_"))
}

fn resolve_entry(
    consumer: &ManifestFile<'_>,
    workspace: Option<(&Workspace, &str)>,
    rust: (&str, &[syntax::Token<'_>]),
    lines: &BTreeSet<u32>,
    request: &Request<'_>,
    scan: &ScanBudget<'_>,
) -> Option<Entry> {
    let manifest = &consumer.value;
    let mut candidates = Vec::new();
    for alias in scan.iter(manifest.names().take(97)) {
        let alias = alias.ok()?;
        if candidates.len() == 96 {
            return None;
        }
        candidates.push(manifest.entry(&consumer.text, alias, workspace));
    }
    let mut direct = candidates
        .iter()
        .filter_map(Option::as_ref)
        .filter(|entry| matches_selector(entry, request.selector));
    if let Some(entry) = direct.next() {
        if direct.next().is_some() {
            return None;
        }
        let uses = rust_uses::uses(rust.0, rust.1, &entry.alias.replace('-', "_"), scan)?;
        if uses.iter().any(|site| lines.contains(&site.line))
            || request.file.is_some() && request.package.is_some()
        {
            return manifest.entry(&consumer.text, &entry.alias, workspace);
        }
        return None;
    }
    let mut inferred = None;
    for entry in candidates.into_iter().flatten() {
        let Some(sites) = rust_uses::uses(rust.0, rust.1, &entry.alias.replace('-', "_"), scan)
        else {
            scan.charge_matches(0).ok()?;
            continue;
        };
        if sites
            .iter()
            .any(|site| site.method == request.selector && lines.contains(&site.line))
        {
            if inferred.is_some() {
                return None;
            }
            inferred = Some(entry);
        }
    }
    inferred
}

fn value(text: &mut FactText, value: &str) -> Option<()> {
    text.push(&render_token(TokenKind::Value, value)?)
}

fn cite(text: &mut FactText, path: &str, line: u32, style: CitationStyle) -> Option<()> {
    text.push(&render_citation(
        path,
        Some(LineAnchor {
            first: u64::from(line),
            through: None,
            outside: false,
        }),
        style,
    )?)
}

fn requirement(text: &mut FactText, mut requirement: &str) -> Option<()> {
    while let Some(next) = requirement.chars().next() {
        let literal = match next {
            ' ' => " ",
            ',' => ",",
            '*' => "*",
            '=' => "=",
            '^' => "^",
            '~' => "~",
            '<' => "<",
            '>' => ">",
            _ => {
                let end = requirement
                    .find(|ch: char| !(ch.is_ascii_digit() || ch == '.'))
                    .unwrap_or(requirement.len());
                if end == 0 {
                    return None;
                }
                value(text, &requirement[..end])?;
                requirement = &requirement[end..];
                continue;
            }
        };
        text.literal(literal)?;
        requirement = &requirement[1..];
    }
    Some(())
}

fn features(text: &mut FactText, entry: &Entry) -> Option<()> {
    text.literal("features [")?;
    if entry.features.is_empty() {
        text.literal("none listed")?;
    }
    for (i, feature) in entry.features.iter().enumerate() {
        if i > 0 {
            text.literal(", ")?;
        }
        value(text, feature)?;
    }
    text.literal("], default-features ")?;
    text.literal(if entry.defaults { "on" } else { "off" })
}

fn indexed_member(
    hit: &Hit,
    scope: &ManifestFile<'_>,
    workspace: &Workspace,
    consumer: &ManifestFile<'_>,
    entry: &Entry,
) -> Option<(String, String, Entry)> {
    let site = &hit.citation;
    if hit.truncated
        || site.content_hash.is_empty()
        || site.start_line != 1
        || hit.text.len() > 8192
        || hit.text.lines().count() != site.end_line
        || !safe_path(&site.path)
        || !site.path.ends_with("/Cargo.toml")
        || site.path == consumer.path
        || site.path == scope.path
    {
        return None;
    }
    let member = parent(&site.path);
    if !workspace.includes(inside(member, scope.directory)?) {
        return None;
    }
    let manifest: Manifest = toml::from_str(&hit.text).ok()?;
    if manifest.workspace.is_some() || !manifest.declares_workspace(member, scope.directory) {
        return None;
    }
    let name = &manifest.package.as_ref()?.name;
    if !atom(name) || Some(name) == consumer.value.package.as_ref().map(|p| &p.name) {
        return None;
    }
    let mut entries = manifest
        .names()
        .filter_map(|alias| manifest.entry(&hit.text, alias, Some((workspace, &scope.text))))
        .filter(|alternative| alternative.name == entry.name);
    let alternative = entries.next()?;
    if entries.next().is_some() {
        return None;
    }
    Some((
        name.clone(),
        manifest.version(Some(workspace))?.to_owned(),
        alternative,
    ))
}

struct Site {
    path: String,
    method: String,
    line: u32,
    derived: bool,
}

fn unconditional_tokens<'a>(
    source: &'a str,
    scan: &ScanBudget<'_>,
) -> Option<Vec<syntax::Token<'a>>> {
    // The consumer path can be resolved from a diagnostic without a use site.
    // Do not let that fallback deliver a fact for a conditional read.
    if !syntax::rust_conditional_ranges(source, scan)?.is_empty() {
        return None;
    }
    syntax::lex_live(source, scan)
}

fn use_sites(
    files: &mut Evidence<'_>,
    main: &str,
    rust: (&str, &[syntax::Token<'_>]),
    lines: &BTreeSet<u32>,
    alias: &str,
    hits: &[Hit],
    scan: &ScanBudget<'_>,
) -> Option<Vec<Site>> {
    let alias = alias.replace('-', "_");
    let mut primary = rust_uses::uses(rust.0, rust.1, &alias, scan)?;
    primary.sort_by_key(|site| (!lines.contains(&site.line), site.line));
    let mut sites = Vec::new();
    let mut seen = BTreeSet::new();
    let mut add = |path: &str, site: rust_uses::UseSite<'_>| {
        if sites.len() < MAX_USE_SITES
            && seen.insert((path.to_owned(), site.line, site.method.to_owned()))
        {
            sites.push(Site {
                path: path.into(),
                method: site.method.into(),
                line: site.line,
                derived: site.derived,
            });
        }
    };
    for site in primary.into_iter().take(3) {
        add(main, site);
    }
    // Live files with the same immediate parent necessarily share the
    // manifest search. No third manifest is opened to chase index hits.
    let mut paths = BTreeSet::new();
    for hit in scan.iter(hits) {
        let path = &hit.ok()?.citation.path;
        if path != main
            && parent(path) == parent(main)
            && path.ends_with(".rs")
            && safe_path(path)
            && paths.len() < MAX_EXTRA_RUST
            && paths.insert(path)
            && let Some(text) = files.load(path).ok()?
        {
            scan.charge_bytes(text.len()).ok()?;
            let tokens = unconditional_tokens(&text, scan)?;
            if let Some(uses) = rust_uses::uses(&text, &tokens, &alias, scan) {
                for site in uses.into_iter().take(2) {
                    add(path, site);
                }
            }
            scan.charge_matches(0).ok()?;
        }
    }
    Some(sites)
}

fn prepare(
    root: &Path,
    returned: &[Observation],
    request: &Request<'_>,
    rust_hits: &[Hit],
    manifest_hits: &[Hit],
    scan: &ScanBudget<'_>,
    wording: Wording,
) -> Option<VerifiedFact> {
    let mut path = None;
    let mut observed = Vec::new();
    for item in scan.iter(returned) {
        let item = item.ok()?;
        if requested_path(&item.path, request) {
            if path.is_some_and(|prior| prior != item.path.as_str()) {
                return None;
            }
            path = Some(item.path.as_str());
            observed.push(item.clone());
        }
    }
    let path = path?;
    let mut files = Evidence::open(root, scan.token(), READ_LIMITS).ok()?;
    let rust = files.load(path).ok()??;
    scan.charge_bytes(rust.len()).ok()?;
    let lines = generated::observed_lines(&rust, &observed)?;
    let tokens = unconditional_tokens(&rust, scan)?;
    let consumer = manifest(&mut files, parent(path), scan)??;
    let name = &consumer.value.package.as_ref()?.name;
    if !atom(name) || request.package.is_some_and(|selected| selected != name) {
        return None;
    }
    if !inside(path, consumer.directory)?.starts_with("src/") {
        return None;
    }
    let ancestor = if consumer.directory.is_empty() || consumer.value.workspace.is_some() {
        None
    } else {
        manifest(&mut files, parent(consumer.directory), scan)?
    };
    let (scope, workspace) = effective_workspace(&consumer, ancestor.as_ref())?;
    let entry = resolve_entry(
        &consumer,
        workspace.map(|ws| (ws, scope.text.as_str())),
        (&rust, &tokens),
        &lines,
        request,
        scan,
    )?;
    let lock_path = join(scope.directory, "Cargo.lock");
    let lock_source = files.load(&lock_path).ok()??;
    scan.charge_bytes(lock_source.len()).ok()?;
    let lock = LockFile::parse(&lock_source)?;
    let version = consumer.value.version(workspace)?;
    let manifests::Resolution {
        version: locked,
        line: lock_line,
        others,
    } = lock.locked_version(name, version, &entry)?;
    let sites = use_sites(
        &mut files,
        path,
        (&rust, &tokens),
        &lines,
        &entry.alias,
        rust_hits,
        scan,
    )?;

    let mut text = FactText::new(wording.max_bytes);
    let style = if wording.wiki {
        CitationStyle::Wiki
    } else {
        CitationStyle::Plain
    };
    text.literal("Consumer ")?;
    value(&mut text, name)?;
    text.literal(": ")?;
    cite(&mut text, &consumer.path, entry.local_line, style)?;
    text.literal(" declares ")?;
    value(&mut text, &entry.alias)?;
    text.literal(" for package ")?;
    value(&mut text, &entry.name)?;
    text.literal(" (requirement ")?;
    requirement(&mut text, &entry.requirement)?;
    text.literal(").\n")?;
    if let Some(line) = entry.workspace_line {
        text.literal("Inherited entry: ")?;
        cite(&mut text, &scope.path, line, style)?;
        text.literal(".\n")?;
    }
    text.literal("Resolved version ")?;
    value(&mut text, &locked)?;
    text.literal(": ")?;
    cite(&mut text, &lock_path, lock_line, style)?;
    text.literal(".\nDeclared ")?;
    features(&mut text, &entry)?;
    text.literal(". Transitive feature unification is unverified.\n")?;
    for alternative in scan.iter(others) {
        let (version, line) = alternative.ok()?;
        text.literal("Other locked version ")?;
        value(&mut text, &version)?;
        text.literal(": ")?;
        cite(&mut text, &lock_path, line, style)?;
        text.literal(".\n")?;
    }
    // The two-manifest budget permits a comparison only when the
    // consumer itself declares the workspace.
    if let Some(ws) = workspace.filter(|_| ancestor.is_none()) {
        for hit in scan.iter(manifest_hits) {
            let hit = hit.ok()?;
            scan.charge_bytes(hit.text.len()).ok()?;
            let Some((member, version, other)) = indexed_member(hit, scope, ws, &consumer, &entry)
            else {
                continue;
            };
            let Some(resolved) = lock.locked_version(&member, &version, &other) else {
                continue;
            };
            if resolved.version == locked
                && other.features == entry.features
                && other.defaults == entry.defaults
            {
                continue;
            }
            let location = &hit.citation.path;
            let current = files.load(location).ok()?;
            if let Some(current) = current {
                scan.charge_bytes(current.len()).ok()?;
                if current == hit.text {
                    text.literal("Another member ")?;
                    value(&mut text, &member)?;
                    text.literal(" uses ")?;
                    value(&mut text, &resolved.version)?;
                    text.literal(" with ")?;
                    features(&mut text, &other)?;
                    text.literal(" (")?;
                    cite(&mut text, location, other.local_line, style)?;
                    text.literal("); its API is not evidence for this target.\n")?;
                }
            }
            break;
        }
    }
    for site in scan.iter(sites) {
        let site = site.ok()?;
        text.literal(if site.derived {
            "Related receiver call "
        } else {
            "In-crate use "
        })?;
        cite(&mut text, &site.path, site.line, style)?;
        text.literal(": ")?;
        text.push(&render_token(TokenKind::Identifier, &site.method)?)?;
        text.literal(".\n")?;
    }
    text.finish(files.verify_cited(root)?)
}

async fn index_search(
    cx: &Context<'_>,
    index: &str,
    query: &str,
    prefix: &str,
    language: &str,
    cutoff: Instant,
) -> Vec<Hit> {
    let mut args =
        json!({"query":query,"mode":"lexical","limit":18,"max_bytes":16384,"language":language});
    if !prefix.is_empty() {
        args["path_prefix"] = json!(prefix);
    }
    let Some(args) = args.as_object().cloned() else {
        return Vec::new();
    };
    let left = cutoff.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Vec::new();
    }
    read_within(cx, index, "airk_search", args, left)
        .await
        .as_ref()
        .and_then(search_reply)
        .map_or_else(Vec::new, |reply| reply.hits)
}

/// Keep C4's search and scan future off the shared hook dispatcher's Windows
/// debug stack. Construct it on a separate frame even when the caller has
/// other expensive hook branches.
#[inline(never)]
pub(super) fn after_read<'a>(
    cx: &'a Context<'_>,
    index: &'a str,
    root: &'a str,
    returned: &'a [Observation],
    deadline: Instant,
) -> impl std::future::Future<Output = Option<anyhow::Result<HookReply>>> + 'a {
    Box::pin(resolve_after_read(cx, index, root, returned, deadline))
}

async fn resolve_after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    returned: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    if !eligible(cx.s.fact_dependency_targets, returned) {
        return None;
    }
    let ticket = cx.ticket.as_ref()?;
    let (selector, package, file, slot_id) = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        let slot = hooks
            .sessions
            .task_slot(cx.key, TaskKind::DependencyTarget, root)?;
        let TaskPayload::DependencyTarget {
            selector,
            package,
            file,
        } = slot.payload
        else {
            return None;
        };
        (selector.clone(), package.clone(), file.clone(), slot.id)
    };
    let request = Request {
        selector: &selector,
        package: package.as_deref(),
        file: file.as_deref(),
    };
    let path = &returned
        .iter()
        .find(|item| requested_path(&item.path, &request))?
        .path;
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    let mut job =
        Resolution::begin(&gate, format!("{:?}", cx.key), deadline, FALLBACK_RESERVE).ok()?;
    let cutoff = job.deadline();
    let now = Instant::now();
    let index_cutoff = now + cutoff.saturating_duration_since(now) / 2;
    let feature_query = format!("{selector} features");
    let (rust, manifests) = job
        .search(Box::pin(async {
            tokio::join!(
                index_search(cx, index, &selector, parent(path), "rust", index_cutoff),
                index_search(cx, index, &feature_query, "", "toml", index_cutoff),
            )
        }))
        .await
        .ok()?;
    let root_path = PathBuf::from(root);
    let observed = returned.to_vec();
    let wording = cx.wording;
    let fact = job
        .blocking(SCAN_LIMITS, move |scan| {
            let request = Request {
                selector: &selector,
                package: package.as_deref(),
                file: file.as_deref(),
            };
            prepare(
                &root_path, &observed, &request, &rust, &manifests, scan, wording,
            )
        })
        .await
        .ok()??;
    let digest = framed_digest(
        b"airk.bearing.c4/1",
        &[
            index.as_bytes(),
            fact.root().as_os_str().as_encoded_bytes(),
            fact.text().as_bytes(),
        ],
    );
    let reply = admit_after_read(
        cx,
        &format!("dependency-target:{digest}"),
        fact,
        cutoff,
        |sessions| {
            sessions
                .task_slot(cx.key, TaskKind::DependencyTarget, root)
                .is_some_and(|slot| slot.id == slot_id)
        },
    );
    (reply.reason != HookReason::Late).then_some(Ok(reply))
}
