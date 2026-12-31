// SPDX-License-Identifier: Apache-2.0
//! Every test owns a private profile folder. `Profile` fails in a test build
//! when a path would leave that folder.
use super::{
    PersonalSkills, Profile,
    transaction::{HOOK, Moment},
    tree::digest,
};

mod interruption;
mod safeguards;

use crate::test_support::PrivateTempDir;
use airk_core::{
    personal_skills::{
        SkillAction::{self, Install, Remove, Update},
        SkillApply, SkillClient, SkillCompare, SkillFact, SkillFileState, SkillFolder,
        SkillFolderSource, SkillOperation, SkillOutcome, SkillPlan, SkillPrecedence, SkillReason,
        SkillRefusal, SkillResult, SkillReview, SkillSelection, SkillState,
    },
    skill_catalog::{Skill, SkillCatalog, SkillFile, SkillRequirements, catalog},
};
use std::{
    cell::Cell,
    collections::BTreeMap,
    fs, io,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    rc::Rc,
};

const NOW: u64 = 1_800_000_000_000;

/// Three skills whose texts contain the release, so that each release has
/// other files. `gamma` is not recommended, and `retired` left with 1.10.0.
fn release(version: &'static str) -> SkillCatalog {
    let skill = |name: &str, recommended| Skill {
        name: name.into(),
        title: name.into(),
        group: "Test".into(),
        recommended,
        summary: String::new(),
        description: String::new(),
        example: String::new(),
        requirements: SkillRequirements {
            inputs: vec![],
            tools: vec![],
        },
        files: [
            ("SKILL.md", format!("{name} of {version}\n")),
            ("agents/openai.yaml", format!("name: {name}\n")),
        ]
        .into_iter()
        .map(|(path, text)| SkillFile {
            path: path.into(),
            bytes: text.len(),
            sha256: digest(text.as_bytes()),
            text,
        })
        .collect(),
        guide: String::new(),
    };
    let mut skills = vec![
        skill("airk-alpha", true),
        skill("airk-beta", true),
        skill("airk-gamma", false),
    ];
    if version == "1.9.0" {
        skills.push(skill("airk-retired", true));
    }
    SkillCatalog {
        release: version,
        skills,
    }
}

struct Account {
    _root: PrivateTempDir,
    home: PathBuf,
    state: PathBuf,
    profile: Profile,
    catalog: SkillCatalog,
}

impl Account {
    fn new() -> Self {
        let root = PrivateTempDir::new().unwrap();
        let home = root.path().join("home");
        let state = root.path().join("state");
        fs::create_dir(&home).unwrap();
        crate::endpoint::prepare_root(&state).unwrap();
        Self {
            profile: Profile::private(home.clone()),
            home,
            state,
            catalog: release("1.10.0"),
            _root: root,
        }
    }

    fn with(mut self, version: &'static str) -> Self {
        self.catalog = release(version);
        self
    }

    fn skills(&self) -> PersonalSkills<'_> {
        PersonalSkills {
            profile: self.profile.clone(),
            state: self.state.clone(),
            catalog: &self.catalog,
        }
    }

    /// Codex's own folder, which is also the shared one.
    fn folder(&self) -> PathBuf {
        self.home.join(".agents").join("skills")
    }

    fn review(&self, operation: &SkillOperation) -> SkillReview {
        self.skills().preview(operation, NOW).unwrap()
    }

    fn apply(&self, request: &SkillApply) -> Result<SkillResult, SkillRefusal> {
        self.skills().apply(request, &|| NOW + 1, &|| true)
    }

    /// Review and apply, as a user does.
    fn run(&self, action: SkillAction, selection: SkillSelection) -> SkillResult {
        self.apply(&self.approved(&operation(action, selection)))
            .unwrap()
    }

    fn approved(&self, operation: &SkillOperation) -> SkillApply {
        let review = self.review(operation);
        SkillApply::new(operation.clone(), review.request_id, review.confirm)
    }

    fn states(&self) -> Vec<(String, SkillState, bool)> {
        self.skills()
            .inventory(codex())
            .unwrap()
            .skills
            .into_iter()
            .map(|row| (row.name, row.state, row.managed))
            .collect()
    }

    fn state_of(&self, name: &str) -> (SkillState, Option<SkillReason>, bool) {
        let inventory = self.skills().inventory(codex()).unwrap();
        let row = inventory.skills.iter().find(|row| row.name == name);
        let row = row.unwrap_or_else(|| panic!("{name} is not listed"));
        (row.state, row.reason, row.managed)
    }

    fn write(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.folder().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    /// No staging folder remains, and nothing runs.
    fn assert_settled(&self) {
        assert_eq!(self.stages(), Vec::<PathBuf>::new());
        let inventory = self.skills().inventory(codex()).unwrap();
        assert!(!inventory.running);
        assert_eq!(inventory.left_behind, Vec::<String>::new());
    }

    /// The staging folders beside the skills folder and above it.
    fn stages(&self) -> Vec<PathBuf> {
        [self.home.clone(), self.home.join(".agents")]
            .iter()
            .filter_map(|folder| fs::read_dir(folder).ok())
            .flatten()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                let name = path.file_name().unwrap().to_str().unwrap();
                name.starts_with(".airk-skills-")
            })
            .collect()
    }

    fn stage(&self) -> PathBuf {
        let stages = self.stages();
        assert_eq!(stages.len(), 1);
        stages.into_iter().next().unwrap()
    }

    fn text(&self, skill: &str) -> Option<String> {
        fs::read_to_string(self.folder().join(skill).join("SKILL.md")).ok()
    }
}

