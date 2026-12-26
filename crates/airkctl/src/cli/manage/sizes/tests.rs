// SPDX-License-Identifier: Apache-2.0
use super::*;

const WORK: &str = "/work";

pub(in crate::cli::manage) fn measured_folder(
    path: &str,
    source_bytes: u64,
    files: u64,
) -> MeasuredFolder {
    MeasuredFolder {
        source: WORK.into(),
        path: path.into(),
        source_bytes,
        files,
    }
}

pub(in crate::cli::manage) const LIMITS: SourceSize = SourceSize {
    source_bytes: 4 << 30,
    files: 100_000,
};

pub(in crate::cli::manage) fn too_large() -> SizeCheck {
    let data = measured_folder("test data", 5 << 30, 96_000);
    SizeCheck::Over {
        limits: LIMITS,
        measured: SourceSize {
            source_bytes: 6 << 30,
            files: 99_200,
        },
        suggested: vec![data.clone()],
        fits_after: true,
        largest: vec![data, measured_folder("src", 1 << 30, 1)],
    }
}

#[test]
fn every_answer_of_the_size_check_says_what_is_known() {
    let text = |check: &SizeCheck| size_text(check, &Reviewed::NewFolder(Shell::Posix));
    let measured = SourceSize {
        source_bytes: 6 << 30,
        files: 99_200,
    };
    assert_eq!(
        text(&SizeCheck::Fits {
            limits: LIMITS,
            measured: SourceSize {
                source_bytes: 1536,
                files: 1
            },
        }),
        "  Size: at most 1.5 KiB in 1 file. The limits are 4.0 GiB and 100000 files.\n  \
         A third limit, on the extracted text, is checked only while indexing.\n"
    );
    assert_eq!(
        text(&too_large()),
        "  Size: 6.0 GiB in 99200 files. The limits are 4.0 GiB and 100000 files, so indexing \
         this folder would fail.\n  \
         The rest is within these limits without:\n    \
         test data/ (5.0 GiB, 96000 files)\n  \
         If you leave out nothing, the first indexing stops, and AIRK then tries to leave out \
         enough subfolders by itself.\n  \
         To leave that out now, run the command again and add:\n    --exclude 'test data/'\n"
    );
    assert_eq!(
        text(&SizeCheck::Over {
            limits: LIMITS,
            measured,
            suggested: vec![],
            fits_after: false,
            largest: vec![measured_folder("src", 1 << 30, 1)],
        }),
        "  Size: 6.0 GiB in 99200 files. The limits are 4.0 GiB and 100000 files, so indexing \
         this folder would fail.\n  \
         Leaving out subfolders is not enough here. A new folder can leave out at most 64 \
         paths. Add a smaller folder instead, or \
         leave out files with --exclude.\n  \
         Its largest subfolders are:\n    src/ (1.0 GiB, 1 file)\n"
    );
    assert_eq!(
        text(&SizeCheck::Incomplete {
            limits: LIMITS,
            measured: Some(measured),
            largest: vec![measured_folder("src", 1 << 30, 1)],
        }),
        "  Size: AIRK ran out of time, so it cannot say whether this folder is within the limits \
         of 4.0 GiB and 100000 files.\n  It holds up to 6.0 GiB in 99200 files.\n  \
         Its largest subfolders are:\n    src/ (up to 1.0 GiB, up to 1 file)\n  \
         If indexing fails because of the size, leave out subfolders with --exclude.\n"
    );
    for check in [
        SizeCheck::Incomplete {
            limits: LIMITS,
            measured: None,
            largest: vec![],
        },
        SizeCheck::Unavailable {},
    ] {
        let text = text(&check);
        assert!(text.contains("cannot say") || text.contains("could not measure"));
        assert!(!text.contains("subfolders are"), "{text}");
    }
}

