// SPDX-License-Identifier: Apache-2.0
//! The request journal client (split step 3c.3c; contracts §2.4): keyed job
//! requests through M5–M8. A key is minted once per intent; an uncertain
//! outcome never mints another (the saved key is kept for `service requests
//! retry`), and only a definitive M5 refusal is reported as nothing done.
use crate::{
    contract::{ErrorLine, ExitClass},
    service::Target,
};
use airk_core::{
    identity::Incarnation,
    service::{
        ControlMethod, ControlResponse, JobKind, PendingClientRequest, ProjectBinding, RequestKey,
    },
    service_configuration::{ConfigurationDraft, ConfigurationRequest},
};
use std::time::Duration;

/// How long an unknown epoch outcome is retried, as the CLI did.
const EPOCH_BUDGET: Duration = Duration::from_secs(15);

/// The guidance `airk` added to a source-change refusal, naming `airk`.
pub fn refusal_guidance(code: &str) -> Option<&'static str> {
    (code == "source_change_review_required").then_some(
        "Review the Index's sources or retirement in Indexing, or prepare a CatalogSourceMutationDraft through 'airk service rpc'",
    )
}

fn refused(code: &str, message: String) -> ErrorLine {
    ErrorLine::new(ExitClass::Refused, code, false, &message)
}

/// A fresh random identity for a caller or a nonce.
pub fn mint() -> Result<Incarnation, ErrorLine> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| {
        ErrorLine::new(
            ExitClass::Internal,
            "internal",
            false,
            &format!("identity: {error}"),
        )
    })?;
    Ok(Incarnation::from_bytes(bytes))
}

/// The current `(namespace, epoch)`; only `registry_response_unknown_retry_with_key`
/// is retried, within 15 s.
pub fn epoch<'a>(
    control: impl Into<Target<'a>>,
    version: &str,
) -> Result<(Incarnation, u64), ErrorLine> {
    let control = control.into();
    epoch_with(|| crate::service::request(control, ControlMethod::RequestEpoch, version))
}

fn epoch_with(
    mut request: impl FnMut() -> Result<ControlResponse, ErrorLine>,
) -> Result<(Incarnation, u64), ErrorLine> {
    let deadline = std::time::Instant::now() + EPOCH_BUDGET;
    loop {
        match request()? {
            ControlResponse::RequestEpoch { namespace, epoch } => return Ok((namespace, epoch)),
            ControlResponse::Failure { code }
                if code == "registry_response_unknown_retry_with_key"
                    && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(100));
            }
            other => return Err(crate::service::refusal(&other)),
        }
    }
}

/// U103: retry a failed job with a fresh request key. Retries are not saved
/// client requests (the journal holds `Enqueue` and `ConfigureProject`); a
/// lost reply is an unknown outcome, and `jobs get` reads the job.
pub fn retry<'a>(
    control: impl Into<Target<'a>>,
    version: &str,
    id: airk_core::identity::Sha256Digest,
) -> Result<ControlResponse, ErrorLine> {
    let control = control.into();
    let (namespace, epoch) = epoch(control, version)?;
    let key = RequestKey {
        namespace,
        epoch,
        nonce: mint()?,
    };
    crate::service::request(
        control,
        ControlMethod::Retry {
            id,
            caller: mint()?,
            key,
        },
        version,
    )
}

/// M5: journal a keyed `Enqueue` and return its nonce.
pub fn prepare<'a>(
    control: impl Into<Target<'a>>,
    version: &str,
    project: ProjectBinding,
    kind: JobKind,
) -> Result<Incarnation, ErrorLine> {
    let control = control.into();
    prepare_at(control, version, project, kind, None)
}

#[derive(Clone, Copy)]
pub(crate) struct CatalogJobFence {
    pub(crate) instance: Incarnation,
    pub(crate) namespace: Incarnation,
}

pub(crate) fn prepare_at<'a>(
    control: impl Into<Target<'a>>,
    version: &str,
    project: ProjectBinding,
    kind: JobKind,
    fence: Option<CatalogJobFence>,
) -> Result<Incarnation, ErrorLine> {
    let control = control.into();
    journal_with(
        fence,
        |method, instance| crate::service::request_fenced(control, method, version, instance),
        |caller, key| ControlMethod::Enqueue {
            project,
            caller,
            key,
            kind,
        },
    )
}

