// SPDX-License-Identifier: Apache-2.0
//! What a person wrote is never deleted, overwritten or hidden, and no answer
//! says something else than the disk.
use super::*;

const ALPHA_OLD: &str = "airk-alpha of 1.9.0\n";
const ALPHA_NEW: &str = "airk-alpha of 1.10.0\n";

fn alpha() -> SkillSelection {
    names(&["airk-alpha"])
}

fn shown(path: &Path) -> String {
    path.display().to_string()
}

impl Account {
    fn left_behind(&self) -> Vec<String> {
        self.skills().inventory(codex()).unwrap().left_behind
    }

    fn agents(&self) -> PathBuf {
        self.home.join(".agents")
    }

    fn state_file(&self, name: &str) -> PathBuf {
        snapshot(&self.state)
            .into_keys()
            .find(|path| path.ends_with(name))
            .unwrap_or_else(|| panic!("{name} is not in the state folder"))
    }
}

// Cleanup.

#[test]
fn an_old_copy_that_changed_is_not_deleted() {
    type Change = fn(&Path);
    let mut changes: Vec<Change> = vec![
        |old| fs::remove_file(old.join("agents/openai.yaml")).unwrap(),
        |old| fs::write(old.join("SKILL.md"), "mine\n").unwrap(),
        |old| fs::write(old.join("notes.md"), "mine\n").unwrap(),
    ];
    if cfg!(windows) {
        changes.push(|old| {
            let mut stream = old.join("agents").into_os_string();
            stream.push(":note");
            fs::write(stream, "mine\n").unwrap();
        });
    }
    for (action, outcome) in [
        (Update, SkillOutcome::Updated),
        (Remove, SkillOutcome::Removed),
    ] {
        for change in &changes {
            let account = before(action);
            let request = account.approved(&operation(action, alpha()));
            let (agents, change) = (account.agents(), *change);
            let files = Rc::new(Cell::new(None));
            let changed = files.clone();
            at(Moment::BeforeCleanup, 1, move || {
                let old = stage_in(&agents).join("airk-alpha.old");
                change(&old);
                changed.set(Some(snapshot(&old)));
            });
            let result = account.apply(&request).unwrap();
            no_hook();
            assert_eq!(outcomes(&result), [("airk-alpha", outcome)]);
            assert!(result.complete);
            assert_eq!(result.checks.files, SkillFact::NeedsReview);
            assert_eq!(result.left_behind, [shown(&account.stage())]);
            let old = account.stage().join("airk-alpha.old");
            assert_eq!(Some(snapshot(&old)), files.take());
        }
    }
}

#[test]
fn a_run_that_cannot_clear_up_leaves_its_folder_listed() {
    for action in [Install, Update, Remove] {
        let account = before(action);
        let request = account.approved(&operation(action, alpha()));
        fault_at(Moment::BeforeCleanup, 1);
        let result = account.apply(&request).unwrap();
        no_hook();
        assert!(result.complete);
        assert_eq!(result.checks.files, SkillFact::NeedsReview);
        assert_eq!(result.left_behind, [shown(&account.stage())]);

        // The folder is gone when the fault comes, so its path says nothing.
        let account = before(action);
        let request = account.approved(&operation(action, alpha()));
        fault_at(Moment::StageCleared, 1);
        let result = account.apply(&request).unwrap();
        no_hook();
        assert_eq!(result.checks.files, SkillFact::Verified);
        assert!(account.state_file("_left.json").exists());
        account.assert_settled();
    }
}

#[test]
fn a_taken_staging_name_is_not_used_and_not_listed() {
    // One earlier staging folder is on the list and stays on it.
    let account = before(Install);
    let request = account.approved(&operation(Install, alpha()));
    assert!(killed_at(Moment::Staged, 1, &account, &request));
    let earlier = shown(&account.stage());
    let request = account.approved(&operation(Install, alpha()));
    let list = account.state.clone();
    let taken = Rc::new(Cell::new(None));
    let stage = taken.clone();
    at(Moment::Listed, 1, move || {
        let list = snapshot(&list)
            .into_keys()
            .find(|path| path.ends_with("_left.json"));
        let list: serde_json::Value =
            serde_json::from_slice(&fs::read(list.unwrap()).unwrap()).unwrap();
        let path = PathBuf::from(list["paths"][1].as_str().unwrap());
        fs::create_dir(&path).unwrap();
        stage.set(Some(path));
    });
    let refusal = account.apply(&request).unwrap_err();
    no_hook();
    assert_eq!(refusal.code, "skill_write_failed");
    let taken = taken.take().unwrap();
    assert!(taken.exists());
    assert_eq!(account.left_behind(), [earlier]);
    let list = fs::read_to_string(account.state_file("_left.json")).unwrap();
    assert!(!list.contains(taken.file_name().unwrap().to_str().unwrap()));
    assert!(account.run(Install, alpha()).complete);
    assert!(taken.exists());
}

