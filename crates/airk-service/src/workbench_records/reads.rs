// SPDX-License-Identifier: Apache-2.0
//! Canonical service-owned Workbench reads for admitted native selections.

mod cursor;
mod trail;
mod work;

use super::{bind, policy};
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    index_catalog::{IndexId, SourceRootId},
    service::ControlResponse,
    workbench_records::{WorkbenchId, reads::*},
};
use airk_mcp::read_attempt::ReadAttemptContext;
use anyhow::{Result, anyhow, bail};
use serde_json::{Map, Value};
use std::{collections::BTreeSet, path::Path, sync::Mutex};

pub(crate) fn is_read(tool: &str) -> bool {
    matches!(
        airk_core::tool_names::operation(tool),
        TRAIL_QUERY_TOOL | READ_WORK_TOOL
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
    Owner,
}

pub(crate) struct Scope {
    pub instance: Incarnation,
    pub identity: Sha256Digest,
    pub index: IndexId,
    pub roots: BTreeSet<SourceRootId>,
    pub current: Option<LiveSession>,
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
        let result = match airk_core::tool_names::operation(tool) {
            TRAIL_QUERY_TOOL => {
                let query = serde_json::from_value(Value::Object(args))?;
                serde_json::to_value(repo.read_snapshot(|snapshot| {
                    trail::query(&self.cursors, &snapshot, scope, caller, &query, &live)
                })?)?
            }
            READ_WORK_TOOL => {
                let request = serde_json::from_value(Value::Object(args))?;
                // Release and setting mutation are serialized in the service.
                let mut policy = if caller == Caller::Loopback {
                    Some(
                        self.disclosure
                            .lock()
                            .map_err(|_| anyhow!("Workbench policy unavailable"))?,
                    )
                } else {
                    None
                };
                let access = match policy.as_mut() {
                    Some(policy) => policy.observe(
                        airk_core::agent_assist::settings::store()
                            .is_some_and(|settings| settings.loopback_full_text()),
                    )?,
                    None => WorkAccess::OwnerPrivate,
                };
                let result = serde_json::to_value(repo.read_snapshot(|snapshot| {
                    work::query(&self.cursors, &snapshot, scope, access, &request, &live)
                })?)?;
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
