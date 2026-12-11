// SPDX-License-Identifier: Apache-2.0
//! Scoped, reviewed transfers through the native record owner.

use super::{Chat, Context, ErrorLine, console_write, owner_error, show_value, views};
use airk_core::{
    identity::Incarnation,
    service::{ControlMethod, ControlResponse},
    workbench_records::{
        RecordClass,
        reads::WorkReadClass,
        transfer::owner::{
            DispositionWindow, ProjectTransfer, ProjectTransferScope, Request, TransferRecord,
        },
    },
};
use serde::Deserialize;
use serde_json::Value;
use std::{fmt::Write as _, path::PathBuf};

pub(super) enum Pending {
    Export(Vec<ExportRow>),
    Import { path: PathBuf, review: Incarnation },
}

#[derive(Deserialize)]
pub(super) struct ExportRow {
    #[serde(flatten)]
    record: TransferRecord,
    title: String,
    decision_owner: Option<String>,
    citation_omission: Option<Value>,
}

#[derive(Deserialize)]
struct ExportPreview {
    items: Vec<ExportRow>,
}

#[derive(Deserialize)]
struct ImportPreview {
    review: Incarnation,
    plan: ImportReport,
}

#[derive(Deserialize)]
struct ImportReceipt {
    result: ImportReport,
}

#[derive(Deserialize)]
struct ImportReport {
    items: Vec<ImportItem>,
    #[serde(default)]
    citation_omissions: Vec<Value>,
    #[serde(default)]
    citation_resolutions: Vec<CitationResolutionRow>,
}

#[derive(Deserialize)]
struct ImportItem {
    outcome: ImportOutcome,
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
enum ImportOutcome {
    Imported,
    AlreadyImported,
    ClassNotSelected,
    Removed,
    Expired,
    RecordingOff,
    CaptureRefused,
    IdentityConflict,
}

#[derive(Deserialize)]
struct CitationResolutionRow {
    citations: Vec<ResolvedCitation>,
}

#[derive(Deserialize)]
struct ResolvedCitation {
    resolution: CitationResolution,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum CitationResolution {
    ExactRevision,
    MatchingBytes,
    Unresolved,
}

#[derive(Deserialize)]
struct ExportReceipt {
    omitted_count: usize,
    unbundled_references: Vec<Value>,
}

impl ImportReport {
    fn summary(&self, heading: &str, imported_label: &str) -> String {
        let imported = self
            .items
            .iter()
            .filter(|item| matches!(item.outcome, ImportOutcome::Imported))
            .count();
        let present = self
            .items
            .iter()
            .filter(|item| matches!(item.outcome, ImportOutcome::AlreadyImported))
            .count();
        let unresolved = self
            .citation_resolutions
            .iter()
            .flat_map(|row| &row.citations)
            .filter(|row| matches!(row.resolution, CitationResolution::Unresolved))
            .count();
        let excluded = self.items.len() - imported - present;
        let mut summary = format!(
            "{heading}\n{imported_label}: {imported}\nAlready present: {present}\nExcluded records: {excluded}"
        );
        for (outcome, reason) in [
            (ImportOutcome::ClassNotSelected, "Record type not selected"),
            (ImportOutcome::Removed, "Previously removed"),
            (ImportOutcome::Expired, "Retention expired"),
            (ImportOutcome::RecordingOff, "Recording is off"),
            (
                ImportOutcome::CaptureRefused,
                "Record contents cannot be imported",
            ),
            (
                ImportOutcome::IdentityConflict,
                "Conflicts with an existing record",
            ),
        ] {
            let count = self
                .items
                .iter()
                .filter(|item| item.outcome == outcome)
                .count();
            if count > 0 {
                let _ = write!(summary, "\n  {reason}: {count}");
            }
        }
        let _ = write!(
            summary,
            "\nOmitted citations: {}\nCitation locations unavailable: {unresolved}",
            self.citation_omissions.len()
        );
        summary
    }
}

impl Chat {
    pub(super) fn transfer(&mut self, cx: &mut Context, arg: &str) -> Result<(), ErrorLine> {
        let (action, arg) = arg.split_once(' ').unwrap_or((arg, ""));
        match action {
            "" => {
                let mut menu = String::from("Choose a record type by number.");
                for (n, class) in RecordClass::ALL.into_iter().enumerate() {
                    let label =
                        WorkReadClass::of(class).map_or("Conversation", views::record_class);
                    let _ = write!(menu, "\n{}. {label}", n + 1);
                }
                menu.push_str("\nExport decisions with /transfer export 3.");
                menu.push_str(
                    "\nPreview a decision bundle with /transfer import 3 | decisions.json.",
                );
                console_write(writeln!(cx.io.stderr, "{menu}"))
            }
            "export" => {
                self.transfer_pending = None;
                let class = parse_class(arg)?;
                let result = self.request_transfer(ProjectTransfer::PreviewExport { class })?;
                let preview: ExportPreview = decode(&result)?;
                if preview.items.iter().any(|row| {
                    row.record.class != class || !self.indexes.contains(&row.record.index_id)
                }) {
                    return Err(unavailable());
                }
                let mut summary = format!("Records eligible for export: {}", preview.items.len());
                for (n, row) in preview.items.iter().enumerate() {
                    let _ = write!(summary, "\n{}. {}", n + 1, row.title);
                    if let Some(owner) = &row.decision_owner {
                        let _ = write!(summary, " · {owner}");
                    }
                    if row.citation_omission.is_some() {
                        summary.push_str(" · Some citations will be omitted");
                    }
                }
                if !preview.items.is_empty() {
                    summary.push_str("\nChoose a record number and a new bundle file. For the first record, run /transfer save 1 | records.json.");
                    self.transfer_pending = Some(Pending::Export(preview.items));
                }
                show_value(cx, &mut self.retained_result, &result, &summary)
            }
            "save" => {
                let (number, file) = number_and_file(arg)?;
                let Some(Pending::Export(rows)) = &self.transfer_pending else {
                    return Err(usage());
                };
                let record = rows.get(number).ok_or_else(usage)?.record;
                let result = self.request_transfer(ProjectTransfer::Export {
                    classes: vec![record.class],
                    output: file.clone(),
                    record: Some(record),
                    archive_origin: None,
                })?;
                let receipt: ExportReceipt = decode(&result)?;
                self.transfer_pending = None;
                show_value(
                    cx,
                    &mut self.retained_result,
                    &result,
                    &format!(
                        "Record bundle saved to {}.\nOmissions: {}\nReferences outside this bundle: {}",
                        file.display(),
                        receipt.omitted_count,
                        receipt.unbundled_references.len()
                    ),
                )
            }
            "import" => {
                self.transfer_pending = None;
                let (number, path) = number_and_file(arg)?;
                let class = class_at(number)?;
                let result = self.request_transfer(ProjectTransfer::PreviewImport {
                    input: path.clone(),
                    classes: vec![class],
                    mappings: Vec::new(),
                })?;
                let preview: ImportPreview = decode(&result)?;
                let mut summary = preview
                    .plan
                    .summary("Review record import", "Eligible to import");
                summary
                    .push_str("\nUse /transfer confirm to apply this review or /transfer cancel.");
                show_value(cx, &mut self.retained_result, &result, &summary)?;
                self.transfer_pending = Some(Pending::Import {
                    path,
                    review: preview.review,
                });
                Ok(())
            }
            "confirm" if arg.is_empty() => {
                let Some(Pending::Import { path, review }) = self.transfer_pending.take() else {
                    return Err(usage());
                };
                let result = self.request_transfer(ProjectTransfer::ApplyImport {
                    input: path,
                    review,
                    mappings: Vec::new(),
                })?;
                let receipt: ImportReceipt = decode(&result)?;
                let summary = receipt
                    .result
                    .summary("Record import completed", "Imported records");
                show_value(cx, &mut self.retained_result, &result, &summary)
            }
            "cancel" if arg.is_empty() => {
                self.transfer_pending = None;
                console_write(writeln!(cx.io.stderr, "Record transfer cancelled."))
            }
            _ => Err(usage()),
        }
    }

