// SPDX-License-Identifier: Apache-2.0
//! Optional, independently bounded evidence after the required group look.
use super::*;
use airk_core::{
    catalog_management::CatalogPageRequest,
    group_rules::RootWitness,
    service::{CatalogClock, REGISTRY_OBSERVATION_REPLY_BUDGET},
};
use airk_store::service::registry::catalog::{GroupExclusionProbe, look::Look};

#[cfg(test)]
mod tests;

const GROUP_WAIT: Duration = Duration::from_millis(100);
const GROUP_POSTCHECK_RESERVE: Duration = Duration::from_millis(12);
const REPLY_RESERVE: Duration = Duration::from_millis(25);

pub(in crate::service_runtime) async fn attach_group(
    state: &State,
    request: CatalogPageRequest,
    observed: Option<(Look, CatalogClock)>,
    started: Instant,
    mut response: ControlResponse,
) -> ControlResponse {
    let (Some((look, clock)), ControlResponse::CatalogPage { page, .. }) = (observed, &response)
    else {
        return response;
    };
    if page.items.is_empty() || (page.namespace, page.revision) != (clock.namespace, clock.revision)
    {
        return response;
    }
    let until = (Instant::now() + GROUP_WAIT)
        .min(started + REGISTRY_OBSERVATION_REPLY_BUDGET - REPLY_RESERVE);
    if until <= Instant::now() {
        return response;
    }
    let budget = ControlMethod::CatalogPage {
        request: request.clone(),
    }
    .response_frame_budget();
    let room = field_room(budget, &response).min(field_room(request.max_bytes, page));
    if room == 0 {
        return response;
    }
    let control = state.control_root.clone();
    let page = page.clone();
    let expected_clock = (page.namespace, page.revision);
    let Ok(Ok(Ok((total, present, candidates)))) = tokio::time::timeout_at(
        until.into(),
        tokio::task::spawn_blocking(move || {
            ServiceRegistry::with_saved_before(&control, Some(until), None, |registry| {
                registry.group_exclusion_probes(&request, &page, &look)
            })
        }),
    )
    .await
    else {
        return response;
    };
    let context = ReadAttemptContext::new(until - GROUP_POSTCHECK_RESERVE, Default::default());
    let Some(report) = observe(
        &state.exclusion_probes,
        &context,
        total,
        present,
        candidates,
        room,
    )
    .await
    else {
        return response;
    };
    let control = state.control_root.clone();
    let clock = tokio::time::timeout_at(
        until.into(),
        tokio::task::spawn_blocking(move || {
            ServiceRegistry::with_saved_before(&control, Some(until), None, |registry| {
                Ok(registry
                    .catalog_state()?
                    .map(|catalog| (catalog.namespace, catalog.revision)))
            })
        }),
    )
    .await;
    if matches!(clock, Ok(Ok(Ok(Some(clock)))) if clock == expected_clock)
        && let ControlResponse::CatalogPage { page, .. } = &mut response
    {
        page.missing_exclusions = Some(report);
    }
    response
}

async fn observe(
    probes: &Arc<RootProbes>,
    context: &ReadAttemptContext,
    total: usize,
    present: usize,
    candidates: Vec<GroupExclusionProbe>,
    room: usize,
) -> Option<MissingExclusions> {
    let mut roots = BTreeMap::<PathBuf, Vec<_>>::new();
    for candidate in candidates {
        roots
            .entry(candidate.root.clone())
            .or_default()
            .push(candidate);
    }
    let (findings, mut heard) = mpsc::unbounded_channel();
    let mut work = JoinSet::new();
    for (path, candidates) in roots {
        let probes = probes.clone();
        let context = context.clone();
        let findings = findings.clone();
        work.spawn(async move {
            let address = path.clone();
            probes
                .run(&address, &context, move |waits| {
                    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
                    crate::service_runtime::evidence_read::delivery_gate::hold_group_exclusion();
                    let Some((root, identity)) = held_root(&path, waits) else {
                        return;
                    };
                    let witness = RootWitness::of(&identity.canonical_bytes());
                    for candidate in candidates {
                        if !waits() {
                            break;
                        }
                        let result = if candidate.witness == witness {
                            check(&root, &candidate, waits)
                        } else {
                            Finding::Unknown
                        };
                        if !waits() || findings.send((candidate.at, result)).is_err() {
                            break;
                        }
                    }
                })
                .await;
        });
    }
    drop(findings);
    while work.join_next().await.is_some() {}
    collect_findings(
        total.saturating_sub(present),
        MAX_MISSING_EXCLUSION_PATHS,
        room,
        std::iter::from_fn(|| heard.try_recv().ok()),
    )
}

fn check(
    root: &OpenedDirectory,
    candidate: &GroupExclusionProbe,
    waits: &dyn Fn() -> bool,
) -> Finding {
    if candidate.at.path.is_empty() {
        return Finding::Present;
    }
    let mut parent = root.clone();
    let mut parents = Vec::new();
    for name in candidate.at.path.split('/') {
        if !waits() {
            return Finding::Unknown;
        }
        match parent.open_child(OsStr::new(name)) {
            Ok(child) => {
                parents.push((name.to_owned(), child.clone(), false));
                parent = child;
            }
            Err(error) => {
                return absence(error.kind(), || {
                    still_absent(&candidate.root, root, &parents, OsStr::new(name), waits)
                });
            }
        }
    }

    // Use the spelling seen by the normal look only if it is still the name
    // of this very directory. An alias, a root swap, or lost custody gives no
    // new finding here.
    let Some((earlier, witness)) = &candidate.spelling else {
        return Finding::Present;
    };
    let actual = (|| {
        let base = waits()
            .then(|| candidate.root.canonicalize().ok())
            .flatten()?;
        let path = waits()
            .then(|| candidate.root.join(&candidate.at.path).canonicalize().ok())
            .flatten()?;
        let current = path
            .strip_prefix(&base)
            .ok()?
            .components()
            .map(|part| part.as_os_str().to_str())
            .collect::<Option<Vec<_>>>()?
            .join("/");
        if &current != earlier || current == candidate.at.path || !waits() {
            return None;
        }
        let identity = RootIdentity::of_opened(parent.as_file(), &path).ok()?;
        if RootWitness::of(&identity.canonical_bytes()) != *witness
            || !root_still_named(&candidate.root, root, waits)
        {
            return None;
        }
        let mut live = OpenedDirectory::open(&candidate.root).ok()?;
        if !same_directory(root, &live, waits) {
            return None;
        }
        if current.split('/').count() != parents.len() {
            return None;
        }
        for ((_, held, _), name) in parents.iter().zip(current.split('/')) {
            if !waits() {
                return None;
            }
            live = live.open_child(OsStr::new(name)).ok()?;
            if !same_directory(held, &live, waits) {
                return None;
            }
        }
        Some(Finding::Missing)
    })();
    actual.unwrap_or(Finding::Unknown)
}
