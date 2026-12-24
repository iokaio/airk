// SPDX-License-Identifier: Apache-2.0
//! The known personal skill folders, from one profile folder that the caller
//! passes in. This is the only place that names a client's folder.
use super::{locate::require_plain, plan::shown, refused};
use airk_core::personal_skills::{
    SkillClient, SkillFolder, SkillFolderSource, SkillPrecedence, SkillRefusal,
};
use std::path::PathBuf;

/// The account's profile folder and the variables by which a client moves its
/// own folder.
#[derive(Clone, Debug)]
pub struct Profile {
    pub(super) home: PathBuf,
    claude_config_dir: Option<PathBuf>,
    copilot_home: Option<PathBuf>,
    codex_home: Option<PathBuf>,
}

impl Profile {
    /// The profile of the account that runs this program, as the operating
    /// system names it. `HOME` and `USERPROFILE` do not decide.
    ///
    /// A test build cannot reach a real profile: this refuses there, so a
    /// test that forgot to pass a private profile fails. The disposable I4
    /// installation has a private profile of its own.
    pub fn of_account() -> Result<Self, SkillRefusal> {
        #[cfg(any(test, feature = "test-support"))]
        {
            #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
            if let Some(root) = airk_process::user_folders::i4_fixture_root() {
                return Ok(Self::private(root.join("profile")));
            }
            Err(refused(
                "skill_folder_unavailable",
                "A test build never opens the real profile. Pass a private profile.",
            ))
        }
        #[cfg(not(any(test, feature = "test-support")))]
        {
            let variable = |name| std::env::var_os(name).map(PathBuf::from);
            let home = airk_process::user_folders::home().map_err(|error| {
                refused(
                    "skill_folder_unavailable",
                    format!("Your profile folder cannot be found: {error:#}"),
                )
            })?;
            Ok(Self {
                home,
                claude_config_dir: variable("CLAUDE_CONFIG_DIR"),
                copilot_home: variable("COPILOT_HOME"),
                codex_home: variable("CODEX_HOME"),
            })
        }
    }

    /// A private profile with no client variable set.
    #[cfg(any(test, feature = "test-support"))]
    pub fn private(home: PathBuf) -> Self {
        Self {
            home,
            claude_config_dir: None,
            copilot_home: None,
            codex_home: None,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn with_claude_config_dir(mut self, folder: PathBuf) -> Self {
        self.claude_config_dir = Some(folder);
        self
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn with_copilot_home(mut self, folder: PathBuf) -> Self {
        self.copilot_home = Some(folder);
        self
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn with_codex_home(mut self, folder: PathBuf) -> Self {
        self.codex_home = Some(folder);
        self
    }

    fn shared(&self) -> PathBuf {
        self.home.join(".agents").join("skills")
    }

    /// The client's own folder and the variable that chose it.
    fn own(&self, client: SkillClient) -> (PathBuf, SkillFolderSource) {
        let below = |folder: &str| self.home.join(folder).join("skills");
        let moved = |variable: &Option<PathBuf>, folder: &str, source| match variable {
            Some(path) => (path.join("skills"), source),
            None => (below(folder), SkillFolderSource::Default),
        };
        match client {
            SkillClient::Codex => (self.shared(), SkillFolderSource::Default),
            SkillClient::Claude => moved(
                &self.claude_config_dir,
                ".claude",
                SkillFolderSource::ClaudeConfigDir,
            ),
            SkillClient::Copilot => moved(
                &self.copilot_home,
                ".copilot",
                SkillFolderSource::CopilotHome,
            ),
            SkillClient::Vscode => (below(".copilot"), SkillFolderSource::Default),
            SkillClient::Grok => (below(".grok"), SkillFolderSource::Default),
            SkillClient::Antigravity => (
                self.home.join(".gemini").join("config").join("skills"),
                SkillFolderSource::Default,
            ),
        }
    }

    /// The path of a known folder for instructions, and what chose it. Reads
    /// nothing, so the path can differ from the one that a review shows.
    pub fn named(&self, folder: SkillFolder) -> Result<(String, SkillFolderSource), SkillRefusal> {
        let (path, chosen_by) = self.folder(folder.client, folder.shared)?;
        require_plain(&path)?;
        Ok((shown(&path), chosen_by))
    }

    /// The folder of a request, and what chose it.
    pub(super) fn folder(
        &self,
        client: SkillClient,
        shared: bool,
    ) -> Result<(PathBuf, SkillFolderSource), SkillRefusal> {
        let (path, chosen_by) = if !shared {
            self.own(client)
        } else if client == SkillClient::Claude {
            return Err(refused(
                "skill_shared_unsupported",
                "Claude Code does not document the shared folder ~/.agents/skills. Leave out --shared.",
            ));
        } else {
            (self.shared(), SkillFolderSource::Default)
        };
        self.stay_private(&path);
        Ok((path, chosen_by))
    }

    /// Every folder that this client reads. For a folder that is not the
    /// chosen one: whether a copy in the chosen folder or the copy there wins.
    pub(super) fn read_by(&self, client: SkillClient) -> Vec<(PathBuf, SkillPrecedence)> {
        let below = |folder: &str| self.home.join(folder).join("skills");
        let unordered = |path| (path, SkillPrecedence::Unknown);
        let own = self.own(client).0;
        let folders = match client {
            SkillClient::Codex => vec![
                unordered(own),
                unordered(
                    self.codex_home
                        .clone()
                        .unwrap_or_else(|| self.home.join(".codex"))
                        .join("skills"),
                ),
            ],
            SkillClient::Claude => vec![unordered(own)],
            SkillClient::Vscode => vec![
                unordered(own),
                unordered(below(".claude")),
                unordered(self.shared()),
            ],
            SkillClient::Copilot => vec![unordered(own), unordered(self.shared())],
            SkillClient::Grok => vec![
                unordered(own),
                unordered(self.shared()),
                unordered(below(".claude")),
            ],
            SkillClient::Antigravity => vec![
                (own, SkillPrecedence::Other),
                (self.shared(), SkillPrecedence::This),
                unordered(below(".gemini")),
                unordered(
                    self.home
                        .join(".gemini")
                        .join("antigravity-cli")
                        .join("skills"),
                ),
            ],
        };
        for (path, _) in &folders {
            self.stay_private(path);
        }
        folders
    }

    /// A test fails when one of its paths would leave its private folder.
    fn stay_private(&self, path: &std::path::Path) {
        #[cfg(any(test, feature = "test-support"))]
        {
            // The guard is stricter than the operation, which keeps the case.
            let key = |path: &std::path::Path| path.display().to_string().to_lowercase();
            assert!(
                path.is_relative() || PathBuf::from(key(path)).starts_with(key(&self.home)),
                "a test profile resolved outside its private folder: {}",
                path.display()
            );
        }
        #[cfg(not(any(test, feature = "test-support")))]
        let _ = path;
    }
}
