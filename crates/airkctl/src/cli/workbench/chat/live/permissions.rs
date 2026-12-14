// SPDX-License-Identifier: Apache-2.0
//! Terminal draft and owner preferences share the native helper's permission review.
use super::{
    Chat, Context, EditMode, ErrorLine, Outcome, Owner, Request, Scope, console_write, owner_error,
};
use crate::workbench::ConsoleEditMode;
use airk_core::agent_assist::settings::workbench_permissions::{
    AgentCli, PermissionChange, PermissionLevel as Level, PermissionQuery, PermissionReview,
    PermissionUpdate,
};

pub(super) fn startup(mode: Option<ConsoleEditMode>) -> (bool, Option<Level>) {
    match mode {
        None => (false, None),
        Some(ConsoleEditMode::ReadOnly) => (true, None),
        Some(ConsoleEditMode::FullAccess) => (false, Some(Level::FullAccess)),
        Some(ConsoleEditMode::Automatic) => (false, Some(Level::Automatic)),
        Some(ConsoleEditMode::AskBeforeEditing) => (false, Some(Level::AskBeforeEditing)),
    }
}

fn agent(id: &str) -> Result<AgentCli, ErrorLine> {
    AgentCli::parse_id(id)
        .ok_or_else(|| owner_error("workbench_route_unavailable", "Choose a known agent."))
}

fn reviewed(outcome: Outcome) -> Result<PermissionReview, ErrorLine> {
    match outcome {
        Outcome::PermissionReviewed { review } => Ok(review),
        _ => Err(owner_error(
            "workbench_permission_policy_unavailable",
            "Read the agent's permissions again.",
        )),
    }
}

pub(super) fn query(
    owner: &mut Owner,
    scope: &Scope,
    id: &str,
    draft: Option<Level>,
) -> Result<PermissionReview, ErrorLine> {
    reviewed(owner.exchange(
        scope,
        Request::ReviewPermission(PermissionQuery {
            agent: agent(id)?,
            draft,
        }),
    )?)
}

pub(super) fn summary(review: &PermissionReview) -> String {
    use airk_core::agent_assist::settings::workbench_permissions::PermissionSource;
    let label = |level| match level {
        Level::FullAccess => "Full access",
        Level::Automatic => "Edit automatically",
        Level::AskBeforeEditing => "Ask before editing",
    };
    let source = match review.requested.source {
        PermissionSource::Draft => "this draft",
        PermissionSource::Saved => "saved for this agent",
        PermissionSource::Factory => "factory default",
    };
    format!(
        "Requested {} ({}). Effective {}.",
        label(review.requested.level),
        source,
        review.effective.map(label).unwrap_or("unavailable")
    )
}

pub(super) fn label(review: &PermissionReview) -> String {
    let mut text = summary(review) + "\n";
    if review.acknowledgement_required {
        text.push_str(&format!(
            "{} To acknowledge this warning, type /mode acknowledge.\n",
            review.warning
        ));
    }
    text
}

impl Chat {
    pub(super) fn edit_mode(&self) -> Option<EditMode> {
        if self.read_only {
            Some(EditMode::ReadOnly)
        } else {
            self.permission.as_ref()?.effective.map(Into::into)
        }
    }

    pub(super) fn edit_mode_label(&self) -> &'static str {
        match self.edit_mode() {
            Some(EditMode::AskBeforeEditing) => "Ask before editing",
            Some(EditMode::Automatic) => "Edit automatically",
            Some(EditMode::FullAccess) => "Full access",
            Some(EditMode::ReadOnly) => "Read only",
            None => "Permission unavailable",
        }
    }

    pub(super) fn permission_mode(&mut self, cx: &mut Context, arg: &str) -> Result<(), ErrorLine> {
        if self.active.is_some() && !arg.is_empty() {
            return Err(owner_error(
                "workbench_active_turn_conflict",
                "Finish the active turn before changing its draft.",
            ));
        }
        if self.adapter.is_empty() {
            return Err(owner_error(
                "workbench_edit_mode_unavailable",
                self.search_only_guidance(),
            ));
        }
        let id = agent(&self.adapter)?;
        let current = self.permission.as_ref();
        let change = match arg {
            "save" => Some(PermissionChange::Save {
                level: current.ok_or_else(unreviewed)?.requested.level,
            }),
            "clear" => Some(PermissionChange::Clear),
            "revoke" => Some(PermissionChange::RevokeFullAccess),
            confirm if confirm == "acknowledge" || confirm.starts_with("acknowledge ") => {
                let seen = current.ok_or_else(unreviewed)?;
                if !seen.acknowledgement_required
                    || (confirm != "acknowledge"
                        && confirm.strip_prefix("acknowledge ")
                            != Some(&seen.policy.settings_revision))
                {
                    return Err(unreviewed());
                }
                Some(PermissionChange::AcknowledgeFullAccess)
            }
            _ => None,
        };
        let review = if let Some(change) = change {
            let expected_revision = current
                .ok_or_else(unreviewed)?
                .policy
                .settings_revision
                .clone();
            let original = current.filter(|r| r.requested.source == airk_core::agent_assist::settings::workbench_permissions::PermissionSource::Draft)
                .map(|r| r.requested.level);
            reviewed(self.exchange(Request::UpdatePermission(PermissionUpdate {
                action_token: current.and_then(|r| r.action_token),
                agent: id,
                expected_revision,
                change,
            }))?)?;
            let draft = match change {
                PermissionChange::AcknowledgeFullAccess | PermissionChange::RevokeFullAccess => {
                    original
                }
                _ => None,
            };
            query(&mut self.owner, &self.scope, &self.adapter, draft)?
        } else {
            let draft = match arg {
                "" => current.filter(|r| r.requested.source == airk_core::agent_assist::settings::workbench_permissions::PermissionSource::Draft).map(|r| r.requested.level),
                "full" => Some(Level::FullAccess),
                "auto" => Some(Level::Automatic),
                "ask" => Some(Level::AskBeforeEditing),
                "inherit" | "read-only" => None,
                _ => return Err(owner_error("usage", "Use /mode, /mode full|auto|ask|inherit|read-only, /mode save|clear|revoke, or /mode acknowledge after reviewing the warning.")),
            };
            query(&mut self.owner, &self.scope, &self.adapter, draft)?
        };
        if !arg.is_empty() {
            self.read_only = arg == "read-only";
            self.draft.revision = super::id()?;
            self.review = None;
            self.confirmation = None;
        }
        let summary = label(&review);
        self.permission = Some(review);
        if cx.output == super::Output::Json {
            super::check_output(super::json_line(cx, &self.permission))?;
        }
        console_write(writeln!(cx.io.stderr, "{summary}"))
    }
}

fn unreviewed() -> ErrorLine {
    owner_error(
        "settings_revision_changed",
        "Open /mode and review its current warning first.",
    )
}
