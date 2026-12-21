// SPDX-License-Identifier: Apache-2.0
//! Personal profile skill operations. All public inputs select a catalog entry.
mod catalog;
mod journal;
mod lifecycle;
use airk_core::{
    agent_assist::settings::workbench_permissions::AgentCli,
    workbench_skills::{AgentSkillInventory, SkillChange, SkillRow, SkillStatus},
};
use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub(crate) struct Profiles {
    home: PathBuf,
    claude_config: Option<PathBuf>,
    copilot_home: Option<PathBuf>,
}

impl Profiles {
    #[cfg(test)]
    pub(crate) fn isolated(home: PathBuf) -> Self {
        Self {
            home,
            claude_config: None,
            copilot_home: None,
        }
    }

    pub(crate) fn current() -> Result<Self> {
        Ok(Self {
            home: airk_process::user_folders::home()?,
            claude_config: std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from),
            copilot_home: std::env::var_os("COPILOT_HOME").map(PathBuf::from),
        })
    }

    fn target(&self, agent: AgentCli) -> Result<PathBuf> {
        let target = match agent {
            AgentCli::Claude => self
                .claude_config
                .clone()
                .unwrap_or_else(|| self.home.join(".claude"))
                .join("skills"),
            AgentCli::Codex => self.home.join(".agents/skills"),
            AgentCli::Copilot => self
                .copilot_home
                .clone()
                .unwrap_or_else(|| self.home.join(".copilot"))
                .join("skills"),
            AgentCli::Grok => self.home.join(".grok/skills"),
            AgentCli::Agy => self.home.join(".gemini/antigravity-cli/skills"),
            AgentCli::Gemini => self.home.join(".gemini/skills"),
        };
        ensure!(
            target.is_absolute()
                && !target
                    .components()
                    .any(|part| matches!(part, std::path::Component::ParentDir)),
            "Skill home must be an absolute path without parent traversal"
        );
        Ok(target)
    }
}

fn readers(profiles: &Profiles, agent: AgentCli, target: &Path) -> Vec<AgentCli> {
    use AgentCli::{Agy, Claude, Codex, Copilot, Gemini, Grok};
    let same = |candidate: &Path| {
        #[cfg(windows)]
        {
            target
                .as_os_str()
                .eq_ignore_ascii_case(candidate.as_os_str())
        }
        #[cfg(not(windows))]
        {
            target == candidate
        }
    };
    let mut result = vec![agent];
    for other in [Claude, Codex, Copilot, Grok, Gemini, Agy] {
        let primary = profiles.target(other).is_ok_and(|path| same(&path));
        let shared = matches!(other, Codex | Copilot | Grok | Gemini)
            && same(&profiles.home.join(".agents/skills"));
        let compatible = (other == Grok && same(&profiles.home.join(".claude/skills")))
            || (other == Agy && same(&profiles.home.join(".gemini/skills")));
        if other != agent && (primary || shared || compatible) {
            result.push(other);
        }
    }
    result
}

pub(crate) fn inventory(
    profiles: &Profiles,
    state: &Path,
    agent: AgentCli,
    executable: fn(&str) -> Option<PathBuf>,
) -> Result<AgentSkillInventory> {
    let home = profiles.target(agent)?;
    let (_, catalog) = catalog::catalog();
    let mut skills = Vec::with_capacity(catalog.len());
    for activity in catalog {
        skills.push(
            lifecycle::inspect(state, &home, &activity).unwrap_or_else(|error| SkillRow {
                skill: activity.id,
                activity: activity.name,
                topic: activity.topic,
                release: catalog::RELEASE.into(),
                installed_release: None,
                status: SkillStatus::Unavailable,
                revision: String::new(),
                actions: vec![],
                detail: Some(error.to_string()),
            }),
        );
    }
    Ok(AgentSkillInventory {
        agent,
        executable: executable(agent.id()).and_then(|p| p.into_os_string().into_string().ok()),
        home: home.to_str().context("Skill home is not UTF-8")?.into(),
        readers: readers(profiles, agent, &home),
        skills,
    })
}

