// SPDX-License-Identifier: Apache-2.0
//! The terminal's physical owner holds a native W4 selection.

use super::{ErrorLine, SelectedScopeObservation, VERSION, owner_error};
use crate::workbench::broker::WindowAuthority;
use crate::workbench::window::{GrantedScope, LeaseRenewal};
use airk_core::{
    catalog_management::{CatalogEntity, CatalogItem},
    identity::Incarnation,
    index_catalog::{
        CatalogRevision, IndexId, QueryProject, QueryProjectId, ScopeAtom, SourceRootId,
    },
    service::{
        ControlMethod, ControlResponse, ToolResponseMode, ToolSelection, WindowLease,
        WindowScopeSelection,
    },
    usage::ClientFamily,
};
use serde_json::{Map, Value};
use std::{
    collections::BTreeSet,
    path::PathBuf,
    time::{Duration, Instant},
};

pub(super) struct Scope {
    root: PathBuf,
    instance: Incarnation,
    window: Incarnation,
    lease: WindowLease,
    grant: Option<GrantedScope>,
    selection_arguments: Map<String, Value>,
    renewal: Option<LeaseRenewal>,
    refresh_at: Instant,
    last_busy_report: Option<Instant>,
    catalog: Option<ProjectReadScope>,
    explicit_indexes: Option<Vec<IndexId>>,
    #[cfg(test)]
    fixture_search_binding: Option<super::search::SearchBinding>,
    #[cfg(all(test, windows))]
    fixture_catalog_observation: Option<ProjectReadScope>,
}

#[derive(serde::Deserialize)]
pub(super) struct ProjectReadScope {
    namespace: Incarnation,
    catalog_revision: CatalogRevision,
    project_id: QueryProjectId,
    state: String,
    members: Vec<ProjectMember>,
    members_truncated: bool,
}

#[derive(serde::Deserialize)]
struct ProjectMember {
    index_id: IndexId,
    name: Option<String>,
    state: String,
    #[serde(default)]
    roots: Vec<ProjectRoot>,
    #[serde(skip)]
    included: BTreeSet<ScopeAtom>,
    #[serde(skip)]
    policy: Option<airk_core::source_policy::SourcePolicy>,
}

#[derive(PartialEq, Eq, serde::Deserialize)]
struct ProjectRoot {
    id: SourceRootId,
    path: String,
    state: String,
}

impl ProjectMember {
    fn same_reads(&self, other: &Self) -> bool {
        fn policy_paths(
            policy: &Option<airk_core::source_policy::SourcePolicy>,
        ) -> (Option<BTreeSet<&ScopeAtom>>, BTreeSet<ScopeAtom>) {
            policy.as_ref().map_or((None, BTreeSet::new()), |policy| {
                (
                    policy
                        .positive_includes
                        .as_ref()
                        .map(|rules| rules.iter().collect()),
                    policy.denies.iter().map(|rule| rule.atom()).collect(),
                )
            })
        }

        self.state == other.state
            && self.roots == other.roots
            && self.included == other.included
            && policy_paths(&self.policy) == policy_paths(&other.policy)
    }

    fn label(&self) -> String {
        self.name
            .clone()
            .unwrap_or_else(|| self.index_id.to_string())
    }
}

impl ProjectReadScope {
    fn member(&self, index: IndexId) -> Option<&ProjectMember> {
        self.members.iter().find(|member| member.index_id == index)
    }

    fn same_reads(&self, other: &Self) -> bool {
        self.namespace == other.namespace
            && self.project_id == other.project_id
            && self.state == other.state
            && self.members.len() == other.members.len()
            && self.members.iter().all(|member| {
                other
                    .member(member.index_id)
                    .is_some_and(|next| member.same_reads(next))
            })
    }

    fn changes(&self, old: &Self) -> String {
        fn removed_or_added(before: &ProjectReadScope, after: &ProjectReadScope) -> Vec<String> {
            let mut labels = Vec::new();
            for member in &after.members {
                match before.member(member.index_id) {
                    None => labels.push(member.label()),
                    Some(previous) => {
                        for root in &member.roots {
                            if root.state == "present" && !previous.roots.contains(root) {
                                labels.push(root.path.clone());
                            }
                        }
                        let denied = |item: &ProjectMember| -> BTreeSet<ScopeAtom> {
                            item.policy
                                .iter()
                                .flat_map(|p| p.denies.iter().map(|r| r.atom()))
                                .collect()
                        };
                        let allowed = |item: &ProjectMember| -> BTreeSet<ScopeAtom> {
                            item.policy
                                .as_ref()
                                .and_then(|p| p.positive_includes.as_ref())
                                .map_or_else(
                                    || item.included.clone(),
                                    |rules| rules.iter().cloned().collect(),
                                )
                        };
                        for rule in member
                            .included
                            .difference(&previous.included)
                            .chain(allowed(member).difference(&allowed(previous)))
                            .chain(denied(previous).difference(&denied(member)))
                        {
                            let path = member
                                .roots
                                .iter()
                                .find(|root| root.id == rule.source_root_id)
                                .map_or_else(|| member.label(), |root| root.path.clone());
                            labels.push(if rule.path.is_empty() {
                                path
                            } else {
                                format!("{path}/{}", rule.path)
                            });
                        }
                    }
                }
            }
            labels.sort();
            labels.dedup();
            labels
        }

        let list = |items: Vec<String>| {
            if items.is_empty() {
                "none".to_owned()
            } else {
                items.join(", ")
            }
        };
        format!(
            "Project folders or read scope changed.\nAdded: {}\nRemoved: {}",
            list(removed_or_added(old, self)),
            list(removed_or_added(self, old))
        )
    }

