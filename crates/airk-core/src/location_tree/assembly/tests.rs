// SPDX-License-Identifier: Apache-2.0
//! Pages over several folders. Every expectation is written out.
use super::*;
use crate::{
    identity::{Incarnation, RevisionToken},
    index_catalog::SourceRootId,
    location_selection::{Location, LocationArm, LocationMode},
    location_tree::{LocationTreeMember, TreeBuilder, TreeRoot},
    read_scope::EffectiveArm,
};
use serde_json::json;
use std::collections::BTreeMap;

const PAYMENTS: IndexId = IndexId::from_identity(Incarnation::from_bytes([1; 16]));
const EXPORTER: IndexId = IndexId::from_identity(Incarnation::from_bytes([2; 16]));
const LEDGER: IndexId = IndexId::from_identity(Incarnation::from_bytes([3; 16]));
const FOLDERS: [(IndexId, &str); 3] = [
    (PAYMENTS, "Payments"),
    (EXPORTER, "Exporter"),
    (LEDGER, "Ledger"),
];
const REVISION: &str = "airk-r1:44444444444444444444444444444444:7:5555555555555555555555555555555555555555555555555555555555555555";

fn root(index_id: IndexId) -> SourceRootId {
    let byte = match index_id {
        PAYMENTS => 4,
        EXPORTER => 5,
        _ => 6,
    };
    SourceRootId::from_identity(Incarnation::from_bytes([byte; 16]))
}
fn at(index_id: IndexId, path: &str) -> Location {
    Location {
        index_id,
        source_root_id: root(index_id),
        path: path.into(),
    }
}
fn digest(byte: u8) -> Sha256Digest {
    Sha256Digest::from_bytes([byte; 32])
}

/// What one folder has published, or why it gives no page.
#[derive(Clone)]
enum Published {
    Files(&'static [&'static str]),
    /// The read ran out of time after these files.
    Stopped(&'static [&'static str]),
    Nothing,
    Lost,
}
use Published::{Files, Lost, Nothing, Stopped};

/// A group of all three folders. It leaves out `vendor` of Payments.
struct Group {
    folders: [Published; 3],
    generations: [u64; 3],
    required: Vec<Location>,
    limit: u32,
    /// Branches of each folder whose repository is uncertain.
    uncertain: [&'static [&'static str]; 3],
    located: bool,
    /// The service saw a folder that did not answer.
    undecided: bool,
    /// The publications that proved the selection before the folders were read.
    proved: Vec<MemberPublication>,
    /// The service saw a folder that answered from two publications.
    mixed: bool,
    /// Directories and named gaps of the whole read, below its own bounds.
    work: Option<(u32, u32)>,
    /// Folders beside these three whose typed locations nobody could prove.
    unproved: Vec<IndexId>,
}

impl Group {
    fn page(&self, token: Option<&str>) -> Result<LocationTreeReply> {
        self.asked(token).map(|(reply, _)| reply)
    }

