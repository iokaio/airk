// SPDX-License-Identifier: Apache-2.0
//! One-shot CLI projection of the exact native scope selection used by Workbench.
use super::{
    Context, ReadProjection, Selection, VERSION, WindowRoute, call_resolved, fail, json_line, usage,
};
use crate::{
    contract::{ErrorLine, ExitClass},
    workbench::ReadScope,
};
use airk_core::{
    catalog_management::{
        CatalogEntity, CatalogItem, CatalogKind, CatalogPageRequest, MAX_PAGE_BYTES,
    },
    identity::Incarnation,
    index_catalog::{CatalogRevision, IndexDefinition, IndexId, MAX_SELECTION, QueryProjectId},
    service::{ControlMethod, ControlResponse, ToolSelection, WindowScopeSelection},
};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

#[derive(clap::Args)]
pub(super) struct SelectionArgs {
    /// Catalog namespace shown by the index library.
    #[arg(long)]
    namespace: Incarnation,
    /// Exact catalog revision the indexes and sets were selected from.
    #[arg(long)]
    revision: u64,
    /// Selected index ID (repeatable, in the order selected).
    #[arg(long = "index", required = true)]
    indexes: Vec<IndexId>,
    /// Selected index set ID (repeatable, in the order selected).
    #[arg(long = "set", required = true)]
    sets: Vec<QueryProjectId>,
    /// Optionally run a native read under the exact selection.
    #[arg(long)]
    tool: Option<String>,
    /// Complete native tool argument object.
    #[arg(long, requires = "tool", conflicts_with = "args_file")]
    args: Option<String>,
    /// Read the complete native tool argument object from a JSON file.
    #[arg(long, requires = "tool")]
    args_file: Option<PathBuf>,
}

pub(super) fn run(cx: &mut Context, control: PathBuf, request: SelectionArgs) -> u8 {
    let Ok(revision) = CatalogRevision::try_from(request.revision) else {
        return usage(cx, "Invalid catalog revision");
    };
    let arguments =
        match crate::tools::read_arguments(request.args.as_deref(), request.args_file.as_deref()) {
            Ok(arguments) => arguments,
            Err(error) => return usage(cx, &format!("{error:#}")),
        };
    let selection = WindowScopeSelection {
        namespace: request.namespace,
        expected_catalog_revision: revision,
        index_ids: request.indexes,
        project_ids: request.sets,
    };
    run_selected(
        cx,
        control,
        selection,
        request.tool,
        arguments,
        None,
        ReadProjection::Workbench,
    )
}

fn run_selected(
    cx: &mut Context,
    control: PathBuf,
    selection: WindowScopeSelection,
    tool: Option<String>,
    arguments: Map<String, Value>,
    expected_instance: Option<Incarnation>,
    projection: ReadProjection<'_>,
) -> u8 {
    let (window_id, lease, instance) = match crate::service::request_fenced(
        &control,
        ControlMethod::WindowOpen {
            label: "CLI scope selection".into(),
            owner_pid: std::process::id(),
        },
        VERSION,
        expected_instance,
    ) {
        Ok(ControlResponse::WindowOpened {
            window_id,
            lease,
            service_instance,
            ..
        }) => (window_id, lease, service_instance),
        Ok(other) => return fail(cx, &crate::service::refusal(&other)),
        Err(error) => return fail(cx, &error),
    };
    let reply = crate::service::request_fenced(
        &control,
        ControlMethod::WindowScopeGrant {
            window_id,
            lease: lease.clone(),
            selection: selection.clone(),
        },
        VERSION,
        Some(instance),
    );
    let output = match reply {
        Ok(response @ ControlResponse::WindowScopeGranted { .. }) => match tool {
            None => json_line(cx, &response),
            Some(tool) => {
                let mut route = WindowRoute {
                    window_id,
                    lease: lease.clone(),
                    instance,
                    selection: Some(selection),
                    refused: None,
                };
                let mut io = super::Io {
                    read_attempt: cx.io.read_attempt.clone(),
                    stdin: cx.io.stdin,
                    stdout: cx.io.stdout,
                    stderr: cx.io.stderr,
                    full_responses: cx.io.full_responses,
                    window: Some(&mut route),
                };
                let mut scoped = Context {
                    output: cx.output,
                    io: &mut io,
                };
                call_resolved(
                    &mut scoped,
                    control.clone(),
                    ToolSelection::Window {
                        window_id,
                        lease: lease.clone(),
                    },
                    tool,
                    arguments,
                    projection,
                )
            }
        },
        Ok(other) => projection.fail(cx, crate::service::refusal(&other)),
        Err(error) => fail(cx, &error),
    };
    // A one-shot selection does not outlive the invocation. Close the native
    // window even when the grant or read refused, and fence cleanup to its owner.
    let closed = crate::service::request_fenced(
        &control,
        ControlMethod::WindowClose { window_id, lease },
        VERSION,
        Some(instance),
    );
    match (output, closed) {
        (0, Ok(ControlResponse::WindowClosed {})) => 0,
        (0, Ok(other)) => fail(cx, &crate::service::refusal(&other)),
        (0, Err(error)) => fail(cx, &error),
        (code, _) => code,
    }
}

