// SPDX-License-Identifier: Apache-2.0
//! AIRK's hook entries in Claude Code's user settings (`docs/arbiter/back-to-rust.md`
//! Phase 2 step 2.6; contract `airk-core/src/agent_assist/CONTRACT.md` decision A7).
//!
//! `agents connect` writes one group for each event AIRK handles, all running
//! the same stable command (`<airkctl> hook claude-code`); `disconnect`
//! removes exactly those groups; `status` reports which are present and
//! current. AIRK changes only groups whose hooks are all its own command; any
//! other hook, and the rest of the file, is left as it was, layout included.
//! Pure functions over file text.
use super::jsonc::{self, Out};
use serde::Serialize;
use serde_json::{Value, json};

/// The events, their tool matcher (tool events only) and the client's time limit in seconds,
/// from the limits of section 6.10 with room for starting the command.
pub(crate) const EVENTS: [(&str, Option<&str>, u64); 7] = [
    ("SessionStart", None, 5),
    ("SubagentStart", None, 5),
    ("UserPromptSubmit", None, 3),
    ("PreToolUse", Some("*"), 3),
    ("PostToolUse", Some("*"), 10),
    ("PreCompact", None, 3),
    ("SessionEnd", None, 3),
];

/// The stable command line: the airkctl path in forward slashes (Claude Code on Windows runs
/// hook commands through Git Bash, which eats backslashes), quoted, then the adapter's arguments.
pub(crate) fn command(airkctl: &str) -> String {
    format!("\"{}\" hook claude-code", airkctl.replace('\\', "/"))
}

fn is_airk(command: &str) -> bool {
    command.trim_end().ends_with(" hook claude-code") && command.to_ascii_lowercase().contains("airkctl")
}

fn group(matcher: Option<&str>, command: &str, timeout: u64) -> Value {
    let hook = json!({"type": "command", "command": command, "timeout": timeout});
    match matcher {
        Some(matcher) => json!({"matcher": matcher, "hooks": [hook]}),
        None => json!({"hooks": [hook]}),
    }
}

/// Indices of groups in `event`'s array whose hooks are all AIRK's, and whether one is exactly current.
fn airk_groups(groups: &[Value], current: &Value) -> (Vec<usize>, bool) {
    let mut indices = Vec::new();
    let mut found = false;
    for (index, group) in groups.iter().enumerate() {
        let hooks = group.get("hooks").and_then(Value::as_array);
        let ours = hooks.is_some_and(|hooks| {
            !hooks.is_empty()
                && hooks
                    .iter()
                    .all(|hook| hook.get("command").and_then(Value::as_str).is_some_and(is_airk))
        });
        if ours {
            indices.push(index);
            found |= group == current;
        }
    }
    (indices, found)
}

fn hooks_value(source: &str) -> Result<Value, String> {
    Ok(jsonc::parse(source)?.value().get("hooks").cloned().unwrap_or(Value::Null))
}

/// Install or repair AIRK's groups with the compiled timeouts.
#[cfg(test)]
pub(crate) fn install(source: &str, airkctl: &str) -> Result<String, String> {
    install_with(source, airkctl, &|_| None)
}

/// Install or repair AIRK's groups, each with `timeout(event)` seconds when given (the settings'
/// `hooks.timeoutSeconds.*`, decision A14), else the compiled one. Unchanged text when everything
/// is already current; a changed timeout is a repair.
pub(crate) fn install_with(
    source: &str,
    airkctl: &str,
    timeout_of: &dyn Fn(&str) -> Option<u64>,
) -> Result<String, String> {
    let command = command(airkctl);
    let mut text = if source.trim().is_empty() { "{}\n".to_owned() } else { source.to_owned() };
    if !matches!(hooks_value(&text)?, Value::Object(_)) {
        if !hooks_value(&text)?.is_null() {
            return Err("hooks must be an object; existing configuration preserved.".into());
        }
        text = jsonc::insert_member(&text, &[], "hooks", &Out::Raw(json!({})))?;
    }
    for (event, matcher, timeout) in EVENTS {
        let timeout = timeout_of(event).unwrap_or(timeout);
        let wanted = group(matcher, &command, timeout);
        let hooks = hooks_value(&text)?;
        match hooks.get(event) {
            None => {
                text = jsonc::insert_member(&text, &["hooks".into()], event, &Out::Raw(json!([wanted])))?;
            }
            Some(Value::Array(groups)) => {
                let (ours, current) = airk_groups(groups, &wanted);
                if current && ours.len() == 1 {
                    continue;
                }
                for index in ours.iter().rev() {
                    text = jsonc::remove_element(&text, &["hooks".into(), event.into()], *index)?;
                }
                text = jsonc::append_element(&text, &["hooks".into(), event.into()], &wanted)?;
            }
            Some(_) => return Err(format!("hooks.{event} must be an array; existing configuration preserved.")),
        }
    }
    Ok(text)
}

