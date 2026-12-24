// SPDX-License-Identifier: Apache-2.0
//! Owner pipe and signed-in browser startup settings. The request and review
//! describe only the service's own settings and a saved Stop remains independent.
use crate::{service_lifecycle::ServiceNeed, storage_admin::LoginStartupStatus};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug)]
pub enum StartupReviewRefusal {
    Unsupported(Option<String>),
    Unavailable,
    InvalidId,
    Changed,
    Expired,
}

/// Owner guidance for the stable startup refusal codes shared by I1 and I3.
pub fn startup_refusal_guidance(code: &str) -> Option<&'static str> {
    Some(match code {
        "login_startup_unsupported" => "AIRK does not manage sign-in startup here.",
        "settings_unavailable" => "AIRK could not review the startup setting.",
        "invalid_request_id" => "This is not a startup review ID.",
        "review_changed" => "The setting changed. Review it again.",
        "review_expired" => "This review expired. Review the setting again.",
        "login_startup_in_use" => {
            "AIRK was started at sign-in. Run airk service stop, then airk service start, then airk service settings --login off."
        }
        "login_startup_not_installed" => {
            "This service does not run from an AIRK installation's state folder. Open the intended installation to change sign-in startup."
        }
        "login_startup_identity_mismatch" => {
            "The installation changed before AIRK could change its sign-in entry. Run airk service status to check the active installation."
        }
        "login_startup_failed" | "login_startup_unavailable" => {
            "AIRK could not confirm the sign-in startup result. Run airk service settings to check its status."
        }
        _ => return None,
    })
}

impl StartupReviewRefusal {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unsupported(_) => "login_startup_unsupported",
            Self::Unavailable => "settings_unavailable",
            Self::InvalidId => "invalid_request_id",
            Self::Changed => "review_changed",
            Self::Expired => "review_expired",
        }
    }

    pub fn message(&self) -> &str {
        if let Self::Unsupported(Some(detail)) = self {
            return detail;
        }
        startup_refusal_guidance(self.code()).expect("guidance for every startup review refusal")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StartupSetting {
    Login,
    KeepRunning,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartupChange {
    pub setting: StartupSetting,
    pub to: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartupRead {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<StartupChange>,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartupSave {
    pub change: StartupChange,
    pub request_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartupReview {
    pub change: StartupChange,
    pub from: bool,
    pub request_id: String,
    pub expires_at_unix_ms: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartupStatus {
    pub login: LoginStartupStatus,
    pub keep_running: bool,
    pub explicitly_stopped: bool,
    pub needed_by: Vec<ServiceNeed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<StartupReview>,
}

/// The owner pipe's closed startup request. The browser uses its I3 operations.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum StartupRequest {
    Status {},
    Preview {
        setting: StartupSetting,
        to: bool,
    },
    Apply {
        setting: StartupSetting,
        to: bool,
        request_id: String,
    },
}

pub const STARTUP_REVIEW_MS: u64 = 60 * 60 * 1000;

/// The two entry points bind their reviews to different custody.
pub enum StartupCustody<'a> {
    Browser(&'a [u8]),
    Owner,
}

impl StartupStatus {
    /// The setting and its observed state, bound to this service process.
    pub fn review(
        &self,
        change: StartupChange,
        expiry: u64,
        instance: crate::identity::Incarnation,
        custody: StartupCustody<'_>,
    ) -> Result<StartupReview, StartupReviewRefusal> {
        let (from, login) = match change.setting {
            StartupSetting::Login if !self.login.supported => {
                return Err(StartupReviewRefusal::Unsupported(self.login.detail.clone()));
            }
            StartupSetting::Login => (self.login.registered, Some(&self.login)),
            StartupSetting::KeepRunning => (self.keep_running, None),
        };
        let material = serde_json::to_vec(&(change, from, login, self.explicitly_stopped, expiry))
            .map_err(|_| StartupReviewRefusal::Unavailable)?;
        let digest = match custody {
            StartupCustody::Browser(session) => crate::identity::framed_digest(
                b"airk.admin.startup.review/1",
                &[session, instance.as_bytes(), &material],
            ),
            StartupCustody::Owner => crate::identity::framed_digest(
                b"airk.owner.startup.review/1",
                &[instance.as_bytes(), &material],
            ),
        };
        Ok(StartupReview {
            change,
            from,
            request_id: format!("startup_{expiry:016x}{digest}"),
            expires_at_unix_ms: expiry,
        })
    }
}

pub fn startup_review_expiry(request_id: &str) -> Result<u64, StartupReviewRefusal> {
    let hex = request_id
        .strip_prefix("startup_")
        .filter(|s| {
            s.len() == 80
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
        .ok_or(StartupReviewRefusal::InvalidId)?;
    u64::from_str_radix(&hex[..16], 16).map_err(|_| StartupReviewRefusal::InvalidId)
}
