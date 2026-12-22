// SPDX-License-Identifier: Apache-2.0
//! Browser-only Agent setup. Native configuration and connection checking
//! own the file edits and the request to the service's verified address.
use super::*;
use airk_core::{
    agent_clients::{
        check::ConnectionReport,
        setup::{Client, ClientAction, DefaultLocation, LocationKind, SetupRefusal},
    },
    agent_scope::CatalogListing,
    catalog_management::{CatalogItem, CatalogKind, CatalogPageRequest, MAX_PAGE_BYTES},
    identity::framed_digest,
    index_catalog::{IndexId, MAX_SELECTION, QueryProjectId},
    index_freshness::FreshnessReason,
    service::JobState,
    storage_admin::LoginStartupStatus,
};
use airk_ipc::agent_clients::{
    check::{Cancellation, Ended, IndexCause, TIME, Test},
    setup::{ClientSettings, Connection, Request as SetupRequest},
};
use contract::{
    Authorization,
    agent_setup::{self as wire, StartupChange, StartupReview, StartupSetting, StartupStatus},
    local::{IndexStatusRequest, decode_object},
};
use std::{collections::BTreeSet, time::Instant};
use tokio::{runtime::Handle, task::spawn_blocking};

const REVIEW_MS: u64 = 60 * 60 * 1000;
type Sessions = Arc<Mutex<BTreeSet<[u8; 32]>>>;

#[derive(Clone)]
pub(super) struct AgentSetup {
    settings: ClientSettings,
    startup: BrowserStartup,
    testing: Sessions,
}

/// The service reads and changes its own settings under its existing ownership.
pub type BrowserStartup = Arc<
    dyn Fn(
            Option<StartupWrite>,
            NativeDispatchCheck,
        )
            -> Pin<Box<dyn Future<Output = Result<StartupStatus, Box<ControlResponse>>> + Send>>
        + Send
        + Sync,
>;

/// The service compares this observed value immediately before saving.
pub struct StartupWrite {
    pub change: StartupChange,
    pub login: LoginStartupStatus,
    pub keep_running: bool,
}

struct Testing(Sessions, [u8; 32]);

impl Drop for Testing {
    fn drop(&mut self) {
        if let Ok(mut sessions) = self.0.lock() {
            sessions.remove(&self.1);
        }
    }
}

struct BrowserTest(Cancellation);

impl Drop for BrowserTest {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

enum Refused {
    Admin(AdminCode),
    Control(Box<ControlResponse>),
    Setup(SetupRefusal),
    Unknown,
}

impl From<AdminCode> for Refused {
    fn from(code: AdminCode) -> Self {
        Self::Admin(code)
    }
}

impl From<SetupRefusal> for Refused {
    fn from(error: SetupRefusal) -> Self {
        Self::Setup(error)
    }
}

type Answer<T> = Result<T, Refused>;

fn control_error(response: ControlResponse) -> Refused {
    match &response {
        ControlResponse::Failure { code } if code == "admin_session_invalid" => {
            Refused::Admin(AdminCode::AdminSessionInvalid)
        }
        ControlResponse::Failure { code } if code == "service_request_outcome_unknown" => {
            Refused::Unknown
        }
        _ => Refused::Control(Box::new(response)),
    }
}

fn failure(code: &str, message: &str) -> Refused {
    SetupRefusal::new(code, message).into()
}

fn encode(value: impl serde::Serialize) -> Answer<Value> {
    serde_json::to_value(value).map_err(|_| AdminCode::AdminInternal.into())
}

fn rejected(operation: &str, error: Refused) -> HttpResponse {
    match error {
        Refused::Admin(code) => refusal(code),
        Refused::Control(response) if matches!(response.as_ref(), ControlResponse::Failure { code } if code == "login_startup_in_use") => {
            rejected(
                operation,
                failure(
                    "login_startup_in_use",
                    "AIRK was started at sign-in. Run airk service stop, then airk service start, then airk service settings --login off.",
                ),
            )
        }
        Refused::Control(response) => native(operation, *response),
        Refused::Unknown => outcome_unknown(None),
        Refused::Setup(error) if error.code == "admin_session_invalid" => {
            refusal(AdminCode::AdminSessionInvalid)
        }
        Refused::Setup(error) if snake_code(&error.code) => {
            let class = if error.is_unknown() {
                ErrorClass::Unavailable
            } else {
                ErrorClass::Refused
            };
            let Ok(body) = serde_json::to_value(&error) else {
                return refusal(AdminCode::AdminInternal);
            };
            let envelope = FailureEnvelope {
                schema: contract::ENVELOPE_SCHEMA.to_owned(),
                ok: false,
                error: ErrorBody {
                    code: error.code,
                    class,
                    retryable: error.retryable,
                    retry_after_ms: None,
                    native: Some(body),
                },
                review: None,
            };
            api(class.status(), &envelope)
        }
        Refused::Setup(_) => refusal(AdminCode::AdminInternal),
    }
}

impl AdminPlane {
    pub fn with_browser_agent_setup(
        mut self,
        settings: ClientSettings,
        startup: BrowserStartup,
    ) -> Self {
        self.browser_agent_setup = Some(AgentSetup {
            settings,
            startup,
            testing: Sessions::default(),
        });
        self
    }

