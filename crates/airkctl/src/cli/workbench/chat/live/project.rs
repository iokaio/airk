// SPDX-License-Identifier: Apache-2.0
//! Select a catalog project without starting a Workbench turn.
use super::{
    ErrorLine, VERSION, owner_error,
    terminal::{Input, Screen, Terminal},
};
use airk_core::{
    catalog_management::{
        CatalogEntity, CatalogItem, CatalogKind, CatalogPageRequest, MAX_PAGE_BYTES,
    },
    index_catalog::{IndexId, MAX_SELECTION, QueryProject, QueryProjectId},
    service::{ControlMethod, ControlResponse},
};
use std::{fmt::Write, path::Path};

pub(super) fn selected(
    control: &Path,
    id: QueryProjectId,
    revision: Option<airk_core::index_catalog::CatalogRevision>,
) -> Result<QueryProject, ErrorLine> {
    let response = crate::service::request(
        control,
        ControlMethod::CatalogDetail {
            entity: CatalogEntity::Project { id },
            expected_catalog_revision: revision,
        },
        VERSION,
    )?;
    match response {
        ControlResponse::CatalogDetail { detail, .. } => match detail.item {
            Some(CatalogItem::Project(project)) if project.id == id => Ok(project),
            _ => Err(owner_error(
                "workbench_project_not_found",
                "The selected Workbench project was not found.",
            )),
        },
        other => Err(crate::service::refusal(&other)),
    }
}

/// The indexes of a new console: those named with `--index`, then the saved defaults,
/// then every index of the project that the browser Workbench reads (decision 154).
/// The notice names what the third step leaves out.
pub(super) fn indexes(
    project: &QueryProject,
    named: Vec<IndexId>,
    describe: impl FnOnce() -> Result<serde_json::Value, ErrorLine>,
) -> Result<(Vec<IndexId>, Option<String>), ErrorLine> {
    if !named.is_empty() {
        return Ok((named, None));
    }
    if !project.default_indexes.is_empty() {
        return Ok((project.default_indexes.clone(), None));
    }
    readable(&project.name, describe()?)
}

#[derive(serde::Deserialize)]
struct Members {
    members: Vec<Member>,
    members_truncated: bool,
}

#[derive(serde::Deserialize)]
struct Member {
    index_id: IndexId,
    name: Option<String>,
    state: MemberState,
}

#[derive(serde::Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum MemberState {
    Catalogued,
    Unindexed,
    Missing,
}

/// The rule of `composerIndexes` in `packages/admin/src/projectSpace.ts`. The service
/// reports a member as catalogued only when its setup is complete and its folders exist,
/// and it describes at most `MAX_SELECTION` members. An index without a first
/// publication is catalogued too. Its coverage is shown after the console opens.
fn readable(
    name: &str,
    described: serde_json::Value,
) -> Result<(Vec<IndexId>, Option<String>), ErrorLine> {
    const NAMED: usize = 4;
    let project: Members = serde_json::from_value(described).map_err(|_| {
        owner_error(
            "workbench_project_unavailable",
            "AIRK gave an answer about this project that Workbench cannot use. Try again.",
        )
    })?;
    if project.members.is_empty() {
        return Err(owner_error(
            "workbench_project_empty",
            &format!(
                "{name} has no indexes. In AIRK Management, open this project in Projects and select Add an index."
            ),
        ));
    }
    let (ready, left_out): (Vec<_>, Vec<_>) = project
        .members
        .into_iter()
        .partition(|member| member.state == MemberState::Catalogued);
    let mut notice = String::new();
    for (position, member) in left_out.iter().take(NAMED).enumerate() {
        let reason = match (&member.state, &member.name) {
            (MemberState::Unindexed, _) => "folder setup is not finished",
            (_, Some(_)) => "a folder is missing",
            (_, None) => "the index is missing",
        };
        let label = member
            .name
            .clone()
            .unwrap_or_else(|| member.index_id.to_string());
        let start = if position == 0 {
            "Not searched: "
        } else {
            ", "
        };
        let _ = write!(notice, "{start}{label} ({reason})");
    }
    if left_out.len() > NAMED {
        let _ = write!(notice, " and {} more", left_out.len() - NAMED);
    }
    if !notice.is_empty() {
        notice.push('.');
    }
    if project.members_truncated {
        if !notice.is_empty() {
            notice.push(' ');
        }
        let _ = write!(
            notice,
            "This project has more than {MAX_SELECTION} indexes. Only the first {MAX_SELECTION} are considered. To choose others, start Workbench with --project and --index."
        );
    }
    if ready.is_empty() {
        return Err(owner_error(
            "workbench_project_empty",
            &format!(
                "{name} has no index that can be searched now. {notice} In AIRK Management, check the folders of this project in Indexes and sources."
            ),
        ));
    }
    let indexes = ready.into_iter().map(|member| member.index_id).collect();
    Ok((indexes, (!notice.is_empty()).then_some(notice)))
}

