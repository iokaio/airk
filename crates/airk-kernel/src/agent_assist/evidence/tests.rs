// SPDX-License-Identifier: Apache-2.0
//! Pure rules of one evidence member, with hand-written expectations.
use super::{
    exact_in, folded, left_out, output_contradicts, permitted_gaps, unsupported, worksheet_cells,
};
use airk_core::{
    Artifact, DocumentEvidence, DocumentLocation, Fact, TableCellEvidence, TableEvidence,
    evidence_read::{
        CodeRead, EvidenceMember, LineSpan, MemberCopies, MemberOperation, MemberOutput, ReadOutput,
    },
    evidence_report::{CoverageGap, EvidenceCitation},
    identity::{Incarnation, RevisionToken, Sha256Digest},
    index_catalog::{IndexId, SourceRootId},
    location_selection::Location,
    location_tree::TreeRoot,
    omitted_files::OmittedFiles,
    read_scope::ReadAudience,
    scoped_reads::{MemberSelection, ReadArm},
    verification::SourceCheckState,
};
use std::collections::BTreeSet;

fn place(root: u8, path: &str) -> Location {
    Location {
        index_id: IndexId::from_identity(Incarnation::from_bytes([2; 16])),
        source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([root; 16])),
        path: path.into(),
    }
}

/// A4: a branch below a permanently withheld directory is never named or
/// counted, in the primary root and below an alias.
#[test]
fn a_gap_in_a_withheld_directory_is_anonymous() -> anyhow::Result<()> {
    let roots = [(3, vec![]), (4, vec!["notes".to_owned()])].map(|(byte, aliases)| TreeRoot {
        source_root_id: place(byte, "").source_root_id,
        aliases,
    });
    let uncertain = |root, path| CoverageGap::RepositoryUncertain {
        at: place(root, path),
    };
    let visible = uncertain(3, "vendor/lib");
    let hidden = [
        uncertain(3, "private/one"),
        uncertain(3, "private/two"),
        uncertain(4, "private"),
    ];
    let project = |gaps: Vec<CoverageGap>| {
        permitted_gaps(&roots, gaps, |directory| {
            !directory.starts_with("private/") && directory != "@notes/private"
        })
    };
    let expected = BTreeSet::from([visible.clone(), CoverageGap::Restricted {}]);
    // One withheld branch and three look the same.
    for held in [&hidden[..1], &hidden[1..2], &hidden[2..], &hidden[..]] {
        let gaps = [std::slice::from_ref(&visible), held].concat();
        assert_eq!(project(gaps), expected);
    }
    // Without one, nothing says that something was withheld.
    assert_eq!(
        project(vec![visible.clone()]),
        BTreeSet::from([visible.clone()])
    );
    // The root itself is asked for under its own spelling.
    let root = permitted_gaps(&roots, vec![uncertain(3, "")], |directory| directory == ".");
    assert_eq!(root, BTreeSet::from([uncertain(3, "")]));
    Ok(())
}