const fn codex() -> SkillFolder {
    SkillFolder {
        client: SkillClient::Codex,
        shared: false,
    }
}

fn operation(action: SkillAction, selection: SkillSelection) -> SkillOperation {
    SkillOperation {
        client: SkillClient::Codex,
        shared: false,
        action,
        selection,
    }
}

fn names(names: &[&str]) -> SkillSelection {
    SkillSelection::Names {
        names: names.iter().map(|name| (*name).into()).collect(),
    }
}

fn outcomes(result: &SkillResult) -> Vec<(&str, SkillOutcome)> {
    let rows = result.results.iter();
    rows.map(|row| (row.skill.name.as_str(), row.outcome))
        .collect()
}

/// Every path below `root`, with the bytes of each file. Links are not
/// followed.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                folders.push(entry.path());
            }
            let bytes = kind.is_file().then(|| fs::read(entry.path()).unwrap());
            found.insert(entry.path(), bytes);
        }
    }
    found
}

/// Runs `act` when the operation reaches `moment` for the `nth` time.
fn at(moment: Moment, nth: usize, act: impl FnOnce() + 'static) -> Rc<Cell<bool>> {
    hooked(moment, nth, || {
        act();
        Ok(())
    })
}

/// The operating system reports an error at this moment.
fn fault_at(moment: Moment, nth: usize) -> Rc<Cell<bool>> {
    hooked(moment, nth, || Err(io::Error::other("injected fault")))
}

fn hooked(
    moment: Moment,
    nth: usize,
    act: impl FnOnce() -> io::Result<()> + 'static,
) -> Rc<Cell<bool>> {
    let ran = Rc::new(Cell::new(false));
    let (mut act, mut seen, done) = (Some(act), 0, ran.clone());
    HOOK.with_borrow_mut(|hook| {
        *hook = Some(Box::new(move |now| {
            if now != moment {
                return Ok(());
            }
            seen += 1;
            if seen == nth
                && let Some(act) = act.take()
            {
                done.set(true);
                return act();
            }
            Ok(())
        }));
    });
    ran
}

fn no_hook() {
    HOOK.with_borrow_mut(|hook| *hook = None);
}

/// Ends the operation as a killed program would: nothing after the moment
/// runs, and the lock is released. Whether the moment was reached.
fn killed_at(moment: Moment, nth: usize, account: &Account, request: &SkillApply) -> bool {
    let reached = at(moment, nth, || {
        std::panic::resume_unwind(Box::new("killed"))
    });
    let ended = catch_unwind(AssertUnwindSafe(|| account.apply(request)));
    no_hook();
    assert_eq!(ended.is_err(), reached.get());
    reached.get()
}

/// The only staging folder in `folder`, for a hook.
fn stage_in(folder: &Path) -> PathBuf {
    fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            let name = path.file_name().unwrap().to_str().unwrap();
            name.starts_with(".airk-skills-")
        })
        .unwrap()
}

fn link(target: &Path, at: &Path) {
    #[cfg(windows)]
    {
        let status = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(at)
            .arg(target)
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, at).unwrap();
}

#[test]
fn a_test_build_cannot_open_the_real_profile() {
    assert_eq!(
        Profile::of_account().unwrap_err().code,
        "skill_folder_unavailable"
    );
    let outside = Profile::private(std::env::temp_dir().join("airk-a"))
        .with_claude_config_dir(std::env::temp_dir().join("airk-b"));
    let panicked = catch_unwind(|| outside.folder(SkillClient::Claude, false).is_ok());
    assert!(panicked.is_err());
}

#[test]
fn installs_all_recommended_or_one_and_repeats_without_a_write() {
    for (selection, expected) in [
        (
            SkillSelection::All {},
            &["airk-alpha", "airk-beta", "airk-gamma"][..],
        ),
        (SkillSelection::Recommended {}, &["airk-alpha", "airk-beta"]),
        (names(&["airk-gamma"]), &["airk-gamma"]),
    ] {
        let account = Account::new();
        let before = snapshot(account.home.parent().unwrap());
        let operation = operation(Install, selection);
        let request = account.approved(&operation);
        let review = account.review(&operation);
        assert_eq!(
            snapshot(account.home.parent().unwrap()),
            before,
            "a review writes nothing"
        );
        assert_eq!(review.request_id.len(), 84);
        assert_eq!(review.counts.install, expected.len());
        assert!(!review.destination.exists);

        let result = account.apply(&request).unwrap();
        assert!(result.complete);
        assert_eq!(result.counts.installed, expected.len());
        assert_eq!(result.checks.files, SkillFact::Verified);
        assert_eq!(result.checks.client_discovery, SkillFact::NotObserved);
        assert_eq!(result.checks.verified_read, SkillFact::NotObserved);
        let installed: BTreeMap<_, _> = expected
            .iter()
            .flat_map(|name| &account.catalog.skill(name).unwrap().files)
            .zip(expected.iter().flat_map(|name| [name, name]))
            .map(|(file, name)| {
                let path = account.folder().join(name).join(&file.path);
                (path, file.text.as_bytes().to_vec())
            })
            .collect();
        let found: BTreeMap<_, _> = snapshot(&account.home)
            .into_iter()
            .filter_map(|(path, bytes)| Some((path, bytes?)))
            .collect();
        assert_eq!(found, installed);
        account.assert_settled();

        // The same request again, as after a lost answer, and much later.
        let before = snapshot(account.home.parent().unwrap());
        let again = account
            .skills()
            .apply(&request, &|| NOW + 86_400_000, &|| {
                panic!("nothing to permit")
            })
            .unwrap();
        assert!(again.complete);
        assert_eq!(again.counts.unchanged, expected.len());
        assert_eq!(snapshot(account.home.parent().unwrap()), before);
    }
}