/// Remove AIRK's groups, and an event's array when nothing else is left in it.
pub(crate) fn remove(source: &str) -> Result<String, String> {
    if source.trim().is_empty() {
        return Ok(source.to_owned());
    }
    let mut text = source.to_owned();
    for (event, _, _) in EVENTS {
        let hooks = hooks_value(&text)?;
        let Some(Value::Array(groups)) = hooks.get(event) else { continue };
        let (ours, _) = airk_groups(groups, &Value::Null);
        if ours.is_empty() {
            continue;
        }
        if ours.len() == groups.len() {
            text = jsonc::remove_member(&text, &["hooks".into()], event)?;
        } else {
            for index in ours.iter().rev() {
                text = jsonc::remove_element(&text, &["hooks".into(), event.into()], *index)?;
            }
        }
    }
    if matches!(hooks_value(&text)?, Value::Object(map) if map.is_empty()) && hooks_value(source)?.as_object().is_some_and(|m| {
        m.keys().all(|key| EVENTS.iter().any(|(event, _, _)| event == key))
    }) {
        text = jsonc::remove_member(&text, &[], "hooks")?;
    }
    Ok(text)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct EventStatus {
    pub(crate) event: &'static str,
    pub(crate) installed: bool,
    pub(crate) current: bool,
}

/// Which of AIRK's groups are present, and whether each runs the current command.
pub(crate) fn status(source: &str, airkctl: &str) -> Result<Vec<EventStatus>, String> {
    let hooks = if source.trim().is_empty() { Value::Null } else { hooks_value(source)? };
    let command = command(airkctl);
    Ok(EVENTS
        .iter()
        .map(|(event, matcher, timeout)| {
            let groups = hooks.get(*event).and_then(Value::as_array).cloned().unwrap_or_default();
            let (ours, current) = airk_groups(&groups, &group(*matcher, &command, *timeout));
            EventStatus { event, installed: !ours.is_empty(), current }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::{EVENTS, command, install, remove, status};
    use serde_json::Value;

    const AIRKCTL: &str = r"C:\Users\person\AppData\Local\AIRK\bin\airkctl.exe";

    #[test]
    fn install_writes_one_current_group_per_event_and_is_idempotent() {
        let source = "{\n  \"model\": \"sonnet\",\n  \"hooks\": {\n    \"PostToolUse\": [\n      {\"matcher\": \"Bash\", \"hooks\": [{\"type\": \"command\", \"command\": \"my-linter\"}]}\n    ]\n  }\n}\n";
        let once = install(source, AIRKCTL).unwrap();
        let twice = install(&once, AIRKCTL).unwrap();
        assert_eq!(once, twice);
        let value: Value = serde_json::from_str(&once).unwrap();
        assert_eq!(value["model"], "sonnet");
        assert_eq!(value["hooks"]["PostToolUse"][0]["hooks"][0]["command"], "my-linter");
        assert_eq!(value["hooks"]["PostToolUse"][1]["hooks"][0]["command"], command(AIRKCTL));
        assert_eq!(value["hooks"]["PostToolUse"][1]["hooks"][0]["timeout"], 10);
        assert_eq!(value["hooks"]["SessionStart"][0]["hooks"][0]["command"], "\"C:/Users/person/AppData/Local/AIRK/bin/airkctl.exe\" hook claude-code");
        assert!(status(&once, AIRKCTL).unwrap().iter().all(|row| row.installed && row.current));
        assert_eq!(status(&once, AIRKCTL).unwrap().len(), EVENTS.len());
    }

    #[test]
    fn a_moved_airkctl_is_repaired_and_disconnect_leaves_other_hooks() {
        let old = install("{}", r"D:\old\airkctl.exe").unwrap();
        assert!(status(&old, AIRKCTL).unwrap().iter().all(|row| row.installed && !row.current));
        let repaired = install(&old, AIRKCTL).unwrap();
        let value: Value = serde_json::from_str(&repaired).unwrap();
        assert_eq!(value["hooks"]["SessionEnd"].as_array().unwrap().len(), 1);
        assert!(status(&repaired, AIRKCTL).unwrap().iter().all(|row| row.current));
        let mixed = install("{\"hooks\": {\"Stop\": [{\"hooks\": [{\"type\": \"command\", \"command\": \"notify\"}]}]}}", AIRKCTL).unwrap();
        let removed: Value = serde_json::from_str(&remove(&mixed).unwrap()).unwrap();
        assert_eq!(removed["hooks"]["Stop"][0]["hooks"][0]["command"], "notify");
        assert!(removed["hooks"].get("PostToolUse").is_none());
        let only_ours: Value = serde_json::from_str(&remove(&install("{\"a\": 1}", AIRKCTL).unwrap()).unwrap()).unwrap();
        assert_eq!(only_ours, serde_json::json!({"a": 1}));
    }

    #[test]
    fn a_foreign_shape_is_refused_and_left_alone() {
        assert!(install("{\"hooks\": []}", AIRKCTL).is_err());
        assert!(install("{\"hooks\": {\"SessionStart\": {}}}", AIRKCTL).is_err());
        assert_eq!(remove("").unwrap(), "");
    }
}
