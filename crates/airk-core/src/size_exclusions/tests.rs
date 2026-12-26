// SPDX-License-Identifier: Apache-2.0
use super::*;

/// (path, source bytes, extracted bytes, files)
type Row = (&'static str, u64, u64, u64);

const ALLOWED: AllowedSize = AllowedSize {
    source_bytes: 100,
    extracted_bytes: 1000,
    files: 10,
};

fn size(source_bytes: u64, extracted_bytes: u64, files: u64) -> IndexedSize {
    IndexedSize {
        source_bytes,
        files,
        extracted_bytes: Some(extracted_bytes),
    }
}

/// The source folder `/work`, with `loose` directly in it.
fn tree(loose: IndexedSize, rows: &[Row]) -> FolderTree {
    let mut count = FolderCount::new(vec!["/work".into()], true);
    count.add(None, loose, FileKind::Other);
    for (path, bytes, extracted, files) in rows {
        let folder = count.folder(0, path.split('/'));
        count.add(folder, size(*bytes, *extracted, *files), FileKind::Other);
    }
    count.finish()
}

fn go() -> anyhow::Result<()> {
    Ok(())
}

fn room(folders: usize) -> Room<'static> {
    Room {
        folders,
        storable: &|_| true,
    }
}

/// Each stored record names the limit that its folder was chosen for, with the
/// size of the whole index against that limit.
#[test]
fn a_record_names_the_limit_that_its_folder_was_chosen_for() -> anyhow::Result<()> {
    let tree = tree(
        size(25, 293, 3),
        &[
            ("bytes", 90, 7, 1),
            ("words", 5, 800, 2),
            ("files", 0, 0, 8),
        ],
    );
    let SizeChoice::LeaveOut(chosen) = choose(&tree, &ALLOWED, room(3), &go)? else {
        panic!("three limits are exceeded");
    };
    let records = chosen
        .iter()
        .map(|chosen| {
            let record = SizeExclusion::of(chosen, &tree.total(), &ALLOWED);
            record.validate()?;
            Ok(serde_json::json!([chosen.folder.path, record]))
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    assert_eq!(
        records,
        [
            serde_json::json!(["words", {
                "limit": "extracted_bytes", "allowed": 1000, "measured": 1100,
                "source_bytes": 5, "files": 2, "extracted_bytes": 800
            }]),
            serde_json::json!(["bytes", {
                "limit": "source_bytes", "allowed": 100, "measured": 120,
                "source_bytes": 90, "files": 1
            }]),
            serde_json::json!(["files", {
                "limit": "files", "allowed": 10, "measured": 14,
                "source_bytes": 0, "files": 8
            }]),
        ]
    );
    Ok(())
}

#[test]
fn an_unknown_text_size_is_not_judged() {
    let unknown = IndexedSize {
        source_bytes: 100,
        files: 10,
        extracted_bytes: None,
    };
    assert!(ALLOWED.exceeded(&unknown).is_empty());
    assert_eq!(unknown.plus(size(1, 1, 1)).extracted_bytes, None);
}

/// The three answers in the form that clients read.
#[test]
fn a_size_check_says_what_was_measured_and_what_would_help() -> anyhow::Result<()> {
    let folders = |loose: u64| {
        let rows = [("a", 30, 0, 1), ("b", 60, 0, 2), ("c", 45, 0, 3)];
        tree(size(loose, 0, 0), &rows)
    };
    let decided = |loose, allowed| SizeCheck::decided(&folders(loose), allowed, room(64), &go);
    let row = |path: &str, bytes: u64, files: u64| {
        serde_json::json!({
            "source": "/work", "path": path, "source_bytes": bytes, "files": files
        })
    };
    let limits = serde_json::json!({"source_bytes": 100, "files": 10});
    let largest = [row("b", 60, 2), row("c", 45, 3), row("a", 30, 1)];
    let roomy = AllowedSize {
        source_bytes: 135,
        ..ALLOWED
    };
    for (seen, expected) in [
        (
            decided(0, &roomy)?,
            serde_json::json!({
                "state": "fits", "limits": {"source_bytes": 135, "files": 10},
                "measured": {"source_bytes": 135, "files": 6}
            }),
        ),
        (
            // 35 too many: `c` holds the least of those that are enough.
            decided(0, &ALLOWED)?,
            serde_json::json!({
                "state": "over", "limits": limits, "measured": {"source_bytes": 135, "files": 6},
                "suggested": [row("c", 45, 3)], "fits_after": true, "largest": largest
            }),
        ),
        (
            // 101 bytes lie directly in the source folder.
            decided(101, &ALLOWED)?,
            serde_json::json!({
                "state": "over", "limits": limits, "measured": {"source_bytes": 236, "files": 6},
                "suggested": [], "fits_after": false, "largest": largest
            }),
        ),
        (
            SizeCheck::bounded(&folders(0), &ALLOWED),
            serde_json::json!({
                "state": "incomplete", "limits": limits,
                "measured": {"source_bytes": 135, "files": 6}, "largest": largest
            }),
        ),
        (
            SizeCheck::unfinished(&ALLOWED),
            serde_json::json!({"state": "incomplete", "limits": limits}),
        ),
    ] {
        assert_eq!(serde_json::to_value(&seen)?, expected);
        assert_eq!(serde_json::from_value::<SizeCheck>(expected)?, seen);
    }
    Ok(())
}

#[test]
fn the_list_of_largest_folders_is_bounded_and_follows_the_exceeded_limit() {
    let mut count = FolderCount::new(vec!["/work".into()], true);
    for files in 0..20 {
        let folder = count.folder(0, [&*format!("f{files:02}")].into_iter());
        count.add(folder, size(1, 0, files), FileKind::Other);
    }
    let check = SizeCheck::decided(&count.finish(), &ALLOWED, room(64), &go).unwrap();
    let SizeCheck::Over { largest, .. } = check else {
        panic!("190 files are over the limit of 10");
    };
    assert_eq!(
        largest.iter().map(|row| row.files).collect::<Vec<_>>(),
        [19, 18, 17, 16, 15, 14, 13, 12]
    );
}
