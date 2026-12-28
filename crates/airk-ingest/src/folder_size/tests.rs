// SPDX-License-Identifier: Apache-2.0
//! Every expected size below is written by hand from the fixture.
use super::*;
use airk_core::{
    Snapshot,
    identity::{Incarnation, Sha256Digest},
    index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, SourceRootId},
    size_exclusions::FolderSize,
    source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourcePolicy, SourceRoot},
};
use std::{cell::Cell, fs, sync::Mutex};

struct Tree {
    _temp: tempfile::TempDir,
    root: PathBuf,
    data: PathBuf,
}

impl Tree {
    fn new() -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let base = temp.path().canonicalize()?;
        let (root, data) = (base.join("source"), base.join("data"));
        fs::create_dir(&root)?;
        fs::create_dir(&data)?;
        Ok(Self {
            _temp: temp,
            root,
            data,
        })
    }

    fn file(&self, path: &str, content: impl AsRef<[u8]>) -> Result<()> {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().context("fixture parent")?)?;
        fs::write(path, content)?;
        Ok(())
    }

    fn roots(&self) -> Vec<SizeRoot> {
        vec![SizeRoot {
            path: self.root.clone(),
            alias: None,
        }]
    }

    fn excluding(&self, path: &str) -> SourcePolicy {
        let id = SourceRootId::from_identity(Incarnation::from_bytes([1; 16]));
        SourcePolicy {
            schema: POLICY_SCHEMA.into(),
            index_id: IndexId::from_identity(Incarnation::from_bytes([2; 16])),
            owner_binding: Sha256Digest::from_bytes([3; 32]),
            namespace: "collections-1.4".into(),
            collection: "main".into(),
            epoch: CatalogRevision::INITIAL,
            roots: vec![SourceRoot {
                id,
                canonical_path: self.root.to_str().unwrap().into(),
                aliases: vec![],
                owner: true,
            }],
            positive_includes: None,
            denies: vec![DenyRule {
                source_root_id: id,
                kind: PathScope::Subtree,
                path: path.into(),
                rule_id: DenyId::from_identity(Incarnation::from_bytes([4; 16])),
                reason: DenyReason::Trim,
                created_epoch: CatalogRevision::INITIAL,
                size: None,
            }],
            generated_files: None,
        }
    }
}

const ROOMY: AllowedSize = AllowedSize {
    source_bytes: 1 << 40,
    files: 1 << 20,
    extracted_bytes: 1 << 40,
};
/// Over every limit, so every doubtful file is opened.
const NOTHING: AllowedSize = AllowedSize {
    source_bytes: 0,
    files: 0,
    extracted_bytes: 0,
};

fn request<'a>(tree: &'a Tree, roots: &'a [SizeRoot], allowed: AllowedSize) -> SizeRequest<'a> {
    SizeRequest {
        roots,
        data_dir: &tree.data,
        source_rules: SourceRules::default(),
        file_bytes: crate::MAX_FILE_BYTES as u64,
        allowed,
        entries: 1000,
        deadline: Instant::now() + Duration::from_secs(120),
    }
}

/// `(files, bytes)` in total, and by first-level folder.
type Sizes = ((u64, u64), Vec<(String, u64, u64)>);

fn sizes(seen: &FolderSizes) -> Sizes {
    (
        (
            seen.folders.total().files,
            seen.folders.total().source_bytes,
        ),
        seen.folders
            .first_level()
            .iter()
            .map(|folder| {
                (
                    folder.path.clone(),
                    folder.size.files,
                    folder.size.source_bytes,
                )
            })
            .collect(),
    )
}

fn named(rows: &[(&str, u64, u64)]) -> Vec<(String, u64, u64)> {
    rows.iter()
        .map(|(path, files, bytes)| ((*path).into(), *files, *bytes))
        .collect()
}

/// Text, ignored text, binary data and formats that indexing refuses by name.
fn mixed(tree: &Tree) -> Result<()> {
    tree.file("readme.md", "12345")?;
    tree.file("src/a.rs", "1234567890")?;
    tree.file("src/deep/b.rs", "123")?;
    tree.file("src/deep/.gitignore", "*.log\n")?;
    tree.file("src/deep/c.log", "ignored below")?;
    tree.file("assets/logo.png", [0x89, b'P', b'N', b'G', 0, 1, 2])?;
    tree.file("assets/latin.txt", [b'c', b'a', b'f', 0xe9])?;
    tree.file("assets/note.txt", "caf\u{e9}")?;
    tree.file("docs/manual.pdf", "%PDF-1.4")?;
    tree.file("private/notes.txt", "ignored by the root")?;
    tree.file("node_modules/x/index.js", "never indexed")?;
    tree.file(".airkignore", "private/\n")?;
    Ok(())
}

