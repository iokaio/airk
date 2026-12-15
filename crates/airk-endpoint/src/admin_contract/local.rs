// SPDX-License-Identifier: Apache-2.0
//! Browser local admission and scoped routing under Workbench decisions 20 and 21.
use super::{
    AdminCode, MAX_REQUEST_BODY_BYTES, PeerProof, is_asset_name, is_operation_id,
    workbench_events::{AdminEventStreamRequest, decode_event_stream_request},
};
use airk_core::{
    index_catalog::{IndexId, QueryProjectId},
    workbench_records::{
        WorkbenchId,
        reads::{ReadWork, WorkReadRef, WorkView},
    },
};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

pub mod workbench;

pub const SESSION_LOGOUT: &str = "/admin/api/v1/session/logout";
pub const PROJECT_PICKER: &str = "/admin/spaces/service/manage/index-library";
pub const RECORD_DETAILS_OPERATION: &str = "workbench.record.details";
pub const RESULT_EXPORT_OPERATION: &str = "workbench.result.export";
pub const CLIENT_INVENTORY_OPERATION: &str = "workbench.client_inventory";
pub const SCORING_STATUS_OPERATION: &str = "workbench.scoring_status";
pub const INDEX_STATUS_OPERATION: &str = "indexes.status";

/// The service management scoring read takes an empty object.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ScoringStatusRequest {}

pub fn decode_scoring_status(body: &[u8]) -> Result<(), AdminCode> {
    if body.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
        return Err(AdminCode::AdminMalformedRequest);
    }
    serde_json::from_slice::<ScoringStatusRequest>(body)
        .map(|_| ())
        .map_err(|_| AdminCode::AdminMalformedRequest)
}

/// The Admin index status read names one catalog index. The handler builds
/// the single-index selection from the current catalog; the browser names no
/// namespace, revision, tool or arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IndexStatusRequest {
    #[schemars(schema_with = "index_id_schema")]
    pub index_id: IndexId,
}

pub fn decode_index_status(body: &[u8]) -> Result<IndexStatusRequest, AdminCode> {
    if body.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
        return Err(AdminCode::AdminMalformedRequest);
    }
    serde_json::from_slice(body).map_err(|_| AdminCode::AdminMalformedRequest)
}

