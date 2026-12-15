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
        let Ok(cookie) = browser_cookie(&launch.cookie, MAX_AGE) else {
            return refusal(AdminCode::AdminInternal);
        };
        headers.insert(header::LOCATION, location);
        headers.insert(header::SET_COOKIE, cookie);
        response
    }
}

fn browser_cookie(
    value: &str,
    max_age: u32,
) -> Result<HeaderValue, http::header::InvalidHeaderValue> {
    let mut cookie = HeaderValue::from_str(&format!(
        "{COOKIE_NAME}={value}; HttpOnly; SameSite=Strict; Path=/admin; Max-Age={max_age}"
    ))?;
    cookie.set_sensitive(true);
    Ok(cookie)
}

pub(super) async fn logout<B>(body: B) -> HttpResponse
where
    B: Body<Data = Bytes> + Send + 'static,
    B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    if let Err(code) = read_body(body, 0).await {
        return refusal(code);
    }
    let Ok(cookie) = browser_cookie("", 0) else {
        return refusal(AdminCode::AdminInternal);
    };
    let mut response = respond(204, ResponseKind::Api, None, Bytes::new());
    response.headers_mut().insert(header::SET_COOKIE, cookie);
    response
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

const LOCKED_STYLE: &str = concat!(
    ":root{color-scheme:dark;--surface:#172234;--panel:#1d293b;--ink:#edf1fa;--edge:#43546c;--action:#c7beff}",
    ":root[data-airk-appearance=light]{color-scheme:light;--surface:#f2f5fb;--panel:#fff;--ink:#172638;--edge:#becade;--action:#493497}",
    "*{box-sizing:border-box}",
    "body{margin:0;background:var(--surface);color:var(--ink);font:15px/1.5 system-ui,sans-serif}",
    "main{max-width:720px;margin:32px auto;padding:0 16px}",
    "section{border:1px solid var(--edge);border-radius:6px;background:var(--panel);padding:16px 20px}",
    "h1{margin:0;font-size:20px}",
    "button{font:inherit;color:var(--action);background:var(--panel);border:1px solid var(--edge);border-radius:4px;padding:4px 8px}",
    "code{overflow-wrap:anywhere}",
    ".command{display:flex;align-items:baseline;flex-wrap:wrap;gap:8px}",
    "button:focus-visible{outline:2px solid var(--action);outline-offset:2px}",
    "header{display:flex;justify-content:space-between;align-items:center;gap:12px;height:42px;padding:0 14px;background:#111a28;color:#fff;border-bottom:1px solid #39485c;font:600 14px/1.4 'Segoe UI',system-ui,sans-serif}",
    ":root[data-airk-appearance=light] header{background:#18273a}",
    ".wk-brand{display:flex;align-items:center;gap:9px;min-width:0}",
    ".wk-brand span{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}",
    ".wk-brand i{flex:none;width:24px;height:17px;background:linear-gradient(#acb4ff,#acb4ff) 0 7px/10px 10px no-repeat,linear-gradient(#acb4ff,#acb4ff) 7px 0/10px 11px no-repeat,linear-gradient(#acb4ff,#acb4ff) 14px 7px/10px 10px no-repeat}",
    ".airk-appearance-toggle{display:inline-flex;align-items:center;gap:6px;height:28px;padding:2px 6px;border:1px solid transparent;background:transparent;color:inherit;font-weight:500;white-space:nowrap;cursor:pointer}",
    ".airk-appearance-toggle:hover{border-color:#8174e3}",
    ".airk-appearance-track{position:relative;display:inline-block;width:26px;height:15px;border:1px solid currentColor;border-radius:10px}",
    ".airk-appearance-track::before{content:'';position:absolute;inset-block-start:2px;inset-inline-start:2px;width:9px;height:9px;border-radius:50%;background:currentColor}",
    ".airk-appearance-toggle[aria-checked=true] .airk-appearance-track{background:#acb4ff;color:#111a28}",
    ".airk-appearance-toggle[aria-checked=true] .airk-appearance-track::before{inset-inline-start:auto;inset-inline-end:2px}",
);
const LOCKED_SCRIPT: &str = "const theme=document.querySelector('#appearance');const key='airk.appearance';let mode='dark';try{if(localStorage.getItem(key)==='light')mode='light'}catch{}function showTheme(){document.documentElement.dataset.airkAppearance=mode;theme.setAttribute('aria-checked',String(mode==='dark'))}showTheme();theme.addEventListener('click',()=>{mode=mode==='dark'?'light':'dark';try{localStorage.setItem(key,mode)}catch{}showTheme()});const command=document.querySelector('#open-command');const status=document.querySelector('#copy-status');document.querySelector('#copy-open').addEventListener('click',async()=>{try{await navigator.clipboard.writeText(command.textContent);status.textContent='Copied'}catch{const range=document.createRange();range.selectNodeContents(command);const selection=window.getSelection();selection.removeAllRanges();selection.addRange(range);status.textContent=status.dataset.copyFallback}});";
const LOCKED_CSP: &str = "default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'; style-src 'sha256-Rw9YLFchkiWCydLbbUjJYTl3N7lGfxrMLi0PVFxUJj8='; script-src 'sha256-amc/WsqHmI7WT3RqhKq9+SbCH+XPXwiVuKDLXgFVTzc='";

pub(super) fn locked(target: &str) -> HttpResponse {
    // Only router-validated ASCII shell paths can reach this page.
    let command = if target == "/admin" || target == "/admin/" {
        "airk open".to_owned()
    } else {
        format!("airk open --path {target}")
    };
    let entry = if cfg!(windows) {
        "Open AIRK Management from the Start menu, use AIRK: Open Management in Browser in VS Code, or run this command."
    } else {
        "Use AIRK: Open Management in Browser in VS Code, or run this command in a terminal."
    };
    let shortcut = if cfg!(target_os = "macos") {
        "Command+C"
    } else {
        "Ctrl+C"
    };
    let body = format!(
        "<!doctype html><html lang=en data-airk-appearance=dark><meta charset=utf-8>\
         <meta name=viewport content=\"width=device-width,initial-scale=1\"><title>Open AIRK Management</title>\
         <style>{LOCKED_STYLE}</style><body><header>\
         <div class=wk-brand><i aria-hidden=true></i><span>AIRK Management</span></div>\
         <button id=appearance class=airk-appearance-toggle type=button role=switch aria-label=\"Dark appearance\" aria-checked=true>\
         <span class=airk-appearance-track aria-hidden=true></span>Dark</button></header>\
         <main><section><h1>Open AIRK Management</h1><p>{entry}</p>\
         <p class=command><code id=open-command>{command}</code><button id=copy-open type=button>Copy command</button></p>\
         <p id=copy-status role=status data-copy-fallback=\"Could not copy the command. Press {shortcut} to copy the selected text.\"></p>\
         </section></main><script>{LOCKED_SCRIPT}</script></body></html>"
    );
    let mut response = respond(401, ResponseKind::Shell, None, Bytes::from(body));
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(LOCKED_CSP),
    );
    response
}

#[cfg(test)]
mod tests;