    pub(super) async fn agent_setup(
        &self,
        operation: &str,
        body: &[u8],
        session: access::SessionWatch,
    ) -> Result<HttpResponse, AdminCode> {
        self.require_native_admission()?;
        let writes = matches!(operation, wire::APPLY | wire::STARTUP_SET);
        let authorization = if writes {
            Authorization::AdminLocal
        } else {
            Authorization::AdminLocalRead
        };
        self.require_local_row(operation, authorization)?;
        if !self.browser_access.holds(&session).await {
            return Err(AdminCode::AdminSessionInvalid);
        }
        let setup = self
            .browser_agent_setup
            .as_ref()
            .ok_or(AdminCode::NotYetServed)?;
        let answer = self.agent_setup_answer(setup, operation, body, &session);
        let reply = async {
            Ok(match answer.await {
                Ok(result) => success(operation, result),
                Err(error) => rejected(operation, error),
            })
        };
        if writes {
            // A completed write has one reply. Its custody does not depend on
            // the session still being open, as with personal skills.
            reply.await
        } else {
            self.for_session(session.clone(), reply).await
        }
    }

    async fn agent_setup_answer(
        &self,
        setup: &AgentSetup,
        operation: &str,
        body: &[u8],
        session: &access::SessionWatch,
    ) -> Answer<Value> {
        match operation {
            wire::STATUS => {
                #[derive(serde::Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Empty {}
                decode_object::<Empty>(body)?;
                let endpoint = self.agent_address().await?;
                let places = self.agent_places().await?;
                let (settings, address) = (setup.settings.clone(), endpoint.clone());
                let mut clients = spawn_blocking(move || settings.status(&address))
                    .await
                    .map_err(|_| AdminCode::AdminInternal)?;
                for client in &mut clients {
                    client.default = client
                        .configured_scope
                        .as_deref()
                        .and_then(|id| places.iter().find(|place| place.id == id))
                        .cloned();
                }
                encode(wire::AgentSetupStatus {
                    endpoint,
                    clients,
                    choices: places,
                })
            }
            wire::CONFIG => {
                let wire::AgentSetupConfig { client, default } = decode_object(body)?;
                if let Some(id) = &default {
                    self.agent_place(id).await?;
                }
                let endpoint = self.agent_address().await?;
                let settings = setup.settings.clone();
                encode(
                    spawn_blocking(move || {
                        settings.config(client, None, &endpoint, default.as_deref())
                    })
                    .await
                    .map_err(|_| AdminCode::AdminInternal)??,
                )
            }
            wire::TEST => {
                let wire::AgentSetupTest { client } = decode_object(body)?;
                encode(self.agent_test(setup, client, session).await?)
            }
            wire::PREVIEW => {
                let wire::AgentSetupPreview {
                    client,
                    action,
                    default,
                } = decode_object(body)?;
                let endpoint = self.agent_address().await?;
                let request = self
                    .agent_request(client, action, default, &endpoint)
                    .await?;
                let (settings, now) = (setup.settings.clone(), (self.clock)());
                encode(
                    spawn_blocking(move || settings.preview_for_browser(&request, now, &endpoint))
                        .await
                        .map_err(|_| AdminCode::AdminInternal)??,
                )
            }
            wire::APPLY => {
                let wire::AgentSetupApply {
                    client,
                    action,
                    default,
                    request_id,
                } = decode_object(body)?;
                let endpoint = self.agent_address().await?;
                let request = self
                    .agent_request(client, action, default, &endpoint)
                    .await?;
                let (settings, now) = (setup.settings.clone(), (self.clock)());
                let (access, session, runtime) = (
                    self.browser_access.clone(),
                    session.clone(),
                    Handle::current(),
                );
                encode(
                    spawn_blocking(move || {
                        settings.apply_for_browser(&request, &request_id, now, &endpoint, &|| {
                            runtime.block_on(access.holds(&session))
                        })
                    })
                    .await
                    .map_err(|_| Refused::Unknown)??,
                )
            }
            wire::STARTUP => {
                let wire::StartupRead { change } = decode_object(body)?;
                let mut status = (setup.startup)(None, Arc::new(|| Ok(())))
                    .await
                    .map_err(|error| control_error(*error))?;
                if let Some(change) = change {
                    let until = (self.clock)().saturating_add(REVIEW_MS);
                    status.review = Some(self.startup_review(&status, change, session, until)?);
                }
                encode(status)
            }
            wire::STARTUP_SET => {
                let wire::StartupSave { change, request_id } = decode_object(body)?;
                let expiry = review_expiry(&request_id)?;
                if (self.clock)() >= expiry {
                    return Err(failure(
                        "review_expired",
                        "This review expired. Review the setting again.",
                    ));
                }
                let status = (setup.startup)(None, Arc::new(|| Ok(())))
                    .await
                    .map_err(|error| control_error(*error))?;
                if self
                    .startup_review(&status, change, session, expiry)?
                    .request_id
                    != request_id
                {
                    return Err(failure(
                        "review_changed",
                        "The setting changed. Review it again.",
                    ));
                }
                if !self.browser_access.holds(session).await {
                    return Err(AdminCode::AdminSessionInvalid.into());
                }
                let access = self.browser_access.clone();
                let session = session.clone();
                let runtime = Handle::current();
                let allowed = Arc::new(move || {
                    if runtime.block_on(access.holds(&session)) {
                        Ok(())
                    } else {
                        Err("admin_session_invalid")
                    }
                });
                let write = StartupWrite {
                    change,
                    login: status.login,
                    keep_running: status.keep_running,
                };
                let saved = (setup.startup)(Some(write), allowed)
                    .await
                    .map_err(|error| control_error(*error))?;
                encode(saved)
            }
            _ => Err(AdminCode::AdminOperationUnknown.into()),
        }
    }

