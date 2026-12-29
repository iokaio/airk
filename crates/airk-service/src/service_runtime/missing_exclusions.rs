// SPDX-License-Identifier: Apache-2.0
//! Bounded observations of saved exclusions for the owner.
use super::{State, root_probes::RootProbes};
use airk_core::{
    identity::Sha256Digest,
    index_catalog::PathScope,
    index_freshness::scanned_roots_digest,
    location_selection::Location,
    missing_exclusions::{
        MAX_MISSING_EXCLUSION_PATHS, MissingExclusions, MissingExclusionsRequest, RenamedExclusions,
    },
    remembered_folders::RememberedFolder,
    service::{ControlMethod, ControlResponse, ProjectRegistration},
    source_policy::SourcePolicy,
};
use airk_mcp::read_attempt::ReadAttemptContext;
use airk_process::{
    directory::{EntryKind, OpenedDirectory},
    root_identity::RootIdentity,
};
use airk_store::service::registry::{
    ServiceRegistry,
    catalog::{exclusion_roots_digest, remembered::became},
};
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{sync::mpsc, task::JoinSet};

mod group;
mod renamed;
pub(super) use group::attach_group;

const FOLDER_WAIT: Duration = Duration::from_millis(500);
const POLICY_RECHECK_RESERVE: Duration = Duration::from_millis(100);
const FIELD_BYTES: usize = ",\"missing_exclusions\":".len();

pub(super) async fn read(state: &State, request: MissingExclusionsRequest) -> ControlResponse {
    let empty = ControlResponse::CatalogMissingExclusions {
        policy_digest: None,
        missing_exclusions: None,
        renamed: None,
    };
    let context = ReadAttemptContext::new(Instant::now() + FOLDER_WAIT, Default::default());
    let probe_context = context.narrowed(context.deadline() - POLICY_RECHECK_RESERVE);
    let Some((registration, policy, remembered)) =
        saved_policy(state, request, probe_context.deadline()).await
    else {
        return empty;
    };
    let Ok(digest) = policy.identity() else {
        return empty;
    };
    let reply = |(missing_exclusions, renamed)| ControlResponse::CatalogMissingExclusions {
        policy_digest: Some(digest),
        missing_exclusions,
        renamed,
    };
    if policy.denies.is_empty() {
        return reply((None, None));
    }
    let data_root = PathBuf::from(&registration.data_root);
    let recorded = state
        .exclusion_probes
        .run(&data_root, &probe_context, {
            let registration = registration.clone();
            move |waits| {
                waits()
                    .then(|| exclusion_roots_digest(&registration).ok().flatten())
                    .flatten()
            }
        })
        .await
        .flatten();
    let budget = ControlMethod::CatalogMissingExclusions { request }.response_frame_budget();
    let room = field_room(budget, &reply((None, None)));
    let report = observe_folder(
        &state.exclusion_probes,
        &probe_context,
        &policy,
        remembered,
        recorded,
        room,
    )
    .await;
    if report == (None, None) {
        return reply(report);
    }
    if same_saved_policy(
        &registration,
        digest,
        saved_policy(state, request, context.deadline()).await,
    ) {
        reply(report)
    } else {
        empty
    }
}

fn same_saved_policy(
    registration: &ProjectRegistration,
    digest: Sha256Digest,
    found: Option<Saved>,
) -> bool {
    found.is_some_and(|(current, policy, _)| {
        &current == registration && policy.identity().ok() == Some(digest)
    })
}

/// The index, its exclusions, and the folders that they remember.
type Saved = (ProjectRegistration, SourcePolicy, Vec<RememberedFolder>);

async fn saved_policy(
    state: &State,
    request: MissingExclusionsRequest,
    deadline: Instant,
) -> Option<Saved> {
    if Instant::now() >= deadline {
        return None;
    }
    let control = state.control_root.clone();
    tokio::time::timeout_at(
        deadline.into(),
        tokio::task::spawn_blocking(move || {
            ServiceRegistry::with_saved_before(&control, Some(deadline), None, |registry| {
                registry.missing_exclusion_policy(request)
            })
        }),
    )
    .await
    .ok()?
    .ok()?
    .ok()?
}

