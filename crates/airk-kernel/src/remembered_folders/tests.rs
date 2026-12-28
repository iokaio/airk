// SPDX-License-Identifier: Apache-2.0
//! Feedback #31 through the publications of an index: what an earlier scan
//! published under another name leaves when the exclusion is applied, and what
//! a scan publishes while the folder is renamed.
use super::*;
use crate::current::indexing::{Step, observing_steps, with_file_values};
use airk_core::{
    identity::Incarnation,
    index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, SourceRootId},
    service::ProjectRegistration,
    source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourceRoot},
};
use airk_ingest::file_checks::{NativeValues, Observation, ValueSource};
use std::{cell::RefCell, fs, fs::File, rc::Rc};

const OPERATION: Incarnation = Incarnation::from_bytes([71; 16]);

struct Fixture {
    _owner: tempfile::TempDir,
    root: PathBuf,
    kernel: Kernel,
}

impl Fixture {
    fn new(files: &[&str]) -> Result<Self> {
        let owner = tempfile::tempdir()?;
        let base = owner.path().canonicalize()?;
        let (root, data) = (base.join("source"), base.join("data"));
        fs::create_dir(&data)?;
        for name in files {
            let path = root.join(name);
            fs::create_dir_all(path.parent().context("a file has a folder")?)?;
            fs::write(path, format!("{name}\n"))?;
        }
        let kernel = Kernel::open_service_collection(&root, Some(data), "renamed")?;
        kernel.configure_vectors(false)?;
        Ok(Self {
            _owner: owner,
            root,
            kernel,
        })
    }

    /// Only `path` is excluded.
    fn policy(&self, path: &str) -> Result<SourcePolicy> {
        let text = |path: &Path| path.to_str().map(str::to_owned).context("UTF-8 fixture");
        let owner = ProjectRegistration::new(
            text(self.kernel.root())?,
            text(self.kernel.data_dir())?,
            self.kernel.collection().into(),
        )?;
        let id = SourceRootId::from_identity(Incarnation::from_bytes([12; 16]));
        let policy = SourcePolicy {
            schema: POLICY_SCHEMA.into(),
            index_id: IndexId::from_identity(Incarnation::from_bytes([11; 16])),
            owner_binding: owner.binding,
            namespace: "collections-1.4".into(),
            collection: self.kernel.collection().into(),
            epoch: CatalogRevision::INITIAL,
            roots: vec![SourceRoot {
                id,
                canonical_path: owner.root,
                aliases: vec![],
                owner: true,
            }],
            positive_includes: None,
            denies: vec![DenyRule {
                source_root_id: id,
                kind: PathScope::Subtree,
                path: path.into(),
                rule_id: DenyId::from_identity(Incarnation::from_bytes([13; 16])),
                reason: DenyReason::Trim,
                created_epoch: CatalogRevision::INITIAL,
                size: None,
            }],
            generated_files: None,
        };
        policy.validate()?;
        Ok(policy)
    }

    /// What the one exclusion remembers if its folder lies at `path` now.
    fn remembered(&self, policy: &SourcePolicy, path: &str) -> Result<RememberedFolders> {
        let of = |path: &Path| FolderIdentity::of(path)?.context("a fixture folder has identity");
        let saved = entry(
            policy.denies[0].rule_id,
            &of(&self.root)?,
            &of(&self.root.join(path))?,
        );
        Ok(known(Some(policy), &[saved]))
    }

    fn rename(&self, from: &str, to: &str) -> Result<()> {
        Ok(fs::rename(self.root.join(from), self.root.join(to))?)
    }
}

fn listed(kernel: &Kernel) -> Result<Vec<String>> {
    Ok(kernel.list_files("", 100, 65_536)?.paths)
}

/// The folder was reviewed at `secret` and renamed before a last scan without
/// the exclusion. `gone` was published too, and is not there any more.
#[test]
fn applying_an_exclusion_removes_what_was_published_under_another_name() -> Result<()> {
    for follows in [true, false] {
        let fixture = Fixture::new(&["gone/a.md", "open/a.md", "root.md", "secret/deep/a.md"])?;
        let policy = fixture.policy("secret")?;
        let remembered = fixture.remembered(&policy, "secret")?;
        fixture.rename("secret", "vault")?;
        fixture.kernel.index()?;
        let everything = ["gone/a.md", "open/a.md", "root.md", "vault/deep/a.md"];
        assert_eq!(listed(&fixture.kernel)?, everything);
        fs::remove_dir_all(fixture.root.join("gone"))?;

        let bound = fixture
            .kernel
            .with_expected_source_policy(Some(policy.clone()))?;
        if follows {
            bound.set_remembered_folders(remembered);
        }
        bound.apply_source_policy(&policy, OPERATION)?;
        let kept: &[&str] = if follows {
            &["open/a.md", "root.md"]
        } else {
            // Without the list the path alone decides, and nothing is there.
            &everything
        };
        assert_eq!(listed(&bound)?, kept);
        // The same request again says the same.
        bound.apply_source_policy(&policy, OPERATION)?;
        assert_eq!(listed(&bound)?, kept);
    }
    Ok(())
}