    async fn agent_address(&self) -> Answer<String> {
        match (self.dispatch)(ControlMethod::AgentEndpoint {}).await {
            Ok(ControlResponse::AgentEndpoint { endpoint, .. }) => Ok(endpoint.url.to_string()),
            Ok(other) => Err(control_error(other)),
            Err(_) => Err(AdminCode::ServiceDraining.into()),
        }
    }

    async fn agent_request(
        &self,
        client: Client,
        action: ClientAction,
        default: Option<String>,
        endpoint: &str,
    ) -> Answer<SetupRequest> {
        let connect = match (action, default) {
            (ClientAction::Connect, Some(id)) => {
                let default = self.agent_place(&id).await?;
                if default.available == 0 {
                    return Err(failure(
                        "default_unusable",
                        "The default search location has no folder available to agents.",
                    ));
                }
                Some(Connection {
                    url: endpoint.to_owned(),
                    default,
                })
            }
            (ClientAction::Disconnect, None) => None,
            _ => return Err(AdminCode::AdminMalformedRequest.into()),
        };
        Ok(SetupRequest {
            client,
            project: None,
            connect,
        })
    }

    async fn agent_place(&self, id: &str) -> Answer<DefaultLocation> {
        if id.parse::<IndexId>().is_err() && id.parse::<QueryProjectId>().is_err() {
            return Err(AdminCode::AdminMalformedRequest.into());
        }
        self.agent_places()
            .await?
            .into_iter()
            .find(|place| place.id == id)
            .ok_or_else(|| {
                failure(
                    "default_unusable",
                    "The default search location is unavailable.",
                )
            })
    }

