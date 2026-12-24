// SPDX-License-Identifier: Apache-2.0
//! Where agent configuration lives: project files (agentMigration.ts
//! `locations`) and user-level files (globalAgentInventory.ts
//! `globalConfigLocations`). Pure: the platform and environment are inputs.
//! Location never grants ownership; entries still need recognition.
use super::Agent;
use airk_core::agent_clients::setup::{Client, FileChosenBy};

/// Project-relative configuration files, in the TS `locations` order.
pub const PROJECT_FILES: [(Agent, &[&str]); 8] = [
    (Agent::Codex, &[".codex", "config.toml"]),
    (Agent::Claude, &[".mcp.json"]),
    (Agent::Copilot, &[".vscode", "mcp.json"]),
    (Agent::Gemini, &[".gemini", "settings.json"]),
    (Agent::Antigravity, &[".agents", "mcp_config.json"]),
    (Agent::Cursor, &[".cursor", "mcp.json"]),
    (Agent::Roo, &[".roo", "mcp.json"]),
    (Agent::Junie, &[".junie", "mcp", "mcp.json"]),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Macos,
    Linux,
}

impl Platform {
    pub fn host() -> Self {
        if cfg!(windows) {
            Platform::Windows
        } else if cfg!(target_os = "macos") {
            Platform::Macos
        } else {
            Platform::Linux
        }
    }

    fn separator(self) -> char {
        if self == Platform::Windows { '\\' } else { '/' }
    }

    fn absolute(self, value: &str) -> bool {
        let bytes = value.as_bytes();
        match self {
            Platform::Windows => {
                value.starts_with("\\\\")
                    || (bytes.len() >= 3
                        && bytes[0].is_ascii_alphabetic()
                        && bytes[1] == b':'
                        && matches!(bytes[2], b'\\' | b'/'))
            }
            _ => value.starts_with('/'),
        }
    }

    fn join(self, base: &str, parts: &[&str]) -> String {
        let separator = self.separator();
        let mut out = base.trim_end_matches(['/', '\\']).to_string();
        out.push(separator);
        out.push_str(&parts.join(&separator.to_string()));
        out
    }

    fn same(self, left: &str, right: &str) -> bool {
        if self == Platform::Windows {
            left.eq_ignore_ascii_case(right)
        } else {
            left == right
        }
    }
}

/// The environment the user-level locations depend on.
#[derive(Clone, Debug, Default)]
pub struct UserEnv {
    pub home: Option<String>,
    pub appdata: Option<String>,
    pub codex_home: Option<String>,
    pub claude_config_dir: Option<String>,
    pub copilot_home: Option<String>,
    pub xdg_config_home: Option<String>,
    pub vscode_portable: Option<String>,
}

impl UserEnv {
    /// The variables of this process, as the clients themselves read them.
    ///
    /// A test build takes locations only from the test: a private home, and
    /// other folders only inside it. Anything else, such as the `CODEX_HOME`
    /// of the person who runs the tests, makes the whole environment count as
    /// empty, so that the test finds no file.
    pub fn of_process() -> Self {
        let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        let env = Self {
            home: if cfg!(windows) {
                var("USERPROFILE").or_else(|| var("HOME"))
            } else {
                var("HOME")
            },
            appdata: var("APPDATA"),
            codex_home: var("CODEX_HOME"),
            claude_config_dir: var("CLAUDE_CONFIG_DIR"),
            copilot_home: var("COPILOT_HOME"),
            xdg_config_home: var("XDG_CONFIG_HOME"),
            vscode_portable: var("VSCODE_PORTABLE"),
        };
        #[cfg(any(test, feature = "test-support"))]
        if !airk_process::user_folders::home().is_ok_and(|account| env.is_private(&account)) {
            return Self::default();
        }
        env
    }

