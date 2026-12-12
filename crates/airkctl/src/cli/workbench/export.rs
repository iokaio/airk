// SPDX-License-Identifier: Apache-2.0
//! Offline projection of accepted browser catalog pages and editor Management observations.
use super::{Context, ErrorLine, ExitClass, fail};
use crate::{
    cli::written,
    workbench::{ExportFormat, ExportSource},
};
use serde_json::{Value, json};
use std::collections::HashSet;

pub(super) fn run(cx: &mut Context, source: ExportSource) -> u8 {
    if matches!(source, ExportSource::Retained) {
        return retained(cx);
    }
    let bytes = match super::super::bounded(
        cx.io.stdin,
        crate::contract::MAX_RESPONSE_FRAME_BYTES as u64,
    ) {
        Ok(bytes) => bytes,
        Err(error) => return fail(cx, &error),
    };
    let document = match airk_core::workbench_records::require_unique_json_keys(&bytes)
        .map_err(anyhow::Error::from)
        .and_then(|()| serde_json::from_slice(&bytes).map_err(Into::into))
    {
        Ok(document) => document,
        Err(_) => {
            return fail(
                cx,
                &refusal("Expected one complete retained UI export on stdin."),
            );
        }
    };
    let projected = match source {
        ExportSource::Retained => unreachable!("retained export has its own native projector"),
        ExportSource::Catalog { filter, format } => return catalog(cx, &document, filter, format),
        ExportSource::Management { select, format } => management(&document, &select)
            .map(|result| (result, format, "AIRK management — Selected observations")),
    };
    let (result, format, heading) = match projected {
        Ok(result) => result,
        Err(error) => return fail(cx, &error),
    };
    let text = match serde_json::to_string_pretty(&result) {
        Ok(json) => match format {
            ExportFormat::Json => json + "\n",
            ExportFormat::Markdown => {
                let fence = "\x60".repeat(
                    json.split(|character| character != '`')
                        .map(str::len)
                        .max()
                        .unwrap_or(0)
                        .saturating_add(1)
                        .max(3),
                );
                format!("# {heading}\n\n{fence}json\n{json}\n{fence}\n")
            }
        },
        Err(_) => return fail(cx, &refusal("Could not encode the export.")),
    };
    let result = cx.io.stdout.write_all(text.as_bytes());
    written(cx, result)
}

fn retained(cx: &mut Context) -> u8 {
    use airk_core::workbench_export as owner;
    let bytes = match super::super::bounded(cx.io.stdin, owner::MAX_CAPTURE_BYTES as u64) {
        Ok(bytes) => bytes,
        Err(error) => return fail(cx, &error),
    };
    match owner::decode(&bytes).and_then(|request| owner::render(&request)) {
        Ok(text) => {
            let outcome = cx.io.stdout.write_all(text.as_bytes());
            written(cx, outcome)
        }
        Err(_) => fail(
            cx,
            &refusal(
                "The retained Workbench capture or selection is invalid or exceeds its export limit.",
            ),
        ),
    }
}

fn catalog(cx: &mut Context, document: &Value, filter: String, format: ExportFormat) -> u8 {
    use airk_core::workbench_export as owner;
    let bad = "Expected accepted browser catalog pages in one scope and cursor chain.";
    let Some(pages) = document["pages"]
        .as_array()
        .filter(|_| document["selection"] == "loaded_pages")
    else {
        return fail(cx, &refusal(bad));
    };
    let pages = pages
        .iter()
        .map(|page| owner::RetainedPage {
            request: page["input"].clone(),
            response: page["output"].clone(),
        })
        .collect();
    let request = owner::ExportRequest {
        schema: "airk.workbench.export-request/1".into(),
        kind: owner::ExportKind::Catalog,
        format: match format {
            ExportFormat::Json => owner::ExportFormat::Json,
            ExportFormat::Markdown => owner::ExportFormat::Markdown,
        },
        selection: owner::Selection::Subset { filter, rows: None },
        pages,
    };
    match owner::render(&request) {
        Ok(text) => {
            let outcome = cx.io.stdout.write_all(text.as_bytes());
            written(cx, outcome)
        }
        Err(_) => fail(cx, &refusal(bad)),
    }
}

fn management(document: &Value, select: &[String]) -> Result<Value, ErrorLine> {
    let bad =
        || refusal("Expected a complete editor Management export and current observation IDs.");
    if document["schema"] != "airk.management.export/1"
        || document["complete"] != true
        || document["selection"] != "complete"
        || document["omitted_observations"] != 0
        || !document["screen"].is_string()
        || select.is_empty()
    {
        return Err(bad());
    }
    let all = document["observations"].as_array().ok_or_else(bad)?;
    let mut observed = HashSet::new();
    for row in all {
        let id = row["id"].as_str().ok_or_else(bad)?;
        if !observed.insert(id) {
            return Err(bad());
        }
    }
    let mut seen = HashSet::new();
    let selected: Vec<&str> = select
        .iter()
        .map(String::as_str)
        .filter(|id| seen.insert(*id))
        .collect();
    if !seen.is_subset(&observed) {
        return Err(bad());
    }
    let observations: Vec<_> = all
        .iter()
        .filter(|row| row["id"].as_str().is_some_and(|id| seen.contains(id)))
        .collect();
    Ok(json!({
        "schema":"airk.management.export/1", "screen":document["screen"], "readiness":document["readiness"],
        "selection":selected, "complete":false,"omitted_observations":all.len()-observations.len(),
        "observations":observations
    }))
}

fn refusal(message: &str) -> ErrorLine {
    ErrorLine::new(
        ExitClass::Refused,
        "workbench_export_observation_refused",
        false,
        message,
    )
}