/// `--exclude` refuses a name with `*` or `?`, so the review does not offer it.
#[test]
fn a_name_that_exclude_refuses_is_left_out_in_admin() {
    let over = |paths: &[&str]| {
        let folders = paths.iter().map(|path| measured_folder(path, 1 << 30, 7));
        let text = size_text(
            &SizeCheck::Over {
                limits: LIMITS,
                measured: SourceSize {
                    source_bytes: 6 << 30,
                    files: 99_200,
                },
                suggested: folders.clone().collect(),
                fits_after: true,
                largest: folders.collect(),
            },
            &Reviewed::NewFolder(Shell::Posix),
        );
        let (_, after) = text.split_once("without:\n").unwrap();
        after.to_owned()
    };
    let nothing = "  If you leave out nothing, the first indexing stops, and AIRK then tries to \
                   leave out enough subfolders by itself.\n";
    let admin = "  --exclude does not take these names. Leave them out in Admin when you add the \
                 folder there:\n";
    assert_eq!(
        over(&["data", "raw*", "why?"]),
        format!(
            "    data/ (1.0 GiB, 7 files)\n    raw*/ (1.0 GiB, 7 files)\n    \
             why?/ (1.0 GiB, 7 files)\n{nothing}  To leave that out now, run the command again and add:\n    \
             --exclude data/\n{admin}    raw*/\n    why?/\n"
        )
    );
    assert_eq!(
        over(&["raw*"]),
        format!("    raw*/ (1.0 GiB, 7 files)\n{nothing}{admin}    raw*/\n")
    );
}

fn left_out(path: &str, source_bytes: u64, files: u64) -> LeftOutFolder {
    LeftOutFolder {
        path: path.into(),
        limit: SizeLimit::SourceBytes,
        allowed: 4 << 30,
        measured: 9 << 30,
        source_bytes,
        files,
        extracted_bytes: None,
    }
}

/// Folders with one name in the subfolders of one folder take one line. The
/// line stands where the first of them stood and adds up what they hold.
#[test]
fn folders_of_one_kind_share_a_line() {
    let folders = [
        left_out("testdata/a/logs", 3 << 30, 10),
        left_out("media", 2 << 30, 1),
        left_out("testdata/b/logs", 1 << 30, 5),
        left_out("testdata/b/backup", 1 << 20, 4),
        left_out("x/logs", 1024, 2),
        left_out("y/logs", 1024, 3),
        left_out("@shared/a/logs", 1024, 1),
        // In the source folder itself, so in no subfolder of anything.
        left_out("@shared/logs", 512, 1),
        left_out("logs", 512, 1),
    ];
    assert_eq!(
        left_out_rows(&folders),
        "    logs/ in 2 subfolders of testdata/ (4.0 GiB, 15 files)\n    \
         media/ (2.0 GiB, 1 file)\n    \
         testdata/b/backup/ (1.0 MiB, 4 files)\n    \
         logs/ in 2 subfolders (2.0 KiB, 5 files)\n    \
         @shared/a/logs/ (1.0 KiB, 1 file)\n    \
         @shared/logs/ (512 bytes, 1 file)\n    \
         logs/ (512 bytes, 1 file)\n"
    );
}

/// An index with other exclusions is not a new folder: AIRK would leave
/// subfolders out by itself, and no option belongs to that.
#[test]
fn a_changed_index_says_what_airk_would_do_next() {
    let spell = |folder: &MeasuredFolder| format!("@shared/{}", folder.path);
    let text = |check: &SizeCheck| size_text(check, &Reviewed::Index(&spell));
    let measured = SourceSize {
        source_bytes: 6 << 30,
        files: 99_200,
    };
    assert_eq!(
        text(&SizeCheck::Fits {
            limits: LIMITS,
            measured: SourceSize {
                source_bytes: 1536,
                files: 2
            },
        }),
        "  Size after this change: at most 1.5 KiB in 2 files. The limits are 4.0 GiB and \
         100000 files.\n  A third limit, on the extracted text, is checked only while indexing.\n"
    );
    assert_eq!(
        text(&too_large()),
        "  Size after this change: 6.0 GiB in 99200 files. The limits are 4.0 GiB and 100000 \
         files, so the next update would fail.\n  AIRK would then leave out by itself:\n    \
         @shared/test data/ (5.0 GiB, 96000 files)\n"
    );
    assert_eq!(
        text(&SizeCheck::Over {
            limits: LIMITS,
            measured,
            suggested: vec![],
            fits_after: false,
            largest: vec![measured_folder("src", 1 << 30, 1)],
        }),
        "  Size after this change: 6.0 GiB in 99200 files. The limits are 4.0 GiB and 100000 \
         files, so the next update would fail.\n  Leaving out more subfolders is not enough. \
         Leave out more yourself with --exclude.\n  Its largest subfolders are:\n    \
         @shared/src/ (1.0 GiB, 1 file)\n"
    );
    let unknown = text(&SizeCheck::Incomplete {
        limits: LIMITS,
        measured: None,
        largest: vec![],
    });
    assert!(unknown.contains("cannot say"), "{unknown}");
    assert!(unknown.contains("after this change"), "{unknown}");
    assert!(!unknown.contains("--exclude"), "{unknown}");
}