    /// Whether every folder is inside one home that is not the one of the
    /// account, nor above it.
    #[cfg(any(test, feature = "test-support"))]
    fn is_private(&self, account: &std::path::Path) -> bool {
        use std::path::Path;
        let Self {
            home: Some(home),
            appdata,
            codex_home,
            claude_config_dir,
            copilot_home,
            xdg_config_home,
            vscode_portable,
        } = self
        else {
            return false;
        };
        // Windows compares the names of folders without their case.
        let plain = |path: &Path| {
            let text = path.to_string_lossy();
            std::path::PathBuf::from(if cfg!(windows) {
                let text = text.replace('/', "\\").to_lowercase();
                if let Some(unc) = text.strip_prefix(r"\\?\unc\") {
                    format!(r"\\{unc}")
                } else {
                    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
                }
            } else {
                text.into_owned()
            })
        };
        let home = plain(Path::new(home));
        home.is_absolute()
            && !home
                .components()
                .any(|part| part == std::path::Component::ParentDir)
            && !plain(account).starts_with(&home)
            && [
                appdata,
                codex_home,
                claude_config_dir,
                copilot_home,
                xdg_config_home,
                vscode_portable,
            ]
            .into_iter()
            .flatten()
            .all(|folder| {
                let folder = plain(Path::new(folder));
                folder.starts_with(&home)
                    && !folder
                        .components()
                        .any(|part| part == std::path::Component::ParentDir)
            })
    }
}

/// The user-level file that this client reads, and what chose it. When a
/// variable moves the client's folder, the client reads only that one.
pub fn user_file(
    platform: Platform,
    env: &UserEnv,
    client: Client,
) -> Result<(String, FileChosenBy), String> {
    let mut problems = Vec::new();
    let mut folder = |value: &Option<String>, label: &str| -> Result<Option<String>, String> {
        let found = checked(platform, value, label, &mut problems);
        match problems.pop() {
            Some(problem) => Err(problem),
            None => Ok(found),
        }
    };
    let home = folder(&env.home, "user_home")?.ok_or("invalid_user_home")?;
    let moved = |variable: Option<String>, chosen_by, own: &[&str], file: &str| match variable {
        Some(folder) => (platform.join(&folder, &[file]), chosen_by),
        None => {
            let parts: Vec<&str> = own.iter().copied().chain([file]).collect();
            (platform.join(&home, &parts), FileChosenBy::Default)
        }
    };
    let below = |parts: &[&str]| (platform.join(&home, parts), FileChosenBy::Default);
    Ok(match client {
        Client::Codex => moved(
            folder(&env.codex_home, "codex_home")?,
            FileChosenBy::CodexHome,
            &[".codex"],
            "config.toml",
        ),
        Client::Claude => moved(
            folder(&env.claude_config_dir, "claude_config_dir")?,
            FileChosenBy::ClaudeConfigDir,
            &[],
            ".claude.json",
        ),
        Client::Copilot => moved(
            folder(&env.copilot_home, "copilot_home")?,
            FileChosenBy::CopilotHome,
            &[".copilot"],
            "mcp-config.json",
        ),
        Client::Grok => below(&[".grok", "config.toml"]),
        Client::Antigravity => below(&[".gemini", "config", "mcp_config.json"]),
        Client::Vscode => match folder(&env.vscode_portable, "vscode_portable")? {
            Some(portable) => (
                platform.join(&portable, &["user-data", "User", "mcp.json"]),
                FileChosenBy::VscodePortable,
            ),
            None => {
                let base = code_base(platform, env, &home, &mut Vec::new());
                (
                    platform.join(&base, &["Code", "User", "mcp.json"]),
                    FileChosenBy::Default,
                )
            }
        },
    })
}

