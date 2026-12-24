// SPDX-License-Identifier: Apache-2.0
//! Browser HTTP credentials, one-time browser entry, and the locked page.
use super::{
    AdminCode, AdminPlane, Body, Bytes, Clock, HttpResponse, ResponseKind, read_body, refusal,
    respond,
};
use airk_core::service_http::EndpointDescriptor;
use airk_endpoint::admin_contract::{Page, PathMatch, Route, route};
use airk_ipc::http_access::{self, Access, LaunchReply, LaunchRequest, Opening};
use http::{HeaderMap, HeaderValue, Uri, header};
use ring::hmac;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;

use http_access::COOKIE_NAME;
const MAX_AGE: u32 = 400 * 24 * 60 * 60;
const MAX_AGE_MS: u64 = MAX_AGE as u64 * 1000;
const LAUNCH_AGE: Duration = Duration::from_secs(60);
const MAX_PENDING: usize = 128;

#[cfg(test)]
pub(crate) const TEST_SECRET: &str =
    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// The cookie header of a browser that signed in at `now_ms`, before any sign-out.
#[cfg(test)]
pub(super) fn test_cookie(now_ms: u64) -> String {
    let access = Access {
        token: TEST_SECRET.into(),
        browser_sessions: 0,
    };
    format!("{COOKIE_NAME}={}", Cookie::issue(&access, now_ms).value)
}

#[derive(Clone, Default)]
pub(super) struct BrowserAccess {
    source: Option<Arc<(PathBuf, EndpointDescriptor)>>,
    pending: Arc<Mutex<HashMap<[u8; 32], Launch>>>,
    openings: Arc<Mutex<HashMap<[u8; 32], HeldOpening>>>,
    /// Sign-outs that this service knows, saved or not. The number of a request
    /// is the larger one of this and the record's.
    sign_outs: Arc<AtomicU64>,
    /// The part of them that the record has.
    saved: Arc<AtomicU64>,
    /// Held while one of them is written.
    saving: Arc<tokio::sync::Mutex<()>>,
    last_issued: Arc<AtomicU64>,
}

struct Launch {
    target: String,
    opening: Option<Opening>,
    expires: Instant,
    /// The access secret it was made under.
    key: String,
}

/// What `/admin/enter` keeps for the page it opened.
struct HeldOpening {
    opening: Opening,
    expires: Instant,
    /// The session that entered. No other one may take it.
    session: [u8; 32],
}

/// A cookie that the present access record admits: `<issue time>.<MAC>`. The
/// MAC covers the issue time and the number of sign-outs, so a sign-out ends
/// every cookie that was issued before it, in every browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Cookie {
    value: String,
    issued_ms: u64,
    sign_outs: u64,
}

impl Cookie {
    pub(super) fn issue(access: &Access, now_ms: u64) -> Self {
        Self {
            value: format!(
                "{now_ms}.{}",
                tag(
                    &access.token,
                    &format!(
                        "airk.http-access-cookie/2:{now_ms}:{}",
                        access.browser_sessions
                    )
                )
            ),
            issued_ms: now_ms,
            sign_outs: access.browser_sessions,
        }
    }

    fn admit(value: &str, access: &Access, now_ms: u64) -> Option<Self> {
        let issued = value.split_once('.')?.0;
        // One spelling of each time, and never a time ahead of the clock.
        let issued_ms: u64 = issued.parse().ok()?;
        let expected = Self::issue(access, issued_ms);
        (matches_secret(value, &expected.value)
            && issued_ms <= now_ms
            && now_ms - issued_ms < MAX_AGE_MS)
            .then_some(expected)
    }
}

/// The browser session one request was admitted under.
#[derive(Clone)]
pub(super) struct SessionWatch {
    cookie: Cookie,
    sign_outs: Arc<AtomicU64>,
    clock: Clock,
}

impl SessionWatch {
    /// Neither signed out nor past its age.
    pub(super) fn live(&self) -> bool {
        let now = (self.clock)();
        self.sign_outs.load(Ordering::SeqCst) <= self.cookie.sign_outs
            && now >= self.cookie.issued_ms
            && now - self.cookie.issued_ms < MAX_AGE_MS
    }