    pub(super) fn includes(
        &self,
        indexes: &[IndexId],
        origin: &airk_core::combined_reads::QualifiedOrigin,
    ) -> bool {
        indexes.contains(&origin.index_id)
            && origin.project_ids.contains(&self.project_id)
            && self.member(origin.index_id).is_some_and(|member| {
                member
                    .roots
                    .iter()
                    .any(|root| root.id == origin.source_root_id && root.state == "present")
                    && member.included.iter().any(|rule| {
                        rule.matches_canonical(origin.source_root_id, &origin.source_relative_path)
                    })
                    && member.policy.as_ref().is_none_or(|policy| {
                        policy.allows_canonical(origin.source_root_id, &origin.source_relative_path)
                    })
            })
    }
}

pub(super) struct CatalogRefresh {
    pub project: QueryProject,
    pub indexes: Vec<IndexId>,
    pub changed: Option<String>,
}

pub(super) fn catalog_refusal(error: &ErrorLine) -> bool {
    matches!(
        error.code.as_str(),
        "catalog_revision_changed"
            | "scoped_read_unavailable"
            | "workbench_scope_changed"
            | "workbench_scope_unavailable"
            | "window_scope_not_granted"
            | "scope_refused"
    )
}

impl Scope {
    #[cfg(test)]
    pub(super) fn fixture(root: PathBuf, renew_at: Instant) -> Self {
        Self {
            root,
            instance: Incarnation::from_bytes([1; 16]),
            window: Incarnation::from_bytes([2; 16]),
            lease: WindowLease::from_bytes([3; 32]),
            grant: None,
            selection_arguments: Map::new(),
            renewal: None,
            refresh_at: renew_at,
            last_busy_report: None,
            catalog: None,
            explicit_indexes: None,
            fixture_search_binding: None,
            #[cfg(windows)]
            fixture_catalog_observation: None,
        }
    }

    #[cfg(all(test, windows))]
    pub(super) fn fixture_catalog(&mut self, current: Value, next: Value) {
        self.catalog = Some(serde_json::from_value(current).unwrap());
        self.fixture_catalog_observation = Some(serde_json::from_value(next).unwrap());
    }

    #[cfg(all(test, windows))]
    pub(super) fn fixture_grant(
        &mut self,
        selection: WindowScopeSelection,
        identity: airk_core::identity::Sha256Digest,
    ) {
        self.selection_arguments = Map::from_iter([
            (
                "project_ids".into(),
                serde_json::json!(selection.project_ids),
            ),
            ("index_ids".into(), serde_json::json!(selection.index_ids)),
            ("member_availability".into(), "report".into()),
        ]);
        self.grant = Some(GrantedScope {
            selection,
            identity,
        });
    }

    pub fn open(
        root: PathBuf,
        project: QueryProjectId,
        indexes: Vec<IndexId>,
        explicit_indexes: Option<Vec<IndexId>>,
        returning: Option<(&Scope, &SelectedScopeObservation)>,
    ) -> Result<Self, ErrorLine> {
        let health = crate::service::request(&root, ControlMethod::Health, VERSION)?;
        let ControlResponse::Health { observation } = health else {
            return Err(crate::service::refusal(&health));
        };
        let clock = observation.catalog_clock.ok_or_else(scope_unavailable)?;
        let instance = observation.instance;
        let selection = WindowScopeSelection {
            namespace: clock.namespace,
            expected_catalog_revision: clock.revision,
            index_ids: indexes,
            project_ids: vec![project],
        };
        if let Some((old, original)) = returning
            && (instance != old.instance || old.return_selection(original)? != selection)
        {
            return Err(return_changed());
        }
        let response = crate::service::request_fenced(
            &root,
            ControlMethod::WindowOpen {
                label: "Workbench terminal".into(),
                owner_pid: std::process::id(),
            },
            VERSION,
            Some(instance),
        )?;
        let ControlResponse::WindowOpened {
            window_id,
            lease,
            ttl_ms,
            service_instance,
        } = response
        else {
            return Err(crate::service::refusal(&response));
        };
        if service_instance != instance {
            return Err(scope_unavailable());
        }
        let mut scope = Self {
            root,
            instance,
            window: window_id,
            lease,
            grant: None,
            selection_arguments: Map::new(),
            renewal: None,
            refresh_at: next_renew(ttl_ms),
            last_busy_report: None,
            catalog: None,
            explicit_indexes,
            #[cfg(test)]
            fixture_search_binding: None,
            #[cfg(all(test, windows))]
            fixture_catalog_observation: None,
        };
        scope.renewal = Some(LeaseRenewal::window(
            &scope.root,
            instance,
            window_id,
            &scope.lease,
            ttl_ms,
        )?);
        scope.grant(selection.clone())?;
        // A failed metadata read must never make a future refresh look unchanged.
        scope.catalog = scope.project_read_scope(project).ok().filter(|catalog| {
            catalog.namespace == selection.namespace
                && catalog.catalog_revision == selection.expected_catalog_revision
        });
        #[cfg(feature = "test-i4-fixture")]
        if let Some(path) = std::env::var_os("AIRK_TEST_CONSOLE_WINDOW_OBSERVATIONS") {
            use std::io::Write;
            let record = || -> std::io::Result<()> {
                let mut output = std::fs::OpenOptions::new().append(true).open(path)?;
                writeln!(output, "{}", scope.window)
            };
            record().map_err(|_| {
                owner_error(
                    "fixture_observation_failed",
                    "Could not record the fixture window ID.",
                )
            })?;
        }
        Ok(scope)
    }