pub(super) fn catalog_scope_error() -> ErrorLine {
    ErrorLine::new(
        ExitClass::Refused,
        "scoped_read_unavailable",
        false,
        "The selected project, index or service registration could not be admitted together.",
    )
}

pub(super) struct CatalogScope {
    pub(super) control: PathBuf,
    pub(super) indexes: Vec<IndexDefinition>,
    pub(super) grant: WindowScopeSelection,
    pub(super) instance: Incarnation,
    project_defaults: bool,
}

struct Catalog<'a> {
    control: &'a Path,
    instance: Incarnation,
    revision: CatalogRevision,
    namespace: Incarnation,
}

impl Catalog<'_> {
    fn request(&self, method: ControlMethod) -> Result<ControlResponse, ErrorLine> {
        crate::service::request_fenced(self.control, method, VERSION, Some(self.instance))
    }

    fn detail(&self, entity: CatalogEntity) -> Result<CatalogItem, ErrorLine> {
        match self.request(ControlMethod::CatalogDetail {
            entity,
            expected_catalog_revision: Some(self.revision),
        })? {
            ControlResponse::CatalogDetail { detail, .. }
                if detail.namespace == self.namespace && detail.revision == self.revision =>
            {
                detail.item.ok_or_else(catalog_scope_error)
            }
            other => Err(crate::service::refusal(&other)),
        }
    }

    fn list(&self, kind: CatalogKind) -> Result<Vec<CatalogItem>, ErrorLine> {
        self.list_filtered(kind, None, None)
    }

    fn list_filtered(
        &self,
        kind: CatalogKind,
        index_id: Option<IndexId>,
        project_id: Option<QueryProjectId>,
    ) -> Result<Vec<CatalogItem>, ErrorLine> {
        let mut request = CatalogPageRequest {
            kind,
            index_id,
            project_id,
            after: None,
            expected_catalog_revision: Some(self.revision),
            limit: MAX_SELECTION,
            max_bytes: MAX_PAGE_BYTES,
        };
        let mut items = Vec::new();
        loop {
            let response = self.request(ControlMethod::CatalogPage {
                request: request.clone(),
            })?;
            let ControlResponse::CatalogPage { page, .. } = response else {
                return Err(crate::service::refusal(&response));
            };
            if page.namespace != self.namespace || page.revision != self.revision {
                return Err(catalog_scope_error());
            }
            items.extend(page.items);
            let Some(cursor) = page.continuation else {
                return Ok(items);
            };
            request.after = Some(cursor);
        }
    }

    fn project(&self, selector: &str) -> Result<QueryProjectId, ErrorLine> {
        if let Ok(id) = selector.parse() {
            return match self.detail(CatalogEntity::Project { id })? {
                CatalogItem::Project(project) => Ok(project.id),
                _ => Err(catalog_scope_error()),
            };
        }
        let mut candidates = self
            .list(CatalogKind::Projects)?
            .into_iter()
            .filter_map(|item| match item {
                CatalogItem::Project(project) if project.name.eq_ignore_ascii_case(selector) => {
                    Some(project.id)
                }
                _ => None,
            });
        let project = candidates.next().ok_or_else(catalog_scope_error)?;
        if candidates.next().is_some() {
            return Err(catalog_scope_error());
        }
        Ok(project)
    }

    fn infer_project(&self, selection: &Selection) -> Result<QueryProjectId, ErrorLine> {
        let folder = selection
            .root
            .canonicalize()
            .map_err(|_| catalog_scope_error())?;
        let mut projects = std::collections::BTreeSet::new();
        for item in self.list(CatalogKind::Indexes)? {
            let CatalogItem::Index(index) = item else {
                return Err(catalog_scope_error());
            };
            if index.tombstone
                || selection
                    .project
                    .is_some_and(|binding| binding != index.backing.binding)
            {
                continue;
            }
            let mut candidates = Vec::new();
            for item in self.list_filtered(CatalogKind::Sources, Some(index.id), None)? {
                let CatalogItem::Source(source) = item else {
                    return Err(catalog_scope_error());
                };
                if !source.enabled {
                    continue;
                }
                let Ok(root) = Path::new(&source.canonical_path).canonicalize() else {
                    continue;
                };
                if let Ok(relative) = folder.strip_prefix(root) {
                    let relative = relative
                        .to_str()
                        .ok_or_else(catalog_scope_error)?
                        .replace('\\', "/");
                    candidates.push((source.id, relative));
                }
            }
            if candidates.is_empty() {
                continue;
            }
            for item in self.list_filtered(CatalogKind::Memberships, Some(index.id), None)? {
                let CatalogItem::Membership(member) = item else {
                    return Err(catalog_scope_error());
                };
                if candidates.iter().any(|(root, relative)| {
                    member
                        .scope
                        .iter()
                        .any(|atom| atom.matches_canonical(*root, relative))
                }) {
                    projects.insert(member.project_id);
                }
            }
        }
        let ids: Vec<_> = projects.into_iter().collect();
        let mut error = catalog_scope_error();
        error.message = match ids.as_slice() {
            [only] => return Ok(*only),
            [] => "This folder is outside the catalog projects. Choose an indexed folder or pass --project.",
            _ => "This folder matches several catalog projects. Pass --project to select one.",
        }
        .into();
        Err(error)
    }

    fn index(&self, selector: &str) -> Result<IndexDefinition, ErrorLine> {
        if let Ok(id) = selector.parse() {
            return match self.detail(CatalogEntity::Index { id })? {
                CatalogItem::Index(index) if !index.tombstone => Ok(index),
                _ => Err(catalog_scope_error()),
            };
        }
        let candidates = self.list(CatalogKind::Indexes)?;
        let mut matches = candidates.into_iter().filter_map(|item| match item {
            CatalogItem::Index(index)
                if !index.tombstone && index.name.eq_ignore_ascii_case(selector) =>
            {
                Some(index)
            }
            _ => None,
        });
        let index = matches.next().ok_or_else(catalog_scope_error)?;
        if matches.next().is_some() {
            return Err(catalog_scope_error());
        }
        Ok(index)
    }
}

