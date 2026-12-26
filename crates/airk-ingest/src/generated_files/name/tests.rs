// SPDX-License-Identifier: Apache-2.0
//! The expected answers follow from Decision 201, not from the code.
use super::*;

const UUID: &str = "0b1c2d3e-4f50-4a6b-8c7d-9e0f1a2b3c4d";
const SHA1: &str = "0123456789abcdef0123456789abcdef01234567";

#[test]
fn a_generated_name_has_a_time_to_the_second_and_a_fraction_or_a_full_id() {
    let md5 = &SHA1[..32];
    let sha256 = format!("{SHA1}{}", &SHA1[..24]);
    for name in [
        // A fraction of a second, joined or after a point or a comma.
        "call-20260303T101500.123.json",
        "call_20260303_101500123.log",
        "2026-03-03 10-15-00,5.txt.gz-old_a.txt",
        "call-2026-03-03_10-15-00.123456789.md",
        "call-2026-03-03T10:15:00.123.md",
        "call.20260303101500.7",
        // A full ID, before or after the time.
        &format!("{UUID}_20260303T101500.json"),
        &format!("20260303T101500-{UUID}.md"),
        &format!("20260303T101500-{md5}.txt"),
        &format!("{SHA1}-20260303_101500"),
        &format!("20260303T101500.{sha256}.jsonl"),
        // Leap days and the last second of a day.
        "x-20240229T235959.1.log",
        "x-20000229T000000.1.log",
        // A time zone belongs to the time.
        "call-2026-03-03T10-15-00.123Z.json",
        "call-20260303T101500123+0200.log",
        // Three more digits are a fraction, one or two are the number of a file.
        "migration-20260303101500123.json",
        // A word, or a full ID, beside the time of a text.
        "20260303T101500.123Z call.md",
        "Ablauf 20260303T101500.123.md",
        &format!("20260303T101500.123Z-{UUID}.md"),
        // The case of an extension makes no difference.
        "call-20260303T101500.123.JSON",
        "Call-20260303T101500.123.Md",
    ] {
        assert!(read(name).generated, "{name}");
        assert!(!read(name).dated_document, "{name}");
    }
    for name in [
        // Only to the second, as people and migration tools write it.
        "result-20260310T101500.json",
        "run-review-20261003-082517.md",
        "20260303101500_create_users.json",
        // Only an ID, or a time without its seconds.
        &format!("{UUID}.json"),
        &format!("{md5}.md"),
        &format!("2026-03-03-{UUID}.md"),
        &format!("20260303T1015-{UUID}.md"),
        // An extension is no fraction of a second.
        "x-20260303T101500.7z",
        "x-20260303T101500.123abc",
        "2026030310150001.json",
        "call-202603031015007.json",
        // Too long for a fraction, too short or too long for an ID.
        "x-202603031015001234567890.log",
        &format!("20260303T101500-{}.md", &SHA1[..31]),
        &format!("20260303T101500-{}.md", &SHA1[..39]),
        &format!("20260303T101500-{SHA1}a.md"),
        // Impossible values.
        "x-20261303T101500.123.log",
        "x-20260230T101500.123.log",
        "x-20230229T101500.123.log",
        "x-19000229T101500.123.log",
        "x-20260431T101500.123.log",
        "x-20260303T241500.123.log",
        "x-20260303T106000.123.log",
        "x-20260303T101560.123.log",
        "x-18990303T101500.123.log",
        "x-21000303T101500.123.log",
        "x-20260300T101500.123.log",
        // The digits of an ID are no time.
        "20260303-1015-4a00-8123-9e0f1a2b3c4d.json",
        "app.log",
    ] {
        assert!(!read(name).generated, "{name}");
    }
}

