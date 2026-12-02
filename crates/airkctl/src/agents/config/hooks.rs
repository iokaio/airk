// SPDX-License-Identifier: Apache-2.0
//! AIRK's hook entries in each client's user-level configuration (`docs/arbiter/back-to-rust.md`
//! Phase 2 step 2.6 and Phase 6 step 6.3; contract `airk-core/src/agent_assist/CONTRACT.md`
//! decision A7).
//!
//! - Claude Code: `settings.json`, one group per event, each running `"<airkctl>" hook claude-code`.
//! - Codex: `hooks.json`, the same group shape, each running `"<airkctl>" hook codex` (with a
//!   PowerShell form in `commandWindows`), and the map events carrying `additionalContextLimit`.
//! - GitHub Copilot (CLI and VS Code): the `hooks` key of its `settings.json`, one entry per event,
//!   each running `"<airkctl>" hook copilot <event>` (bash and PowerShell forms).
//!
//! Every command is one stable line naming the installed `airkctl`, because Codex trusts a hook by
//! its hash. `agents connect` writes them; `disconnect` removes exactly AIRK's entries; `status`
//! reports which are present and current. AIRK changes only entries whose commands are all its
//! own; any other hook, and the rest of the file, is left as it was, layout included. Pure
//! functions over file text.
use super::jsonc::{self, Out};
use serde::Serialize;
use serde_json::{Map, Value, json};

/// The clients whose hook entries AIRK writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum HookFlavor {
    Claude,
    Codex,
    Copilot,
}

/// One event AIRK registers: the client's name for it, the setting name of its time limit
/// (`hooks.timeoutSeconds.*` by Claude Code's event name), the tool matcher (tool events only), the
/// compiled time limit in seconds and the client's own ceiling.
pub(crate) struct HookEvent {
    pub(crate) name: &'static str,
    pub(crate) setting: &'static str,
    matcher: Option<&'static str>,
    timeout: u64,
    ceiling: u64,
}

const fn event(
    name: &'static str,
    setting: &'static str,
    matcher: Option<&'static str>,
    timeout: u64,
    ceiling: u64,
) -> HookEvent {
    HookEvent {
        name,
        setting,
        matcher,
        timeout,
        ceiling,
    }
}

/// The limits of section 6.10 with room for starting the command.
const CLAUDE_EVENTS: [HookEvent; 8] = [
    event("SessionStart", "SessionStart", None, 5, 600),
    event("SubagentStart", "SubagentStart", None, 5, 600),
    event("UserPromptSubmit", "UserPromptSubmit", None, 3, 600),
    event("PreToolUse", "PreToolUse", Some("*"), 3, 600),
    event("PostToolUse", "PostToolUse", Some("*"), 10, 600),
    event("PostToolUseFailure", "PostToolUse", Some("Bash"), 10, 600),
    event("PreCompact", "PreCompact", None, 3, 600),
    event("SessionEnd", "SessionEnd", None, 3, 600),
];

/// Codex takes the same event names; it clamps a `SessionEnd` limit to 3 seconds (probe
/// codex-hooks-r3, section 5.10).
const CODEX_EVENTS: [HookEvent; 7] = [
    event("SessionStart", "SessionStart", None, 5, 600),
    event("SubagentStart", "SubagentStart", None, 5, 600),
    event("UserPromptSubmit", "UserPromptSubmit", None, 3, 600),
    event("PreToolUse", "PreToolUse", Some("*"), 3, 600),
    event("PostToolUse", "PostToolUse", Some("*"), 10, 600),
    event("PreCompact", "PreCompact", None, 3, 600),
    event("SessionEnd", "SessionEnd", None, 3, 3),
];

/// Copilot's camelCase events. No `preToolUse`: Copilot denies the tool call when that hook fails
/// (a missing `airkctl` would block every tool), and AIRK adds nothing before a tool.
const COPILOT_EVENTS: [HookEvent; 6] = [
    event("sessionStart", "SessionStart", None, 5, 600),
    event("subagentStart", "SubagentStart", None, 5, 600),
    event("userPromptSubmitted", "UserPromptSubmit", None, 3, 600),
    event("postToolUse", "PostToolUse", None, 10, 600),
    event("preCompact", "PreCompact", None, 3, 600),
    event("sessionEnd", "SessionEnd", None, 3, 600),
];