pub(super) fn catalog(
    cx: &Context,
    selection: &Selection,
    scope: &ReadScope,
) -> Result<CatalogScope, ErrorLine> {
    catalog_with_root(cx, selection, scope, false)
}

pub(super) fn catalog_with_root(
    cx: &Context,
    selection: &Selection,
    scope: &ReadScope,
    require_root: bool,
) -> Result<CatalogScope, ErrorLine> {
    if cx.io.window.is_some() || !scope.sets.is_empty() || scope.workspace.is_some() {
        return Err(catalog_scope_error());
    }
    let control = super::window_control_path(selection)?;
    catalog_at(control, selection, scope, require_root)?.ok_or_else(catalog_scope_error)
}

/// Default evidence reads use the same catalog grant as Search and Find.
/// A legacy service or an explicit legacy selector keeps its registration route.
pub(super) fn implicit_catalog(
    cx: &mut Context,
    selection: &Selection,
) -> Result<Option<CatalogScope>, u8> {
    if cx.io.window.is_some()
        || selection.catalog_project.is_some()
        || selection.explicit_registration()
    {
        return Ok(None);
    }
    let control = super::control(cx, selection)?;
    catalog_at(control, selection, &ReadScope::default(), false)
        .map(|scope| {
            scope.map(|scope| CatalogScope {
                project_defaults: false,
                ..scope
            })
        })
        .map_err(|error| fail(cx, &error))
}