#[test]
fn a_copy_that_never_started_has_no_state_folder_yet() {
    let account = Account::new();
    fs::remove_dir(&account.state).unwrap();
    let request = account.approved(&operation(Install, SkillSelection::All {}));
    assert!(!account.state.exists());
    assert!(account.apply(&request).unwrap().complete);
    assert!(account.state_of("airk-alpha").2);
}

#[test]
fn a_changed_copy_is_never_updated_or_removed() {
    for change in ["edit", "add", "delete", "folder"] {
        let mut account = Account::new().with("1.9.0");
        account.run(Install, names(&["airk-alpha", "airk-beta"]));
        let alpha = account.folder().join("airk-alpha");
        let expected = match change {
            "edit" => {
                fs::write(alpha.join("SKILL.md"), "mine\n").unwrap();
                ("SKILL.md", SkillFileState::Changed)
            }
            "add" => {
                fs::write(alpha.join("notes.md"), "mine\n").unwrap();
                ("notes.md", SkillFileState::Extra)
            }
            "delete" => {
                fs::remove_file(alpha.join("SKILL.md")).unwrap();
                ("SKILL.md", SkillFileState::Missing)
            }
            _ => {
                fs::create_dir(alpha.join("empty")).unwrap();
                ("empty", SkillFileState::Extra)
            }
        };
        let changed = snapshot(&alpha);
        account = account.with("1.10.0");
        for action in [Install, Update, Remove] {
            let selected = operation(action, names(&["airk-alpha", "airk-beta"]));
            let review = account.review(&selected);
            let row = &review.changes[0];
            assert_eq!(row.plan, SkillPlan::Kept, "{change} {action:?}");
            assert_eq!(row.skill.state, SkillState::Modified);
            assert!(!row.skill.managed);
            assert_eq!(row.skill.installed_release.as_deref(), Some("1.9.0"));
            let files: Vec<_> = row
                .skill
                .files
                .iter()
                .map(|f| (&*f.path, f.state))
                .collect();
            assert_eq!(files, [expected]);
            let result = account.apply(&account.approved(&selected)).unwrap();
            assert_eq!(result.results[0].outcome, SkillOutcome::Kept);
            assert!(!result.complete);
            assert_eq!(result.checks.files, SkillFact::NeedsReview);
            assert_eq!(snapshot(&alpha), changed, "{change} {action:?}");
        }
        assert_eq!(account.state_of("airk-beta").0, SkillState::Missing);
        account.assert_settled();
    }
}

#[test]
fn a_name_that_airk_did_not_install_is_left_alone() {
    let account = Account::new();
    account.write("airk-alpha/SKILL.md", "someone else's\n");
    account.write("airk-beta", "a file\n");
    // Equal to the release, and still not AIRK's.
    let gamma = account.catalog.skill("airk-gamma").unwrap();
    for file in &gamma.files {
        account.write(&format!("airk-gamma/{}", file.path), &file.text);
    }
    let before = snapshot(&account.home);
    assert_eq!(
        account.state_of("airk-alpha"),
        (SkillState::Conflicting, Some(SkillReason::NoReceipt), false)
    );
    assert_eq!(
        account.state_of("airk-beta"),
        (
            SkillState::Conflicting,
            Some(SkillReason::NotAFolder),
            false
        )
    );
    assert_eq!(
        account.state_of("airk-gamma"),
        (SkillState::Current, None, false)
    );
    let three = names(&["airk-alpha", "airk-beta", "airk-gamma"]);
    let installed = account.run(Install, three.clone());
    assert_eq!(
        outcomes(&installed),
        [
            ("airk-alpha", SkillOutcome::Kept),
            ("airk-beta", SkillOutcome::Kept),
            ("airk-gamma", SkillOutcome::Unchanged)
        ]
    );
    let removed = account.run(Remove, three);
    assert_eq!(removed.counts.kept, 3);
    assert_eq!(account.run(Remove, SkillSelection::All {}).results.len(), 0);
    assert_eq!(snapshot(&account.home), before);
}