struct Candidate {
    at: Location,
    scope: PathScope,
}

fn folder_candidates(policy: &SourcePolicy) -> BTreeMap<PathBuf, Vec<Candidate>> {
    let mut roots = BTreeMap::<PathBuf, Vec<_>>::new();
    for root in &policy.roots {
        roots
            .entry(PathBuf::from(&root.canonical_path))
            .or_default();
    }
    for rule in &policy.denies {
        if let Some(root) = policy
            .roots
            .iter()
            .find(|root| root.id == rule.source_root_id)
        {
            roots
                .entry(PathBuf::from(&root.canonical_path))
                .or_default()
                .push(Candidate {
                    at: Location {
                        index_id: policy.index_id,
                        source_root_id: root.id,
                        path: rule.path.clone(),
                    },
                    scope: rule.kind,
                });
        }
    }
    for candidates in roots.values_mut() {
        candidates.sort_by(|left, right| left.at.path.cmp(&right.at.path));
    }
    roots
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Finding {
    Present,
    Missing,
    Unknown,
}

async fn observe_folder(
    probes: &Arc<RootProbes>,
    context: &ReadAttemptContext,
    policy: &SourcePolicy,
    remembered: Vec<RememberedFolder>,
    recorded: Option<Sha256Digest>,
    room: usize,
) -> (Option<MissingExclusions>, Option<RenamedExclusions>) {
    if room == 0 {
        return (None, None);
    }
    let follows = policy
        .denies
        .iter()
        .any(airk_core::remembered_folders::follows);
    if recorded.is_none() && !follows {
        return (None, None);
    }
    let shared = Arc::new((policy.clone(), remembered));
    let (folders, mut told) = mpsc::unbounded_channel();
    let roots = folder_candidates(policy);
    let expected_roots = roots.len();
    let (findings, mut heard) = mpsc::unbounded_channel();
    let (identities, mut opened) = mpsc::unbounded_channel();
    let mut work = JoinSet::new();
    for (path, candidates) in roots {
        let probes = probes.clone();
        let context = context.clone();
        let findings = findings.clone();
        let identities = identities.clone();
        let folders = folders.clone();
        let shared = shared.clone();
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        let index = policy.index_id;
        work.spawn(async move {
            let address = path.clone();
            probes
                .run(&address, &context, move |waits| {
                    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
                    crate::service_runtime::evidence_read::delivery_gate::hold_folder_exclusion(
                        index,
                    );
                    let Some((root, identity)) = held_root(&path, waits) else {
                        return;
                    };
                    if !waits() || identities.send(identity.canonical_bytes()).is_err() {
                        return;
                    }
                    let (policy, remembered) = &*shared;
                    for source in &policy.roots {
                        if Path::new(&source.canonical_path) == path {
                            let looked = became(policy, source, remembered, waits);
                            if folders.send((source.id, looked)).is_err() {
                                return;
                            }
                        }
                    }
                    // Another folder is here than the last scan read, or none did.
                    if recorded.is_none() {
                        return;
                    }
                    let mut walker = FolderWalk::new(&root);
                    for candidate in candidates {
                        if !waits() {
                            break;
                        }
                        let finding = check(&path, &root, &candidate, &mut walker, waits);
                        if !waits() || findings.send((candidate.at, finding)).is_err() {
                            break;
                        }
                    }
                })
                .await;
        });
    }
    drop(findings);
    drop(identities);
    drop(folders);
    while work.join_next().await.is_some() {}
    let identities: Vec<_> = std::iter::from_fn(|| opened.try_recv().ok()).collect();
    let mut complete = 0;
    let mut found = Vec::new();
    for (source_root_id, (looked, all)) in std::iter::from_fn(|| told.try_recv().ok()) {
        complete += usize::from(all);
        found.extend(looked.into_iter().map(|(path, became)| {
            let at = Location {
                index_id: policy.index_id,
                source_root_id,
                path,
            };
            (at, became)
        }));
    }
    let accounted = renamed::accounted(&found);
    let paused = renamed::paused(&found, room);
    let missing = (identities.len() == expected_roots
        && Some(scanned_roots_digest(identities)) == recorded)
        .then(|| {
            collect_findings(
                policy.denies.len(),
                MAX_MISSING_EXCLUSION_PATHS - paused.entries,
                room - paused.bytes,
                std::iter::from_fn(|| heard.try_recv().ok()).map(|(at, finding)| {
                    let told = finding == Finding::Missing && accounted.contains(&at);
                    (at, if told { Finding::Present } else { finding })
                }),
            )
        })
        .flatten();
    let (entries, used) = missing.as_ref().map_or((0, 0), |missing| {
        let bytes = serde_json::to_vec(missing).map_or(room, |bytes| bytes.len());
        (missing.paths.len(), bytes)
    });
    let renamed = renamed::report(
        found,
        complete == policy.roots.len(),
        MAX_MISSING_EXCLUSION_PATHS - entries,
        room.saturating_sub(used),
    );
    (missing, renamed)
}

fn held_root(path: &Path, waits: &dyn Fn() -> bool) -> Option<(OpenedDirectory, RootIdentity)> {
    let root = waits()
        .then(|| OpenedDirectory::open(path).ok())
        .flatten()?;
    let canonical = waits().then(|| path.canonicalize().ok()).flatten()?;
    let identity = waits()
        .then(|| RootIdentity::of_opened(root.as_file(), &canonical).ok())
        .flatten()?;
    root_still_named(path, &root, waits).then_some((root, identity))
}

fn same_directory(
    first: &OpenedDirectory,
    second: &OpenedDirectory,
    waits: &dyn Fn() -> bool,
) -> bool {
    waits()
        && first
            .identity()
            .is_ok_and(|earlier| waits() && second.identity().is_ok_and(|now| now == earlier))
}

fn root_still_named(path: &Path, root: &OpenedDirectory, waits: &dyn Fn() -> bool) -> bool {
    waits() && OpenedDirectory::open(path).is_ok_and(|live| same_directory(root, &live, waits))
}

/// Per-root reusable handles for successive paths. Only the common prefix is
/// retained, so a long list of siblings does not accumulate open directories.
struct FolderWalk {
    parts: Vec<(String, OpenedDirectory, bool)>,
    root_qualified: Option<bool>,
}

impl FolderWalk {
    fn new(root: &OpenedDirectory) -> Self {
        Self {
            parts: vec![(String::new(), root.clone(), false)],
            root_qualified: None,
        }
    }
}

fn check(
    root_path: &Path,
    root: &OpenedDirectory,
    candidate: &Candidate,
    walker: &mut FolderWalk,
    waits: &dyn Fn() -> bool,
) -> Finding {
    let path = &candidate.at.path;
    if path.is_empty() {
        return Finding::Present;
    }
    let mut parts = path.split('/').peekable();
    let mut depth = 0;
    while let Some(part) = parts.next() {
        if !waits() {
            return Finding::Unknown;
        }
        let file = candidate.scope == PathScope::Exact && parts.peek().is_none();
        let name = OsStr::new(part);
        if !file
            && walker
                .parts
                .get(depth + 1)
                .is_some_and(|(earlier, _, _)| earlier == part)
        {
            depth += 1;
            continue;
        }
        walker.parts.truncate(depth + 1);
        let parent = &walker.parts[depth].1;
        let child = if file {
            match parent.entry_kind(name) {
                Ok(EntryKind::File) => return Finding::Present,
                Ok(_) => return Finding::Unknown,
                Err(error) => Err(error),
            }
        } else {
            parent.open_child(name)
        };
        match child {
            Ok(directory) => {
                walker.parts.push((part.into(), directory, false));
                depth += 1;
            }
            Err(error) => {
                return absence(error.kind(), || {
                    if cfg!(any(windows, target_os = "macos")) && !path.is_ascii() {
                        return false;
                    }
                    let root_qualified = *walker.root_qualified.get_or_insert_with(|| {
                        waits() && airk_kernel::qualify_source_name_boundary(root.as_file()).is_ok()
                    });
                    if !root_qualified {
                        return false;
                    }
                    for (_, held, qualified) in walker.parts.iter_mut().skip(1) {
                        if !*qualified {
                            *qualified = waits()
                                && airk_kernel::qualify_source_name_boundary(held.as_file())
                                    .is_ok();
                        }
                        if !*qualified {
                            return false;
                        }
                    }
                    still_absent(root_path, root, &walker.parts[1..], name, waits)
                });
            }
        }
    }
    Finding::Present
}

fn absence(kind: ErrorKind, checked: impl FnOnce() -> bool) -> Finding {
    if kind == ErrorKind::NotFound && checked() {
        Finding::Missing
    } else {
        Finding::Unknown
    }
}

fn still_absent(
    root_path: &Path,
    root: &OpenedDirectory,
    parents: &[(String, OpenedDirectory, bool)],
    missing: &OsStr,
    waits: &dyn Fn() -> bool,
) -> bool {
    // Windows holds the entire chain without delete sharing. Unix pins the
    // objects but lets them move, so prove the live name chain again.
    let mut parent = root.clone();
    if cfg!(unix) {
        let Some(live) = waits()
            .then(|| OpenedDirectory::open(root_path).ok())
            .flatten()
        else {
            return false;
        };
        if !same_directory(root, &live, waits) {
            return false;
        }
        parent = live;
        for (name, held, _) in parents {
            let Some(child) = waits()
                .then(|| parent.open_child(OsStr::new(name)).ok())
                .flatten()
            else {
                return false;
            };
            if !same_directory(held, &child, waits) {
                return false;
            }
            parent = child;
        }
    } else if let Some((_, last, _)) = parents.last() {
        parent = last.clone();
    }
    waits()
        && parent
            .entry_kind(missing)
            .is_err_and(|error| error.kind() == ErrorKind::NotFound)
}

fn field_room(frame_budget: usize, base: &impl serde::Serialize) -> usize {
    serde_json::to_vec(base).map_or(0, |bytes| {
        frame_budget.saturating_sub(bytes.len() + FIELD_BYTES)
    })
}

fn collect_findings(
    candidates: usize,
    entries: usize,
    room: usize,
    findings: impl IntoIterator<Item = (Location, Finding)>,
) -> Option<MissingExclusions> {
    let mut checked = 0;
    let mut paths = Vec::new();
    for (at, found) in findings {
        if found != Finding::Unknown {
            checked += 1;
        }
        if found == Finding::Missing {
            paths.push(at);
        }
    }
    if paths.is_empty() {
        return None;
    }
    paths.sort_unstable();
    paths.dedup();
    let total = paths.len();
    let mut report = MissingExclusions {
        total,
        truncated: true,
        paths: Vec::new(),
    };
    let mut room = room.checked_sub(serde_json::to_vec(&report).ok()?.len())?;
    for at in paths.into_iter().take(entries) {
        let next = serde_json::to_vec(&at).ok()?.len() + usize::from(!report.paths.is_empty());
        let Some(left) = room.checked_sub(next) else {
            break;
        };
        report.paths.push(at);
        room = left;
    }
    if checked == candidates && report.paths.len() == total {
        // Encoding false takes one more byte than true. If it does not fit,
        // omit a path so the shorter report stays valid.
        if room == 0 {
            report.paths.pop();
        } else {
            report.truncated = false;
        }
    }
    Some(report)
}

#[cfg(test)]
mod tests;