    /// The page, and what each folder was asked for.
    fn asked(&self, token: Option<&str>) -> Result<(LocationTreeReply, Vec<(u32, u32)>)> {
        let selection = LocationSet {
            include: FOLDERS
                .iter()
                .map(|(id, _)| LocationArm {
                    mode: LocationMode::Subtree,
                    at: at(*id, ""),
                })
                .collect(),
            exclude: vec![at(PAYMENTS, "vendor")],
        };
        let read = TreeRead {
            label: "group:Team",
            selection: &selection,
            scope: digest(0x11),
            proved: &self.proved,
            unproved: &self.unproved,
            located: self.located,
            undecided: self.undecided,
            mixed: self.mixed,
            request: digest(0x22),
            continuation: token,
            limit: self.limit,
            max_bytes: 262_144,
        };
        let mut cursor = TreeCursor::new(read.position()?, self.limit);
        if let Some((directories, gaps)) = self.work {
            cursor.next.directories = directories;
            cursor.next.gaps = gaps;
        }
        let mut asked = Vec::new();
        let mut answers = Vec::new();
        for (n, (index_id, name)) in FOLDERS.into_iter().enumerate() {
            let share = cursor.next();
            asked.push((share.position, share.limit));
            let own = |at: &&Location| at.index_id == index_id;
            let member = LocationTreeMember {
                index_id,
                roots: vec![TreeRoot {
                    source_root_id: root(index_id),
                    aliases: vec![],
                }],
                include: vec![EffectiveArm {
                    at: at(index_id, ""),
                    repository: None,
                }],
                exclude: selection.exclude.iter().filter(own).cloned().collect(),
                required: self.required.iter().filter(own).cloned().collect(),
                repositories: vec![],
                parent: None,
                depth: 8,
                repositories_only: false,
                position: share.position,
                limit: share.limit,
                max_bytes: 262_144,
                directories: share.directories,
                gaps: share.gaps,
            };
            let reply = match &self.folders[n] {
                Files(files) | Stopped(files) => {
                    let gaps: Vec<_> = self.uncertain[n]
                        .iter()
                        .map(|path| json!({"path": path, "reason": "marker_invalid"}))
                        .collect();
                    let known = BTreeMap::from([(
                        root(index_id),
                        serde_json::from_value(json!({"repositories": [], "gaps": gaps}))?,
                    )]);
                    let mut tree = TreeBuilder::new(&member, &known)?;
                    for path in *files {
                        tree.push(path)?;
                    }
                    let revision = RevisionToken {
                        generation: self.generations[n],
                        ..REVISION.parse()?
                    };
                    Some(tree.finish(revision, matches!(self.folders[n], Files(_)))?)
                }
                Nothing => Some(LocationTreeMemberReply::Unpublished),
                Lost => None,
            };
            if let Some(LocationTreeMemberReply::Page(page)) = &reply {
                cursor.take(page);
            }
            answers.push(TreeAnswer {
                unavailable: None,
                index_id,
                name: name.into(),
                reply,
            });
        }
        Ok((read.reply(answers)?, asked))
    }

    fn refused(&self, token: Option<&str>) -> TreeRefused {
        self.page(token).unwrap_err().downcast().unwrap()
    }
}

/// Payments has 3 rows, Exporter 2 and Ledger 3.
fn group() -> Group {
    Group {
        folders: [
            Files(&["src/main.rs", "docs/guide.md", "vendor/lib.rs"]),
            Files(&["src/lib.rs"]),
            Files(&["2026/may.csv", "2027/june.csv"]),
        ],
        generations: [7, 7, 7],
        required: vec![],
        limit: 100,
        uncertain: [&[]; 3],
        located: false,
        undecided: false,
        proved: vec![],
        mixed: false,
        work: None,
        unproved: vec![],
    }
}

fn shown(reply: &LocationTreeReply) -> Vec<(IndexId, &str)> {
    reply
        .rows
        .iter()
        .map(|row| (row.at.index_id, row.path.as_str()))
        .collect()
}

const ROWS: [(IndexId, &str); 8] = [
    (PAYMENTS, "."),
    (PAYMENTS, "docs"),
    (PAYMENTS, "src"),
    (EXPORTER, "."),
    (EXPORTER, "src"),
    (LEDGER, "."),
    (LEDGER, "2026"),
    (LEDGER, "2027"),
];

#[test]
fn a_group_shows_each_folder_in_turn_without_its_exclusion() -> Result<()> {
    let reply = group().page(None)?;
    assert_eq!(shown(&reply), ROWS);
    assert_eq!(reply.total, ResultTotal::Exact { count: 8 });
    assert_eq!(reply.continuation, None);
    assert_eq!(reply.status.scope, "group:Team");
    assert_eq!(reply.status.coverage, CoverageState::Complete);
    assert_eq!(reply.status.selection.exclude, [at(PAYMENTS, "vendor")]);
    let names: Vec<_> = reply
        .status
        .members
        .iter()
        .map(|member| member.name.as_str())
        .collect();
    assert_eq!(names, ["Payments", "Exporter", "Ledger"]);
    Ok(())
}

/// At every page size, the joined pages are the one list, and each page
/// reports the total of the whole selection.
#[test]
fn pages_cross_folders_without_a_gap_or_repeat() -> Result<()> {
    for limit in 1..=8 {
        let mut group = group();
        group.limit = limit;
        let mut joined = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let reply = group.page(token.as_deref())?;
            assert_eq!(reply.total, ResultTotal::Exact { count: 8 }, "{limit}");
            joined.extend(
                shown(&reply)
                    .into_iter()
                    .map(|(id, path)| (id, path.to_owned())),
            );
            token = reply.continuation;
            if token.is_none() {
                break;
            }
            assert_eq!(joined.len() % limit as usize, 0, "{limit}");
        }
        let expected: Vec<_> = ROWS
            .iter()
            .map(|(id, path)| (*id, path.to_string()))
            .collect();
        assert_eq!(joined, expected, "{limit}");
    }
    Ok(())
}

