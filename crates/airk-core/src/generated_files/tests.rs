// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::identity::Incarnation;

fn root(byte: u8) -> SourceRootId {
    SourceRootId::from_identity(Incarnation::from_bytes([byte; 16]))
}

fn folder(path: &str) -> KeptFolders {
    KeptFolders::Folder(KeptFolder {
        root: root(1),
        path: path.into(),
    })
}

fn class(parent: &str, name: &str) -> KeptFolders {
    KeptFolders::Class(KeptClass {
        root: root(1),
        parent: parent.into(),
        name: name.into(),
    })
}

fn choices(on: bool, kept: Vec<KeptFolders>) -> GeneratedFilesChoices {
    GeneratedFilesChoices {
        rule: RULE,
        on,
        kept,
    }
}

const PRIMARY: u8 = 1;
const DOCS: u8 = 2;

/// The primary source folder, and one with the alias `docs`.
fn source(byte: u8) -> JudgedRoot<'static> {
    JudgedRoot {
        id: root(byte),
        alias: if byte == DOCS { "docs" } else { "" },
    }
}

#[test]
fn the_default_has_one_form_and_every_other_one_is_an_error() -> Result<()> {
    let written = br#"{"schema":1,"rule":1}"#;
    assert_eq!(GeneratedFilesDefault::ON.bytes()?, written);
    assert_eq!(
        GeneratedFilesDefault::read(written)?,
        GeneratedFilesDefault::ON
    );
    for other in [
        "",
        "{}",
        r#"{"schema":2,"rule":1}"#,
        r#"{"schema":1,"rule":2}"#,
        r#"{"schema":1,"rule":1,"on":true}"#,
        r#"{"schema":1,"rule":1} x"#,
    ] {
        assert!(
            GeneratedFilesDefault::read(other.as_bytes()).is_err(),
            "{other}"
        );
    }
    Ok(())
}