#[test]
fn a_skill_that_was_not_attempted_is_not_cleared() {
    for action in [Update, Remove] {
        let account = before(action);
        let two = names(&["airk-alpha", "airk-beta"]);
        let request = account.approved(&operation(action, two));
        let (agents, live) = (account.agents(), account.folder().join("airk-beta"));
        // A person moves the unchanged folder there.
        let ran = at(Moment::BeforeCleanup, 1, move || {
            fs::rename(live, stage_in(&agents).join("airk-beta.old")).unwrap();
        });
        // End the session when the first copy changes, regardless of how many
        // preparation checks ran before it.
        let permitted = || account.text("airk-alpha").as_deref() == Some(ALPHA_OLD);
        let result = account
            .skills()
            .apply(&request, &|| NOW, &permitted)
            .unwrap();
        no_hook();
        assert!(ran.get());
        assert_eq!(result.results[1].outcome, SkillOutcome::Pending);
        assert_eq!(result.left_behind, [shown(&account.stage())]);
        let old = account.stage().join("airk-beta.old");
        let text = fs::read_to_string(old.join("SKILL.md")).unwrap();
        assert_eq!(text, "airk-beta of 1.9.0\n");
        assert!(old.join("agents/openai.yaml").exists());
        assert!(!account.stage().join("airk-alpha.old").exists());
    }
}

#[test]
fn a_staging_folder_is_no_destination() {
    let mut account = before(Install);
    let request = account.approved(&operation(Install, alpha()));
    assert!(killed_at(Moment::Staged, 1, &account, &request));
    let stage = account.stage();
    // The name alone is refused, before AIRK looks at what has it.
    let linked = account
        .home
        .join(format!(".airk-skills-{}", "0".repeat(32)));
    link(&account.folder(), &linked);
    let files = snapshot(&account.home);
    let name = stage.file_name().unwrap().to_str().unwrap();
    let mut folders = vec![
        stage.clone(),
        linked,
        stage.join("airk-alpha.new"),
        stage.join("new"),
    ];
    if cfg!(windows) {
        // Another spelling of the same folder.
        folders.push(stage.with_file_name(name.to_uppercase()));
    }
    for folder in folders {
        account.profile =
            Profile::private(account.home.clone()).with_claude_config_dir(folder.clone());
        let install = SkillOperation {
            client: SkillClient::Claude,
            ..operation(Install, alpha())
        };
        let apply = SkillApply::new(install.clone(), request.request_id.clone(), None);
        for refusal in [
            account.skills().preview(&install, NOW).unwrap_err(),
            account.skills().inventory(install.folder()).unwrap_err(),
            account.apply(&apply).unwrap_err(),
        ] {
            assert_eq!(refusal.code, "skill_folder_invalid", "{}", folder.display());
            assert!(refusal.message.contains("staging folder"), "{refusal}");
        }
        assert_eq!(snapshot(&account.home), files);
    }
}

// The object that was checked is the object that moves.

#[test]
fn a_file_that_takes_the_name_of_a_checked_skill_goes_back() {
    for action in [Update, Remove] {
        let account = before(action);
        let request = account.approved(&operation(action, alpha()));
        let taken = account.folder().join("airk-alpha");
        let target = taken.clone();
        // An update has written its receipt. A removal has nothing between its
        // check and its move, so there the seam is the move itself.
        let moment = if action == Update {
            Moment::ReceiptWritten
        } else {
            Moment::BeforeChange
        };
        at(moment, 1, move || {
            fs::remove_dir_all(&target).unwrap();
            fs::write(&target, "mine\n").unwrap();
        });
        let result = account.apply(&request).unwrap();
        no_hook();
        assert_eq!(outcomes(&result), [("airk-alpha", SkillOutcome::Failed)]);
        let error = result.results[0].error.as_ref().unwrap();
        assert_eq!(error.code, "skill_changed");
        assert_eq!(fs::read_to_string(&taken).unwrap(), "mine\n");
        account.assert_settled();
    }
}

#[test]
fn a_staged_copy_that_changed_is_not_published() {
    for (action, moment) in [
        (Install, Moment::ReceiptWritten),
        (Update, Moment::ReceiptWritten),
        (Update, Moment::MovedAside),
    ] {
        let account = before(action);
        let request = account.approved(&operation(action, alpha()));
        let agents = account.agents();
        at(moment, 1, move || {
            let new = stage_in(&agents).join("airk-alpha.new");
            fs::write(new.join("SKILL.md"), "mine\n").unwrap();
        });
        let result = account.apply(&request).unwrap();
        no_hook();
        assert_eq!(outcomes(&result), [("airk-alpha", SkillOutcome::Failed)]);
        let expected = (action == Update).then_some(ALPHA_OLD);
        assert_eq!(account.text("airk-alpha").as_deref(), expected);
        assert_eq!(result.left_behind, [shown(&account.stage())]);
        let new = account.stage().join("airk-alpha.new");
        assert_eq!(fs::read_to_string(new.join("SKILL.md")).unwrap(), "mine\n");
    }
}

#[test]
fn a_person_s_file_that_was_moved_stays_listed_after_a_stop() {
    let account = before(Update);
    let request = account.approved(&operation(Update, alpha()));
    let taken = account.folder().join("airk-alpha");
    HOOK.with_borrow_mut(|hook| {
        *hook = Some(Box::new(move |now| {
            if now == Moment::ReceiptWritten {
                fs::remove_dir_all(&taken).unwrap();
                fs::write(&taken, "mine\n").unwrap();
            }
            if now == Moment::MovedAside {
                std::panic::resume_unwind(Box::new("killed"));
            }
            Ok(())
        }));
    });
    assert!(catch_unwind(AssertUnwindSafe(|| account.apply(&request))).is_err());
    no_hook();
    let stage = account.stage();
    let file = stage.join("airk-alpha.old");
    account.run(Update, alpha());
    account.run(Remove, SkillSelection::All {});
    assert_eq!(account.left_behind(), [shown(&stage)]);
    assert_eq!(fs::read_to_string(file).unwrap(), "mine\n");
}

