// SPDX-License-Identifier: Apache-2.0
//! Browser HTTP credentials, one-time browser entry, and the locked page.
use super::{
    AdminCode, AdminPlane, Body, Bytes, HttpResponse, ResponseKind, read_body, refusal, respond,
};
use airk_core::service_http::EndpointDescriptor;
use airk_endpoint::admin_contract::local::{LocalRoute, route};
use airk_ipc::http_access::{self, LaunchReply, LaunchRequest};
use http::{HeaderMap, HeaderValue, Uri, header};
use ring::hmac;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;

use http_access::COOKIE_NAME;
const MAX_AGE: u32 = 400 * 24 * 60 * 60;
const LAUNCH_AGE: Duration = Duration::from_secs(60);
const MAX_PENDING: usize = 128;
const MAX_LAUNCH_BODY: u64 = 512;

#[cfg(test)]
pub(crate) const TEST_SECRET: &str =
    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[derive(Clone, Default)]
pub(super) struct BrowserAccess {
    source: Option<Arc<(PathBuf, EndpointDescriptor)>>,
    pending: Arc<Mutex<HashMap<[u8; 32], Launch>>>,
}

struct Launch {
    target: String,
    expires: Instant,
    cookie: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Credential {
    Bearer,
    Cookie,
}

impl AdminPlane {
    pub fn with_browser_access(mut self, control: PathBuf, endpoint: EndpointDescriptor) -> Self {
        self.browser_access.source = Some(Arc::new((control, endpoint)));
        self
    }
}

impl BrowserAccess {
    pub(super) async fn secret(&self) -> Result<String, AdminCode> {
        let Some(source) = self.source.clone() else {
            #[cfg(test)]
            return Ok(TEST_SECRET.into());
            #[cfg(not(test))]
            return Err(AdminCode::AdminInternal);
        };
        tokio::task::spawn_blocking(move || http_access::load(&source.0, &source.1))
            .await
            .map_err(|_| AdminCode::AdminInternal)?
            .map_err(|_| AdminCode::AdminInternal)
    }

    pub(super) async fn launch<B>(&self, body: B, secret: &str) -> HttpResponse
    where
        B: Body<Data = Bytes> + Send + 'static,
        B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
    {
        let bytes = match read_body(body, MAX_LAUNCH_BODY).await {
            Ok(bytes) => bytes,
            Err(code) => return refusal(code),
        };
        let Ok(LaunchRequest { target }) = serde_json::from_slice(&bytes) else {
            return refusal(AdminCode::AdminMalformedRequest);
        };
        if !is_bookmark(&target) {
            return refusal(AdminCode::AdminMalformedRequest);
        }
        let proof = match self.issue(target, secret, Instant::now()) {
            Ok(proof) => proof,
            Err(code) => return refusal(code),
        };
        super::api(200, &LaunchReply { proof })
    }

    fn issue(&self, target: String, secret: &str, now: Instant) -> Result<String, AdminCode> {
        let proof = http_access::random_proof().map_err(|_| AdminCode::AdminInternal)?;
        let mut pending = self.pending.lock().map_err(|_| AdminCode::AdminInternal)?;
        pending.retain(|_, launch| launch.expires > now);
        if pending.len() >= MAX_PENDING {
            return Err(AdminCode::AdminStreamLimit);
        }
        match pending.entry(proof_digest(&proof)) {
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(Launch {
                    target,
                    expires: now + LAUNCH_AGE,
                    cookie: derived_cookie(secret),
                });
                Ok(proof)
            }
            std::collections::hash_map::Entry::Occupied(_) => Err(AdminCode::AdminInternal),
        }
    }

    fn redeem(&self, proof: &str, secret: &str, now: Instant) -> Result<Launch, AdminCode> {
        if !http_access::canonical_secret(proof) {
            return Err(AdminCode::AdminSessionInvalid);
        }
        let launch = self
            .pending
            .lock()
            .map_err(|_| AdminCode::AdminInternal)?
            .remove(&proof_digest(proof))
            .ok_or(AdminCode::AdminSessionInvalid)?;
        if now >= launch.expires || !matches_secret(&launch.cookie, &derived_cookie(secret)) {
            return Err(AdminCode::AdminSessionInvalid);
        }
        Ok(launch)
    }

