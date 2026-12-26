// SPDX-License-Identifier: Apache-2.0
//! The expected folders are worked out by hand from the numbers beside them.
use super::super::{FileKind, FolderCount};
use super::*;
use crate::{
    generated_files::{KeptClass, KeptFolder, KeptFolders},
    identity::Incarnation,
    index_catalog::SourceRootId,
};

const LIMITS: AllowedSize = AllowedSize {
    source_bytes: 4096 * MIB,
    files: 100_000,
    extracted_bytes: 8192 * MIB,
};
const MIB: u64 = 1 << 20;
use FileKind::{Document, Other, SourceCode};

/// (source and path, files, MiB, kind). Without a path the files lie directly in
/// the source folder.
type Row<'a> = (&'a str, u64, u64, FileKind);

fn tree(rows: &[Row<'_>]) -> FolderTree {
    let mut count = FolderCount::new(vec!["s".into(), "t".into()], false);
    for (path, files, mib, kind) in rows {
        let mut parts = path.split('/');
        let source = usize::from(parts.next() == Some("t"));
        let folder = count.folder(source, parts);
        for _ in 0..*files {
            let size = IndexedSize {
                source_bytes: mib * MIB / files,
                files: 1,
                extracted_bytes: None,
            };
            count.add(folder, size, *kind);
        }
    }
    count.finish()
}

fn go() -> Result<()> {
    Ok(())
}

fn room(folders: usize) -> Room<'static> {
    Room {
        folders,
        storable: &|_| true,
    }
}

fn outcome(tree: &FolderTree, room: Room<'_>) -> Result<Vec<String>, SizeLimit> {
    match choose(tree, &LIMITS, room, &go).unwrap() {
        SizeChoice::Fits => Ok(vec![]),
        SizeChoice::LeaveOut(folders) => Ok(folders
            .into_iter()
            .map(|chosen| format!("{}/{}", chosen.folder.source, chosen.folder.path))
            .collect()),
        SizeChoice::NotEnough(limit) => Err(limit),
    }
}

