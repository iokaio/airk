// SPDX-License-Identifier: Apache-2.0
//! Scoped, reviewed transfers through the native record owner.

use super::{Chat, Context, ErrorLine, console_write, owner_error, show_value, views};
use airk_core::{
    identity::Incarnation,
    service::{ControlMethod, ControlResponse},
    workbench_records::{
        RecordClass,
        reads::WorkReadClass,
        transfer::{
            Key, OmittedCitation, OmittedItem, PortableLocator,
            owner::{
                DispositionWindow, ProjectTransfer, ProjectTransferScope, Request, TransferRecord,
            },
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
    citation_omission: Option<OmittedItem>,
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
    citation_omissions: Vec<OmittedItem>,
    #[serde(default)]
    citation_resolutions: Vec<CitationResolutionRow>,
}

#[derive(Deserialize)]
struct ImportItem {
    key: Option<Key>,
    class: Option<RecordClass>,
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
    key: Option<Key>,
    citations: Vec<ResolvedCitation>,
}

#[derive(Deserialize)]
struct ResolvedCitation {
    locator: Option<PortableLocator>,
    resolution: CitationResolution,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum CitationResolution {
    ExactRevision,
    MatchingBytes,
    Unresolved { source_reason: Option<String> },
}

#[derive(Deserialize)]
struct ExportReceipt {
    omitted_count: usize,
    #[serde(default)]
    omissions: Vec<ExportOmission>,
    manifest: Option<ExportManifest>,
    unbundled_references: Vec<Value>,
}

#[derive(Deserialize)]
struct ExportManifest {
    omissions: Vec<OmittedItem>,
    #[serde(default)]
    entries: Vec<airk_core::workbench_records::transfer::Entry>,
}

#[derive(Deserialize)]
struct ExportOmission {
    reason: ExportOmissionReason,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum ExportOmissionReason {
    CaptureExcluded,
    Expired,
    OutsideScope,
}

fn class_label(class: RecordClass) -> &'static str {
    WorkReadClass::of(class).map_or("Conversation", views::record_class)
}

fn location(source: &PortableLocator) -> String {
    let path = &source.source_relative_path;
    match source.lines {
        Some(lines) if lines.first != lines.last => {
            format!("{path}:{}–{}", lines.first, lines.last)
        }
        Some(lines) => format!("{path}:{}", lines.first),
        None => path.clone(),
    }
}

fn citation_scope(summary: &mut String, item: &OmittedItem) {
    for citation in &item.citations {
        match citation {
            OmittedCitation::Admitted { ordinal, locator } => {
                let _ = write!(
                    summary,
                    "\n  Citation {} · {} · In scope",
                    ordinal + 1,
                    location(locator)
                );
            }
            OmittedCitation::Withheld { ordinal, .. } => {
                let _ = write!(
                    summary,
                    "\n  Citation {} withheld · Outside the selected folders",
                    ordinal + 1
                );
            }
        }
    }
}

impl ImportOutcome {
    fn label(self, imported_label: &str) -> &str {
        match self {
            Self::Imported => imported_label,
            Self::AlreadyImported => "Already present",
            Self::ClassNotSelected => "Record type not selected",
            Self::Removed => "Previously removed",
            Self::Expired => "Retention expired",
            Self::RecordingOff => "Recording is off",
            Self::CaptureRefused => "Record contents cannot be imported",
            Self::IdentityConflict => "Conflicts with an existing record",
        }
    }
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
            .filter(|row| matches!(row.resolution, CitationResolution::Unresolved { .. }))
            .count();
        let excluded = self.items.len() - imported - present;
        let mut summary = format!(
            "{heading}\n{imported_label}: {imported}\nAlready present: {present}\nExcluded records: {excluded}"
        );
        for outcome in [
            ImportOutcome::ClassNotSelected,
            ImportOutcome::Removed,
            ImportOutcome::Expired,
            ImportOutcome::RecordingOff,
            ImportOutcome::CaptureRefused,
            ImportOutcome::IdentityConflict,
        ] {
            let count = self
                .items
                .iter()
                .filter(|item| item.outcome == outcome)
                .count();
            if count > 0 {
                let _ = write!(summary, "\n  {}: {count}", outcome.label(imported_label));
            }
        }
        let omitted = self
            .citation_omissions
            .iter()
            .flat_map(|item| &item.citations)
            .filter(|citation| matches!(citation, OmittedCitation::Withheld { .. }))
            .count();
        let _ = write!(
            summary,
            "\nOmitted citations: {omitted}\nCitation locations unavailable: {unresolved}"
        );
        for (index, item) in self.items.iter().enumerate() {
            let _ = write!(
                summary,
                "\nRecord {} · {} · {}",
                index + 1,
                item.class.map_or("Type unavailable", class_label),
                item.outcome.label(imported_label)
            );
        }
        for (index, item) in self.citation_omissions.iter().enumerate() {
            let _ = write!(
                summary,
                "\nRecord with withheld citations {} · {}",
                index + 1,
                class_label(item.class)
            );
            citation_scope(&mut summary, item);
        }
        for (index, row) in self.citation_resolutions.iter().enumerate() {
            let position = row
                .key
                .and_then(|key| self.items.iter().position(|item| item.key == Some(key)));
            match position {
                Some(position) => {
                    let _ = write!(summary, "\nRecord {} · Citation verification", position + 1);
                }
                None => {
                    let _ = write!(summary, "\nCitation verification group {}", index + 1);
                }
            }
            for (index, citation) in row.citations.iter().enumerate() {
                let result = match &citation.resolution {
                    CitationResolution::ExactRevision => "Verified against the indexed version",
                    CitationResolution::MatchingBytes => "Verified against matching file contents",
                    CitationResolution::Unresolved { source_reason } => {
                        match source_reason.as_deref() {
                            Some("index_unavailable_in_scope") => "Outside the selected folders",
                            Some("hash_mismatch") => "File contents changed",
                            Some("file_missing") => "File could not be found",
                            Some("ambiguous_mapping") => "More than one destination matched",
                            _ => "Source location could not be verified",
                        }
                    }
                };
                let _ = write!(summary, "\n  Citation {}", index + 1);
                if !matches!(citation.resolution, CitationResolution::Unresolved { .. })
                    && let Some(source) = &citation.locator
                {
                    let _ = write!(summary, " · {}", location(source));
                }
                let _ = write!(summary, " · {result}");
            }
        }
        summary
    }
}

impl ExportReceipt {
    fn summary(&self, title: Option<&str>, file: &std::path::Path) -> String {
        let mut summary = format!("Record bundle saved to {}.", file.display());
        if let Some(title) = title {
            let _ = write!(summary, "\nExported record · {title}");
        } else if let Some(manifest) = &self.manifest {
            let _ = write!(summary, "\nRecords included: {}", manifest.entries.len());
            for (index, entry) in manifest.entries.iter().enumerate() {
                let _ = write!(
                    summary,
                    "\nRecord {} · {} · Included in the bundle",
                    index + 1,
                    class_label(entry.class)
                );
            }
        }
        let _ = write!(
            summary,
            "\nOmissions: {}\nReferences outside this bundle: {}",
            self.omitted_count,
            self.unbundled_references.len()
        );
        for (index, item) in self.omissions.iter().enumerate() {
            let reason = match item.reason {
                ExportOmissionReason::CaptureExcluded => "Excluded by recording settings",
                ExportOmissionReason::Expired => "Retention expired",
                ExportOmissionReason::OutsideScope => "Outside the selected folders",
            };
            let _ = write!(summary, "\nRecord {} omitted · {reason}", index + 1);
        }
        let citation_omissions = self
            .manifest
            .as_ref()
            .map_or(&[][..], |manifest| manifest.omissions.as_slice());
        for (index, item) in citation_omissions.iter().enumerate() {
            let _ = write!(
                summary,
                "\nRecord with withheld citations {} · {}",
                index + 1,
                class_label(item.class)
            );
            citation_scope(&mut summary, item);
        }
        let unrecorded = self
            .omitted_count
            .saturating_sub(self.omissions.len() + citation_omissions.len());
        if unrecorded > 0 {
            let _ = write!(
                summary,
                "\nAdditional omissions: {unrecorded} · Individual details were not recorded"
            );
        }
        for (index, _) in self.unbundled_references.iter().enumerate() {
            let _ = write!(
                summary,
                "\nReference {} · Linked record was not included; its name was not supplied",
                index + 1
            );
        }
        summary
    }
}

impl ExportPreview {
    fn summary(&self) -> String {
        let mut summary = format!("Records eligible for export: {}", self.items.len());
        for (n, row) in self.items.iter().enumerate() {
            let _ = write!(summary, "\n{}. {}", n + 1, row.title);
            if let Some(owner) = &row.decision_owner {
                let _ = write!(summary, " · {owner}");
            }
            if let Some(omission) = &row.citation_omission {
                citation_scope(&mut summary, omission);
            }
        }
        summary
    }
}

pub(super) fn compatibility_summary(request: &Request, result: &Value) -> Option<String> {
    let status = result["status"].as_str()?;
    let summary = match (request, status) {
        (Request::Export { output, .. }, "exported") => {
            decode::<ExportReceipt>(result).ok()?.summary(None, output)
        }
        (Request::ProjectTransfer { request, .. }, "exported") => {
            let ProjectTransfer::Export { output, .. } = request.as_ref() else {
                return None;
            };
            decode::<ExportReceipt>(result).ok()?.summary(None, output)
        }
        (Request::ProjectTransfer { request, .. }, "previewed") => match request.as_ref() {
            ProjectTransfer::PreviewExport { .. } => {
                decode::<ExportPreview>(result).ok()?.summary()
            }
            ProjectTransfer::PreviewImport { .. } => decode::<ImportPreview>(result)
                .ok()?
                .plan
                .summary("Review record import", "Eligible to import"),
            _ => return None,
        },
        (Request::ProjectTransfer { request, .. }, "applied")
            if matches!(request.as_ref(), ProjectTransfer::ApplyImport { .. }) =>
        {
            decode::<ImportReceipt>(result)
                .ok()?
                .result
                .summary("Record import completed", "Imported records")
        }
        (Request::ReopenImport { .. }, "found") => imported_record(&result["result"]),
        (Request::ProjectTransfer { request, .. }, "found")
            if matches!(request.as_ref(), ProjectTransfer::ReopenImport { .. }) =>
        {
            imported_record(&result["result"])
        }
        _ => return None,
    };
    Some(summary)
}

fn imported_record(record: &Value) -> String {
    use airk_core::workbench_records::{RecordBody, WorkRecord};
    let origin = &record["origin"];
    let mut summary = String::from("Imported record");
    if let (Some(workspace), Some(index)) = (origin["workspace"].as_str(), origin["index"].as_str())
    {
        let _ = write!(summary, "\nSource: {workspace} · {index}");
    }
    let body = decode::<WorkRecord>(&record["item"]["payload"])
        .ok()
        .map(|record| record.body);
    match body {
        Some(RecordBody::SavedQuery { recipe }) => {
            let _ = write!(summary, "\nSaved search · {}", recipe.title);
        }
        Some(RecordBody::ReusableReadPlan { recipe }) => {
            let _ = write!(summary, "\nWorkflow guide · {}", recipe.title);
        }
        Some(RecordBody::Decision {
            text, decided_by, ..
        }) => {
            let _ = write!(summary, "\nDecision by {decided_by}\n{text}");
        }
        Some(RecordBody::ReviewNote { text, author, .. }) => {
            let _ = write!(summary, "\nReview note by {author}\n{text}");
        }
        Some(body) => {
            let _ = write!(summary, "\n{}", class_label(body.class()));
        }
        None => summary.push_str("\nIndividual record details could not be displayed."),
    }
    if let Ok(citations) = decode::<Vec<ResolvedCitation>>(&record["locators"]) {
        for (index, citation) in citations.iter().enumerate() {
            let verified = match citation.resolution {
                CitationResolution::ExactRevision => "Verified against the indexed version",
                CitationResolution::MatchingBytes => "Verified by matching contents",
                CitationResolution::Unresolved { .. } => {
                    "The citation could not be verified in the selected folders"
                }
            };
            let _ = write!(summary, "\nCitation {} · {verified}", index + 1);
            if !matches!(citation.resolution, CitationResolution::Unresolved { .. })
                && let Some(locator) = &citation.locator
            {
                let _ = write!(summary, " · {}", location(locator));
            }
        }
    }
    summary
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
                let mut summary = preview.summary();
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
                let row = rows.get(number).ok_or_else(usage)?;
                let record = row.record;
                let result = self.request_transfer(ProjectTransfer::Export {
                    classes: vec![record.class],
                    output: file.clone(),
                    record: Some(record),
                    archive_origin: None,
                })?;
                let receipt: ExportReceipt = decode(&result)?;
                let summary = receipt.summary(Some(&row.title), &file);
                self.transfer_pending = None;
                show_value(cx, &mut self.retained_result, &result, &summary)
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
            {"outcome":"imported","class":"saved_query"},
            {"outcome":"already_imported","class":"reusable_read_plan"}, {"outcome":"class_not_selected"},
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
            "Record 1 · Saved search · Ready to import",
            "Record 2 · Workflow guide · Already present",
            "Record 3 · Type unavailable · Record type not selected",
        ] {
            assert!(summary.contains(row), "{row} missing from {summary}");
        }
        assert!(!summary.contains("identity_conflict"));
    }

    #[test]
    fn exact_project_import_displays_the_same_review_as_transfer() {
        let request: Request = serde_json::from_value(serde_json::json!({
            "action":"project_transfer",
            "scope":{
                "project":"prj_11111111111111111111111111111111",
                "selection":{
                    "namespace":"11".repeat(16),"expected_catalog_revision":1,
                    "project_ids":["prj_11111111111111111111111111111111"],"index_ids":[]
                }
            },
            "request":{"operation":"preview_import","input":"settlement.json","classes":["saved_query"]}
        })).unwrap();
        let receipt = serde_json::json!({"status":"previewed","review":"22".repeat(16),
            "plan":{"items":[{"outcome":"imported","class":"saved_query"},{"outcome":"expired","class":"saved_query"}]}});
        let summary = compatibility_summary(&request, &receipt).unwrap();
        assert!(summary.contains("Record 1 · Saved search · Eligible to import"));
        assert!(summary.contains("Record 2 · Saved search · Retention expired"));
        assert!(!summary.contains(&"22".repeat(16)));
    }

    #[test]
    fn import_explains_verified_and_withheld_citation_locations() {
        let portable = |path| {
            serde_json::json!({"root_scope":"11".repeat(32),
            "publication":format!("airk-r1:{}:1:{}", "aa".repeat(16), "bb".repeat(32)),
            "source_relative_path":path, "content_sha256":null, "lines":{"first":8,"last":8}})
        };
        let report: ImportReport = serde_json::from_value(serde_json::json!({
            "items": [],
            "citation_resolutions": [{"citations": [
                {"locator":portable("src/payout.rs"), "resolution":{"status":"exact_revision"}},
                {"locator":portable("excluded/private.rs"), "resolution":{
                    "status":"unresolved","source_reason":"index_unavailable_in_scope"
                }}
            ]}]
        }))
        .unwrap();
        let summary = report.summary("Import preview", "Ready to import");
        assert!(
            summary.contains("Citation 1 · src/payout.rs:8 · Verified against the indexed version")
        );
        assert!(summary.contains("Citation 2 · Outside the selected folders"));
        assert!(!summary.contains("excluded/private.rs"));
    }
}
