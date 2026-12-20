// SPDX-License-Identifier: Apache-2.0
//! Operator-selected permission levels over the authenticated owner settings channel.

use super::{acp, claims::Refusal};
use crate::service::Target;
use airk_core::{
    agent_assist::settings::SettingsDocument,
    agent_assist::settings::workbench_permissions::{
        AgentCli, PermissionLevel, PermissionQuery, PermissionReview, PermissionUpdate,
    },
    identity::Incarnation,
    service::{ControlMethod, ControlResponse},
    workbench_admission::EditMode,
};

pub(crate) const UNAVAILABLE: Refusal = "workbench_permission_policy_unavailable";
pub(crate) const ACK_REQUIRED: Refusal = "workbench_full_access_acknowledgement_required";

pub(crate) fn review<'a>(
    root: impl Into<Target<'a>>,
    instance: Option<Incarnation>,
    query: PermissionQuery,
) -> Result<PermissionReview, Refusal> {
    settings(
        root,
        instance,
        query.agent,
        query.draft,
        ControlMethod::AgentSettings {
            section: String::new(),
        },
    )
}

pub(crate) fn update<'a>(
    root: impl Into<Target<'a>>,
    instance: Option<Incarnation>,
    update: PermissionUpdate,
) -> Result<PermissionReview, Refusal> {
    let root = root.into();
    let query = PermissionQuery {
        agent: update.agent,
        draft: None,
    };
    if review(root, instance, query)?.policy.settings_revision != update.expected_revision {
        return Err("settings_revision_changed");
    }
    settings(
        root,
        instance,
        update.agent,
        None,
        ControlMethod::WorkbenchPermissionApply { update },
    )
}

fn settings<'a>(
    root: impl Into<Target<'a>>,
    instance: Option<Incarnation>,
    agent: AgentCli,
    draft: Option<PermissionLevel>,
    method: ControlMethod,
) -> Result<PermissionReview, Refusal> {
    resolve(&document(root, instance, method)?, agent, draft)
}

pub(super) fn document<'a>(
    root: impl Into<Target<'a>>,
    instance: Option<Incarnation>,
    method: ControlMethod,
) -> Result<SettingsDocument, Refusal> {
    let response =
        crate::service::request_fenced(root, method, env!("CARGO_PKG_VERSION"), instance)
            .map_err(|_| UNAVAILABLE)?;
    match response {
        ControlResponse::AgentSettings { document } => Ok(document),
        ControlResponse::Failure { code } if code == "settings_revision_changed" => {
            Err("settings_revision_changed")
        }
        _ => Err(UNAVAILABLE),
    }
}

pub(super) fn resolve(
    document: &SettingsDocument,
    agent: AgentCli,
    draft: Option<PermissionLevel>,
) -> Result<PermissionReview, Refusal> {
    let supported: Vec<_> = acp::admitted_modes(agent.id())
        .iter()
        .filter_map(|mode| match mode {
            EditMode::FullAccess => Some(PermissionLevel::FullAccess),
            EditMode::Automatic => Some(PermissionLevel::Automatic),
            EditMode::AskBeforeEditing => Some(PermissionLevel::AskBeforeEditing),
            EditMode::ReadOnly => None,
        })
        .collect();
    Ok(document
        .agent_permission_policy(agent)?
        .review(draft, &supported))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use airk_core::agent_assist::settings::{
        Store,
        workbench_permissions::{PermissionChange, PermissionSource},
    };
    use serde_json::{Value, json};
    use std::path::Path;

    #[test]
    fn vendors_never_elevate_lower_modes_and_full_requires_acknowledgement() {
        use AgentCli::{Agy, Grok};
        use PermissionLevel::{AskBeforeEditing, Automatic, FullAccess};
        let temp = tempfile::tempdir().unwrap();
        let document = Store::new(temp.path().join("agent-assist.settings")).document("");
        for agent in [Grok, Agy] {
            for level in [Automatic, AskBeforeEditing] {
                let policy = resolve(&document, agent, Some(level)).unwrap();
                assert_eq!(policy.effective, None);
                assert!(!policy.acknowledgement_required);
            }
            let policy = resolve(&document, agent, Some(FullAccess)).unwrap();
            assert_eq!(policy.effective, Some(FullAccess));
            assert!(policy.acknowledgement_required);
        }
    }

    #[test]
    fn agent_profile_permission_semantic_cases() {
        use AgentCli::{Agy, Claude, Codex, Copilot, Gemini, Grok};
        use PermissionLevel::{AskBeforeEditing, Automatic, FullAccess};
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path().join("agent-assist.settings"));
        let document = store.document("");
        let mut cases = Vec::new();
        for (agent, expected) in [
            (Claude, Some(FullAccess)),
            (Codex, Some(FullAccess)),
            (Copilot, Some(FullAccess)),
            (Grok, cfg!(windows).then_some(FullAccess)),
            (Agy, cfg!(windows).then_some(FullAccess)),
            (Gemini, None),
        ] {
            let review = resolve(&document, agent, None).unwrap();
            assert_eq!(review.effective, expected);
            assert_eq!(
                review.acknowledgement_required,
                expected == Some(FullAccess)
            );
            assert_eq!(review.requested.source, PermissionSource::Factory);
            cases.push(json!({"query":PermissionQuery{agent,draft:None}, "review":review}));
        }
        for (agent, expected) in [(Claude, Automatic), (Copilot, AskBeforeEditing)] {
            let query = PermissionQuery {
                agent,
                draft: Some(Automatic),
            };
            let review = resolve(&document, agent, query.draft).unwrap();
            assert_eq!(review.requested.source, PermissionSource::Draft);
            assert_eq!(review.effective, Some(expected));
            cases.push(json!({"query":query,"review":review}));
        }
        let saved = store
            .apply_permission(&PermissionUpdate {
                action_token: None,
                agent: Codex,
                expected_revision: document.revision,
                change: PermissionChange::Save {
                    level: AskBeforeEditing,
                },
            })
            .unwrap();
        for (draft, expected, source) in [
            (None, AskBeforeEditing, PermissionSource::Saved),
            (Some(Automatic), Automatic, PermissionSource::Draft),
        ] {
            let review = resolve(&saved, Codex, draft).unwrap();
            assert_eq!(review.effective, Some(expected));
            assert_eq!(review.requested.source, source);
            cases.push(json!({"query":PermissionQuery{agent:Codex,draft}, "review":review}));
        }
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/split/i2/workbench_lifecycle/agent_permissions.json");
        let value = json!({"schema":"airk.workbench.agent-permission-cases/1","cases":cases});
        if std::env::var_os("AIRK_WRITE_PERMISSION_CASES").as_deref()
            == Some(std::ffi::OsStr::new("1"))
        {
            std::fs::write(&path, serde_json::to_string_pretty(&value).unwrap() + "\n").unwrap();
        }
        let retained: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(retained, value);
    }
}