/// The second page of four rows starts at the second row of Exporter.
#[test]
fn each_folder_is_asked_only_for_its_own_rows() -> Result<()> {
    let mut group = group();
    group.limit = 4;
    let (first, asked) = group.asked(None)?;
    assert_eq!(asked, [(0, 4), (0, 1), (0, 0)]);
    let (_, asked) = group.asked(first.continuation.as_deref())?;
    assert_eq!(asked, [(4, 4), (1, 4), (0, 3)]);
    Ok(())
}

/// The token binds the publication of every folder, also of one whose rows
/// are not on either page.
#[test]
fn a_change_of_any_folder_makes_the_token_stale() -> Result<()> {
    let mut group = group();
    group.limit = 2;
    let token = group.page(None)?.continuation;
    assert!(token.is_some());
    for n in 0..3 {
        group.generations = [7, 7, 7];
        group.generations[n] = 8;
        assert_eq!(
            group.refused(token.as_deref()),
            TreeRefused::StaleContinuation,
            "{n}"
        );
    }
    // The stale token comes before a location that is missing now.
    group.required = vec![at(LEDGER, "2025")];
    assert_eq!(
        group.refused(token.as_deref()),
        TreeRefused::StaleContinuation
    );
    assert_eq!(group.refused(None), TreeRefused::LocationNotFound);
    Ok(())
}

/// A folder without an answer is a gap. The others still show their rows,
/// but no total is exact and no page follows.
#[test]
fn a_folder_that_gives_no_page_is_a_gap_and_ends_paging() -> Result<()> {
    let not_indexed = Some(UnavailableCause::NotIndexed);
    for (missing, cause) in [(Nothing, not_indexed), (Lost, None)] {
        let mut group = group();
        group.folders[1] = missing;
        group.limit = 4;
        let reply = group.page(None)?;
        assert_eq!(
            shown(&reply),
            [
                (PAYMENTS, "."),
                (PAYMENTS, "docs"),
                (PAYMENTS, "src"),
                (LEDGER, "."),
            ]
        );
        assert_eq!(reply.total, ResultTotal::AtLeast { count: 6 });
        assert_eq!(reply.continuation, None);
        assert_eq!(
            reply.status.coverage_gaps,
            [CoverageGap::MemberUnavailable {
                index_id: EXPORTER,
                cause
            }]
        );
        // The status names only folders that answered.
        assert!(
            reply
                .status
                .members
                .iter()
                .all(|member| member.index_id != EXPORTER)
        );
        assert_eq!(reply.status.selection.include.len(), 2);
    }
    // Nothing is indexed yet: the tree of the whole group is empty and says so,
    // and a location that the caller names is not there.
    let mut empty = group();
    empty.folders = [Nothing, Nothing, Nothing];
    let reply = empty.page(None)?;
    assert!(reply.rows.is_empty() && reply.status.members.is_empty());
    assert_eq!(reply.total, ResultTotal::AtLeast { count: 0 });
    assert_eq!(reply.continuation, None);
    assert_eq!(
        reply.status.coverage_gaps,
        FOLDERS.map(|(index_id, _)| CoverageGap::MemberUnavailable {
            index_id,
            cause: not_indexed
        })
    );
    empty.located = true;
    assert_eq!(empty.refused(None), TreeRefused::LocationNotFound);
    Ok(())
}

/// A folder that did not answer leaves a token undecided: the page is partial
/// with no rows and no token, whatever position the token claims.
#[test]
fn a_resumed_page_with_a_silent_folder_decides_nothing_about_its_token() -> Result<()> {
    let mut group = group();
    group.limit = 2;
    let token = group.page(None)?.continuation;
    let past = read_continuation::issue(
        &digest(0x22),
        &read_continuation::state_digest(&digest(0x11), &[], &[TREE_VERSION])?,
        u32::MAX,
    )?;
    group.folders[1] = Lost;
    group.undecided = true;
    for token in [token.as_deref(), Some(past.as_str())] {
        let reply = group.page(token)?;
        assert!(reply.rows.is_empty() && reply.continuation.is_none());
        assert_eq!(
            reply.status.coverage_gaps,
            [CoverageGap::MemberUnavailable {
                index_id: EXPORTER,
                cause: None
            }]
        );
    }
    Ok(())
}

