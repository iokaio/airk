// SPDX-License-Identifier: Apache-2.0
//! The personal skills of the account, for the page of one admitted browser
//! session. `airk_ipc::personal_skills` does the work and owns its contract.
//!
//! This is the only way through the service to that operation. The native
//! control methods, `/mcp` and `/api/v1` have none.
use super::*;
use airk_core::personal_skills::{
    SkillApply, SkillCompare, SkillFolder, SkillOperation, SkillRefusal,
};
use airk_ipc::personal_skills::{ApplyFailure, PersonalSkills};
use contract::{Authorization, local};

/// The skills of this release with the account's profile folder. The service
/// supplies it, so a test cannot reach a real profile through the plane.
pub type BrowserSkills =
    Arc<dyn Fn() -> Result<PersonalSkills<'static>, SkillRefusal> + Send + Sync>;

enum SkillsRequest {
    List(SkillFolder),
    Preview(SkillOperation),
    Apply(SkillApply),
    Compare(SkillCompare),
}

pub(super) fn is_skills(operation: &str) -> bool {
    matches!(
        operation,
        local::SKILLS_LIST_OPERATION
            | local::SKILLS_PREVIEW_OPERATION
            | local::SKILLS_APPLY_OPERATION
            | local::SKILLS_COMPARE_OPERATION
    )
}

impl SkillsRequest {
    fn decode(operation: &str, body: &[u8]) -> Result<Self, AdminCode> {
        match operation {
            local::SKILLS_LIST_OPERATION => local::decode_object(body).map(Self::List),
            local::SKILLS_PREVIEW_OPERATION => local::decode_object(body).map(Self::Preview),
            local::SKILLS_APPLY_OPERATION => local::decode_object(body).map(Self::Apply),
            local::SKILLS_COMPARE_OPERATION => local::decode_object(body).map(Self::Compare),
            _ => Err(AdminCode::AdminOperationUnknown),
        }
    }

    const fn authorization(&self) -> Authorization {
        match self {
            Self::Apply(_) => Authorization::AdminLocal,
            Self::List(_) | Self::Preview(_) | Self::Compare(_) => Authorization::AdminLocalRead,
        }
    }

    /// `permitted` is asked directly before each visible change.
    fn run(
        self,
        skills: &PersonalSkills<'_>,
        now_unix_ms: &dyn Fn() -> u64,
        permitted: &dyn Fn() -> bool,
    ) -> Result<serde_json::Result<Value>, ApplyFailure> {
        Ok(match self {
            Self::List(folder) => serde_json::to_value(skills.inventory(folder)?),
            Self::Preview(operation) => {
                serde_json::to_value(skills.preview(&operation, now_unix_ms())?)
            }
            Self::Apply(request) => {
                serde_json::to_value(skills.apply_with_outcome(&request, now_unix_ms, permitted)?)
            }
            Self::Compare(request) => serde_json::to_value(skills.compare(&request)?),
        })
    }
}

impl AdminPlane {
    /// Serve the account's personal skills to an admitted browser session.
    pub fn with_browser_skills(mut self, skills: BrowserSkills) -> Self {
        self.browser_skills = Some(skills);
        self
    }

    pub(super) async fn skills(
        &self,
        operation: &str,
        body: &[u8],
        session: access::SessionWatch,
    ) -> Result<HttpResponse, AdminCode> {
        self.require_native_admission()?;
        let request = SkillsRequest::decode(operation, body)?;
        self.require_local_row(operation, request.authorization())?;
        let skills = self.browser_skills.clone().ok_or(AdminCode::NotYetServed)?;
        if matches!(request, SkillsRequest::Apply(_)) {
            // This reply is the only account of what the session changed, so it
            // is delivered also when the session has ended meanwhile.
            return self.skills_reply(operation, skills, request, session).await;
        }
        self.for_session(session.clone(), async {
            let reply = self
                .skills_reply(operation, skills, request, session.clone())
                .await?;
            if self.browser_access.holds(&session).await {
                Ok(reply)
            } else {
                Err(AdminCode::AdminSessionInvalid)
            }
        })
        .await
    }

    /// The work runs on a thread of its own to its end, also when the browser
    /// closes the request. So a lost reply never leaves a skill half done.
    async fn skills_reply(
        &self,
        operation: &str,
        skills: BrowserSkills,
        request: SkillsRequest,
        session: access::SessionWatch,
    ) -> Result<HttpResponse, AdminCode> {
        let (access, clock) = (self.browser_access.clone(), self.clock.clone());
        let runtime = tokio::runtime::Handle::current();
        let writes = matches!(request, SkillsRequest::Apply(_));
        let work = tokio::task::spawn_blocking(move || {
            // A service that is stopping cannot read the access record any more,
            // and then the answer is no.
            let permitted = || runtime.block_on(access.holds(&session));
            request.run(&skills()?, &*clock, &permitted)
        });
        match work.await {
            Ok(Ok(Ok(value))) => Ok(success(operation, value)),
            Ok(Err(ApplyFailure::Refused(error))) => Ok(refused(error)),
            Ok(Err(ApplyFailure::AfterWrite(_))) => Ok(outcome_unknown(None)),
            // A change can have been made. The page lists the skills again.
            _ if writes => Ok(outcome_unknown(None)),
            _ => Err(AdminCode::AdminInternal),
        }
    }
}

/// The operation's own refusal, with its code, message and retry.
fn refused(error: SkillRefusal) -> HttpResponse {
    let (true, Ok(native)) = (snake_code(&error.code), serde_json::to_value(&error)) else {
        return refusal(AdminCode::AdminInternal);
    };
    let envelope = FailureEnvelope {
        schema: contract::ENVELOPE_SCHEMA.to_owned(),
        ok: false,
        error: ErrorBody {
            code: error.code,
            class: ErrorClass::Refused,
            retryable: error.retryable,
            retry_after_ms: None,
            native: Some(native),
        },
        review: None,
    };
    api(ErrorClass::Refused.status(), &envelope)
}

#[cfg(test)]
mod tests;
