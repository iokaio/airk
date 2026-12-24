// SPDX-License-Identifier: Apache-2.0
//! How many calls each agent program made with each AIRK tool, for each
//! indexed folder (Decision 191). Only the signed-in owner reads it.
//!
//! A count knows the UTC day, the agent program from a closed list, the tool,
//! the folder's ID and two numbers. No question, path, argument, result or time
//! of day has a place in any of these types.
use crate::{index_catalog::IndexId, usage::ClientFamily};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
use std::{fmt, str::FromStr};

/// Counts end after this many days, today included.
pub const RETAINED_DAYS: u32 = 30;
/// The periods of a reply, in its order.
pub const PERIODS: [u32; 2] = [7, RETAINED_DAYS];
/// The most agents with a folder that one period lists. The totals of the
/// agents are outside this limit.
pub const MAX_FOLDER_ENTRIES: usize = 2_000;

/// One UTC calendar day, written `2026-12-21`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UtcDay(u32);

/// 9999-12-31, the last day with four digits for its year.
const LAST_DAY: u32 = 2_932_896;

impl UtcDay {
    pub fn from_unix_ms(unix_ms: u64) -> Self {
        Self::from_number(u32::try_from(unix_ms / 86_400_000).unwrap_or(LAST_DAY))
    }

    /// The day that is `number` days after 1970-01-01.
    pub fn from_number(number: u32) -> Self {
        Self(number.min(LAST_DAY))
    }

    pub const fn number(self) -> u32 {
        self.0
    }

    /// The first of `days` days that end with this one.
    pub const fn first_of(self, days: u32) -> Self {
        Self(self.0.saturating_sub(days.saturating_sub(1)))
    }

    pub fn next(self) -> Self {
        Self::from_number(self.0 + 1)
    }

    /// Year, month and day of the proleptic Gregorian calendar.
    fn date(self) -> (u32, u32, u32) {
        // Years that begin on 1 March, so that a leap day is the last of one.
        let days = self.0 + 719_468;
        let (era, day) = (days / 146_097, days % 146_097);
        let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
        let day = day - (365 * year + year / 4 - year / 100);
        let month = (5 * day + 2) / 153;
        let date = day - (153 * month + 2) / 5 + 1;
        let month = if month < 10 { month + 3 } else { month - 9 };
        (era * 400 + year + u32::from(month <= 2), month, date)
    }
}

impl fmt::Display for UtcDay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (year, month, day) = self.date();
        write!(f, "{year:04}-{month:02}-{day:02}")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct InvalidDay;
impl fmt::Display for InvalidDay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a day is written YYYY-MM-DD, from 1970-01-01")
    }
}
impl std::error::Error for InvalidDay {}

impl FromStr for UtcDay {
    type Err = InvalidDay;
    fn from_str(text: &str) -> Result<Self, InvalidDay> {
        let bytes = text.as_bytes();
        if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
            return Err(InvalidDay);
        }
        let part = |from: usize, to: usize| -> Result<u32, InvalidDay> {
            bytes[from..to].iter().try_fold(0, |number, byte| {
                byte.is_ascii_digit()
                    .then(|| number * 10 + u32::from(byte - b'0'))
                    .ok_or(InvalidDay)
            })
        };
        let (year, month, day) = (part(0, 4)?, part(5, 7)?, part(8, 10)?);
        if year < 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
            return Err(InvalidDay);
        }
        let (year, month) = if month > 2 {
            (year, month - 3)
        } else {
            (year - 1, month + 9)
        };
        let of_era = year % 400;
        let days = year / 400 * 146_097 + of_era * 365 + of_era / 4 - of_era / 100
            + (153 * month + 2) / 5
            + day
            - 1;
        let found = Self(days.checked_sub(719_468).ok_or(InvalidDay)?);
        // A date that no month has, such as 30 February, names another day.
        (found.to_string() == text)
            .then_some(found)
            .ok_or(InvalidDay)
    }
}

impl Serialize for UtcDay {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}
impl<'de> Deserialize<'de> for UtcDay {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(D::Error::custom)
    }
}
impl JsonSchema for UtcDay {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "UtcDay".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "string", "pattern": "^[0-9]{4}-[0-9]{2}-[0-9]{2}$"})
    }
}

/// The read takes no choice: both periods come from one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentUsageRequest {}

/// What the owner sees of the calls that agents made to AIRK.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentUsage {
    /// The first day that is covered, also when it had no call. A period that
    /// is longer than the covered days starts here.
    pub first_day: UtcDay,
    /// Today, when the counts were read.
    pub last_day: UtcDay,
    /// Why the counts can be too low. Null when nothing is missing.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schemars(schema_with = "nullable_loss")]
    pub incomplete: Option<UsageLoss>,
    /// The tools that agents have now, in the order of the catalog.
    pub tools: Vec<String>,
    /// One entry for each of [`PERIODS`].
    pub periods: Vec<UsagePeriod>,
}

