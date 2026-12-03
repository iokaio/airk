// SPDX-License-Identifier: Apache-2.0

use super::{Backend, Target, Vendor};
use crate::identity::Sha256Digest;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

pub const SEARCH_KEY: &str = "workbench.scoring.search";
pub const CONTEXT_KEY: &str = "workbench.scoring.screenContext";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Status,
    Provision {
        expected_revision: String,
        profile_sha256: Sha256Digest,
    },
    Import {
        expected_revision: String,
        profile_sha256: Sha256Digest,
        directory: String,
    },
    Cancel {
        expected_revision: String,
        profile_sha256: Sha256Digest,
    },
    Recover {
        expected_revision: String,
        profile_sha256: Sha256Digest,
    },
    Remove {
        expected_revision: String,
        profile_sha256: Sha256Digest,
    },
}

impl Request {
    pub fn owner_binding(&self) -> Option<(&str, Sha256Digest)> {
        match self {
            Self::Status => None,
            Self::Provision {
                expected_revision,
                profile_sha256,
            }
            | Self::Import {
                expected_revision,
                profile_sha256,
                ..
            }
            | Self::Cancel {
                expected_revision,
                profile_sha256,
            }
            | Self::Recover {
                expected_revision,
                profile_sha256,
            }
            | Self::Remove {
                expected_revision,
                profile_sha256,
            } => Some((expected_revision.as_str(), *profile_sha256)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "WorkbenchScoringAvailability")]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    Unavailable,
    Unverified,
    Qualified,
    QualifiedWithNotedGap,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "WorkbenchScoringRouteStatus")]
#[serde(deny_unknown_fields)]
pub struct RouteStatus {
    pub vendor: Vendor,
    pub backend: Backend,
    pub availability: Availability,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AcquisitionPhase {
    Absent,
    Running,
    Ready,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AcquisitionSource {
    HuggingFace,
    GithubRelease,
    Import,
    VerifiedCache,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AcquisitionFailure {
    Canceled,
    StaleSettings,
    SourceUnavailable,
    Integrity,
    ImportRefused,
    StoragePressure,
    CacheRefused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AcquisitionStatus {
    pub phase: AcquisitionPhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<AcquisitionSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<AcquisitionFailure>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "WorkbenchScoringStatus")]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub schema: String,
    pub configuration_revision: String,
    pub search_enabled: bool,
    pub screen_context_enabled: bool,
    #[schemars(required, schema_with = "nullable_target")]
    pub target: Option<Target>,
    pub routes: Vec<RouteStatus>,
    #[schemars(required, schema_with = "nullable_offer")]
    pub offer: Option<Sha256Digest>,
    pub ordinary_retrieval: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acquisition: Option<AcquisitionStatus>,
}

fn nullable_target(generator: &mut SchemaGenerator) -> Schema {
    generator.subschema_for::<Option<Target>>()
}

fn nullable_offer(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type": ["string", "null"], "pattern": "^[0-9a-f]{64}$"})
}