    pub(super) fn identity(&self) -> [u8; 32] {
        Sha256::digest(self.cookie.value.as_bytes()).into()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Credential {
    Bearer,
    Cookie(Cookie),
}

impl AdminPlane {
    /// A sign-out of another browser that takes effect now.
    #[cfg(test)]
    pub(crate) async fn sign_out_for_test(&self) {
        self.sign_out_now_for_test();
    }

    #[cfg(test)]
    pub(super) fn sign_out_now_for_test(&self) {
        self.browser_access.sign_outs.fetch_add(1, Ordering::SeqCst);
    }

    /// Counts the looks at the clock. A request looks at it once its access is
    /// read and before its body is, so a count says that it was admitted.
    #[cfg(test)]
    pub(crate) fn watch_admissions(mut self, seen: tokio::sync::watch::Sender<usize>) -> Self {
        let clock = self.clock.clone();
        self.clock = Arc::new(move || {
            seen.send_modify(|count| *count += 1);
            clock()
        });
        self
    }

    pub fn with_browser_access(mut self, control: PathBuf, endpoint: EndpointDescriptor) -> Self {
        self.browser_access.source = Some(Arc::new((control, endpoint)));
        self
    }
}

impl BrowserAccess {
    /// The access record as it is now, with the sign-outs that it may still lack.
    pub(super) async fn access(&self) -> Result<Access, AdminCode> {
        let mut access = match self.source.clone() {
            Some(source) => {
                tokio::task::spawn_blocking(move || http_access::load_access(&source.0, &source.1))
                    .await
                    .map_err(|_| AdminCode::AdminInternal)?
                    .map_err(|_| AdminCode::AdminInternal)?
            }
            #[cfg(test)]
            None => Access {
                token: TEST_SECRET.into(),
                browser_sessions: 0,
            },
            #[cfg(not(test))]
            None => return Err(AdminCode::AdminInternal),
        };
        self.saved
            .fetch_max(access.browser_sessions, Ordering::SeqCst);
        access.browser_sessions = access
            .browser_sessions
            .max(self.sign_outs.load(Ordering::SeqCst));
        Ok(access)
    }

    pub(super) async fn launch<B>(&self, body: B, secret: &str) -> HttpResponse
    where
        B: Body<Data = Bytes> + Send + 'static,
        B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
    {
        let bytes = match read_body(body, http_access::MAX_LAUNCH_BODY).await {
            Ok(bytes) => bytes,
            Err(code) => return refusal(code),
        };
        let Ok(LaunchRequest { target, opening }) = serde_json::from_slice(&bytes) else {
            return refusal(AdminCode::AdminMalformedRequest);
        };
        let Some(page) = page(&target) else {
            return refusal(AdminCode::AdminMalformedRequest);
        };
        if opening
            .as_ref()
            .is_some_and(|opening| page != Page::Workbench || !opening.is_coherent())
        {
            return refusal(AdminCode::AdminMalformedRequest);
        }
        let proof = match self.issue(target, opening, secret, Instant::now()) {
            Ok(proof) => proof,
            Err(code) => return refusal(code),
        };
        super::api(200, &LaunchReply { proof })
    }

    fn issue(
        &self,
        target: String,
        opening: Option<Opening>,
        secret: &str,
        now: Instant,
    ) -> Result<String, AdminCode> {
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
                    opening,
                    expires: now + LAUNCH_AGE,
                    key: tag(secret, LAUNCH_KEY),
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
        if now >= launch.expires || !matches_secret(&launch.key, &tag(secret, LAUNCH_KEY)) {
            return Err(AdminCode::AdminSessionInvalid);
        }
        Ok(launch)
    }

    /// The session of a request whose cookie was just admitted.
    pub(super) fn watch(&self, cookie: Cookie, clock: &Clock) -> SessionWatch {
        SessionWatch {
            cookie,
            sign_outs: self.sign_outs.clone(),
            clock: clock.clone(),
        }
    }

    /// Whether the session still stands under the record on disk now.
    pub(super) async fn holds(&self, session: &SessionWatch) -> bool {
        let access = self.access().await;
        session.live()
            && access.is_ok_and(|access| {
                Cookie::admit(&session.cookie.value, &access, (session.clock)()).is_some()
            })
    }

    /// Keep an opening for the page of `session` and answer its one-use name.
    fn hold_opening(
        &self,
        opening: Opening,
        session: [u8; 32],
        now: Instant,
    ) -> Result<String, AdminCode> {
        let mut name = http_access::random_proof().map_err(|_| AdminCode::AdminInternal)?;
        name.truncate(32);
        let mut held = self.openings.lock().map_err(|_| AdminCode::AdminInternal)?;
        held.retain(|_, held| held.expires > now);
        if held.len() >= MAX_PENDING {
            return Err(AdminCode::AdminStreamLimit);
        }
        held.insert(
            proof_digest(&name),
            HeldOpening {
                opening,
                expires: now + LAUNCH_AGE,
                session,
            },
        );
        Ok(name)
    }

    /// The opening once, or `None` for a name that is unknown, used, expired or
    /// another session's. Another session does not use it up.
    pub(super) fn take_opening(
        &self,
        name: &str,
        session: &SessionWatch,
    ) -> Result<Option<Opening>, AdminCode> {
        let mut openings = self.openings.lock().map_err(|_| AdminCode::AdminInternal)?;
        let name = proof_digest(name);
        let own = openings
            .get(&name)
            .is_some_and(|held| held.session == session.identity());
        if !own {
            return Ok(None);
        }
        Ok(openings
            .remove(&name)
            .filter(|held| session.live() && Instant::now() < held.expires)
            .map(|held| held.opening))
    }

    /// A new session. Its issue time is later than every one before it, also when
    /// the clock was set back, so a session names one browser.
    async fn issue_cookie(&self, access: &Access, clock: &Clock) -> Result<Cookie, AdminCode> {
        for _ in 0..100 {
            let now = clock();
            if self.last_issued.fetch_max(now, Ordering::SeqCst) < now {
                return Ok(Cookie::issue(access, now));
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        Err(AdminCode::AdminStreamLimit)
    }

    /// The one place that gives out a cookie. A cookie with a number that the
    /// record lacks would come back to life after a restart, when the next
    /// sign-out reaches that number again. So a sign-out that is not saved yet is
    /// saved first, and without that nobody enters.
    pub(super) async fn enter(&self, uri: &Uri, clock: &Clock) -> HttpResponse {
        if self.unsaved() {
            self.save_sign_outs().await;
        }
        let access = match self.access().await {
            Ok(access) => access,
            Err(code) => return refusal(code),
        };
        if self.unsaved() {
            return unsaved_sign_out();
        }
        let proof = uri
            .query()
            .and_then(|query| query.strip_prefix("l="))
            .unwrap_or_default();
        let launch = match self.redeem(proof, &access.token, Instant::now()) {
            Ok(launch) => launch,
            Err(AdminCode::AdminSessionInvalid) => return locked(Page::Landing),
            Err(code) => return refusal(code),
        };
        let cookie = match self.issue_cookie(&access, clock).await {
            Ok(cookie) => cookie,
            Err(code) => return refusal(code),
        };
        let session = self.watch(cookie, clock);
        let mut response = respond(303, ResponseKind::Redirect, None, Bytes::new());
        let headers = response.headers_mut();
        let target = match launch.opening {
            // The fragment is a name. The query and the scope stay here.
            Some(opening) => match self.hold_opening(opening, session.identity(), Instant::now()) {
                Ok(name) => format!("{}#open={name}", launch.target),
                Err(code) => return refusal(code),
            },
            None => launch.target,
        };
        let Ok(location) = HeaderValue::from_str(&target) else {
            return refusal(AdminCode::AdminInternal);
        };
        let Ok(cookie) = browser_cookie(&session.cookie.value, MAX_AGE) else {
            return refusal(AdminCode::AdminInternal);
        };
        headers.insert(header::LOCATION, location);
        headers.insert(header::SET_COOKIE, cookie);
        response
    }

    /// End every session of this account that was issued until now: the browser
    /// forgets its cookie, every other cookie is refused, and every reply that
    /// is still being written ends. This service does so whether the record can
    /// be saved or not. 204 says that a restart keeps it, and 200 with
    /// `saved: false` that an old cookie may work again after one.
    ///
    /// Without a session this only saves what an earlier sign-out could not:
    /// that browser no longer has a cookie to repeat it with.
    pub(super) async fn logout<B>(&self, body: B, session: Option<&SessionWatch>) -> HttpResponse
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
        match session {
            // The highest number is never saved, so it never answers 204.
            Some(session) => {
                let _ = self
                    .sign_outs
                    .try_update(Ordering::SeqCst, Ordering::SeqCst, |known| {
                        Some(known.max(session.cookie.sign_outs).saturating_add(1))
                    });
            }
            None if self.unsaved() => {}
            None => return refusal(AdminCode::AdminSessionInvalid),
        }
        let mut response = if self.save_sign_outs().await {
            respond(204, ResponseKind::Api, None, Bytes::new())
        } else {
            super::success("session.logout", serde_json::json!({ "saved": false }))
        };
        response.headers_mut().insert(header::SET_COOKIE, cookie);
        response
    }

    fn unsaved(&self) -> bool {
        self.sign_outs.load(Ordering::SeqCst) > self.saved.load(Ordering::SeqCst)
    }

    /// One writer at a time: a sign-out that waited may find that the one
    /// before it has saved its number too.
    async fn save_sign_outs(&self) -> bool {
        let _writer = self.saving.lock().await;
        if !self.unsaved() {
            return true;
        }
        let number = self.sign_outs.load(Ordering::SeqCst);
        if let Some(source) = self.source.clone() {
            let saved = tokio::task::spawn_blocking(move || {
                http_access::end_browser_sessions(&source.0, &source.1, number)
            })
            .await;
            if !matches!(saved, Ok(Ok(()))) {
                return false;
            }
        }
        self.saved.fetch_max(number, Ordering::SeqCst);
        true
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

fn proof_digest(proof: &str) -> [u8; 32] {
    Sha256::digest(proof.as_bytes()).into()
}

fn matches_secret(candidate: &str, expected: &str) -> bool {
    bool::from(candidate.as_bytes().ct_eq(expected.as_bytes()))
}

const LAUNCH_KEY: &str = "airk.http-access-launch/1";

fn tag(secret: &str, message: &str) -> String {
    use std::fmt::Write;
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let tag = hmac::sign(&key, message.as_bytes());
    let mut hex = String::with_capacity(64);
    for byte in tag.as_ref() {
        write!(hex, "{byte:02x}").expect("format into String");
    }
    hex
}

pub(super) fn credential(
    headers: &HeaderMap,
    access: &Access,
    now_ms: u64,
) -> Result<Credential, AdminCode> {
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
            && token.is_some_and(|token| matches_secret(token, &access.token))
        {
            Ok(Credential::Bearer)
        } else {
            Err(AdminCode::AdminBearerRefused)
        };
    }
    cookie
        .filter(|_| cookies.next().is_none())
        .and_then(|value| Cookie::admit(value, access, now_ms))
        .map(Credential::Cookie)
        .ok_or(AdminCode::AdminSessionInvalid)
}

/// The page an address names, if it is one a browser may bookmark.
pub(super) fn page(target: &str) -> Option<Page> {
    match route(target.as_bytes()) {
        PathMatch::Route {
            route: Route::Page { page },
        } => Some(page),
        _ => None,
    }
}

const LOCKED_STYLE: &str = concat!(
    ":root{color-scheme:light dark;--surface:#f4f6fa;--panel:#fff;--ink:#172638;--edge:#c3cddc;--action:#0b6b50}",
    "@media(prefers-color-scheme:dark){:root:not([data-theme=light]){--surface:#0f1a2b;--panel:#172438;--ink:#edf1fa;--edge:#43546c;--action:#5fd3a8}}",
    ":root[data-theme=dark]{color-scheme:dark;--surface:#0f1a2b;--panel:#172438;--ink:#edf1fa;--edge:#43546c;--action:#5fd3a8}",
    ":root[data-theme=light]{color-scheme:light}",
    "*{box-sizing:border-box}",
    "body{margin:0;background:var(--surface);color:var(--ink);font:15px/1.5 'Segoe UI',system-ui,sans-serif}",
    "header{padding:12px 16px;background:#0f1a2b;color:#fff;font-weight:600}",
    "main{max-width:720px;margin:32px auto;padding:0 16px}",
    "section{border:1px solid var(--edge);border-radius:6px;background:var(--panel);padding:16px 20px}",
    "h1{margin:0;font-size:20px}",
    "button{font:inherit;color:var(--action);background:var(--panel);border:1px solid var(--edge);border-radius:4px;padding:4px 8px}",
    "code{overflow-wrap:anywhere}",
    ".command{display:flex;align-items:baseline;flex-wrap:wrap;gap:8px}",
    "button:focus-visible{outline:2px solid var(--action);outline-offset:2px}",
);
const LOCKED_SCRIPT: &str = "try{const mode=localStorage.getItem('airk.appearance');if(mode==='light'||mode==='dark')document.documentElement.dataset.theme=mode}catch{}const command=document.querySelector('#open-command');const status=document.querySelector('#copy-status');document.querySelector('#copy-open').addEventListener('click',async()=>{try{await navigator.clipboard.writeText(command.textContent);status.textContent='Copied'}catch{const range=document.createRange();range.selectNodeContents(command);const selection=window.getSelection();selection.removeAllRanges();selection.addRange(range);status.textContent=status.dataset.copyFallback}});";
const LOCKED_CSP: &str = "default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'; style-src 'sha256-VXhRN+6DJlKNHbqJT04xgBwxHa3XH6f22VysJNQ+kq0='; script-src 'sha256-W09yK17FDYUupQPRvBNJz6nr311vfZV2iwi0RIoQuNo='";

/// What a page says to a browser that holds no session.
pub(super) fn locked(page: Page) -> HttpResponse {
    let command = match page {
        Page::Landing => "airk open",
        Page::Workbench => "airk open workbench",
        Page::Folders | Page::Groups | Page::Agents | Page::Usage => "airk open admin",
        Page::Diagnostics => "airk open diagnostics",
        Page::Help => "airk open help",
    };
    let entry = if cfg!(windows) {
        "Open AIRK from the Start menu, or run this command."
    } else {
        "Run this command in a terminal."
    };
    let shortcut = if cfg!(target_os = "macos") {
        "Command+C"
    } else {
        "Ctrl+C"
    };
    let body = format!(
        "<!doctype html><html lang=en><meta charset=utf-8>\
         <meta name=viewport content=\"width=device-width,initial-scale=1\"><title>Open AIRK</title>\
         <style>{LOCKED_STYLE}</style><body><header>AIRK</header>\
         <main><section><h1>Open AIRK</h1><p>This browser is not signed in. {entry}</p>\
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

/// What a browser sees that may not sign in before the last sign-out is saved.
fn unsaved_sign_out() -> HttpResponse {
    let body = format!(
        "<!doctype html><html lang=en><meta charset=utf-8>\
         <meta name=viewport content=\"width=device-width,initial-scale=1\"><title>Open AIRK</title>\
         <style>{LOCKED_STYLE}</style><body><header>AIRK</header>\
         <main><section><h1>Open AIRK</h1><p>This browser cannot sign in until AIRK has saved your \
         last sign-out: make sure that the drive with the data of AIRK has free space, then open \
         AIRK again.</p></section></main></body></html>"
    );
    let mut response = respond(503, ResponseKind::Shell, None, Bytes::from(body));
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(LOCKED_CSP),
    );
    response
}

#[cfg(test)]
mod tests;