/// The proof of the selection names a publication of Exporter. When Exporter
/// then says that it has none, the token is stale before its position is judged.
/// When it gives no answer, nothing is decided.
#[test]
fn a_folder_without_its_proved_publication_makes_the_token_stale() -> Result<()> {
    let mut group = group();
    group.limit = 2;
    group.proved = vec![MemberPublication {
        index_id: EXPORTER,
        revision: Some(RevisionToken {
            generation: 7,
            ..REVISION.parse()?
        }),
    }];
    let good = group.page(None)?.continuation.unwrap();
    let past = format!("{}ffffffff", &good[..good.len() - 8]);
    assert_eq!(group.refused(Some(&past)), TreeRefused::ContinuationInvalid);
    group.folders[1] = Nothing;
    group.mixed = true;
    for token in [&good, &past] {
        assert_eq!(group.refused(Some(token)), TreeRefused::StaleContinuation);
    }
    // The version and the request come before it.
    let other = read_continuation::issue(&digest(0x33), &digest(0x44), 2)?;
    for (token, refused) in [
        ("p_zz", TreeRefused::ContinuationInvalid),
        (other.as_str(), TreeRefused::ContinuationMismatch),
    ] {
        assert_eq!(group.refused(Some(token)), refused);
    }
    group.folders[1] = Lost;
    group.mixed = false;
    group.undecided = true;
    for token in [&good, &past] {
        let reply = group.page(Some(token))?;
        assert!(reply.rows.is_empty() && reply.continuation.is_none());
        assert_eq!(reply.status.coverage, CoverageState::Partial);
    }
    Ok(())
}

/// A folder that ran out of time cannot prove where an earlier page ended, so
/// a resumed page shows nothing after it.
#[test]
fn a_resumed_page_shows_no_row_after_a_folder_that_ran_out_of_time() -> Result<()> {
    let mut group = group();
    group.limit = 4;
    let token = group.page(None)?.continuation;
    group.folders[1] = Stopped(&["src/lib.rs"]);
    let (reply, asked) = group.asked(token.as_deref())?;
    assert_eq!(asked, [(4, 4), (1, 4), (0, 0)]);
    assert!(reply.rows.is_empty() && reply.continuation.is_none());
    assert_eq!(reply.total, ResultTotal::AtLeast { count: 8 });
    assert_eq!(reply.status.coverage_gaps, [CoverageGap::TimeBudget {}]);
    Ok(())
}

/// The earlier page may end exactly where a folder begins. That folder starts
/// at its own first row then, and still proves no order when it stops early.
#[test]
fn a_resumed_page_shows_nothing_from_a_folder_that_starts_and_stops() -> Result<()> {
    let mut group = group();
    group.limit = 3;
    let token = group.page(None)?.continuation;
    let (reply, asked) = group.asked(token.as_deref())?;
    assert_eq!(asked, [(3, 3), (0, 3), (0, 1)]);
    assert_eq!(shown(&reply), ROWS[3..6]);
    group.folders[1] = Stopped(&["src/lib.rs"]);
    let reply = group.page(token.as_deref())?;
    assert!(reply.rows.is_empty() && reply.continuation.is_none());
    assert_eq!(reply.total, ResultTotal::AtLeast { count: 8 });
    assert_eq!(reply.status.coverage_gaps, [CoverageGap::TimeBudget {}]);
    Ok(())
}

/// Rows of a folder that finished do not survive a later one that did not:
/// the page is settled as a whole.
#[test]
fn a_later_folder_that_stops_takes_back_the_rows_before_it() -> Result<()> {
    let mut group = group();
    group.limit = 4;
    let token = group.page(None)?.continuation;
    group.folders[2] = Stopped(&["2026/may.csv"]);
    let (reply, asked) = group.asked(token.as_deref())?;
    assert_eq!(asked, [(4, 4), (1, 4), (0, 3)]);
    assert!(reply.rows.is_empty() && reply.continuation.is_none());
    assert_eq!(reply.total, ResultTotal::AtLeast { count: 7 });
    // The same cut on a first page keeps its rows and says it is partial.
    let first = group.page(None)?;
    assert_eq!(shown(&first), ROWS[..4]);
    assert_eq!(first.total, ResultTotal::AtLeast { count: 7 });
    assert_eq!(first.continuation, None);
    Ok(())
}