#[test]
fn what_stands_at_the_name_after_the_move_stays_and_so_does_the_old_copy() {
    for action in [Install, Update] {
        for same_object in [true, false] {
            let account = before(action);
            let two = names(&["airk-alpha", "airk-beta"]);
            let request = account.approved(&operation(action, two));
            let live = account.folder().join("airk-alpha");
            // It stays, so that the new folder cannot get its inode number.
            let moved = account.home.join("moved");
            at(Moment::Published, 1, move || {
                if !same_object {
                    fs::rename(&live, moved).unwrap();
                    fs::create_dir(&live).unwrap();
                }
                fs::write(live.join("SKILL.md"), "mine\n").unwrap();
            });
            let result = account.apply(&request).unwrap();
            no_hook();
            let expected = [
                ("airk-alpha", SkillOutcome::Failed),
                ("airk-beta", SkillOutcome::Pending),
            ];
            assert_eq!(outcomes(&result), expected);
            let error = result.results[0].error.as_ref().unwrap();
            assert_eq!(error.code, "skill_changed");
            assert_eq!(account.text("airk-alpha").as_deref(), Some("mine\n"));
            let state = if same_object {
                SkillState::Modified
            } else {
                SkillState::Conflicting
            };
            assert_eq!(account.state_of("airk-alpha").0, state);
            if action == Update {
                assert_eq!(result.left_behind, [shown(&account.stage())]);
                let old = account.stage().join("airk-alpha.old/SKILL.md");
                assert_eq!(fs::read_to_string(old).unwrap(), ALPHA_OLD);
            } else {
                account.assert_settled();
            }
        }
    }
}

#[test]
fn only_the_object_that_airk_moved_goes_back() {
    for action in [Update, Remove] {
        let account = before(action);
        let request = account.approved(&operation(action, alpha()));
        let agents = account.agents();
        at(Moment::MovedAside, 1, move || {
            let old = stage_in(&agents).join("airk-alpha.old");
            fs::rename(&old, old.with_file_name("saved")).unwrap();
            fs::create_dir(&old).unwrap();
            fs::write(old.join("SKILL.md"), "mine\n").unwrap();
        });
        let result = account.apply(&request).unwrap();
        no_hook();
        assert_eq!(outcomes(&result), [("airk-alpha", SkillOutcome::Failed)]);
        assert_eq!(account.text("airk-alpha"), None);
        assert_eq!(result.left_behind, [shown(&account.stage())]);
        let text = |name: &str| fs::read_to_string(account.stage().join(name).join("SKILL.md"));
        assert_eq!(text("airk-alpha.old").unwrap(), "mine\n");
        assert_eq!(text("saved").unwrap(), ALPHA_OLD);
    }
}

#[test]
fn an_object_that_cannot_be_told_stays_in_the_staging_folder() {
    let account = before(Update);
    let request = account.approved(&operation(Update, alpha()));
    let live = account.folder().join("airk-alpha");
    let elsewhere = account.home.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    let target = elsewhere.clone();
    // AIRK does not open a link, so it has no identity for it.
    at(Moment::ReceiptWritten, 1, move || {
        fs::remove_dir_all(&live).unwrap();
        link(&target, &live);
    });
    let result = account.apply(&request).unwrap();
    no_hook();
    assert_eq!(outcomes(&result), [("airk-alpha", SkillOutcome::Failed)]);
    assert_eq!(result.results[0].skill.state, SkillState::Missing);
    assert_eq!(result.left_behind, [shown(&account.stage())]);
    let kept = account.stage().join("airk-alpha.old");
    assert_eq!(
        kept.canonicalize().unwrap(),
        elsewhere.canonicalize().unwrap()
    );
}

#[test]
fn an_edit_before_the_cleanup_keeps_the_old_copy_too() {
    let account = before(Update);
    let request = account.approved(&operation(Update, alpha()));
    let live = account.folder().join("airk-alpha").join("SKILL.md");
    at(Moment::Changed, 1, move || {
        fs::write(live, "mine\n").unwrap()
    });
    let result = account.apply(&request).unwrap();
    no_hook();
    assert_eq!(outcomes(&result), [("airk-alpha", SkillOutcome::Failed)]);
    let old = account.stage().join("airk-alpha.old/SKILL.md");
    assert_eq!(fs::read_to_string(old).unwrap(), ALPHA_OLD);
}

#[cfg(windows)]
#[test]
fn a_data_stream_on_a_folder_is_the_users() {
    let account = before(Remove);
    let folder = account.folder().join("airk-alpha").join("agents");
    let mut stream = folder.into_os_string();
    stream.push(":note");
    fs::write(&stream, "mine\n").unwrap();
    assert_eq!(account.state_of("airk-alpha").0, SkillState::Modified);
    assert_eq!(account.run(Remove, alpha()).counts.kept, 1);
    assert_eq!(fs::read_to_string(&stream).unwrap(), "mine\n");
}

// A copy that cannot go back, and what the answer says.