    async fn agent_places(&self) -> Answer<Vec<DefaultLocation>> {
        let listing = self
            .browser_catalog
            .as_ref()
            .ok_or(AdminCode::NotYetServed)?()
        .await
        .map_err(|code| control_error(ControlResponse::Failure { code: code.into() }))?;
        let revision = listing.revision.ok_or(AdminCode::AdminInternal)?;
        let mut available = BTreeSet::new();
        let mut after: Option<airk_core::catalog_management::CatalogCursor> = None;
        loop {
            let request = CatalogPageRequest {
                kind: CatalogKind::Availability,
                index_id: None,
                project_id: None,
                after: after.clone(),
                expected_catalog_revision: Some(revision),
                limit: MAX_SELECTION,
                max_bytes: MAX_PAGE_BYTES,
            };
            let response = (self.dispatch)(ControlMethod::CatalogPage { request })
                .await
                .map_err(|_| AdminCode::ServiceDraining)?;
            let ControlResponse::CatalogPage { page, .. } = response else {
                return Err(control_error(response));
            };
            for item in page.items {
                let CatalogItem::Availability(row) = item else {
                    return Err(AdminCode::AdminInternal.into());
                };
                if row.enabled && row.review.is_none() {
                    available.insert(row.index_id);
                }
            }
            match page.continuation {
                None => return Ok(choices(listing, &available)),
                Some(next) if after.as_ref().is_none_or(|last| last.after < next.after) => {
                    after = Some(next)
                }
                _ => return Err(AdminCode::AdminInternal.into()),
            }
        }
    }

    async fn agent_test(
        &self,
        setup: &AgentSetup,
        client: Client,
        session: &access::SessionWatch,
    ) -> Answer<ConnectionReport> {
        let deadline = Instant::now() + TIME;
        let id = session.identity();
        if !setup
            .testing
            .lock()
            .map_err(|_| AdminCode::AdminInternal)?
            .insert(id)
        {
            return Err(SetupRefusal::new(
                "agent_test_running",
                "A test is already running in this browser session.",
            )
            .retryable()
            .into());
        }
        let testing = Testing(setup.testing.clone(), id);
        let cancel = BrowserTest(Cancellation::default());
        let endpoint = tokio::time::timeout_at(deadline.into(), self.agent_address()).await;
        let service = match endpoint {
            Ok(Ok(address)) => Ok(Some(address)),
            Ok(Err(Refused::Control(_))) => Ok(None),
            _ => Err(Ended::failed(
                "service_unanswered",
                "AIRK did not answer.",
                "Check AIRK with: airk service status",
            )),
        };
        let (settings, plane, runtime) = (setup.settings.clone(), self.clone(), Handle::current());
        let cancellation = cancel.0.clone();
        let mut worker = spawn_blocking(move || {
            let _testing = testing;
            settings.check_while(
                Test {
                    client,
                    project: None,
                    service,
                    deadline,
                    cause: &|id| {
                        runtime.block_on(async {
                            tokio::time::timeout_at(deadline.into(), plane.agent_index_cause(id))
                                .await
                                .ok()
                                .flatten()
                        })
                    },
                },
                cancellation,
            )
        });
        // In addition to client disconnect (which drops cancel), stop an
        // in-flight MCP exchange when this sign-in ends.
        loop {
            tokio::select! {
                answer = &mut worker => return Ok(answer.map_err(|_| AdminCode::AdminInternal)??),
                _ = tokio::time::sleep(std::time::Duration::from_millis(250)) => {
                    if !session.live() { return Err(AdminCode::AdminSessionInvalid.into()); }
                }
            }
        }
    }