/// M9: the guarded configuration request for a draft.
pub fn configuration<'a>(
    control: impl Into<Target<'a>>,
    version: &str,
    project: ProjectBinding,
    draft: ConfigurationDraft,
) -> Result<ConfigurationRequest, ErrorLine> {
    let control = control.into();
    match crate::service::request(
        control,
        ControlMethod::PrepareConfiguration { project, draft },
        version,
    )? {
        ControlResponse::ConfigurationPrepared { request } => Ok(*request),
        response @ ControlResponse::ConfigurationRefused { .. } => {
            let ControlResponse::ConfigurationRefused { message } = &response else {
                unreachable!()
            };
            let mut line = ErrorLine::new(ExitClass::Refused, "operation_failed", false, message);
            line.native = serde_json::to_value(&response).ok();
            Err(line)
        }
        other => Err(crate::service::refusal(&other)),
    }
}

/// M9 then M5, in `airk`'s order: prepare the draft, then journal the keyed
/// `ConfigureProject`; returns the nonce.
pub fn prepare_configuration<'a>(
    control: impl Into<Target<'a>>,
    version: &str,
    project: ProjectBinding,
    draft: ConfigurationDraft,
) -> Result<Incarnation, ErrorLine> {
    let control = control.into();
    let request = Box::new(configuration(control, version, project, draft)?);
    journal_with(
        None,
        |method, instance| crate::service::request_fenced(control, method, version, instance),
        |caller, key| ControlMethod::ConfigureProject {
            project,
            caller,
            key,
            request,
        },
    )
}

/// M5 for one keyed request: the epoch, a caller and nonce minted once.
fn journal_with(
    fence: Option<CatalogJobFence>,
    mut call: impl FnMut(ControlMethod, Option<Incarnation>) -> Result<ControlResponse, ErrorLine>,
    request: impl FnOnce(Incarnation, RequestKey) -> ControlMethod,
) -> Result<Incarnation, ErrorLine> {
    let instance = fence.map(|fence| fence.instance);
    let (namespace, epoch) = epoch_with(|| call(ControlMethod::RequestEpoch, instance))?;
    if fence.is_some_and(|fence| fence.namespace != namespace) {
        return Err(refused(
            "scoped_read_unavailable",
            "The selected catalog changed before indexing. Select the index again.".into(),
        ));
    }
    let caller = mint()?;
    let key = RequestKey {
        namespace,
        epoch,
        nonce: mint()?,
    };
    let method = ControlMethod::ClientRequestPrepare {
        caller,
        key: key.clone(),
        request: Box::new(request(caller, key)),
    };
    match call(method, instance) {
        Ok(ControlResponse::ClientRequestPrepared { nonce, .. }) => Ok(nonce),
        Ok(ControlResponse::Failure { code }) => {
            Err(refused(&code, format!("native request refused: {code}")))
        }
        Ok(other) => Err(crate::service::refusal(&other)),
        // A lost M5 reply leaves nothing to retry here; the CLI reported it.
        Err(line) => Err(line),
    }
}

/// M7: submit the saved request by nonce. A job is the answer; a refusal or
/// an unknown outcome keeps the saved key for `service requests retry`.
pub fn submit<'a>(
    control: impl Into<Target<'a>>,
    version: &str,
    nonce: Incarnation,
) -> Result<ControlResponse, ErrorLine> {
    let control = control.into();
    submit_at(control, version, nonce, None)
}

pub(crate) fn submit_at<'a>(
    control: impl Into<Target<'a>>,
    version: &str,
    nonce: Incarnation,
    instance: Option<Incarnation>,
) -> Result<ControlResponse, ErrorLine> {
    let control = control.into();
    match crate::service::request_fenced(
        control,
        ControlMethod::ClientRequestSubmit { nonce },
        version,
        instance,
    ) {
        Ok(response @ ControlResponse::Job { .. }) => Ok(response),
        Ok(ref response @ ControlResponse::Failure { ref code })
            if code == crate::service::REGISTRY_OUTCOME_UNKNOWN =>
        {
            let mut line = crate::service::refusal(response);
            line.message = format!(
                "The registry did not confirm the saved request. Use airk service requests --runtime-dir <control> retry {nonce} with the same control directory."
            );
            Err(line)
        }
        Ok(ControlResponse::Failure { code }) => {
            let guidance = refusal_guidance(&code)
                .map(|guidance| format!("; {guidance}"))
                .unwrap_or_default();
            Err(refused(
                &code,
                format!("native request refused: {code}{guidance}; saved key is preserved"),
            ))
        }
        Ok(_) => Err(ErrorLine::new(
            ExitClass::OutcomeUnknown,
            "service_request_outcome_unknown",
            false,
            "native request outcome unknown; saved key is preserved",
        )),
        Err(mut line) => {
            if line.class == ExitClass::Internal {
                line.class = ExitClass::OutcomeUnknown;
                line.code = "service_request_outcome_unknown".into();
                line.message = format!("{}; saved key is preserved", line.message);
            }
            Err(line)
        }
    }
}