#[test]
fn an_old_copy_whose_name_was_taken_stays_listed_until_the_folder_is_gone() {
    for lost_reply in [false, true] {
        let account = before(Update);
        let request = account.approved(&operation(Update, alpha()));
        let taken = account.folder().join("airk-alpha");
        HOOK.with_borrow_mut(|hook| {
            *hook = Some(Box::new(move |now| {
                if now == Moment::MovedAside {
                    fs::create_dir(&taken).unwrap();
                    fs::write(taken.join("SKILL.md"), "theirs\n").unwrap();
                }
                if lost_reply && now == Moment::BeforeCleanup {
                    std::panic::resume_unwind(Box::new("killed"));
                }
                Ok(())
            }));
        });
        let answer = catch_unwind(AssertUnwindSafe(|| account.apply(&request)));
        no_hook();
        let stage = account.stage();
        assert_eq!(answer.is_err(), lost_reply);
        if let Ok(result) = answer {
            let result = result.unwrap();
            assert_eq!(result.counts.failed, 1);
            assert_eq!(result.left_behind, [shown(&stage)]);
        }
        let new = stage.join("airk-alpha.new").join("SKILL.md");
        assert_eq!(fs::read_to_string(new).unwrap(), ALPHA_NEW);
        assert_eq!(account.left_behind(), [shown(&stage)]);
        account.run(Install, names(&["airk-gamma"]));
        assert_eq!(account.left_behind(), [shown(&stage)]);
        let old = stage.join("airk-alpha.old").join("SKILL.md");
        assert_eq!(fs::read_to_string(old).unwrap(), ALPHA_OLD);
        assert_eq!(account.text("airk-alpha").as_deref(), Some("theirs\n"));
        // The user puts it where they want it.
        fs::rename(&stage, account.home.join("saved")).unwrap();
        assert_eq!(account.left_behind(), Vec::<String>::new());
        // The next change drops the record.
        assert!(account.state_file("_left.json").exists());
        account.run(Remove, names(&["airk-gamma"]));
        let state = snapshot(&account.state);
        assert!(!state.keys().any(|path| path.ends_with("_left.json")));
    }
}

#[test]
fn a_change_that_somebody_else_made_is_not_airks() {
    // The folder disappears before AIRK moves it.
    for action in [Update, Remove] {
        let account = before(action);
        let request = account.approved(&operation(action, alpha()));
        let folder = account.folder().join("airk-alpha");
        at(Moment::BeforeChange, 1, move || {
            fs::remove_dir_all(folder).unwrap();
        });
        let result = account.apply(&request).unwrap();
        no_hook();
        assert_eq!(outcomes(&result), [("airk-alpha", SkillOutcome::Failed)]);
        let error = result.results[0].error.as_ref().unwrap();
        assert_eq!(error.code, "skill_changed");
        assert_eq!(result.results[0].skill.state, SkillState::Missing);
        assert!(!result.complete);
        account.assert_settled();
    }
    // Another folder with equal files takes the name of the new copy.
    let account = before(Install);
    let request = account.approved(&operation(Install, alpha()));
    let folder = account.folder().join("airk-alpha");
    let moved = account.home.join("moved");
    at(Moment::Published, 1, move || {
        let files = snapshot(&folder);
        fs::rename(&folder, moved).unwrap();
        for (path, bytes) in files {
            if let Some(bytes) = bytes {
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, bytes).unwrap();
            }
        }
    });
    let result = account.apply(&request).unwrap();
    no_hook();
    assert_eq!(outcomes(&result), [("airk-alpha", SkillOutcome::Failed)]);
    assert_eq!(
        account.state_of("airk-alpha"),
        (SkillState::Current, None, false)
    );
    // A link takes the name of a removed skill.
    let account = before(Remove);
    let request = account.approved(&operation(Remove, alpha()));
    let elsewhere = account.home.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    let folder = account.folder().join("airk-alpha");
    at(Moment::Changed, 1, move || link(&elsewhere, &folder));
    let result = account.apply(&request).unwrap();
    no_hook();
    assert_eq!(outcomes(&result), [("airk-alpha", SkillOutcome::Failed)]);
}

#[test]
fn a_rename_that_the_disk_did_not_confirm_is_still_a_change() {
    for (action, renames, outcome) in [
        (Install, 1, SkillOutcome::Installed),
        (Update, 2, SkillOutcome::Updated),
        (Remove, 1, SkillOutcome::Removed),
    ] {
        for nth in 1..=renames {
            let account = before(action);
            let two = names(&["airk-alpha", "airk-beta"]);
            let request = account.approved(&operation(action, two));
            let ran = fault_at(Moment::Renamed, nth);
            let result = account.apply(&request).unwrap();
            no_hook();
            assert!(ran.get());
            assert_eq!(
                outcomes(&result),
                [
                    ("airk-alpha", outcome),
                    ("airk-beta", SkillOutcome::Pending)
                ]
            );
            let error = result.results[0].error.as_ref().unwrap();
            assert_eq!(error.code, "skill_not_durable");
            assert!(!result.complete);
            let expected = (action != Remove).then_some(ALPHA_NEW);
            assert_eq!(account.text("airk-alpha").as_deref(), expected);
            // The old copy stays while the disk does not confirm the new one.
            let old = usize::from(action != Install);
            assert_eq!(account.stages().len(), old);
            assert_eq!(account.left_behind().len(), old);
        }
    }
    // Every selected skill has the requested state, and still not verified.
    let account = before(Install);
    let request = account.approved(&operation(Install, alpha()));
    fault_at(Moment::Renamed, 1);
    let result = account.apply(&request).unwrap();
    no_hook();
    assert!(result.complete && result.left_behind.is_empty());
    assert_eq!(result.checks.files, SkillFact::NeedsReview);
}

// An approval covers what the review showed.