#[test]
fn choices_have_the_stored_form_of_decision_201() -> Result<()> {
    let written = format!(
        r#"{{"rule":1,"on":true,"kept":[{{"root":"{0}","path":"docs/logs"}},{{"root":"{0}","parent":"testdata","name":"backup"}}]}}"#,
        String::from(root(1))
    );
    let value: GeneratedFilesChoices = serde_json::from_str(&written)?;
    value.validate()?;
    assert_eq!(
        value,
        choices(true, vec![folder("docs/logs"), class("testdata", "backup")])
    );
    assert_eq!(serde_json::to_string(&value)?, written);
    for other in [
        written.replace(r#""path""#, r#""folder""#),
        written.replace(r#","name":"backup""#, ""),
        written.replace(r#""on":true,"#, ""),
    ] {
        assert!(
            serde_json::from_str::<GeneratedFilesChoices>(&other).is_err(),
            "{other}"
        );
    }
    Ok(())
}

#[test]
fn kept_folders_are_real_ones_and_at_most_64() {
    let numbered = |count| {
        (0..count)
            .map(|at| folder(&format!("logs{at:03}")))
            .collect::<Vec<_>>()
    };
    for (kept, valid) in [
        (vec![], true),
        (numbered(64), true),
        (numbered(65), false),
        (vec![folder("b"), folder("a")], false),
        (vec![folder("a"), folder("a")], false),
        (vec![folder("")], false),
        (vec![folder("../a")], false),
        (vec![class("", "logs")], true),
        (vec![class("a", "")], false),
        (vec![class("a", "b/c")], false),
        (vec![class("/a", "b")], false),
    ] {
        let value = choices(false, kept);
        assert_eq!(value.validate().is_ok(), valid, "{value:?}");
    }
    let other_rule = GeneratedFilesChoices {
        rule: 2,
        ..choices(true, vec![])
    };
    assert!(other_rule.validate().is_err());
}

#[test]
fn a_kept_place_covers_what_lies_in_it_and_meets_what_can_hold_it() {
    // (kept, path, covers, meets)
    for (kept, path, covers, meets) in [
        (folder("a/b"), "a/b", true, true),
        (folder("a/b"), "a/b/c/d", true, true),
        (folder("a/b"), "a", false, true),
        (folder("a/b"), "a/bc", false, false),
        (folder("a/b"), "c", false, false),
        (class("t", "logs"), "t/run1/logs", true, true),
        (class("t", "logs"), "t/run1/logs/x/y", true, true),
        (class("t", "logs"), "t/run1", false, true),
        (class("t", "logs"), "t", false, true),
        (class("t", "logs"), "t/run1/other", false, false),
        (class("t", "logs"), "t/run1/other/logs", false, false),
        (class("t", "logs"), "t/logs", false, true),
        (class("a/t", "logs"), "a", false, true),
        (class("a/t", "logs"), "b", false, false),
        (class("", "logs"), "run1/logs", true, true),
        (class("", "logs"), "run1", false, true),
        (class("", "logs"), "run1/other", false, false),
    ] {
        assert_eq!(kept.covers(path), covers, "{kept:?} covers {path}");
        assert_eq!(kept.meets(path), meets, "{kept:?} meets {path}");
    }
}

/// The user's choices replace the default, also after the last one was taken
/// back. An index without either only gets suggestions.
#[test]
fn one_answer_comes_from_the_default_and_the_choices() -> Result<()> {
    use GeneratedFilesState::{Off, On, Suggested};
    let default = Some(GeneratedFilesDefault::ON);
    let of = GeneratedFilesSetting::of;
    let kept = vec![folder("logs")];
    let (on, off) = (choices(true, kept.clone()), choices(false, vec![]));
    for (default, choices, state, kept) in [
        (None, None, Suggested, &vec![]),
        (default, None, On, &vec![]),
        (None, Some(&on), On, &kept),
        (default, Some(&on), On, &kept),
        (None, Some(&off), Off, &vec![]),
        (default, Some(&off), Off, &vec![]),
    ] {
        let setting = of(default, choices);
        assert_eq!((setting.state, &setting.kept), (state, kept));
    }
    // Only a suggestion leaves the stored configuration as it was.
    assert_eq!(of(None, None).digest()?, None);
    let digests = [
        of(default, None).digest()?,
        of(None, Some(&on)).digest()?,
        of(None, Some(&off)).digest()?,
    ];
    assert!(digests.iter().all(Option::is_some));
    assert_eq!(
        digests
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        3
    );
    // How the rule came to be on makes no difference.
    let chosen = choices(true, vec![]);
    assert_eq!(of(None, Some(&chosen)).digest()?, digests[0]);
    Ok(())
}

fn judged(path: &str, files: u64) -> JudgedFolder {
    JudgedFolder {
        path: path.into(),
        reason: FolderReason::GeneratedFiles,
        files,
        source_bytes: files * 10,
    }
}

#[test]
fn a_result_has_one_stored_form() -> Result<()> {
    let setting = Sha256Digest::from_bytes([7; 32]);
    assert_eq!(JudgedFiles::of(Some(setting), vec![]), None);
    let packages = JudgedFolder {
        reason: FolderReason::PythonPackages,
        ..judged("venv/Lib/site-packages", 5)
    };
    let left_out = JudgedFiles::of(Some(setting), vec![packages, judged("logs", 60)])
        .context("two folders")?;
    let written = format!(
        r#"{{"rule":1,"left_out_by":"{setting}","total_folders":2,"files":65,"source_bytes":650,"folders":[{{"path":"logs","reason":"generated_files","files":60,"source_bytes":600}},{{"path":"venv/Lib/site-packages","reason":"python_packages","files":5,"source_bytes":50}}]}}"#
    );
    assert_eq!(serde_json::to_string(&left_out)?, written);
    assert_eq!(serde_json::from_str::<JudgedFiles>(&written)?, left_out);
    let suggested = JudgedFiles::of(None, vec![judged("logs", 60)]).context("one folder")?;
    assert_eq!(
        serde_json::to_string(&suggested)?,
        r#"{"rule":1,"total_folders":1,"files":60,"source_bytes":600,"folders":[{"path":"logs","reason":"generated_files","files":60,"source_bytes":600}]}"#
    );
    // Every part of it is checked when it is read.
    for (from, to) in [
        (r#""rule":1"#, r#""rule":2"#),
        (r#""total_folders":2"#, r#""total_folders":1"#),
        (r#""files":65"#, r#""files":64"#),
        (r#""source_bytes":650"#, r#""source_bytes":649"#),
        (r#""path":"logs""#, r#""path":"z""#),
        (r#""path":"logs""#, r#""path":"../logs""#),
        (r#""files":60"#, r#""files":0"#),
        (r#""rule":1,"#, r#""rule":1,"more":0,"#),
    ] {
        let changed = written.replacen(from, to, 1);
        assert_ne!(changed, written);
        assert!(
            serde_json::from_str::<JudgedFiles>(&changed).is_err(),
            "{changed}"
        );
    }
    Ok(())
}

/// The folders with the most files are named. The totals are those of all.
#[test]
fn a_cut_result_says_so_and_keeps_its_totals() -> Result<()> {
    let many = (1..=1_100).map(|files| judged(&format!("f{files:04}"), files));
    let cut = JudgedFiles::of(None, many.collect()).context("folders")?;
    assert_eq!((cut.total_folders, cut.files), (1_100, 605_550));
    assert_eq!(cut.folders.len(), 1_024);
    assert_eq!(cut.folders[0].path, "f0077");
    assert!(cut.is_truncated());
    let again = serde_json::from_str::<JudgedFiles>(&serde_json::to_string(&cut)?)?;
    assert_eq!(again, cut);

    // 65 paths of 4,096 bytes are one more than 256 KiB.
    let long = (0..65).map(|at| judged(&format!("{at:02}{}", "x".repeat(4_094)), 1));
    let cut = JudgedFiles::of(None, long.collect()).context("folders")?;
    assert_eq!((cut.folders.len(), cut.total_folders), (64, 65));

    let whole = JudgedFiles::of(None, vec![judged("a", 1)]).context("a folder")?;
    assert!(!whole.is_truncated());
    // A name that no path of an index can carry is only counted.
    let odd = JudgedFiles::of(None, vec![judged("a", 1), judged("b:c", 2)]).context("folders")?;
    assert_eq!(
        (odd.folders.len(), odd.files, odd.is_truncated()),
        (1, 3, true)
    );
    Ok(())
}

fn stored(state: GeneratedFilesState, folders: &[(&str, u64)]) -> Result<JudgedFiles> {
    let setting = GeneratedFilesSetting {
        state,
        kept: vec![],
    };
    let left_out_by = setting.digest()?.filter(|_| setting.is_on());
    let folders = folders.iter().map(|(path, files)| judged(path, *files));
    JudgedFiles::of(left_out_by, folders.collect()).context("something was judged")
}

#[test]
fn a_status_never_shows_a_suggestion_as_left_out_or_the_other_way_round() -> Result<()> {
    use GeneratedFilesState::{Off, On, Suggested};
    for scanned in [On, Off, Suggested] {
        let result = stored(scanned, &[("runs/log", 60)])?;
        for present in [On, Off, Suggested] {
            let setting = GeneratedFilesSetting {
                state: present,
                kept: vec![],
            };
            let status =
                GeneratedFilesStatus::of(&setting, &[], Some(&[(source(PRIMARY), &result)]))?
                    .unwrap();
            assert_eq!(status.state, present);
            // Off and suggested leave nothing out, so their results are alike.
            let same = (scanned == On) == (present == On);
            assert_eq!(status.pending, !same);
            assert_eq!(status.left_out.is_some(), same && present == On);
            // Whoever turned the rule off gets no suggestion.
            assert_eq!(status.suggested.is_some(), same && present == Suggested);
        }
    }
    Ok(())
}

#[test]
fn a_status_says_nothing_about_an_index_without_a_choice_and_without_a_result() -> Result<()> {
    let of = |state, judged: Option<&[(JudgedRoot<'_>, &JudgedFiles)]>| {
        let setting = GeneratedFilesSetting {
            state,
            kept: vec![
                folder("runs/log"),
                FolderPlace::class("", "log").in_root(root(DOCS)),
            ],
        };
        let roots = [source(PRIMARY), source(DOCS)];
        anyhow::Ok(serde_json::to_value(GeneratedFilesStatus::of(
            &setting, &roots, judged,
        )?)?)
    };
    let kept = serde_json::json!([
        {"root": String::from(root(PRIMARY)), "place": {"path": "runs/log"}},
        {"root": String::from(root(DOCS)), "alias": "docs", "place": {"parent": "", "name": "log"}},
    ]);
    assert!(of(GeneratedFilesState::Suggested, Some(&[]))?.is_null());
    assert_eq!(
        of(GeneratedFilesState::On, Some(&[]))?,
        serde_json::json!({"rule": 1, "state": "on", "kept": kept})
    );
    assert_eq!(
        of(GeneratedFilesState::Off, None)?,
        serde_json::json!({"rule": 1, "state": "off", "kept": kept, "pending": true})
    );
    Ok(())
}

/// The summary of what the rule left out of both source folders.
fn summary(main: &[(&str, u64)], docs: &[(&str, u64)]) -> Result<JudgedSummary> {
    let on = GeneratedFilesState::On;
    let (main, docs) = (stored(on, main)?, stored(on, docs)?);
    let setting = GeneratedFilesSetting {
        state: on,
        kept: vec![],
    };
    let judged = [(source(PRIMARY), &main), (source(DOCS), &docs)];
    let status = GeneratedFilesStatus::of(&setting, &[], Some(&judged))?;
    status
        .and_then(|status| status.left_out)
        .context("left out")
}

/// What a person can keep in one place stands in one line, and nothing else
/// does: folders of one name in the subfolders of one parent.
#[test]
fn folders_that_can_be_kept_together_share_a_place() -> Result<()> {
    let left_out = summary(
        &[
            ("runs/1/log", 60),
            ("runs/2/log", 70),
            ("runs/2/calls", 50),
            ("runs/deep/1/log", 65),
            ("log", 80),
            ("a/log", 90),
            ("b/log", 10),
        ],
        &[("runs/3/log", 100)],
    )?;
    let main = String::from(root(PRIMARY));
    assert_eq!(
        serde_json::to_value(&left_out.places)?,
        serde_json::json!([
            {"root": main, "place": {"parent": "runs", "name": "log"},
             "folders": 2, "reason": "generated_files", "files": 130, "source_bytes": 1300},
            {"root": String::from(root(DOCS)), "alias": "docs", "place": {"path": "runs/3/log"},
             "folders": 1, "reason": "generated_files", "files": 100, "source_bytes": 1000},
            {"root": main, "place": {"parent": "", "name": "log"},
             "folders": 2, "reason": "generated_files", "files": 100, "source_bytes": 1000},
            {"root": main, "place": {"path": "log"},
             "folders": 1, "reason": "generated_files", "files": 80, "source_bytes": 800},
            {"root": main, "place": {"path": "runs/deep/1/log"},
             "folders": 1, "reason": "generated_files", "files": 65, "source_bytes": 650},
            {"root": main, "place": {"path": "runs/2/calls"},
             "folders": 1, "reason": "generated_files", "files": 50, "source_bytes": 500},
        ])
    );
    assert!(!left_out.truncated);
    // A place keeps exactly the folders that its line counts.
    let kept = left_out.places[0].place.clone().in_root(root(PRIMARY));
    assert_eq!(kept.place(), left_out.places[0].place);
    for (path, covered) in [
        ("runs/1/log/a.txt", true),
        ("runs/2/log", true),
        ("runs/deep/1/log/a.txt", false),
        ("log/a.txt", false),
        ("a/log/a.txt", false),
    ] {
        assert_eq!(kept.covers(path), covered, "{path}");
    }
    Ok(())
}

#[test]
fn a_status_has_complete_totals_and_says_when_it_does_not_name_every_folder() -> Result<()> {
    // 20 names in one parent are 20 places. 60 to 79 are 1,390.
    let names = (0..20).map(|at| (format!("run/{at}/log{at}"), 60 + at));
    let names = names.collect::<Vec<_>>();
    let folders = names.iter().map(|(name, files)| (&**name, *files));
    let folders = folders.collect::<Vec<_>>();
    let left_out = summary(&folders, &[("log", 1_000)])?;
    assert_eq!((left_out.files, left_out.total_folders), (2_390, 21));
    assert_eq!(left_out.places.len(), 16);
    assert_eq!(left_out.places[0].alias.as_deref(), Some("docs"));
    assert_eq!(left_out.places[15].place, FolderPlace::folder("run/5/log5"));
    assert!(left_out.truncated);

    // 3 paths of 2,000 bytes are more than 4,096. A shorter one still fits.
    let long = |at: u8| format!("{at}{}", "x".repeat(1_999));
    let (a, b, c) = (long(1), long(2), long(3));
    let folders = [(&*a, 90), (&*b, 80), (&*c, 70), ("log", 60)];
    let left_out = summary(&folders, &[("log", 50)])?;
    let shown = left_out.places.iter().map(|place| place.files);
    assert_eq!(shown.collect::<Vec<_>>(), [90, 80, 60, 50]);
    assert!(left_out.truncated);
    Ok(())
}
