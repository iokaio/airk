// SPDX-License-Identifier: Apache-2.0
use airk_core::{
    catalog_management::{CatalogKind, CatalogPageRequest, CatalogSource, MAX_PAGE_BYTES},
    identity::Sha256Digest,
    index_catalog::{IndexId, MAX_SELECTION},
    location_selection::Location,
    missing_exclusions::{MissingExclusions, MissingExclusionsRequest},
    service::{ControlMethod, ControlResponse},
};
use std::collections::BTreeMap;
use std::{fmt::Write, time::Duration};

pub(super) fn add_to_status(
    native: &crate::service::ServiceControl,
    catalog: &super::Catalog,
    folders: &[super::Folder],
    ordinary: super::Answer,
) -> super::Outcome {
    let requests: Vec<_> = folders
        .iter()
        .filter_map(|folder| {
            let expected = catalog.by_id(folder.id)?.policy.as_ref()?.digest;
            Some((
                MissingExclusionsRequest {
                    index_id: folder.id,
                    namespace: folder.namespace,
                    expected_catalog_revision: catalog.revision,
                },
                expected,
            ))
        })
        .collect();
    if requests.is_empty() {
        return Ok(ordinary);
    }
    let Ok(runtime) = crate::service::request_runtime() else {
        return Ok(ordinary);
    };
    let native = native.clone();
    let found = runtime.block_on(observe_status(requests, move |method, until| {
        let native = native.clone();
        async move {
            native
                .owner_observation_before(method, super::VERSION, until)
                .await
        }
    }));
    attach_to_status(ordinary, folders, &found.notes, &found.roots)
}

struct StatusNotes {
    notes: BTreeMap<IndexId, MissingExclusions>,
    roots: BTreeMap<IndexId, Vec<CatalogSource>>,
}

async fn observe_status<F>(
    requests: Vec<(MissingExclusionsRequest, Sha256Digest)>,
    ask: impl Fn(ControlMethod, tokio::time::Instant) -> F + Clone + Send + 'static,
) -> StatusNotes
where
    F: std::future::Future<Output = Option<ControlResponse>> + Send + 'static,
{
    const ACTIVE: usize = 2;
    let until = tokio::time::Instant::now() + Duration::from_secs(1);
    let mut requests = requests.into_iter();
    let mut pending = tokio::task::JoinSet::new();
    let (reported, mut notes) = tokio::sync::mpsc::unbounded_channel();
    let mut roots = BTreeMap::new();

    while tokio::time::Instant::now() < until {
        for (request, expected) in requests.by_ref().take(ACTIVE - pending.len()) {
            let ask = ask.clone();
            let reported = reported.clone();
            pending.spawn(async move {
                let Some(ControlResponse::CatalogMissingExclusions {
                    policy_digest: Some(digest),
                    missing_exclusions: Some(note),
                }) = ask(ControlMethod::CatalogMissingExclusions { request }, until).await
                else {
                    return None;
                };
                if digest != expected {
                    return None;
                }
                // The note can be printed even if the label read runs out of time.
                reported.send((request.index_id, note)).ok()?;
                let rows = ask(
                    ControlMethod::CatalogPage {
                        request: CatalogPageRequest {
                            kind: CatalogKind::Sources,
                            index_id: Some(request.index_id),
                            project_id: None,
                            after: None,
                            expected_catalog_revision: Some(request.expected_catalog_revision),
                            limit: MAX_SELECTION,
                            max_bytes: MAX_PAGE_BYTES,
                        },
                    },
                    until,
                )
                .await;
                let found = match rows {
                    Some(ControlResponse::CatalogPage { page, .. })
                        if page.namespace == request.namespace
                            && page.revision == request.expected_catalog_revision
                            && page.continuation.is_none() =>
                    {
                        page.items
                            .into_iter()
                            .filter_map(|item| match item {
                                airk_core::catalog_management::CatalogItem::Source(source) => {
                                    Some(source)
                                }
                                _ => None,
                            })
                            .collect()
                    }
                    _ => Vec::new(),
                };
                Some((request.index_id, found))
            });
        }
        let result = tokio::select! {
            biased;
            result = pending.join_next() => result,
            () = tokio::time::sleep_until(until) => break,
        };
        match result {
            Some(Ok(Some((index, found)))) => {
                roots.insert(index, found);
            }
            Some(_) => {}
            None => break,
        }
    }

    notes.close();
    StatusNotes {
        notes: std::iter::from_fn(|| notes.try_recv().ok()).collect(),
        roots,
    }
}

fn attach_to_status(
    ordinary: super::Answer,
    folders: &[super::Folder],
    notes: &BTreeMap<IndexId, MissingExclusions>,
    roots: &BTreeMap<IndexId, Vec<CatalogSource>>,
) -> super::Outcome {
    if notes.is_empty() {
        return Ok(ordinary);
    }
    let mut document = ordinary.data.into_value();
    let mut words = ordinary.text;
    let rows = document["folders"]
        .as_array_mut()
        .expect("ordinary folder status contains rows");
    for (row, folder) in rows.iter_mut().zip(folders) {
        let Some(note) = notes.get(&folder.id) else {
            continue;
        };
        row["missing_exclusions"] = super::value(note)?;
        words.push_str(&format!("{}\n", super::printable(&folder.name)));
        words.push_str(&text(
            note,
            |at| source_alias(roots, at).unwrap_or_default().into(),
            "Open Exclusions to exclude the new path or remove the old exclusion.",
            false,
        ));
    }
    super::Answer::new(document, words)
}