#[test]
fn every_fact_of_the_review_is_part_of_its_identity() {
    let refused = |account: &Account, request: &SkillApply| {
        let files = snapshot(&account.home);
        assert_eq!(account.apply(request).unwrap_err().code, "review_changed");
        assert_eq!(snapshot(&account.home), files);
    };
    // The same folder, now because a variable names it.
    let mut account = Account::new();
    let claude = SkillOperation {
        client: SkillClient::Claude,
        ..operation(Install, alpha())
    };
    let request = account.approved(&claude);
    let folder = account.home.join(".claude");
    account.profile = account.profile.with_claude_config_dir(folder);
    refused(&account, &request);

    // A second copy in another folder of this client.
    let account = Account::new();
    let request = account.approved(&operation(Install, alpha()));
    let copy = account.home.join(".codex/skills/airk-alpha");
    fs::create_dir_all(copy).unwrap();
    refused(&account, &request);

    // Another receipt for the same files.
    let account = before(Update);
    let request = account.approved(&operation(Update, alpha()));
    let path = account.state_file("airk-alpha.json");
    let text = fs::read_to_string(&path).unwrap();
    let mut receipt: serde_json::Value = serde_json::from_str(&text).unwrap();
    receipt["previous"] = receipt["installed"].clone();
    fs::write(&path, receipt.to_string()).unwrap();
    refused(&account, &request);

    // A staging folder that the user has not seen.
    let account = before(Update);
    let request = account.approved(&operation(Install, names(&["airk-gamma"])));
    let other = account.approved(&operation(Update, alpha()));
    assert!(killed_at(Moment::MovedAside, 1, &account, &other));
    refused(&account, &request);
}

#[test]
fn everything_is_compared_again_after_the_preparation() {
    // The second skill changes while AIRK prepares the first one.
    let account = before(Update);
    let two = names(&["airk-alpha", "airk-beta"]);
    let request = account.approved(&operation(Update, two));
    let beta = account.folder().join("airk-beta").join("SKILL.md");
    at(Moment::Staged, 1, move || {
        fs::write(beta, "mine\n").unwrap()
    });
    assert_eq!(account.apply(&request).unwrap_err().code, "review_changed");
    no_hook();
    assert_eq!(account.text("airk-alpha").as_deref(), Some(ALPHA_OLD));
    assert_eq!(account.text("airk-beta").as_deref(), Some("mine\n"));
    account.assert_settled();

    // The review becomes too old while AIRK prepares.
    let account = before(Update);
    let request = account.approved(&operation(Update, alpha()));
    let late = Rc::new(Cell::new(NOW));
    let clock = late.clone();
    at(Moment::Staged, 1, move || clock.set(NOW + 3_600_000));
    let refusal = account.skills().apply(&request, &|| late.get(), &|| true);
    no_hook();
    assert_eq!(refusal.unwrap_err().code, "review_expired");
    assert_eq!(account.text("airk-alpha").as_deref(), Some(ALPHA_OLD));
    account.assert_settled();
}

#[test]
fn an_expired_review_under_the_lock_is_a_refusal_before_the_first_write() {
    let account = Account::new();
    let request = account.approved(&operation(Install, alpha()));
    let late = Rc::new(Cell::new(NOW));
    let clock = late.clone();
    at(Moment::Locked, 1, move || clock.set(NOW + 3_600_000));
    let result = account
        .skills()
        .apply_with_outcome(&request, &|| late.get(), &|| true);
    no_hook();
    assert!(
        matches!(result, Err(crate::personal_skills::ApplyFailure::Refused(error)) if error.code == "review_expired")
    );
    assert!(snapshot(&account.home).is_empty());
    assert!(!account.state.join("personal-skills").exists());
}

// The session.

#[test]
fn a_session_that_ends_during_the_preparation_changes_nothing() {
    for action in [Install, Update] {
        let account = before(action);
        let request = account.approved(&operation(action, alpha()));
        let files = snapshot(&account.home);
        let signed_in = Rc::new(Cell::new(true));
        let session = signed_in.clone();
        at(Moment::ReceiptWritten, 1, move || session.set(false));
        let refusal = account
            .skills()
            .apply(&request, &|| NOW, &|| signed_in.get())
            .unwrap_err();
        no_hook();
        assert_eq!(refusal.code, "skill_access_ended");
        assert_eq!(snapshot(&account.home), files);
        account.assert_settled();
    }
    // Not even a new empty folder.
    let account = Account::new();
    let request = account.approved(&operation(Install, alpha()));
    let staged = at(Moment::StageCreated, 1, || panic!("staging after sign-out"));
    let refusal = account
        .skills()
        .apply_with_outcome(&request, &|| NOW, &|| false);
    no_hook();
    assert!(!staged.get());
    assert!(
        matches!(refusal, Err(crate::personal_skills::ApplyFailure::Refused(error)) if error.code == "skill_access_ended")
    );
    assert_eq!(snapshot(&account.home).len(), 0);

    let signed_in = Rc::new(Cell::new(true));
    let session = signed_in.clone();
    at(Moment::Staged, 1, move || session.set(false));
    let before_write = account
        .skills()
        .apply_with_outcome(&request, &|| NOW, &|| signed_in.get());
    no_hook();
    assert!(
        matches!(before_write, Err(crate::personal_skills::ApplyFailure::AfterWrite(error)) if error.code == "skill_access_ended")
    );
    assert_eq!(snapshot(&account.home).len(), 0);
    account.assert_settled();

    // It ends between two missing folders.
    let signed_in = Rc::new(Cell::new(true));
    let session = signed_in.clone();
    at(Moment::FolderCreated, 1, move || session.set(false));
    let refusal = account
        .skills()
        .apply(&request, &|| NOW, &|| signed_in.get())
        .unwrap_err();
    no_hook();
    assert_eq!(refusal.code, "skill_access_ended");
    assert!(refusal.message.contains(&shown(&account.agents())));
    let left: Vec<_> = snapshot(&account.home).into_keys().collect();
    assert_eq!(left, [account.agents()]);
    account.assert_settled();
}

