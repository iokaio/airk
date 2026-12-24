// SPDX-License-Identifier: Apache-2.0
//! The skills of this release: names, guides and package files, built into the
//! program. See `skill_catalog/CONTRACT.md`.
//!
//! This module returns text. It opens no file, takes no path and knows no
//! client or install location.
use crate::identity::Sha256Digest;
use serde::{Deserialize, Serialize};
use std::{fmt, sync::OnceLock};

#[cfg(test)]
mod cases;
#[cfg(test)]
mod generator;
#[cfg(test)]
mod tests;

const DATA: &str = include_str!("skill_catalog/release/catalog.json");
const SCHEMA: &str = "airk.skills.catalog/1";

/// Serializes as the release version and the listing of every skill, without
/// guides or file contents.
#[derive(Debug, Serialize)]
pub struct SkillCatalog {
    pub release: &'static str,
    /// In display order. Its length is the count that every surface shows.
    pub skills: Vec<Skill>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Skill {
    /// The exact name to ask for, and the name of the package folder.
    pub name: String,
    pub title: String,
    /// The heading under which the skill is listed.
    pub group: String,
    pub recommended: bool,
    /// A few words for a list.
    pub summary: String,
    /// When to use the skill, as in the front matter of its `SKILL.md`.
    pub description: String,
    /// A request that the user can copy.
    pub example: String,
    pub requirements: SkillRequirements,
    /// The complete package, in path order.
    pub files: Vec<SkillFile>,
    /// The complete procedure as one Markdown text. It needs no other file.
    #[serde(skip_serializing)]
    pub guide: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillRequirements {
    /// What the user supplies.
    pub inputs: Vec<String>,
    /// The public read tools that the procedure names. A client without them
    /// can still follow it with material that the user supplies.
    pub tools: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillFile {
    /// Relative to the package folder, with `/` between components.
    pub path: String,
    pub bytes: usize,
    pub sha256: Sha256Digest,
    /// The exact file contents, with LF line endings on every platform.
    #[serde(skip_serializing)]
    pub text: String,
}

/// Why a requested name selects no skill. Neither reason repeats the input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillNameRefused {
    /// Not the form of a skill name, for example a path.
    Invalid,
    /// This release contains no skill with that name.
    Unknown,
}

impl SkillNameRefused {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Invalid => "skill_name_invalid",
            Self::Unknown => "skill_name_unknown",
        }
    }
}

impl fmt::Display for SkillNameRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Invalid => "a skill name has only lower-case letters, digits and hyphens",
            Self::Unknown => "this release has no skill with that name",
        })
    }
}

impl std::error::Error for SkillNameRefused {}

impl SkillCatalog {
    /// The skill with exactly this name. Nothing is trimmed, folded or guessed.
    pub fn skill(&self, name: &str) -> Result<&Skill, SkillNameRefused> {
        if !is_name(name) {
            return Err(SkillNameRefused::Invalid);
        }
        self.skills
            .iter()
            .find(|skill| skill.name == name)
            .ok_or(SkillNameRefused::Unknown)
    }
}

/// The skills of this release, parsed once.
pub fn catalog() -> &'static SkillCatalog {
    static CATALOG: OnceLock<SkillCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| SkillCatalog {
        release: env!("CARGO_PKG_VERSION"),
        skills: parse(DATA).expect("the built-in skill catalog is valid"),
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Release {
    schema: String,
    skills: Vec<Skill>,
}

fn parse(text: &str) -> anyhow::Result<Vec<Skill>> {
    let release: Release = serde_json::from_str(text)?;
    anyhow::ensure!(
        release.schema == SCHEMA,
        "unsupported skill catalog {}",
        release.schema
    );
    Ok(release.skills)
}

/// Whole-name syntax shared with the generated Management input guard.
pub const SKILL_NAME_PATTERN: &str = "^[a-z0-9](?:[a-z0-9-]{0,62}[a-z0-9])?$";

fn is_name(name: &str) -> bool {
    static PATTERN: OnceLock<regex::Regex> = OnceLock::new();
    PATTERN
        .get_or_init(|| regex::Regex::new(SKILL_NAME_PATTERN).expect("valid skill name pattern"))
        .is_match(name)
}