/// A4: where something is withheld from an agent, the gap is decided without
/// opening a roster. An owner's read, and an agent's from which nothing is
/// withheld, open only the rosters of the selected roots.
#[test]
fn a_roster_is_opened_only_where_it_may_be_reported() -> anyhow::Result<()> {
    let roots: Vec<_> = [
        (3, vec![]),
        (4, vec!["notes".to_owned()]),
        (5, vec!["more".to_owned()]),
    ]
    .map(|(byte, aliases)| TreeRoot {
        source_root_id: place(byte, "").source_root_id,
        aliases,
    })
    .into();
    let mut left = OmittedFiles::default();
    left.record("a/one.pdf");
    left.record("private/two.pdf");
    let ask = |audience, withheld: &[Location], restricts: bool| -> anyhow::Result<_> {
        let member = EvidenceMember {
            audience,
            index_id: place(3, "").index_id,
            roots: roots.clone(),
            selection: MemberSelection {
                index_id: place(3, "").index_id,
                arms: vec![ReadArm::below(place(3, "")), ReadArm::below(place(4, "a"))],
                exclude: Vec::new(),
                withheld: withheld.to_vec(),
            },
            included: Vec::new(),
            excluded: Vec::new(),
            repositories: Vec::new(),
            refresh: None,
            operation: MemberOperation::Locate {
                at: Vec::new(),
                files: false,
            },
        };
        let mut opened = Vec::new();
        let gap = unsupported(
            &member,
            restricts,
            |path| path.starts_with("a/") || path.starts_with("@notes/a/"),
            |root| {
                opened.push(root);
                Ok(Some(left.clone()))
            },
        )?;
        Ok((gap, opened))
    };
    let gap = |files| {
        Some(CoverageGap::UnsupportedFormat {
            index_id: place(3, "").index_id,
            files,
        })
    };
    let both = vec![place(3, "").source_root_id, place(4, "").source_root_id];
    let (owner, agent) = (ReadAudience::Owner, ReadAudience::Agent);
    // The whole first root has two such files, the arm in the second has one.
    assert_eq!(ask(owner, &[], false)?, (gap(Some(3)), both.clone()));
    assert_eq!(ask(agent, &[], false)?, (gap(Some(3)), both.clone()));
    // A policy leaves the owner one in each. It ends the agent's count unseen.
    assert_eq!(ask(owner, &[], true)?, (gap(Some(2)), both.clone()));
    assert_eq!(ask(agent, &[], true)?, (gap(None), vec![]));
    // So does a denial in a selected root, and not one in another root.
    let denied = [place(4, "private")];
    assert_eq!(ask(agent, &denied, false)?, (gap(None), vec![]));
    let elsewhere = [place(5, "private")];
    assert_eq!(ask(agent, &elsewhere, false)?, (gap(Some(3)), both));
    Ok(())
}

/// A refusal for a format opens the roster of the file's root, and for an agent
/// only when it reads the whole folder with nothing withheld in any root.
#[test]
fn a_format_refusal_opens_no_roster_that_withheld_files_share() -> anyhow::Result<()> {
    let mut left = OmittedFiles::default();
    left.record("a/one.pdf");
    let whole = vec![ReadArm::below(place(3, "")), ReadArm::below(place(4, ""))];
    let ask = |audience, arms: &[ReadArm], withheld: &[Location], restricts| {
        let member = EvidenceMember {
            audience,
            index_id: place(3, "").index_id,
            roots: [(3, vec![]), (4, vec!["notes".to_owned()])]
                .map(|(byte, aliases)| TreeRoot {
                    source_root_id: place(byte, "").source_root_id,
                    aliases,
                })
                .into(),
            selection: MemberSelection {
                index_id: place(3, "").index_id,
                arms: arms.to_vec(),
                exclude: Vec::new(),
                withheld: withheld.to_vec(),
            },
            included: Vec::new(),
            excluded: Vec::new(),
            repositories: Vec::new(),
            refresh: None,
            operation: MemberOperation::Read {
                request: serde_json::from_value(serde_json::json!({ "path": "@notes/a/one.pdf" }))?,
                lines: None,
                binding: Sha256Digest::from_bytes([9; 32]),
                payload_bytes: 16 * 1024,
                cited: None,
            },
        };
        let mut opened = Vec::new();
        let known = left_out(&member, restricts, |root| {
            opened.push(root);
            Ok(Some(left.clone()))
        })?;
        anyhow::Ok((known, opened))
    };
    let (owner, agent) = (ReadAudience::Owner, ReadAudience::Agent);
    let told = (true, vec![place(4, "").source_root_id]);
    let untold = (false, vec![]);
    assert_eq!(ask(owner, &whole, &[], false)?, told);
    assert_eq!(ask(owner, &whole[1..], &[], true)?, told);
    assert_eq!(ask(agent, &whole, &[], false)?, told);
    assert_eq!(ask(agent, &whole, &[], true)?, untold);
    // One root of two is not the folder, and a denial in the other root counts.
    assert_eq!(ask(agent, &whole[1..], &[], false)?, untold);
    assert_eq!(ask(agent, &whole, &[place(3, "private")], false)?, untold);
    Ok(())
}