/// Always present, also as null.
fn nullable_loss(generator: &mut SchemaGenerator) -> Schema {
    generator.subschema_for::<Option<UsageLoss>>()
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum UsageLoss {
    /// The last save failed, or counts were given up because saving kept failing.
    NotSaved,
    /// The file was damaged. AIRK set it aside and began a new one.
    FileReplaced,
    /// The file belongs to another version of AIRK. It stays as it is, and this
    /// version counts nothing.
    OtherVersion,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UsagePeriod {
    /// Its length in days, today included.
    pub days: u32,
    pub rows: Vec<UsageRow>,
    /// How many agents with a folder are missing from `rows`, because the reply
    /// is limited. Those with the fewest calls are left out.
    pub folders_left_out: u64,
}

/// The calls of one agent with one tool. Only rows with calls exist.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UsageRow {
    pub agent: ClientFamily,
    /// Also a tool that is no longer in `tools`. It belongs to the sum.
    pub tool: String,
    pub of: UsageOf,
    pub calls: u64,
    /// Those of `calls` that were refused.
    pub failed: u64,
}

/// What a row counts. A call to three folders is one call of the agent and one
/// call in each folder, so folder rows never add up to a total.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum UsageOf {
    /// All calls of the agent, each one once.
    Agent {},
    Folder {
        index_id: IndexId,
        /// The folder was removed and its index is still stored.
        removed: bool,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_is_the_utc_date_and_no_other_spelling_of_it() {
        for (unix_ms, day) in [
            (0, "1970-01-01"),
            (951_782_399_999, "2000-02-28"),
            (951_782_400_000, "2000-02-29"),
            (951_868_800_000, "2000-03-01"),
            (1_798_761_599_999, "2026-12-31"),
            (1_798_761_600_000, "2027-01-01"),
            (4_107_542_400_000, "2100-03-01"),
            (u64::MAX, "9999-12-31"),
        ] {
            let found = UtcDay::from_unix_ms(unix_ms);
            assert_eq!(found.to_string(), day);
            assert_eq!(day.parse(), Ok(found));
        }
        for wrong in [
            "2026-02-29",
            "2026-04-31",
            "2026-00-10",
            "2026-13-01",
            "2026-1-01",
            "1969-12-31",
            "2026-12-21T00",
            "+026-12-21",
            "2026/12/21",
            "",
        ] {
            assert_eq!(wrong.parse::<UtcDay>(), Err(InvalidDay), "{wrong}");
        }
        // Every day follows the one before, over leap years and centuries.
        let mut before = UtcDay(0).to_string();
        for number in 1..=80_000 {
            let day = UtcDay(number);
            assert!(before < day.to_string());
            assert_eq!(day.to_string().parse(), Ok(day));
            before = day.to_string();
        }
    }

    #[test]
    fn a_period_includes_today() {
        let today: UtcDay = "2026-12-21".parse().unwrap();
        assert_eq!(today.first_of(7).to_string(), "2026-12-15");
        assert_eq!(today.first_of(30).to_string(), "2026-11-22");
        assert_eq!(UtcDay(3).first_of(30), UtcDay(0));
    }

    #[test]
    fn the_reply_has_the_reviewed_form() {
        let folder = "idx_01010101010101010101010101010101";
        let text = format!(
            r#"{{"first_day":"2026-12-19","last_day":"2026-12-21","incomplete":null,"tools":["search"],"periods":[{{"days":7,"rows":[{{"agent":"codex","tool":"search","of":{{"kind":"agent"}},"calls":2,"failed":1}},{{"agent":"codex","tool":"search","of":{{"kind":"folder","index_id":"{folder}","removed":false}},"calls":1,"failed":1}}],"folders_left_out":0}}]}}"#
        );
        let reply: AgentUsage = serde_json::from_str(&text).unwrap();
        assert_eq!(serde_json::to_string(&reply).unwrap(), text);
        // A cause is said or null, and never forgotten.
        assert!(
            serde_json::from_str::<AgentUsage>(&text.replace(r#""incomplete":null,"#, "")).is_err()
        );
        // Nothing else has a place in it.
        assert!(
            serde_json::from_str::<AgentUsage>(
                &text.replace(r#""calls":2,"#, r#""calls":2,"query":"x","#)
            )
            .is_err()
        );
        assert!(serde_json::from_str::<AgentUsageRequest>(r#"{"index_id":"x"}"#).is_err());
    }
}