    fn request_transfer(&self, request: ProjectTransfer) -> Result<Value, ErrorLine> {
        let authority = self.scope.authority();
        let grant = authority.scope.ok_or_else(unavailable)?;
        let scope = ProjectTransferScope {
            project: self.project.id,
            selection: grant.selection.clone(),
            window: Some(DispositionWindow {
                id: authority.window_id,
                lease: authority.lease.clone(),
            }),
        };
        match self.scope.request(ControlMethod::WorkbenchRecordsOwner {
            request: Request::ProjectTransfer {
                scope,
                request: Box::new(request),
            },
        })? {
            ControlResponse::WorkbenchRecords { result } => Ok(result),
            other => Err(crate::service::refusal(&other)),
        }
    }
}

fn usage() -> ErrorLine {
    owner_error(
        "usage",
        "Enter /transfer and choose a record type, then follow the reviewed action.",
    )
}

fn unavailable() -> ErrorLine {
    owner_error(
        "workbench_transfer_unavailable",
        "Record transfer is unavailable. Review the project scope and try again.",
    )
}

fn class_at(index: usize) -> Result<RecordClass, ErrorLine> {
    RecordClass::ALL.get(index).copied().ok_or_else(usage)
}

fn parse_class(input: &str) -> Result<RecordClass, ErrorLine> {
    class_at(parse_number(input)?)
}

fn parse_number(input: &str) -> Result<usize, ErrorLine> {
    input
        .trim()
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_sub(1))
        .ok_or_else(usage)
}

fn number_and_file(arg: &str) -> Result<(usize, PathBuf), ErrorLine> {
    let (number, file) = arg.split_once('|').ok_or_else(usage)?;
    let file = file.trim();
    if file.is_empty() {
        return Err(usage());
    }
    Ok((
        parse_number(number)?,
        std::path::absolute(file).map_err(|_| usage())?,
    ))
}

fn decode<T: serde::de::DeserializeOwned>(result: &Value) -> Result<T, ErrorLine> {
    serde_json::from_value(result.clone()).map_err(|_| unavailable())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_lists_plain_reasons_for_excluded_records() {
        let report: ImportReport = serde_json::from_value(serde_json::json!({"items":[
            {"outcome":"imported"}, {"outcome":"already_imported"}, {"outcome":"class_not_selected"},
            {"outcome":"removed"}, {"outcome":"expired"}, {"outcome":"expired"}, {"outcome":"recording_off"},
            {"outcome":"capture_refused"}, {"outcome":"identity_conflict"}
        ]})).unwrap();
        let summary = report.summary("Import preview", "Ready to import");
        for row in [
            "Ready to import: 1",
            "Already present: 1",
            "Excluded records: 7",
            "Record type not selected: 1",
            "Previously removed: 1",
            "Retention expired: 2",
            "Recording is off: 1",
            "Record contents cannot be imported: 1",
            "Conflicts with an existing record: 1",
        ] {
            assert!(summary.contains(row), "{row} missing from {summary}");
        }
        assert!(!summary.contains("identity_conflict"));
    }
}
