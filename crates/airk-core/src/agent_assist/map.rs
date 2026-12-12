// SPDX-License-Identifier: Apache-2.0
//! The session map's shape (`airk.agent.map/1`) and its size rule
//! (`docs/history/campaigns/arbiter/back-to-rust.md` section 6.10, "Map size"; contract
//! `CONTRACT.md` decision A8). The kernel builds it (`airk-kernel/src/agent_assist/map.rs`).
use serde::{Deserialize, Serialize};

pub const MAP_SCHEMA: &str = "airk.agent.map/1";

/// Which parts a map carries: everything at session start; a smaller map for a sub-agent, by its kind.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum MapFocus {
    Full,
    /// For a sub-agent that explores: what the repository is and its components.
    Components,
    /// For a sub-agent that changes code: what the repository is and how to test.
    Testing,
}

impl MapFocus {
    /// The focus for a sub-agent type by the words of `map.subagent.exploreWords`.
    pub fn for_agent_type_with(agent_type: Option<&str>, explore: &[String]) -> Self {
        let kind = agent_type.map(str::to_ascii_lowercase).unwrap_or_default();
        if !kind.is_empty()
            && explore
                .iter()
                .any(|word| kind.contains(&word.to_ascii_lowercase()))
        {
            Self::Components
        } else {
            Self::Testing
        }
    }

    /// The focus for a sub-agent of a client-reported type.
    pub fn for_agent_type(agent_type: Option<&str>) -> Self {
        match agent_type.map(str::to_ascii_lowercase).as_deref() {
            Some(kind)
                if kind.contains("explor")
                    || kind.contains("search")
                    || kind.contains("plan")
                    || kind.contains("research") =>
            {
                Self::Components
            }
            _ => Self::Testing,
        }
    }
}

/// The token budget for an index of `files` indexed files (section 6.10, "Map size").
pub fn budget_tokens(files: usize) -> usize {
    match files {
        0..500 => 1_000,
        500..5_000 => 2_500,
        5_000..50_000 => 4_000,
        _ => 6_000,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionMap {
    pub schema: String,
    /// The publication the map describes.
    pub publication: String,
    pub focus: MapFocus,
    /// Indexed files counted for the size rule.
    pub files: usize,
    pub budget_tokens: usize,
    /// Bytes divided by four, rounded up: the measure the budget is held to.
    pub approximate_tokens: usize,
    /// Parts cut to fit, each said in the text as well.
    pub cuts: Vec<String>,
    pub text: String,
    /// The settings that produced the map (decision A14).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<super::hook::SettingsStamp>,
}