pub(super) fn source_labels(
    native: &dyn super::Native,
    report: &MissingExclusions,
) -> BTreeMap<IndexId, Vec<CatalogSource>> {
    report
        .paths
        .iter()
        .map(|at| at.index_id)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .map(|index| {
            (
                index,
                super::Pages::new(native).sources(index).unwrap_or_default(),
            )
        })
        .collect()
}

pub(super) fn source_alias<'a>(
    roots: &'a BTreeMap<IndexId, Vec<CatalogSource>>,
    at: &Location,
) -> Option<&'a str> {
    let roots = roots.get(&at.index_id)?;
    if roots.iter().filter(|root| root.enabled).count() <= 1 {
        return None;
    }
    roots
        .iter()
        .find(|root| root.enabled && root.id == at.source_root_id && !root.owner)?
        .aliases
        .first()
        .map(String::as_str)
}

pub(super) fn text(
    report: &MissingExclusions,
    label: impl Fn(&Location) -> String,
    action: &str,
    group: bool,
) -> String {
    let prefix = if report.truncated { "At least " } else { "" };
    let effect = if group {
        "may now appear in searches of this group"
    } else {
        "may now be indexed"
    };
    let summary = if report.total == 1 {
        format!(
            "1 excluded path is no longer there. If it was renamed or moved, its files {effect}."
        )
    } else {
        format!(
            "{} excluded paths are no longer there. If they were renamed or moved, their files {effect}.",
            report.total
        )
    };
    let mut text = format!("  {prefix}{summary}");
    if report.truncated {
        let shown = report.paths.len();
        let word = if shown == 1 { "path" } else { "paths" };
        let _ = write!(text, " Showing {shown} {word}.");
    }
    text.push('\n');
    for path in &report.paths {
        let name = label(path);
        let repeated = report.paths.iter().any(|other| {
            other.source_root_id != path.source_root_id
                && other.path == path.path
                && label(other) == name
        });
        let kind = crate::contract::literal::printable(&name);
        let prefix = if kind.is_empty() {
            String::new()
        } else {
            format!("{kind}: ")
        };
        let root = if repeated {
            format!("{}: ", path.source_root_id)
        } else {
            String::new()
        };
        let path = crate::contract::literal::printable(&path.path);
        let _ = writeln!(text, "    {prefix}{root}{path}");
    }
    let _ = writeln!(text, "  {action}");
    text
}

#[cfg(test)]
#[test]
fn shortened_note_uses_singular_for_one_confirmed_and_one_shown() {
    use airk_core::{
        identity::Incarnation,
        index_catalog::{IndexId, SourceRootId},
    };

    let report = MissingExclusions {
        total: 1,
        truncated: true,
        paths: vec![Location {
            index_id: IndexId::from_identity(Incarnation::from_bytes([1; 16])),
            source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([2; 16])),
            path: "archived".into(),
        }],
    };
    assert_eq!(
        text(&report, |_| String::new(), "Edit the exclusions.", false),
        concat!(
            "  At least 1 excluded path is no longer there. If it was renamed or moved, its files may now be indexed. Showing 1 path.\n",
            "    archived\n",
            "  Edit the exclusions.\n",
        ),
    );
}

#[cfg(test)]
#[tokio::test(start_paused = true)]
async fn notes_use_two_places_and_keep_completed_paths_at_the_command_deadline() {
    use airk_core::{
        identity::Incarnation,
        index_catalog::{CatalogRevision, SourceRootId},
    };

    let [blocked, second, third, fourth] =
        [1, 2, 3, 4].map(|n| IndexId::from_identity(Incarnation::from_bytes([n; 16])));
    let digest = Sha256Digest::from_bytes([5; 32]);
    let namespace = Incarnation::from_bytes([6; 16]);
    for labels_blocked in [false, true] {
        let requests = [blocked, second, third, fourth]
            .into_iter()
            .map(|index_id| {
                (
                    MissingExclusionsRequest {
                        index_id,
                        namespace,
                        expected_catalog_revision: CatalogRevision::INITIAL,
                    },
                    digest,
                )
            })
            .collect();
        let started = tokio::time::Instant::now();
        let found = observe_status(requests, move |method, until| async move {
            assert_eq!(until, started + Duration::from_secs(1));
            match method {
                ControlMethod::CatalogMissingExclusions { request }
                    if request.index_id == blocked =>
                {
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    None
                }
                ControlMethod::CatalogMissingExclusions { request } => {
                    let delay = match request.index_id {
                        index if index == second => 0,
                        index if index == third => 25,
                        index if index == fourth => 50,
                        _ => panic!("unexpected folder"),
                    };
                    assert_eq!(started.elapsed(), Duration::from_millis(delay));
                    tokio::time::sleep(Duration::from_millis(25)).await;
                    Some(ControlResponse::CatalogMissingExclusions {
                        policy_digest: Some(digest),
                        missing_exclusions: Some(MissingExclusions {
                            total: 1,
                            truncated: false,
                            paths: vec![Location {
                                index_id: request.index_id,
                                source_root_id: SourceRootId::from_identity(namespace),
                                path: "archive".into(),
                            }],
                        }),
                    })
                }
                ControlMethod::CatalogPage { request }
                    if request.index_id == Some(fourth) && labels_blocked =>
                {
                    std::future::pending().await
                }
                ControlMethod::CatalogPage { .. } => None,
                _ => panic!("unexpected optional status request"),
            }
        })
        .await;
        let expected_elapsed = if labels_blocked { 1_000 } else { 400 };
        assert_eq!(started.elapsed(), Duration::from_millis(expected_elapsed));
        assert_eq!(found.notes.len(), 3);
        assert!(!found.notes.contains_key(&blocked));
        for index in [second, third, fourth] {
            assert_eq!(found.notes[&index].paths[0].path, "archive");
        }
    }
}