/// Row 15: a folder whose typed locations nobody could prove may hold more of
/// the tree. What the others show stays, as the least there is, and no page
/// follows or continues it.
#[test]
fn an_unproved_folder_leaves_the_tree_open() -> Result<()> {
    let mut group = group();
    group.limit = 4;
    let exact = group.page(None)?;
    assert_eq!(exact.total, ResultTotal::Exact { count: 8 });
    let token = exact.continuation.expect("more rows follow");
    assert_eq!(shown(&group.page(Some(&token))?), ROWS[4..]);

    group.unproved = vec![IndexId::from_identity(Incarnation::from_bytes([8; 16]))];
    let gap = CoverageGap::MemberUnavailable {
        index_id: group.unproved[0],
        cause: None,
    };
    let open = group.page(None)?;
    assert_eq!(shown(&open), ROWS[..4]);
    assert_eq!(open.total, ResultTotal::AtLeast { count: 8 });
    assert_eq!(open.continuation, None);
    assert_eq!(open.status.coverage_gaps, std::slice::from_ref(&gap));
    // Nothing shows where the earlier page ended now.
    let resumed = group.page(Some(&token))?;
    assert_eq!(shown(&resumed), []);
    assert_eq!(resumed.total, ResultTotal::AtLeast { count: 8 });
    assert_eq!(resumed.continuation, None);
    assert_eq!(resumed.status.coverage_gaps, [gap]);
    Ok(())
}

/// Row 15: the first directory past the bound settles the part. Whatever is
/// published after it adds nothing, not even to a directory already counted.
#[test]
fn nothing_is_added_after_the_first_directory_over_the_bound() -> Result<()> {
    let member = LocationTreeMember {
        index_id: PAYMENTS,
        roots: vec![TreeRoot {
            source_root_id: root(PAYMENTS),
            aliases: vec![],
        }],
        include: vec![EffectiveArm {
            at: at(PAYMENTS, ""),
            repository: None,
        }],
        exclude: vec![],
        required: vec![],
        repositories: vec![],
        parent: None,
        depth: 8,
        repositories_only: false,
        position: 0,
        limit: 100,
        max_bytes: 262_144,
        directories: 2,
        gaps: 0,
    };
    let known = BTreeMap::from([(
        root(PAYMENTS),
        serde_json::from_value(json!({"repositories": []}))?,
    )]);
    let page = |directories, files: &[&str]| -> Result<(usize, LocationTreePage)> {
        let member = LocationTreeMember {
            directories,
            ..member.clone()
        };
        let mut tree = TreeBuilder::new(&member, &known)?;
        // As a walk of the published paths does.
        let mut added = 0;
        for path in files {
            added += 1;
            tree.push(path)?;
            if tree.full() {
                break;
            }
        }
        // A caller that does not stop changes nothing.
        for path in &files[added..] {
            tree.push(path)?;
        }
        match tree.finish(REVISION.parse()?, true)? {
            LocationTreeMemberReply::Page(page) => Ok((added, page)),
            other => anyhow::bail!("a page, got {other:?}"),
        }
    };
    let files = [
        "a.rs",
        "docs/one.md",
        "src/b.rs",
        "docs/deep/two.md",
        "z/c.rs",
    ];
    // The root and `docs` fill the bound; `src` is the first one over it.
    let (added, cut) = page(2, &files)?;
    assert_eq!(added, 3);
    assert_eq!(cut.total, ResultTotal::AtLeast { count: 2 });
    assert_eq!(cut.gaps, [CoverageGap::SizeBudget {}]);
    let rows: Vec<_> = cut.rows.iter().map(|row| row.path.as_str()).collect();
    assert_eq!(rows, [".", "docs"]);
    assert!(!cut.rows[1].children, "`docs/deep` came after the bound");
    // No room at all ends at the first file.
    let (added, none) = page(0, &files)?;
    assert_eq!((added, none.rows.len()), (1, 0));
    assert_eq!(none.total, ResultTotal::AtLeast { count: 0 });
    // Exactly enough is a complete part.
    let (added, whole) = page(5, &files)?;
    assert_eq!(added, 5);
    assert_eq!(whole.total, ResultTotal::Exact { count: 5 });
    assert_eq!(whole.gaps, []);
    Ok(())
}

