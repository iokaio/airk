// SPDX-License-Identifier: Apache-2.0
use super::{HookFlavor, Wanted, command, install, install_with, remove, status};
use serde_json::{Value, json};

const AIRKCTL: &str = r"C:\Users\person\AppData\Local\AIRK\bin\airkctl.exe";

#[test]
fn install_writes_one_current_group_per_event_and_is_idempotent() {
    let source = "{\n  \"model\": \"sonnet\",\n  \"hooks\": {\n    \"PostToolUse\": [\n      {\"matcher\": \"Bash\", \"hooks\": [{\"type\": \"command\", \"command\": \"my-linter\"}]}\n    ]\n  }\n}\n";
    let once = install(source, AIRKCTL).unwrap();
    let twice = install(&once, AIRKCTL).unwrap();
    assert_eq!(once, twice);
    let value: Value = serde_json::from_str(&once).unwrap();
    assert_eq!(value["model"], "sonnet");
    assert_eq!(
        value["hooks"]["PostToolUse"][0]["hooks"][0]["command"],
        "my-linter"
    );
    assert_eq!(
        value["hooks"]["PostToolUse"][1]["hooks"][0]["command"],
        command(HookFlavor::Claude, AIRKCTL, "PostToolUse")
    );
    assert_eq!(value["hooks"]["PostToolUse"][1]["hooks"][0]["timeout"], 10);
    assert_eq!(
        value["hooks"]["SessionStart"][0]["hooks"][0]["command"],
        "\"C:/Users/person/AppData/Local/AIRK/bin/airkctl.exe\" hook claude-code"
    );
    let rows = status(HookFlavor::Claude, &once, AIRKCTL, &Wanted::compiled()).unwrap();
    assert!(rows.iter().all(|row| row.installed && row.current));
    assert_eq!(rows.len(), 8);
}

#[test]
fn claude_bash_failure_uses_the_post_tool_command_and_timeout() {
    let wanted = Wanted {
        timeout_of: &|setting| (setting == "PostToolUse").then_some(37),
        codex_context_limit: None,
    };
    let installed = install_with(HookFlavor::Claude, "{}", AIRKCTL, &wanted).unwrap();
    let value: Value = serde_json::from_str(&installed).unwrap();
    let post = &value["hooks"]["PostToolUse"][0]["hooks"][0];
    let failure = &value["hooks"]["PostToolUseFailure"][0];
    assert_eq!(failure["matcher"], "Bash");
    assert_eq!(&failure["hooks"][0], post);
    assert_eq!(failure["hooks"][0]["timeout"], 37);
    for flavor in [HookFlavor::Codex, HookFlavor::Copilot] {
        let installed = install_with(flavor, "{}", AIRKCTL, &wanted).unwrap();
        let value: Value = serde_json::from_str(&installed).unwrap();
        assert!(value["hooks"].get("PostToolUseFailure").is_none());
    }
}

#[test]
fn a_moved_airkctl_is_repaired_and_disconnect_leaves_other_hooks() {
    let old = install("{}", r"D:\old\airkctl.exe").unwrap();
    assert!(
        status(HookFlavor::Claude, &old, AIRKCTL, &Wanted::compiled())
            .unwrap()
            .iter()
            .all(|row| row.installed && !row.current)
    );
    let repaired = install(&old, AIRKCTL).unwrap();
    let value: Value = serde_json::from_str(&repaired).unwrap();
    assert_eq!(value["hooks"]["SessionEnd"].as_array().unwrap().len(), 1);
    assert!(
        status(HookFlavor::Claude, &repaired, AIRKCTL, &Wanted::compiled())
            .unwrap()
            .iter()
            .all(|row| row.current)
    );
    let mixed = install("{\"hooks\": {\"Stop\": [{\"hooks\": [{\"type\": \"command\", \"command\": \"notify\"}]}]}}", AIRKCTL).unwrap();
    let removed: Value =
        serde_json::from_str(&remove(HookFlavor::Claude, &mixed).unwrap()).unwrap();
    assert_eq!(removed["hooks"]["Stop"][0]["hooks"][0]["command"], "notify");
    assert!(removed["hooks"].get("PostToolUse").is_none());
    assert!(removed["hooks"].get("PostToolUseFailure").is_none());
    let only_ours: Value = serde_json::from_str(
        &remove(HookFlavor::Claude, &install("{\"a\": 1}", AIRKCTL).unwrap()).unwrap(),
    )
    .unwrap();
    assert_eq!(only_ours, json!({"a": 1}));
}