#[test]
fn a_restored_or_replaced_folder_is_no_longer_airks() {
    let account = Account::new();
    account.run(Install, SkillSelection::All {});
    // The same bytes in a new folder object, as a restored backup has.
    let alpha = account.folder().join("airk-alpha");
    let files = snapshot(&alpha);
    fs::rename(&alpha, account.home.join("moved")).unwrap();
    for (path, bytes) in &files {
        if let Some(bytes) = bytes {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
    }
    assert_eq!(
        account.state_of("airk-alpha"),
        (SkillState::Current, None, false)
    );
    let result = account.run(Remove, SkillSelection::All {});
    assert_eq!(result.counts.removed, 2);
    assert_eq!(result.counts.kept, 1);
    assert_eq!(snapshot(&alpha), files);
}

#[test]
fn links_are_never_followed() {
    // In place of one skill.
    let account = Account::new();
    let elsewhere = account.home.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::write(elsewhere.join("SKILL.md"), "mine\n").unwrap();
    fs::create_dir_all(account.folder()).unwrap();
    link(&elsewhere, &account.folder().join("airk-alpha"));
    assert_eq!(
        account.state_of("airk-alpha"),
        (SkillState::Unsupported, Some(SkillReason::Linked), false)
    );
    let result = account.run(Install, SkillSelection::All {});
    assert_eq!(result.results[0].outcome, SkillOutcome::Kept);
    assert_eq!(result.counts.installed, 2);
    let compared = account
        .skills()
        .compare(&SkillCompare {
            client: SkillClient::Codex,
            shared: false,
            name: "airk-alpha".into(),
        })
        .unwrap();
    assert!(compared.files.iter().all(|file| file.local_text.is_none()));

    // Inside AIRK's own copy.
    let beta = account.folder().join("airk-beta");
    fs::remove_file(beta.join("agents").join("openai.yaml")).unwrap();
    fs::remove_dir(beta.join("agents")).unwrap();
    link(&elsewhere, &beta.join("agents"));
    assert_eq!(account.state_of("airk-beta").0, SkillState::Modified);
    let kept = account.run(Remove, SkillSelection::All {});
    assert_eq!(kept.counts.removed, 1);
    assert!(fs::symlink_metadata(beta.join("agents")).is_ok());
    assert_eq!(snapshot(&elsewhere).len(), 1);

    // On the way to the folder.
    for linked in [&[".agents"][..], &[".agents", "skills"]] {
        let account = Account::new();
        let elsewhere = account.home.join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        let at = linked.iter().fold(account.home.clone(), |at, n| at.join(n));
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        link(&elsewhere, &at);
        let install = operation(Install, SkillSelection::All {});
        for refusal in [
            account.skills().preview(&install, NOW).unwrap_err(),
            account.skills().inventory(codex()).unwrap_err(),
        ] {
            assert_eq!(refusal.code, "skill_folder_redirected", "{linked:?}");
        }
        assert_eq!(snapshot(&elsewhere).len(), 0);
    }
}

#[test]
fn a_folder_that_becomes_a_link_after_the_review_is_refused() {
    let account = Account::new();
    fs::create_dir_all(account.folder()).unwrap();
    let request = account.approved(&operation(Install, SkillSelection::All {}));
    let elsewhere = account.home.join("elsewhere");
    fs::rename(account.folder(), &elsewhere).unwrap();
    link(&elsewhere, &account.folder());
    assert_eq!(
        account.apply(&request).unwrap_err().code,
        "skill_folder_redirected"
    );
    assert_eq!(snapshot(&elsewhere).len(), 0);
}

#[test]
fn an_aliased_file_makes_a_copy_customized() {
    let account = Account::new();
    account.run(Install, SkillSelection::All {});
    let file = account.folder().join("airk-alpha").join("SKILL.md");
    fs::hard_link(&file, account.home.join("alias")).unwrap();
    assert_eq!(account.state_of("airk-alpha").0, SkillState::Modified);
    let result = account.run(Remove, names(&["airk-alpha"]));
    assert_eq!(result.counts.kept, 1);
    assert!(file.exists());
}

#[test]
fn an_apply_needs_the_review_of_exactly_this_change() {
    let account = Account::new().with("1.9.0");
    account.run(Install, names(&["airk-alpha", "airk-beta"]));
    let update = operation(Update, SkillSelection::All {});
    let remove = operation(Remove, SkillSelection::All {});
    let account = account.with("1.10.0");
    let code = |request: &SkillApply, now| {
        let before = snapshot(account.home.parent().unwrap());
        let refusal = account
            .skills()
            .apply(request, &|| now, &|| true)
            .unwrap_err();
        assert_eq!(snapshot(account.home.parent().unwrap()), before);
        refusal.code
    };
    let good = account.approved(&update);
    let with_id = |id: &str| SkillApply {
        request_id: id.into(),
        ..good.clone()
    };
    for id in [
        "",
        "skl_",
        "req_0123",
        &good.request_id.replace("skl_", "req_"),
        &good.request_id.to_uppercase(),
        &format!("{}0", good.request_id),
    ] {
        assert_eq!(code(&with_id(id), NOW), "invalid_request_id", "{id}");
    }
    assert_eq!(code(&good, NOW + 3_600_000), "review_expired");
    // A later expiry is another review.
    let later = format!("skl_{:016x}{}", NOW + 7_200_000, &good.request_id[20..]);
    assert_eq!(code(&with_id(&later), NOW), "review_changed");
    // Another action, selection, client or folder.
    let other = |operation| SkillApply::new(operation, good.request_id.clone(), None);
    for operation in [
        operation(Update, names(&["airk-alpha", "airk-beta"])),
        operation(Install, SkillSelection::All {}),
        SkillOperation {
            client: SkillClient::Vscode,
            shared: true,
            ..update.clone()
        },
    ] {
        assert_eq!(code(&other(operation), NOW), "review_changed");
    }
    assert_eq!(
        code(
            &SkillApply {
                confirm: Some("codex".into()),
                ..good.clone()
            },
            NOW
        ),
        "confirmation_mismatch"
    );
    let removal = account.approved(&remove);
    assert_eq!(removal.confirm.as_deref(), Some("codex"));
    for confirm in [None, Some("claude".into()), Some("Codex".into())] {
        assert_eq!(
            code(
                &SkillApply {
                    confirm,
                    ..removal.clone()
                },
                NOW
            ),
            "confirmation_mismatch"
        );
    }
    // Anything that the review showed.
    fs::write(account.folder().join("airk-beta/SKILL.md"), "mine\n").unwrap();
    assert_eq!(code(&good, NOW), "review_changed");
    assert_eq!(code(&removal, NOW), "review_changed");
}

#[test]
fn a_new_release_needs_a_new_review() {
    let account = Account::new();
    let request = account.approved(&operation(Install, SkillSelection::All {}));
    let mut account = account.with("1.10.1");
    assert_eq!(account.apply(&request).unwrap_err().code, "review_changed");
    // The same number with other files, as two builds of one release have.
    account.catalog.release = "1.10.0";
    assert_eq!(account.apply(&request).unwrap_err().code, "review_changed");
    assert!(!account.folder().exists());
}

#[test]
fn selections_are_exact() {
    let account = Account::new();
    let code = |action, selection| {
        let operation = operation(action, selection);
        account.skills().preview(&operation, NOW).unwrap_err().code
    };
    for action in [Install, Update, Remove] {
        for invalid in ["../airk-alpha", "AIRK-alpha", "airk-alpha/..", "C:", ""] {
            assert_eq!(code(action, names(&[invalid])), "skill_name_invalid");
        }
        assert_eq!(code(action, names(&["airk-delta"])), "skill_name_unknown");
        assert_eq!(code(action, names(&[])), "skill_selection_invalid");
        assert_eq!(
            code(action, names(&["airk-alpha", "airk-alpha"])),
            "skill_selection_invalid"
        );
    }
    // An update or a removal of everything never adds a skill.
    account.run(Install, names(&["airk-beta"]));
    let account = account.with("1.10.1");
    let updated = account.run(Update, SkillSelection::All {});
    assert_eq!(outcomes(&updated), [("airk-beta", SkillOutcome::Updated)]);
    assert_eq!(account.state_of("airk-alpha").0, SkillState::Missing);
    // A named skill that is not there is reported.
    let missing = account.run(Update, names(&["airk-alpha"]));
    assert_eq!(missing.counts.kept, 1);
    assert!(!missing.complete);
    // `all` leaves out a folder that the user deleted.
    fs::remove_dir_all(account.folder().join("airk-beta")).unwrap();
    assert_eq!(account.run(Update, SkillSelection::All {}).results.len(), 0);
}

#[test]
fn update_and_remove_change_only_airks_unchanged_copies() {
    let account = Account::new().with("1.9.0");
    account.run(Install, SkillSelection::All {});
    account.write("mine/SKILL.md", "mine\n");
    let account = account.with("1.10.0");
    assert_eq!(
        account.states(),
        [
            ("airk-alpha".into(), SkillState::Older, true),
            ("airk-beta".into(), SkillState::Older, true),
            ("airk-gamma".into(), SkillState::Older, true),
            ("airk-retired".into(), SkillState::Unsupported, true),
        ]
    );
    let updated = account.run(Update, SkillSelection::All {});
    assert_eq!(updated.counts.updated, 3);
    assert_eq!(updated.counts.kept, 1);
    let retired = &updated.results[3].skill;
    assert_eq!(retired.reason, Some(SkillReason::NotInRelease));
    let text = fs::read_to_string(account.folder().join("airk-alpha/SKILL.md")).unwrap();
    assert_eq!(text, "airk-alpha of 1.10.0\n");
    account.assert_settled();

    // After a rollback the copy is newer than the program. 1.9 is before 1.10.
    let account = account.with("1.9.0");
    assert_eq!(
        account.state_of("airk-alpha"),
        (
            SkillState::Unsupported,
            Some(SkillReason::NewerRelease),
            true
        )
    );
    assert_eq!(account.run(Update, names(&["airk-alpha"])).counts.kept, 1);

    let account = account.with("1.10.0");
    let removed = account.run(Remove, SkillSelection::All {});
    assert_eq!(removed.counts.removed, 4);
    assert!(removed.complete);
    account.assert_settled();
    let left: Vec<_> = snapshot(&account.folder()).into_keys().collect();
    assert_eq!(
        left,
        [
            account.folder().join("mine"),
            account.folder().join("mine").join("SKILL.md")
        ]
    );
    assert!(
        account
            .states()
            .iter()
            .all(|row| row.1 == SkillState::Missing)
    );
}

#[test]
fn reviews_of_other_names_in_one_folder_can_both_be_saved() {
    // Admin's review for all clients shows the missing and the older skills of
    // one folder together, and saves one after the other.
    for update_first in [false, true] {
        let account = Account::new().with("1.9.0");
        account.run(Install, names(&["airk-alpha"]));
        let account = account.with("1.10.0");
        let install = account.approved(&operation(Install, names(&["airk-beta", "airk-gamma"])));
        let update = account.approved(&operation(Update, names(&["airk-alpha"])));
        let (first, second) = if update_first {
            (&update, &install)
        } else {
            (&install, &update)
        };
        assert!(account.apply(first).unwrap().complete);
        assert!(account.apply(second).unwrap().complete);
        assert_eq!(
            account.states(),
            ["airk-alpha", "airk-beta", "airk-gamma"].map(|name| (
                name.into(),
                SkillState::Current,
                true
            ))
        );
        account.assert_settled();
    }
}

/// The account before an operation, with a folder of the user's.
fn before(action: SkillAction) -> Account {
    let account = Account::new().with("1.9.0");
    account.write("mine/SKILL.md", "mine\n");
    if action != Install {
        account.run(Install, names(&["airk-alpha", "airk-beta"]));
    }
    account.with("1.10.0")
}

#[test]
fn a_change_between_approval_and_write_stops_the_operation() {
    // While another writer had the lock.
    for action in [Install, Update, Remove] {
        let account = before(action);
        let request = account.approved(&operation(action, names(&["airk-alpha"])));
        let folder = account.folder().join("airk-alpha");
        at(Moment::Locked, 1, move || {
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("SKILL.md"), "mine\n").unwrap();
        });
        let refusal = account.apply(&request).unwrap_err();
        no_hook();
        assert_eq!(refusal.code, "review_changed");
        account.assert_settled();
    }
    // Before the first change.
    for action in [Install, Update, Remove] {
        let account = before(action);
        let two = names(&["airk-alpha", "airk-beta"]);
        let request = account.approved(&operation(action, two));
        let file = account.folder().join("airk-alpha").join("SKILL.md");
        let edited = file.clone();
        let ran = at(Moment::BeforeChange, 1, move || {
            fs::create_dir_all(edited.parent().unwrap()).unwrap();
            fs::write(&edited, "mine\n").unwrap();
        });
        let result = account.apply(&request).unwrap();
        no_hook();
        assert!(ran.get());
        assert_eq!(
            outcomes(&result),
            [
                ("airk-alpha", SkillOutcome::Failed),
                ("airk-beta", SkillOutcome::Pending)
            ]
        );
        assert_eq!(
            result.results[0].error.as_ref().unwrap().code,
            "skill_changed"
        );
        assert!(!result.complete);
        assert_eq!(fs::read_to_string(&file).unwrap(), "mine\n");
        account.assert_settled();
    }
    // While the copy is aside: it goes back with the user's change.
    for action in [Update, Remove] {
        let account = before(action);
        let request = account.approved(&operation(action, names(&["airk-alpha"])));
        let agents = account.home.join(".agents");
        let ran = at(Moment::MovedAside, 1, move || {
            let stage = stage_in(&agents);
            fs::write(stage.join("airk-alpha.old/SKILL.md"), "mine\n").unwrap();
        });
        let result = account.apply(&request).unwrap();
        no_hook();
        assert!(ran.get());
        assert_eq!(result.counts.failed, 1);
        let file = account.folder().join("airk-alpha").join("SKILL.md");
        assert_eq!(fs::read_to_string(file).unwrap(), "mine\n");
        assert_eq!(account.state_of("airk-alpha").0, SkillState::Modified);
        account.assert_settled();
    }
}