    fn grant(&mut self, selection: WindowScopeSelection) -> Result<(), ErrorLine> {
        let response = self.request(ControlMethod::WindowScopeGrant {
            window_id: self.window,
            lease: self.lease.clone(),
            selection: selection.clone(),
        })?;
        let ControlResponse::WindowScopeGranted {
            scope_identity,
            catalog_revision,
            ..
        } = response
        else {
            return Err(crate::service::refusal(&response));
        };
        if catalog_revision != selection.expected_catalog_revision {
            return Err(scope_unavailable());
        }
        self.selection_arguments = Map::from_iter([
            (
                "project_ids".into(),
                serde_json::json!(selection.project_ids),
            ),
            ("index_ids".into(), serde_json::json!(selection.index_ids)),
            ("member_availability".into(), "report".into()),
        ]);
        self.grant = Some(GrantedScope {
            selection,
            identity: scope_identity,
        });
        Ok(())
    }

    fn project_read_scope(&self, project: QueryProjectId) -> Result<ProjectReadScope, ErrorLine> {
        let described = crate::admin::describe_project(&self.root, VERSION, project)?;
        let mut scope: ProjectReadScope =
            serde_json::from_value(described).map_err(|_| scope_unavailable())?;
        if scope.project_id != project || scope.members_truncated {
            return Err(scope_unavailable());
        }
        let response = self.request(ControlMethod::CatalogDetail {
            entity: CatalogEntity::Project { id: project },
            expected_catalog_revision: Some(scope.catalog_revision),
        })?;
        let ControlResponse::CatalogDetail { detail, .. } = response else {
            return Err(crate::service::refusal(&response));
        };
        let Some(CatalogItem::Project(group)) = detail.item else {
            return Err(scope_unavailable());
        };
        if detail.namespace != scope.namespace
            || detail.revision != scope.catalog_revision
            || group.id != project
        {
            return Err(scope_unavailable());
        }
        for member in &mut scope.members {
            let response = self.request(ControlMethod::CatalogDetail {
                entity: CatalogEntity::Membership {
                    project_id: project,
                    index_id: member.index_id,
                },
                expected_catalog_revision: Some(scope.catalog_revision),
            })?;
            let ControlResponse::CatalogDetail { detail, .. } = response else {
                return Err(crate::service::refusal(&response));
            };
            let Some(CatalogItem::Membership(membership)) = detail.item else {
                return Err(scope_unavailable());
            };
            if detail.namespace != scope.namespace
                || detail.revision != scope.catalog_revision
                || membership.project_id != project
                || membership.index_id != member.index_id
            {
                return Err(scope_unavailable());
            }
            member.included = group
                .subtree_atoms(&membership)
                .map_err(|error| {
                    airk_core::group_rules::refusal_code(&error)
                        .map_or_else(scope_unavailable, |code| {
                            owner_error(code, &error.to_string())
                        })
                })?
                .scope
                .into_iter()
                .collect();
            // CatalogDetail fences the policy status against the same project revision.
            // Compare only paths, never the background rebuild or publication.
            if member.roots.is_empty() {
                continue;
            }
            let status = self.request(ControlMethod::CatalogPolicyStatus {
                index_id: member.index_id,
            })?;
            let ControlResponse::CatalogPolicyStatus {
                index_id, snapshot, ..
            } = status
            else {
                return Err(crate::service::refusal(&status));
            };
            let response = self.request(ControlMethod::CatalogDetail {
                entity: CatalogEntity::Index {
                    id: member.index_id,
                },
                expected_catalog_revision: Some(scope.catalog_revision),
            })?;
            let ControlResponse::CatalogDetail { detail, .. } = response else {
                return Err(crate::service::refusal(&response));
            };
            let Some(CatalogItem::Index(index)) = detail.item else {
                return Err(scope_unavailable());
            };
            if detail.namespace != scope.namespace
                || detail.revision != scope.catalog_revision
                || index_id != member.index_id
                || index.id != member.index_id
                || index.tombstone
                || snapshot.as_ref().and_then(|s| s.policy.identity().ok())
                    != index.policy.map(|p| p.digest)
            {
                return Err(scope_unavailable());
            }
            member.policy = snapshot.map(|s| s.policy);
        }
        Ok(scope)
    }

    pub(super) fn refresh_catalog(
        &mut self,
        project: QueryProjectId,
    ) -> Result<Option<CatalogRefresh>, ErrorLine> {
        #[cfg(all(test, windows))]
        if let Some(next) = self.fixture_catalog_observation.take() {
            return self.adopt_catalog(next);
        }
        let next = self.project_read_scope(project)?;
        self.adopt_catalog(next)
    }