pub(crate) fn failure(error: anyhow::Error) -> airk_core::workbench_skills::SkillFailure {
    error
        .downcast_ref::<airk_core::workbench_skills::SkillFailure>()
        .cloned()
        .unwrap_or_else(|| {
            airk_core::workbench_skills::SkillFailure::refused(
                "workbench_skill_unavailable",
                format!("{error:#}"),
            )
        })
}

pub(crate) fn error_line(
    error: airk_core::workbench_skills::SkillFailure,
) -> crate::contract::ErrorLine {
    let mut line = crate::registration::failed(&error.to_string());
    line.code.clone_from(&error.code);
    line.native = Some(serde_json::json!(error));
    line
}

pub(crate) fn apply(
    profiles: &Profiles,
    state: &Path,
    change: &SkillChange,
    executable: fn(&str) -> Option<PathBuf>,
) -> Result<AgentSkillInventory> {
    let (_, catalog) = catalog::catalog();
    let work = catalog
        .iter()
        .find(|row| row.id == change.skill)
        .context("Unknown AIRK skill")?;
    let home = profiles.target(change.agent)?;
    lifecycle::apply(state, &home, work, change)?;
    inventory(profiles, state, change.agent, executable)
}

/// The skills of every agent, or of `agent`, with where each is installed.
fn list_in(
    profiles: &Profiles,
    state: &Path,
    agent: Option<AgentCli>,
    executable: fn(&str) -> Option<PathBuf>,
) -> Result<serde_json::Value> {
    let selected = match &agent {
        Some(agent) => std::slice::from_ref(agent),
        None => AgentCli::ALL.as_slice(),
    };
    let rows: Result<Vec<_>> = selected
        .iter()
        .map(|id| inventory(profiles, state, *id, executable))
        .collect();
    Ok(serde_json::to_value(rows?)?)
}

/// `airk skills list`: every agent of this user. Changes nothing.
pub(crate) fn list(
    state: &Path,
    executable: fn(&str) -> Option<PathBuf>,
) -> Result<serde_json::Value> {
    list_in(&Profiles::current()?, state, None, executable)
}

#[derive(clap::Args)]
pub(crate) struct Command {
    #[arg(value_enum, default_value = "list")]
    action: Action,
    /// Select a personal skill home. List without this option inspects all six.
    #[arg(long)]
    agent: Option<AgentCli>,
    /// Stable AIRK skill ID returned by list.
    #[arg(long)]
    skill: Option<String>,
    /// Match the exact location and ownership reviewed by list.
    #[arg(long)]
    expected_revision: Option<String>,
}

#[derive(clap::ValueEnum, Clone, Copy)]
enum Action {
    List,
    Install,
    Update,
    Remove,
    Restore,
}

impl Command {
    pub fn run(
        &self,
        state: &Path,
        executable: fn(&str) -> Option<PathBuf>,
    ) -> Result<serde_json::Value> {
        self.run_in(&Profiles::current()?, state, executable)
    }

    pub(crate) fn run_in(
        &self,
        profiles: &Profiles,
        state: &Path,
        executable: fn(&str) -> Option<PathBuf>,
    ) -> Result<serde_json::Value> {
        use airk_core::workbench_skills::SkillAction;
        let action = match self.action {
            Action::List => {
                ensure!(
                    self.skill.is_none() && self.expected_revision.is_none(),
                    "List takes only an optional --agent"
                );
                return list_in(profiles, state, self.agent, executable);
            }
            Action::Install => SkillAction::Install,
            Action::Update => SkillAction::Update,
            Action::Remove => SkillAction::Remove,
            Action::Restore => SkillAction::Restore,
        };
        let change = SkillChange {
            agent: self.agent.context("Select --agent")?,
            skill: self.skill.clone().context("Select --skill")?,
            expected_revision: self
                .expected_revision
                .clone()
                .context("Review skills list and supply --expected-revision")?,
            action,
        };
        Ok(serde_json::to_value(apply(
            profiles, state, &change, executable,
        )?)?)
    }
}

#[cfg(test)]
mod tests;
