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

const READ_ONLY_SAVE: &str = "Read only applies to this conversation and cannot be saved as the default. Choose another permission with /mode to save one.";

/// Read only has no stored level, so the policy is reviewed without a draft.
pub(super) fn draft(mode: Option<ConsoleEditMode>) -> Option<Level> {
    match mode? {
        ConsoleEditMode::ReadOnly => None,
        ConsoleEditMode::FullAccess => Some(Level::FullAccess),
        ConsoleEditMode::Automatic => Some(Level::Automatic),
        ConsoleEditMode::AskBeforeEditing => Some(Level::AskBeforeEditing),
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

fn level_label(level: Level) -> &'static str {
    match level {
        Level::FullAccess => "Full access",
        Level::Automatic => "Edit automatically",
        Level::AskBeforeEditing => "Ask before editing",
    }
}

pub(super) fn summary(review: &PermissionReview) -> String {
    use airk_core::agent_assist::settings::workbench_permissions::PermissionSource;
    let source = match review.requested.source {
        PermissionSource::Draft => "this draft",
        PermissionSource::Saved => "saved for this agent",
        PermissionSource::Factory => "factory default",
    };
    format!(
        "Requested {} ({}). Effective {}.",
        level_label(review.requested.level),
        source,
        review.effective.map(level_label).unwrap_or("unavailable")
    )
}

fn mode_label(mode: Option<EditMode>) -> &'static str {
    match mode {
        Some(EditMode::AskBeforeEditing) => "Ask before editing",
        Some(EditMode::Automatic) => "Edit automatically",
        Some(EditMode::FullAccess) => "Full access",
        Some(EditMode::ReadOnly) => "Read only",
        None => "Permission unavailable",
    }
}

impl Chat {
    fn read_only(&self) -> bool {
        self.mode == Some(ConsoleEditMode::ReadOnly)
    }

    pub(super) fn edit_mode(&self) -> Option<EditMode> {
        if self.read_only() {
            // The choice stays on an agent that cannot enforce it, and nothing can be sent.
            let refused = self.clients.iter().any(|client| {
                client.adapter_id == self.adapter
                    && !client.edit_modes.contains(&EditMode::ReadOnly)
            });
            (!refused).then_some(EditMode::ReadOnly)
        } else {
            self.permission.as_ref()?.effective.map(Into::into)
        }
    }

    /// The current choice. Read only is shown apart from the saved preference.
    pub(super) fn permission_summary(&self) -> Option<String> {
        let review = self.permission.as_ref()?;
        if !self.read_only() {
            return Some(summary(review));
        }
        let mut text = String::from("Read only (this conversation).");
        if self.edit_mode().is_none() {
            text.push_str(&format!(
                "\nRead only is not available for {}. Choose another permission with /mode or another agent with /client.",
                super::agent_name(&self.adapter)
            ));
        }
        text.push_str(&match review.policy.saved_level {
            Some(level) => format!("\nSaved preference: {}.", level_label(level)),
            None => format!(
                "\nSaved preference: None. The factory default is {}.",
                level_label(review.policy.requested(None).level)
            ),
        });
        Some(text)
    }

    pub(super) fn permission_label(&self) -> String {
        let Some((review, mut text)) = self.permission.as_ref().zip(self.permission_summary())
        else {
            return String::new();
        };
        text.push('\n');
        if !self.read_only()
            && self.clients.iter().any(|client| {
                client.adapter_id == self.adapter && client.edit_modes.contains(&EditMode::ReadOnly)
            })
        {
            text.push_str("Choose Read only with /mode read-only.\n");
        }
        if review.acknowledgement_required {
            text.push_str(&format!(
                "{} To acknowledge this warning, type /mode acknowledge.\n",
                review.warning
            ));
        }
        text
    }

    pub(super) fn edit_mode_label(&self) -> &'static str {
        mode_label(self.edit_mode())
    }

    /// Say what a reopened conversation, or another agent, may do before the next preview.
    pub(super) fn permission_after(&self, past: Option<EditMode>) -> String {
        let now = self.edit_mode();
        if self.adapter.is_empty() {
            String::new()
        } else if now.is_none() {
            format!(
                "{}. Choose one with /mode before the next preview.",
                mode_label(now)
            )
        } else if past.is_none() || past == now {
            format!("Permission: {}.", mode_label(now))
        } else {
            format!(
                "Permission changed from {} to {}.",
                mode_label(past),
                mode_label(now)
            )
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
        if arg == "save" && self.read_only() {
            return Err(owner_error("usage", READ_ONLY_SAVE));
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
        let mode = match (arg, change) {
            // Read only does not come from the saved preference, so a change to that one keeps it.
            (_, Some(_)) if self.read_only() => self.mode,
            (_, Some(PermissionChange::Save { .. } | PermissionChange::Clear)) | ("inherit", _) => {
                None
            }
            ("", _) | (_, Some(_)) => self.mode,
            ("full", _) => Some(ConsoleEditMode::FullAccess),
            ("auto", _) => Some(ConsoleEditMode::Automatic),
            ("ask", _) => Some(ConsoleEditMode::AskBeforeEditing),
            ("read-only", _) => Some(ConsoleEditMode::ReadOnly),
            _ => {
                return Err(owner_error(
                    "usage",
                    "Use /mode, /mode full|auto|ask|inherit|read-only, /mode save|clear|revoke, or /mode acknowledge after reviewing the warning.",
                ));
            }
        };
        if let Some(change) = change {
            let expected_revision = current
                .ok_or_else(unreviewed)?
                .policy
                .settings_revision
                .clone();
            reviewed(self.exchange(Request::UpdatePermission(PermissionUpdate {
                action_token: current.and_then(|r| r.action_token),
                agent: id,
                expected_revision,
                change,
            }))?)?;
        }
        let review = query(&mut self.owner, &self.scope, &self.adapter, draft(mode))?;
        if !arg.is_empty() {
            self.mode = mode;
            self.draft.revision = super::id()?;
            self.review = None;
            self.confirmation = None;
        }
        self.permission = Some(review);
        let summary = self.permission_label();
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