/// What a person wrote, source code and project files stay, whatever their name.
#[test]
fn a_kept_format_is_never_generated() {
    for (name, dated_document) in [
        ("README-20260303T101500.123.md", false),
        ("readme_20260303T101500.123.txt", false),
        ("a-20260303T101500.123.rs", false),
        ("a-20260303T101500.123.sql", false),
        ("a-20260303T101500.123.csproj", false),
        ("a-20260303T101500.123.vcxproj", false),
        ("a-20260303T101500.123.yaml", false),
        ("a-20260303T101500.123.yml", false),
        ("a-20260303T101500.123.xml", false),
        ("a-20260303T101500.123.docx", true),
        ("a-20260303T101500.123.xlsx", true),
        ("a-20260303T101500.123.pdf", true),
        ("a-20260303T101500.123.HTML", true),
        ("a-20260303T101500.123.vtt", true),
        ("a-20260303T101500.docx", false),
        // Text whose name is nothing but a time.
        ("20260303T101500.123.md", false),
        ("2026-03-03 10-15-00.123.txt", false),
        ("_20260303T101500.123_.md", false),
        // The same with a time zone, where a file name can have a colon and
        // where it cannot.
        ("2026-03-03T10-15-00.123Z.md", false),
        ("20260303T101500.123z.md", false),
        ("20260303T101500123Z.txt", false),
        ("2026-03-03T10:15:00.123+02:00.md", false),
        ("2026-03-03T10-15-00.123+0200.md", false),
        ("2026-03-03T10-15-00.123+02-00.md", false),
        ("2026-03-03T10_15_00.123+05_30.md", false),
        ("2026-03-03T10-15-00.123-0500.md", false),
        ("2026-03-03T10-15-00.123+02.md", false),
        ("2026-03-03 10-15-00.123 UTC.md", false),
        // With half a day, the number of a copy, or a word that names nothing.
        ("2026-03-03 10-15-00.123 PM.md", false),
        ("2026-03-03 10-15-00.123am.md", false),
        ("2026-03-03T10-15-00.123Z (1).md", false),
        ("2026-03-03T10-15-00.123Z - Copy (2).md", false),
        ("Note 2026-03-03T10-15-00.123Z (1).md", false),
        ("3 20260303T101500.123.md", false),
    ] {
        let read = read(name);
        assert!(!read.generated, "{name}");
        assert_eq!(read.dated_document, dated_document, "{name}");
    }
    // Data with such a name is no note.
    assert!(read("20260303T101500.123.json").generated);
    assert!(read("2026-03-03T10-15-00.123Z (1).json").generated);
}

#[test]
fn one_form_stands_for_all_names_that_differ_only_in_time_id_and_number() {
    let form = |name: &str| read(name).form;
    assert_eq!(form("call-17-20260303T101500.123.json"), "call-#-#.json");
    assert_eq!(
        form("call-3-20261231T235959.9.json"),
        form("call-17-20260303T101500.123.json")
    );
    assert_eq!(
        form(&format!("a_{UUID}_20260303T101500.md")),
        form("a_ffffffff-0000-1111-2222-333333333333_20250101T000000.md")
    );
    for zone in ["Z", "+0200", "+02:00", "+02-00", "+02_00", "-0330", "+02"] {
        assert_eq!(
            form(&format!("call-20260303T101500.123{zone}.md")),
            "call-#.md",
            "{zone}"
        );
    }
    // These are no time zones.
    assert_eq!(form("call-20260303T101500.123-0001.md"), "call-#-#.md");
    assert_eq!(form("call-20260303T101500.123-02.md"), "call-#-#.md");
    assert_eq!(form("call-20260303T101500.123+1500.md"), "call-#+#.md");
    assert_eq!(form("call-20260303T101500.123Zeit.md"), "call-#Zeit.md");
    assert_ne!(
        form("a-20260303T101500.1.md"),
        form("b-20260303T101500.1.md")
    );
    assert_ne!(
        form("a-20260303T101500.1.md"),
        form("a-20260303T101500.1.json")
    );
    // Folders that each have an ID of their own do not repeat.
    assert_eq!(folder_form("run-20260303T101500-7"), "run-#-#");
    assert_eq!(folder_form("2026-03-03"), "#-#-#");
    assert_ne!(
        folder_form("abcdefab-0000-1111-2222-333333333333"),
        folder_form("fedcbafe-0000-1111-2222-333333333333")
    );
    // Names of any language and length.
    for name in [
        "",
        ".",
        "..",
        ".123",
        "ä-20260303T101500.1.md",
        "日本語.txt",
        "é",
    ] {
        read(name);
        folder_form(name);
    }
}
