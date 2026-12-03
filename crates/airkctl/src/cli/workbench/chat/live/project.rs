// SPDX-License-Identifier: Apache-2.0
//! Select a catalog project without starting a Workbench turn.
use super::{
    ErrorLine, VERSION, owner_error, service_start_hint,
    terminal::{Input, Terminal},
};
use airk_core::{
    catalog_management::{
        CatalogEntity, CatalogItem, CatalogKind, CatalogPageRequest, MAX_PAGE_BYTES,
    },
    index_catalog::{MAX_SELECTION, QueryProject, QueryProjectId},
    service::{ControlMethod, ControlResponse},
};
use std::{fmt::Write, path::Path};

pub(super) fn select(
    control: &Path,
    terminal: &mut Terminal,
    explicit: Option<QueryProjectId>,
) -> Result<Option<QueryProject>, ErrorLine> {
    if let Some(id) = explicit {
        let response = crate::service::request(
            control,
            ControlMethod::CatalogDetail {
                entity: CatalogEntity::Project { id },
                expected_catalog_revision: None,
            },
            VERSION,
        )?;
        return match response {
            ControlResponse::CatalogDetail { detail, .. } => match detail.item {
                Some(CatalogItem::Project(project)) if project.id == id => Ok(Some(project)),
                _ => Err(owner_error(
                    "workbench_project_not_found",
                    "The selected Workbench project was not found.",
                )),
            },
            other => Err(crate::service::refusal(&other)),
        };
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
        let body = project_list(&projects, page.continuation.is_some());
        let mut entry = String::new();
        let mut scroll = 0;
        loop {
            let (page_size, offset) =
                terminal.paint("Projects", "Select a project", &body, &entry, scroll)?;
            scroll = offset;
            match terminal.read()? {
                Some(Input::Quit | Input::Clear) => return Ok(None),
                Some(Input::Character(ch)) if entry.len() < 64 => entry.push(ch),
                Some(Input::Backspace) => {
                    let _ = entry.pop();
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

fn project_list(projects: &[QueryProject], more: bool) -> String {
    let mut body = if projects.is_empty() {
        format!(
            "No projects are available. Configure a project and its indexed scope first. {}\nF10 exits.",
            service_start_hint()
        )
    } else {
        "Type a project number and press F2. F10 exits.".to_owned()
    };
    for (index, project) in projects.iter().enumerate() {
        let _ = writeln!(body, "\n{}  {}  ({})", index + 1, project.name, project.id);
    }
    if more {
        body.push_str("\nType next and press F2 to see the next catalog page.");
    }
    body
}

#[cfg(test)]
#[test]
fn empty_catalog_explains_the_same_recovery_command() {
    let body = project_list(&[], false);
    assert!(body.contains("Configure a project and its indexed scope"));
    assert!(body.contains("airkctl service start"));
}