/// A4: a file that changed, or changed while it was checked, or is gone means
/// the reply is not current. A check that could not run says nothing.
#[test]
fn a_change_seen_by_the_live_check_contradicts_current() -> anyhow::Result<()> {
    let span = LineSpan { start: 1, end: 1 };
    let revision = RevisionToken {
        incarnation: Incarnation::from_bytes([5; 16]),
        generation: 1,
        revision: Sha256Digest::from_bytes([6; 32]),
    };
    for (verification, changed) in [
        (SourceCheckState::Matched, false),
        (SourceCheckState::BudgetExhausted, false),
        (SourceCheckState::Unreadable, false),
        (SourceCheckState::Mismatch, true),
        (SourceCheckState::Missing, true),
        (SourceCheckState::ChangedDuringCheck, true),
    ] {
        let output = MemberOutput::Read(Box::new(ReadOutput::Code(Box::new(CodeRead {
            at: place(3, "a.rs"),
            path: "a.rs".into(),
            language: "rust".into(),
            lines: span,
            total_lines: 1,
            truncated: false,
            text: "one".into(),
            verification,
            staleness: None,
            citation: EvidenceCitation::new(
                place(3, "a.rs"),
                revision,
                Sha256Digest::from_bytes([7; 32]),
                DocumentLocation::Lines { start: 1, end: 1 },
                None,
            )?,
            reference: None,
        }))));
        assert_eq!(output_contradicts(&output), changed, "{verification:?}");
    }
    for contradicted in [false, true] {
        let copies = MemberOutput::Copies(MemberCopies {
            contradicted,
            ..MemberCopies::default()
        });
        assert_eq!(output_contradicts(&copies), contradicted);
    }
    assert!(!output_contradicts(&MemberOutput::Located(vec![false])));
    Ok(())
}

#[test]
fn an_exact_id_never_matches_inside_a_longer_id() {
    assert!(exact_in("closes ID-12 today", "ID-12"));
    assert!(exact_in("ID-12", "ID-12"));
    assert!(exact_in("(ID-12)", "ID-12"));
    assert!(!exact_in("closes ID-123 today", "ID-12"));
    assert!(!exact_in("closes XID-12 today", "ID-12"));
    assert!(!exact_in("closes ID-12_b today", "ID-12"));
    // A later bounded occurrence still counts after an embedded one.
    assert!(exact_in("ID-123 then ID-12", "ID-12"));
}

#[test]
fn a_phrase_compares_folded_white_space_and_case() {
    assert_eq!(
        folded("  Payment   Window\tCloses "),
        "payment window closes"
    );
}

fn cell(column: usize, address: &str, value: &str) -> TableCellEvidence {
    TableCellEvidence {
        column,
        address: Some(address.into()),
        value: value.into(),
        ..Default::default()
    }
}

fn worksheet(cells: Vec<TableCellEvidence>) -> Artifact {
    let location = DocumentLocation::WorksheetRow {
        sheet: "Limits".into(),
        row: 4,
    };
    Artifact {
        path: "limits.xlsx".into(),
        content_hash: "sha256:00".into(),
        bytes: 1,
        chunks: Vec::new(),
        language: "xlsx".into(),
        extraction_method: "fixture".into(),
        parse_status: "ok".into(),
        facts: vec![Fact {
            name: "row 4".into(),
            kind: "table_row".into(),
            syntax_kind: "row".into(),
            start_line: 4,
            end_line: 4,
            location,
            document: Some(DocumentEvidence {
                table: Some(TableEvidence {
                    sheet: Some("Limits".into()),
                    row: 4,
                    cells,
                    ..Default::default()
                }),
                ..Default::default()
            }),
            code: None,
        }],
        retained: None,
    }
}

#[test]
fn a_worksheet_match_cites_the_cells_that_hold_it() {
    let row = DocumentLocation::WorksheetRow {
        sheet: "Limits".into(),
        row: 4,
    };
    let artifact = worksheet(vec![
        cell(1, "A4", "REQ-9"),
        cell(2, "B4", "respond in 200 ms"),
        cell(3, "C4", "61"),
        cell(4, "D4", "respond again"),
    ]);
    let holds_id = |text: &str| text.contains("REQ-9");
    assert_eq!(
        worksheet_cells(&artifact, &row, &holds_id).as_deref(),
        Some("A4")
    );
    let holds_word = |text: &str| text.contains("respond");
    assert_eq!(
        worksheet_cells(&artifact, &row, &holds_word).as_deref(),
        Some("B4:D4")
    );
    let holds_none = |text: &str| text.contains("absent");
    assert_eq!(worksheet_cells(&artifact, &row, &holds_none), None);
    // Another locator never gets cells.
    let lines = DocumentLocation::Lines { start: 4, end: 4 };
    assert_eq!(worksheet_cells(&artifact, &lines, &holds_id), None);
}