    pub(super) fn enter(&self, uri: &Uri, secret: &str) -> HttpResponse {
        let proof = uri
            .query()
            .and_then(|query| query.strip_prefix("l="))
            .unwrap_or_default();
        let launch = match self.redeem(proof, secret, Instant::now()) {
            Ok(launch) => launch,
            Err(AdminCode::AdminSessionInvalid) => return locked("/admin"),
            Err(code) => return refusal(code),
        };
        let mut response = respond(303, ResponseKind::Redirect, None, Bytes::new());
        let headers = response.headers_mut();
        let Ok(location) = HeaderValue::from_str(&launch.target) else {
            return refusal(AdminCode::AdminInternal);
        };
        let Ok(mut cookie) = HeaderValue::from_str(&format!(
            "{COOKIE_NAME}={}; HttpOnly; SameSite=Strict; Path=/admin; Max-Age={MAX_AGE}",
            launch.cookie
        )) else {
            return refusal(AdminCode::AdminInternal);
        };
        cookie.set_sensitive(true);
        headers.insert(header::LOCATION, location);
        headers.insert(header::SET_COOKIE, cookie);
        response
    }
}

fn proof_digest(proof: &str) -> [u8; 32] {
    Sha256::digest(proof.as_bytes()).into()
}

fn matches_secret(candidate: &str, expected: &str) -> bool {
    bool::from(candidate.as_bytes().ct_eq(expected.as_bytes()))
}

pub(super) fn derived_cookie(secret: &str) -> String {
    use std::fmt::Write;
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let tag = hmac::sign(&key, b"airk.http-access-cookie/1");
    let mut hex = String::with_capacity(64);
    for byte in tag.as_ref() {
        write!(hex, "{byte:02x}").expect("format into String");
    }
    hex
}

pub(super) fn credential(headers: &HeaderMap, secret: &str) -> Result<Credential, AdminCode> {
    let mut authorization = headers.get_all(header::AUTHORIZATION).iter();
    let mut cookies = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|item| item.trim().split_once('='))
        .filter_map(|(name, value)| (name == COOKIE_NAME).then_some(value));
    let cookie = cookies.next();
    if let Some(value) = authorization.next() {
        let token = value
            .to_str()
            .ok()
            .and_then(|value| value.strip_prefix("Bearer "));
        return if !headers.contains_key(header::COOKIE)
            && authorization.next().is_none()
            && token.is_some_and(|token| matches_secret(token, secret))
        {
            Ok(Credential::Bearer)
        } else {
            Err(AdminCode::AdminBearerRefused)
        };
    }
    if cookies.next().is_none()
        && cookie.is_some_and(|value| matches_secret(value, &derived_cookie(secret)))
    {
        Ok(Credential::Cookie)
    } else {
        Err(AdminCode::AdminSessionInvalid)
    }
}

pub(super) fn is_bookmark(target: &str) -> bool {
    matches!(
        route(target),
        Some(LocalRoute::Picker | LocalRoute::Shell { .. })
    )
}

pub(super) fn locked(target: &str) -> HttpResponse {
    // Only router-validated ASCII shell paths can reach this page.
    let command = if target == "/admin" || target == "/admin/" {
        "airk open".to_owned()
    } else {
        format!("airk open --path {target}")
    };
    let body = format!(
        "<!doctype html><html lang=en><meta charset=utf-8><title>Open AIRK</title><main>\
         <h1>Open AIRK</h1><p>Run this command or choose Open in browser in VS Code.</p>\
         <p><code>{command}</code> <button type=button>Copy</button></p></main>\
         <script>document.querySelector('button').onclick=()=>navigator.clipboard.writeText(document.querySelector('code').textContent);</script></html>"
    );
    let mut response = respond(401, ResponseKind::Shell, None, Bytes::from(body));
    response.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(
        "default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'; script-src 'sha256-w0xJSBz6VHBR61IhgeCL/+XuCKO8e4+riugIUjX8CyY='"
    ));
    response
}

#[cfg(test)]
mod tests;