#[cfg(windows)]
#[test]
fn each_repeat_of_the_first_rename_needs_the_session() {
    use std::os::windows::fs::OpenOptionsExt;
    let account = before(Update);
    let request = account.approved(&operation(Update, alpha()));
    let file = account.folder().join("airk-alpha").join("SKILL.md");
    // A program without delete sharing holds the folder in place.
    let open = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&file)
        .unwrap();
    let renaming = Rc::new(Cell::new(false));
    let armed = renaming.clone();
    at(Moment::ReceiptWritten, 1, move || armed.set(true));
    let asked = Cell::new(0);
    let once = || !renaming.get() || asked.replace(asked.get() + 1) == 0;
    let refusal = account.skills().apply(&request, &|| NOW, &once);
    no_hook();
    assert_eq!(refusal.unwrap_err().code, "skill_access_ended");
    assert_eq!(asked.get(), 2);
    drop(open);
    assert_eq!(account.text("airk-alpha").as_deref(), Some(ALPHA_OLD));
    account.assert_settled();
}

// One writer.

#[test]
fn two_installations_of_one_account_have_one_writer() {
    let account = Account::new();
    let request = account.approved(&operation(Install, alpha()));
    // Another installation with its own records, in another client's folder.
    let state = account.state.with_file_name("state2");
    crate::endpoint::prepare_root(&state).unwrap();
    let profile = account.profile.clone();
    let ran = at(Moment::Staged, 1, move || {
        // The writer's lock belongs to its thread on Windows.
        let other = move || {
            let catalog = release("1.10.0");
            let skills = PersonalSkills {
                profile,
                state,
                catalog: &catalog,
            };
            let operation = SkillOperation {
                client: SkillClient::Vscode,
                ..operation(Install, alpha())
            };
            let review = skills.preview(&operation, NOW).unwrap();
            let request = SkillApply::new(operation, review.request_id, None);
            let refusal = skills.apply(&request, &|| NOW, &|| true).unwrap_err();
            assert_eq!(refusal.code, "skill_folder_busy");
            assert!(refusal.retryable);
        };
        std::thread::spawn(other).join().unwrap();
    });
    assert!(account.apply(&request).unwrap().complete);
    no_hook();
    assert!(ran.get());
}

#[test]
fn a_reader_sees_that_another_program_is_at_work() {
    let account = Account::new();
    let request = account.approved(&operation(Install, alpha()));
    let (profile, state) = (account.profile.clone(), account.state.clone());
    let ran = at(Moment::Staged, 1, move || {
        let reader = move || {
            let catalog = release("1.10.0");
            let skills = PersonalSkills {
                profile,
                state,
                catalog: &catalog,
            };
            let inventory = skills.inventory(codex()).unwrap();
            assert!(inventory.running);
            assert_eq!(inventory.left_behind.len(), 1);
        };
        std::thread::spawn(reader).join().unwrap();
    });
    assert!(account.apply(&request).unwrap().complete);
    no_hook();
    assert!(ran.get());
}

#[cfg(windows)]
#[test]
fn every_spelling_of_a_folder_leads_to_the_same_records() {
    let mut account = Account::new();
    let folder = account.home.join("Client Settings");
    fs::create_dir(&folder).unwrap();
    let claude = SkillFolder {
        client: SkillClient::Claude,
        shared: false,
    };
    account.profile = Profile::private(account.home.clone()).with_claude_config_dir(folder.clone());
    let install = SkillOperation {
        client: SkillClient::Claude,
        ..operation(Install, alpha())
    };
    let request = account.approved(&install);
    assert!(account.apply(&request).unwrap().complete);
    let first = account.skills().inventory(claude).unwrap();
    let mut spellings = vec![
        account.home.join("CLIENT SETTINGS"),
        PathBuf::from(format!("{}\\.\\Client Settings\\", account.home.display())),
        PathBuf::from(shown(&folder).replace('\\', "/")),
    ];
    // Absent where the volume keeps no short names.
    let short = account.home.join("CLIENT~1");
    if short.exists() {
        spellings.push(short);
    }
    for spelling in spellings {
        account.profile =
            Profile::private(account.home.clone()).with_claude_config_dir(spelling.clone());
        let inventory = account.skills().inventory(claude).unwrap();
        assert_eq!(inventory, first, "{}", spelling.display());
        assert!(inventory.skills[0].managed);
    }
}

// The boundary, and who else can write there.

#[test]
fn another_folder_is_named_when_airk_does_not_look_into_it() {
    let mut account = Account::new();
    let elsewhere = account.home.join("elsewhere");
    fs::create_dir_all(elsewhere.join("skills").join("airk-alpha")).unwrap();
    link(&elsewhere, &account.home.join("linked"));
    let shared = account.home.join("shared");
    fs::create_dir_all(shared.join("skills").join("airk-alpha")).unwrap();
    share_with_everyone(&shared.join("skills"));
    for (folder, copies) in [
        (elsewhere.clone(), 1),
        (shared.clone(), 0),
        (account.home.join("linked"), 0),
        (PathBuf::from("elsewhere"), 0),
    ] {
        account.profile = Profile::private(account.home.clone())
            .with_codex_home(folder.clone())
            .with_claude_config_dir(folder.clone());
        let inventory = account.skills().inventory(codex()).unwrap();
        assert_eq!(
            inventory.skills[0].other_copies.len(),
            copies,
            "{}",
            folder.display()
        );
        let not_checked = if copies == 1 {
            vec![]
        } else {
            vec![shown(&folder.join("skills"))]
        };
        assert_eq!(inventory.destination.not_checked, not_checked);
        let claude = account.skills().inventory(SkillFolder {
            client: SkillClient::Claude,
            shared: false,
        });
        let code = claude.map_err(|refusal| refusal.code);
        if copies == 1 {
            assert!(code.is_ok());
        } else if folder == shared {
            assert_eq!(code.unwrap_err(), "skill_folder_unsafe");
        } else if folder.is_relative() {
            assert_eq!(code.unwrap_err(), "skill_folder_invalid");
        } else {
            assert_eq!(code.unwrap_err(), "skill_folder_redirected");
        }
    }
}

