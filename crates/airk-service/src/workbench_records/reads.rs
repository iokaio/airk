// SPDX-License-Identifier: Apache-2.0
//! Canonical service-owned Workbench reads for admitted native selections.

mod cursor;
mod list;
mod trail;
mod work;

pub(crate) use list::ListMembers;

use super::{bind, policy};
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    index_catalog::{IndexId, SourceRootId},
    service::ControlResponse,
    workbench_records::{
        Observation, WitnessReference, WorkbenchId, reads::*, trail_management::*,
    },
};
use airk_mcp::read_attempt::ReadAttemptContext;
use airk_store::service::workbench_records::ReadSnapshot;
use anyhow::{Result, anyhow, bail};
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Mutex,
};

pub(crate) fn is_read(tool: &str) -> bool {
    matches!(
        airk_core::tool_names::operation(tool),
        TRAIL_QUERY_TOOL | READ_WORK_TOOL | TRAIL_SESSIONS_TOOL
    )
}

pub(crate) fn not_indexed(args: Map<String, Value>) -> Result<Value> {
    let query: TrailQuery = serde_json::from_value(Value::Object(args))?;
    let bounds = query.validate()?;
    let result = if query.cursor.is_some() {
        TrailQueryResult::new(TrailQueryOutcome::Refused(ReadRefusal::CursorExpired))
    } else {
        TrailQueryResult::from_page(trail::empty_page(
            None,
            airk_core::workbench_records::Capture::Outline,
        ))
    };
    if bounds.fits(&result) {
        return Ok(serde_json::to_value(result)?);
    }

    let required_bytes = u32::try_from(serde_json::to_vec(&result)?.len())?;
    Ok(serde_json::to_value(TrailQueryResult::new(
        TrailQueryOutcome::Refused(ReadRefusal::ByteLimit {
            required_bytes: Some(required_bytes),
        }),
    ))?)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Caller {
    Loopback,
    Browser,
    BrowserDetail(WorkReadRef),
    Owner,
    OwnerWindow(Incarnation),
}

impl Caller {
    fn is_owner(self) -> bool {
        matches!(self, Self::Owner | Self::OwnerWindow(_))
    }

    pub(crate) fn can_browse_project(self) -> bool {
        self == Self::Browser || self.is_owner()
    }
}

pub(crate) struct Scope {
    pub instance: Incarnation,
    pub identity: Sha256Digest,
    pub index: IndexId,
    pub roots: BTreeSet<SourceRootId>,
    pub trail_members: std::collections::BTreeMap<IndexId, TrailMember>,
    pub exact_mcp_session: bool,
    pub current: Option<LiveSession>,
    pub list_project: Option<ListMembers>,
}

pub(crate) struct TrailMember {
    pub backing: airk_core::service::ProjectRegistration,
    pub roots: Vec<airk_core::catalog_management::CatalogSource>,
    pub whole_roots: BTreeSet<SourceRootId>,
    pub paths: Option<Vec<airk_core::index_catalog::ScopeAtom>>,
}

impl TrailMember {
    fn allows_path(&self, root: SourceRootId, path: &str, mcp: bool) -> bool {
        self.roots.iter().any(|source| source.id == root)
            && (self.whole_roots.contains(&root)
                || (mcp
                    && self.paths.as_ref().is_some_and(|paths| {
                        paths.iter().any(|atom| atom.matches_canonical(root, path))
                    })))
    }

    fn fully_admitted(&self) -> bool {
        !self.roots.is_empty()
            && self
                .roots
                .iter()
                .all(|root| self.whole_roots.contains(&root.id))
    }
}

pub(crate) struct LiveSession {
    pub id: WorkbenchId,
    pub client: ClientCoverage,
}

impl Scope {
    fn bind_cursor(&self, selector_digest: Sha256Digest) -> CursorScope {
        CursorScope {
            service_instance: self.instance,
            scope_id: self.identity,
            index_id: self.index,
            roots: self.roots.clone(),
            selector_digest,
        }
    }
}

fn witness_reader<'a>(
    snapshot: &'a ReadSnapshot<'_>,
    scope: &'a Scope,
    live: &'a impl Fn() -> Result<()>,
) -> impl FnMut(IndexId, &WitnessReference) -> Result<bool> + 'a {
    let mut publications = BTreeMap::new();
    move |index, reference| {
        live()?;
        if !scope
            .trail_members
            .get(&index)
            .is_some_and(TrailMember::fully_admitted)
            || scope
                .list_project
                .as_ref()
                .is_some_and(|members| members.get(&index).is_none_or(|member| !member.whole_index))
        {
            return Ok(false);
        }
        let Some(row) = snapshot.retained_event(index, reference.event_id)? else {
            return Ok(false);
        };
        if row.retention.expired_at(snapshot.now_ms)
            || matches!(
                row.event,
                Observation::CaseWitness(_) | Observation::McpRead(_)
            )
        {
            return Ok(false);
        }
        Ok(row.event.locators().iter().all(|source| {
            scope.list_project.as_ref().is_none_or(|members| {
                members
                    .get(&source.index_id)
                    .is_some_and(|member| member.includes_locator(source))
            }) && trail::check_source(scope, source, false, &mut publications).is_ok()
        }))
    }
}

pub(crate) struct Owner {
    cursors: cursor::Codec,
    disclosure: Mutex<policy::Policy>,
}

impl Owner {
    pub fn new() -> Result<Self> {
        Ok(Self {
            cursors: cursor::Codec::new()?,
            disclosure: Mutex::new(policy::Policy::default()),
        })
    }

