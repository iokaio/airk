// SPDX-License-Identifier: Apache-2.0
//! Terminal projection of canonical ranked Search passages.
use airk_core::{
    Hit,
    combined_reads::{
        PublicationVector, QualifiedOrigin, SelectedScopeObservation, materialize_combined_read,
    },
    workbench_packet::ExcerptLines,
};
use serde_json::Value;
use std::fmt::Write;

pub(super) struct SearchBinding {
    pub scope: SelectedScopeObservation,
    publications: PublicationVector,
}

impl SearchBinding {
    pub fn read(body: &Value) -> Option<Self> {
        let scope: SelectedScopeObservation =
            serde_json::from_value(body.get("selection")?.clone()).ok()?;
        let publications: PublicationVector =
            serde_json::from_value(body.get("publication_vector")?.clone()).ok()?;
        publications.validate().ok()?;
        if !publications
            .members
            .iter()
            .map(|member| member.index_id)
            .eq(scope.index_ids.iter().copied())
        {
            return None;
        }
        Some(Self {
            scope,
            publications,
        })
    }

    pub fn verify(&self, current: &Self) -> Result<(), super::ErrorLine> {
        if self.scope != current.scope
            || self.publications.authority != current.publications.authority
        {
            return Err(super::owner_error(
                "workbench_scope_changed",
                "The search scope changed. Search again.",
            ));
        }
        if self.publications.members != current.publications.members {
            return Err(super::owner_error(
                "workbench_publication_changed",
                "An index publication changed. Search again.",
            ));
        }
        Ok(())
    }

    pub fn published(&self) -> (usize, usize) {
        (
            self.publications
                .members
                .iter()
                .filter(|m| m.publication.is_some())
                .count(),
            self.publications.members.len(),
        )
    }

    pub fn coverage(&self) -> String {
        let mut out = format!("{} selected indexes\n", self.publications.members.len());
        for member in &self.publications.members {
            if let Some(rev) = &member.publication {
                let _ = writeln!(out, "{} @ {:.8}", rev.collection, rev.revision.to_string());
            } else {
                let _ = writeln!(out, "{} · Publication unavailable", member.index_id);
            }
        }
        out
    }

    fn includes(&self, origin: &QualifiedOrigin) -> bool {
        origin.validate().is_ok()
            && origin
                .project_ids
                .iter()
                .all(|project| self.scope.project_ids.contains(project))
            && self.publications.members.iter().any(|member| {
                member.index_id == origin.index_id
                    && member.publication.as_ref() == Some(&origin.publication)
            })
    }
}

#[derive(Default)]
pub(super) struct SearchPage {
    pub binding: Option<SearchBinding>,
    pub query: String,
    pub coverage: String,
    pub partial: bool,
    pub truncated: bool,
    pub cursor: Option<String>,
    pub passages: Vec<Passage>,
}

pub(super) struct Passage {
    pub index_name: String,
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
    pub fn invalidate(&mut self) {
        let query = std::mem::take(&mut self.query);
        *self = Self {
            query,
            ..Self::default()
        };
    }

    pub fn read(query: &str, body: &Value) -> Option<Self> {
        let materialized = materialize_combined_read(body).ok()?;
        let binding = SearchBinding::read(&materialized)?;
        let passages = materialized["ranking"]
            .as_array()?
            .iter()
            .filter_map(|row| {
                hit_member(row["result_pointer"].as_str()?).map(|member| (row, member))
            })
            .map(|(row, member)| {
                let pointer = row["result_pointer"].as_str()?;
                let origin: QualifiedOrigin = serde_json::from_value(row["origin"].clone()).ok()?;
                let selected = materialized.get("members")?.get(member)?;
                if !binding.includes(&origin)
                    || selected["index_id"].as_str()? != origin.index_id.to_string()
                    || selected["outcome"] != "complete"
                    || selected["is_error"] == true
                {
                    return None;
                }
                let hit: Hit =
                    serde_json::from_value(materialized.pointer(pointer)?.clone()).ok()?;
                let index_name = selected["index_name"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| origin.index_id.to_string());
                Some(Passage {
                    index_name,
                    origin,
                    hit,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let mut coverage = String::new();
        if body["partial"] == true {
            coverage.push_str("Partial coverage\n");
        }
        if body["truncated"] == true {
            coverage.push_str("Results truncated\n");
        }
        for member in materialized["members"].as_array()? {
            let name = member["index_name"]
                .as_str()
                .or_else(|| member["index_id"].as_str())?;
            let outcome = member["outcome"].as_str().unwrap_or("unknown");
            let error = &member["result"]["structuredContent"]["error"]["code"];
            let state = if member["is_error"] == true {
                "unavailable"
            } else {
                outcome
            };
            let _ = writeln!(
                coverage,
                "{name} · {state} {}",
                error.as_str().unwrap_or_default()
            );
        }
        if let Some(reason) = body["continuation_unavailable"].as_str() {
            let _ = writeln!(coverage, "Continuation unavailable: {reason}");
        }
        Some(Self {
            coverage,
            partial: body["partial"] == true
                || materialized["members"]
                    .as_array()?
                    .iter()
                    .any(|m| m["is_error"] == true || m["outcome"] != "complete"),
            truncated: body["truncated"] == true,
            binding: Some(binding),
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
        if self.passages.is_empty() {
            output.push_str("No selectable passages were returned.");
        } else {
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