#[test]
fn a_name_taken_during_the_change_is_not_replaced() {
    // An install loses the race to another program.
    let account = before(Install);
    let request = account.approved(&operation(Install, names(&["airk-alpha"])));
    let taken = account.folder().join("airk-alpha");
    let target = taken.clone();
    at(Moment::ReceiptWritten, 1, move || {
        fs::create_dir(&target).unwrap();
        fs::write(target.join("SKILL.md"), "theirs\n").unwrap();
    });
    let result = account.apply(&request).unwrap();
    no_hook();
    assert_eq!(result.counts.failed, 1);
    assert_eq!(
        fs::read_to_string(taken.join("SKILL.md")).unwrap(),
        "theirs\n"
    );
    assert_eq!(
        account.state_of("airk-alpha"),
        (SkillState::Conflicting, Some(SkillReason::NoReceipt), false)
    );
    account.assert_settled();
}

#[test]
fn an_ended_session_changes_nothing_or_leaves_the_rest_pending() {
    for action in [Install, Update, Remove] {
        let account = before(action);
        let two = operation(action, names(&["airk-alpha", "airk-beta"]));
        let request = account.approved(&two);
        let files = snapshot(&account.home);
        let refusal = account
            .skills()
            .apply(&request, &|| NOW, &|| false)
            .unwrap_err();
        assert_eq!(refusal.code, "skill_access_ended");
        assert_eq!(snapshot(&account.home), files);
        account.assert_settled();

        let permitted = Rc::new(Cell::new(true));
        let session = permitted.clone();
        at(Moment::Changed, 1, move || session.set(false));
        let result = account
            .skills()
            .apply(&request, &|| NOW, &|| permitted.get())
            .unwrap();
        no_hook();
        assert_eq!(result.results[1].outcome, SkillOutcome::Pending);
        assert_eq!(result.results[1].error, None);
        assert_eq!(
            result.counts.installed + result.counts.updated + result.counts.removed,
            1
        );
        assert!(!result.complete);
        account.assert_settled();
    }
    // Not even a new empty folder.
    let account = Account::new();
    let request = account.approved(&operation(Install, SkillSelection::All {}));
    let refusal = account.skills().apply(&request, &|| NOW, &|| false);
    assert_eq!(refusal.unwrap_err().code, "skill_access_ended");
    assert_eq!(snapshot(&account.home).len(), 0);
}