/// M6: the journaled requests.
pub fn list<'a>(
    control: impl Into<Target<'a>>,
    version: &str,
) -> Result<Vec<PendingClientRequest>, ErrorLine> {
    let control = control.into();
    list_with_capacity(control, version).map(|(pending, _)| pending)
}

/// M6: only the typed journal observation may reach a caller, including in full output.
pub(crate) fn list_with_capacity<'a>(
    control: impl Into<Target<'a>>,
    version: &str,
) -> Result<(Vec<PendingClientRequest>, usize), ErrorLine> {
    let control = control.into();
    match crate::service::request(control, ControlMethod::ClientRequestList {}, version)? {
        ControlResponse::ClientRequests { pending, capacity } => Ok((pending, capacity)),
        other => Err(crate::service::refusal(&other)),
    }
}

/// M8: forget the saved request; never cancels native work.
pub fn forget<'a>(
    control: impl Into<Target<'a>>,
    version: &str,
    nonce: Incarnation,
) -> Result<bool, ErrorLine> {
    let control = control.into();
    forget_at(control, version, nonce, None)
}

pub(crate) fn forget_at<'a>(
    control: impl Into<Target<'a>>,
    version: &str,
    nonce: Incarnation,
    instance: Option<Incarnation>,
) -> Result<bool, ErrorLine> {
    let control = control.into();
    match crate::service::request_fenced(
        control,
        ControlMethod::ClientRequestForget { nonce },
        version,
        instance,
    )? {
        ControlResponse::ClientRequestForgotten { existed, .. } => Ok(existed),
        other => Err(crate::service::refusal(&other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_refresh_refuses_replacement_namespace_before_journaling() {
        let fence = CatalogJobFence {
            instance: Incarnation::from_bytes([1; 16]),
            namespace: Incarnation::from_bytes([2; 16]),
        };
        let error = journal_with(
            Some(fence),
            |method, instance| {
                assert!(matches!(method, ControlMethod::RequestEpoch));
                assert_eq!(instance, Some(fence.instance));
                Ok(ControlResponse::RequestEpoch {
                    namespace: Incarnation::from_bytes([3; 16]),
                    epoch: 1,
                })
            },
            |_, _| panic!("a replacement namespace must never receive a refresh request"),
        )
        .unwrap_err();
        assert_eq!(error.code, "scoped_read_unavailable");
    }

    #[test]
    fn trim_refresh_keeps_instance_fence_between_epoch_and_prepare() {
        let fence = CatalogJobFence {
            instance: Incarnation::from_bytes([1; 16]),
            namespace: Incarnation::from_bytes([2; 16]),
        };
        let mut calls = 0;
        let error = journal_with(
            Some(fence),
            |method, instance| {
                assert_eq!(instance, Some(fence.instance));
                calls += 1;
                match method {
                    ControlMethod::RequestEpoch => Ok(ControlResponse::RequestEpoch {
                        namespace: fence.namespace,
                        epoch: 1,
                    }),
                    ControlMethod::ClientRequestPrepare { key, .. } => {
                        assert_eq!(key.namespace, fence.namespace);
                        Ok(ControlResponse::Failure {
                            code: "service_instance_changed".into(),
                        })
                    }
                    _ => panic!("unexpected journal operation"),
                }
            },
            |caller, key| ControlMethod::Enqueue {
                caller,
                key,
                project: ProjectBinding::from_bytes([3; 32]),
                kind: JobKind::Index,
            },
        )
        .unwrap_err();
        assert_eq!(error.code, "service_instance_changed");
        assert_eq!(calls, 2);
    }
}
