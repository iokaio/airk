// SPDX-License-Identifier: Apache-2.0
//! Published search data shared by terminal layout and native console tests.

use super::search::SearchPage;
use airk_core::{
    evidence::RevisionEnvelope,
    identity::{Incarnation, RevisionToken, Sha256Digest},
};
use serde_json::{Value, json};

pub(super) const PROJECT: &str = "prj_11111111111111111111111111111111";
pub(super) const INDEX: &str = "idx_22222222222222222222222222222222";

pub(super) fn published_observation(changed_scope: bool, generation: u64) -> Value {
    let publication = RevisionEnvelope::new(
        "fixture".into(),
        RevisionToken {
            incarnation: Incarnation::from_bytes([7; 16]),
            generation,
            revision: Sha256Digest::from_bytes([generation as u8; 32]),
        },
    );
    let origin = json!({"index_id":INDEX, "source_root_id":"src_33333333333333333333333333333333",
        "project_ids":[PROJECT], "source_relative_path":"api/relationship.ts", "publication":publication});
    let hit = json!({"citation":{"path":"api/relationship.ts","content_hash":"cc".repeat(32),
        "start_line":1,"end_line":1,"location":{"Lines":{"start":1,"end":1}}},
        "text":"ledger.lookup('settlement')", "truncated":false});
    let admitted = if changed_scope { "ac" } else { "ab" }.repeat(32);
    let member = json!({"index_id":INDEX,"state":"published","publication":publication});
    json!({"schema":"airk.combined-read/1","selection":{"identity":"ad".repeat(32),"project_ids":[PROJECT],
        "index_ids":[INDEX],"member_availability":"report","selection":{"owner":"window",
        "catalog_revision":if changed_scope {2} else {1},"scope_identity":admitted}},
        "publication_vector":{"authority":"ad".repeat(32),"observed_from_unix_ms":1,"observed_to_unix_ms":2,
        "members":[member]},
        "members":[{"index_id":INDEX,"index_name":"Contracts","outcome":"complete","is_error":false,"result":{"hits":[hit]}}],
        "ranking":[{"index_id":INDEX,"origin":origin,"result_pointer":"/members/0/result/hits/0"}],
        "cursor":"fixture-continuation"})
}

pub(super) fn page() -> SearchPage {
    SearchPage::read("settlement date", &published_observation(false, 1)).unwrap()
}
