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
    index_catalog::{MAX_SELECTION, QueryProject, QueryProjectId},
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
            let mut body = project_list(&projects, page.continuation.is_some(), focused);
            if !notice.is_empty() {
                let _ = write!(body, "\n\n{notice}");
            }
            let mut screen = Screen::new("Project picker", "", "Projects", &body);
            screen.footer = "Up/Down select · Enter open or run · F2 run · Ctrl+C twice to exit";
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

fn project_list(projects: &[QueryProject], more: bool, focused: usize) -> String {
    let mut body = if projects.is_empty() {
        "Service: Running\nProjects: None\n\nAdd a folder in the browser: airk open --page index-library\nSet up and index from this terminal: airk library setup --root \"<folder>\" --apply\n\nType refresh and press Enter when a project is ready.".to_owned()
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
    let body = project_list(&[], false, 0);
    assert!(body.contains("airk open --page index-library"));
    assert!(body.contains("airk library setup --root \"<folder>\" --apply"));
    assert!(!body.contains("airk service start"));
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
