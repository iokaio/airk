// SPDX-License-Identifier: Apache-2.0
//! Passive executable discovery shared by the Workbench picker and Admin.
use super::agent_catalog::{self, AgentCatalogRow, AgentPlatform};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    path::{Path, PathBuf},
};

const MAX_FOLDERS: usize = 64;
const MAX_SHIM_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchClientInstallation {
    pub adapter_id: String,
    pub executable: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkbenchClientInventory {
    pub clients: Vec<WorkbenchClientInstallation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog: Option<Vec<AgentCatalogRow>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub searched: Option<InventorySearch>,
}

/// Observe installation only. This does not invoke the executable or read its account.
pub fn installed(locate: impl Fn(&str) -> Option<PathBuf>) -> WorkbenchClientInventory {
    let clients = agent_catalog::discoverable()
        .map(|agent| agent.id.as_str())
        .filter_map(|adapter| {
            Some(WorkbenchClientInstallation {
                adapter_id: adapter.to_owned(),
                executable: locate(adapter)?.into_os_string().into_string().ok()?,
            })
        })
        .collect();
    WorkbenchClientInventory {
        clients,
        catalog: None,
        searched: None,
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InventorySearch {
    pub folders: Vec<String>,
    pub skipped: Vec<InventorySkip>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InventorySkip {
    pub folder: Option<String>,
    pub reason: SearchSkipReason,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SearchSkipReason {
    InvalidFolder,
    CurrentDirectory,
    NonLocalFolder,
    FolderLimit,
    LookupTimedOut,
    SavedUserPathUnavailable,
    ShellUnsupported,
    ShellNotTrusted,
    ShellTerminalPresent,
    ShellTimedOut,
    ShellFailed,
    ShellOutputNotUsable,
}

impl InventorySearch {
    pub fn skip(&mut self, folder: Option<String>, reason: SearchSkipReason) {
        let skip = InventorySkip { folder, reason };
        if (skip.folder.is_none()
            || self
                .skipped
                .iter()
                .filter(|item| item.folder.is_some())
                .count()
                < MAX_FOLDERS)
            && !self.skipped.contains(&skip)
        {
            self.skipped.push(skip);
        }
    }

    pub fn record(
        &mut self,
        folder: &Path,
        current: Option<&Path>,
        allowed: impl FnOnce(&Path) -> bool,
    ) -> bool {
        let Some(text) = folder.to_str().filter(|text| {
            folder.is_absolute()
                && text.len() <= 4096
                && !text.chars().any(char::is_control)
                && !folder
                    .components()
                    .any(|part| matches!(part, std::path::Component::ParentDir))
        }) else {
            self.skip(None, SearchSkipReason::InvalidFolder);
            return false;
        };
        if current == Some(folder) {
            self.skip(None, SearchSkipReason::CurrentDirectory);
            return false;
        }
        if !allowed(folder) {
            self.skip(Some(text.into()), SearchSkipReason::NonLocalFolder);
            return false;
        }
        if self.folders.iter().any(|prior| Path::new(prior) == folder) {
            return false;
        }
        if self.folders.len() == MAX_FOLDERS {
            self.skip(None, SearchSkipReason::FolderLimit);
            return false;
        }
        self.folders.push(text.into());
        true
    }
}

impl WorkbenchClientInventory {
    pub fn live(installed: Vec<WorkbenchClientInstallation>, searched: InventorySearch) -> Self {
        Self {
            clients: installed,
            catalog: Some(agent_catalog::rows(AgentPlatform::current())),
            searched: Some(searched),
        }
    }

    pub fn has_unfound_programs(&self) -> bool {
        self.clients.len() < agent_catalog::discoverable().count()
    }
}

/// Observe fixed catalog names by folder. Paths and resolution are supplied by
/// the platform owner, so fixtures can exercise the same scan without running agents.
pub fn scan_folders(
    clients: &mut Vec<WorkbenchClientInstallation>,
    searched: &mut InventorySearch,
    folders: impl IntoIterator<Item = PathBuf>,
    allowed: impl Fn(&Path) -> bool,
    locate: impl Fn(&Path, &str) -> Option<PathBuf>,
) {
    let current = std::env::current_dir()
        .ok()
        .and_then(|path| path.canonicalize().ok());
    for (index, folder) in folders.into_iter().enumerate() {
        if index == MAX_FOLDERS * 4 || searched.folders.len() == MAX_FOLDERS {
            searched.skip(None, SearchSkipReason::FolderLimit);
            break;
        }
        if !searched.record(&folder, current.as_deref(), &allowed) {
            continue;
        }
        if let Ok(canonical) = folder.canonicalize() {
            let reason = if current.as_ref() == Some(&canonical) {
                Some(SearchSkipReason::CurrentDirectory)
            } else if !allowed(&canonical) {
                Some(SearchSkipReason::NonLocalFolder)
            } else {
                None
            };
            if let Some(reason) = reason {
                let display = searched.folders.pop();
                searched.skip(display, reason);
                continue;
            }
        }
        for agent in agent_catalog::discoverable() {
            let id = agent.id.as_str();
            if clients.iter().any(|row| row.adapter_id == id) {
                continue;
            }
            if let Some(executable) = agent
                .executable_candidates
                .iter()
                .find_map(|name| locate(&folder, name))
                .and_then(|path| path.into_os_string().into_string().ok())
            {
                clients.push(WorkbenchClientInstallation {
                    adapter_id: id.into(),
                    executable,
                });
            }
        }
    }
    sort_installations(clients);
}

/// Keep the original catalog/picker order independent of the search path.
fn sort_installations(clients: &mut [WorkbenchClientInstallation]) {
    clients.sort_by_key(|row| {
        agent_catalog::AGENTS
            .iter()
            .position(|agent| agent.id.as_str() == row.adapter_id)
    });
}

/// Windows folder classes resolved by the caller using the native process token.
#[derive(Clone, Copy)]
pub enum ClientFolder {
    Profile,
    Local,
    Roaming,
}

pub fn windows_executable(
    adapter: &str,
    mut locate: impl FnMut(ClientFolder, &str) -> Option<PathBuf>,
) -> Option<PathBuf> {
    use ClientFolder::{Local, Profile, Roaming};
    let candidates: &[(ClientFolder, &str)] = match adapter {
        "claude" => &[
            (
                Roaming,
                "npm/node_modules/@anthropic-ai/claude-code/bin/claude.exe",
            ),
            (Profile, ".local/bin/claude.exe"),
            (Local, "Microsoft/WinGet/Links/claude.exe"),
        ],
        "copilot" => &[
            (
                Roaming,
                "npm/node_modules/@github/copilot/node_modules/@github/copilot-win32-x64/copilot.exe",
            ),
            (Local, "Microsoft/WinGet/Links/copilot.exe"),
        ],
        "codex" => &[
            (Local, "Programs/OpenAI/Codex/bin/codex.exe"),
            (
                Roaming,
                "npm/node_modules/@openai/codex/node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe",
            ),
            (
                Roaming,
                "npm/node_modules/@openai/codex/vendor/x86_64-pc-windows-msvc/bin/codex.exe",
            ),
            (Profile, ".codex/packages/standalone/current/bin/codex.exe"),
        ],
        "grok" => &[(Profile, ".grok/bin/grok.exe")],
        "agy" => &[(Local, "agy/bin/agy.exe")],
        _ => return None,
    };
    candidates
        .iter()
        .find_map(|&(folder, relative)| locate(folder, relative))
}

/// Retain the existing installer locations, then check the supplied path.
pub fn windows_executable_with_path(
    adapter: &str,
    user_path: &[PathBuf],
    locate: impl FnMut(ClientFolder, &str) -> Option<PathBuf>,
    locate_path: impl Fn(&Path, &str) -> Option<PathBuf>,
) -> Option<PathBuf> {
    if !agent_catalog::definition(adapter)
        .is_some_and(|agent| !agent.executable_candidates.is_empty())
    {
        return None;
    }
    let executable = format!("{adapter}.exe");
    let shim = format!("{adapter}.cmd");
    windows_executable(adapter, locate).or_else(|| {
        user_path
            .iter()
            .filter(|folder| folder.is_absolute())
            .take(MAX_FOLDERS)
            .find_map(|folder| {
                locate_path(folder, &executable).or_else(|| locate_path(folder, &shim))
            })
    })
}

/// Passive Unix defaults. The caller supplies the OS home and an already
/// configured npm prefix. Manager directories are read without invoking them.
pub fn unix_search_folders(home: Option<&Path>, npm_prefix: Option<PathBuf>) -> Vec<PathBuf> {
    fn version_bins(root: PathBuf, relative: &str) -> impl Iterator<Item = PathBuf> {
        let mut entries: Vec<_> = std::fs::read_dir(root)
            .into_iter()
            .flatten()
            .take(8)
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .map(|entry| entry.path())
            .collect();
        entries.sort_unstable();
        entries
            .into_iter()
            .rev()
            .map(move |entry| entry.join(relative))
    }

    let mut folders = Vec::new();
    if let Some(home) = home {
        folders.extend(
            [
                ".local/bin",
                ".grok/bin",
                ".codex/packages/standalone/current/bin",
                ".volta/bin",
                ".asdf/shims",
                ".local/share/mise/shims",
                ".local/share/pnpm",
                ".local/share/pnpm/bin",
                "Library/pnpm",
                "Library/pnpm/bin",
                ".bun/bin",
                ".conda/envs/gemini_env/bin",
                "miniconda3/envs/gemini_env/bin",
                "miniforge3/envs/gemini_env/bin",
                "anaconda3/envs/gemini_env/bin",
            ]
            .map(|relative| home.join(relative)),
        );
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|folder| folder.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"));
        let abs_env = |name| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
        };
        folders.extend(abs_env("PNPM_HOME"));
        folders.extend(abs_env("CONDA_PREFIX").map(|prefix| prefix.join("bin")));
        folders.extend(version_bins(
            abs_env("NVM_DIR")
                .unwrap_or_else(|| home.join(".nvm"))
                .join("versions/node"),
            "bin",
        ));
        let fnm = abs_env("FNM_DIR").unwrap_or_else(|| {
            [
                data.join("fnm"),
                home.join(".fnm"),
                home.join("Library/Application Support/fnm"),
            ]
            .into_iter()
            .find(|folder| folder.is_dir())
            .unwrap_or_else(|| data.join("fnm"))
        });
        folders.extend(version_bins(fnm.join("node-versions"), "installation/bin"));
        folders.extend(version_bins(
            abs_env("ASDF_DATA_DIR")
                .unwrap_or_else(|| home.join(".asdf"))
                .join("installs/nodejs"),
            "bin",
        ));
        let mise = abs_env("MISE_DATA_DIR").unwrap_or_else(|| data.join("mise"));
        folders.push(mise.join("shims"));
        folders.extend(version_bins(mise.join("installs/node"), "bin"));
    }
    folders.extend(npm_prefix.map(|prefix| prefix.join("bin")));
    folders.extend(
        [
            "/opt/homebrew/bin",
            "/home/linuxbrew/.linuxbrew/bin",
            "/opt/local/bin",
            "/usr/local/bin",
            "/usr/bin",
        ]
        .map(PathBuf::from),
    );
    folders
}

/// Keep stable ordering for distinct absolute search directories.
pub fn search_folders(folders: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let cwd = std::env::current_dir().ok();
    let mut seen = Vec::new();
    for folder in folders {
        if seen.len() == MAX_FOLDERS {
            break;
        }
        if folder.is_absolute() && Some(&folder) != cwd.as_ref() && !seen.contains(&folder) {
            seen.push(folder);
        }
    }
    seen
}

/// Resolve a fixed Windows candidate inside a trusted directory. The shim is
/// data only; a package target must remain inside the canonical npm prefix.
pub fn resolve_windows_candidate(
    adapter: &str,
    folder: &Path,
    name: &str,
    local: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    fn canonical_file(path: &Path) -> Option<PathBuf> {
        let resolved = path.canonicalize().ok()?;
        resolved.is_file().then_some(resolved)
    }
    if !local(folder) {
        return None;
    }
    let candidate = canonical_file(&folder.join(name))?;
    if !local(&candidate) {
        return None;
    }
    if name.ends_with(".exe") {
        return candidate
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            .then_some(candidate);
    }

    let prefix = folder.canonicalize().ok()?;
    if !candidate.starts_with(&prefix)
        || !candidate
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd"))
    {
        return None;
    }
    let mut data = Vec::new();
    std::fs::File::open(candidate)
        .ok()?
        .take(MAX_SHIM_BYTES as u64 + 1)
        .read_to_end(&mut data)
        .ok()?;
    let entry = npm_shim_target(adapter, std::str::from_utf8(&data).ok()?)?;
    let target = canonical_file(&prefix.join(entry))?;
    if !target.starts_with(prefix.join("node_modules")) || !local(&target) {
        return None;
    }

    // The Codex and Copilot npm script chooses a native binary. Prefer that
    // same local binary when present so the owner need not start a batch file.
    if target
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("js"))
    {
        let arch = if std::env::consts::ARCH == "aarch64" {
            "arm64"
        } else {
            "x64"
        };
        let relative = match adapter {
            "copilot" => format!(
                "node_modules/@github/copilot/node_modules/@github/copilot-win32-{arch}/copilot.exe"
            ),
            "codex" => {
                let target = if arch == "arm64" {
                    "aarch64-pc-windows-msvc"
                } else {
                    "x86_64-pc-windows-msvc"
                };
                format!(
                    "node_modules/@openai/codex/node_modules/@openai/codex-win32-{arch}/vendor/{target}/bin/codex.exe"
                )
            }
            _ => return Some(target),
        };
        return canonical_file(&prefix.join(relative))
            .filter(|binary| binary.starts_with(prefix.join("node_modules")) && local(binary))
            .or(Some(target));
    }
    Some(target)
}

/// Recognize the data entry in a bounded npm CMD launcher. The header, Node
/// setup and invocation must match a known cmd-shim template exactly.
pub fn npm_shim_target(adapter: &str, contents: &str) -> Option<PathBuf> {
    const HEADER: [&str; 8] = [
        "@ECHO off",
        "GOTO start",
        ":find_dp0",
        "SET dp0=%~dp0",
        "EXIT /b",
        ":start",
        "SETLOCAL",
        "CALL :find_dp0",
    ];
    const NODE_SETUP: [&str; 5] = [
        "",
        r#"IF EXIST "%dp0%\node.exe" ("#,
        r#"  SET "_prog=%dp0%\node.exe""#,
        ") ELSE (",
        r#"  SET "_prog=node""#,
    ];
    const NODE_LAUNCH: &str = "endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & ";
    if contents.len() > MAX_SHIM_BYTES || !contents.is_ascii() {
        return None;
    }
    let lines: Vec<_> = contents.lines().take(33).collect();
    if lines.len() > 32 {
        return None;
    }
    let (launch, setup) = lines.strip_prefix(&HEADER)?.split_last()?;
    let (target, suffix, extension) = if let Some(end) = setup.strip_prefix(&NODE_SETUP) {
        let invocation = launch.strip_prefix(NODE_LAUNCH)?;
        let invocation = match end {
            // cmd-shim v6.0.0 through v9.0.1 adjust PATHEXT in the ELSE branch.
            ["  SET PATHEXT=%PATHEXT:;.JS;=;%", ")", ""] => invocation,
            // cmd-shim v9.0.2 and main adjust PATHEXT on the launch line.
            [")", ""] => invocation.strip_prefix("set PATHEXT=%PATHEXT:;.JS;=;% & ")?,
            _ => return None,
        };
        (invocation.strip_prefix(r#""%_prog%"  "#)?, " %*", ".js")
    } else {
        if !setup.is_empty() {
            return None;
        }
        (*launch, "   %*", ".exe")
    };
    let (target, tail) = target.strip_prefix(r#""%dp0%\"#)?.split_once('"')?;
    if tail != suffix || !target.ends_with(extension) {
        return None;
    }
    let relative = target.replace('\\', "/");
    let entries: &[&str] = match adapter {
        "claude" => &[
            "node_modules/@anthropic-ai/claude-code/bin/claude.exe",
            "node_modules/@anthropic-ai/claude-code/cli.js",
        ],
        "copilot" => &[
            "node_modules/@github/copilot/npm-loader.js",
            "node_modules/@github/copilot/node_modules/@github/copilot-win32-x64/copilot.exe",
            "node_modules/@github/copilot/node_modules/@github/copilot-win32-arm64/copilot.exe",
        ],
        "codex" => &[
            "node_modules/@openai/codex/bin/codex.js",
            "node_modules/@openai/codex/node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe",
            "node_modules/@openai/codex/node_modules/@openai/codex-win32-arm64/vendor/aarch64-pc-windows-msvc/bin/codex.exe",
        ],
        "gemini" => &["node_modules/@google/gemini-cli/dist/index.js"],
        _ => return None,
    };
    entries
        .contains(&relative.as_str())
        .then(|| PathBuf::from(relative))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> &'static Path {
        Path::new(if cfg!(windows) {
            "C:/fixture"
        } else {
            "/fixture"
        })
    }

    #[test]
    fn installation_roster_preserves_all_supported_ids_in_order() {
        let observed = installed(|id| Some(PathBuf::from(format!("/fixture/{id}"))));
        assert_eq!(
            serde_json::to_value(observed).unwrap(),
            serde_json::json!({"clients": [
                {"adapter_id":"claude","executable":"/fixture/claude"},
                {"adapter_id":"copilot","executable":"/fixture/copilot"},
                {"adapter_id":"grok","executable":"/fixture/grok"},
                {"adapter_id":"agy","executable":"/fixture/agy"},
                {"adapter_id":"codex","executable":"/fixture/codex"},
                {"adapter_id":"gemini","executable":"/fixture/gemini"}
            ]})
        );
        assert!(installed(|_| None).clients.is_empty());
    }

    #[test]
    fn missing_inventory_row_retains_absolute_folders_and_skips() {
        let mut clients = Vec::new();
        let mut searched = InventorySearch::default();
        scan_folders(
            &mut clients,
            &mut searched,
            [
                PathBuf::from("."),
                fixture().join("path-one"),
                fixture().join("path-two"),
            ],
            |_| true,
            |folder, name| {
                (folder == fixture().join("path-two") && name == "codex")
                    .then(|| fixture().join("path-two/codex"))
            },
        );
        let result = WorkbenchClientInventory::live(clients, searched);
        assert_eq!(result.clients.len(), 1);
        assert_eq!(result.clients[0].adapter_id, "codex");
        assert!(result.has_unfound_programs());
        let searched = result.searched.unwrap();
        assert_eq!(
            searched.folders,
            [
                fixture().join("path-one").to_str().unwrap(),
                fixture().join("path-two").to_str().unwrap()
            ]
        );
        assert_eq!(
            searched.skipped,
            [InventorySkip {
                folder: None,
                reason: SearchSkipReason::InvalidFolder
            }]
        );
    }

    #[test]
    fn inventory_folder_limit_has_one_folderless_reason() {
        let mut clients = Vec::new();
        let mut searched = InventorySearch::default();
        for _ in 0..2 {
            scan_folders(
                &mut clients,
                &mut searched,
                (0..90).map(|index| fixture().join(format!("folder-{index}"))),
                |_| true,
                |_, _| None,
            );
        }
        assert_eq!(searched.folders.len(), 64);
        assert_eq!(
            searched.skipped,
            [InventorySkip {
                folder: None,
                reason: SearchSkipReason::FolderLimit
            }]
        );
    }

    #[test]
    fn windows_extra_nonlocal_folder_is_skipped_without_resolving_a_program() {
        let remote = fixture().join("mapped-network");
        let mut clients = Vec::new();
        let mut searched = InventorySearch::default();
        scan_folders(
            &mut clients,
            &mut searched,
            [remote.clone()],
            |_| false,
            |_, _| panic!("a nonlocal extra PATH folder was searched"),
        );
        assert!(clients.is_empty());
        assert!(searched.folders.is_empty());
        assert_eq!(
            searched.skipped,
            [InventorySkip {
                folder: Some(remote.to_str().unwrap().to_owned()),
                reason: SearchSkipReason::NonLocalFolder,
            }]
        );
    }

    #[test]
    fn windows_default_can_resolve_under_redirected_appdata() {
        let redirected = PathBuf::from(r"\\fixture-server\profiles\test\Roaming");
        let relative = "npm/node_modules/@anthropic-ai/claude-code/bin/claude.exe";
        let expected = redirected.join(relative);
        let path = windows_executable("claude", |folder, candidate| {
            (matches!(folder, ClientFolder::Roaming) && candidate == relative)
                .then(|| redirected.join(candidate))
        });
        assert_eq!(path, Some(expected));
    }

    #[test]
    fn windows_copilot_finds_default_winget_link() {
        // https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/install-copilot-cli
        // https://github.com/microsoft/winget-cli/blob/master/src/AppInstallerCommonCore/Runtime.cpp
        let target = fixture().join("local/Microsoft/WinGet/Packages/GitHub.Copilot/copilot.exe");
        assert_eq!(
            windows_executable("copilot", |folder, candidate| {
                (matches!(folder, ClientFolder::Local)
                    && candidate == "Microsoft/WinGet/Links/copilot.exe")
                    .then(|| target.clone())
            }),
            Some(target)
        );
    }

    #[test]
    fn windows_codex_uses_standard_install_before_the_standalone_pointer() {
        // https://github.com/openai/codex/blob/main/scripts/install/install.ps1
        let standard = "Programs/OpenAI/Codex/bin/codex.exe";
        let standalone = ".codex/packages/standalone/current/bin/codex.exe";
        assert_eq!(
            windows_executable("codex", |folder, relative| match (folder, relative) {
                (ClientFolder::Local, path) if path == standard => Some(PathBuf::from("standard")),
                (ClientFolder::Profile, path) if path == standalone =>
                    Some(PathBuf::from("standalone")),
                _ => None,
            }),
            Some(PathBuf::from("standard"))
        );
        assert_eq!(
            windows_executable("codex", |folder, relative| {
                (matches!(folder, ClientFolder::Profile) && relative == standalone)
                    .then(|| PathBuf::from("standalone"))
            }),
            Some(PathBuf::from("standalone"))
        );
    }

    #[test]
    fn windows_copilot_finds_absolute_user_path_executable() {
        let bin = fixture().join("bin");
        let path = bin.join("copilot.exe");
        assert_eq!(
            windows_executable_with_path(
                "copilot",
                &[PathBuf::from("relative"), bin.clone()],
                |_, _| None,
                |folder, name| {
                    assert!(folder.is_absolute());
                    (folder == bin && name == "copilot.exe").then(|| path.clone())
                }
            ),
            Some(path)
        );
    }

    #[test]
    fn windows_copilot_resolves_custom_npm_prefix_shim() {
        // https://docs.npmjs.com/cli/v11/configuring-npm/folders/
        let prefix = fixture().join("npm-prefix");
        let target = prefix.join("node_modules/@github/copilot/bin/copilot.exe");
        assert_eq!(
            windows_executable_with_path(
                "copilot",
                std::slice::from_ref(&prefix),
                |_, _| None,
                |folder, name| (folder == prefix && name == "copilot.cmd").then(|| target.clone())
            ),
            Some(target)
        );
    }

    #[test]
    fn npm_shim_resolves_only_the_expected_package_entry() {
        let setup = concat!(
            "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n",
            ":start\r\nSETLOCAL\r\nCALL :find_dp0\r\n\r\n",
            "IF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n",
            ") ELSE (\r\n  SET \"_prog=node\"\r\n",
        );
        let published = format!(
            "{setup}{}",
            concat!(
                // https://github.com/npm/cmd-shim/blob/v6.0.0/lib/index.js
                // https://github.com/npm/cmd-shim/blob/v7.0.0/lib/index.js
                // https://github.com/npm/cmd-shim/blob/v8.0.0/lib/index.js
                // https://github.com/npm/cmd-shim/blob/v9.0.0/lib/index.js
                // https://github.com/npm/cmd-shim/blob/v9.0.1/lib/index.js
                "  SET PATHEXT=%PATHEXT:;.JS;=;%\r\n)\r\n\r\n",
                "endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & ",
                "\"%_prog%\"  \"%dp0%\\node_modules\\@google\\gemini-cli\\dist\\index.js\" %*\r\n",
            )
        );
        let launch_pathext = format!(
            "{setup}{}",
            concat!(
                // https://github.com/npm/cmd-shim/blob/v9.0.2/lib/index.js
                // https://github.com/npm/cmd-shim/blob/main/lib/index.js
                ")\r\n\r\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & ",
                "set PATHEXT=%PATHEXT:;.JS;=;% & ",
                "\"%_prog%\"  \"%dp0%\\node_modules\\@google\\gemini-cli\\dist\\index.js\" %*\r\n",
            )
        );
        for (template, shim) in [
            ("earlier releases", published),
            ("v9.0.2 and main", launch_pathext),
        ] {
            assert_eq!(
                npm_shim_target("gemini", &shim),
                Some(PathBuf::from(
                    "node_modules/@google/gemini-cli/dist/index.js"
                )),
                "{template}"
            );
            assert!(npm_shim_target("codex", &shim).is_none());
            for changed in [
                shim.replace("dist\\index.js", "..\\outside.js"),
                shim.replace("CALL :find_dp0", "CALL :find_dp0\r\nECHO unexpected"),
                shim.replace("CALL :find_dp0", "CALL :find_dp0\r\n"),
                shim.replace(r#"  SET "_prog=node""#, r#" SET "_prog=node""#),
                shim.replace(r#""%_prog%"  "#, r#""%_prog%" "#),
                shim.replace("\" %*", "\"  %*"),
            ] {
                assert!(npm_shim_target("gemini", &changed).is_none(), "{template}");
            }
        }
    }

    #[test]
    fn npm_shim_resolves_a_direct_native_package_target() {
        // https://github.com/npm/cmd-shim/blob/v9.0.2/lib/index.js
        let shim = [
            "@ECHO off",
            "GOTO start",
            ":find_dp0",
            "SET dp0=%~dp0",
            "EXIT /b",
            ":start",
            "SETLOCAL",
            "CALL :find_dp0",
            r#""%dp0%\node_modules\@anthropic-ai\claude-code\bin\claude.exe"   %*"#,
            "",
        ]
        .join("\r\n");
        assert_eq!(
            npm_shim_target("claude", &shim),
            Some(PathBuf::from(
                "node_modules/@anthropic-ai/claude-code/bin/claude.exe"
            ))
        );
        assert!(npm_shim_target("claude", &shim.replace("claude.exe", "other.exe")).is_none());
        assert!(npm_shim_target("claude", &format!("{shim}{}", " ".repeat(16 * 1024))).is_none());
    }
}