#[test]
fn a_foreign_shape_is_refused_and_left_alone() {
    for flavor in HookFlavor::ALL {
        assert!(install_with(flavor, "{\"hooks\": []}", AIRKCTL, &Wanted::compiled()).is_err());
        assert_eq!(remove(flavor, "").unwrap(), "");
    }
    assert!(install("{\"hooks\": {\"SessionStart\": {}}}", AIRKCTL).is_err());
}

#[test]
fn codex_entries_carry_both_shells_the_settings_limits_and_the_map_output_limit() {
    let timeouts = |event: &str| match event {
        "PostToolUse" => Some(20),
        // Codex clamps a session-end limit to 3 seconds; AIRK writes no more.
        "SessionEnd" => Some(9),
        _ => None,
    };
    let wanted = Wanted {
        timeout_of: &timeouts,
        codex_context_limit: Some(7_500),
    };
    let foreign = "{\n  \"hooks\": {\n    \"Stop\": [{\"hooks\": [{\"type\": \"command\", \"command\": \"notify\"}]}]\n  }\n}\n";
    let once = install_with(HookFlavor::Codex, foreign, AIRKCTL, &wanted).unwrap();
    assert_eq!(
        install_with(HookFlavor::Codex, &once, AIRKCTL, &wanted).unwrap(),
        once
    );
    let value: Value = serde_json::from_str(&once).unwrap();
    let start = &value["hooks"]["SessionStart"][0]["hooks"][0];
    assert_eq!(
        start["command"],
        "\"C:/Users/person/AppData/Local/AIRK/bin/airkctl.exe\" hook codex"
    );
    assert_eq!(
        start["commandWindows"],
        "& \"C:\\Users\\person\\AppData\\Local\\AIRK\\bin\\airkctl.exe\" hook codex"
    );
    assert_eq!(start["timeout"], 5);
    assert_eq!(start["additionalContextLimit"], 7_500);
    assert_eq!(
        value["hooks"]["SubagentStart"][0]["hooks"][0]["additionalContextLimit"],
        7_500
    );
    assert!(
        value["hooks"]["PostToolUse"][0]["hooks"][0]
            .get("additionalContextLimit")
            .is_none()
    );
    assert_eq!(value["hooks"]["PostToolUse"][0]["matcher"], "*");
    assert_eq!(value["hooks"]["PostToolUse"][0]["hooks"][0]["timeout"], 20);
    assert_eq!(value["hooks"]["SessionEnd"][0]["hooks"][0]["timeout"], 3);
    assert!(
        status(HookFlavor::Codex, &once, AIRKCTL, &wanted)
            .unwrap()
            .iter()
            .all(|row| row.installed && row.current)
    );
    // A raised map budget changes the limit: the entries are no longer current, and repair rewrites them.
    let raised = Wanted {
        timeout_of: &timeouts,
        codex_context_limit: Some(10_000),
    };
    let rows = status(HookFlavor::Codex, &once, AIRKCTL, &raised).unwrap();
    assert!(
        !rows
            .iter()
            .find(|row| row.event == "SessionStart")
            .unwrap()
            .current
    );
    assert!(
        rows.iter()
            .find(|row| row.event == "PreToolUse")
            .unwrap()
            .current
    );
    // A Claude Code entry is not Codex's: each client's entries are recognized by their adapter.
    assert!(
        status(HookFlavor::Claude, &once, AIRKCTL, &Wanted::compiled())
            .unwrap()
            .iter()
            .all(|row| !row.installed)
    );
    let removed: Value = serde_json::from_str(&remove(HookFlavor::Codex, &once).unwrap()).unwrap();
    assert_eq!(
        removed,
        json!({"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "notify"}]}]}})
    );
}

#[test]
fn copilot_entries_are_flat_name_the_event_and_skip_the_before_tool_event() {
    let settings = "{\n  // Copilot's own settings stay.\n  \"model\": \"auto\",\n  \"hooks\": {\n    \"postToolUse\": [{\"type\": \"command\", \"bash\": \"./lint.sh\", \"powershell\": \"./lint.ps1\"}]\n  }\n}\n";
    let once = install_with(HookFlavor::Copilot, settings, AIRKCTL, &Wanted::compiled()).unwrap();
    assert_eq!(
        install_with(HookFlavor::Copilot, &once, AIRKCTL, &Wanted::compiled()).unwrap(),
        once
    );
    assert!(once.contains("// Copilot's own settings stay."));
    let value = super::super::jsonc::parse(&once).unwrap().value().clone();
    assert_eq!(value["model"], "auto");
    assert_eq!(value["hooks"]["postToolUse"][0]["bash"], "./lint.sh");
    let after = &value["hooks"]["postToolUse"][1];
    assert_eq!(
        after["bash"],
        "\"C:/Users/person/AppData/Local/AIRK/bin/airkctl.exe\" hook copilot postToolUse"
    );
    assert_eq!(
        after["powershell"],
        "& \"C:\\Users\\person\\AppData\\Local\\AIRK\\bin\\airkctl.exe\" hook copilot postToolUse"
    );
    assert_eq!(after["timeoutSec"], 10);
    assert_eq!(
        value["hooks"]["sessionStart"][0]["bash"],
        "\"C:/Users/person/AppData/Local/AIRK/bin/airkctl.exe\" hook copilot sessionStart"
    );
    assert!(value["hooks"].get("preToolUse").is_none());
    let events: Vec<_> = status(HookFlavor::Copilot, &once, AIRKCTL, &Wanted::compiled())
        .unwrap()
        .into_iter()
        .map(|row| (row.event, row.current))
        .collect();
    assert_eq!(
        events,
        [
            "sessionStart",
            "subagentStart",
            "userPromptSubmitted",
            "postToolUse",
            "preCompact",
            "sessionEnd"
        ]
        .map(|event| (event, true))
    );
    let removed = remove(HookFlavor::Copilot, &once).unwrap();
    let removed = super::super::jsonc::parse(&removed)
        .unwrap()
        .value()
        .clone();
    assert_eq!(
        removed["hooks"],
        json!({"postToolUse": [{"type": "command", "bash": "./lint.sh", "powershell": "./lint.ps1"}]})
    );
}

#[test]
fn an_entry_mixing_airk_and_another_command_is_not_airks() {
    let mixed = json!({"hooks": {"SessionStart": [{"hooks": [
        {"type": "command", "command": "\"C:/x/airkctl.exe\" hook codex", "commandWindows": "other.exe"}
    ]}]}})
    .to_string();
    assert!(
        status(HookFlavor::Codex, &mixed, AIRKCTL, &Wanted::compiled())
            .unwrap()
            .iter()
            .all(|row| !row.installed)
    );
    // `hook codex` must be the whole adapter name: `hook codexx` is not AIRK's.
    let near = json!({"hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": "airkctl hook codexx"}]}]}}).to_string();
    assert!(
        status(HookFlavor::Codex, &near, AIRKCTL, &Wanted::compiled())
            .unwrap()
            .iter()
            .all(|row| !row.installed)
    );
}