    fn adopt_catalog(
        &mut self,
        next: ProjectReadScope,
    ) -> Result<Option<CatalogRefresh>, ErrorLine> {
        let grant = self.grant.as_ref().ok_or_else(scope_unavailable)?;
        if next.namespace != grant.selection.namespace
            || grant.selection.project_ids.as_slice() != [next.project_id]
            || next.catalog_revision < grant.selection.expected_catalog_revision
        {
            return Err(return_changed());
        }
        if next.catalog_revision == grant.selection.expected_catalog_revision {
            self.live_read_grant().map_err(|_| return_changed())?;
            return Ok(None);
        }
        let old = self.catalog.as_ref().ok_or_else(scope_unavailable)?;
        let response = self.request(ControlMethod::CatalogDetail {
            entity: CatalogEntity::Project {
                id: next.project_id,
            },
            expected_catalog_revision: Some(next.catalog_revision),
        })?;
        let ControlResponse::CatalogDetail { detail, .. } = response else {
            return Err(crate::service::refusal(&response));
        };
        let Some(CatalogItem::Project(project)) = detail.item else {
            return Err(scope_unavailable());
        };
        if detail.namespace != next.namespace
            || detail.revision != next.catalog_revision
            || project.id != next.project_id
        {
            return Err(scope_unavailable());
        }
        let same = next.same_reads(old);
        let indexes = if same {
            grant.selection.index_ids.clone()
        } else if let Some(pinned) = &self.explicit_indexes {
            pinned
                .iter()
                .copied()
                .filter(|id| next.member(*id).is_some())
                .collect()
        } else if !project.default_indexes.is_empty() {
            project.default_indexes.clone()
        } else {
            next.members
                .iter()
                .filter(|member| member.state == "catalogued")
                .map(|member| member.index_id)
                .collect()
        };
        if indexes.is_empty() {
            return Err(owner_error(
                "workbench_project_empty",
                "The selected project no longer has a chosen index that can be read. Reopen Workbench to select a project and indexes.",
            ));
        }
        let changed = (!same).then(|| next.changes(old));
        self.grant(WindowScopeSelection {
            namespace: next.namespace,
            expected_catalog_revision: next.catalog_revision,
            index_ids: indexes.clone(),
            project_ids: vec![next.project_id],
        })?;
        self.catalog = Some(next);
        Ok(Some(CatalogRefresh {
            project,
            indexes,
            changed,
        }))
    }

    pub(super) fn catalog(&self) -> Option<&ProjectReadScope> {
        self.catalog.as_ref()
    }

    pub(super) fn index_definition(
        &self,
        index: IndexId,
    ) -> Result<airk_core::index_catalog::IndexDefinition, ErrorLine> {
        use airk_core::catalog_management::{CatalogEntity, CatalogItem};
        let selection = &self.grant.as_ref().ok_or_else(scope_unavailable)?.selection;
        if !selection.index_ids.contains(&index) {
            return Err(scope_unavailable());
        }
        match self.request(ControlMethod::CatalogDetail {
            entity: CatalogEntity::Index { id: index },
            expected_catalog_revision: Some(selection.expected_catalog_revision),
        })? {
            ControlResponse::CatalogDetail { detail, .. }
                if detail.namespace == selection.namespace
                    && detail.revision == selection.expected_catalog_revision =>
            {
                match detail.item {
                    Some(CatalogItem::Index(def)) if def.id == index && !def.tombstone => Ok(def),
                    _ => Err(scope_unavailable()),
                }
            }
            other => Err(crate::service::refusal(&other)),
        }
    }

    pub(super) fn folder_name(&self, path: &str) -> Option<String> {
        let selection = &self.grant.as_ref()?.selection;
        // A name is presentation only. Keep the native folder whenever a single
        // label cannot be established under the current catalog revision.
        let mut names = selection.index_ids.iter().filter_map(|id| {
            let index = self.index_definition(*id).ok()?;
            #[cfg(windows)]
            let matches =
                airk_core::agent_assist::locate::same_path(&index.backing.root, path, false);
            #[cfg(not(windows))]
            let matches = std::path::Path::new(&index.backing.root) == std::path::Path::new(path);
            matches.then_some(index.name)
        });
        let name = names.next()?;
        names.next().is_none().then_some(name)
    }

