// SPDX-License-Identifier: Apache-2.0
//! The expected results are worked out by hand from the counts beside them.
use super::*;
use airk_core::{
    generated_files::{KeptClass, KeptFolder},
    identity::Incarnation,
    index_catalog::SourceRootId,
};

/// A log with a time, a fraction of a second and `form`.
fn log(form: &str, at: usize) -> String {
    let (minute, second) = (at / 60 % 60, at % 60);
    format!(
        "{form}-20260303T{:02}{minute:02}{second:02}.{:03}.json",
        at / 3600 % 24,
        at % 1000
    )
}

fn logs(folder: &str, count: usize) -> Vec<String> {
    (0..count)
        .map(|at| format!("{folder}/{}", log("call", at)))
        .collect()
}

fn judged_with(kept: Vec<KeptFolders>, paths: &[String]) -> Judgment {
    let mut files = SourceFiles::new(kept);
    for path in paths {
        files.see(path);
        files.add(path, 10);
    }
    files.judge()
}

/// The folders with their files. The list, the totals and the answer for each
/// path agree.
fn left_out(judgment: &Judgment, paths: &[String]) -> Vec<(String, u64)> {
    let mut seen = 0;
    for folder in &judgment.left_out {
        assert_eq!(folder.source_bytes, folder.files * 10);
        seen += folder.files;
    }
    let gone = paths.iter().filter(|path| judgment.leaves_out(path));
    assert_eq!(gone.count() as u64, seen);
    judgment
        .left_out
        .iter()
        .map(|folder| (folder.path.clone(), folder.files))
        .collect()
}

fn folders(paths: &[String]) -> Vec<(String, u64)> {
    left_out(&judged_with(vec![], paths), paths)
}

fn folder(path: &str, files: u64) -> (String, u64) {
    (path.into(), files)
}

#[test]
fn fifty_logs_make_a_folder_and_forty_nine_do_not() {
    let mut paths = logs("logs", 49);
    assert_eq!(folders(&paths), []);
    paths = logs("logs", 50);
    assert_eq!(folders(&paths), [folder("logs", 50)]);
    // The source folder itself is never judged.
    let loose = (0..60).map(|at| log("call", at)).collect::<Vec<_>>();
    assert_eq!(folders(&loose), []);
}

/// 95 of 100 are enough, 94 of 99 are not. What is not generated stays.
#[test]
fn at_least_95_percent_must_be_generated() {
    let with_notes = |logs_: usize, notes: usize| {
        let mut paths = logs("runs", logs_);
        paths.extend((0..notes).map(|at| format!("runs/note-{at}.md")));
        paths
    };
    let paths = with_notes(95, 5);
    assert_eq!(folders(&paths), [folder("runs", 95)]);
    let judgment = judged_with(vec![], &paths);
    assert!(!judgment.leaves_out("runs/note-1.md"));
    assert!(!judgment.leaves_out("runs/made-later.md"));
    assert_eq!(folders(&with_notes(94, 5)), []);
}