/// The first directory over the bound also ends the work inside its own file:
/// the deeper ones are not looked at.
#[test]
fn a_deep_file_ends_at_its_first_directory_over_the_bound() {
    use crate::location_tree::{Seen, admit};
    let looked_at = |bound: usize| {
        let mut looked = 0;
        let mut rows = BTreeMap::new();
        let levels = (0..1_000_u32).map(|level| {
            looked += 1;
            let names = vec!["d".to_owned(); level as usize];
            let children = level < 999;
            ((0, names), Seen { level, children })
        });
        let all = admit(&mut rows, bound, levels);
        (all, looked, rows.len())
    };
    assert_eq!(looked_at(0), (false, 1, 0));
    assert_eq!(looked_at(2), (false, 3, 2));
    assert_eq!(looked_at(1_000), (true, 1_000, 1_000));
}

/// The directory bound belongs to the read, not to each of its folders.
#[test]
fn folders_share_one_directory_bound() -> Result<()> {
    let mut group = group();
    group.work = Some((8, 253));
    let whole = group.page(None)?;
    assert_eq!(whole.total, ResultTotal::Exact { count: 8 });
    assert_eq!(whole.status.coverage, CoverageState::Complete);
    // Payments counts three. One is left for Exporter and none for Ledger.
    group.work = Some((4, 253));
    let cut = group.page(None)?;
    assert_eq!(shown(&cut), ROWS[..4]);
    assert_eq!(cut.total, ResultTotal::AtLeast { count: 4 });
    assert_eq!(cut.status.coverage_gaps, [CoverageGap::SizeBudget {}]);
    assert_eq!(cut.continuation, None);
    Ok(())
}

/// So does the bound on named gaps.
#[test]
fn folders_share_one_bound_on_named_gaps() -> Result<()> {
    let mut group = group();
    group.uncertain = [&["docs", "src"], &["old", "src"], &["2026"]];
    let uncertain = |index_id, path| CoverageGap::RepositoryUncertain {
        at: at(index_id, path),
    };
    let named = [
        uncertain(PAYMENTS, "docs"),
        uncertain(PAYMENTS, "src"),
        uncertain(EXPORTER, "old"),
        uncertain(EXPORTER, "src"),
        uncertain(LEDGER, "2026"),
    ];
    group.work = Some((100, 5));
    assert_eq!(group.page(None)?.status.coverage_gaps, named);
    group.work = Some((100, 3));
    let cut = group.page(None)?;
    let expected = [&named[..3], &[CoverageGap::SizeBudget {}]].concat();
    assert_eq!(cut.status.coverage_gaps, expected);
    // Gaps that are not named leave the count of rows exact.
    assert_eq!(cut.total, ResultTotal::Exact { count: 8 });
    Ok(())
}

/// A changed publication is told before a position that no page issued.
#[test]
fn a_changed_folder_comes_before_an_invalid_position() -> Result<()> {
    let mut group = group();
    group.limit = 2;
    let token = group.page(None)?.continuation.unwrap();
    for position in ["00000000", "00000008", "0000ffff"] {
        let token = format!("{}{position}", &token[..token.len() - 8]);
        group.generations = [7, 7, 7];
        assert_eq!(
            group.refused(Some(&token)),
            TreeRefused::ContinuationInvalid,
            "{position}"
        );
        group.generations = [7, 7, 8];
        assert_eq!(
            group.refused(Some(&token)),
            TreeRefused::StaleContinuation,
            "{position}"
        );
    }
    Ok(())
}

/// A folder without a selected file is no refusal while another one has some.
#[test]
fn only_a_selection_without_any_file_is_empty() -> Result<()> {
    let mut group = group();
    group.folders[0] = Files(&["vendor/lib.rs"]);
    assert_eq!(group.page(None)?.total, ResultTotal::Exact { count: 5 });
    group.folders = [Files(&["vendor/lib.rs"]), Files(&[]), Files(&[])];
    assert_eq!(group.refused(None), TreeRefused::SelectionEmpty);
    Ok(())
}