/// The files and bytes that a real scan indexes.
fn scanned(tree: &Tree) -> Result<(Vec<String>, u64)> {
    let previous = Snapshot::empty(tree.root.to_str().unwrap().into());
    let (indexed, _) = crate::scan(&tree.root, &tree.data, &previous)?;
    let bytes = indexed.artifacts.values().map(|file| file.bytes as u64);
    let bytes = bytes.sum();
    Ok((indexed.artifacts.into_keys().collect(), bytes))
}

#[test]
fn what_is_counted_is_what_a_scan_indexes() -> Result<()> {
    let tree = Tree::new()?;
    mixed(&tree)?;
    let roots = tree.roots();
    let seen = measure(&request(&tree, &roots, NOTHING), &|_| Ok(()))?;
    assert_eq!(seen.measured, Measured::Decided);
    // .airkignore 9 and readme.md 5 lie in no folder. `src` holds 10 + 3, and
    // 6 in its .gitignore.
    assert_eq!(
        sizes(&seen),
        ((6, 38), named(&[("assets", 1, 5), ("src", 3, 19)]))
    );
    assert_eq!(
        scanned(&tree)?,
        (
            [
                ".airkignore",
                "assets/note.txt",
                "readme.md",
                "src/a.rs",
                "src/deep/.gitignore",
                "src/deep/b.rs"
            ]
            .map(String::from)
            .to_vec(),
            38
        )
    );
    Ok(())
}

/// Files at which a second classification could differ from the scan's own.
#[test]
fn office_files_and_cut_characters_count_as_in_a_scan() -> Result<()> {
    let tree = Tree::new()?;
    let mut document = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    document.start_file(
        "word/document.xml",
        zip::write::SimpleFileOptions::default(),
    )?;
    std::io::Write::write_all(
        &mut document,
        br#"<w:document xmlns:w="w"><w:body><w:p><w:r><w:t>Hello</w:t></w:r></w:p></w:body></w:document>"#,
    )?;
    let document = document.finish()?.into_inner();
    assert!(document.contains(&0), "an Office file is not text");
    tree.file("office/letter.DOCX", &document)?;
    // The first of the two bytes of the last character is byte 65536.
    let mut cut = vec![b'x'; START_BYTES - 1];
    cut.extend("\u{e9} and more".as_bytes());
    tree.file("text/cut.txt", &cut)?;
    // The same start, but the file ends inside that character.
    tree.file("text/broken.txt", &cut[..START_BYTES])?;
    // The scan cannot read a file that is open for writing.
    fs::File::create(tree.root.join("text/long.txt"))?
        .set_len(crate::documents::MAX_EXTRACTED as u64 + 1)?;
    let roots = tree.roots();
    let seen = measure(&request(&tree, &roots, NOTHING), &|_| Ok(()))?;
    let (office, text) = (document.len() as u64, cut.len() as u64);
    assert_eq!(
        sizes(&seen),
        (
            (2, office + text),
            named(&[("office", 1, office), ("text", 1, text)])
        )
    );
    assert_eq!(
        scanned(&tree)?,
        (
            vec!["office/letter.DOCX".into(), "text/cut.txt".into()],
            office + text
        )
    );
    Ok(())
}

#[test]
fn a_folder_that_fits_by_names_and_sizes_is_never_opened() -> Result<()> {
    let tree = Tree::new()?;
    mixed(&tree)?;
    let roots = tree.roots();
    let mut request = request(&tree, &roots, ROOMY);
    let refuse = |_: &Path, _: &Path| -> Result<bool> { panic!("no file is opened") };
    let seen = measure_with(&request, &|_| Ok(()), &refuse)?;
    assert_eq!(seen.measured, Measured::Decided);
    // The two files that are not text still count: 7 and 4 bytes.
    assert_eq!(seen.folders.total().files, 8);
    assert_eq!(seen.folders.total().source_bytes, 49);

    // Exactly at both limits it still fits.
    request.allowed.files = 8;
    request.allowed.source_bytes = 49;
    assert_eq!(
        measure_with(&request, &|_| Ok(()), &refuse)?.measured,
        Measured::Decided
    );
    Ok(())
}

#[test]
fn opening_ends_as_soon_as_the_rest_fits() -> Result<()> {
    let tree = Tree::new()?;
    tree.file("a/large.bin", [0; 500])?;
    for name in 0..50 {
        tree.file(&format!("b/{name}.txt"), "1234567890")?;
    }
    let roots = tree.roots();
    let mut request = request(&tree, &roots, ROOMY);
    request.allowed.source_bytes = 500;
    let seen = measure(&request, &|_| Ok(()))?;
    assert_eq!(seen.measured, Measured::Decided);
    assert_eq!(sizes(&seen), ((50, 500), named(&[("b", 50, 500)])));
    Ok(())
}