#[test]
fn repair_and_removal_preserve_custom_commands_that_mention_airkctl() {
    let source = json!({"hooks": {"SessionStart": [{"hooks": [
        {"type": "command", "command": "\"/local/report-airkctl\" hook codex"},
        {"type": "command", "command": "\"/local/airkctl\" hook codex --custom"},
        {"type": "command", "command": "report-on \"/local/airkctl\" hook codex"}
    ]}]}})
    .to_string();
    let installed = install_with(HookFlavor::Codex, &source, AIRKCTL, &Wanted::compiled()).unwrap();
    let removed = remove(HookFlavor::Codex, &installed).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&removed).unwrap(),
        serde_json::from_str::<Value>(&source).unwrap()
    );

    let wrong_event = json!({"hooks": {"postToolUse": [{
        "type": "command", "bash": "\"/local/airkctl\" hook copilot sessionStart"
    }]}})
    .to_string();
    assert_eq!(
        remove(HookFlavor::Copilot, &wrong_event).unwrap(),
        wrong_event
    );
}

#[test]
fn paths_with_shell_metacharacters_remain_literal_and_repairable() {
    let original = install_with(
        HookFlavor::Codex,
        "{}",
        "D:/builds/$archive/airkctl.exe",
        &Wanted::compiled(),
    )
    .unwrap();
    let value: Value = serde_json::from_str(&original).unwrap();
    let hook = &value["hooks"]["SessionStart"][0]["hooks"][0];
    assert_eq!(
        hook["command"],
        r#""D:/builds/\$archive/airkctl.exe" hook codex"#
    );
    assert_eq!(
        hook["commandWindows"],
        r#"& "D:/builds/`$archive/airkctl.exe" hook codex"#
    );
    let repaired =
        install_with(HookFlavor::Codex, &original, AIRKCTL, &Wanted::compiled()).unwrap();
    let fresh = install_with(HookFlavor::Codex, "{}", AIRKCTL, &Wanted::compiled()).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&repaired).unwrap(),
        serde_json::from_str::<Value>(&fresh).unwrap()
    );
}