    pub fn authority(&self) -> WindowAuthority<'_> {
        WindowAuthority {
            instance: self.instance,
            window_id: self.window,
            lease: &self.lease,
            epoch: 0,
            generation: 1,
            scope: self.grant.as_ref(),
            root: Some(&self.root),
            request: None,
        }
    }

    pub(super) fn request(&self, method: ControlMethod) -> Result<ControlResponse, ErrorLine> {
        self.request_until(method, None)
    }

    pub(super) fn request_until(
        &self,
        method: ControlMethod,
        deadline: Option<Instant>,
    ) -> Result<ControlResponse, ErrorLine> {
        if matches!(
            method,
            ControlMethod::Pause { .. }
                | ControlMethod::Enqueue { .. }
                | ControlMethod::ClientRequestPrepare { .. }
                | ControlMethod::ClientRequestSubmit { .. }
        ) {
            return Err(owner_error(
                "workbench_index_management_handoff_required",
                "Open ordinary index management before changing indexing.",
            ));
        }
        crate::service::request_fenced_until(
            &self.root,
            method,
            VERSION,
            Some(self.instance),
            deadline,
        )
    }

    pub fn tool(
        &self,
        tool: &str,
        arguments: Map<String, Value>,
    ) -> Result<ControlResponse, ErrorLine> {
        self.tool_in_window(tool, arguments, self.window, &self.lease)
    }

    fn tool_in_window(
        &self,
        tool: &str,
        arguments: Map<String, Value>,
        window_id: Incarnation,
        lease: &WindowLease,
    ) -> Result<ControlResponse, ErrorLine> {
        self.request(ControlMethod::ToolsCall {
            tool: tool.into(),
            arguments,
            selection: ToolSelection::Window {
                window_id,
                lease: lease.clone(),
            },
            response_mode: ToolResponseMode::Full,
            usage_client: ClientFamily::Cli,
            read_attempt: None,
        })
    }

    /// Read a listed record under a one-index grant without changing the
    /// console's selection. Both grants use the original catalog revision.
    pub(super) fn listed_record(
        &self,
        index: IndexId,
        arguments: Map<String, Value>,
    ) -> Result<ControlResponse, ErrorLine> {
        use airk_core::workbench_records::reads::READ_WORK_TOOL;

        let grant = self.grant.as_ref().ok_or_else(return_changed)?;
        if !grant.selection.index_ids.contains(&index) {
            return Err(return_changed());
        }
        self.live_read_grant()?;
        if grant.selection.index_ids.as_slice() == [index] {
            return self.tool(READ_WORK_TOOL, arguments);
        }

        let response = self.request(ControlMethod::WindowOpen {
            label: "Workbench record".into(),
            owner_pid: std::process::id(),
        })?;
        let ControlResponse::WindowOpened {
            window_id,
            lease,
            service_instance,
            ..
        } = response
        else {
            return Err(crate::service::refusal(&response));
        };
        let result = (|| {
            if service_instance != self.instance {
                return Err(return_changed());
            }
            let selection = WindowScopeSelection {
                index_ids: vec![index],
                ..grant.selection.clone()
            };
            let response = self.request(ControlMethod::WindowScopeGrant {
                window_id,
                lease: lease.clone(),
                selection,
            })?;
            match response {
                ControlResponse::WindowScopeGranted {
                    catalog_revision, ..
                } if catalog_revision == grant.selection.expected_catalog_revision => {
                    self.tool_in_window(READ_WORK_TOOL, arguments, window_id, &lease)
                }
                ControlResponse::WindowScopeGranted { .. } => Err(return_changed()),
                other => Err(crate::service::refusal(&other)),
            }
        })();
        let closed = self.request(ControlMethod::WindowClose { window_id, lease });
        let result = result?;
        let closed = closed?;
        if !matches!(closed, ControlResponse::WindowClosed {}) {
            return Err(crate::service::refusal(&closed));
        }
        self.live_read_grant()?;
        Ok(result)
    }

    pub(super) fn release_help(
        &self,
        arguments: Map<String, Value>,
    ) -> Result<ControlResponse, ErrorLine> {
        self.request(ControlMethod::ToolsCall {
            tool: "airk_help".into(),
            arguments,
            selection: ToolSelection::Unselected,
            response_mode: ToolResponseMode::Full,
            usage_client: ClientFamily::Cli,
            read_attempt: None,
        })
    }

    pub fn search(
        &self,
        query: &str,
        cursor: Option<String>,
    ) -> Result<ControlResponse, ErrorLine> {
        // Explicit selectors request ranked, provenance-bearing rows for singleton windows too.
        let mut arguments = self.selection_arguments.clone();
        arguments.insert("query".into(), Value::String(query.to_owned()));
        // Match the default `airk search` byte budget, including on continuations.
        arguments.insert("max_bytes".into(), 8192.into());
        if let Some(cursor) = cursor {
            arguments.insert("cursor".into(), Value::String(cursor));
        }
        self.tool("airk_search", arguments)
    }

    pub(super) fn complete_passage(
        &self,
        passage: &super::search::Passage,
        max_bytes: u32,
    ) -> Option<super::search::Passage> {
        let lines = passage.line_range()?;
        let origin = &passage.origin;
        // Force the existing combined read, including for a single-index window,
        // so the result proves the originating index, source root and publication.
        let args = serde_json::json!({
            "project_ids": origin.project_ids,
            "index_ids": [origin.index_id],
            "origin_publication": origin.publication.token,
            "path": passage.hit.citation.path,
            "revision": origin.publication.token,
            "known_hash": passage.hit.citation.content_hash,
            "follow_moves": false,
            "start_line": lines.first,
            "end_line": lines.last,
            "max_bytes": max_bytes
        });
        let response = self
            .tool("airk_read_file", super::native_arguments(args).ok()?)
            .ok()?;
        let ControlResponse::ToolResult { result } = response else {
            return None;
        };
        if result["isError"] == true {
            return None;
        }
        let body = super::super::super::native_body(&result);
        let page = super::search::SearchPage::read("", &body)?;
        let [complete]: [_; 1] = page.passages.try_into().ok()?;
        (complete.origin == *origin
            && complete.line_range() == Some(lines)
            && complete.hit.citation.path == passage.hit.citation.path
            && complete.hit.citation.content_hash == passage.hit.citation.content_hash
            && !complete.hit.truncated
            && complete.hit.text.len() <= max_bytes as usize
            && complete.hit.text.lines().count() == (lines.last - lines.first + 1) as usize)
            .then_some(complete)
    }

    pub(super) fn return_selection(
        &self,
        original: &SelectedScopeObservation,
    ) -> Result<WindowScopeSelection, ErrorLine> {
        // The ordinary index job can publish a new revision. The original window,
        // catalog revision, resolved scope and complete membership must still match.
        let live = self.observe().map_err(|_| return_changed())?;
        let grant = self.grant.as_ref().ok_or_else(return_changed)?;
        if &live != original || !grant.matches(original) {
            return Err(return_changed());
        }
        Ok(grant.selection.clone())
    }

    /// Read the live W4 catalog, which does not open member publications.
    fn grant_page(
        &self,
        grant: &GrantedScope,
        cursor: Option<&str>,
        expected: Option<&super::search::SearchBinding>,
    ) -> Result<Value, ErrorLine> {
        let [project] = grant.selection.project_ids.as_slice() else {
            return Err(return_changed());
        };
        let mut args = serde_json::json!({"view":"indexes","project_id":project,"limit":32});
        // Singleton discovery ordinarily returns the index's frozen observation.
        // The indexes view with watch state reads the live catalog for singleton windows too.
        if grant.selection.index_ids.len() == 1 {
            args["include_watch"] = true.into();
        }
        if let Some(cursor) = cursor {
            args["cursor"] = cursor.into();
        }
        let response = self.tool("airk_query_scope", super::native_arguments(args)?)?;
        let ControlResponse::ToolResult { result } = response else {
            return Err(crate::service::refusal(&response));
        };
        let body = super::super::super::native_body(&result);
        if result["isError"] == true {
            return Err(super::super::super::native_read_failure(&body));
        }
        let selected: SelectedScopeObservation =
            serde_json::from_value(body["selection"].clone()).map_err(|_| scope_unavailable())?;
        if body["schema"] != "airk.query-scope/1"
            || body["view"] != "indexes"
            || !grant.matches(&selected)
            || expected.is_some_and(|binding| {
                selected != binding.scope
                    || body["scope_identity"] != serde_json::json!(binding.authority())
            })
        {
            return Err(return_changed());
        }
        Ok(body.into_owned())
    }

    pub(super) fn confirm_read_scope(
        &self,
        binding: &super::search::SearchBinding,
        passages: &[super::search::Passage],
    ) -> Result<(), ErrorLine> {
        let grant = self
            .grant
            .as_ref()
            .filter(|g| g.matches(&binding.scope))
            .ok_or_else(return_changed)?;
        let mut pending: Vec<_> = passages.iter().collect();
        let mut seen = std::collections::BTreeSet::new();
        let mut cursor = None;
        loop {
            let page = self.grant_page(grant, cursor.as_deref(), Some(binding))?;
            if pending.is_empty() {
                return Ok(());
            }
            for row in page["items"].as_array().ok_or_else(scope_unavailable)? {
                let member: airk_core::index_catalog::Membership =
                    serde_json::from_value(row["membership"]["membership"].clone())
                        .map_err(|_| scope_unavailable())?;
                if row["index_id"] != serde_json::json!(member.index_id)
                    || !grant.selection.project_ids.contains(&member.project_id)
                    || !grant.selection.index_ids.contains(&member.index_id)
                    || member.validate().is_err()
                {
                    return Err(scope_unavailable());
                }
                for passage in pending
                    .iter()
                    .filter(|p| p.origin.index_id == member.index_id)
                {
                    if !member.scope.iter().any(|atom| {
                        atom.matches_canonical(
                            passage.origin.source_root_id,
                            &passage.origin.source_relative_path,
                        )
                    }) {
                        return Err(outside_read_scope());
                    }
                }
                pending.retain(|p| p.origin.index_id != member.index_id);
            }
            if pending.is_empty() {
                return Ok(());
            }
            let next = page["cursor"]
                .as_str()
                .filter(|s| seen.insert((*s).to_owned()))
                .ok_or_else(outside_read_scope)?;
            cursor = Some(next.to_owned());
        }
    }

    pub(super) fn live_read_grant(&self) -> Result<(), ErrorLine> {
        let grant = self.grant.as_ref().ok_or_else(return_changed)?;
        self.grant_page(grant, None, None).map(drop)
    }

    pub fn observe(&self) -> Result<SelectedScopeObservation, ErrorLine> {
        self.search_binding().map(|binding| binding.scope)
    }

    #[cfg(test)]
    pub(super) fn use_search_binding_fixture(&mut self, binding: super::search::SearchBinding) {
        self.fixture_search_binding = Some(binding);
    }

    pub fn search_binding(&self) -> Result<super::search::SearchBinding, ErrorLine> {
        #[cfg(test)]
        if let Some(binding) = &self.fixture_search_binding {
            return Ok(binding.clone());
        }
        // Require the combined owner even for one index. The singleton
        // discovery projection does not carry SelectedScopeObservation.
        // Use the admitted selection, independent of individual status reads.
        let response = self.tool("airk_status", self.selection_arguments.clone())?;
        let ControlResponse::ToolResult { result } = response else {
            return Err(crate::service::refusal(&response));
        };
        let body = super::super::super::native_body(&result);
        if result["isError"] == true {
            let error = &body["error"];
            let code = error["code"].as_str();
            let observation_timed_out = code == Some("combined_status_timeout")
                && error["stage"] == "observation"
                && error["fresh_brokerage_required"] == true;
            if observation_timed_out || code == Some(airk_core::agent_scope::SCOPE_UNAVAILABLE) {
                // Corpus Status refuses partial roots. Confirm the actual live
                // window grant through the catalog before retaining a scope
                // without a verified publication observation.
                let grant = self.grant.as_ref().ok_or_else(return_changed)?;
                let page = self.grant_page(grant, None, None)?;
                return super::search::SearchBinding::unverified_catalog(&page)
                    .ok_or_else(scope_unavailable);
            }
            if matches!(
                code,
                Some(
                    "combined_plan_deadline_exhausted"
                        | "member_deadline_exhausted"
                        | "member_observation_unavailable"
                        | "combined_read_unavailable"
                )
            ) {
                self.live_read_grant()?;
                let mut error = super::ErrorLine::new(
                    super::ExitClass::Refused,
                    airk_core::workbench_admission::PUBLICATION_UNVERIFIED,
                    true,
                    "Could not confirm the selected indexes are current. Try again.",
                );
                error.native = Some(body.into_owned());
                return Err(error);
            }
            return Err(super::super::super::native_read_failure(&body));
        }

        let binding = super::search::SearchBinding::read(&body).ok_or_else(scope_unavailable)?;
        if !self
            .grant
            .as_ref()
            .is_some_and(|grant| grant.matches(&binding.scope))
        {
            return Err(owner_error(
                "workbench_scope_changed",
                "The window scope changed. Search again.",
            ));
        }
        Ok(binding)
    }

    pub(super) fn live_reconnect_scope(
        &self,
        control: &std::path::Path,
    ) -> Result<Option<SelectedScopeObservation>, ErrorLine> {
        let health = crate::service::request(control, ControlMethod::Health, VERSION)?;
        let ControlResponse::Health { observation } = health else {
            return Err(crate::service::refusal(&health));
        };
        if observation.instance != self.instance {
            return Ok(None);
        }
        match self.request(ControlMethod::WindowRenew {
            window_id: self.window,
            lease: self.lease.clone(),
            connection_class: None,
        })? {
            ControlResponse::WindowRenewed { .. } => self.observe().map(Some),
            ControlResponse::Failure { code } if code == "window_unknown" => Ok(None),
            other => Err(crate::service::refusal(&other)),
        }
    }

    pub(super) fn report_busy(&mut self) {
        let now = Instant::now();
        if self
            .last_busy_report
            .is_none_or(|at| now.duration_since(at) >= Duration::from_secs(30))
        {
            self.last_busy_report = Some(now);
            let _ = self.report_connection(Some(
                airk_core::service::WindowConnectionClass::OwnerReplyTimeout,
            ));
        }
    }

    pub fn renewal_due(&self) -> bool {
        Instant::now() >= self.refresh_at
    }

    pub fn renew(&mut self) -> Result<(), ErrorLine> {
        if self.renewal_due() {
            self.refresh_at = next_renew(30_000);
        }
        self.renewal.as_ref().map_or(Ok(()), LeaseRenewal::check)
    }

    pub(super) fn report_connection(
        &mut self,
        connection_class: Option<airk_core::service::WindowConnectionClass>,
    ) -> Result<(), ErrorLine> {
        let response = self.request(ControlMethod::WindowRenew {
            window_id: self.window,
            lease: self.lease.clone(),
            connection_class,
        })?;
        let ControlResponse::WindowRenewed { ttl_ms } = response else {
            return Err(crate::service::refusal(&response));
        };
        self.refresh_at = next_renew(ttl_ms);
        Ok(())
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        drop(self.renewal.take());
        let _ = self.request(ControlMethod::WindowClose {
            window_id: self.window,
            lease: self.lease.clone(),
        });
    }
}

