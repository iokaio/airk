// SPDX-License-Identifier: Apache-2.0

use airk_core::workbench_packet::{SecretRule, detect_secret_text};
use sha2::{Digest, Sha256};

pub(crate) const TITLE_LIMIT: usize = 120;
pub(crate) const FIELD_LIMIT: usize = 4096;
pub(crate) const BODY_LIMIT: usize = 16 * 1024;
pub(crate) const NOTICE: &str = "Everything you send will be publicly visible on GitHub, including any diagnostic details you include. The issue will be posted under your GitHub account. Review the full title and issue text before submitting.";

const TRACKER_HOST: &str = "github.com";
const RELEASE_TRACKER_PIN: Option<&str> = Some("iokaio/airk-feedback");

#[derive(Clone, Copy)]
pub(crate) struct Tracker(&'static str);

impl Tracker {
    pub(crate) fn release() -> Option<Self> {
        Self::admit(RELEASE_TRACKER_PIN)
    }

    pub(crate) fn admit(pin: Option<&str>) -> Option<Self> {
        let pinned = RELEASE_TRACKER_PIN?;
        let (owner, repository) = pinned.split_once('/')?;
        (!owner.is_empty()
            && !repository.is_empty()
            && [owner, repository].iter().all(|part| {
                part.bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
            })
            && pin == Some(pinned))
        .then_some(Self(pinned))
    }

    pub(crate) fn host(self) -> &'static str {
        TRACKER_HOST
    }

    pub(crate) fn repository(self) -> String {
        format!("{TRACKER_HOST}/{}", self.0)
    }

    fn issue_base(self) -> String {
        format!("https://{}/issues/", self.repository())
    }

    pub(crate) fn new_issue(self) -> String {
        self.issue_base() + "new"
    }

    pub(crate) fn issue_link(self, output: &str) -> Option<String> {
        let link = output.trim();
        let number = link.strip_prefix(&self.issue_base())?.parse::<u64>().ok()?;
        (number > 0 && link == format!("{}{number}", self.issue_base())).then(|| link.into())
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Bug,
    Feature,
    Feedback,
}

impl Kind {
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    pub(crate) const ALL: [Self; 3] = [Self::Bug, Self::Feature, Self::Feedback];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Bug => "Bug",
            Self::Feature => "Feature",
            Self::Feedback => "Feedback",
        }
    }

    pub(crate) fn fields(self) -> &'static [(&'static str, bool)] {
        match self {
            Self::Bug => &[
                ("Affected AIRK surface", true),
                ("Steps to reproduce with fictional data", true),
                ("Expected result", true),
                ("Actual result", true),
                ("Frequency", false),
                ("Impact", false),
                ("Workaround", false),
            ],
            Self::Feature => &[
                ("Use case or problem", true),
                ("Desired behavior", true),
                ("How to verify it works", true),
                ("Current workaround", false),
                ("Example using fictional data", false),
            ],
            Self::Feedback => &[
                ("AIRK area", true),
                ("What worked or caused friction", true),
                ("Why", true),
                ("Suggested improvement", false),
            ],
        }
    }
}

pub(crate) struct Draft {
    pub kind: Kind,
    pub title: String,
    pub fields: Vec<String>,
    pub diagnostics: Option<Diagnostics>,
}

pub(crate) struct Diagnostics {
    pub version: &'static str,
    pub build: Option<String>,
    pub platform: String,
    pub client: &'static str,
}

pub(crate) enum PrepareError {
    Field(&'static str),
    Body,
}

pub(crate) struct Redaction {
    pub(crate) field: &'static str,
    pub(crate) rule: SecretRule,
}

pub(crate) struct Review {
    tracker: Tracker,
    kind: Kind,
    title: String,
    body: String,
    redactions: Vec<Redaction>,
}

impl Review {
    pub(crate) fn prepare(tracker: Tracker, draft: Draft) -> Result<Self, PrepareError> {
        let mut redactions = Vec::new();
        let title = filter(
            "Issue title",
            &draft.title,
            true,
            TITLE_LIMIT,
            &mut redactions,
        )?
        .unwrap_or("[Redacted title]");
        if draft.fields.len() != draft.kind.fields().len() {
            return Err(PrepareError::Body);
        }
        let mut body = format!("Report type: {}\n", draft.kind.title());
        for ((label, required), content) in draft.kind.fields().iter().zip(&draft.fields) {
            let before = redactions.len();
            let content = filter(label, content, *required, FIELD_LIMIT, &mut redactions)?;
            let content = content.or_else(|| (redactions.len() != before).then_some("[Redacted]"));
            if let Some(content) = content {
                section(&mut body, label, content);
            }
        }
        if let Some(diagnostics) = draft.diagnostics {
            let mut details = String::new();
            for (label, value) in [
                ("AIRK version", Some(diagnostics.version)),
                ("Build identity", diagnostics.build.as_deref()),
                ("OS and architecture", Some(diagnostics.platform.as_str())),
                ("AIRK client", Some(diagnostics.client)),
            ] {
                if let Some(value) = value
                    && let Some(safe) = filter(label, value, false, TITLE_LIMIT, &mut redactions)?
                {
                    details.push_str(&format!("- {label}: {safe}\n"));
                }
            }
            if details.len() > FIELD_LIMIT {
                return Err(PrepareError::Body);
            }
            if !details.is_empty() {
                section(&mut body, "Diagnostics", details.trim_end());
            }
        }
        let review = Self {
            tracker,
            kind: draft.kind,
            title: title.into(),
            body,
            redactions,
        };
        review.checked_payload().ok_or(PrepareError::Body)?;
        Ok(review)
    }