fn catalog_at(
    control: PathBuf,
    selection: &Selection,
    scope: &ReadScope,
    require_root: bool,
) -> Result<Option<CatalogScope>, ErrorLine> {
    let health = crate::service::request(&control, ControlMethod::Health, VERSION)?;
    let ControlResponse::Health { observation } = health else {
        return Err(crate::service::refusal(&health));
    };
    let Some(clock) = observation.catalog_clock else {
        return Ok(None);
    };
    let catalog = Catalog {
        control: &control,
        instance: observation.instance,
        revision: clock.revision,
        namespace: clock.namespace,
    };
    let project_id = match selection.catalog_project {
        selected if require_root => {
            let inferred = catalog.infer_project(selection)?;
            if selected.is_some_and(|id| id != inferred) {
                return Err(catalog_scope_error());
            }
            Some(inferred)
        }
        Some(id) => Some(id),
        None if scope.indexes.is_empty() && selection.project.is_none() => {
            Some(catalog.infer_project(selection)?)
        }
        None => None,
    };
    let selectors = if scope.indexes.is_empty() {
        let id = project_id.ok_or_else(catalog_scope_error)?;
        catalog
            .list_filtered(CatalogKind::Memberships, None, Some(id))?
            .into_iter()
            .filter_map(|item| match item {
                CatalogItem::Membership(member)
                    if member.project_id == id && !member.scope.is_empty() =>
                {
                    Some(member.index_id.to_string())
                }
                _ => None,
            })
            .collect()
    } else {
        scope.indexes.clone()
    };
    let mut indexes = Vec::with_capacity(selectors.len());
    for selector in selectors {
        let index = catalog.index(&selector)?;
        if let Some(project_id) = project_id {
            let entity = CatalogEntity::Membership {
                project_id,
                index_id: index.id,
            };
            if !matches!(catalog.detail(entity)?, CatalogItem::Membership(member)
                if member.project_id == project_id && member.index_id == index.id && !member.scope.is_empty())
            {
                return Err(catalog_scope_error());
            }
        }
        indexes.push(index);
    }
    if let Some(binding) = selection.project {
        if !scope.indexes.is_empty() && indexes.iter().any(|index| index.backing.binding != binding)
        {
            return Err(catalog_scope_error());
        }
        indexes.retain(|index| index.backing.binding == binding);
    }
    if indexes.is_empty() {
        return Err(catalog_scope_error());
    }
    Ok(Some(CatalogScope {
        control,
        grant: WindowScopeSelection {
            namespace: clock.namespace,
            expected_catalog_revision: clock.revision,
            index_ids: indexes.iter().map(|index| index.id).collect(),
            project_ids: project_id.into_iter().collect(),
        },
        indexes,
        instance: observation.instance,
        project_defaults: true,
    }))
}

pub(super) fn catalog_read(
    cx: &mut Context,
    scope: CatalogScope,
    tool: &str,
    mut arguments: Map<String, Value>,
    projection: ReadProjection<'_>,
) -> u8 {
    use airk_core::workbench_records::reads::{READ_WORK_TOOL, TRAIL_QUERY_TOOL};
    match airk_core::tool_names::operation(tool) {
        // The window grant admits the scope. Help arguments describe release content.
        "help" => {}
        READ_WORK_TOOL | TRAIL_QUERY_TOOL => {
            if arguments.contains_key("index_ids") || arguments.contains_key("project_ids") {
                return fail(cx, &catalog_scope_error());
            }
        }
        _ => {
            let result =
                check_argument_subset(&mut arguments, "index_ids", &scope.grant.index_ids, &[])
                    .and_then(|()| {
                        check_argument_subset(
                            &mut arguments,
                            "project_ids",
                            &scope.grant.project_ids,
                            &[],
                        )
                    });
            if let Err(error) = result {
                return fail(cx, &error);
            }
            // The grant already carries the inferred project. Only a
            // combined projection or an explicit subset needs argument defaults.
            if !scope.grant.project_ids.is_empty()
                && (scope.project_defaults
                    || arguments.contains_key("index_ids")
                    || arguments.contains_key("member_availability"))
            {
                arguments
                    .entry("project_ids")
                    .or_insert_with(|| serde_json::json!(scope.grant.project_ids));
            }
        }
    }
    run_selected(
        cx,
        scope.control,
        scope.grant,
        Some(tool.into()),
        arguments,
        Some(scope.instance),
        projection,
    )
}

pub(super) fn window_read(
    cx: &mut Context,
    selection: &Selection,
    tool: String,
    mut arguments: Map<String, Value>,
    scope: &ReadScope,
    projection: ReadProjection<'_>,
) -> u8 {
    let control = match super::control(cx, selection) {
        Ok(control) => control,
        Err(code) => return code,
    };
    let route = cx.io.window.as_deref().expect("window routed read");
    let selected = ToolSelection::Window {
        window_id: route.window_id,
        lease: route.lease.clone(),
    };
    let Some(admitted) = &route.selection else {
        return projection.fail(cx, catalog_scope_error());
    };
    let catalog = Catalog {
        control: &control,
        instance: route.instance,
        namespace: admitted.namespace,
        revision: admitted.expected_catalog_revision,
    };
    if let Err(error) =
        window_arguments(&catalog, admitted, selection, scope, &tool, &mut arguments)
    {
        return projection.fail(cx, error);
    }
    call_resolved(cx, control, selected, tool, arguments, projection)
}

