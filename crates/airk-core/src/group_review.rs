// SPDX-License-Identifier: Apache-2.0
//! Why a saved group needs review, as the catalog metadata carries it.
//!
//! This module names no folder, root or position, so the catalog types can
//! hold it. `group_rules` decides the reasons and builds the summary.
use crate::identity::Incarnation;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

pub const MAX_GROUP_RULES: usize = 128;

/// `rule_` and 32 lower-case hexadecimal characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RuleId(Incarnation);

impl schemars::JsonSchema for RuleId {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed("RuleId")
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({"type":"string","pattern":"^rule_[0-9a-f]{32}$"})
    }
}

impl RuleId {
    pub(crate) fn from_identity(value: Incarnation) -> Self {
        Self(value)
    }
}

impl fmt::Display for RuleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "rule_{}", self.0)
    }
}

impl TryFrom<String> for RuleId {
    type Error = anyhow::Error;
    fn try_from(value: String) -> Result<Self> {
        let suffix = value
            .strip_prefix("rule_")
            .ok_or_else(|| anyhow::anyhow!("invalid rule identity prefix"))?;
        Ok(Self(suffix.parse()?))
    }
}

impl From<RuleId> for String {
    fn from(value: RuleId) -> Self {
        value.to_string()
    }
}

/// A closed word that is stored, sent and shown in one spelling.
macro_rules! words {
    ($name:ident { $($(#[$note:meta])* $variant:ident = $word:literal),+ $(,)? }) => {
        #[derive(
            Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
            schemars::JsonSchema,
        )]
        pub enum $name {
            $($(#[$note])* #[serde(rename = $word)] $variant),+
        }
        impl $name {
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $word),+ }
            }
        }
        impl FromStr for $name {
            type Err = anyhow::Error;
            fn from_str(value: &str) -> Result<Self> {
                Ok(match value {
                    $($word => Self::$variant,)+
                    _ => anyhow::bail!("unknown {}", stringify!($name)),
                })
            }
        }
    };
}

pub(crate) use words;

words!(RuleReviewReason {
    /// The included directory was missing when checked.
    LocationMissing = "location_missing",
    /// The root is another directory, or its witness cannot be checked.
    RootReplaced = "root_replaced",
    /// The directory is no longer a detected repository.
    BoundaryLost = "boundary_lost",
    /// The boundary evidence does not settle the repository.
    BoundaryUncertain = "boundary_uncertain",
    /// The folder or the root left the library.
    FolderRemoved = "folder_removed",
});

/// Facts about the whole group, so that reading one member cannot hide a rule
/// of another member.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupSummary {
    pub rules: usize,
    pub repositories: usize,
    pub exclusions: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub review: Vec<RuleReview>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RuleReview {
    pub id: RuleId,
    pub review: RuleReviewReason,
}

impl GroupSummary {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.rules <= MAX_GROUP_RULES
                && self.repositories + self.exclusions <= self.rules
                && self.review.len() <= self.rules,
            "invalid group summary"
        );
        Ok(())
    }
}