/// A source folder that is away tells nothing about its folders. The files stay
/// published and closed until the same request finds it again.
#[test]
fn applying_an_exclusion_waits_for_a_source_folder_that_is_away() -> Result<()> {
    let fixture = Fixture::new(&["open/a.md", "secret/a.md"])?;
    let policy = fixture.policy("secret")?;
    let remembered = fixture.remembered(&policy, "secret")?;
    fixture.kernel.index()?;
    let bound = fixture
        .kernel
        .with_expected_source_policy(Some(policy.clone()))?;
    bound.set_remembered_folders(remembered);

    let away = fixture.root.with_file_name("away");
    fs::rename(&fixture.root, &away)?;
    assert!(bound.apply_source_policy(&policy, OPERATION).is_err());
    assert!(listed(&bound).is_err(), "reads opened again");
    fs::rename(&away, &fixture.root)?;
    fixture.rename("secret", "vault")?;
    bound.apply_source_policy(&policy, OPERATION)?;
    assert_eq!(listed(&bound)?, ["open/a.md"]);
    Ok(())
}

/// The values of the running system. Before the tenth file is read, the folder
/// is renamed.
struct Renames {
    native: NativeValues,
    files: usize,
    rename: Option<Box<dyn FnOnce() -> Result<()>>>,
}

impl ValueSource for Renames {
    fn file(&mut self, file: &File, path: &Path) -> Observation {
        self.files += 1;
        if self.files == 10
            && let Some(rename) = self.rename.take()
        {
            rename().expect("the fixture folder can be renamed");
        }
        self.native.file(file, path)
    }
    fn now_unix_ns(&mut self) -> i64 {
        self.native.now_unix_ns()
    }
    fn elapsed_ns(&mut self) -> i64 {
        self.native.elapsed_ns()
    }
}

/// Forty changed files: the first 32 are published while the scan still runs.
/// The folder is renamed meanwhile, to a name that the scan passes early or late.
#[test]
fn no_batch_of_a_scan_publishes_a_folder_that_is_renamed_meanwhile() -> Result<()> {
    let names: Vec<String> = (0..40).map(|file| format!("m/{file:02}.md")).collect();
    let mut files: Vec<_> = names.iter().map(String::as_str).collect();
    files.push("secret/a.md");
    for (name, follows) in [("a", true), ("z", true), ("z", false)] {
        let fixture = Fixture::new(&files)?;
        let policy = fixture.policy("secret")?;
        let bound = fixture
            .kernel
            .with_expected_source_policy(Some(policy.clone()))?;
        if follows {
            bound.set_remembered_folders(fixture.remembered(&policy, "secret")?);
        }
        bound.apply_source_policy(&policy, OPERATION)?;
        bound.index()?;
        assert_eq!(listed(&bound)?, names);
        for changed in &names {
            fs::write(fixture.root.join(changed), format!("{changed} again\n"))?;
        }

        let publication = || -> Result<_> {
            let scope = bound.current_scope()?.context("no publication")?;
            bound.store.current_read(&scope)?.token()
        };
        let before = publication()?;
        let (from, to) = (fixture.root.join("secret"), fixture.root.join(name));
        let values = Rc::new(RefCell::new(Renames {
            native: NativeValues::default(),
            files: 0,
            rename: Some(Box::new(move || Ok(fs::rename(from, to)?))),
        }));
        let stopped = observing_steps(
            |step| match step {
                Step::Scanned => Err(anyhow::anyhow!("stopped after the scan")),
                _ => Ok(()),
            },
            || with_file_values(values, || bound.index_service_sources()),
        );
        assert!(stopped.is_err());
        assert_ne!(publication()?, before, "a batch was published");
        assert!(fixture.root.join(name).is_dir(), "nothing was renamed");
        assert_eq!(listed(&bound)?, names);

        bound.index_service_sources()?;
        let new_name = format!("{name}/a.md");
        assert_eq!(listed(&bound)?.contains(&new_name), !follows);
    }
    Ok(())
}
