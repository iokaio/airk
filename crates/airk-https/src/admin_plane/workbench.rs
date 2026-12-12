// SPDX-License-Identifier: Apache-2.0
//! In-process event provider held by the registered project helper.
use airk_core::{
    identity::Incarnation,
    index_catalog::QueryProjectId,
    service_events::workbench::{WorkbenchEventPage, WorkbenchEventPosition, WorkbenchEventScope},
};
use airk_endpoint::admin_contract::workbench_events::WorkbenchStreamResync;
use std::{future::Future, pin::Pin, sync::Arc};

pub trait WorkbenchEventSource: Send + Sync {
    fn owner_id(&self) -> Incarnation;
    fn is_live(&self) -> bool;
    /// Observation only; this interface cannot send a turn or answer permissions.
    fn read(
        &self,
        query: WorkbenchRead,
    ) -> Pin<Box<dyn Future<Output = Result<WorkbenchEventPage, WorkbenchStreamResync>> + Send>>;
}

pub struct WorkbenchRead {
    pub scope: WorkbenchEventScope,
    pub position: Option<WorkbenchEventPosition>,
    pub current: bool,
}

pub type BrowserEventSource =
    Arc<dyn Fn(QueryProjectId) -> Option<Arc<dyn WorkbenchEventSource>> + Send + Sync>;