/// Every account may change this one folder or file.
fn share_with_everyone(path: &Path) {
    #[cfg(windows)]
    {
        let status = std::process::Command::new("icacls.exe")
            .arg(path)
            .args(["/grant", "*S-1-1-0:(M)"])
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(path).unwrap().permissions().mode();
        fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o002)).unwrap();
    }
}

#[test]
fn a_folder_or_skill_that_others_can_change_is_not_used() {
    // The folder, the directory that holds it and the profile folder.
    for above in 0..3 {
        let account = Account::new();
        fs::create_dir_all(account.folder()).unwrap();
        let folder = account.folder().ancestors().nth(above).unwrap().to_owned();
        share_with_everyone(&folder);
        let install = operation(Install, alpha());
        let refusal = account.skills().preview(&install, NOW).unwrap_err();
        assert_eq!(refusal.code, "skill_folder_unsafe", "{above}");
        assert!(refusal.message.contains(&shown(&folder)), "{refusal}");
        let refusal = account.skills().inventory(codex()).unwrap_err();
        assert_eq!(refusal.code, "skill_folder_unsafe");
    }
    // One skill, and one file in a skill.
    for shared in ["airk-alpha", "airk-alpha/agents", "airk-alpha/SKILL.md"] {
        let account = before(Update);
        share_with_everyone(&account.folder().join(shared));
        let reason = Some(SkillReason::WritableByOthers);
        assert_eq!(
            account.state_of("airk-alpha"),
            (SkillState::Unsupported, reason, false),
            "{shared}"
        );
        let result = account.run(Remove, alpha());
        assert_eq!(result.counts.kept, 1);
        assert_eq!(account.text("airk-alpha").as_deref(), Some(ALPHA_OLD));
    }
}

/// Ubuntu and Debian create every folder like this.
#[cfg(target_os = "linux")]
#[test]
fn the_accounts_own_private_group_may_write() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let account = Account::new();
    fs::create_dir_all(account.folder()).unwrap();
    for folder in [&account.home, &account.agents(), &account.folder()] {
        fs::set_permissions(folder, fs::Permissions::from_mode(0o775)).unwrap();
    }
    let group = fs::metadata(&account.home).unwrap().gid();
    let preview = account
        .skills()
        .preview(&operation(Install, alpha()), NOW)
        .map_err(|refusal| refusal.code);
    if airk_process::user_folders::is_private_group(group).unwrap() {
        assert!(preview.is_ok());
        assert!(account.run(Install, alpha()).complete);
        assert!(account.run(Remove, alpha()).complete);
        account.assert_settled();
    } else {
        assert_eq!(preview.unwrap_err(), "skill_folder_unsafe");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn an_acl_that_lets_others_write_is_refused() {
    let account = Account::new();
    fs::create_dir_all(account.folder()).unwrap();
    let status = std::process::Command::new("/bin/chmod")
        .args(["+a", "everyone allow add_file"])
        .arg(account.folder())
        .status()
        .unwrap();
    assert!(status.success());
    let refusal = account.skills().inventory(codex()).unwrap_err();
    assert_eq!(refusal.code, "skill_folder_unsafe");
}

#[cfg(target_os = "linux")]
#[test]
fn another_file_system_is_not_entered() {
    use super::super::tree::{Entry, Place, look};
    let root = Place::open(Path::new("/")).unwrap();
    assert_eq!(look(&root, "proc"), Entry::Linked);
}

// Damaged records.

#[test]
fn a_comparison_needs_a_valid_receipt_for_a_name_outside_the_release() {
    let account = Account::new().with("1.9.0");
    account.run(Install, names(&["airk-alpha", "airk-retired"]));
    account.write("secret/SKILL.md", "private\n");
    let receipt = account.state_file("airk-alpha.json");
    fs::copy(&receipt, receipt.with_file_name("secret.json")).unwrap();
    let account = account.with("1.10.0");
    let compare = |name: &str| {
        account.skills().compare(&SkillCompare {
            client: SkillClient::Codex,
            shared: false,
            name: name.into(),
        })
    };
    assert_eq!(compare("secret").unwrap_err().code, "skill_name_unknown");
    // Not the name of the list of leftovers.
    assert_eq!(compare("left").unwrap_err().code, "skill_name_unknown");
    let retired = compare("airk-retired").unwrap();
    assert_eq!(retired.skill.reason, Some(SkillReason::NotInRelease));
    let text = retired.files[0].local_text.as_deref();
    assert_eq!(text, Some("airk-retired of 1.9.0\n"));
}

#[test]
fn a_list_of_leftovers_that_airk_did_not_write_is_refused() {
    let account = before(Update);
    let request = account.approved(&operation(Update, alpha()));
    assert!(killed_at(Moment::Staged, 1, &account, &request));
    let request = account.approved(&operation(Update, alpha()));
    let record = account.state_file("_left.json");
    let good: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&record).unwrap()).unwrap();
    let stage = account.stage();
    let name = stage.file_name().unwrap().to_str().unwrap();
    let files = snapshot(&account.home);
    let elsewhere = account.state.join(name);
    let other = account.home.join(".agents").join("notes");
    for (case, path) in [
        ("elsewhere", shown(&elsewhere)),
        ("relative", name.to_owned()),
        ("another name", shown(&other)),
        ("a longer name", format!("{}0", shown(&stage))),
        ("inside the folder", shown(&account.folder().join(name))),
        (
            "up again",
            shown(&account.agents().join("x").join("..").join(name)),
        ),
    ] {
        let mut bad = good.clone();
        // The good path beside it does not help.
        bad["paths"].as_array_mut().unwrap().push(path.into());
        fs::write(&record, bad.to_string()).unwrap();
        let refusal = account.skills().inventory(codex()).unwrap_err();
        assert_eq!(refusal.code, "skill_receipt_unreadable", "{case}");
        assert!(refusal.message.contains("_left.json"), "{refusal}");
        let refusal = account.apply(&request).unwrap_err();
        assert_eq!(refusal.code, "skill_receipt_unreadable", "{case}");
        assert_eq!(snapshot(&account.home), files, "{case}");
    }
    for (field, value) in [("schema", "airk.skill-leftovers/2"), ("folder", "x")] {
        let mut bad = good.clone();
        bad[field] = value.into();
        fs::write(&record, bad.to_string()).unwrap();
        let refusal = account.skills().inventory(codex()).unwrap_err();
        assert_eq!(refusal.code, "skill_receipt_unreadable", "{field}");
    }
    fs::write(&record, good.to_string()).unwrap();
    assert!(account.run(Update, alpha()).complete);
}

