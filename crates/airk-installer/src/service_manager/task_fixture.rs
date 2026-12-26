// SPDX-License-Identifier: Apache-2.0
//! A stand-in service manager for tests. While a [`Scheduler`] lives, the
//! sign-in commands of its thread act on an in-memory Task Scheduler, or on a
//! systemd user manager over a private unit folder. None reaches the OS.
use super::*;
use std::{cell::RefCell, collections::BTreeSet};

#[derive(Default)]
struct Tasks {
    /// Entry name to its definition: the imported task, or the unit that
    /// systemd last loaded.
    entries: BTreeMap<String, String>,
    /// The configuration folder of a stand-in systemd; `None` for Windows.
    configuration: Option<PathBuf>,
    /// The enabled systemd units, by entry name.
    enabled: BTreeSet<String>,
    /// The commands that changed something, in order.
    changes: Vec<String>,
    crash_before: Option<&'static str>,
    refuse: Option<&'static str>,
    crash_before_change: Option<usize>,
}

thread_local! {
    static TASKS: RefCell<Option<Tasks>> = const { RefCell::new(None) };
}

pub struct Scheduler(());

impl Drop for Scheduler {
    fn drop(&mut self) {
        TASKS.set(None);
    }
}

impl Scheduler {
    /// A stand-in Task Scheduler.
    #[expect(clippy::new_without_default, reason = "it installs thread state")]
    pub fn new() -> Self {
        Self::install(Tasks::default())
    }

    /// A stand-in systemd whose user units are below `configuration`.
    pub fn systemd(configuration: &Path) -> Self {
        Self::install(Tasks {
            configuration: Some(configuration.to_owned()),
            ..Tasks::default()
        })
    }

    fn install(selected: Tasks) -> Self {
        TASKS.with_borrow_mut(|tasks| {
            assert!(tasks.is_none(), "one stand-in service manager per thread");
            *tasks = Some(selected);
        });
        Self(())
    }

    /// Each task name and the command line it runs.
    pub fn entries(&self) -> BTreeMap<String, String> {
        self.definitions()
            .into_iter()
            .map(|(id, definition)| {
                let command = element(&definition, "Command");
                let arguments = element(&definition, "Arguments");
                (id, format!("{command} {arguments}"))
            })
            .collect()
    }

    /// Each entry and its whole definition.
    pub fn definitions(&self) -> BTreeMap<String, String> {
        self.with(|tasks| tasks.entries.clone())
    }

    /// The enabled systemd units.
    pub fn enabled(&self) -> BTreeSet<String> {
        self.with(|tasks| tasks.enabled.clone())
    }

    /// The service manager commands that changed something, in order.
    pub fn changes(&self) -> Vec<String> {
        self.with(|tasks| tasks.changes.clone())
    }

    /// Change a task behind AIRK's back, or create one it never registered.
    pub fn set(&self, id: &str, command: &str, arguments: &str) {
        let user = crate::local_ipc::current_user().unwrap_or_default();
        self.set_with_identities(id, command, arguments, &user, &user);
    }

    /// Create or replace a task with explicit principal and logon trigger user IDs.
    pub fn set_with_identities(
        &self,
        id: &str,
        command: &str,
        arguments: &str,
        principal_user: &str,
        trigger_user: &str,
    ) {
        let definition = format!(
            "<Task><Triggers><LogonTrigger><UserId>{}</UserId></LogonTrigger></Triggers><Principals><Principal id=\"User\"><UserId>{}</UserId></Principal></Principals><Actions><Exec><Command>{}</Command><Arguments>{}</Arguments></Exec></Actions></Task>",
            xml(trigger_user),
            xml(principal_user),
            xml(command),
            xml(arguments)
        );
        self.with(|tasks| tasks.entries.insert(id.to_owned(), definition));
    }

    /// Replace `from` in one task's definition, as a user editing it would.
    pub fn edit(&self, id: &str, from: &str, to: &str) {
        self.with(|tasks| {
            let definition = tasks.entries.get_mut(id).expect("the edited task");
            assert!(definition.contains(from), "the task has no {from}");
            *definition = definition.replace(from, to);
        });
    }

    /// Lose a task without AIRK's knowledge.
    pub fn remove(&self, id: &str) {
        self.with(|tasks| tasks.entries.remove(id));
    }

    /// `systemctl --user enable` or `disable`, run by the user.
    pub fn set_enabled(&self, id: &str, enabled: bool) {
        self.with(|tasks| {
            if enabled {
                tasks.enabled.insert(id.to_owned());
            } else {
                tasks.enabled.remove(id);
            }
        });
    }

