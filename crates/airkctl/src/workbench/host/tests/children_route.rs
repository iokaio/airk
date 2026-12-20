// SPDX-License-Identifier: Apache-2.0
//! Child permission revalidation at the retained native containment boundary.
use super::*;

#[test]
fn next_child_rechecks_saved_level_and_full_access_acknowledgement_before_launch() {
    use airk_core::agent_assist::settings::{Store, workbench_permissions::PermissionChange};
    for (mode, change, reason) in [
        (
            EditMode::Automatic,
            PermissionChange::Save {
                level: PermissionLevel::AskBeforeEditing,
            },
            "workbench_edit_mode_unavailable",
        ),
        (
            EditMode::FullAccess,
            PermissionChange::RevokeFullAccess,
            super::super::super::permissions::ACK_REQUIRED,
        ),
        (
            EditMode::FullAccess,
            PermissionChange::Save {
                level: PermissionLevel::AskBeforeEditing,
            },
            "workbench_edit_mode_unavailable",
        ),
    ] {
        let root = tempfile::tempdir().unwrap();
        let store = Store::new(root.path().join("fixture.settings"));
        let write = |change| {
            store
                .apply_permission(&PermissionUpdate {
                    agent: AgentCli::Claude,
                    expected_revision: store.document("").revision,
                    change,
                    action_token: None,
                })
                .unwrap()
        };
        write(PermissionChange::AcknowledgeFullAccess);
        let mut host = Host::new(OwnerKind::VscodePanel, &pending_packet_owner).unwrap();
        host.help_root = Some(root.path().into());
        host.permission_reader = isolated_permission;
        let prepared = prepare(root.path(), "unused");
        let mut children = children::Supervisor::bind(
            &prepared,
            |_| panic!("unapproved child reached native launch"),
            host.permission_context(),
        )
        .unwrap();
        let mut wire = start_body(2);
        wire["send"]["allow_subagents"] = json!(true);
        wire["send"]["edit_mode"] = json!(mode);
        let Request::Send(input) = serde_json::from_value(wire).unwrap() else {
            panic!("expected Send")
        };
        let mut parent = Turn::admit(host.owner_id, *input, prepared, Instant::now()).unwrap();
        parent.snapshot.receipt.child_limit = 1;
        write(change);
        let failure = children.start(
            &parent,
            "claude",
            identity(7),
            "fixture child",
            Instant::now(),
        );
        assert!(
            matches!(failure, Err(code) if code == reason),
            "expected {reason}"
        );
        assert!(!children.busy());
    }
}