#[test]
fn reading_writes_nothing_even_beside_a_stopped_operation() {
    let account = before(Update);
    let update = operation(Update, alpha());
    let request = account.approved(&update);
    assert!(killed_at(Moment::MovedAside, 1, &account, &request));
    let root = account.home.parent().unwrap();
    let files = snapshot(root);
    account.skills().inventory(codex()).unwrap();
    account.review(&update);
    let compared = account.skills().compare(&SkillCompare {
        client: SkillClient::Codex,
        shared: false,
        name: "airk-alpha".into(),
    });
    assert!(compared.is_ok());
    assert_eq!(snapshot(root), files);
}

// The meaning of the states and of a comparison.

#[test]
fn the_receipt_is_judged_before_equal_files() {
    // The user made the older copy equal to the new release.
    let account = before(Update);
    account.write("airk-alpha/SKILL.md", ALPHA_NEW);
    assert_eq!(
        account.state_of("airk-alpha"),
        (SkillState::Modified, None, false)
    );
    // A later release that did not change this skill.
    let mut account = Account::new().with("1.10.0");
    account.catalog.release = "1.11.0";
    account.run(Install, alpha());
    let mut account = account.with("1.10.0");
    let reason = Some(SkillReason::NewerRelease);
    assert_eq!(
        account.state_of("airk-alpha"),
        (SkillState::Unsupported, reason, true)
    );
    // An earlier one.
    account.catalog.release = "1.12.0";
    assert_eq!(
        account.state_of("airk-alpha"),
        (SkillState::Current, None, true)
    );
}

#[test]
fn a_comparison_marks_missing_files_and_texts_that_it_leaves_out() {
    let account = Account::new();
    let compare = || {
        account
            .skills()
            .compare(&SkillCompare {
                client: SkillClient::Codex,
                shared: false,
                name: "airk-alpha".into(),
            })
            .unwrap()
    };
    let missing = compare();
    assert_eq!(missing.skill.state, SkillState::Missing);
    let files: Vec<_> = missing.files.iter().map(|f| (&*f.path, f.state)).collect();
    let state = Some(SkillFileState::Missing);
    assert_eq!(files, [("SKILL.md", state), ("agents/openai.yaml", state)]);
    assert!(missing.files.iter().all(|file| !file.omitted));

    // More than 1 MiB of text in files of 60,000 bytes.
    for number in 10..30 {
        account.write(&format!("airk-alpha/{number}.md"), &"x".repeat(60_000));
    }
    account.write("airk-alpha/40.bin", "");
    fs::write(account.folder().join("airk-alpha/40.bin"), [0xff]).unwrap();
    let compared = compare();
    let of = |name: &str| compared.files.iter().find(|f| f.path == name).unwrap();
    assert!(of("10.md").local_text.is_some() && !of("10.md").omitted);
    assert!(of("29.md").local_text.is_none() && of("29.md").omitted);
    assert!(of("40.bin").local_text.is_none() && !of("40.bin").omitted);
}

#[test]
fn a_late_observation_failure_is_unknown_after_writes() {
    for moment in [Moment::Changed, Moment::Ended] {
        let account = before(Update);
        let request = account.approved(&operation(Update, alpha()));
        let left = account
            .state_file("airk-alpha.json")
            .with_file_name("_left.json");
        let observed = at(moment, 1, move || {
            fs::write(left, "invalid leftovers").unwrap()
        });
        let result = account
            .skills()
            .apply_with_outcome(&request, &|| NOW, &|| true);
        no_hook();
        assert!(observed.get(), "{moment:?}");
        let Err(crate::personal_skills::ApplyFailure::AfterWrite(refusal)) = result else {
            panic!("the error must describe an unknown outcome: {result:?}");
        };
        assert!(refusal.message.contains("Skills may have changed"));
        assert_eq!(
            account.text("airk-alpha").as_deref(),
            Some("airk-alpha of 1.10.0\n")
        );
    }
}