    async fn agent_index_cause(&self, id: IndexId) -> Option<IndexCause> {
        let listing = self.browser_catalog.as_ref()?().await.ok()?;
        let folder = listing
            .indexes
            .iter()
            .find(|index| index.id == id && !index.tombstone)?;
        if let Ok(ControlResponse::Progress {
            observation,
            pending_job,
            queued_jobs,
            ..
        }) = (self.dispatch)(ControlMethod::Progress {
            project: folder.backing.binding,
        })
        .await
            && (pending_job.is_some()
                || !queued_jobs.is_empty()
                || observation.is_some_and(|status| {
                    matches!(status.job.state, JobState::Pending | JobState::Running)
                }))
        {
            return Some(IndexCause::Pending);
        }
        // Only a folder the agent reply already named reaches this observation.
        let body = serde_json::to_vec(&IndexStatusRequest { index_id: id }).ok()?;
        let result: Value = serde_json::from_slice(
            &self
                .index_status(&body)
                .await
                .ok()?
                .into_body()
                .collect()
                .await
                .ok()?
                .to_bytes(),
        )
        .ok()?;
        let reason: FreshnessReason = serde_json::from_value(
            result
                .pointer("/result/result/structuredContent/freshness/reason")?
                .clone(),
        )
        .ok()?;
        (reason == FreshnessReason::NeverIndexed).then_some(IndexCause::Missing)
    }