/// 60 files with 12 forms of name pass, and with 13 they do not.
#[test]
fn names_must_repeat() {
    let forms = |forms: usize| {
        (0..60)
            .map(|at| {
                let form = char::from(b'a' + (at % forms) as u8);
                format!("logs/{}", log(&form.to_string(), at))
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(folders(&forms(12)), [folder("logs", 60)]);
    assert_eq!(folders(&forms(13)), []);
    // Folders that are named by an ID of their own do not repeat.
    let by_id = (0..60u32)
        .map(|at| {
            let id = at.wrapping_mul(0x9e37_79b1);
            let log = log("call", at as usize);
            format!(
                "jobs/{id:08x}-{:04x}-4a6b-8c7d-9e0f1a2b3c4d/{log}",
                id >> 16
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(folders(&by_id), []);
}

#[test]
fn the_highest_folder_counts_and_the_others_in_it_are_not_named() {
    let mut paths = logs("out/a/logs", 60);
    paths.extend(logs("out/b/logs", 60));
    assert_eq!(folders(&paths), [folder("out", 120)]);
    // Seven other files bring `out` to 120 of 127.
    paths.extend((0..7).map(|at| format!("out/a/plan-{at}.md")));
    assert_eq!(
        folders(&paths),
        [folder("out/a/logs", 60), folder("out/b", 60)]
    );
}

/// The examples of the design. Nothing here is written by a tool alone.
#[test]
fn what_people_and_their_programs_name_after_a_time_stays() {
    let numbered = |name: &dyn Fn(usize) -> String| (0..60).map(name).collect::<Vec<_>>();
    let second = |at: usize| format!("20260303_1015{at:02}");
    let incidents = (0..60)
        .flat_map(|at| {
            ["README.md", "report.md", "timeline.md"]
                .map(|name| format!("incidents/{}/{name}", second(at)))
        })
        .collect::<Vec<_>>();
    for (what, paths) in [
        ("incidents", incidents),
        ("notes", numbered(&|at| format!("notes/{}.md", second(at)))),
        (
            "notes with milliseconds",
            numbered(&|at| format!("notes/{}.123.md", second(at))),
        ),
        (
            "notes with an ID",
            numbered(&|at| format!("notes/{at:032x}.md")),
        ),
        (
            "YAML migrations",
            numbered(&|at| format!("migrations/{}_{at}.123.yaml", second(at))),
        ),
        (
            "JSON migrations",
            numbered(&|at| format!("migrations/{}_step.json", second(at))),
        ),
        (
            "prefixed migrations",
            numbered(&|at| format!("migrations/v_{}_step.json", second(at))),
        ),
    ] {
        assert_eq!(folders(&paths), [], "{what}");
    }
}

/// 28 dated documents do not count against 338 logs, and they stay. With the
/// 28 files as notes the logs would be 338 of 366, less than 95 percent.
#[test]
fn dated_documents_stay_and_do_not_count_against_the_share() {
    let mixed = |extension: &str| {
        let mut paths = logs("backup", 338);
        paths.extend((0..28).map(|at| {
            format!("backup/{}", log("draft", at)).replace(".json", &format!(".{extension}"))
        }));
        paths
    };
    assert_eq!(folders(&mixed("docx")), [folder("backup", 338)]);
    assert_eq!(folders(&mixed("yaml")), []);
}

/// Three folders `log` below `runs` qualify by themselves. Then another one is
/// judged from its first file, but only for names that are known.
#[test]
fn a_new_folder_of_a_known_class_is_judged_from_its_first_file() {
    let with_runs = |runs: usize, last: &[&str]| {
        let mut paths = Vec::new();
        for run in 0..runs {
            paths.extend(logs(&format!("runs/r{run}/log"), 60));
            // Enough other files that no higher folder qualifies.
            paths.extend((0..60).map(|at| format!("runs/r{run}/out-{at}.md")));
        }
        paths.extend(last.iter().map(|name| format!("runs/new/log/{name}")));
        paths
    };
    let (known, other) = (log("call", 7), log("other", 7));
    let three = [
        folder("runs/r0/log", 60),
        folder("runs/r1/log", 60),
        folder("runs/r2/log", 60),
    ];
    let mut four = vec![folder("runs/new/log", 1)];
    four.extend(three.clone());
    assert_eq!(folders(&with_runs(3, &[&known])), four);
    assert_eq!(folders(&with_runs(3, &[&other])), three);
    // 1 of 2 generated files has a known name, but all are generated.
    assert_eq!(folders(&with_runs(3, &[&known, &other])), four);
    // 1 of 2 files is generated.
    assert_eq!(folders(&with_runs(3, &[&known, "plan.md"])), three);
    // Two folders are no class.
    assert_eq!(folders(&with_runs(2, &[&known])), three[..2]);
    // Another name is no part of it.
    let mut elsewhere = with_runs(3, &[]);
    elsewhere.push(format!("runs/new/logs/{known}"));
    elsewhere.push(format!("runs/new/more/log/{known}"));
    elsewhere.push(format!("other/new/log/{known}"));
    assert_eq!(folders(&elsewhere), three);
}

/// `runs/x/m` belongs to the class of `m`, and `runs/x/m/b` to the class of `b`.
#[test]
fn a_file_in_two_classes_counts_once() {
    let mut paths = Vec::new();
    let mut run = |folder: &str, beside: &str| {
        paths.extend(logs(folder, 60));
        paths.extend((0..60).map(|at| format!("{beside}/out-{at}.md")));
    };
    for name in ["p", "q", "r"] {
        run(&format!("runs/{name}/m/b"), &format!("runs/{name}"));
    }
    for name in ["1", "2", "3"] {
        run(&format!("runs/x/{name}/b"), &format!("runs/x/{name}"));
    }
    paths.push(format!("runs/x/m/b/{}", log("call", 7)));
    assert_eq!(
        folders(&paths),
        [
            folder("runs/p/m", 60),
            folder("runs/q/m", 60),
            folder("runs/r/m", 60),
            folder("runs/x/1/b", 60),
            folder("runs/x/2/b", 60),
            folder("runs/x/3/b", 60),
            folder("runs/x/m", 1),
        ]
    );
}

#[test]
fn a_class_can_lie_directly_below_the_source_folder() {
    let mut paths = Vec::new();
    for run in ["a", "b", "c"] {
        paths.extend(logs(&format!("{run}/log"), 60));
        paths.extend((0..60).map(|at| format!("{run}/out-{at}.md")));
    }
    paths.push(format!("d/log/{}", log("call", 1)));
    assert_eq!(
        folders(&paths),
        [
            folder("a/log", 60),
            folder("b/log", 60),
            folder("c/log", 60),
            folder("d/log", 1)
        ]
    );
}

fn paths(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|path| (*path).to_owned()).collect()
}

/// Only the installed packages go. What a person put into the environment, and
/// a folder of that name without an environment, stay.
#[test]
fn only_the_packages_of_a_python_environment_are_left_out() {
    for (environment, packages) in [
        ("", "Lib/site-packages"),
        ("", "lib/python3.12/site-packages"),
        (".venv/", "Lib/site-packages"),
        ("tools/env/", "lib/python3.12/site-packages"),
        ("tools/env/", "lib/site-packages"),
    ] {
        for marker in ["pyvenv.cfg", "conda-meta/history"] {
            let own = [
                format!("{environment}{marker}"),
                format!("{environment}app/main.py"),
                "src/main.py".into(),
                "minutes/board.docx".into(),
            ];
            let packed = format!("{environment}{packages}");
            let mut paths = own.to_vec();
            paths.push(format!("{packed}/requests/api.py"));
            paths.push(format!("{packed}/requests/README.md"));
            assert_eq!(folders(&paths), [folder(&packed, 2)], "{packed} {marker}");
            let judgment = judged_with(vec![], &paths);
            assert_eq!(judgment.left_out[0].reason, FolderReason::PythonPackages);
            assert!(judgment.leaves_out_all_beside(&format!("{packed}/requests/link")));
            assert!(!judgment.leaves_out_all_beside(&format!("{environment}app/link")));
            // Without the marker it is a folder like any other.
            assert_eq!(folders(&paths[1..]), [], "{packed}");
        }
    }
    let elsewhere = paths(&[
        "env/pyvenv.cfg",
        "env/site-packages/a.py",
        "env/share/python3.12/site-packages/a.py",
        "env/lib/node/site-packages/a.py",
        "env/lib/python3.12/dist-packages/a.py",
        "env/deeper/lib/site-packages/a.py",
    ]);
    assert_eq!(folders(&elsewhere), []);
}

/// 60 logs beside 60 installed packages. Counted together, neither would be 95
/// percent of its parent.
#[test]
fn packages_take_no_part_in_the_judgment_of_other_folders() {
    let mut paths = logs("env/run", 60);
    paths.push("env/pyvenv.cfg".into());
    paths.extend((0..60).map(|at| format!("env/lib/site-packages/m{at}.py")));
    // `pyvenv.cfg` is 1 of 61.
    assert_eq!(
        folders(&paths),
        [folder("env", 60), folder("env/lib/site-packages", 60)]
    );
}

fn root() -> SourceRootId {
    SourceRootId::from_identity(Incarnation::from_bytes([1; 16]))
}

fn kept(path: &str) -> KeptFolders {
    KeptFolders::Folder(KeptFolder {
        root: root(),
        path: path.into(),
    })
}

/// The kept files are in the index, and the others are judged without them.
#[test]
fn kept_folders_stay_and_take_no_part() {
    let mut paths = logs("out/a/logs", 60);
    paths.extend(logs("out/b/logs", 60));
    let judge = |kept| {
        let judgment = judged_with(kept, &paths);
        left_out(&judgment, &paths)
    };
    assert_eq!(judge(vec![kept("out/a")]), [folder("out", 60)]);
    assert_eq!(judge(vec![kept("out")]), []);
    assert_eq!(judge(vec![kept("out/a/logs"), kept("out/b")]), []);
    let class = KeptFolders::Class(KeptClass {
        root: root(),
        parent: "out".into(),
        name: "logs".into(),
    });
    assert_eq!(judge(vec![class.clone()]), []);

    let judgment = judged_with(vec![class], &paths);
    assert!(!judgment.leaves_out(&format!("out/new/logs/{}", log("call", 1))));
    // Packages can be kept too.
    let environment = self::paths(&["env/pyvenv.cfg", "env/lib/site-packages/a/b.py"]);
    let packages = judged_with(vec![kept("env/lib/site-packages/a")], &environment);
    assert_eq!(left_out(&packages, &environment), []);
}

#[test]
fn the_order_of_the_walk_makes_no_difference() {
    let mut paths = logs("runs/a/log", 60);
    paths.extend(logs("runs/b/log", 70));
    paths.extend(logs("runs/c/log", 80));
    paths.extend((0..30).map(|at| format!("runs/{}/out-{at}.md", ["a", "b", "c"][at % 3])));
    paths.push(format!("runs/d/log/{}", log("call", 1)));
    paths.push("runs/d/plan.md".into());
    let expected = folders(&paths);
    assert_eq!(expected.len(), 4);
    paths.reverse();
    assert_eq!(folders(&paths), expected);
    paths.sort_by_key(|path| (path.len(), path.clone()));
    assert_eq!(folders(&paths), expected);
}

/// One folder of the shape below: its generated files, how many of them have a
/// name that no other folder has, its forms of name, and its other files.
type Row = (usize, usize, usize, usize);

/// The shape of a real folder that was over the file limit: 127,366 files, with
/// the counts and the number of forms of its log folders, and with made-up
/// names. 33 runs hold `calls`, and 29 of them also hold `copies`.
const COPIES: [Row; 29] = [
    (4197, 0, 29, 0),
    (9, 27, 9, 0),
    (2, 0, 2, 0),
    (2253, 0, 7, 0),
    (2277, 0, 8, 0),
    (1800, 0, 36, 28),
    (2020, 0, 36, 28),
    (2059, 0, 36, 28),
    (2462, 0, 36, 28),
    (197, 0, 31, 28),
    (338, 0, 36, 28),
    (584, 0, 36, 28),
    (687, 0, 36, 28),
    (920, 0, 36, 28),
    (1140, 0, 36, 28),
    (1360, 0, 36, 28),
    (1580, 0, 36, 28),
    (132, 0, 29, 20),
    (340, 0, 4, 0),
    (773, 0, 6, 0),
    (195, 0, 5, 0),
    (3040, 0, 21, 0),
    (2419, 0, 16, 0),
    (2393, 0, 14, 0),
    (4, 0, 4, 0),
    (11, 0, 2, 0),
    (141, 0, 11, 0),
    (141, 0, 11, 0),
    (11, 0, 2, 0),
];
const CALLS: [Row; 33] = [
    (900, 0, 30, 0),
    (32, 0, 12, 0),
    (7, 0, 7, 0),
    (535, 0, 24, 0),
    (557, 0, 26, 0),
    (2319, 0, 24, 0),
    (2735, 0, 24, 0),
    (3198, 0, 24, 0),
    (3752, 0, 24, 0),
    (132, 0, 14, 0),
    (454, 0, 20, 0),
    (642, 0, 22, 0),
    (843, 0, 22, 0),
    (1307, 0, 22, 0),
    (1459, 0, 22, 0),
    (1683, 0, 22, 0),
    (2027, 0, 24, 0),
    (204, 0, 30, 0),
    (748, 0, 38, 0),
    (1184, 0, 38, 0),
    (1126, 0, 28, 0),
    (1299, 0, 27, 0),
    (829, 0, 26, 0),
    (854, 0, 29, 0),
    (756, 0, 31, 0),
    (800, 0, 27, 0),
    (114, 0, 24, 0),
    (674, 0, 38, 0),
    (130, 0, 20, 0),
    (475, 0, 32, 0),
    (514, 0, 42, 0),
    (272, 0, 22, 0),
    // The only folder of its run, so the run itself counts.
    (302, 0, 22, 0),
];

#[test]
fn a_folder_of_the_shape_that_was_too_large_keeps_60_196_of_127_366_files() {
    fn add(files: &mut Vec<String>, folder: &str, (known, unknown, forms, documents): Row) {
        let form = |at: usize| {
            let letter = |at: usize| char::from(b'a' + at as u8);
            format!("step{}{}", letter(at / 26), letter(at % 26))
        };
        for at in 0..known {
            files.push(format!("{folder}/{}", log(&form(at % forms), at)));
        }
        for at in 0..unknown {
            files.push(format!(
                "{folder}/{}",
                log(&format!("once{}", form(at)), at)
            ));
        }
        for at in 0..documents {
            files.push(format!(
                "{folder}/{}",
                log("draft", at).replace("json", "docx")
            ));
        }
    }
    let mut files = Vec::new();
    for (run, row) in COPIES.into_iter().enumerate() {
        add(&mut files, &format!("runs/r{run:02}/copies"), row);
    }
    for (run, row) in CALLS.into_iter().enumerate() {
        add(&mut files, &format!("runs/r{run:02}/calls"), row);
    }
    add(&mut files, "docs/results/calls", (714, 0, 34, 0));
    add(&mut files, "docs/calls-of-a-test", (108, 0, 21, 0));
    // What the runs and the documents hold besides.
    for at in 0..127_366 - files.len() {
        files.push(match at % 40 {
            run @ 0..32 => format!("runs/r{run:02}/output/part-{at}.json"),
            _ => format!("docs/results/tables/table-{at}.md"),
        });
    }
    assert_eq!(files.len(), 127_366);
    let folders = folders(&files);
    let sum = |name: &str| -> u64 {
        folders
            .iter()
            .filter(|(path, _)| path.starts_with("runs/") && path.ends_with(name))
            .map(|(_, files)| files)
            .sum()
    };
    assert_eq!(sum("/copies"), 33_485);
    assert_eq!(sum("/calls") + 302, 32_863);
    assert!(folders.contains(&folder("runs/r32", 302)));
    assert!(folders.contains(&folder("docs/results/calls", 714)));
    assert!(folders.contains(&folder("docs/calls-of-a-test", 108)));
    // 29 and 33 folders of the runs, and the two in `docs`.
    assert_eq!(folders.len(), 64);
    assert_eq!(folders.iter().map(|(_, files)| files).sum::<u64>(), 67_170);
}