/// The events whose addition is the session map, which Codex would cut at its default limit.
const MAP_EVENTS: [&str; 2] = ["SessionStart", "SubagentStart"];

impl HookFlavor {
    pub(crate) const ALL: [Self; 3] = [Self::Claude, Self::Codex, Self::Copilot];

    /// The adapter name `airkctl hook` takes.
    pub(crate) fn adapter(self) -> &'static str {
        match self {
            Self::Claude => "claude-code",
            Self::Codex => "codex",
            Self::Copilot => "copilot",
        }
    }

    pub(crate) fn events(self) -> &'static [HookEvent] {
        match self {
            Self::Claude => &CLAUDE_EVENTS,
            Self::Codex => &CODEX_EVENTS,
            Self::Copilot => &COPILOT_EVENTS,
        }
    }

    /// Whether an event's array holds groups (`{matcher, hooks: [...]}`) or the handlers themselves.
    fn grouped(self) -> bool {
        !matches!(self, Self::Copilot)
    }
}

/// What install writes beyond the command: each event's time limit (the settings'
/// `hooks.timeoutSeconds.*`, decision A14, else the compiled one) and, for Codex, the output limit
/// of the map events.
pub(crate) struct Wanted<'a> {
    pub(crate) timeout_of: &'a dyn Fn(&str) -> Option<u64>,
    pub(crate) codex_context_limit: Option<usize>,
}

impl Wanted<'_> {
    /// The compiled limits, and no output limit.
    pub(crate) fn compiled() -> Wanted<'static> {
        Wanted {
            timeout_of: &|_| None,
            codex_context_limit: None,
        }
    }
}

#[derive(Clone, Copy)]
enum HookShell {
    Posix,
    PowerShell,
}

impl HookShell {
    fn escape(self) -> char {
        match self {
            Self::Posix => '\\',
            Self::PowerShell => '`',
        }
    }

    /// Characters interpreted inside a double-quoted executable path.
    fn needs_escape(self, ch: char) -> bool {
        match self {
            Self::Posix => matches!(ch, '\\' | '"' | '$' | '`'),
            Self::PowerShell => matches!(ch, '"' | '$' | '`' | '“' | '”' | '„' | '‟'),
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Self::Posix => "\"",
            Self::PowerShell => "& \"",
        }
    }

    fn command(self, flavor: HookFlavor, airkctl: &str, event: &str) -> String {
        let mut line = self.prefix().to_owned();
        // Windows paths use forward slashes under Git Bash. Keep backslashes in POSIX names.
        let windows_path = cfg!(windows)
            || airkctl.as_bytes().get(1..3) == Some(b":\\")
            || airkctl.starts_with("\\\\");
        for mut ch in airkctl.chars() {
            if matches!(self, Self::Posix) && windows_path && ch == '\\' {
                ch = '/';
            }
            if self.needs_escape(ch) {
                line.push(self.escape());
            }
            line.push(ch);
        }
        line.push_str("\" hook ");
        line.push_str(flavor.adapter());
        if flavor == HookFlavor::Copilot {
            line.push(' ');
            line.push_str(event);
        }
        line
    }

    /// Recognize only the literal executable and exact arguments AIRK writes.
    /// The installation directory can change between install and repair.
    fn names_airk(self, flavor: HookFlavor, event: &str, line: &str) -> bool {
        let Some(path_and_args) = line.strip_prefix(self.prefix()) else {
            return false;
        };
        let Some((path, args)) = path_and_args.rsplit_once("\" hook ") else {
            return false;
        };
        let mut words = args.split(' ');
        if words.next() != Some(flavor.adapter())
            || (flavor == HookFlavor::Copilot && words.next() != Some(event))
            || words.next().is_some()
        {
            return false;
        }
        let basename = match self {
            Self::Posix => path.rsplit('/').next(),
            Self::PowerShell => path.rsplit(['/', '\\']).next(),
        };
        if !basename
            .is_some_and(|name| name.eq_ignore_ascii_case("airkctl.exe") || name == "airkctl")
        {
            return false;
        }
        let mut chars = path.chars();
        while let Some(ch) = chars.next() {
            if ch == self.escape() {
                if !chars.next().is_some_and(|next| self.needs_escape(next)) {
                    return false;
                }
            } else if self.needs_escape(ch) {
                return false;
            }
        }
        true
    }
}

