// SPDX-License-Identifier: Apache-2.0
//! Evidence for the page of one admitted browser session.
//!
//! This is the only loopback route that may name a base (read contract,
//! section 5). The account that owns the service signed the browser in, so the
//! service reads as the owner. That audience is an argument the service's hook
//! sets: no member of the request can name, set or widen it. The plane decodes
//! the request, holds the session through delivery and renders the native
//! reply unchanged.
//!
//! A sign-out and the end of the session's age stop every reply that is still
//! being written. A replaced access secret is noticed directly before the first
//! byte of a reply, and by the next request. A reply that may not start is replaced by
//! a complete refusal without evidence ([`ReplyDelivery`]).
use super::*;
use airk_core::{
    evidence_read::{EvidenceReadError, EvidenceReadRequest, EvidenceRefused},
    identity::framed_digest,
    location_tree::{LocationTreeRequest, TREE_OPERATION},
    read_attempt::ReadAttemptBudget,
    usage::ClientFamily,
};
use airk_mcp::read_attempt::{ReadAttemptContext, ReadDeliveryGuard, ReadDeliveryGuardFactory};
use contract::{Authorization, local};
use std::{io, time::Instant};

/// One decoded browser read.
pub enum BrowserEvidenceRead {
    Read(Box<EvidenceReadRequest>),
    Locations(Box<LocationTreeRequest>),
}

/// The service's reader. It runs with the owner's audience and custody.
pub type BrowserEvidence = Arc<
    dyn Fn(
            BrowserEvidenceRead,
            ReadAttemptContext,
        ) -> Pin<Box<dyn Future<Output = ControlResponse> + Send>>
        + Send
        + Sync,
>;

impl BrowserEvidenceRead {
    /// The one deadline of this read, from here to the last written byte. A
    /// limit that is out of range stays with the read itself, which refuses it.
    fn narrow(&self, context: ReadAttemptContext) -> ReadAttemptContext {
        let (tool, limit) = match self {
            Self::Read(request) => (
                request.operation.tool(),
                request
                    .operation
                    .settle(request.limits)
                    .map(|limits| limits.time_ms)
                    .ok(),
            ),
            Self::Locations(request) => (
                TREE_OPERATION,
                request.limits.settle().map(|limits| limits.time_ms).ok(),
            ),
        };
        let context = context.for_call(tool);
        match limit {
            Some(limit) => context.narrowed(Instant::now() + Duration::from_millis(limit)),
            None => context,
        }
    }

    fn set_attempt(&mut self, attempt: ReadAttemptBudget) {
        match self {
            Self::Read(request) => request.read_attempt = attempt,
            Self::Locations(request) => request.read_attempt = attempt,
        }
    }
}

/// How the listener delivers a reply that belongs to a browser session.
#[derive(Clone)]
pub(crate) struct ReplyDelivery {
    /// No byte leaves after this moment.
    pub deadline: Option<Instant>,
    /// The complete HTTP response that leaves instead when access ended before
    /// the first byte. It names no evidence.
    pub withheld: Bytes,
    /// Whether the session still holds. The socket asks directly before each
    /// attempt to write the first byte.
    pub holds: SessionHolds,
}

pub(crate) type SessionHolds =
    Arc<dyn Fn() -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync>;

/// `response` as it goes over the wire, closing its connection.
async fn frame(response: HttpResponse) -> Bytes {
    let (parts, body) = response.into_parts();
    let body = match body.collect().await {
        Ok(body) => body.to_bytes(),
        Err(never) => match never {},
    };
    let mut frame = format!("HTTP/1.1 {}\r\nconnection: close\r\n", parts.status).into_bytes();
    for (name, value) in &parts.headers {
        frame.extend_from_slice(name.as_str().as_bytes());
        frame.extend_from_slice(b": ");
        frame.extend_from_slice(value.as_bytes());
        frame.extend_from_slice(b"\r\n");
    }
    frame.extend_from_slice(b"\r\n");
    frame.extend_from_slice(&body);
    frame.into()
}

/// Ends delivery when the browser session that asked has ended.
struct SessionDelivery {
    session: access::SessionWatch,
    /// The service's own guard, for a reply with evidence.
    service: Option<Arc<dyn ReadDeliveryGuard>>,
    digest: Sha256Digest,
}

impl ReadDeliveryGuard for SessionDelivery {
    fn bindings_digest(&self) -> Sha256Digest {
        self.digest
    }

    fn check_live(&self) -> io::Result<()> {
        if !self.session.live() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "browser session ended",
            ));
        }
        self.service
            .as_ref()
            .map_or(Ok(()), |service| service.check_live())
    }

    fn poll(&self, effect: &mut dyn FnMut() -> Poll<io::Result<usize>>) -> Poll<io::Result<usize>> {
        match self.check_live() {
            Ok(()) => match &self.service {
                Some(service) => service.poll(effect),
                None => effect(),
            },
            Err(error) => Poll::Ready(Err(error)),
        }
    }
}

