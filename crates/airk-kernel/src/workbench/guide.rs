// SPDX-License-Identifier: Apache-2.0
//! Runnable Workflow guide templates for the bounded native Parse executor.

use super::{Recipe, Step, binding, step, string};
use anyhow::{Result, ensure};
use serde_json::json;

pub(super) const TIER: &str = "workflow_guide";

pub(super) fn is_guide(id: &str) -> bool {
    matches!(id, "airk.core/bug" | "airk.core/api" | "airk.core/explain")
}

pub(super) fn recipe(recipe: &Recipe) -> Result<Option<Vec<Step>>> {
    if !is_guide(&recipe.id) {
        return Ok(None);
    }
    let mut steps = vec![step("status", "status", json!({}))];
    let fields: &[&str] = match recipe.id.as_str() {
        "airk.core/bug" => {
            let query = parameter(recipe, "query")?;
            let symbol = parameter(recipe, "symbol")?;
            steps.extend([
                step("search", "search", json!({"query": query, "limit": 20})),
                step("symbols", "symbols", json!({"name": symbol, "limit": 20})),
                step(
                    "references",
                    "references",
                    json!({"name": symbol, "limit": 30}),
                ),
                excerpt("references"),
            ]);
            &["query", "symbol"]
        }
        "airk.core/api" => {
            let query = parameter(recipe, "query")?;
            let symbol = parameter(recipe, "symbol")?;
            steps.extend([
                step("symbols", "symbols", json!({"name": symbol, "limit": 20})),
                step(
                    "references",
                    "references",
                    json!({"name": symbol, "limit": 30}),
                ),
                step(
                    "documents",
                    "document_facts",
                    json!({"name": query, "limit": 20}),
                ),
                excerpt("documents"),
            ]);
            &["query", "symbol"]
        }
        "airk.core/explain" => {
            steps.extend([
                step("inventory", "list_files", json!({"limit": 40})),
                step("declarations", "symbols", json!({"limit": 20})),
                step("imports", "imports", json!({"limit": 40})),
                excerpt("declarations"),
            ]);
            &[]
        }
        _ => unreachable!("recognized workflow guide"),
    };
    ensure!(
        recipe
            .parameters
            .keys()
            .all(|key| fields.contains(&key.as_str())),
        "unknown guide recipe parameter"
    );
    Ok(Some(steps))
}

pub(super) fn member_publication(
    value: &serde_json::Value,
    index: airk_core::index_catalog::IndexId,
) -> Result<String> {
    let body = value.get("structuredContent").unwrap_or(value);
    let vector: airk_core::combined_reads::PublicationVector =
        serde_json::from_value(body["publication_vector"].clone())?;
    vector.validate()?;
    let [member] = vector.members.as_slice() else {
        anyhow::bail!("workflow guide requires one publication");
    };
    ensure!(member.index_id == index, "workflow guide index changed");
    let publication = member
        .publication
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("workflow guide publication unavailable"))?;
    Ok(publication.token.to_string())
}

fn parameter<'a>(recipe: &'a Recipe, key: &str) -> Result<&'a str> {
    let value = string(&recipe.parameters, key)?;
    ensure!(
        !value.trim().is_empty() && value.len() <= 512 && !value.chars().any(char::is_control),
        "invalid recipe parameter {key}"
    );
    Ok(value)
}

fn excerpt(source: &str) -> Step {
    let mut read = step("excerpt", "read_file", json!({}));
    read.bind.push(binding("location", source, "hit_locations"));
    read
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_guides_keep_exact_inputs_and_bounded_read_order() -> Result<()> {
        for (id, parameters, expected) in [
            (
                "airk.core/bug",
                json!({"query":"queue waits","symbol":"Queue"}),
                &["status", "search", "symbols", "references", "read_file"][..],
            ),
            (
                "airk.core/api",
                json!({"query":"Queue policy","symbol":"Queue"}),
                &[
                    "status",
                    "symbols",
                    "references",
                    "document_facts",
                    "read_file",
                ][..],
            ),
            (
                "airk.core/explain",
                json!({}),
                &["status", "list_files", "symbols", "imports", "read_file"][..],
            ),
        ] {
            let request = Recipe {
                id: id.into(),
                parameters: parameters.as_object().unwrap().clone(),
            };
            let steps = recipe(&request)?.unwrap();
            assert_eq!(
                steps
                    .iter()
                    .map(|step| step.tool.as_str())
                    .collect::<Vec<_>>(),
                expected
            );
            let mut bad = request;
            bad.parameters
                .insert("index_id".into(), json!("unadmitted"));
            assert!(recipe(&bad).is_err());
        }
        assert!(
            recipe(&Recipe {
                id: "airk.core/bug".into(),
                parameters: Default::default()
            })
            .is_err()
        );
        Ok(())
    }
}