pub(crate) fn command(flavor: HookFlavor, airkctl: &str, event: &str) -> String {
    HookShell::Posix.command(flavor, airkctl, event)
}

fn handler_is_airk(flavor: HookFlavor, event: &str, handler: &Value) -> bool {
    if handler.get("type").and_then(Value::as_str) != Some("command") {
        return false;
    }
    let mut found = false;
    for (key, shell) in [
        ("command", HookShell::Posix),
        ("commandWindows", HookShell::PowerShell),
        ("command_windows", HookShell::PowerShell),
        ("bash", HookShell::Posix),
        ("powershell", HookShell::PowerShell),
    ] {
        if let Some(value) = handler.get(key) {
            if !value
                .as_str()
                .is_some_and(|line| shell.names_airk(flavor, event, line))
            {
                return false;
            }
            found = true;
        }
    }
    found
}

/// Whether an entry of an event's array is AIRK's: a group whose hooks are all AIRK's, or (Copilot)
/// an AIRK handler.
fn entry_is_airk(flavor: HookFlavor, event: &str, entry: &Value) -> bool {
    if !flavor.grouped() {
        return handler_is_airk(flavor, event, entry);
    }
    entry
        .get("hooks")
        .and_then(Value::as_array)
        .is_some_and(|hooks| {
            !hooks.is_empty()
                && hooks
                    .iter()
                    .all(|hook| handler_is_airk(flavor, event, hook))
        })
}

/// The entry AIRK wants for one event.
fn entry(flavor: HookFlavor, event: &HookEvent, airkctl: &str, wanted: &Wanted<'_>) -> Value {
    let timeout = (wanted.timeout_of)(event.setting)
        .unwrap_or(event.timeout)
        .clamp(1, event.ceiling);
    let posix = command(flavor, airkctl, event.name);
    let windows = HookShell::PowerShell.command(flavor, airkctl, event.name);
    let mut handler = Map::new();
    handler.insert("type".into(), json!("command"));
    match flavor {
        HookFlavor::Claude => {
            handler.insert("command".into(), json!(posix));
            handler.insert("timeout".into(), json!(timeout));
        }
        HookFlavor::Codex => {
            handler.insert("command".into(), json!(posix));
            handler.insert("commandWindows".into(), json!(windows));
            handler.insert("timeout".into(), json!(timeout));
            if let Some(limit) = wanted
                .codex_context_limit
                .filter(|_| MAP_EVENTS.contains(&event.setting))
            {
                handler.insert("additionalContextLimit".into(), json!(limit));
            }
        }
        HookFlavor::Copilot => {
            handler.insert("bash".into(), json!(posix));
            handler.insert("powershell".into(), json!(windows));
            handler.insert("timeoutSec".into(), json!(timeout));
            return Value::Object(handler);
        }
    }
    match event.matcher {
        Some(matcher) => json!({"matcher": matcher, "hooks": [Value::Object(handler)]}),
        None => json!({"hooks": [Value::Object(handler)]}),
    }
}

/// Indices of AIRK's entries in an event's array, and whether one is exactly `current`.
fn airk_entries(
    flavor: HookFlavor,
    event: &str,
    entries: &[Value],
    current: &Value,
) -> (Vec<usize>, bool) {
    let mut indices = Vec::new();
    let mut found = false;
    for (index, entry) in entries.iter().enumerate() {
        if entry_is_airk(flavor, event, entry) {
            indices.push(index);
            found |= entry == current;
        }
    }
    (indices, found)
}

