// SPDX-License-Identifier: Apache-2.0
//! Select a catalog project without starting a Workbench turn.
use super::{
    ErrorLine, VERSION, owner_error, service_start_hint,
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
        loop {
            let body = project_list(&projects, page.continuation.is_some(), focused);
            let screen = Screen::new("Projects", "Select a project", "Projects", &body);
            let (page_size, offset) = terminal.paint(&screen, &entry, scroll)?;
            scroll = offset;
            match terminal.read()? {
                Some(Input::Quit | Input::Clear) => return Ok(None),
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
                Some(Input::Command) => {
                    let selection = std::mem::take(&mut entry);
                    if let Some(project) = selection
                        .parse::<usize>()
                        .ok()
                        .and_then(|index| index.checked_sub(1))
                        .and_then(|index| projects.get(index))
                    {
                        return Ok(Some(project.clone()));
                    }
                    if selection == "next" && page.continuation.is_some() {
                        request.after = page.continuation;
                        request.expected_catalog_revision = Some(page.revision);
                        break;
                    }
                }
                _ => {}
            }
        }
    }
}

fn project_list(projects: &[QueryProject], more: bool, focused: usize) -> String {
    let mut body = if projects.is_empty() {
        format!(
            "No projects are available. Configure a project and its indexed scope first. {}\nF10 exits.",
            service_start_hint()
        )
    } else {
        "Up/Down selects · Enter opens · Type a project number and press F2. F10 exits.".to_owned()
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
        body.push_str("\nType next and press F2 to see the next catalog page.");
    }
    body
}

#[cfg(test)]
#[test]
fn empty_catalog_explains_the_same_recovery_command() {
    let body = project_list(&[], false, 0);
    assert!(body.contains("Configure a project and its indexed scope"));
    assert!(body.contains("airk service start"));
}
