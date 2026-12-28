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

/// The service no longer knows what a review saw.
pub(crate) const REVIEW_EXPIRED: &str =
    "This review is too old, so nothing was changed. Review the change again.";

/// What to do about a change that needs its own review.
pub fn refusal_guidance(code: &str) -> Option<&'static str> {
    Some(match code {
        "change_review_expired" => REVIEW_EXPIRED,
        "excluded_folder_changed" => {
            "This folder changed after you opened the review. Nothing changed in AIRK. Choose the folder again."
        }
        "source_change_review_required" => {
            "This change to a folder needs a review. Use 'airk folder edit' or 'airk folder remove', or make the change in AIRK Management."
        }
        "index_setup_exclusion_invalid" => {
            "AIRK cannot leave out one of these paths. Name a file or a directory inside the folder."
        }
        "index_setup_exclusion_kind" => {
            "One of the excluded paths is a file, or a directory without / at its end. End a directory with / and write a file without it."
        }
        "index_setup_too_many_exclusions" => {
            "A folder with more than 64 exclusions cannot be set up in one step. Add the others with 'airk folder edit --exclude'. To move an index, combine some of them first."
        }
        "generated_files_too_many_places" => {
            "AIRK keeps the generated files of at most 64 places in one index, and these do not fit. Keep a directory above several of them instead, or index all generated files with '--leave-out-generated off'."
        }
        "generated_files_place_invalid" => {
            "AIRK cannot keep the generated files of one of these places. Name a directory inside the folder, or all directories of one name in the subfolders of another, as in 'runs/*/logs/'."
        }
        "index_setup_path_redirected" => {
            "This path crosses a symbolic link, junction, or mounted folder. Choose a path without redirection."
        }
        "index_setup_storage_retained" => {
            "The storage folder still holds the index of a removed folder. Delete that index with 'airk index purge', or choose another folder."
        }
        "index_setup_storage_occupied" => {
            "The storage folder already holds other files. Choose an empty or new folder."
        }
        "index_setup_already_registered" => {
            "This storage folder already belongs to an indexed folder. Choose a different one."
        }
        "index_move_same_storage" => "The index is already in this folder.",
        "index_move_busy" => {
            "Another change to this folder is not finished. After a move, wait until the new index is complete and AIRK has deleted the old one. Then try again."
        }
        "index_not_removed" => {
            "This folder is still in the library. Remove it with 'airk folder remove' before you delete its index."
        }
        "index_purge_pending" => "AIRK is already deleting this index.",
        "index_already_purged" => "AIRK has already deleted this index.",
        "exclusion_job_not_cancelable" => {
            "AIRK is applying an exclusion. Stopping it would leave the folder unsearchable, so wait for it to finish."
        }
        _ => return None,
    })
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
/// is retried, within 15 s. Asking again changes nothing.
pub(crate) fn epoch_with<E: From<ErrorLine>>(
    mut request: impl FnMut() -> Result<ControlResponse, E>,
) -> Result<(Incarnation, u64), E> {
    let deadline = std::time::Instant::now() + EPOCH_BUDGET;
    loop {
        match request()? {
            ControlResponse::RequestEpoch { namespace, epoch } => return Ok((namespace, epoch)),
            ControlResponse::Failure { code }
                if code == crate::service::REGISTRY_OUTCOME_UNKNOWN
                    && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(100));
            }
            other => return Err(crate::service::refusal(&other).into()),
        }
    }
}

/// M5: journal a keyed `Enqueue` and return its nonce.
pub fn prepare<'a>(
    control: impl Into<Target<'a>>,
    version: &str,
    project: ProjectBinding,
    kind: JobKind,
) -> Result<Incarnation, ErrorLine> {
    let control = control.into();
    journal_with(
        |method| crate::service::request(control, method, version),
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
        |method| crate::service::request(control, method, version),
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
    mut call: impl FnMut(ControlMethod) -> Result<ControlResponse, ErrorLine>,
    request: impl FnOnce(Incarnation, RequestKey) -> ControlMethod,
) -> Result<Incarnation, ErrorLine> {
    let (namespace, epoch) = epoch_with(|| call(ControlMethod::RequestEpoch))?;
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
    match call(method) {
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
    match crate::service::request(
        control,
        ControlMethod::ClientRequestSubmit { nonce },
        version,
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
    match crate::service::request(
        control,
        ControlMethod::ClientRequestForget { nonce },
        version,
    )? {
        ControlResponse::ClientRequestForgotten { existed, .. } => Ok(existed),
        other => Err(crate::service::refusal(&other)),
    }
}