#[test]
fn clients_that_share_a_folder_share_its_receipts() {
    let account = Account::new();
    account.run(Install, names(&["airk-alpha"]));
    let vscode = SkillFolder {
        client: SkillClient::Vscode,
        shared: true,
    };
    let inventory = account.skills().inventory(vscode).unwrap();
    assert_eq!(inventory.skills[0].state, SkillState::Current);
    assert!(inventory.skills[0].managed);
    assert_eq!(
        inventory.destination.readers,
        [
            SkillClient::Codex,
            SkillClient::Vscode,
            SkillClient::Copilot,
            SkillClient::Grok,
            SkillClient::Antigravity
        ]
    );
}

#[test]
fn each_client_has_its_own_folder_and_other_copies_are_shown() {
    let account = Account::new();
    for (client, folder) in [
        (SkillClient::Codex, ".agents/skills"),
        (SkillClient::Claude, ".claude/skills"),
        (SkillClient::Vscode, ".copilot/skills"),
        (SkillClient::Copilot, ".copilot/skills"),
        (SkillClient::Grok, ".grok/skills"),
        (SkillClient::Antigravity, ".gemini/config/skills"),
    ] {
        let asked = SkillFolder {
            client,
            shared: false,
        };
        let destination = account.skills().inventory(asked).unwrap().destination;
        let expected = folder
            .split('/')
            .fold(account.home.clone(), |p, n| p.join(n));
        assert_eq!(destination.path, expected.display().to_string());
        assert_eq!(destination.chosen_by, SkillFolderSource::Default);
        assert!(destination.readers.contains(&client));
        let shared = SkillFolder {
            client,
            shared: true,
        };
        match account.skills().inventory(shared) {
            Ok(inventory) => {
                let path = account.folder().display().to_string();
                assert_eq!(inventory.destination.path, path);
            }
            Err(refusal) => {
                assert_eq!(client, SkillClient::Claude);
                assert_eq!(refusal.code, "skill_shared_unsupported");
            }
        }
    }
    account.run(Install, names(&["airk-alpha"]));
    let other = |client, shared| {
        let folder = SkillFolder { client, shared };
        let rows = account.skills().inventory(folder).unwrap().skills;
        let copies = rows.into_iter().next().unwrap().other_copies;
        copies.into_iter().map(|copy| copy.wins).collect::<Vec<_>>()
    };
    assert_eq!(
        other(SkillClient::Antigravity, false),
        [SkillPrecedence::This]
    );
    assert_eq!(other(SkillClient::Grok, false), [SkillPrecedence::Unknown]);
    assert_eq!(other(SkillClient::Codex, false), []);
    account.write("../../.gemini/config/skills/airk-alpha/SKILL.md", "mine\n");
    assert_eq!(
        other(SkillClient::Antigravity, true),
        [SkillPrecedence::Other]
    );
}