    pub(crate) fn checked_payload(&self) -> Option<(&str, &str)> {
        (self.title.len() <= TITLE_LIMIT
            && self.body.len() <= BODY_LIMIT
            && detect_secret_text(&self.title).is_none()
            && detect_secret_text(&self.body).is_none())
        .then_some((&self.title, &self.body))
    }

    pub(crate) fn tracker(&self) -> Tracker {
        self.tracker
    }
    pub(crate) fn kind(&self) -> Kind {
        self.kind
    }
    pub(crate) fn redactions(&self) -> &[Redaction] {
        &self.redactions
    }

    pub(crate) fn digest(&self) -> String {
        let mut digest = Sha256::new();
        for field in [
            self.tracker.repository().as_str(),
            self.title.as_str(),
            self.body.as_str(),
        ] {
            digest.update((field.len() as u64).to_be_bytes());
            digest.update(field);
        }
        format!("{:x}", digest.finalize())
    }

    pub(crate) fn prefill(&self) -> Option<String> {
        let (title, body) = self.checked_payload()?;
        let mut url = self.tracker.new_issue() + "?title=";
        encode_query(title, &mut url);
        url.push_str("&body=");
        encode_query(body, &mut url);
        (url.len() <= 2000).then_some(url)
    }
}

impl From<crate::contract::workbench_owner::WorkbenchFeedbackKind> for Kind {
    fn from(value: crate::contract::workbench_owner::WorkbenchFeedbackKind) -> Self {
        use crate::contract::workbench_owner::WorkbenchFeedbackKind;
        match value {
            WorkbenchFeedbackKind::Bug => Self::Bug,
            WorkbenchFeedbackKind::Feature => Self::Feature,
            WorkbenchFeedbackKind::Feedback => Self::Feedback,
        }
    }
}

impl From<Kind> for crate::contract::workbench_owner::WorkbenchFeedbackKind {
    fn from(value: Kind) -> Self {
        use crate::contract::workbench_owner::WorkbenchFeedbackKind;
        match value {
            Kind::Bug => WorkbenchFeedbackKind::Bug,
            Kind::Feature => WorkbenchFeedbackKind::Feature,
            Kind::Feedback => WorkbenchFeedbackKind::Feedback,
        }
    }
}

fn filter<'a>(
    label: &'static str,
    text: &'a str,
    required: bool,
    limit: usize,
    redactions: &mut Vec<Redaction>,
) -> Result<Option<&'a str>, PrepareError> {
    let single_line = limit == TITLE_LIMIT;
    let text_is_unsafe = |c: char| {
        (c.is_control() && (single_line || !matches!(c, '\n' | '\t')))
            || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    if text.len() > limit || text.chars().any(text_is_unsafe) {
        return Err(PrepareError::Field(label));
    }
    if let Some(rule) = detect_secret_text(text) {
        redactions.push(Redaction { field: label, rule });
        return Ok(None);
    }
    let text = text.trim();
    if text.is_empty() && required {
        return Err(PrepareError::Field(label));
    }
    Ok((!text.is_empty()).then_some(text))
}

fn section(body: &mut String, label: &str, content: &str) {
    body.push_str(&format!("\n## {label}\n\n{content}\n"));
}

fn encode_query(input: &str, output: &mut String) {
    use std::fmt::Write as _;
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            output.push(char::from(byte));
        } else {
            let _ = write!(output, "%{byte:02X}");
        }
    }
}

#[cfg(test)]
mod tests;