fn chosen(rows: &[Row<'_>]) -> Vec<String> {
    outcome(&tree(rows), room(64)).expect("some folders are enough")
}

fn folder(path: &str) -> KeptFolders {
    KeptFolders::Folder(KeptFolder {
        root: SourceRootId::from_identity(Incarnation::from_bytes([1; 16])),
        path: path.into(),
    })
}

#[test]
fn an_index_at_its_limits_is_left_alone_and_one_more_file_is_not() {
    let nothing: [&str; 0] = [];
    assert_eq!(
        chosen(&[("s/a", 1, 1, Other), ("s", 99_999, 4095, Other)]),
        nothing
    );
    assert_eq!(
        chosen(&[("s/a", 2, 1, Other), ("s", 99_999, 1, Other)]),
        ["s/a"]
    );
    assert_eq!(
        chosen(&[("s/a", 2, 2, Other), ("s", 9, 4095, Other)]),
        ["s/a"]
    );
}

#[test]
fn the_folder_deep_down_goes_and_what_lies_beside_it_stays() {
    // `c` holds nothing but `data`, so the shorter path stands for both.
    let rows = [
        ("s/src", 5000, 100, SourceCode),
        ("s/a/b/c/data", 20_000, 5000, Other),
        ("s/a/b/notes", 300, 100, Other),
    ];
    assert_eq!(chosen(&rows), ["s/a/b/c"]);
}

#[test]
fn a_first_level_folder_of_loose_files_goes_as_a_whole() {
    let rows = [
        ("s/src", 5000, 100, SourceCode),
        ("s/dump", 120_000, 1000, Other),
    ];
    assert_eq!(chosen(&rows), ["s/dump"]);
}

/// 28 runs with the same parts, of which one is the largest.
#[test]
fn one_part_of_every_run_goes_and_the_other_parts_stay() {
    let runs = (1..=28).map(|run| format!("s/testdata/run{run:02}"));
    let parts = runs
        .flat_map(|run| {
            [("logs", 900, 150), ("cache", 950, 20), ("output", 700, 10)]
                .map(|(part, files, mib)| (format!("{run}/{part}"), files, mib))
        })
        .collect::<Vec<_>>();
    let mut rows = parts
        .iter()
        .map(|(path, files, mib)| (&**path, *files, *mib, Other))
        .collect::<Vec<_>>();
    rows.push(("s/src", 40_000, 2400, Other));
    // 7440 MiB and 111,400 files. Without the logs 3240 MiB and 86,200 files.
    let logs = (1..=28)
        .map(|run| format!("s/testdata/run{run:02}/logs"))
        .collect::<Vec<_>>();
    assert_eq!(chosen(&rows), logs);

    // A kept run keeps its log, and the folders above it stay. The others go.
    for kept in [
        "testdata/run05/logs",
        "testdata/run05",
        "testdata/run05/logs/a.md",
    ] {
        let mut tree = tree(&rows);
        tree.keep("s", folder(kept));
        let mut others = logs.clone();
        others.remove(4);
        assert_eq!(outcome(&tree, room(64)), Ok(others), "{kept}");
    }
    // Another source folder with the same path is not kept.
    let mut tree = tree(&rows);
    tree.keep("t", folder("testdata/run05"));
    assert_eq!(outcome(&tree, room(64)), Ok(logs));
}

/// 5000 MiB. Without the 1000 of `testdata/b` it fits. If every folder `logs` in
/// a subfolder of `testdata` is kept, `testdata/b` holds one and stays.
#[test]
fn a_kept_class_of_folders_stays_and_so_does_what_holds_it() {
    let rows = [
        ("s/testdata/a/logs", 10, 2000, Other),
        ("s/testdata/b/logs", 1000, 1000, Other),
        ("s/dump", 2000, 2000, Other),
    ];
    assert_eq!(chosen(&rows), ["s/testdata/b"]);
    let mut tree = tree(&rows);
    let kept = KeptFolders::Class(KeptClass {
        root: SourceRootId::from_identity(Incarnation::from_bytes([1; 16])),
        parent: "testdata".into(),
        name: "logs".into(),
    });
    tree.keep("s", kept);
    assert_eq!(outcome(&tree, room(64)), Ok(vec!["s/dump".into()]));
}

#[test]
fn of_many_equal_folders_only_as_many_go_as_needed() {
    // 5780 MiB. 11 runs would be enough, and 12 leave room up to 95 percent.
    let paths = (0..33)
        .map(|run| format!("s/runs/r{run:02}"))
        .collect::<Vec<_>>();
    let mut rows = paths
        .iter()
        .map(|path| (&**path, 3000, 160, Other))
        .collect::<Vec<_>>();
    rows.push(("s/src", 7000, 500, SourceCode));
    assert_eq!(chosen(&rows), paths[..12]);
    rows.reverse();
    assert_eq!(chosen(&rows), paths[..12], "in any order");
}

#[test]
fn many_small_folders_go_with_the_folder_that_holds_them() {
    let paths = (0..100_000)
        .map(|at| format!("s/flat/d{at:06}"))
        .collect::<Vec<_>>();
    let mut rows = paths
        .iter()
        .map(|path| (&**path, 1, 0, Other))
        .collect::<Vec<_>>();
    rows.push(("s/src", 7000, 100, SourceCode));
    assert_eq!(chosen(&rows), ["s/flat"]);
}

#[test]
fn two_large_folders_in_different_places_go_without_what_lies_beside_them() {
    let rows = [
        ("s/src", 100, 100, SourceCode),
        ("s/x/y/big", 900, 5000, Other),
        ("s/x/small", 100, 100, Other),
        ("s/z/w/huge", 900, 5000, Other),
        ("s/z/little", 100, 100, Other),
    ];
    assert_eq!(chosen(&rows), ["s/x/y", "s/z/w"]);
}

#[test]
fn of_two_source_folders_the_smaller_folder_that_is_enough_goes() {
    let rows = [("s/data", 10, 3000, Other), ("t/data", 10, 2000, Other)];
    assert_eq!(chosen(&rows), ["t/data"]);
}

#[test]
fn source_code_and_documents_count_more_than_other_files() {
    // `work` and `letters` are smaller, but each counts three times.
    for (name, kind) in [("s/work", SourceCode), ("s/letters", Document)] {
        let rows = [
            ("s", 75_000, 100, SourceCode),
            (name, 10_000, 10, kind),
            ("s/cache", 20_000, 20, Other),
        ];
        assert_eq!(chosen(&rows), ["s/cache"], "{name}");
    }
    // 50 packages with 120,000 files.
    let paths = (10..60)
        .flat_map(|at| {
            [("fixtures", Other), ("src", SourceCode)]
                .map(|(part, kind)| (format!("s/packages/p{at}/{part}"), kind))
        })
        .collect::<Vec<_>>();
    let rows = paths
        .iter()
        .map(|(path, kind)| (&**path, 1200, 50, *kind))
        .collect::<Vec<_>>();
    let fixtures = paths.iter().filter(|(_, kind)| *kind == Other);
    let fixtures = fixtures.map(|(path, _)| path.clone()).collect::<Vec<_>>();
    assert_eq!(chosen(&rows), fixtures);
}

/// `src` would be the cheapest, but it holds all source code.
#[test]
fn a_choice_that_takes_all_source_code_is_not_compared() {
    let rows = [
        ("s/data", 75_000, 75, Other),
        ("s/src", 6000, 6, SourceCode),
        ("s/dump", 20_000, 20, Other),
    ];
    assert_eq!(chosen(&rows), ["s/dump"]);
}

/// Five source files are kept like 6000. A folder of data beside them goes, also
/// where that leaves out far more, and without one nothing is proposed.
#[test]
fn a_few_source_files_are_not_all_taken_either() {
    let loose = [("s", 99_999, 100, Other), ("s/src", 5, 1, SourceCode)];
    assert_eq!(outcome(&tree(&loose), room(64)), Err(SizeLimit::Files));
    for code in [1, 9] {
        let rows = [
            ("s", 80_000, 80, Other),
            ("s/src", code, 1, SourceCode),
            ("s/data", 20_000, 20, Other),
        ];
        assert_eq!(chosen(&rows), ["s/data"], "{code}");
    }
    // Some of the source code may go. One script beside the data stays.
    let rows = [
        ("s", 99_999, 100, Other),
        ("s", 1, 0, SourceCode),
        ("s/src", 5, 1, SourceCode),
    ];
    assert_eq!(chosen(&rows), ["s/src"]);
}

/// Both cases have several folders of which none alone is enough.
#[test]
fn only_folders_that_help_go_and_source_code_goes_last() {
    let rows = [
        ("s/export", 300, 3584, Other),
        ("s/logs-a", 80_000, 100, Other),
        ("s/logs-b", 80_000, 100, Other),
        ("s/src", 20_300, 100, SourceCode),
    ];
    // Only the number of files is exceeded, and 20,600 stay.
    assert_eq!(chosen(&rows), ["s/logs-a", "s/logs-b"]);
    // Also where only two folders may go, `export` does not take a place.
    let logs = ["s/logs-a", "s/logs-b"].map(String::from);
    assert_eq!(outcome(&tree(&rows), room(2)), Ok(logs.into()));

    for scripts in [0, 1] {
        let rows = [
            ("s/src", 90_000, 100, SourceCode),
            ("s/a", 85_000, 100, Other),
            ("s/b", 85_000, 100, Other),
            ("s/c", 60_000 - scripts, 100, Other),
            ("s/c", scripts, 0, SourceCode),
        ];
        let rows = &rows[..if scripts == 0 { 4 } else { 5 }];
        assert_eq!(chosen(rows), ["s/a", "s/b", "s/c"]);
    }
}

/// The documents come last, and with them `more` is not needed any longer.
#[test]
fn a_folder_that_a_later_one_makes_needless_stays() {
    let rows = [
        ("s", 60_000, 60, Other),
        ("s/more", 30_000, 30, Other),
        ("s/some", 20_000, 20, Other),
        ("s/letters", 90_000, 90, Document),
    ];
    // 200,000 files. Without these two 90,000 stay.
    assert_eq!(chosen(&rows), ["s/some", "s/letters"]);
}

/// Everything but the kept folders must go down to 4096 MiB, and both choices of
/// a case take exactly that: 1920 of 6016 MiB, then 3072 of 7168. The subfolders
/// of one folder are found first. The other choice needs a second step and wins
/// by fewer paths, or by the higher level with as many. Room would cost too much.
#[test]
fn equal_choices_are_settled_by_number_and_level_also_after_several_steps() {
    let decided = |rows: &[Row<'_>], kept: &[(&str, u64)]| {
        let mut rows = rows.to_vec();
        let kept: Vec<_> = kept
            .iter()
            .map(|(path, mib)| (format!("s/{path}/kept"), *mib))
            .collect();
        for (path, mib) in &kept {
            rows.push((path, 1, *mib, Other));
        }
        let mut tree = tree(&rows);
        for (path, _) in &kept {
            tree.keep("s", folder(path.strip_prefix("s/").unwrap()));
        }
        outcome(&tree, room(64)).unwrap()
    };
    let fewer = [
        ("s/a/one", 4, 640, Other),
        ("s/a/two", 4, 640, Other),
        ("s/a/three", 4, 640, Other),
        ("s/p/large", 8, 1280, Other),
        ("s/q/small", 4, 640, Other),
    ];
    assert_eq!(
        decided(&fewer, &[("a", 700), ("p", 738), ("q", 738)]),
        ["s/p/large", "s/a/one"],
        "two paths instead of three"
    );
    let higher = [
        ("s/a/deep/one", 8, 1536, Other),
        ("s/a/deep/two", 8, 1536, Other),
        ("s/p/large", 12, 2304, Other),
        ("s/q/small", 4, 768, Other),
    ];
    assert_eq!(
        decided(&higher, &[("a/deep", 340), ("p", 342), ("q", 342)]),
        ["s/p/large", "s/q/small"]
    );
}

#[test]
fn room_to_grow_never_hides_more_than_a_deeper_choice_that_is_enough() {
    // Without `export` 99,000 files stay. Without `records` it would be 95,000.
    let rows = [
        ("s", 95_000, 95, Other),
        ("s/records", 4000, 4, Other),
        ("s/records/export", 2000, 2, Other),
    ];
    assert_eq!(chosen(&rows), ["s/records/export"]);
    // 4150 MiB. Without `dump` 4000 stay. With `mod` too there would be room.
    let rows = [
        ("s", 10, 3870, Other),
        ("s/lib", 20, 1, SourceCode),
        ("s/dump", 10, 150, Other),
        ("s/src/mod", 20, 129, SourceCode),
    ];
    assert_eq!(chosen(&rows), ["s/dump"]);
    // `near` is enough. `far` costs a little more and leaves room.
    let rows = [
        ("s", 90_000, 90, Other),
        ("s/near", 4500, 5, Other),
        ("s/far", 9500, 10, Other),
    ];
    assert_eq!(chosen(&rows), ["s/far"]);
}

#[test]
fn a_kept_folder_does_not_end_the_search_among_its_neighbors() {
    let rows = [
        ("s", 10, 2500, Other),
        ("s/runs/r0", 10, 1000, Other),
        ("s/runs/r1", 10, 999, Other),
        ("s/runs/r2", 10, 998, Other),
        ("s/runs/r3", 10, 997, Other),
    ];
    // 6494 MiB: r1, r2 and r3 must go to stay within 4096.
    let mut tree = tree(&rows);
    tree.keep("s", folder("runs/r0"));
    let expected = ["s/runs/r1", "s/runs/r2", "s/runs/r3"].map(String::from);
    assert_eq!(outcome(&tree, room(64)), Ok(expected.into()));
}

#[test]
fn a_choice_fits_into_the_room_that_is_left() {
    // 13 folders of 400 MiB. 3 must go, and 4 leave room.
    let paths = (10..23).map(|at| format!("s/f{at}")).collect::<Vec<_>>();
    let rows = paths
        .iter()
        .map(|path| (&**path, 10, 400, Other))
        .collect::<Vec<_>>();
    let tree = tree(&rows);
    assert_eq!(outcome(&tree, room(4)), Ok(paths[..4].into()));
    assert_eq!(outcome(&tree, room(3)), Ok(paths[..3].into()));
    assert_eq!(outcome(&tree, room(2)), Err(SizeLimit::SourceBytes));
    assert_eq!(outcome(&tree, room(0)), Err(SizeLimit::SourceBytes));
    let three = |folders: &[ChosenFolder]| folders.len() <= 3;
    let stored = Room {
        folders: 64,
        storable: &three,
    };
    assert_eq!(outcome(&tree, stored), Ok(paths[..3].into()));
    let none = Room {
        folders: 64,
        storable: &|_| false,
    };
    assert_eq!(outcome(&tree, none), Err(SizeLimit::SourceBytes));
}

#[test]
fn nothing_goes_if_it_would_not_be_enough_or_would_leave_nothing() {
    assert_eq!(
        outcome(&tree(&[("s", 120_000, 1, Other)]), room(64)),
        Err(SizeLimit::Files)
    );
    assert_eq!(
        outcome(&tree(&[("s/all", 120_000, 1, Other)]), room(64)),
        Err(SizeLimit::Files),
        "the index would be empty"
    );
    // 150 packages of 60 MiB. 64 of them are 3840 of the 4904 MiB that must go.
    let paths = (0..150)
        .flat_map(|at| ["dist", "src"].map(|part| format!("s/packages/p{at:03}/{part}")))
        .collect::<Vec<_>>();
    let rows = paths
        .iter()
        .map(|path| (&**path, 400, 30, SourceCode))
        .collect::<Vec<_>>();
    assert_eq!(outcome(&tree(&rows), room(64)), Err(SizeLimit::SourceBytes));
}

#[test]
fn a_name_that_no_exclusion_can_have_is_not_chosen() {
    let rows = [("s", 10, 100, Other), ("s/a:b", 10, 5000, Other)];
    assert_eq!(outcome(&tree(&rows), room(64)), Err(SizeLimit::SourceBytes));
}

#[test]
fn a_checkpoint_ends_the_choice() {
    let tree = tree(&[("s", 1, 1, Other), ("s/a", 100_000, 1, Other)]);
    let stop = || anyhow::bail!("stopped");
    let error = choose(&tree, &LIMITS, room(64), &stop).unwrap_err();
    assert_eq!(error.to_string(), "stopped");
}

/// The largest numbers that the types can hold.
#[test]
fn the_largest_sizes_do_not_overflow() {
    let mut count = FolderCount::new(vec!["s".into()], true);
    let huge = IndexedSize {
        source_bytes: u64::MAX,
        files: u64::MAX / 4,
        extracted_bytes: Some(u64::MAX),
    };
    for path in [["a", "x"], ["b", "x"], ["c", "x"]] {
        let folder = count.folder(0, path.into_iter());
        count.add(folder, huge, Document);
    }
    let least = AllowedSize {
        source_bytes: 1,
        files: 1,
        extracted_bytes: 0,
    };
    let choice = choose(&count.finish(), &least, room(64), &go).unwrap();
    assert_eq!(choice, SizeChoice::NotEnough(SizeLimit::SourceBytes));
}

/// Prints how long the choice takes for very many folders. The name of the
/// shape comes from `AIRK_CHOICE_SHAPE`: `flat`, `wide`, `runs` or `rounds`,
/// where 20 folders must go one after the other.
#[test]
#[ignore = "a measurement, not a check"]
fn time_of_a_choice_among_very_many_folders() {
    let shape = std::env::var("AIRK_CHOICE_SHAPE").unwrap_or_else(|_| "runs".into());
    let started = std::time::Instant::now();
    let mut count = FolderCount::new(vec!["s".into()], false);
    let files = if shape == "rounds" { 200_000 } else { 500_000 };
    for at in 0..files {
        let path = match &*shape {
            "flat" => format!("folder-with-a-name-{at:06}"),
            "rounds" => format!("top{:02}/d{at:06}", at % 40),
            "wide" => format!(
                "a{:02}/b{:02}/c{:03}/d",
                at % 100,
                at / 100 % 100,
                at / 10_000
            ),
            _ => format!("data/run{:05}/part{:02}", at / 20, at % 20),
        };
        let folder = count.folder(0, path.split('/'));
        let size = IndexedSize {
            source_bytes: 9000_u64 + at % 97,
            files: 1,
            extracted_bytes: None,
        };
        count.add(folder, size, if at % 7 == 0 { SourceCode } else { Other });
    }
    let tree = count.finish();
    let counted = started.elapsed();
    let choice = outcome(&tree, room(64));
    println!(
        "{shape}: {} folders, counted in {counted:?}, chosen in {:?}: {:?}",
        tree.nodes.len(),
        started.elapsed() - counted,
        choice.map(|folders| folders.len())
    );
}