    fn startup_review(
        &self,
        status: &StartupStatus,
        change: StartupChange,
        session: &access::SessionWatch,
        expiry: u64,
    ) -> Answer<StartupReview> {
        let (from, login) = match change.setting {
            StartupSetting::Login => {
                if !status.login.supported {
                    return Err(failure(
                        "login_startup_unsupported",
                        status
                            .login
                            .detail
                            .as_deref()
                            .unwrap_or("AIRK does not manage sign-in startup here."),
                    ));
                }
                (status.login.registered, Some(&status.login))
            }
            StartupSetting::KeepRunning => (status.keep_running, None),
        };
        let material =
            serde_json::to_vec(&(change, from, login, status.explicitly_stopped, expiry))
                .map_err(|_| AdminCode::AdminInternal)?;
        let digest = framed_digest(
            b"airk.admin.startup.review/1",
            &[&session.identity(), self.instance.as_bytes(), &material],
        );
        Ok(StartupReview {
            change,
            from,
            request_id: format!("startup_{expiry:016x}{digest}"),
            expires_at_unix_ms: expiry,
        })
    }
}

fn review_expiry(request_id: &str) -> Answer<u64> {
    let hex = request_id
        .strip_prefix("startup_")
        .filter(|s| {
            s.len() == 80
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
        .ok_or_else(|| failure("invalid_request_id", "This is not a startup review ID."))?;
    u64::from_str_radix(&hex[..16], 16)
        .map_err(|_| failure("invalid_request_id", "This is not a startup review ID."))
}

fn choices(listing: CatalogListing, available: &BTreeSet<IndexId>) -> Vec<DefaultLocation> {
    let count = |n| u32::try_from(n).unwrap_or(u32::MAX);
    let mut choices = Vec::new();
    for folder in listing.indexes.iter().filter(|folder| !folder.tombstone) {
        choices.push(DefaultLocation {
            kind: LocationKind::Folder,
            id: folder.id.to_string(),
            name: folder.name.clone(),
            folders: 1,
            available: u32::from(available.contains(&folder.id)),
        });
    }
    for group in listing.projects {
        let members: BTreeSet<_> = listing
            .memberships
            .iter()
            .filter(|member| member.project_id == group.id)
            .map(|member| member.index_id)
            .collect();
        choices.push(DefaultLocation {
            kind: LocationKind::Group,
            id: group.id.to_string(),
            name: group.name,
            folders: count(members.len()),
            available: count(members.intersection(available).count()),
        });
    }
    choices
}

#[cfg(test)]
mod tests {
    use super::super::evidence::tests::{answer, cookie, parent, post, refuses_every_stranger};
    use super::*;
    use serde_json::json;

    const CALLS: [(&str, &str); 7] = [
        ("agents.status", "{}"),
        ("agents.config", r#"{"client":"codex","default":null}"#),
        ("agents.test", r#"{"client":"codex"}"#),
        (
            "agents.preview",
            r#"{"client":"codex","action":"disconnect","default":null}"#,
        ),
        (
            "agents.apply",
            r#"{"client":"codex","action":"disconnect","default":null,"request_id":"untrusted"}"#,
        ),
        ("service.startup", "{}"),
        (
            "service.startup_set",
            r#"{"change":{"setting":"login","to":false},"request_id":"untrusted"}"#,
        ),
    ];

    fn plane(startup: BrowserStartup) -> AdminPlane {
        let settings = ClientSettings::new(Default::default());
        AdminPlane::new(
            Arc::new(|_| Box::pin(async { panic!("unexpected native dispatch") })),
            Incarnation::from_bytes([9; 16]),
        )
        .with_browser_agent_setup(settings, startup)
        .with_read_parent(parent())
    }

    #[tokio::test]
    async fn agent_setup_refuses_every_entry_without_an_admitted_browser() {
        let plane = plane(Arc::new(|_, _| panic!("refused browser reached startup")));
        for (operation, body) in CALLS {
            let path = format!("/admin/api/v1/call/{operation}");
            refuses_every_stranger(&plane, &path, body).await;
            let request = post(
                &path,
                ("authorization", format!("Bearer {}", access::TEST_SECRET)),
                " ".repeat(MAX_REQUEST_BODY_BYTES as usize + 1),
            );
            let (status, reply) = answer(&plane, request).await;
            assert_eq!(
                (status, reply["error"]["code"].as_str()),
                (401, Some("admin_session_invalid")),
                "{operation}"
            );
        }
    }

    #[tokio::test]
    async fn startup_preview_is_read_only_and_admin_receives_the_sign_in_remedy() {
        const MESSAGE: &str = "launchd absence unverified. Check the AIRK entry in the system sign-in settings before trying again.";
        let plane = plane(Arc::new(|write, _| {
            Box::pin(async move {
                if let Some(write) = write {
                    assert_eq!(write.change.setting, StartupSetting::Login);
                    assert!(!write.change.to);
                    let reply: ControlResponse = serde_json::from_value(json!({
                        "status":"login_startup_refused",
                        "code":"login_startup_ownership_unproven",
                        "message":MESSAGE,
                    }))
                    .unwrap();
                    return Err(Box::new(reply));
                }
                Ok(StartupStatus {
                    login: LoginStartupStatus {
                        schema: 1,
                        supported: true,
                        registered: true,
                        command: None,
                        detail: None,
                    },
                    keep_running: false,
                    needed_by: vec![],
                    explicitly_stopped: false,
                    review: None,
                })
            })
        }));
        let change = json!({"setting":"login","to":false});
        let (status, preview) = answer(
            &plane,
            post(
                "/admin/api/v1/call/service.startup",
                cookie(),
                json!({ "change":change }).to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{preview}");
        assert_eq!(preview["result"]["login"]["registered"], true);
        let (status, reply) = answer(
            &plane,
            post(
                "/admin/api/v1/call/service.startup_set",
                cookie(),
                json!({ "change":change, "request_id":preview["result"]["review"]["request_id"] })
                    .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 409, "{reply}");
        assert_eq!(reply["error"]["code"], "login_startup_ownership_unproven");
        assert_eq!(reply["error"]["native"]["message"], MESSAGE);
    }
}