/// URL identity. A project ID is validated again against the native catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    Service,
    Project(QueryProjectId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Manage,
    Workbench,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalRoute<'a> {
    Picker,
    Logout,
    Shell { space: Space, screen: Screen },
    Asset(&'a str),
    Call { space: Space, operation: &'a str },
    Events { space: Space },
}

impl LocalRoute<'_> {
    pub fn is_api(&self) -> bool {
        matches!(self, Self::Logout | Self::Call { .. } | Self::Events { .. })
    }

    /// The event handler checks the decoded audience before consulting a provider.
    pub fn requires_retained_peer(&self) -> bool {
        match self {
            Self::Shell { screen, .. } => *screen == Screen::Workbench,
            Self::Call { operation, .. } => operation.starts_with("workbench."),
            _ => false,
        }
    }
}

/// One address relative to a canonical project space.
#[derive(Serialize)]
pub(super) struct WorkbenchRoute {
    rail: Option<&'static str>,
    area: &'static str,
    view: &'static str,
    accepts_id: bool,
}

const fn workbench_view(
    rail: Option<&'static str>,
    view: &'static str,
    accepts_id: bool,
) -> WorkbenchRoute {
    WorkbenchRoute {
        rail,
        area: "workbench",
        view,
        accepts_id,
    }
}

pub(super) const WORKBENCH_ROUTES: &[WorkbenchRoute] = &[
    workbench_view(Some("Search"), "search", false),
    workbench_view(Some("Evidence"), "evidence", false),
    workbench_view(Some("Context"), "context", false),
    workbench_view(Some("Activity"), "activity", false),
    workbench_view(Some("Records"), "records", true),
    WorkbenchRoute {
        rail: Some("Management"),
        area: "manage",
        view: "overview",
        accepts_id: false,
    },
    WorkbenchRoute {
        rail: Some("Help"),
        area: "manage",
        view: "help",
        accepts_id: false,
    },
    workbench_view(None, "compose", true),
];

fn screen(space: Space, path: &str) -> Option<Screen> {
    if let Some(view) = path.strip_prefix("manage/") {
        if matches!(view, "projects" | "records" | "scoring") {
            return (space == Space::Service).then_some(Screen::Manage);
        }
        return matches!(
            view,
            "overview"
                | "index-library"
                | "activity"
                | "agents"
                | "agent-settings"
                | "storage"
                | "recovery"
                | "service"
                | "logs"
                | "usage"
                | "search"
                | "help"
        )
        .then_some(Screen::Manage);
    }
    if space == Space::Service {
        return None;
    }
    let path = path.strip_prefix("workbench/")?;
    let (view, id) = path
        .split_once('/')
        .map_or((path, None), |(view, id)| (view, Some(id)));
    let entry = WORKBENCH_ROUTES
        .iter()
        .find(|entry| entry.area == "workbench" && entry.view == view)?;
    id.is_none_or(|id| entry.accepts_id && id.parse::<WorkbenchId>().is_ok())
        .then_some(Screen::Workbench)
}

/// Parse canonical origin-form targets. Project existence is not a routing decision.
pub fn route(target: &str) -> Option<LocalRoute<'_>> {
    if !target
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"/._-".contains(&byte))
    {
        return None;
    }
    match target {
        "/admin" | "/admin/" => return Some(LocalRoute::Picker),
        SESSION_LOGOUT => return Some(LocalRoute::Logout),
        "/admin/api/v1/events" => {
            return Some(LocalRoute::Events {
                space: Space::Service,
            });
        }
        _ => {}
    }
    if let Some(name) = target.strip_prefix("/admin/assets/") {
        return is_asset_name(name).then_some(LocalRoute::Asset(name));
    }
    if let Some(operation) = target.strip_prefix("/admin/api/v1/call/") {
        return (is_operation_id(operation)
            && (matches!(
                operation,
                CLIENT_INVENTORY_OPERATION | SCORING_STATUS_OPERATION | RESULT_EXPORT_OPERATION
            ) || !operation.starts_with("workbench.")))
        .then_some(LocalRoute::Call {
            space: Space::Service,
            operation,
        });
    }
    if let Some(rest) = target.strip_prefix("/admin/api/v1/spaces/") {
        let (project, rest) = rest.split_once('/')?;
        let space = Space::Project(project.parse().ok()?);
        if rest == "events" {
            return Some(LocalRoute::Events { space });
        }
        let operation = rest.strip_prefix("call/")?;
        return is_operation_id(operation).then_some(LocalRoute::Call { space, operation });
    }
    let (space, rest) = target.strip_prefix("/admin/spaces/")?.split_once('/')?;
    let space = if space == "service" {
        Space::Service
    } else {
        Space::Project(space.parse().ok()?)
    };
    Some(LocalRoute::Shell {
        space,
        screen: screen(space, rest)?,
    })
}

/// Observations from the listener. Header slices preserve duplicates.
pub struct LocalRequest<'a> {
    pub target: &'a str,
    pub origin_form: bool,
    pub loopback_connection: bool,
    pub listener_port: u16,
    pub method: &'a str,
    pub host: &'a [String],
    pub origin: &'a [String],
    pub fetch_site: &'a [String],
    pub request_header: &'a [String],
    pub content_type: &'a [String],
    pub content_length: Option<u64>,
    pub upgrade: bool,
    pub peer: PeerProof,
}

fn accepted_name(request: &LocalRequest<'_>) -> Option<&'static str> {
    let [host] = request.host else {
        return None;
    };
    ["127.0.0.1", "localhost"].into_iter().find(|&name| {
        host.strip_prefix(name).is_some_and(|suffix| {
            (suffix.is_empty() && request.listener_port == 80)
                || suffix == format!(":{}", request.listener_port)
        })
    })
}

/// Shared browser admission for both the scoped routes and retained predecessors.
fn json_content_type(values: &[String]) -> bool {
    matches!(values, [only] if only
        .split(';')
        .next()
        .is_some_and(|essence| essence.trim().eq_ignore_ascii_case("application/json")))
}

/// Missing Fetch Metadata is allowed for native HTTP clients and older browsers.
pub fn fetch_site_allowed<'a>(
    mut values: impl Iterator<Item = &'a [u8]>,
    allow_none: bool,
) -> bool {
    match values.next() {
        None => true,
        Some(b"same-origin") => values.next().is_none(),
        Some(b"none") if allow_none => values.next().is_none(),
        Some(_) => false,
    }
}