fn session_guard(
    session: access::SessionWatch,
    service: Option<ReadDeliveryGuardFactory>,
) -> ReadDeliveryGuardFactory {
    Arc::new(move |context| {
        let service = service
            .as_ref()
            .map(|service| service(context))
            .transpose()?;
        let bindings = service
            .as_ref()
            .map(|service| service.bindings_digest().to_string())
            .unwrap_or_default();
        let digest = framed_digest(
            b"airk.browser-evidence-delivery/1",
            &[bindings.as_bytes(), &session.identity()],
        );
        Ok(Arc::new(SessionDelivery {
            session: session.clone(),
            service,
            digest,
        }))
    })
}

/// `body` with the members only the service may set. A body that already names
/// one of them is refused as a duplicate, like any unknown member.
fn decode<T: serde::de::DeserializeOwned>(
    body: &[u8],
    members: &impl serde::Serialize,
) -> Result<T, AdminCode> {
    let malformed = |_| AdminCode::AdminMalformedRequest;
    // One closed document, before anything is joined to it.
    let text = std::str::from_utf8(body)
        .map_err(|_| AdminCode::AdminMalformedRequest)?
        .trim();
    serde_json::from_str::<&serde_json::value::RawValue>(text).map_err(malformed)?;
    let rest = text
        .strip_prefix('{')
        .ok_or(AdminCode::AdminMalformedRequest)?
        .trim_start();
    let mut joined = serde_json::to_string(members).map_err(malformed)?;
    joined.pop();
    if rest != "}" {
        joined.push(',');
    }
    joined.push_str(rest);
    serde_json::from_str(&joined).map_err(malformed)
}

#[derive(serde::Serialize)]
struct ReadMembers {
    usage_client: ClientFamily,
    read_attempt: ReadAttemptBudget,
}

#[derive(serde::Serialize)]
struct LocationMembers {
    read_attempt: ReadAttemptBudget,
}

fn request(
    operation: &str,
    body: &[u8],
    read_attempt: ReadAttemptBudget,
) -> Result<BrowserEvidenceRead, AdminCode> {
    Ok(match operation {
        local::EVIDENCE_READ_OPERATION => BrowserEvidenceRead::Read(decode(
            body,
            &ReadMembers {
                usage_client: ClientFamily::Workbench,
                read_attempt,
            },
        )?),
        _ => BrowserEvidenceRead::Locations(decode(body, &LocationMembers { read_attempt })?),
    })
}

impl AdminPlane {
    /// Serve evidence to an admitted browser session.
    pub fn with_browser_evidence(mut self, reader: BrowserEvidence) -> Self {
        self.browser_evidence = Some(reader);
        self
    }

    pub(super) async fn evidence(
        &self,
        operation: &str,
        body: &[u8],
        session: access::SessionWatch,
    ) -> Result<HttpResponse, AdminCode> {
        self.require_native_admission()?;
        self.require_local_row(operation, Authorization::AdminLocalRead)?;
        let (Some(reader), Some(service)) = (&self.browser_evidence, &self.delivery_guard_factory)
        else {
            return Err(AdminCode::NotYetServed);
        };
        let context = self
            .read_parent
            .clone()
            .ok_or(AdminCode::AdminInternal)?
            .with_delivery_guard_factory(session_guard(session.clone(), Some(service.clone())));
        let id = mutations::identity(&self.random)?;
        let attempt = |context: &ReadAttemptContext| {
            airk_host::read_attempt::encode(context, id).map_err(|_| AdminCode::AdminInternal)
        };
        let mut request = request(operation, body, attempt(&context)?)?;
        // The read, its custody and the socket share this one deadline.
        let context = request.narrow(context);
        request.set_attempt(attempt(&context)?);
        // Held from before the read until the last byte is written.
        context
            .retain_delivery()
            .map_err(|_| AdminCode::ServiceDraining)?;
        let mut response = self
            .evidence_reply(
                operation,
                reader(request, context.clone()),
                &session,
                &context,
            )
            .await
            .unwrap_or_else(refusal);
        let withheld = refused(operation, EvidenceRefused::ScopedReadUnavailable.error());
        response.extensions_mut().insert(ReplyDelivery {
            deadline: Some(context.deadline()),
            withheld: frame(withheld).await,
            holds: self.holds(session),
        });
        Ok(response)
    }

    fn holds(&self, session: access::SessionWatch) -> SessionHolds {
        let access = self.browser_access.clone();
        Arc::new(move || {
            let (access, session) = (access.clone(), session.clone());
            Box::pin(async move { access.holds(&session).await })
        })
    }