#[test]
fn an_exclusion_and_a_second_source_folder_are_measured_with_the_rest() -> Result<()> {
    let tree = Tree::new()?;
    tree.file("big/a.txt", "1234567890")?;
    tree.file("rest/b.txt", "123")?;
    let other = tree.root.with_file_name("other");
    fs::create_dir_all(other.join("rest"))?;
    fs::write(other.join("rest/c.txt"), "1234")?;
    let mut roots = tree.roots();
    roots.push(SizeRoot {
        path: other.clone(),
        alias: Some("other".into()),
    });
    let policy = tree.excluding("big");
    let mut request = request(&tree, &roots[..1], NOTHING);
    request.source_rules.policy = Some(&policy);
    let seen = measure(&request, &|_| Ok(()))?;
    assert_eq!(sizes(&seen), ((1, 3), named(&[("rest", 1, 3)])));

    request.source_rules.policy = None;
    request.roots = &roots;
    let seen = measure(&request, &|_| Ok(()))?;
    assert_eq!(seen.folders.total().source_bytes, 17);
    let folder = |source: &Path, path: &str, source_bytes| FolderSize {
        source: source.to_str().unwrap().into(),
        path: path.into(),
        size: IndexedSize {
            source_bytes,
            files: 1,
            extracted_bytes: None,
        },
    };
    // `other` sorts before `source`.
    assert_eq!(
        seen.folders.first_level(),
        [
            folder(&other, "rest", 4),
            folder(&tree.root, "big", 10),
            folder(&tree.root, "rest", 3),
        ]
    );
    Ok(())
}

#[test]
fn a_file_that_is_too_large_to_index_does_not_count() -> Result<()> {
    let tree = Tree::new()?;
    tree.file("a/fits.txt", "1234567890")?;
    tree.file("a/over.txt", "12345678901")?;
    let roots = tree.roots();
    let mut request = request(&tree, &roots, NOTHING);
    request.file_bytes = 10;
    let seen = measure(&request, &|_| Ok(()))?;
    assert_eq!(sizes(&seen), ((1, 10), named(&[("a", 1, 10)])));

    // Text beyond the extraction limit is refused. An Office file is not text.
    let long = fs::File::create(tree.root.join("a/long.txt"))?;
    long.set_len(crate::documents::MAX_EXTRACTED as u64 + 1)?;
    let office = fs::File::create(tree.root.join("a/book.XLSX"))?;
    office.set_len(crate::documents::MAX_EXTRACTED as u64 + 1)?;
    request.file_bytes = crate::MAX_FILE_BYTES as u64;
    let seen = measure(&request, &|_| Ok(()))?;
    assert_eq!(seen.folders.total().files, 3);
    assert_eq!(
        seen.folders.total().source_bytes,
        21 + crate::documents::MAX_EXTRACTED as u64 + 1
    );
    Ok(())
}

#[test]
fn a_walk_that_was_cut_never_counts_as_decided() -> Result<()> {
    let tree = Tree::new()?;
    mixed(&tree)?;
    let roots = tree.roots();
    let mut cut = request(&tree, &roots, ROOMY);
    cut.entries = 3;
    assert_eq!(measure(&cut, &|_| Ok(()))?.measured, Measured::SomeNames);
    let mut late = request(&tree, &roots, ROOMY);
    late.deadline = Instant::now();
    assert_eq!(measure(&late, &|_| Ok(()))?.measured, Measured::SomeNames);
    Ok(())
}

#[test]
fn without_time_for_the_contents_the_sizes_are_upper_bounds() -> Result<()> {
    let tree = Tree::new()?;
    mixed(&tree)?;
    let roots = tree.roots();
    let mut request = request(&tree, &roots, NOTHING);
    request.deadline = Instant::now() + Duration::from_secs(2);
    let deadline = request.deadline;
    // No reader answers before the time is over.
    let slow = move |_: &Path, _: &Path| -> Result<bool> {
        std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
        std::thread::sleep(2 * NOTICE);
        Ok(false)
    };
    let seen = measure_with(&request, &|_| Ok(()), &slow)?;
    assert_eq!(seen.measured, Measured::UpperBounds);
    assert_eq!(
        sizes(&seen),
        ((8, 49), named(&[("assets", 3, 16), ("src", 3, 19)]))
    );
    Ok(())
}

#[test]
fn a_canceled_measurement_ends_with_the_error_of_its_checkpoint() -> Result<()> {
    let tree = Tree::new()?;
    mixed(&tree)?;
    let roots = tree.roots();
    for allowed in [ROOMY, NOTHING] {
        let request = request(&tree, &roots, allowed);
        let opened = Mutex::new(0);
        let calls = Cell::new(0);
        let refused = measure_with(
            &request,
            &|_| {
                calls.set(calls.get() + 1);
                // In the second round the walk is over and files are read.
                let reading = *opened.lock().unwrap() > 0;
                ensure!(
                    !reading && (allowed == NOTHING || calls.get() < 4),
                    "canceled"
                );
                Ok(())
            },
            &|_, _| {
                *opened.lock().unwrap() += 1;
                Ok(true)
            },
        );
        assert_eq!(refused.err().unwrap().to_string(), "canceled");
    }
    Ok(())
}