pub fn project_call_body_limit(operation: &str) -> u64 {
    if operation == RESULT_EXPORT_OPERATION {
        airk_core::workbench_export::MAX_CAPTURE_BYTES as u64
    } else {
        MAX_REQUEST_BODY_BYTES
    }
}

pub fn admit_transport(request: &LocalRequest<'_>, api: Option<bool>) -> Result<(), AdminCode> {
    if !request.origin_form || !request.loopback_connection {
        return Err(AdminCode::AdminHostRefused);
    }
    let name = accepted_name(request).ok_or(AdminCode::AdminHostRefused)?;
    let api = api.ok_or(AdminCode::AdminNotFound)?;
    if request.upgrade {
        return Err(AdminCode::AdminUpgradeRefused);
    }
    if request.method == "OPTIONS" {
        return Err(AdminCode::AdminPreflightRefused);
    }
    if request.method != if api { "POST" } else { "GET" } {
        return Err(AdminCode::AdminMethodNotAllowed);
    }
    let origin = if request.listener_port == 80 {
        format!("http://{name}")
    } else {
        format!("http://{name}:{}", request.listener_port)
    };
    if !matches!(request.origin, [only] if only == &origin) && (api || !request.origin.is_empty()) {
        return Err(AdminCode::AdminOriginRefused);
    }
    if !fetch_site_allowed(
        request.fetch_site.iter().map(|value| value.as_bytes()),
        !api,
    ) {
        return Err(AdminCode::AdminOriginRefused);
    }
    if request.peer != PeerProof::SameUser {
        return Err(AdminCode::AdminPeerRefused);
    }
    if api {
        if !matches!(request.request_header, [value] if value == "1")
            || !json_content_type(request.content_type)
        {
            return Err(AdminCode::AdminMalformedRequest);
        }
        let limit = match route(request.target) {
            Some(LocalRoute::Logout) => 0,
            Some(LocalRoute::Call { operation, .. }) => project_call_body_limit(operation),
            _ => MAX_REQUEST_BODY_BYTES,
        };
        if request.content_length.is_some_and(|size| size > limit) {
            return Err(AdminCode::AdminRequestTooLarge);
        }
    }
    Ok(())
}

pub fn admit<'a>(request: &LocalRequest<'a>) -> Result<LocalRoute<'a>, AdminCode> {
    let route = route(request.target);
    admit_transport(request, route.as_ref().map(LocalRoute::is_api))?;
    route.ok_or(AdminCode::AdminNotFound)
}

/// Management requests keep their existing body. A Workbench audience always
/// names its project in the URL before the transport checks the retained peer.
pub fn decode_events(space: Space, body: &[u8]) -> Result<AdminEventStreamRequest, AdminCode> {
    let request = decode_event_stream_request(body)?;
    if space == Space::Service && matches!(request, AdminEventStreamRequest::Workbench(_)) {
        return Err(AdminCode::AdminMalformedRequest);
    }
    Ok(request)
}

fn index_id_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type":"string","pattern":"^idx_[0-9a-f]{32}$"})
}

/// The fixed Detail operation accepts one saved record in one project member.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecordDetailsRequest {
    #[schemars(schema_with = "index_id_schema")]
    pub index_id: IndexId,
    #[serde(rename = "ref", deserialize_with = "record_ref")]
    pub reference: WorkReadRef,
}

fn record_ref<'de, D: serde::Deserializer<'de>>(input: D) -> Result<WorkReadRef, D::Error> {
    let raw = Box::<serde_json::value::RawValue>::deserialize(input)?;
    if !raw.get().starts_with('{') {
        return Err(serde::de::Error::custom(
            "expected a record reference object",
        ));
    }
    serde_json::from_str(raw.get()).map_err(serde::de::Error::custom)
}

pub fn decode_record_details(body: &[u8]) -> Result<RecordDetailsRequest, AdminCode> {
    if body.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
        return Err(AdminCode::AdminMalformedRequest);
    }
    serde_json::from_slice(body).map_err(|_| AdminCode::AdminMalformedRequest)
}

impl RecordDetailsRequest {
    pub fn into_read_work(self) -> ReadWork {
        ReadWork {
            reference: self.reference,
            view: Some(WorkView::Detail),
            limit: None,
            max_bytes: None,
            cursor: None,
        }
    }
}

#[cfg(test)]
mod tests;
