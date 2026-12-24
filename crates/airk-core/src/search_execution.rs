// SPDX-License-Identifier: Apache-2.0
//! Per-search execution observations; publication coverage remains independent.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestedMode {
    Default,
    Lexical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServedMode {
    Lexical,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchExecution {
    pub version: u32,
    pub requested_mode: RequestedMode,
    pub served_mode: ServedMode,
}

impl SearchExecution {
    pub fn lexical(requested_mode: RequestedMode) -> Self {
        Self {
            version: 2,
            requested_mode,
            served_mode: ServedMode::Lexical,
        }
    }
}