pub(super) fn select(
    control: &Path,
    terminal: &mut Terminal,
    explicit: Option<QueryProjectId>,
) -> Result<Option<QueryProject>, ErrorLine> {
    if let Some(id) = explicit {
        let screen = Screen::new("Project picker", "", "Projects", "Opening project…");
        terminal.paint(&screen, "", 0)?;
        return selected(control, id, None).map(Some);
    }

    let folder = std::env::current_dir().ok();
    let mut request = CatalogPageRequest {
        kind: CatalogKind::Projects,
        index_id: None,
        project_id: None,
        after: None,
        expected_catalog_revision: None,
        limit: MAX_SELECTION,
        max_bytes: MAX_PAGE_BYTES,
    };
    loop {
        let screen = Screen::new("Project picker", "", "Projects", "Loading projects…");
        terminal.paint(&screen, "", 0)?;
        let response = crate::service::request(
            control,
            ControlMethod::CatalogPage {
                request: request.clone(),
            },
            VERSION,
        )?;
        let ControlResponse::CatalogPage { page, .. } = response else {
            return Err(crate::service::refusal(&response));
        };
        let projects = page
            .items
            .into_iter()
            .filter_map(|item| match item {
                CatalogItem::Project(project) => Some(project),
                _ => None,
            })
            .collect::<Vec<_>>();
        let mut focused: usize = 0;
        let mut entry = String::new();
        let mut scroll = 0;
        let mut notice = String::new();
        let mut exit = super::terminal::IdleExit::default();
        loop {
            let mut body = project_list(
                &projects,
                page.continuation.is_some(),
                focused,
                folder.as_deref(),
            );
            if !notice.is_empty() {
                let _ = write!(body, "\n\n{notice}");
            }
            let mut screen = Screen::new("Project picker", "", "Projects", &body);
            screen.footer = if projects.is_empty() {
                "F4 Add a folder · F2 run · Ctrl+C twice to exit · Ctrl+Q exit · F10 exit"
            } else {
                "Up/Down select · Enter open or run · F2 run · Ctrl+C twice to exit"
            };
            let (page_size, offset) = terminal.paint(&screen, &entry, scroll)?;
            scroll = offset;
            match terminal.read()? {
                Some(Input::Quit | Input::Clear) => return Ok(None),
                Some(Input::Interrupt) => {
                    if exit.press(std::time::Instant::now()) {
                        return Ok(None);
                    }
                    notice = super::terminal::EXIT_NOTICE.into();
                }
                Some(Input::Character(ch)) if entry.len() < 64 => entry.push(ch),
                Some(Input::Backspace) => {
                    let _ = entry.pop();
                }
                Some(Input::Up) => {
                    focused = focused.saturating_sub(1);
                    scroll = 0;
                }
                Some(Input::Down) => {
                    focused = (focused + 1).min(projects.len().saturating_sub(1));
                    scroll = 0;
                }
                Some(Input::Enter) if entry.is_empty() && !projects.is_empty() => {
                    return Ok(Some(projects[focused].clone()));
                }
                Some(Input::PageUp) => scroll = scroll.saturating_sub(page_size),
                Some(Input::PageDown) => scroll = scroll.saturating_add(page_size),
                Some(Input::AddFolder) if projects.is_empty() => {
                    body.push_str("\n\nOpening Add a folder…");
                    let opening = Screen::new("Project picker", "", "Projects", &body);
                    terminal.paint(&opening, &entry, scroll)?;
                    let opened = folder.as_deref().ok_or_else(|| {
                        owner_error(
                            "admin_folder_unavailable",
                            "AIRK could not read the current folder. Open Indexes and sources and choose Add a folder.",
                        )
                    }).and_then(|folder| {
                        crate::admin::open(
                            control, VERSION, None, Some("index-library"), Some(folder), None,
                        )
                    });
                    notice = match opened {
                        Ok(Some(address)) => format!("Opened:\n{address}"),
                        Ok(None) => "Opened Add a folder in AIRK Management.".into(),
                        Err(error) => error.message,
                    };
                }
                Some(Input::Command | Input::Enter) => {
                    let selection = std::mem::take(&mut entry);
                    match picker_entry(
                        selection.trim(),
                        projects.len(),
                        page.continuation.is_some(),
                    ) {
                        Ok(PickerEntry::Project(index)) => {
                            return Ok(Some(projects[index].clone()));
                        }
                        Ok(PickerEntry::Next) => {
                            request.after = page.continuation;
                            request.expected_catalog_revision = Some(page.revision);
                            break;
                        }
                        Ok(PickerEntry::Refresh) => {
                            request.after = None;
                            request.expected_catalog_revision = None;
                            break;
                        }
                        Err(reason) => notice = reason,
                    }
                }
                _ => {}
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum PickerEntry {
    Project(usize),
    Next,
    Refresh,
}

fn picker_entry(entry: &str, count: usize, more: bool) -> Result<PickerEntry, String> {
    match entry {
        "refresh" => Ok(PickerEntry::Refresh),
        "next" if more => Ok(PickerEntry::Next),
        "next" => Err("There is no next page.".into()),
        _ => match entry.parse::<usize>() {
            Ok(number) if (1..=count).contains(&number) => Ok(PickerEntry::Project(number - 1)),
            Ok(number) if count != 0 => Err(format!(
                "No project numbered {number}. Type a number from 1 to {count}."
            )),
            _ if count == 0 => {
                Err("No projects are available. Type refresh and press Enter.".into())
            }
            _ => Err("Type a project number, next, or refresh.".into()),
        },
    }
}

fn project_list(
    projects: &[QueryProject],
    more: bool,
    focused: usize,
    folder: Option<&Path>,
) -> String {
    let mut body = if projects.is_empty() {
        // Show a literal argument only when double quotes preserve it in both
        // common Windows shells and POSIX shells. A trailing backslash can
        // escape the closing quote.
        let shown = folder
            .and_then(Path::to_str)
            .filter(|path| {
                !path.ends_with('\\')
                    && path
                        .chars()
                        .all(|ch| ch.is_alphanumeric() || "/:\\ ._-".contains(ch))
            })
            .unwrap_or("<folder>");
        format!(
            "Service: Running\nProjects: None\n\nAdd a folder in your browser with F4, or run:\n  airk open --page index-library --for-folder \"{shown}\"\nSet up and index this folder from the terminal:\n  airk library setup --root \"{shown}\" --apply\n\nType refresh and press Enter when a project is ready."
        )
    } else {
        "Type a project number or refresh and press Enter.".to_owned()
    };
    let start = focused.saturating_sub(2);
    for (index, project) in projects.iter().enumerate().skip(start).take(6) {
        let marker = if index == focused { ">" } else { " " };
        let _ = write!(
            body,
            "\n{marker} {}  {}  ({})",
            index + 1,
            project.name,
            project.id
        );
    }
    if projects.len() > 6 {
        let _ = write!(
            body,
            "\nProjects {}–{} of {} · Up/Down for more.",
            start + 1,
            (start + 6).min(projects.len()),
            projects.len()
        );
    }
    if more {
        body.push_str("\nType next and press Enter to see the next catalog page.");
    }
    body
}

#[cfg(test)]
#[test]
fn empty_catalog_explains_the_same_recovery_command() {
    let body = project_list(&[], false, 0, Some(Path::new("C:/Demo/Orchard Notes")));
    assert_eq!(
        body,
        "Service: Running\nProjects: None\n\nAdd a folder in your browser with F4, or run:\n  airk open --page index-library --for-folder \"C:/Demo/Orchard Notes\"\nSet up and index this folder from the terminal:\n  airk library setup --root \"C:/Demo/Orchard Notes\" --apply\n\nType refresh and press Enter when a project is ready."
    );
    let body = project_list(&[], false, 0, Some(Path::new("/fixture/$folder")));
    assert!(body.contains("airk library setup --root \"<folder>\" --apply"));
    assert!(!body.contains("$folder"));
}

#[cfg(test)]
#[test]
fn empty_catalog_uses_a_placeholder_for_a_trailing_backslash() {
    for folder in [r"C:\", r"C:\Demo\"] {
        let body = project_list(&[], false, 0, Some(Path::new(folder)));
        assert!(body.contains("airk open --page index-library --for-folder \"<folder>\"\n"));
        assert!(body.contains("airk library setup --root \"<folder>\" --apply\n"));
    }

    let body = project_list(&[], false, 0, Some(Path::new(r"C:\Demo\Orchard Notes")));
    assert!(
        body.contains("airk open --page index-library --for-folder \"C:\\Demo\\Orchard Notes\"\n")
    );
    assert!(body.contains("airk library setup --root \"C:\\Demo\\Orchard Notes\" --apply\n"));
}

#[cfg(test)]
#[test]
fn picker_reports_invalid_entries_and_recovery_actions() {
    assert_eq!(picker_entry("2", 2, false), Ok(PickerEntry::Project(1)));
    assert_eq!(
        picker_entry("9", 2, false),
        Err("No project numbered 9. Type a number from 1 to 2.".into())
    );
    assert_eq!(
        picker_entry("next", 2, false),
        Err("There is no next page.".into())
    );
    assert_eq!(picker_entry("next", 2, true), Ok(PickerEntry::Next));
    assert_eq!(picker_entry("refresh", 0, false), Ok(PickerEntry::Refresh));
}

#[cfg(test)]
mod opening {
    use super::*;
    use serde_json::{Value, json};

    fn id(byte: u8) -> IndexId {
        IndexId::from_identity(airk_core::identity::Incarnation::from_bytes([byte; 16]))
    }

    fn project(defaults: &[IndexId]) -> QueryProject {
        use airk_core::index_catalog::CatalogRevision;
        QueryProject {
            id: "prj_11111111111111111111111111111111".parse().unwrap(),
            name: "Orchard Notes".into(),
            definition_revision: CatalogRevision::INITIAL,
            scope_revision: CatalogRevision::INITIAL,
            defaults_revision: CatalogRevision::INITIAL,
            default_indexes: defaults.to_vec(),
            group: Default::default(),
            description: None,
        }
    }

    /// One member as the browser's project read reports it.
    fn member(byte: u8, name: &str, state: &str) -> Value {
        let roots = match state {
            "unindexed" => json!([]),
            "missing" => json!([{"id":"src_1","path":"/notes","state":"missing"}]),
            _ => json!([{"id":"src_1","path":"/notes","state":"present"}]),
        };
        json!({"index_id": id(byte), "name": name, "state": state, "roots": roots})
    }

    fn open(
        members: &[Value],
        truncated: bool,
    ) -> Result<(Vec<IndexId>, Option<String>), ErrorLine> {
        indexes(&project(&[]), Vec::new(), || {
            Ok(json!({"members": members, "members_truncated": truncated}))
        })
    }

    #[test]
    fn a_project_opens_with_named_then_default_then_every_readable_index() {
        // A named index and a saved default never need the project read.
        let unread = || panic!("the project read is the third step");
        let saved = project(&[id(2)]);
        assert_eq!(
            indexes(&saved, vec![id(1)], unread),
            Ok((vec![id(1)], None))
        );
        assert_eq!(indexes(&saved, Vec::new(), unread), Ok((vec![id(2)], None)));

        // Setup and browser Management save no defaults.
        assert_eq!(
            open(&[member(3, "Orchard", "catalogued")], false),
            Ok((vec![id(3)], None))
        );
        assert_eq!(
            open(
                &[
                    member(3, "Orchard", "catalogued"),
                    member(4, "Press", "catalogued")
                ],
                false
            ),
            Ok((vec![id(3), id(4)], None))
        );
    }

    #[test]
    fn a_project_opens_without_the_indexes_that_cannot_be_read_and_names_them() {
        // A retired index has no name any more.
        let retired = json!({"index_id": id(7), "state": "missing"});
        let (selected, notice) = open(
            &[
                member(3, "Orchard", "catalogued"),
                member(5, "Press", "unindexed"),
                member(6, "Cellar", "missing"),
                retired,
            ],
            false,
        )
        .unwrap();
        assert_eq!(selected, [id(3)]);
        assert_eq!(
            notice.unwrap(),
            format!(
                "Not searched: Press (folder setup is not finished), Cellar (a folder is missing), {} (the index is missing).",
                id(7)
            )
        );
    }

    #[test]
    fn a_project_names_a_few_of_the_indexes_that_it_leaves_out() {
        let mut members: Vec<_> = (1..=6).map(|n| member(n, "Press", "unindexed")).collect();
        members.push(member(7, "Orchard", "catalogued"));
        let (selected, notice) = open(&members, false).unwrap();
        assert_eq!(selected, [id(7)]);
        let notice = notice.unwrap();
        assert_eq!(notice.matches("Press").count(), 4);
        assert!(notice.ends_with(" and 2 more."), "{notice}");
    }

    #[test]
    fn a_project_above_the_selection_limit_says_that_it_opened_a_part() {
        let members: Vec<_> = (1..=32)
            .map(|n| member(n, "Orchard", "catalogued"))
            .collect();
        let (selected, notice) = open(&members, true).unwrap();
        assert_eq!(selected.len(), MAX_SELECTION);
        assert_eq!(
            notice.unwrap(),
            "This project has more than 32 indexes. Only the first 32 are considered. To choose others, start Workbench with --project and --index."
        );
    }

    #[test]
    fn a_project_without_a_readable_index_says_what_to_do() {
        let error = open(&[], false).unwrap_err();
        assert_eq!(error.code, "workbench_project_empty");
        assert_eq!(
            error.message,
            "Orchard Notes has no indexes. In AIRK Management, open this project in Projects and select Add an index."
        );
        let error = open(&[member(5, "Press", "unindexed")], false).unwrap_err();
        assert_eq!(error.code, "workbench_project_empty");
        assert_eq!(
            error.message,
            "Orchard Notes has no index that can be searched now. Not searched: Press (folder setup is not finished). In AIRK Management, check the folders of this project in Indexes and sources."
        );
    }
}
