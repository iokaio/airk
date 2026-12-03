// SPDX-License-Identifier: Apache-2.0
//! Terminal projection of canonical ranked Search passages.
use airk_core::{
    Hit,
    combined_reads::{QualifiedOrigin, materialize_combined_read},
    workbench_packet::ExcerptLines,
};
use serde_json::Value;
use std::fmt::Write;

#[derive(Default)]
pub(super) struct SearchPage {
    pub query: String,
    pub cursor: Option<String>,
    pub passages: Vec<Passage>,
}

pub(super) struct Passage {
    pub origin: QualifiedOrigin,
    pub hit: Hit,
}

impl Passage {
    pub fn lines(&self) -> Option<ExcerptLines> {
        let first = u32::try_from(self.hit.citation.start_line).ok()?;
        let last = u32::try_from(self.hit.citation.end_line).ok()?;
        (!self.hit.truncated && first > 0 && last >= first).then_some(ExcerptLines { first, last })
    }
}

impl SearchPage {
    pub fn read(query: &str, body: &Value) -> Option<Self> {
        let materialized = materialize_combined_read(body).ok()?;
        let passages = materialized["ranking"]
            .as_array()?
            .iter()
            .filter_map(|row| {
                let pointer = row["result_pointer"].as_str()?;
                let member = hit_member(pointer)?;
                let origin: QualifiedOrigin = serde_json::from_value(row["origin"].clone()).ok()?;
                let selected = materialized.get("members")?.get(member)?;
                if selected["index_id"].as_str()? != origin.index_id.to_string()
                    || selected["outcome"] != "complete"
                    || selected["is_error"] == true
                {
                    return None;
                }
                let hit: Hit =
                    serde_json::from_value(materialized.pointer(pointer)?.clone()).ok()?;
                Some(Passage { origin, hit })
            })
            .collect();
        Some(Self {
            query: query.to_owned(),
            cursor: body["cursor"].as_str().map(str::to_owned),
            passages,
        })
    }

    pub fn passage(&self, number: &str) -> Option<&Passage> {
        number
            .parse::<usize>()
            .ok()?
            .checked_sub(1)
            .and_then(|offset| self.passages.get(offset))
    }

    pub fn summary(&self) -> String {
        let mut output = String::new();
        for (index, entry) in self.passages.iter().enumerate() {
            let _ = writeln!(
                output,
                "{}  {}:{}–{}  ·  {}  ·  {}{}",
                index + 1,
                entry.origin.source_relative_path,
                entry.hit.citation.start_line,
                entry.hit.citation.end_line,
                entry.origin.index_id,
                entry.origin.publication.token,
                if entry.hit.truncated {
                    " (excerpt truncated)"
                } else {
                    ""
                },
            );
        }
        if !self.passages.is_empty() {
            output.push_str(
                "\n/excerpt <number> opens a passage. /evidence add <number> attaches it.",
            );
        }
        if self.cursor.is_some() {
            output.push_str("\n/more continues this query using its native cursor.");
        }
        output
    }
}

fn hit_member(pointer: &str) -> Option<usize> {
    let (member, result) = pointer.strip_prefix("/members/")?.split_once("/result/")?;
    let hit = result
        .strip_prefix("hits/")
        .or_else(|| result.strip_prefix("structuredContent/hits/"))?;
    hit.parse::<usize>().ok()?;
    member.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ranked_member_hit_pointers_select_passages() {
        assert_eq!(hit_member("/members/0/result/hits/3"), Some(0));
        assert_eq!(
            hit_member("/members/12/result/structuredContent/hits/5"),
            Some(12)
        );
        assert_eq!(
            hit_member("/members/1/result/structuredContent/results/3"),
            None
        );
        assert_eq!(hit_member("/members/1/result/hits/0/text"), None);
        assert_eq!(hit_member("/ranking/0/origin"), None);
    }
}