    /// Panic, as a killed process would stop, before the next `verb` runs.
    pub fn crash_before(&self, verb: &'static str) {
        self.with(|tasks| tasks.crash_before = Some(verb));
    }

    /// Answer the next `verb` with a failure.
    pub fn refuse(&self, verb: &'static str) {
        self.with(|tasks| tasks.refuse = Some(verb));
    }

    /// Panic before the change that follows `index` further changes.
    pub fn crash_before_change(&self, index: usize) {
        self.with(|tasks| tasks.crash_before_change = Some(tasks.changes.len() + index));
    }

    /// Register sign-in startup as AIRK 1.9.15 and 1.9.201 did. The names,
    /// definitions and receipt are written out here as those releases wrote
    /// them, and share no code with the current registration. Returns the name.
    pub fn register_earlier(&self, state: &Path, airk: &Path, install_id: &str) -> Result<String> {
        let user = crate::local_ipc::current_user()?;
        let state = state.canonicalize()?;
        let name = format!(
            "{:x}",
            Sha256::digest(format!("{user}\0{}", state.to_str().context("state path")?))
        );
        let name = format!("airk-service-{}", &name[..32]);
        let airk = airk.to_str().context("program path")?;
        let login = state.join("login");
        crate::local_ipc::prepare_root(&login)?;

        let configuration = self.with(|tasks| tasks.configuration.clone());
        let definition = if let Some(configuration) = configuration {
            let program = airk.replace('\\', "\\\\");
            let unit = format!(
                r#"# AIRK managed per-user scheduler {name}
[Unit]
Description=AIRK native indexing scheduler

[Service]
Type=simple
ExecStart=:"{program}" "__airk_role" "service-login" "--install-id" "{install_id}"
Restart=on-failure
RestartSec=10
TimeoutStopSec=30
NoNewPrivileges=yes
UMask=0077

[Install]
WantedBy=default.target
"#
            );
            let units = configuration.join("systemd").join("user");
            crate::local_ipc::prepare_root(&units)?;
            fs::write(units.join(format!("{name}.service")), &unit)?;
            self.with(|tasks| {
                tasks.entries.insert(name.clone(), unit.clone());
                tasks.enabled.insert(name.clone());
            });
            unit.into_bytes()
        } else {
            let program = airk.trim_start_matches(r"\\?\");
            let task = [
                r#"<?xml version="1.0" encoding="UTF-16"?>"#,
                "\n",
                r#"<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">"#,
                "<RegistrationInfo><Description>AIRK managed per-user scheduler ",
                &name,
                "</Description></RegistrationInfo>",
                "<Triggers><LogonTrigger><Enabled>true</Enabled><UserId>",
                &user,
                "</UserId></LogonTrigger></Triggers>",
                r#"<Principals><Principal id="User"><UserId>"#,
                &user,
                "</UserId><LogonType>InteractiveToken</LogonType>",
                "<RunLevel>LeastPrivilege</RunLevel></Principal></Principals>",
                "<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>",
                "<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>",
                "<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>",
                "<StartWhenAvailable>true</StartWhenAvailable>",
                "<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>",
                "<RestartOnFailure><Interval>PT1M</Interval><Count>3</Count></RestartOnFailure>",
                "</Settings>",
                r#"<Actions Context="User"><Exec><Command>"#,
                program,
                // AIRK 1.9 quotes every argument, as its real task shows.
                "</Command><Arguments>&quot;__airk_role&quot; &quot;service-login&quot; ",
                "&quot;--install-id&quot; &quot;",
                install_id,
                "&quot;</Arguments></Exec></Actions></Task>\n",
            ]
            .concat();
            self.with(|tasks| tasks.entries.insert(name.clone(), task.clone()));
            let bytes: Vec<u8> = [0xff, 0xfe]
                .into_iter()
                .chain(task.encode_utf16().flat_map(u16::to_le_bytes))
                .collect();
            fs::write(login.join(format!("{name}.xml")), &bytes)?;
            bytes
        };
        let receipt = format!(
            r#"{{"schema":1,"id":"{name}","data_root":{},"definition_sha256":"{:x}"}}"#,
            serde_json::Value::from(state.to_str().context("state path")?),
            Sha256::digest(&definition)
        );
        fs::write(login.join("login-owner.json"), receipt)?;
        Ok(name)
    }

    fn with<T>(&self, change: impl FnOnce(&mut Tasks) -> T) -> T {
        TASKS.with_borrow_mut(|tasks| change(tasks.as_mut().expect("stand-in scheduler")))
    }
}

fn element(definition: &str, name: &str) -> String {
    let inner = definition
        .split_once(&format!("<{name}>"))
        .and_then(|(_, rest)| rest.split_once(&format!("</{name}>")))
        .map_or("", |(inner, _)| inner);
    unescape_xml(inner)
}

fn unescape_xml(inner: &str) -> String {
    inner
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn section<'a>(definition: &'a str, name: &str) -> Option<&'a str> {
    definition
        .split_once(&format!("<{name}>"))
        .and_then(|(_, rest)| rest.split_once(&format!("</{name}>")))
        .map(|(inner, _)| inner)
}