/// The folder that holds VS Code's own folders.
fn code_base(platform: Platform, env: &UserEnv, home: &str, blockers: &mut Vec<String>) -> String {
    match platform {
        Platform::Windows => checked(platform, &env.appdata, "appdata", blockers)
            .unwrap_or_else(|| platform.join(home, &["AppData", "Roaming"])),
        Platform::Macos => platform.join(home, &["Library", "Application Support"]),
        Platform::Linux => checked(platform, &env.xdg_config_home, "xdg_config_home", blockers)
            .unwrap_or_else(|| platform.join(home, &[".config"])),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UserLocations {
    pub files: Vec<(Agent, String)>,
    /// VS Code `User` folders, whose `profiles` may add files.
    pub vscode_roots: Vec<String>,
    pub blockers: Vec<String>,
}

impl UserLocations {
    fn add(&mut self, platform: Platform, agent: Agent, file: String) {
        if !self
            .files
            .iter()
            .any(|(known, path)| *known == agent && platform.same(path, &file))
        {
            self.files.push((agent, file));
        }
    }
}

fn checked(
    platform: Platform,
    value: &Option<String>,
    label: &str,
    blockers: &mut Vec<String>,
) -> Option<String> {
    let value = value.as_deref()?;
    if value.is_empty()
        || value.len() > 4096
        || value.chars().any(char::is_control)
        || !platform.absolute(value)
    {
        blockers.push(format!("invalid_{label}"));
        return None;
    }
    Some(value.to_string())
}

/// The user-level files of every client that AIRK can connect, moved ones included.
pub fn user_locations(platform: Platform, env: &UserEnv) -> UserLocations {
    let mut out = UserLocations::default();
    let Some(home) = checked(platform, &env.home, "user_home", &mut out.blockers) else {
        return out;
    };
    out.add(
        platform,
        Agent::Codex,
        platform.join(&home, &[".codex", "config.toml"]),
    );
    if let Some(codex) = checked(platform, &env.codex_home, "codex_home", &mut out.blockers) {
        out.add(
            platform,
            Agent::Codex,
            platform.join(&codex, &["config.toml"]),
        );
    }
    out.add(
        platform,
        Agent::Claude,
        platform.join(&home, &[".claude.json"]),
    );
    if let Some(claude) = checked(
        platform,
        &env.claude_config_dir,
        "claude_config_dir",
        &mut out.blockers,
    ) {
        out.add(
            platform,
            Agent::Claude,
            platform.join(&claude, &[".claude.json"]),
        );
    }
    let copilot = checked(
        platform,
        &env.copilot_home,
        "copilot_home",
        &mut out.blockers,
    )
    .unwrap_or_else(|| platform.join(&home, &[".copilot"]));
    for (agent, file) in [
        (
            Agent::CopilotCli,
            platform.join(&copilot, &["mcp-config.json"]),
        ),
        (Agent::Grok, platform.join(&home, &[".grok", "config.toml"])),
        (
            Agent::Antigravity,
            platform.join(&home, &[".gemini", "config", "mcp_config.json"]),
        ),
    ] {
        out.add(platform, agent, file);
    }
    let base = code_base(platform, env, &home, &mut out.blockers);
    let mut roots: Vec<String> = ["Code", "Code - Insiders"]
        .into_iter()
        .map(|product| platform.join(&base, &[product, "User"]))
        .collect();
    if let Some(portable) = checked(
        platform,
        &env.vscode_portable,
        "vscode_portable",
        &mut out.blockers,
    ) {
        roots.push(platform.join(&portable, &["user-data", "User"]));
    }
    for root in roots {
        if !out.vscode_roots.contains(&root) {
            out.add(
                platform,
                Agent::Copilot,
                platform.join(&root, &["mcp.json"]),
            );
            out.vscode_roots.push(root);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fails closed: one folder of the account makes all of them unusable.
    #[test]
    fn a_test_build_takes_locations_only_from_the_test() {
        let root = std::env::temp_dir();
        let account = root.join("account");
        let text = |parts: &[&str]| {
            let path = parts
                .iter()
                .fold(root.clone(), |path, part| path.join(part));
            Some(path.to_str().unwrap().to_owned())
        };
        let private = UserEnv {
            home: text(&["private"]),
            codex_home: text(&["private", "codex"]),
            ..UserEnv::default()
        };
        assert!(private.is_private(&account));
        let parent_hop = UserEnv {
            home: Some(account.join("child").join("..").display().to_string()),
            ..UserEnv::default()
        };
        assert!(!parent_hop.is_private(&account));
        #[cfg(windows)]
        for alternate in [
            format!(r"\\?\{}", account.display()),
            account.display().to_string().replace('\\', "/"),
        ] {
            let alternate = UserEnv {
                home: Some(alternate),
                ..UserEnv::default()
            };
            assert!(!alternate.is_private(&account), "{alternate:?}");
        }
        type Leak = fn(&mut UserEnv, Option<String>);
        let leaks: [Leak; 6] = [
            |env, folder| env.appdata = folder,
            |env, folder| env.codex_home = folder,
            |env, folder| env.claude_config_dir = folder,
            |env, folder| env.copilot_home = folder,
            |env, folder| env.xdg_config_home = folder,
            |env, folder| env.vscode_portable = folder,
        ];
        for leak in leaks {
            // The account can keep its settings on another place than its home.
            for folder in [
                text(&["redirected"]),
                text(&["account", ".codex"]),
                text(&["private", "..", "account"]),
                Some("relative".into()),
            ] {
                let mut env = private.clone();
                leak(&mut env, folder);
                assert!(!env.is_private(&account), "{env:?}");
            }
        }
        for home in [None, text(&["account"]), text(&[]), Some("relative".into())] {
            let env = UserEnv {
                home,
                ..UserEnv::default()
            };
            assert!(!env.is_private(&account), "{env:?}");
        }
    }
}