fn hooks_value(source: &str) -> Result<Value, String> {
    Ok(jsonc::parse(source)?
        .value()
        .get("hooks")
        .cloned()
        .unwrap_or(Value::Null))
}

/// Install or repair AIRK's Claude Code groups with the compiled limits.
#[cfg(test)]
pub(crate) fn install(source: &str, airkctl: &str) -> Result<String, String> {
    install_with(HookFlavor::Claude, source, airkctl, &Wanted::compiled())
}

/// Install or repair AIRK's entries. Unchanged text when everything is already current; a changed
/// limit or command is a repair.
pub(crate) fn install_with(
    flavor: HookFlavor,
    source: &str,
    airkctl: &str,
    wanted: &Wanted<'_>,
) -> Result<String, String> {
    let mut text = if source.trim().is_empty() {
        "{}\n".to_owned()
    } else {
        source.to_owned()
    };
    if !matches!(hooks_value(&text)?, Value::Object(_)) {
        if !hooks_value(&text)?.is_null() {
            return Err("hooks must be an object; existing configuration preserved.".into());
        }
        text = jsonc::insert_member(&text, &[], "hooks", &Out::Raw(json!({})))?;
    }
    for event in flavor.events() {
        let wanted = entry(flavor, event, airkctl, wanted);
        let hooks = hooks_value(&text)?;
        match hooks.get(event.name) {
            None => {
                text = jsonc::insert_member(
                    &text,
                    &["hooks".into()],
                    event.name,
                    &Out::Raw(json!([wanted])),
                )?;
            }
            Some(Value::Array(entries)) => {
                let (ours, current) = airk_entries(flavor, event.name, entries, &wanted);
                if current && ours.len() == 1 {
                    continue;
                }
                for index in ours.iter().rev() {
                    text =
                        jsonc::remove_element(&text, &["hooks".into(), event.name.into()], *index)?;
                }
                text = jsonc::append_element(&text, &["hooks".into(), event.name.into()], &wanted)?;
            }
            Some(_) => {
                return Err(format!(
                    "hooks.{} must be an array; existing configuration preserved.",
                    event.name
                ));
            }
        }
    }
    Ok(text)
}

/// Remove AIRK's entries, an event's array when nothing else is left in it, and the `hooks` object
/// when it held only AIRK's events.
pub(crate) fn remove(flavor: HookFlavor, source: &str) -> Result<String, String> {
    if source.trim().is_empty() {
        return Ok(source.to_owned());
    }
    let mut text = source.to_owned();
    for event in flavor.events() {
        let hooks = hooks_value(&text)?;
        let Some(Value::Array(entries)) = hooks.get(event.name) else {
            continue;
        };
        let (ours, _) = airk_entries(flavor, event.name, entries, &Value::Null);
        if ours.is_empty() {
            continue;
        }
        if ours.len() == entries.len() {
            text = jsonc::remove_member(&text, &["hooks".into()], event.name)?;
        } else {
            for index in ours.iter().rev() {
                text = jsonc::remove_element(&text, &["hooks".into(), event.name.into()], *index)?;
            }
        }
    }
    if matches!(hooks_value(&text)?, Value::Object(map) if map.is_empty())
        && hooks_value(source)?.as_object().is_some_and(|m| {
            m.keys()
                .all(|key| flavor.events().iter().any(|event| event.name == key))
        })
    {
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

/// Which of AIRK's entries are present, and whether each is exactly what install would write.
pub(crate) fn status(
    flavor: HookFlavor,
    source: &str,
    airkctl: &str,
    wanted: &Wanted<'_>,
) -> Result<Vec<EventStatus>, String> {
    let hooks = if source.trim().is_empty() {
        Value::Null
    } else {
        hooks_value(source)?
    };
    Ok(flavor
        .events()
        .iter()
        .map(|event| {
            let entries = hooks
                .get(event.name)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let (ours, current) = airk_entries(
                flavor,
                event.name,
                &entries,
                &entry(flavor, event, airkctl, wanted),
            );
            EventStatus {
                event: event.name,
                installed: !ours.is_empty(),
                current,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests;
