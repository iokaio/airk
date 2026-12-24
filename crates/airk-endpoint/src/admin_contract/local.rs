// SPDX-License-Identifier: Apache-2.0
//! Browser admission, the page addresses and the browser's own typed requests.
use super::{AdminCode, Page, PathMatch, PeerProof, Route, route};
use airk_core::index_catalog::IndexId;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

/// The pages of earlier releases lay here and below. They answer with one redirect.
pub(super) const RETIRED_PAGES: &str = "/admin/spaces";
pub const SESSION_LOGOUT: &str = "/admin/api/v1/session/logout";
pub const SESSION_OPENING: &str = "/admin/api/v1/session/opening";
pub const INDEX_STATUS_OPERATION: &str = "indexes.status";
pub const EVIDENCE_READ_OPERATION: &str = "evidence.read";
pub const EVIDENCE_LOCATIONS_OPERATION: &str = "evidence.locations";
pub use airk_core::search_expression::SEARCH_EXPRESSION_OPERATION;
pub const SKILLS_LIST_OPERATION: &str = "skills.list";
pub const SKILLS_PREVIEW_OPERATION: &str = "skills.preview";
pub const SKILLS_APPLY_OPERATION: &str = "skills.apply";
pub const SKILLS_COMPARE_OPERATION: &str = "skills.compare";
pub const USAGE_READ_OPERATION: &str = "usage.read";
pub const MAX_HELP_TOPIC_BYTES: usize = 64;

/// One page address. The browser takes this list from the generated types, so
/// the shell and the listener cannot name different addresses.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct BrowserPage {
    pub page: Page,
    pub path: &'static str,
}

const fn browser_page(page: Page, path: &'static str) -> BrowserPage {
    BrowserPage { page, path }
}

pub const BROWSER_PAGES: &[BrowserPage] = &[
    browser_page(Page::Workbench, "/admin/workbench"),
    browser_page(Page::Folders, "/admin/manage/folders"),
    browser_page(Page::Groups, "/admin/manage/groups"),
    browser_page(Page::Diagnostics, "/admin/manage/diagnostics"),
    browser_page(Page::Agents, "/admin/manage/agents"),
    browser_page(Page::Usage, "/admin/manage/usage"),
    browser_page(Page::Help, "/admin/help"),
];

/// A bundled topic ID as an address may name it. Whether it exists is the
/// page's question: Help also answers for a topic that this build lacks.
pub fn is_help_topic(topic: &str) -> bool {
    (1..=MAX_HELP_TOPIC_BYTES).contains(&topic.len())
        && topic.as_bytes()[0].is_ascii_alphanumeric()
        && !topic.contains("..")
        && topic.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte)
        })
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

/// A body that is one JSON object of the closed type `T`.
pub fn decode_object<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, AdminCode> {
    if body.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
        return Err(AdminCode::AdminMalformedRequest);
    }
    serde_json::from_slice(body).map_err(|_| AdminCode::AdminMalformedRequest)
}

/// The page takes the opening that `/admin/enter` named in the address.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpeningRequest {
    #[schemars(regex(pattern = "^[0-9a-f]{32}$"))]
    pub open: String,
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
        // The launch exchange is no browser route. Its handler bounds it.
        let limit = match route(request.target.as_bytes()) {
            PathMatch::Route { route } => route.body_limit(),
            _ => super::MAX_REQUEST_BODY_BYTES,
        };
        if request.content_length.is_some_and(|size| size > limit) {
            return Err(AdminCode::AdminRequestTooLarge);
        }
    }
    Ok(())
}

pub fn admit(request: &LocalRequest<'_>) -> Result<Route, AdminCode> {
    let route = match route(request.target.as_bytes()) {
        PathMatch::Route { route } => Some(route),
        _ => None,
    };
    admit_transport(request, route.as_ref().map(Route::is_api))?;
    route.ok_or(AdminCode::AdminNotFound)
}

fn index_id_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type":"string","pattern":"^idx_[0-9a-f]{32}$"})
}

#[cfg(test)]
mod tests;