fn next_renew(ttl_ms: u64) -> Instant {
    Instant::now() + Duration::from_millis(ttl_ms.clamp(1, 30_000) / 3)
}

pub(super) fn return_changed() -> ErrorLine {
    owner_error(
        "workbench_scope_changed",
        "The original window scope is no longer current. Reopen the project and select its indexes before searching again.",
    )
}

fn outside_read_scope() -> ErrorLine {
    owner_error(
        "workbench_search_out_of_scope",
        "The returned source is outside the live window grant.",
    )
}

fn scope_unavailable() -> ErrorLine {
    owner_error(
        "workbench_scope_unavailable",
        "The service did not admit the terminal's selected Workbench scope.",
    )
}

#[cfg(all(test, windows))]
#[tokio::test]
async fn catalog_refresh_keeps_an_explicit_index_and_never_installs_an_older_revision()
-> anyhow::Result<()> {
    use airk_core::catalog_management::CatalogDetail;
    use airk_core::identity::Sha256Digest;
    use airk_core::index_catalog::CatalogCapabilities;
    use airk_core::service::ControlRequest;
    use airk_ipc::endpoint::{Listener, endpoint, prepare_root, read_message, write_message};
    use serde_json::json;

    let project: QueryProjectId = "prj_11111111111111111111111111111111".parse()?;
    let index: IndexId = "idx_22222222222222222222222222222222".parse()?;
    let added: IndexId = "idx_33333333333333333333333333333333".parse()?;
    let namespace = Incarnation::from_bytes([8; 16]);
    let revision = CatalogRevision::INITIAL;
    let next_revision = revision.next()?;
    let after_addition = next_revision.next()?;
    let initial = json!({
        "namespace": namespace, "catalog_revision": revision, "project_id": project,
        "name": "Old name", "state": "catalogued", "members_truncated": false,
        "members": [{"index_id": index, "name": "Notes", "state": "catalogued", "roots": [{
            "id": "src_44444444444444444444444444444444", "path": "Fixture notes", "state": "present"
        }]}]
    });
    let mut renamed = initial.clone();
    renamed["name"] = "New name".into();
    renamed["catalog_revision"] = json!(next_revision);
    let mut wider = renamed.clone();
    wider["catalog_revision"] = json!(after_addition);
    wider["members"].as_array_mut().unwrap().push(json!({
        "index_id": added, "name": "Other notes", "state": "catalogued"
    }));

    let temp = tempfile::tempdir()?;
    let root = temp.path().join("control");
    prepare_root(&root)?;
    let mut server = Listener::bind(&endpoint(&root, "control")?)?;
    let client = tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        let mut scope = Scope::fixture(root, Instant::now());
        scope.fixture_grant(
            WindowScopeSelection {
                namespace,
                expected_catalog_revision: revision,
                index_ids: vec![index],
                project_ids: vec![project],
            },
            Sha256Digest::from_bytes([1; 32]),
        );
        scope.catalog = Some(serde_json::from_value(initial)?);
        scope.explicit_indexes = Some(vec![index]);
        let equal = scope
            .adopt_catalog(serde_json::from_value(renamed.clone())?)
            .unwrap()
            .unwrap();
        assert!(equal.changed.is_none());
        assert_eq!(equal.project.name, "New name");
        assert_eq!(equal.indexes, [index]);
        let changed = scope
            .adopt_catalog(serde_json::from_value(wider)?)
            .unwrap()
            .unwrap();
        assert!(changed.changed.unwrap().contains("Added: Other notes"));
        assert_eq!(changed.indexes, [index]);
        assert!(
            scope
                .adopt_catalog(serde_json::from_value(renamed)?)
                .is_err()
        );
        assert_eq!(
            scope.catalog.as_ref().unwrap().catalog_revision,
            after_addition
        );
        drop(scope);
        drop(temp);
        Ok(())
    });

    for expected in [next_revision, after_addition] {
        for read_project in [true, false] {
            let mut stream = server.accept().await?;
            let wait = Duration::from_secs(4);
            let request: ControlRequest = read_message(&mut stream, wait).await?.unwrap();
            let response = match request.method {
                ControlMethod::CatalogDetail {
                    entity: CatalogEntity::Project { id },
                    expected_catalog_revision,
                } if read_project => {
                    assert_eq!(id, project);
                    assert_eq!(expected_catalog_revision, Some(expected));
                    ControlResponse::CatalogDetail {
                        detail: CatalogDetail {
                            namespace,
                            revision: expected,
                            item: Some(CatalogItem::Project(QueryProject {
                                id: project,
                                name: "New name".into(),
                                definition_revision: expected,
                                scope_revision: expected,
                                defaults_revision: expected,
                                default_indexes: vec![added],
                                group: Default::default(),
                                description: None,
                            })),
                        },
                        capabilities: CatalogCapabilities {
                            maximum_registry_schema: 1,
                            authority_contract: 1,
                            policy_contract: 1,
                            reference_refresh_contract: None,
                            production_activation_enabled: true,
                        },
                    }
                }
                ControlMethod::WindowScopeGrant { selection, .. } if !read_project => {
                    assert_eq!(selection.expected_catalog_revision, expected);
                    assert_eq!(selection.index_ids, [index]);
                    assert_eq!(selection.project_ids, [project]);
                    ControlResponse::WindowScopeGranted {
                        scope_identity: Sha256Digest::from_bytes([u64::from(expected) as u8; 32]),
                        catalog_revision: expected,
                        expires_at_ms: 100,
                    }
                }
                _ => panic!("unexpected catalog refresh request"),
            };
            write_message(&mut stream, &response, wait).await?;
        }
    }
    let mut stream = server.accept().await?;
    let wait = Duration::from_secs(4);
    let request: ControlRequest = read_message(&mut stream, wait).await?.unwrap();
    assert!(matches!(request.method, ControlMethod::WindowClose { .. }));
    write_message(&mut stream, &ControlResponse::WindowClosed {}, wait).await?;
    client.await??;
    Ok(())
}