#[test]
fn a_file_that_cannot_be_opened_stays_in_the_bound() -> Result<()> {
    let tree = Tree::new()?;
    tree.file("a/x.txt", "12345")?;
    let roots = tree.roots();
    let seen = measure_with(&request(&tree, &roots, NOTHING), &|_| Ok(()), &|_, _| {
        anyhow::bail!("held by another program")
    })?;
    assert_eq!(seen.measured, Measured::Decided);
    assert_eq!(sizes(&seen), ((1, 5), named(&[("a", 1, 5)])));
    Ok(())
}

/// A scan does not count a file that another program holds and that no index
/// has. If its name says that it is never text, it is also not counted here.
/// Any other can be text once it is free.
#[test]
fn a_binary_file_in_use_does_not_count_and_a_link_is_never_followed() -> Result<()> {
    let tree = Tree::new()?;
    tree.file("a/x.txt", "12345")?;
    tree.file("a/state.sqlite", [b'x'; 300])?;
    tree.file("a/log.txt", "1234567")?;
    let outside = tree.root.with_file_name("outside");
    fs::create_dir_all(&outside)?;
    fs::write(outside.join("far.txt"), [b'x'; 900])?;
    link_folder(&outside, &tree.root.join("a/linked"))?;
    let _database = crate::inject_in_use(&tree.root.join("a/state.sqlite"));
    let roots = tree.roots();
    let log = crate::inject_in_use(&tree.root.join("a/log.txt"));
    let seen = measure(&request(&tree, &roots, NOTHING), &|_| Ok(()))?;
    assert_eq!(sizes(&seen), ((2, 12), named(&[("a", 2, 12)])));
    assert_eq!(scanned(&tree)?, (vec!["a/x.txt".into()], 5));
    drop(log);
    assert_eq!(
        scanned(&tree)?,
        (vec!["a/log.txt".into(), "a/x.txt".into()], 12)
    );
    Ok(())
}

#[cfg(unix)]
fn link_folder(target: &Path, link: &Path) -> Result<()> {
    Ok(std::os::unix::fs::symlink(target, link)?)
}

#[cfg(windows)]
fn link_folder(target: &Path, link: &Path) -> Result<()> {
    let made = std::process::Command::new("cmd")
        .args(["/d", "/c", "mklink", "/j"])
        .args([link, target])
        .output()?;
    ensure!(made.status.success(), "no junction");
    Ok(())
}

#[test]
fn the_start_of_a_file_decides_whether_it_is_text() -> Result<()> {
    let tree = Tree::new()?;
    for (content, limit, text) in [
        (&b"plain"[..], 64, true),
        (b"nul\0", 64, false),
        (b"caf\xe9", 64, false),
        // The limit cuts the two bytes of the last character.
        ("caf\u{e9} noir".as_bytes(), 4, true),
        // The file itself ends inside a character.
        (b"caf\xc3", 64, false),
        (b"caf\xc3", 4, false),
        // What follows the limit is not seen.
        (b"text\0", 4, true),
    ] {
        tree.file("x", content)?;
        assert_eq!(
            source_read::starts_as_text(
                &tree.root,
                &tree.root.join("x"),
                limit,
                &crate::remembered_folders::RememberedFolders::none()
            )?,
            text,
            "{content:?} up to {limit}"
        );
    }
    Ok(())
}

/// Prints how long both passes take on a prepared folder. See `README.md` in
/// `scripts/dev/size-fixture`.
#[test]
#[ignore = "needs a prepared large folder in AIRK_SIZE_FIXTURE"]
fn timing_of_a_large_folder() -> Result<()> {
    let root = PathBuf::from(std::env::var("AIRK_SIZE_FIXTURE")?).canonicalize()?;
    let data = tempfile::tempdir()?;
    let roots = [SizeRoot {
        path: root,
        alias: None,
    }];
    for (pass, allowed) in [("names", ROOMY), ("names and contents", NOTHING)] {
        let started = Instant::now();
        let seen = measure(
            &SizeRequest {
                roots: &roots,
                data_dir: data.path(),
                source_rules: SourceRules::default(),
                file_bytes: crate::MAX_FILE_BYTES as u64,
                allowed,
                entries: crate::MAX_DISCOVERY_ENTRIES,
                deadline: started + Duration::from_secs(600),
            },
            &|_| Ok(()),
        )?;
        println!("{pass}: {:?} {:?}", started.elapsed(), sizes(&seen));
    }
    Ok(())
}
