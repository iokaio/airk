// SPDX-License-Identifier: Apache-2.0
//! Generated files from the setting of an index to its status (Decision 201).
use super::{
    examinations::{id, text, write},
    *,
};
use airk_core::{
    generated_files::{GeneratedFilesChoices, KeptClass, KeptFolder, KeptFolders, RULE},
    index_catalog::{CatalogRevision, DenyId, IndexId, PathScope},
    source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourcePolicy, SourceRoot},
};
use serde_json::{Value, json};

const KEY: &str = "generated-files/src_0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a";
/// Seven bytes each.
const LOG: &[u8] = b"{\"a\":1}";

/// 60 logs in `runs/one/log`, a plan beside them, and one file outside. A new
/// index has the setting that Setup writes, and an older one has none.
fn folder(new_index: bool) -> Result<Folder> {
    let folder = Folder::new(&[("a.txt", "alpha\n")])?;
    folder.write_logs("runs/one/log", 60)?;
    write(folder.root.join("runs/one/log/plan.md"), b"a plan\n")?;
    folder.catalog(&[(0x0a, &folder.root)])?;
    if new_index {
        write(folder.setting(), br#"{"schema":1,"rule":1}"#)?;
    }
    Ok(folder)
}

fn choices(on: bool, kept: Vec<KeptFolders>) -> Option<GeneratedFilesChoices> {
    Some(GeneratedFilesChoices {
        rule: RULE,
        on,
        kept,
    })
}

impl Folder {
    fn write_logs(&self, folder: &str, count: usize) -> Result<()> {
        (0..count).try_for_each(|at| {
            let name = format!("{folder}/call-20260303T1015{:02}.{at:03}.json", at % 60);
            write(self.root.join(name), LOG)
        })
    }

    fn setting(&self) -> PathBuf {
        self.kernel.store.directory().join("generated-files.json")
    }

    fn indexed(&self) -> Result<usize> {
        Ok(self.kernel.status()?.files)
    }

    /// `generated_files` of the index status, and of the full one beside it.
    fn said(&self) -> Result<Option<Value>> {
        let summary = self
            .kernel
            .status_summary()?
            .get("generated_files")
            .cloned();
        let full = serde_json::to_value(self.kernel.status()?)?;
        assert_eq!(full.get("generated_files"), summary.as_ref(), "one answer");
        Ok(summary)
    }

    fn stored(&self) -> Result<Option<Vec<u8>>> {
        let mut stored = self.kernel.store.plain_read()?.stored_examinations()?;
        Ok(stored.remove(KEY))
    }

    /// Written past the store, which publishes no damaged result.
    fn replace_stored(&self, body: Option<&str>) -> Result<()> {
        let database = self.kernel.store.directory().join("index.sqlite3");
        let database = rusqlite::Connection::open(database)?;
        let changed = match body {
            Some(body) => database.execute(
                "INSERT OR REPLACE INTO resources(key,body) VALUES(?1,?2)",
                (KEY, body.as_bytes()),
            )?,
            None => database.execute("DELETE FROM resources WHERE key=?1", [KEY])?,
        };
        anyhow::ensure!(changed == 1, "one result");
        Ok(())
    }

    /// The user makes these choices, in the `step`th change.
    fn choose(&self, step: u8, generated: Option<GeneratedFilesChoices>) -> Result<()> {
        self.apply(step, generated, None)
    }

    fn apply(
        &self,
        step: u8,
        generated_files: Option<GeneratedFilesChoices>,
        excluded: Option<&str>,
    ) -> Result<()> {
        let policy = SourcePolicy {
            schema: POLICY_SCHEMA.into(),
            index_id: IndexId::from_identity(Incarnation::from_bytes([11; 16])),
            owner_binding: self.identity.project,
            namespace: "collections-1.4".into(),
            collection: "fresh".into(),
            epoch: CatalogRevision::try_from(u64::from(step))?,
            roots: vec![SourceRoot {
                id: id(0x0a),
                canonical_path: text(&self.root)?,
                aliases: vec![],
                owner: true,
            }],
            positive_includes: None,
            denies: excluded
                .map(|path| DenyRule {
                    source_root_id: id(0x0a),
                    kind: PathScope::Subtree,
                    path: path.into(),
                    rule_id: DenyId::from_identity(Incarnation::from_bytes([13; 16])),
                    reason: DenyReason::Trim,
                    created_epoch: CatalogRevision::INITIAL,
                    size: None,
                })
                .into_iter()
                .collect(),
            generated_files,
        };
        let bound = self
            .kernel
            .with_expected_source_policy(Some(policy.clone()))?;
        bound.apply_source_policy(&policy, Incarnation::from_bytes([step; 16]))?;
        Ok(())
    }

    fn digest(&self) -> Result<Option<Sha256Digest>> {
        let state = self.kernel.current_reader()?.collection_state()?;
        let state = state.context("collection state")?;
        Ok(state.configuration.generated_files_digest)
    }
}

/// The highest folder that holds nothing else counts, and documents do not
/// matter for that.
fn logs_of(folder: &str) -> Value {
    logs_in("0a", folder)
}

/// `root` is the byte of the ID of the source folder.
fn logs_in(root: &str, folder: &str) -> Value {
    json!({"files": 60, "source_bytes": 420, "total_folders": 1, "places": [
        {"root": format!("src_{}", root.repeat(16)), "place": {"path": folder}, "folders": 1,
         "reason": "generated_files", "files": 60, "source_bytes": 420}
    ]})
}

#[test]
fn a_new_index_leaves_generated_files_out_and_a_second_scan_changes_nothing() -> Result<()> {
    let folder = folder(true)?;
    assert_eq!(
        folder.kernel.generated_files_setting()?.state,
        airk_core::generated_files::GeneratedFilesState::On
    );
    folder.run(1, 0)?;
    assert_eq!(folder.files()?, ["a.txt", "runs/one/log/plan.md"]);
    let said = json!({"rule": 1, "state": "on", "left_out": logs_of("runs")});
    assert_eq!(folder.said()?, Some(said.clone()));
    assert!(folder.digest()?.is_some());
    let published = folder.publication()?;
    let stored = folder.stored()?;

    folder.run(2, 0)?;
    folder.kernel.index_service_sources()?;
    assert_eq!(folder.publication()?, published, "nothing differs");
    assert_eq!(folder.stored()?, stored);

    // The count for the coverage check leaves out the same files.
    let coverage = folder.kernel.coverage(true)?;
    assert_eq!((coverage.eligible, coverage.current), (2, 2));
    assert_eq!((coverage.missing, coverage.pending_removals), (0, 0));

    // Without the logs there is nothing to report.
    std::fs::remove_dir_all(folder.root.join("runs"))?;
    folder.run(3, 0)?;
    assert_eq!(folder.stored()?, None);
    assert_eq!(folder.said()?, Some(json!({"rule": 1, "state": "on"})));
    Ok(())
}

#[test]
fn an_older_index_only_gets_a_suggestion_and_keeps_its_configuration() -> Result<()> {
    let folder = folder(false)?;
    std::fs::remove_dir_all(folder.root.join("runs"))?;
    folder.run(1, 0)?;
    assert_eq!(folder.said()?, None, "it has nothing to say");
    folder.write_logs("runs/one/log", 60)?;
    folder.run(2, 0)?;
    assert_eq!(folder.indexed()?, 61);
    assert_eq!(folder.digest()?, None);
    assert_eq!(
        folder.said()?,
        Some(json!({"rule": 1, "state": "suggested", "suggested": logs_of("runs")}))
    );
    let coverage = folder.kernel.coverage(true)?;
    assert_eq!((coverage.eligible, coverage.current), (61, 61));
    Ok(())
}

/// The answer of a complete scan depends only on the files and the choices.
#[test]
fn a_complete_scan_does_not_read_the_stored_result() -> Result<()> {
    let folder = folder(true)?;
    folder.write_logs("other/log", 70)?;
    folder.run(1, 0)?;
    let files = folder.files()?;
    let stored = folder.stored()?.context("a result")?;
    let written = String::from_utf8(stored.clone())?;
    let cut = concat!(
        r#"{"rule":1,"total_folders":9,"files":900,"source_bytes":900,"folders":["#,
        r#"{"path":"src","reason":"generated_files","files":1,"source_bytes":1}]}"#
    );
    let changed = written.replace(r#""runs""#, r#""jobs""#);
    assert_ne!(changed, written);
    for (step, body) in [None, Some(changed.as_str()), Some(cut), Some("damaged")]
        .into_iter()
        .enumerate()
    {
        folder.replace_stored(body)?;
        // One file changes, so that the scan has something to publish.
        write(folder.root.join("a.txt"), format!("{step}\n").as_bytes())?;
        folder.run(u8::try_from(step)? + 2, 0)?;
        assert_eq!(folder.files()?, files, "{body:?}");
        assert_eq!(folder.stored()?, Some(stored.clone()), "{body:?}");
    }
    Ok(())
}

#[test]
fn a_damaged_result_gives_no_number_and_a_damaged_setting_is_a_named_error() -> Result<()> {
    let folder = folder(true)?;
    folder.run(1, 0)?;
    folder.replace_stored(Some("damaged"))?;
    assert_eq!(
        folder.said()?,
        Some(json!({"rule": 1, "state": "on", "pending": true}))
    );
    assert!(folder.kernel.current_reader()?.generated_files().is_err());

    write(folder.setting(), br#"{"schema":1,"rule":2}"#)?;
    let before = folder.publication()?;
    for error in [
        folder.run(2, 0).err(),
        folder.kernel.index_service_sources().err(),
        folder.kernel.coverage(true).err(),
        folder.kernel.status_summary().err(),
        folder.kernel.generated_files_setting().err(),
    ] {
        let error = format!("{:#}", error.context("the setting cannot be read")?);
        assert!(error.contains("setting for generated files"), "{error}");
    }
    assert_eq!(folder.publication()?, before);
    Ok(())
}

/// Until the next complete scan the status names the new choice and gives no
/// number of the old one.
#[test]
fn the_user_turns_the_rule_on_and_off_and_keeps_folders() -> Result<()> {
    let folder = folder(false)?;
    folder.write_logs("runs/two/log", 60)?;
    folder.run(1, 0)?;
    assert_eq!(folder.indexed()?, 122);
    let unchanged = |folder: &Folder| {
        let read = folder.kernel.store.plain_read()?;
        anyhow::Ok(read.artifacts()?.remove("a.txt"))
    };
    let before = serde_json::to_value(unchanged(&folder)?)?;

    folder.choose(1, choices(true, vec![]))?;
    assert_eq!(
        folder.said()?,
        Some(json!({"rule": 1, "state": "on", "pending": true}))
    );
    let report = folder.kernel.index_service_sources()?;
    // Only the 120 logs go. The two files that stay are not written again.
    let changed = report.current.map(|work| work.changed_artifacts);
    assert_eq!(changed, Some(120));
    assert_eq!(folder.files()?, ["a.txt", "runs/one/log/plan.md"]);
    let said = folder.said()?.context("a status")?;
    assert_eq!(said["left_out"]["files"], 120);
    assert_eq!(said.get("pending"), None);
    assert_eq!(serde_json::to_value(unchanged(&folder)?)?, before);

    let one = KeptFolders::Folder(KeptFolder {
        root: id(0x0a),
        path: "runs/one/log".into(),
    });
    folder.choose(2, choices(true, vec![one]))?;
    folder.kernel.index_service_sources()?;
    assert_eq!(folder.indexed()?, 62);
    assert_eq!(
        folder.said()?,
        Some(
            json!({"rule": 1, "state": "on", "kept": [{"root": String::from(id(0x0a)), "place": {"path": "runs/one/log"}}],
            "left_out": logs_of("runs")})
        )
    );

    let class = KeptFolders::Class(KeptClass {
        root: id(0x0a),
        parent: "runs".into(),
        name: "log".into(),
    });
    folder.choose(3, choices(true, vec![class]))?;
    folder.write_logs("runs/three/log", 60)?;
    folder.kernel.index_service_sources()?;
    assert_eq!(folder.indexed()?, 182, "also the later folder");
    assert_eq!(
        folder.said()?,
        Some(json!({"rule": 1, "state": "on", "kept": [
            {"root": String::from(id(0x0a)), "place": {"parent": "runs", "name": "log"}}
        ]}))
    );

    folder.choose(4, choices(false, vec![]))?;
    assert_eq!(
        folder.said()?,
        Some(json!({"rule": 1, "state": "off", "pending": true}))
    );
    folder.kernel.index_service_sources()?;
    assert_eq!(folder.indexed()?, 182);
    // Nobody suggests again what the user refused.
    assert_eq!(folder.said()?, Some(json!({"rule": 1, "state": "off"})));
    assert_eq!(folder.stored()?, None);
    Ok(())
}

#[test]
fn only_a_complete_scan_replaces_the_result() -> Result<()> {
    let folder = folder(false)?;
    folder.run(1, 0)?;
    let stored = folder.stored()?.context("a result")?;
    folder.write_logs("other/log", 60)?;
    folder
        .kernel
        .index_paths(&["other/log/call-20260303T101500.000.json".into()])?;
    assert_eq!(folder.stored()?, Some(stored.clone()));
    let away = folder.root.with_file_name("away");
    std::fs::rename(&folder.root, &away)?;
    assert!(folder.run(2, 0).is_err());
    std::fs::rename(&away, &folder.root)?;
    assert_eq!(folder.stored()?, Some(stored.clone()));
    folder.run(3, 0)?;
    assert_ne!(folder.stored()?, Some(stored));

    // With the rule on, one new file can decide about a whole folder, so a scan
    // of single paths looks at everything.
    let folder = self::folder(true)?;
    std::fs::remove_file(
        folder
            .root
            .join("runs/one/log/call-20260303T101500.000.json"),
    )?;
    folder.write_logs("other/log", 49)?;
    folder.run(1, 0)?;
    assert_eq!(folder.indexed()?, 51);
    folder.write_logs("other/log", 50)?;
    folder
        .kernel
        .index_paths(&["other/log/call-20260303T101549.049.json".into()])?;
    assert_eq!(folder.files()?, ["a.txt", "runs/one/log/plan.md"]);
    Ok(())
}

#[test]
fn what_the_user_excluded_is_not_shown_and_does_not_count() -> Result<()> {
    let folder = folder(true)?;
    folder.write_logs("private/log", 60)?;
    folder.run(1, 0)?;
    folder.apply(1, None, Some("private"))?;
    let said = folder.said()?.context("a status")?;
    assert_eq!(said, json!({"rule": 1, "state": "on", "pending": true}));
    folder.run(2, 0)?;
    assert_eq!(
        folder.said()?,
        Some(json!({"rule": 1, "state": "on", "left_out": logs_of("runs")}))
    );
    Ok(())
}

#[test]
fn only_a_caller_who_reads_the_whole_folder_learns_of_generated_files() -> Result<()> {
    let folder = folder(true)?;
    write(folder.root.join("public/b.txt"), b"beta\n")?;
    let mut authority = crate::scoped_reads::tests::fixture(&folder.kernel.root_id());
    authority.backing = folder.identity.project;
    folder.catalog(&[(3, &folder.root)])?;
    folder.run(1, 0)?;
    let whole = folder.kernel.with_selection_reads(authority.clone())?;
    assert_eq!(
        whole.status_summary()?["generated_files"]["left_out"],
        logs_in("03", "runs")
    );
    // The same authority, less a part of the folder.
    let mut part = authority.clone();
    part.arms[0].1.include.at.path = "public".into();
    let mut denied = authority.clone();
    denied.selection.owner = airk_core::scoped_reads::SelectionOwnerKind::Agent;
    denied.availability_revision = Some(1);
    denied.withheld = vec![airk_core::location_selection::Location {
        path: "private".into(),
        ..authority.arms[0].1.include.at.clone()
    }];
    for narrowed in [part, denied] {
        let reader = folder.kernel.with_selection_reads(narrowed)?;
        for refused in [
            reader.status_summary().map(drop).unwrap_err(),
            reader.current_status().map(drop).unwrap_err(),
        ] {
            assert!(
                refused.is::<airk_core::scoped_reads::ScopeReadRefused>(),
                "{refused:#}"
            );
        }
    }
    Ok(())
}