#[cfg(all(test, windows))]
#[tokio::test]
async fn console_paints_search_notice_and_sends_w2_before_the_held_read_replies()
-> anyhow::Result<()> {
    use super::PAGE_TITLES;
    use super::terminal::{Screen, before_read, plain_test_frame};
    use std::sync::{Arc, mpsc};
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("control");
    let mut scope = Scope::fixture(root.clone(), Instant::now());
    scope.renewal = Some(
        LeaseRenewal::window(&root, scope.instance, scope.window, &scope.lease, 30_000).unwrap(),
    );
    let scope = Arc::new(scope);
    let call = scope.clone();
    let tick = scope.renewal.as_ref().unwrap().tick_handle();
    let (painted, notice) = mpsc::channel();
    crate::workbench::window::renewal_test::while_reading(
        &root,
        || {
            // The service has received the real request and still holds its reply.
            let frame: String = notice.try_recv().expect("notice painted before IPC");
            assert!(frame.contains("Searching…"));
            assert!(!frame.contains("Indexed passages"));
            tick();
        },
        move || {
            let pending = Screen::new(
                PAGE_TITLES.search,
                "Field notes",
                "Workbench",
                super::command_notice("/search relay"),
            );
            before_read(
                &pending,
                |screen| {
                    painted
                        .send(plain_test_frame(screen, "/search relay"))
                        .unwrap();
                    Ok(())
                },
                || call.search("relay", None),
            )?
        },
        move || drop(scope),
    )
    .await
}