#[test]
fn a_client_variable_moves_only_that_clients_folder() {
    let mut account = Account::new();
    let moved = account.home.join("moved");
    account.profile = account
        .profile
        .with_claude_config_dir(moved.clone())
        .with_copilot_home(moved.clone())
        .with_codex_home(moved.clone());
    let destination = |client| {
        let shared = false;
        let folder = SkillFolder { client, shared };
        account.skills().inventory(folder).unwrap().destination
    };
    let skills = moved.join("skills").display().to_string();
    let claude = destination(SkillClient::Claude);
    assert_eq!(claude.path, skills);
    assert_eq!(claude.chosen_by, SkillFolderSource::ClaudeConfigDir);
    let copilot = destination(SkillClient::Copilot);
    assert_eq!(copilot.path, skills);
    assert_eq!(copilot.chosen_by, SkillFolderSource::CopilotHome);
    assert_eq!(
        destination(SkillClient::Codex).path,
        account.folder().display().to_string()
    );
    assert!(destination(SkillClient::Vscode).path.ends_with("skills"));
    assert_ne!(destination(SkillClient::Vscode).path, skills);

    account.profile = Profile::private(account.home.clone())
        .with_claude_config_dir(account.home.join("..").join("home"));
    let refusal = account
        .skills()
        .inventory(SkillFolder {
            client: SkillClient::Claude,
            shared: false,
        })
        .unwrap_err();
    assert_eq!(refusal.code, "skill_folder_invalid");
}