    pub(crate) fn catalog_trail_sessions(
        &self,
        control: &Path,
        scope: &Scope,
        query: TrailSessionsQuery,
        gate: &airk_catalog_control::catalog_admission::NativeCatalogAdmission,
        ticket: airk_catalog_control::catalog_admission::IssueTicket,
        check_budget: &impl Fn() -> Result<()>,
    ) -> Result<TrailSessionsPage> {
        gate.with_issue(ticket, || {
            self.trail_sessions(control, scope, query, check_budget)
        })?
    }

    fn trail_sessions(
        &self,
        control: &Path,
        scope: &Scope,
        query: TrailSessionsQuery,
        live: &impl Fn() -> Result<()>,
    ) -> Result<TrailSessionsPage> {
        bind(control)?.read_snapshot(|snapshot| trail::sessions(&snapshot, scope, query, live))
    }

    pub fn policy(&self, full_text: Option<bool>) -> Result<ControlResponse> {
        let mut policy = self
            .disclosure
            .lock()
            .map_err(|_| anyhow!("Workbench policy unavailable"))?;
        let settings = airk_core::agent_assist::settings::store()
            .ok_or_else(|| anyhow!("AgentSettings unavailable"))?;
        policy.observe(settings.loopback_full_text())?;
        if let Some(enabled) = full_text {
            settings
                .set_loopback_full_text(enabled)
                .map_err(|(code, _)| anyhow!(code))?;
        }
        let resolved = policy.observe(settings.loopback_full_text())?;
        Ok(ControlResponse::WorkbenchRecordDisclosure {
            full_text: resolved.level() == WorkDisclosureLevel::FullText,
            warning: policy::WARNING.into(),
        })
    }

    pub fn read(
        &self,
        control: &Path,
        scope: &Scope,
        caller: Caller,
        tool: &str,
        args: Map<String, Value>,
        context: &ReadAttemptContext,
    ) -> Result<Value> {
        let repo = bind(control)?;
        let live = || {
            anyhow::ensure!(
                !context.cancellation().is_cancelled()
                    && std::time::Instant::now() < context.deadline(),
                "Original canonical read deadline or cancellation before Workbench delivery",
            );
            Ok(())
        };
        live()?;
        let operation = airk_core::tool_names::operation(tool);
        if matches!(caller, Caller::BrowserDetail(_)) && operation != READ_WORK_TOOL {
            bail!("Browser detail requires a single saved record");
        }
        let result = match operation {
            TRAIL_SESSIONS_TOOL => {
                if !caller.can_browse_project() {
                    bail!("workbench_trail_sessions_owner_required");
                }
                let query = serde_json::from_value(Value::Object(args))?;
                serde_json::to_value(self.trail_sessions(control, scope, query, &live)?)?
            }
            TRAIL_QUERY_TOOL => {
                let query = serde_json::from_value(Value::Object(args))?;
                serde_json::to_value(repo.read_snapshot(|snapshot| {
                    trail::query(&self.cursors, &snapshot, scope, caller, &query, &live)
                })?)?
            }
            READ_WORK_TOOL => {
                let request: NativeReadWorkRequest = serde_json::from_value(Value::Object(args))?;
                if matches!(request, NativeReadWorkRequest::ProjectList(_))
                    && !caller.can_browse_project()
                {
                    bail!("Project record browsing requires an owner or project browser");
                }
                // Release and setting mutation are serialized in the service.
                let (access, mut policy) = match caller {
                    Caller::Loopback => {
                        let mut policy = self
                            .disclosure
                            .lock()
                            .map_err(|_| anyhow!("Workbench policy unavailable"))?;
                        let access = policy.observe(
                            airk_core::agent_assist::settings::store()
                                .is_some_and(|settings| settings.loopback_full_text()),
                        )?;
                        (access, Some(policy))
                    }
                    Caller::Browser => (WorkAccess::BrowserTitles, None),
                    Caller::BrowserDetail(reference)
                        if matches!(&request, NativeReadWorkRequest::Legacy(ReadWorkRequest::Record(request))
                            if request.reference == reference
                                && request.view == Some(WorkView::Detail)
                                && request.cursor.is_none()) =>
                    {
                        (WorkAccess::BrowserDetail { reference }, None)
                    }
                    Caller::BrowserDetail(_) => bail!("Browser detail scope changed"),
                    Caller::Owner | Caller::OwnerWindow(_) => (WorkAccess::OwnerPrivate, None),
                };
                let project = |access| {
                    repo.read_snapshot(|snapshot| match &request {
                        NativeReadWorkRequest::ProjectList(request) => list::query(
                            &self.cursors,
                            &snapshot,
                            scope,
                            access,
                            &request.clone().into(),
                            list::View::Project {
                                grant_nonce: match caller {
                                    Caller::OwnerWindow(nonce) => Some(nonce),
                                    _ => None,
                                },
                            },
                            &live,
                        ),
                        NativeReadWorkRequest::Legacy(ReadWorkRequest::List(request)) => {
                            list::query(
                                &self.cursors,
                                &snapshot,
                                scope,
                                access,
                                request,
                                list::View::Index,
                                &live,
                            )
                        }
                        NativeReadWorkRequest::Legacy(ReadWorkRequest::Record(request)) => {
                            Ok(serde_json::to_value(work::query(
                                &self.cursors,
                                &snapshot,
                                scope,
                                access,
                                request,
                                &live,
                            )?)?)
                        }
                    })
                };
                let mut result = project(access)?;
                if let Some(policy) = policy.as_mut() {
                    let current = policy.observe(
                        airk_core::agent_assist::settings::store()
                            .is_some_and(|settings| settings.loopback_full_text()),
                    )?;
                    if current != access {
                        result = project(current)?;
                    }
                }
                live()?;
                return Ok(result);
            }
            _ => bail!("unknown Workbench read"),
        };
        live()?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests;