fn task_identities(definition: &str) -> (Vec<String>, Vec<String>, usize) {
    let principal_sids = section(definition, "Principals")
        .map(|body| {
            let mut sids = Vec::new();
            let mut rest = body;
            while let Some((_, after_open)) = rest.split_once("<Principal") {
                let Some((_, after_gt)) = after_open.split_once('>') else {
                    break;
                };
                let Some((inner, tail)) = after_gt.split_once("</Principal>") else {
                    break;
                };
                sids.push(element(inner, "UserId"));
                rest = tail;
            }
            sids
        })
        .unwrap_or_default();
    let trigger_sids = section(definition, "Triggers")
        .map(|body| {
            let mut sids = Vec::new();
            let mut rest = body;
            while let Some((_, after_open)) = rest.split_once("<LogonTrigger") {
                let Some((_, after_gt)) = after_open.split_once('>') else {
                    break;
                };
                let Some((inner, tail)) = after_gt.split_once("</LogonTrigger>") else {
                    break;
                };
                sids.push(element(inner, "UserId"));
                rest = tail;
            }
            sids
        })
        .unwrap_or_default();
    let other_triggers = section(definition, "Triggers")
        .map(|body| {
            body.matches("<TimeTrigger").count()
                + body.matches("<BootTrigger").count()
                + body.matches("<CalendarTrigger").count()
                + body.matches("<IdleTrigger").count()
        })
        .unwrap_or(0);
    (principal_sids, trigger_sids, other_triggers)
}

/// The platform this thread's stand-in models, if it is not this one.
pub(super) fn platform() -> Option<Platform> {
    configuration().map(|_| Platform::Linux)
}

pub(super) fn configuration() -> Option<PathBuf> {
    TASKS.with_borrow(|tasks| tasks.as_ref()?.configuration.clone())
}

/// What the systemd bus reports for `linux::verify`: the loaded unit is the
/// one on disk, and it is the one this manager expects.
pub(super) fn verify_unit(service: &ServiceManager) -> Result<bool> {
    let loaded = TASKS
        .with_borrow(|tasks| {
            tasks
                .as_ref()
                .expect("stand-in systemd")
                .entries
                .get(&service.id)
                .cloned()
        })
        .context("the unit is not loaded")?;
    Ok(fs::read(&service.definition)? == loaded.as_bytes() && service.plan()?.definition == loaded)
}

/// The stand-in's answer, or `None` when the thread has no stand-in.
pub(super) fn reply(invocation: &Invocation) -> Option<Result<Output>> {
    if TASKS.with_borrow(Option::is_none) {
        return None;
    }
    let arguments: Vec<&str> = invocation
        .args
        .iter()
        .map(String::as_str)
        .filter(|argument| !matches!(*argument, "--user" | "--no-pager"))
        .collect();
    let verb = arguments.first().copied().unwrap_or_default();
    let changes = matches!(
        verb,
        "/Create" | "/Delete" | "enable" | "disable" | "daemon-reload"
    );
    let crash = TASKS.with_borrow_mut(|tasks| {
        let tasks = tasks.as_mut().expect("stand-in scheduler");
        let named = tasks
            .crash_before
            .take_if(|before| *before == verb)
            .is_some();
        let next = tasks.changes.len();
        let counted = changes
            && tasks
                .crash_before_change
                .take_if(|index| *index == next)
                .is_some();
        if changes && !named && !counted {
            tasks.changes.push(verb.to_owned());
        }
        named || counted
    });
    if crash {
        panic!("fixture stopped before {verb}");
    }
    Some(TASKS.with_borrow_mut(|tasks| {
        let tasks = tasks.as_mut().expect("stand-in scheduler");
        if tasks.refuse.take_if(|refused| *refused == verb).is_some() {
            return output(false, format!("fixture refused {verb}"));
        }
        match tasks.configuration.clone() {
            Some(configuration) => systemctl(
                tasks,
                &configuration.join("systemd").join("user"),
                &arguments,
            ),
            None => answer(tasks, invocation, &arguments),
        }
    }))
}