#[test]
fn a_receipt_that_cannot_be_trusted_proves_nothing() {
    let account = Account::new().with("1.9.0");
    account.run(Install, names(&["airk-alpha"]));
    let receipt = snapshot(&account.state)
        .into_keys()
        .find(|path| path.ends_with("airk-alpha.json"))
        .unwrap();
    let account = account.with("1.10.0");
    let text = fs::read_to_string(&receipt).unwrap();
    for broken in [
        "{".to_owned(),
        text.replace("skill-receipt/1", "skill-receipt/2"),
        text.replace("airk-alpha\"", "airk-beta\""),
        text.replace("SKILL.md", "../SKILL.md"),
        text.replacen("folder\":\"", "folder\":\"x", 1),
    ] {
        assert_ne!(broken, text);
        fs::write(&receipt, &broken).unwrap();
        assert_eq!(
            account.state_of("airk-alpha"),
            (
                SkillState::Conflicting,
                Some(SkillReason::ReceiptUnreadable),
                false
            ),
            "{broken}"
        );
        assert_eq!(account.run(Remove, SkillSelection::All {}).counts.kept, 1);
        assert!(account.folder().join("airk-alpha/SKILL.md").exists());
    }
    fs::write(&receipt, text).unwrap();
    assert_eq!(
        account.run(Update, SkillSelection::All {}).counts.updated,
        1
    );
}

/// The bodies of the four Admin operations, as the page sends them.
#[test]
fn requests_have_one_closed_form_without_a_path() {
    let review =
        r#"{"client":"codex","shared":false,"action":"install","selection":{"kind":"all"}}"#;
    assert_eq!(
        serde_json::from_str::<SkillOperation>(review).unwrap(),
        operation(Install, SkillSelection::All {})
    );
    let apply = r#"{"client":"codex","action":"remove","selection":{"kind":"names","names":["airk-alpha"]},"request_id":"skl_","confirm":"codex"}"#;
    assert_eq!(
        serde_json::from_str::<SkillApply>(apply).unwrap(),
        SkillApply::new(
            operation(Remove, names(&["airk-alpha"])),
            "skl_".into(),
            Some("codex".into())
        )
    );
    for refused in [
        review.replace("}}", r#"},"path":"C:\\x"}"#),
        review.replace(r#""kind":"all""#, r#""kind":"all","path":"x""#),
        review.replace("codex", "gemini"),
        review.replace("install", "restore"),
    ] {
        assert!(
            serde_json::from_str::<SkillOperation>(&refused).is_err(),
            "{refused}"
        );
    }
}

#[test]
fn a_comparison_shows_both_texts_of_a_known_name_only() {
    let account = Account::new();
    account.write("airk-alpha/SKILL.md", "mine\n");
    account.write("airk-alpha/notes.md", "notes\n");
    account.write("secret/SKILL.md", "private\n");
    let compare = |name: &str| {
        account.skills().compare(&SkillCompare {
            client: SkillClient::Codex,
            shared: false,
            name: name.into(),
        })
    };
    let compared = compare("airk-alpha").unwrap();
    assert_eq!(compared.skill.state, SkillState::Conflicting);
    let files: Vec<_> = compared
        .files
        .iter()
        .map(|file| {
            (
                file.path.as_str(),
                file.release_text.as_deref(),
                file.local_text.as_deref(),
                file.state,
            )
        })
        .collect();
    assert_eq!(
        files,
        [
            (
                "SKILL.md",
                Some("airk-alpha of 1.10.0\n"),
                Some("mine\n"),
                Some(SkillFileState::Changed)
            ),
            (
                "agents/openai.yaml",
                Some("name: airk-alpha\n"),
                None,
                Some(SkillFileState::Missing)
            ),
            (
                "notes.md",
                None,
                Some("notes\n"),
                Some(SkillFileState::Extra)
            ),
        ]
    );
    assert_eq!(compare("secret").unwrap_err().code, "skill_name_unknown");
    assert_eq!(compare("../secret").unwrap_err().code, "skill_name_invalid");
}

#[test]
fn the_released_skills_install_as_they_are() {
    let account = Account::new();
    let skills = PersonalSkills::of_release(account.profile.clone(), account.state.clone());
    let operation = operation(Install, SkillSelection::All {});
    let review = skills.preview(&operation, NOW).unwrap();
    let request = SkillApply::new(operation, review.request_id, None);
    let result = skills.apply(&request, &|| NOW, &|| true).unwrap();
    assert!(result.complete);
    assert_eq!(result.counts.installed, catalog().skills.len());
    for skill in &catalog().skills {
        for file in &skill.files {
            let path = account.folder().join(&skill.name).join(&file.path);
            assert_eq!(fs::read(path).unwrap(), file.text.as_bytes());
        }
    }
}
