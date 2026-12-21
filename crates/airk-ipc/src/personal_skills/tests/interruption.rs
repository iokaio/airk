// SPDX-License-Identifier: Apache-2.0
//! The program stops at every moment of an operation. Nothing continues it.
//! The expected files are written by hand for each stop.
use super::*;

/// One stop: the moment and how often it came before, what then stands under
/// `airk-alpha` and `airk-beta`, and whether the inventory names the staging
/// folder. `N` is the text of 1.10.0, `O` the one of 1.9.0 and `-` nothing.
type Stop = (Moment, usize, &'static str, bool);

fn stop_at_each(action: SkillAction, stops: &[Stop]) {
    // The table names every moment, in order.
    let account = before(action);
    let request = account.approved(&operation(action, names(&["airk-alpha", "airk-beta"])));
    let seen = Rc::new(std::cell::RefCell::new(Vec::new()));
    let record = seen.clone();
    HOOK.with_borrow_mut(|hook| {
        *hook = Some(Box::new(move |now| {
            record.borrow_mut().push(now);
            Ok(())
        }));
    });
    assert!(account.apply(&request).unwrap().complete);
    no_hook();
    let named: Vec<_> = stops.iter().map(|stop| stop.0).collect();
    assert_eq!(*seen.borrow(), named);

    // Each stop has its own account, and the hook belongs to its thread.
    std::thread::scope(|scope| {
        for part in stops.chunks(stops.len().div_ceil(4)) {
            scope.spawn(move || part.iter().for_each(|stop| stop_at(action, stop)));
        }
    });
}

fn stop_at(action: SkillAction, (moment, nth, files, listed): &Stop) {
    let case = format!("{action:?} {moment:?} {nth}");
    let account = before(action);
    let two = operation(action, names(&["airk-alpha", "airk-beta"]));
    let request = account.approved(&two);
    assert!(killed_at(*moment, *nth, &account, &request), "{case}");

    let inventory = account.skills().inventory(codex()).unwrap();
    for (name, file) in ["airk-alpha", "airk-beta"].into_iter().zip(files.chars()) {
        let (text, expected) = match file {
            'N' => (
                Some(format!("{name} of 1.10.0\n")),
                (SkillState::Current, None, true),
            ),
            'O' => (
                Some(format!("{name} of 1.9.0\n")),
                (SkillState::Older, None, true),
            ),
            _ => (None, (SkillState::Missing, None, false)),
        };
        assert_eq!(account.text(name), text, "{case} {name}");
        assert_eq!(account.state_of(name), expected, "{case} {name}");
    }
    let stage = listed.then(|| account.stage());
    let left: Vec<_> = stage
        .iter()
        .map(|path| path.display().to_string())
        .collect();
    assert_eq!(inventory.left_behind, left, "{case}");
    assert_eq!(account.stages().len(), left.len(), "{case}");
    assert!(!inventory.running, "{case}");
    assert_eq!(
        inventory.checks.files == SkillFact::Verified,
        !listed && !files.contains('O'),
        "{case}"
    );

    // The same command makes the change with a new review, and it leaves the
    // staging folder of the stopped run exactly as it was.
    let held = stage.as_deref().map(snapshot);
    assert_eq!(account.review(&two).left_behind, left, "{case}");
    let result = account.apply(&account.approved(&two)).unwrap();
    assert!(result.complete, "{case}: {result:?}");
    assert_eq!(result.left_behind, left, "{case}");
    assert_eq!(stage.as_deref().map(snapshot), held, "{case}");
    assert_eq!(account.stages().len(), left.len(), "{case}");
    assert!(account.folder().join("mine/SKILL.md").exists());
    // The user deletes it.
    if let Some(stage) = stage {
        fs::remove_dir_all(stage).unwrap();
    }
    account.assert_settled();
    // The receipts are right as well.
    let removed = account.run(Remove, SkillSelection::All {});
    let there = if action == Remove { 0 } else { 2 };
    assert_eq!(removed.counts.removed, there, "{case}");
    assert_eq!(snapshot(&account.folder()).len(), 2, "{case}");
}

#[test]
fn a_stopped_install_is_listed_and_a_new_review_installs_the_rest() {
    stop_at_each(
        Install,
        &[
            (Moment::Locked, 1, "--", false),
            (Moment::Listed, 1, "--", false),
            (Moment::StageCreated, 1, "--", true),
            (Moment::Staged, 1, "--", true),
            (Moment::BeforeChange, 1, "--", true),
            (Moment::ReceiptWritten, 1, "--", true),
            (Moment::Renamed, 1, "N-", true),
            (Moment::Published, 1, "N-", true),
            (Moment::Changed, 1, "N-", true),
            (Moment::BeforeChange, 2, "N-", true),
            (Moment::ReceiptWritten, 2, "N-", true),
            (Moment::Renamed, 2, "NN", true),
            (Moment::Published, 2, "NN", true),
            (Moment::Changed, 2, "NN", true),
            (Moment::BeforeCleanup, 1, "NN", true),
            (Moment::StageCleared, 1, "NN", false),
            (Moment::Ended, 1, "NN", false),
        ],
    );
}

#[test]
fn a_stopped_update_is_listed_and_a_new_review_updates_the_rest() {
    stop_at_each(
        Update,
        &[
            (Moment::Locked, 1, "OO", false),
            (Moment::Listed, 1, "OO", false),
            (Moment::StageCreated, 1, "OO", true),
            (Moment::Staged, 1, "OO", true),
            (Moment::BeforeChange, 1, "OO", true),
            (Moment::ReceiptWritten, 1, "OO", true),
            (Moment::Renamed, 1, "-O", true),
            (Moment::MovedAside, 1, "-O", true),
            (Moment::Renamed, 2, "NO", true),
            (Moment::Published, 1, "NO", true),
            (Moment::Changed, 1, "NO", true),
            (Moment::BeforeChange, 2, "NO", true),
            (Moment::ReceiptWritten, 2, "NO", true),
            (Moment::Renamed, 3, "N-", true),
            (Moment::MovedAside, 2, "N-", true),
            (Moment::Renamed, 4, "NN", true),
            (Moment::Published, 2, "NN", true),
            (Moment::Changed, 2, "NN", true),
            (Moment::BeforeCleanup, 1, "NN", true),
            (Moment::StageCleared, 1, "NN", false),
            (Moment::Ended, 1, "NN", false),
        ],
    );
}

#[test]
fn a_stopped_removal_is_listed_and_a_new_review_removes_the_rest() {
    stop_at_each(
        Remove,
        &[
            (Moment::Locked, 1, "OO", false),
            (Moment::Listed, 1, "OO", false),
            (Moment::StageCreated, 1, "OO", true),
            (Moment::Staged, 1, "OO", true),
            (Moment::BeforeChange, 1, "OO", true),
            (Moment::Renamed, 1, "-O", true),
            (Moment::MovedAside, 1, "-O", true),
            (Moment::Changed, 1, "-O", true),
            (Moment::BeforeChange, 2, "-O", true),
            (Moment::Renamed, 2, "--", true),
            (Moment::MovedAside, 2, "--", true),
            (Moment::Changed, 2, "--", true),
            (Moment::BeforeCleanup, 1, "--", true),
            (Moment::StageCleared, 1, "--", false),
            (Moment::Ended, 1, "--", false),
        ],
    );
}

#[test]
fn a_first_install_that_stopped_is_listed_from_the_folder_above() {
    let account = Account::new();
    let request = account.approved(&operation(Install, SkillSelection::All {}));
    assert!(killed_at(Moment::FolderCreated, 2, &account, &request));
    // The personal folder did not exist, so the staging folder is higher up.
    let stage = account.stage();
    assert_eq!(stage.parent(), Some(account.home.as_path()));
    let left = [stage.display().to_string()];
    assert!(account.folder().exists());
    let files = snapshot(&stage);
    let result = account.run(Install, SkillSelection::All {});
    assert!(result.complete);
    assert_eq!(result.checks.files, SkillFact::NeedsReview);
    assert_eq!(result.left_behind, left);
    assert_eq!(snapshot(&stage), files);
}

#[test]
fn only_an_update_that_stopped_offers_a_missing_skill_again() {
    let account = before(Update);
    let two = names(&["airk-alpha", "airk-beta"]);
    let request = account.approved(&operation(Update, two));
    assert!(killed_at(Moment::MovedAside, 1, &account, &request));
    let all = operation(Update, SkillSelection::All {});
    let plans = |account: &Account| {
        let changes = account.review(&all).changes.into_iter();
        changes
            .map(|change| (change.skill.name, change.plan))
            .collect::<Vec<_>>()
    };
    let expected = [
        ("airk-alpha".to_owned(), SkillPlan::Install),
        ("airk-beta".to_owned(), SkillPlan::Update),
    ];
    assert_eq!(plans(&account), expected);
    // That run can stop as well.
    let request = account.approved(&all);
    assert!(killed_at(Moment::ReceiptWritten, 1, &account, &request));
    assert_eq!(plans(&account), expected);
    let result = account.run(Update, SkillSelection::All {});
    assert_eq!(
        outcomes(&result),
        [
            ("airk-alpha", SkillOutcome::Installed),
            ("airk-beta", SkillOutcome::Updated)
        ]
    );
    // The update has ended. A folder that the user deletes now stays deleted.
    fs::remove_dir_all(account.folder().join("airk-alpha")).unwrap();
    assert_eq!(plans(&account).len(), 1);
}