#[cfg(all(test, windows))]
#[tokio::test]
async fn down_keeps_the_passage_list_visible_during_scope_check() -> anyhow::Result<()> {
    use super::PAGE_TITLES;
    use super::terminal::{Event, Input, Screen, plain_test_frame};
    use std::sync::{Arc, Mutex};

    let temp = tempfile::tempdir()?;
    let root = temp.path().join("control");
    let mut scope = Scope::fixture(root.clone(), Instant::now());
    scope.renewal = Some(
        LeaseRenewal::window(&root, scope.instance, scope.window, &scope.lease, 30_000).unwrap(),
    );
    let scope = Arc::new(scope);
    let call = scope.clone();
    let tick = scope.renewal.as_ref().unwrap().tick_handle();
    let list = Screen::new(
        PAGE_TITLES.search,
        "Field notes",
        "Indexed passages",
        "1. Power relay\n2. Relay timing",
    );
    let frame = Arc::new(Mutex::new(plain_test_frame(&list, "")));
    let screen = frame.clone();
    crate::workbench::window::renewal_test::while_reading(
        &root,
        || {
            // The service holds the scope request. The list must still be painted.
            let frame = frame.lock().unwrap();
            assert!(frame.contains("1. Power relay"));
            assert!(frame.contains("2. Relay timing"));
            assert!(!frame.contains("Checking project scope…"));
            tick();
        },
        move || {
            let pending = Screen::new(
                PAGE_TITLES.search,
                "Field notes",
                "Workbench",
                "Checking project scope…",
            );
            let event = Event::Key(Input::Down);
            assert!(event.checks_scope());
            event.before_scope_check(
                Some(&pending),
                |pending| {
                    *screen.lock().unwrap() = plain_test_frame(pending, "");
                    Ok(())
                },
                || call.tool("airk_status", call.selection_arguments.clone()),
            )?
        },
        move || drop(scope),
    )
    .await
}
