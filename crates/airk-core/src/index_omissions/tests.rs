// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::repository_boundaries::{BoundaryGap, BoundaryLimit};

fn omitted(json: &str) -> OmittedFiles {
    serde_json::from_str(json).expect("fixture report")
}

fn withheld(paths: &[&str]) -> SourceBoundaries {
    SourceBoundaries {
        gaps: paths
            .iter()
            .map(|path| BoundaryGap {
                path: (*path).into(),
                reason: BoundaryGapReason::IgnoreRulesUnavailable,
            })
            .collect(),
        ..Default::default()
    }
}

#[test]
fn a_report_spells_paths_as_the_index_does_and_adds_up_its_roots() {
    let mut first = withheld(&["", "vendor/lib"]);
    first.gaps.push(BoundaryGap {
        path: "vendor/other".into(),
        reason: BoundaryGapReason::MarkerInvalid,
    });
    let second = withheld(&["", "deep/er"]);
    let here = omitted(
        r#"{"formats":[{"extension":"","files":1,"paths":["tool"]},{"extension":"pdf","files":2,"paths":["a.pdf","b.pdf"]}]}"#,
    );
    let there =
        omitted(r#"{"formats":[{"extension":"pdf","files":3,"paths":["c.pdf","d.pdf","e.pdf"]}]}"#);
    let report = IndexOmissions::of(
        &[
            ExaminedRoot {
                alias: "",
                boundaries: &first,
                omitted: &here,
                in_use: None,
                skipped_links: None,
            },
            ExaminedRoot {
                alias: "docs",
                boundaries: &second,
                omitted: &there,
                in_use: None,
                skipped_links: None,
            },
        ],
        0,
    );
    assert_eq!(
        serde_json::to_string(&report).unwrap(),
        concat!(
            r#"{"files":6,"formats":[{"extension":"pdf","files":5,"paths":["a.pdf","b.pdf","@docs/c.pdf"]},"#,
            r#"{"extension":"","files":1,"paths":["tool"]}],"#,
            r#""withheld_folders":[".","vendor/lib","@docs","@docs/deep/er"]}"#
        )
    );
}

#[test]
fn an_examined_root_with_nothing_left_out_differs_from_an_unexamined_one() {
    let (boundaries, nothing) = Default::default();
    let root = ExaminedRoot {
        alias: "",
        boundaries: &boundaries,
        omitted: &nothing,
        in_use: None,
        skipped_links: None,
    };
    let text = |report: &IndexOmissions| serde_json::to_string(report).unwrap();
    assert_eq!(
        text(&IndexOmissions::of(&[root], 0)),
        r#"{"files":0,"formats":[]}"#
    );
    assert_eq!(
        text(&IndexOmissions::of(&[root], 1)),
        r#"{"files":0,"formats":[],"unexamined_roots":1}"#
    );
}

#[test]
fn every_cut_list_is_marked_and_the_count_stays_complete() {
    let rows: Vec<_> = (1..=9)
        .map(|number| format!(r#"{{"extension":"x{number}","files":{number}}}"#))
        .collect();
    let many = omitted(&format!(r#"{{"formats":[{}]}}"#, rows.join(",")));
    let none = OmittedFiles::default();
    let clear = SourceBoundaries::default();
    let report = |boundaries: &SourceBoundaries, omitted: &OmittedFiles| {
        IndexOmissions::of(
            &[ExaminedRoot {
                alias: "",
                boundaries,
                omitted,
                in_use: None,
                skipped_links: None,
            }],
            0,
        )
    };
    let formats = report(&clear, &many);
    assert!(formats.truncated);
    assert_eq!(formats.files, 45);
    assert_eq!(formats.formats.len(), 8);
    assert_eq!(formats.formats[0].extension, "x9");
    assert_eq!(formats.formats[7].extension, "x2");

    let nine = ["a", "b", "c", "d", "e", "f", "g", "h", "i"];
    let folders = report(&withheld(&nine), &none);
    assert!(folders.truncated);
    assert_eq!(folders.withheld_folders, nine[..8]);
    assert!(!report(&withheld(&nine[..8]), &none).truncated);

    let lost = SourceBoundaries {
        unlocalized: Some(BoundaryLimit::Gaps),
        ..Default::default()
    };
    assert!(report(&lost, &none).truncated);

    // 2,048 bytes of paths fit. One more byte does not.
    let long = "p".repeat(2047);
    let full = withheld(&["a", &long]);
    assert_eq!(report(&full, &none).withheld_folders.len(), 2);
    let longer = "p".repeat(2048);
    let over = report(&withheld(&["a", &longer]), &none);
    assert_eq!(over.withheld_folders, ["a"]);
    assert!(over.truncated);
}

#[test]
fn likely_omissions_hold_counts_and_never_a_path() {
    let roots = [
        omitted(r#"{"formats":[{"extension":"pdf","files":2,"paths":["secret/a.pdf"]}]}"#),
        omitted(
            r#"{"formats":[{"extension":"doc","files":4},{"extension":"pdf","files":1,"paths":["b.pdf"]}]}"#,
        ),
    ];
    let text = |value: &LikelyOmissions| serde_json::to_string(value).unwrap();
    assert_eq!(
        text(&LikelyOmissions::of(&roots, true)),
        r#"{"state":"complete","files":7,"formats":[{"extension":"doc","files":4},{"extension":"pdf","files":3}]}"#
    );
    assert_eq!(
        text(&LikelyOmissions::of(&[], false)),
        r#"{"state":"partial","files":0,"formats":[]}"#
    );
    assert_eq!(
        text(&LikelyOmissions::Unavailable {}),
        r#"{"state":"unavailable"}"#
    );
}

#[test]
fn in_use_files_summary_uses_its_own_1024_byte_budget_without_starving_formats() {
    use crate::in_use_files::InUseFiles;
    let clear = SourceBoundaries::default();
    let pdfs = omitted(r#"{"formats":[{"extension":"pdf","files":2,"paths":["a.pdf","b.pdf"]}]}"#);
    let mut held = InUseFiles::default();
    // Add long paths that exceed 1,024 bytes for in_use_files.
    for idx in 0..8 {
        held.record(
            &format!("locked/{}_{}.xlsx", idx, "x".repeat(180)),
            idx % 2 == 0,
        );
    }
    let report = IndexOmissions::of(
        &[ExaminedRoot {
            alias: "",
            boundaries: &clear,
            omitted: &pdfs,
            in_use: Some(&held),
            skipped_links: None,
        }],
        0,
    );
    // Formats retain both PDFs intact even though in_use_files hit its 1,024-byte cap.
    assert_eq!(report.files, 2);
    assert_eq!(report.formats[0].paths, vec!["a.pdf", "b.pdf"]);
    let summary = report.in_use_files.expect("in_use_files present");
    assert_eq!(summary.total, 8);
    assert_eq!(summary.stale, 4);
    assert_eq!(summary.missing, 4);
    assert!(summary.truncated);
    let total_bytes: usize = summary.files.iter().map(|entry| entry.path.len()).sum();
    assert!(
        total_bytes <= 1024,
        "in_use_files paths bytes={total_bytes}"
    );
    assert!(!summary.files.is_empty());
}

#[test]
fn skipped_links_summary_uses_its_own_1024_byte_budget_without_starving_formats_or_in_use() {
    use crate::{
        in_use_files::InUseFiles,
        skipped_links::{SkippedLinkKind, SkippedLinks},
    };
    let clear = SourceBoundaries::default();
    let pdfs = omitted(r#"{"formats":[{"extension":"pdf","files":2,"paths":["a.pdf","b.pdf"]}]}"#);
    let mut held = InUseFiles::default();
    held.record("open.xlsx", true);
    let mut links = SkippedLinks::default();
    for idx in 0..8 {
        links.record(
            &format!("links/{}_{}", idx, "y".repeat(180)),
            if idx % 2 == 0 {
                SkippedLinkKind::Directory
            } else {
                SkippedLinkKind::File
            },
        );
    }
    let report = IndexOmissions::of(
        &[ExaminedRoot {
            alias: "",
            boundaries: &clear,
            omitted: &pdfs,
            in_use: Some(&held),
            skipped_links: Some(&links),
        }],
        0,
    );
    assert_eq!(report.formats[0].paths, vec!["a.pdf", "b.pdf"]);
    assert_eq!(report.in_use_files.as_ref().unwrap().files.len(), 1);
    let summary = report.skipped_links.expect("skipped_links present");
    assert_eq!(summary.total, 8);
    assert_eq!(summary.directories, 4);
    assert_eq!(summary.files, 4);
    assert!(summary.truncated);
    let total_bytes: usize = summary.paths.iter().map(String::len).sum();
    assert!(total_bytes <= 1024, "skipped_links bytes={total_bytes}");
    assert!(!summary.paths.is_empty());
}