fn output(success: bool, text: String) -> Result<Output> {
    Ok(Output { success, text })
}

fn systemctl(tasks: &mut Tasks, units: &Path, arguments: &[&str]) -> Result<Output> {
    let id = arguments
        .get(1)
        .and_then(|unit| unit.strip_suffix(".service"))
        .unwrap_or_default();
    let file = units.join(format!("{id}.service"));
    match arguments {
        ["show", _, ..] => {
            let state = |found: bool, yes: &'static str, no: &'static str| {
                if found { yes } else { no }
            };
            let enabled = state(tasks.enabled.contains(id), "enabled", "disabled");
            output(
                true,
                format!(
                    "LoadState={}\nActiveState=inactive\nUnitFileState={}\n",
                    state(tasks.entries.contains_key(id), "loaded", "not-found"),
                    state(file.exists(), enabled, ""),
                ),
            )
        }
        ["daemon-reload"] => {
            tasks.entries.clear();
            if units.exists() {
                for entry in fs::read_dir(units)? {
                    let path = entry?.path();
                    if path.is_file()
                        && path.extension().and_then(|ext| ext.to_str()) == Some("service")
                        && let Some(id) = path.file_stem().and_then(|name| name.to_str())
                    {
                        tasks
                            .entries
                            .insert(id.to_owned(), fs::read_to_string(&path)?);
                    }
                }
            }
            output(true, String::new())
        }
        ["enable", _] => {
            let found = file.exists();
            if found {
                tasks.enabled.insert(id.to_owned());
            }
            output(found, String::new())
        }
        ["disable", _] => {
            let found = file.exists();
            tasks.enabled.remove(id);
            output(found, String::new())
        }
        other => bail!("the stand-in systemd does not implement {other:?}"),
    }
}

fn answer(tasks: &mut Tasks, invocation: &Invocation, arguments: &[&str]) -> Result<Output> {
    if invocation.env.get("AIRK_SERVICE_SCAN").map(String::as_str) == Some("1") {
        let entries: Vec<_> = tasks
            .entries
            .iter()
            .filter(|(id, _)| {
                id.strip_prefix("airk-service-").is_some_and(|rest| {
                    rest.len() == 32 && rest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                })
            })
            .map(|(id, definition)| {
                let (principal_sids, trigger_sids, other_triggers) = task_identities(definition);
                serde_json::json!({
                    "id": id,
                    "exec": [{
                        "path": element(definition, "Command"),
                        "arguments": element(definition, "Arguments"),
                    }],
                    "other_actions": 0,
                    "principal_sids": principal_sids,
                    "trigger_sids": trigger_sids,
                    "other_triggers": other_triggers,
                })
            })
            .collect();
        return output(true, serde_json::json!({ "entries": entries }).to_string());
    }
    if let Some(id) = invocation.env.get("AIRK_SERVICE_ID") {
        let Some(definition) = tasks.entries.get(id) else {
            let absent =
                serde_json::json!({"loaded": false, "running": false, "definition_matches": null});
            return output(true, absent.to_string());
        };
        let expected = invocation.input.as_deref().unwrap_or_default();
        let matches = (!expected.is_empty()).then(|| expected == definition.as_bytes());
        let (principal_sids, trigger_sids, other_triggers) = task_identities(definition);
        let report = serde_json::json!({
            "loaded": true,
            "running": false,
            "definition_matches": matches,
            "exec": [{
                "path": element(definition, "Command"),
                "arguments": element(definition, "Arguments"),
            }],
            "other_actions": 0,
            "principal_sids": principal_sids,
            "trigger_sids": trigger_sids,
            "other_triggers": other_triggers,
        });
        return output(true, report.to_string());
    }
    match arguments {
        ["/Create", "/TN", id, "/XML", path] => {
            if tasks.entries.contains_key(*id) {
                return output(false, format!("task {id} already exists"));
            }
            let bytes = fs::read(path)?;
            let units = bytes[2..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|unit| u16::from_le_bytes(*unit))
                .collect::<Vec<_>>();
            tasks
                .entries
                .insert((*id).to_owned(), String::from_utf16(&units)?);
            output(true, String::new())
        }
        ["/Delete", "/TN", id, "/F"] => {
            let removed = tasks.entries.remove(*id).is_some();
            output(removed, String::new())
        }
        other => bail!("the stand-in scheduler does not implement {other:?}"),
    }
}