    async fn evidence_reply(
        &self,
        operation: &str,
        read: impl Future<Output = ControlResponse>,
        session: &access::SessionWatch,
        context: &ReadAttemptContext,
    ) -> Result<HttpResponse, AdminCode> {
        let response = read.await;
        // Nothing the read found may leave once the session has ended.
        let still_signed_in = self.browser_access.holds(session).await;
        if !still_signed_in || context.check_delivery_live().is_err() {
            return Ok(refused(
                operation,
                EvidenceRefused::ScopedReadUnavailable.error(),
            ));
        }
        self.require_native_admission()?;
        Ok(match response {
            ControlResponse::EvidenceRead { .. } | ControlResponse::LocationTree { .. } => success(
                operation,
                serde_json::to_value(response).map_err(|_| AdminCode::AdminInternal)?,
            ),
            ControlResponse::EvidenceReadFailed { error } => refused(operation, *error),
            // The location tree refuses with the ordinary service replies.
            other => native(operation, other),
        })
    }

    /// Interpret a draft for a live page, independent of its evidence scope.
    pub(super) async fn search_expression(
        &self,
        body: &[u8],
        session: access::SessionWatch,
    ) -> Result<HttpResponse, AdminCode> {
        use airk_core::search_expression::{SearchExpressionRequest, handle};

        let operation = local::SEARCH_EXPRESSION_OPERATION;
        self.require_native_admission()?;
        self.require_local_row(operation, Authorization::AdminLocalRead)?;
        self.for_session(session.clone(), async {
            if !self.browser_access.holds(&session).await {
                return Err(AdminCode::AdminSessionInvalid);
            }
            let request: SearchExpressionRequest = local::decode_object(body)?;
            let reply =
                serde_json::to_value(handle(request)).map_err(|_| AdminCode::AdminInternal)?;
            Ok(success(operation, serde_json::json!({ "reply": reply })))
        })
        .await
    }

    /// `POST /admin/api/v1/session/opening`: the opening of the session that
    /// entered, once. Another session gets the ordinary empty answer.
    pub(super) async fn opening(
        &self,
        body: &[u8],
        session: access::SessionWatch,
    ) -> Result<HttpResponse, AdminCode> {
        let request: local::OpeningRequest = local::decode_object(body)?;
        self.for_session(session.clone(), async {
            // The body may have come after the end of the session.
            if !self.browser_access.holds(&session).await {
                return Err(AdminCode::AdminSessionInvalid);
            }
            let opening = self.browser_access.take_opening(&request.open, &session)?;
            Ok(success(
                "session.opening",
                serde_json::json!({ "opening": opening }),
            ))
        })
        .await
    }

    /// A reply that belongs to `session` until its last byte. When the session
    /// has ended before the first byte, a complete refusal leaves instead.
    pub(super) async fn for_session(
        &self,
        session: access::SessionWatch,
        reply: impl Future<Output = Result<HttpResponse, AdminCode>>,
    ) -> Result<HttpResponse, AdminCode> {
        let context = self
            .read_parent
            .clone()
            .ok_or(AdminCode::AdminInternal)?
            .with_delivery_guard_factory(session_guard(session.clone(), None));
        context
            .retain_delivery()
            .map_err(|_| AdminCode::ServiceDraining)?;
        let mut response = reply.await.unwrap_or_else(refusal);
        response.extensions_mut().insert(ReplyDelivery {
            deadline: None,
            withheld: frame(refusal(AdminCode::AdminSessionInvalid)).await,
            holds: self.holds(session),
        });
        Ok(response)
    }
}

/// A typed native refusal, with its own code and retry.
fn refused(operation: &str, error: EvidenceReadError) -> HttpResponse {
    if !snake_code(&error.code) {
        return refusal(AdminCode::AdminInternal);
    }
    let (code, retryable, retry_after_ms) =
        (error.code.clone(), error.retryable, error.retry_after_ms);
    let native = if operation == local::EVIDENCE_READ_OPERATION {
        serde_json::to_value(ControlResponse::EvidenceReadFailed {
            error: Box::new(error),
        })
    } else {
        serde_json::to_value(ControlResponse::Failure { code: code.clone() })
    };
    let Ok(native) = native else {
        return refusal(AdminCode::AdminInternal);
    };
    let envelope = FailureEnvelope {
        schema: contract::ENVELOPE_SCHEMA.to_owned(),
        ok: false,
        error: ErrorBody {
            code,
            class: ErrorClass::Refused,
            retryable,
            retry_after_ms,
            native: Some(native),
        },
        review: None,
    };
    api(ErrorClass::Refused.status(), &envelope)
}

#[cfg(test)]
pub(super) mod tests;
