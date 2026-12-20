// SPDX-License-Identifier: Apache-2.0
//! One-shot CLI projection of the exact native scope selection used by Workbench.
use super::{
    Context, ReadProjection, Selection, VERSION, WindowRoute, call_resolved, fail, json_line, usage,
};
use crate::{
    contract::{ErrorLine, ExitClass},
    service::ServiceControl,
    workbench::ReadScope,
};
use airk_core::{
    agent_workspace::{WorkspaceDefault, WorkspaceDefaults},
    catalog_management::{
        CatalogEntity, CatalogItem, CatalogKind, CatalogPageRequest, CatalogRevisionChanged,
        MAX_PAGE_BYTES,
    },
    identity::Incarnation,
    index_catalog::{
        CatalogRevision, IndexDefinition, IndexId, MAX_SELECTION, QueryProjectId, SourceRootId,
        unique_bounded,
    },
    location_selection::Location,
    service::{ControlMethod, ControlResponse, ToolSelection, WindowScopeSelection},
};
use serde_json::{Map, Value};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

#[derive(clap::Args)]
pub(super) struct SelectionArgs {
    /// Catalog namespace shown by the index library.
    #[arg(long)]
    namespace: Incarnation,
    /// Exact catalog revision the indexes and sets were selected from.
    #[arg(long)]
    revision: u64,
    /// Narrow the chosen sets to these index IDs (repeatable).
    #[arg(long = "index")]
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

pub(super) fn run(cx: &mut Context, control: ServiceControl, request: SelectionArgs) -> u8 {
    let Ok(revision) = CatalogRevision::try_from(request.revision) else {
        return usage(cx, "Invalid catalog revision");
    };
    let arguments =
        match crate::tools::read_arguments(request.args.as_deref(), request.args_file.as_deref()) {
            Ok(arguments) => arguments,
            Err(error) => return usage(cx, &format!("{error:#}")),
        };
    let mut selection = WindowScopeSelection {
        namespace: request.namespace,
        expected_catalog_revision: revision,
        index_ids: request.indexes,
        project_ids: request.sets,
    };
    let instance = if selection.index_ids.is_empty() {
        match expand_selected_sets(&control, &mut selection) {
            Ok(instance) => Some(instance),
            Err(error) => return fail(cx, &error),
        }
    } else {
        None
    };
    run_selected(
        cx,
        control,
        selection,
        request.tool,
        arguments,
        instance,
        ReadProjection::Workbench,
    )
}

fn expand_selected_sets(
    control: &ServiceControl,
    selection: &mut WindowScopeSelection,
) -> Result<Incarnation, ErrorLine> {
    let catalog = catalog_clock(control)?.ok_or_else(catalog_scope_error)?;
    if catalog.namespace != selection.namespace
        || catalog.revision != selection.expected_catalog_revision
    {
        return Err(catalog_revision_changed());
    }
    unique_bounded(&selection.project_ids, MAX_SELECTION).map_err(|_| {
        let mut error = catalog_scope_error();
        error.message = format!("Choose at most {MAX_SELECTION} distinct projects.");
        error
    })?;
    let mut indexes = BTreeSet::new();
    for project in &selection.project_ids {
        catalog.project(&project.to_string())?;
        indexes.extend(catalog.readable_members(*project)?);
        if indexes.len() > MAX_SELECTION {
            let mut error = catalog_scope_error();
            error.message =
                format!("Narrow the scope to at most {MAX_SELECTION} indexes with --index.");
            return Err(error);
        }
    }
    if indexes.is_empty() {
        let mut error = catalog_scope_error();
        error.message = "Open Projects in AIRK Management. Choose a project with a readable index, or open your project and select Add an index.".into();
        return Err(error);
    }
    selection.index_ids = indexes.into_iter().collect();
    Ok(catalog.instance)
}

fn run_selected(
    cx: &mut Context,
    control: ServiceControl,
    selection: WindowScopeSelection,
    tool: Option<String>,
    arguments: Map<String, Value>,
    expected_instance: Option<Incarnation>,
    projection: ReadProjection<'_>,
) -> u8 {
    let (window_id, lease, instance) = match crate::service::request_fenced(
        &control,
        ControlMethod::WindowOpen {
            label: airk_core::service::ONE_SHOT_SCOPE_WINDOW_LABEL.into(),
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
                    grant_anchor: None,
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
        "The selected scope could not be admitted. Choose the evidence scope with --index, --set or --workspace.",
    )
}

pub(super) struct CatalogScope {
    pub(super) control: ServiceControl,
    pub(super) indexes: Vec<IndexDefinition>,
    pub(super) grant: WindowScopeSelection,
    pub(super) instance: Incarnation,
}

fn catalog_revision_changed() -> ErrorLine {
    ErrorLine::new(
        ExitClass::Refused,
        CatalogRevisionChanged::CODE,
        false,
        CatalogRevisionChanged::REFRESH_MESSAGE,
    )
}

fn catalog_pages(
    namespace: Incarnation,
    revision: CatalogRevision,
    kind: CatalogKind,
    index_id: Option<IndexId>,
    project_id: Option<QueryProjectId>,
    mut fetch: impl FnMut(
        CatalogPageRequest,
    ) -> Result<airk_core::catalog_management::CatalogPage, ErrorLine>,
) -> Result<Vec<CatalogItem>, ErrorLine> {
    let mut request = CatalogPageRequest {
        kind,
        index_id,
        project_id,
        after: None,
        expected_catalog_revision: Some(revision),
        limit: MAX_SELECTION,
        max_bytes: MAX_PAGE_BYTES,
    };
    let mut items = Vec::new();
    let mut seen = BTreeSet::new();
    loop {
        let page = fetch(request.clone())?;
        if page.namespace != namespace || page.revision != revision {
            return Err(catalog_revision_changed());
        }
        items.extend(page.items);
        let Some(cursor) = page.continuation else {
            return Ok(items);
        };
        if cursor.namespace != namespace || cursor.revision != revision {
            return Err(catalog_revision_changed());
        }
        if cursor.kind != kind
            || cursor.index_id != index_id
            || cursor.project_id != project_id
            || !seen.insert(cursor.after.clone())
        {
            let mut error = catalog_scope_error();
            error.message = "AIRK could not load the next page of projects and indexes. Open Projects in AIRK Management and choose again.".into();
            return Err(error);
        }
        request.after = Some(cursor);
    }
}

fn readable_project_members(
    project: QueryProjectId,
    items: Vec<CatalogItem>,
) -> Result<Vec<IndexId>, ErrorLine> {
    let mut indexes = Vec::new();
    for item in items {
        match item {
            CatalogItem::Membership(member) if member.project_id == project => {
                if member.includes() {
                    indexes.push(member.index_id);
                }
            }
            _ => return Err(catalog_scope_error()),
        }
    }
    Ok(indexes)
}

struct Catalog<'a> {
    control: &'a ServiceControl,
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
        catalog_pages(
            self.namespace,
            self.revision,
            kind,
            index_id,
            project_id,
            |request| match self.request(ControlMethod::CatalogPage { request })? {
                ControlResponse::CatalogPage { page, .. } => Ok(page),
                other => Err(crate::service::refusal(&other)),
            },
        )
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

    fn readable_members(&self, project_id: QueryProjectId) -> Result<Vec<IndexId>, ErrorLine> {
        readable_project_members(
            project_id,
            self.list_filtered(CatalogKind::Memberships, None, Some(project_id))?,
        )
    }

    fn covering_indexes(
        &self,
        selection: &Selection,
        folder: &Path,
    ) -> Result<Vec<CoveringIndex>, ErrorLine> {
        let mut indexes = Vec::new();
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
            let mut roots = Vec::new();
            for item in self.list_filtered(CatalogKind::Sources, Some(index.id), None)? {
                let CatalogItem::Source(source) = item else {
                    return Err(catalog_scope_error());
                };
                if source.index_id != index.id {
                    return Err(catalog_scope_error());
                }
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
                    roots.push((source.id, relative));
                }
            }
            if !roots.is_empty() {
                indexes.push(CoveringIndex { index, roots });
            }
        }
        Ok(indexes)
    }

    fn covering_projects(
        &self,
        covering: &CoveringIndex,
    ) -> Result<Vec<QueryProjectId>, ErrorLine> {
        let mut projects = BTreeSet::new();
        for item in self.list_filtered(CatalogKind::Memberships, Some(covering.index.id), None)? {
            let CatalogItem::Membership(member) = item else {
                return Err(catalog_scope_error());
            };
            if member.index_id != covering.index.id {
                return Err(catalog_scope_error());
            }
            if covering.roots.iter().any(|(root, relative)| {
                member.covers(&Location {
                    index_id: covering.index.id,
                    source_root_id: *root,
                    path: relative.clone(),
                })
            }) {
                projects.insert(member.project_id);
            }
        }
        Ok(projects.into_iter().collect())
    }

    // Explicit rooted Help and project-specific controls still require
    // a project selection. Ordinary evidence reads use implicit_catalog.
    fn infer_project(&self, selection: &Selection) -> Result<QueryProjectId, ErrorLine> {
        let folder = canonical_folder(selection)?;
        let mut projects = BTreeSet::new();
        for covering in self.covering_indexes(selection, &folder)? {
            projects.extend(self.covering_projects(&covering)?);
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

    fn workspace_defaults(&self) -> Result<WorkspaceDefaults, ErrorLine> {
        let response = self.request(ControlMethod::WorkspaceScopeDefaults {})?;
        let ControlResponse::WorkspaceScopeDefaults(defaults) = response else {
            return Err(crate::service::refusal(&response));
        };
        Ok(WorkspaceDefaults {
            schema: WorkspaceDefaults::SCHEMA,
            namespace: self.namespace,
            entries: defaults.entries,
        })
    }

    fn grant(
        &self,
        indexes: Vec<IndexDefinition>,
        project_ids: Vec<QueryProjectId>,
    ) -> CatalogScope {
        CatalogScope {
            control: self.control.to_owned(),
            grant: WindowScopeSelection {
                namespace: self.namespace,
                expected_catalog_revision: self.revision,
                index_ids: indexes.iter().map(|index| index.id).collect(),
                project_ids,
            },
            indexes,
            instance: self.instance,
        }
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

/// As [`catalog`], at the service `control` already names. Never finds or
/// observes another one.
pub(super) fn catalog_on(
    cx: &Context,
    control: ServiceControl,
    selection: &Selection,
    scope: &ReadScope,
) -> Result<CatalogScope, ErrorLine> {
    if cx.io.window.is_some() {
        return Err(catalog_scope_error());
    }
    catalog_at(control, selection, scope, false)?.ok_or_else(catalog_scope_error)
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
    let control = super::observed_control(selection)?;
    catalog_at(control, selection, scope, require_root)?.ok_or_else(catalog_scope_error)
}

pub(super) fn catalog_for_record_list(
    cx: &Context,
    selection: &Selection,
    scope: &ReadScope,
) -> Result<CatalogScope, ErrorLine> {
    if cx.io.window.is_some() || scope.sets.len() > 1 || scope.workspace.is_some() {
        return Err(catalog_scope_error());
    }
    let control = super::observed_control(selection)?;
    catalog_at(control, selection, scope, false)?.ok_or_else(catalog_scope_error)
}

fn canonical_folder(selection: &Selection) -> Result<PathBuf, ErrorLine> {
    selection
        .root
        .canonicalize()
        .map_err(|_| catalog_scope_error())
}

struct CoveringIndex {
    index: IndexDefinition,
    roots: Vec<(SourceRootId, String)>,
}

pub(super) enum ImplicitScope {
    Window(CatalogScope),
    Workspace {
        control: ServiceControl,
        instance: Incarnation,
        workspace: String,
        default: WorkspaceDefault,
    },
}

impl ImplicitScope {
    pub(super) fn read(
        self,
        cx: &mut Context,
        tool: &str,
        mut arguments: Map<String, Value>,
        projection: ReadProjection<'_>,
    ) -> u8 {
        match self {
            Self::Window(scope) => catalog_read(cx, scope, tool, arguments, projection),
            Self::Workspace {
                control,
                instance,
                workspace,
                ..
            } => {
                // Find has a canonical combined code-evidence projection even
                // when the open default selects a single index.
                if airk_core::tool_names::operation(tool) == "find_code" {
                    arguments
                        .entry("project_ids")
                        .or_insert_with(|| Value::Array(vec![]));
                    arguments
                        .entry("member_availability")
                        .or_insert(Value::String("report".into()));
                }
                super::call_resolved_at(
                    cx,
                    control,
                    ToolSelection::Open {
                        index_ids: vec![],
                        index_set_ids: vec![],
                        workspace: Some(workspace),
                    },
                    tool.into(),
                    arguments,
                    projection,
                    Some(instance),
                )
            }
        }
    }
}

/// CLI evidence and standalone Workbench reads use stored defaults before folder inference.
pub(super) fn implicit_catalog(
    cx: &mut Context,
    selection: &Selection,
) -> Result<Option<ImplicitScope>, u8> {
    if cx.io.window.is_some()
        || selection.catalog_project.is_some()
        || selection.explicit_registration()
    {
        return Ok(None);
    }
    let control = super::control(cx, selection)?;
    folder_scope(&control, selection).map_err(|error| fail(cx, &error))
}

fn folder_scope(
    control: &ServiceControl,
    selection: &Selection,
) -> Result<Option<ImplicitScope>, ErrorLine> {
    let Some(catalog) = catalog_clock(control)? else {
        return Ok(None);
    };
    let folder = canonical_folder(selection)?;
    let defaults = catalog.workspace_defaults()?;
    let plain = super::plain(folder.clone());
    let matched = [folder.as_path(), plain.as_path()]
        .into_iter()
        .filter_map(Path::to_str)
        .filter_map(|path| defaults.matching(path).map(|entry| (path, entry)))
        .max_by_key(|(_, entry)| super::plain(PathBuf::from(&entry.folder)).as_os_str().len());
    if let Some((workspace, default)) = matched {
        return Ok(Some(ImplicitScope::Workspace {
            control: control.to_owned(),
            instance: catalog.instance,
            workspace: workspace.to_owned(),
            default: default.clone(),
        }));
    }
    covering_scope(&catalog, selection, &folder).map(|scope| Some(ImplicitScope::Window(scope)))
}

/// Resolve the default editor route without opening a grant or changing a stored default.
pub(super) fn resolve_folder(cx: &mut Context, selection: &Selection) -> u8 {
    if selection.catalog_project.is_some() || selection.explicit_registration() {
        return usage(
            cx,
            "scope resolve accepts a folder, not an explicit index or project",
        );
    }
    let control = match super::control(cx, selection) {
        Ok(control) => control,
        Err(code) => return code,
    };
    match folder_scope(&control, selection).and_then(|scope| scope.ok_or_else(catalog_scope_error))
    {
        Ok(ImplicitScope::Workspace {
            workspace, default, ..
        }) => json_line(
            cx,
            &serde_json::json!({"workspace": workspace, "default": default}),
        ),
        Ok(ImplicitScope::Window(scope)) => {
            let index = &scope.indexes[0];
            json_line(
                cx,
                &serde_json::json!({
                    "selection": scope.grant,
                    "index_name": index.name,
                    "index_root": index.backing.root,
                }),
            )
        }
        Err(error) => fail(cx, &error),
    }
}

fn covering_scope(
    catalog: &Catalog<'_>,
    selection: &Selection,
    folder: &Path,
) -> Result<CatalogScope, ErrorLine> {
    let mut covering = catalog.covering_indexes(selection, folder)?;
    let mut error = catalog_scope_error();
    match covering.len() {
        0 => {
            error.message = "This folder is outside the catalog indexes. Choose an indexed folder or pass --index.".into();
            error.native = Some(serde_json::json!({"covering_indexes": []}));
            return Err(error);
        }
        1 => {}
        _ => return Err(ambiguous_folder_scope(&covering)),
    }
    let covering = covering.pop().expect("one covering index");
    let projects = catalog.covering_projects(&covering)?;
    if projects.is_empty() {
        error.message = format!(
            "Index \"{}\" ({}) covers this folder, but no project membership covers it. Pass --index or choose an explicit workspace scope.",
            covering.index.name, covering.index.id
        );
        error.native = Some(serde_json::json!({
            "uncovered_index": {"id": covering.index.id, "name": covering.index.name}
        }));
        return Err(error);
    }
    Ok(catalog.grant(vec![covering.index], projects))
}

fn ambiguous_folder_scope(covering: &[CoveringIndex]) -> ErrorLine {
    let mut error = catalog_scope_error();
    let summary = "This folder is covered by several indexes. Pass --index or choose an explicit workspace scope.";
    let labels = covering
        .iter()
        .map(|covering| format!(" \"{}\" ({})", covering.index.name, covering.index.id))
        .collect::<String>();
    error.message =
        if summary.len() + labels.chars().count() <= crate::contract::MAX_ERROR_MESSAGE_CHARS {
            format!("{summary}{labels}")
        } else {
            format!(
                "{summary} Run with --output json for all {} index names and IDs.",
                covering.len()
            )
        };
    error.native = Some(serde_json::json!({
        "covering_indexes": covering.iter().map(|covering| {
            serde_json::json!({"id": covering.index.id, "name": covering.index.name})
        }).collect::<Vec<_>>()
    }));
    error
}

fn catalog_clock(control: &ServiceControl) -> Result<Option<Catalog<'_>>, ErrorLine> {
    let health = crate::service::request(control, ControlMethod::Health, VERSION)?;
    let ControlResponse::Health { observation } = health else {
        return Err(crate::service::refusal(&health));
    };
    Ok(observation.catalog_clock.map(|clock| Catalog {
        control,
        instance: observation.instance,
        revision: clock.revision,
        namespace: clock.namespace,
    }))
}

fn catalog_at(
    control: ServiceControl,
    selection: &Selection,
    scope: &ReadScope,
    require_root: bool,
) -> Result<Option<CatalogScope>, ErrorLine> {
    let Some(catalog) = catalog_clock(&control)? else {
        return Ok(None);
    };
    let selected_project = if let Some(set) = scope.sets.first() {
        let project = catalog.project(set)?;
        if selection.catalog_project.is_some_and(|id| id != project) {
            return Err(catalog_scope_error());
        }
        Some(project)
    } else {
        selection.catalog_project
    };
    let project_id = match selected_project {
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
            .readable_members(id)?
            .into_iter()
            .map(|id| id.to_string())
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
                if member.project_id == project_id && member.index_id == index.id && member.includes())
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
    Ok(Some(
        catalog.grant(indexes, project_id.into_iter().collect()),
    ))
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
            // Project arguments select the canonical combined window read,
            // even when the grant covers a single index.
            if !scope.grant.project_ids.is_empty() {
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
        let defaults = catalog.workspace_defaults()?;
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
        if super::workbench::record_read_requires_single_index(tool, arguments)
            && admitted.index_ids.len() != 1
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

#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::{
        catalog_management::{CatalogCursor, CatalogPage, CatalogSource},
        group_rules::GroupMember,
    };

    #[test]
    fn catalog_walk_rejects_repeated_cursors_and_reports_a_midpage_revision_move() {
        let namespace = Incarnation::from_bytes([11; 16]);
        let revision = CatalogRevision::try_from(7).unwrap();
        let project = QueryProjectId::from_identity(Incarnation::from_bytes([12; 16]));
        let cursor = CatalogCursor {
            kind: CatalogKind::Memberships,
            namespace,
            revision,
            after: "first-membership".into(),
            index_id: None,
            project_id: Some(project),
        };
        for drift in [false, true] {
            let mut requests = 0;
            let error = catalog_pages(
                namespace,
                revision,
                CatalogKind::Memberships,
                None,
                Some(project),
                |request| {
                    requests += 1;
                    assert!(requests <= 2, "walk dispatched after a repeated cursor");
                    assert_eq!(request.expected_catalog_revision, Some(revision));
                    if requests == 2 {
                        assert_eq!(request.after.as_ref(), Some(&cursor));
                    }
                    Ok(CatalogPage {
                        namespace,
                        revision: if requests == 2 && drift {
                            revision.next().unwrap()
                        } else {
                            revision
                        },
                        items: Vec::new(),
                        continuation: Some(cursor.clone()),
                    })
                },
            )
            .unwrap_err();
            assert_eq!(requests, 2);
            if drift {
                assert_eq!(error.code, "catalog_revision_changed");
            } else {
                assert_eq!(error.code, "scoped_read_unavailable");
                assert_eq!(
                    error.message,
                    "AIRK could not load the next page of projects and indexes. Open Projects in AIRK Management and choose again."
                );
            }
        }
    }

    #[test]
    fn project_members_refuse_foreign_or_wrong_kind_rows() {
        let project = QueryProjectId::from_identity(Incarnation::from_bytes([21; 16]));
        let index = IndexId::from_identity(Incarnation::from_bytes([22; 16]));
        let source = SourceRootId::from_identity(Incarnation::from_bytes([23; 16]));
        let member = GroupMember {
            project_id: project,
            index_id: index,
            revision: CatalogRevision::try_from(1).unwrap(),
            rules: Vec::new(),
        };
        assert!(
            readable_project_members(project, vec![CatalogItem::Membership(member.clone())])
                .unwrap()
                .is_empty()
        );
        let foreign = GroupMember {
            project_id: QueryProjectId::from_identity(Incarnation::from_bytes([24; 16])),
            ..member
        };
        for unexpected in [
            CatalogItem::Membership(foreign),
            CatalogItem::Source(CatalogSource {
                id: source,
                index_id: index,
                canonical_path: "/fixture".into(),
                owner: true,
                enabled: true,
                aliases: Vec::new(),
            }),
        ] {
            assert_eq!(
                readable_project_members(project, vec![unexpected])
                    .unwrap_err()
                    .code,
                "scoped_read_unavailable"
            );
        }
    }
}