fn window_arguments(
    catalog: &Catalog<'_>,
    admitted: &WindowScopeSelection,
    selection: &Selection,
    scope: &ReadScope,
    tool: &str,
    arguments: &mut Map<String, Value>,
) -> Result<(), ErrorLine> {
    let mut indexes = scope
        .indexes
        .iter()
        .map(|name| catalog.index(name).map(|index| index.id))
        .collect::<Result<Vec<_>, _>>()?;
    let mut projects = scope
        .sets
        .iter()
        .map(|name| catalog.project(name))
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(workspace) = &scope.workspace {
        if !indexes.is_empty() || !projects.is_empty() {
            return Err(catalog_scope_error());
        }
        let response = catalog.request(ControlMethod::WorkspaceScopeDefaults {})?;
        let ControlResponse::WorkspaceScopeDefaults(defaults) = response else {
            return Err(crate::service::refusal(&response));
        };
        let defaults = airk_core::agent_workspace::WorkspaceDefaults {
            schema: airk_core::agent_workspace::WorkspaceDefaults::SCHEMA,
            namespace: admitted.namespace,
            entries: defaults.entries,
        };
        let entry = defaults
            .matching(workspace)
            .ok_or_else(catalog_scope_error)?;
        indexes.clone_from(&entry.index_ids);
        projects.clone_from(&entry.index_set_ids);
    }
    let project = if tool == "airk_help" && selection.root_explicit {
        let inferred = catalog.infer_project(selection)?;
        if selection.catalog_project.is_some_and(|id| id != inferred) {
            return Err(catalog_scope_error());
        }
        Some(inferred)
    } else {
        selection.catalog_project
    };
    if let Some(project) = project {
        if !projects.is_empty() && projects.iter().any(|id| *id != project) {
            return Err(catalog_scope_error());
        }
        projects = vec![project];
    }
    if let Some(binding) = selection.project {
        let mut matched = Vec::new();
        for id in &admitted.index_ids {
            if matches!(catalog.detail(CatalogEntity::Index { id: *id })?, CatalogItem::Index(index) if !index.tombstone && index.backing.binding == binding)
            {
                matched.push(*id);
            }
        }
        let [id] = matched.as_slice() else {
            return Err(catalog_scope_error());
        };
        if !indexes.is_empty() && indexes.as_slice() != [*id] {
            return Err(catalog_scope_error());
        }
        indexes = matched;
    }
    if tool == "airk_help" {
        if indexes.iter().any(|id| !admitted.index_ids.contains(id))
            || projects.iter().any(|id| !admitted.project_ids.contains(id))
        {
            return Err(catalog_scope_error());
        }
        return Ok(());
    }
    check_argument_subset(arguments, "index_ids", &admitted.index_ids, &indexes)?;
    check_argument_subset(arguments, "project_ids", &admitted.project_ids, &projects)?;
    use airk_core::workbench_records::reads::{READ_WORK_TOOL, TRAIL_QUERY_TOOL};
    if matches!(
        airk_core::tool_names::operation(tool),
        READ_WORK_TOOL | TRAIL_QUERY_TOOL
    ) {
        if airk_core::tool_names::operation(tool) == READ_WORK_TOOL && admitted.index_ids.len() != 1
        {
            return Err(super::workbench::single_index_required());
        }
        // These operations use the lease's full scope. A narrowed scope needs native
        // admission before a record or trail read can use it.
        if arguments.remove("index_ids").is_some() || arguments.remove("project_ids").is_some() {
            return Err(catalog_scope_error());
        }
    }
    if (arguments.contains_key("index_ids") || arguments.contains_key("member_availability"))
        && !arguments.contains_key("project_ids")
    {
        if admitted.project_ids.is_empty() {
            return Err(catalog_scope_error());
        }
        arguments.insert(
            "project_ids".into(),
            serde_json::json!(admitted.project_ids),
        );
    }
    Ok(())
}

fn check_argument_subset<T: serde::Serialize + serde::de::DeserializeOwned + PartialEq>(
    arguments: &mut Map<String, Value>,
    key: &str,
    admitted: &[T],
    selected: &[T],
) -> Result<(), ErrorLine> {
    if selected.iter().any(|id| !admitted.contains(id)) {
        return Err(catalog_scope_error());
    }
    if let Some(raw) = arguments.get(key) {
        let raw: Vec<T> = serde_json::from_value(raw.clone()).map_err(|_| catalog_scope_error())?;
        let ceiling = if selected.is_empty() {
            admitted
        } else {
            selected
        };
        if raw.is_empty() || raw.iter().any(|id| !ceiling.contains(id)) {
            return Err(catalog_scope_error());
        }
    } else if !selected.is_empty() && selected != admitted {
        arguments.insert(
            key.into(),
            serde_json::to_value(selected).map_err(|_| catalog_scope_error())?,
        );
    }
    Ok(())
}
