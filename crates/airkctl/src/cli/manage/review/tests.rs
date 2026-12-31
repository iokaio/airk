// SPDX-License-Identifier: Apache-2.0
use super::super::{
    sizes::tests::too_large,
    tests::{lost, *},
};
use super::*;
use airk_core::{
    catalog_setup::{
        IndexSetupRequest, IndexSetupSelection, SetupExclusion, SetupExclusionSelection,
        SetupSource, SetupStorageAction, UntrackedSetupFolder,
    },
    group_rules::RuleMode,
    service::ProjectRegistration,
    size_exclusions::SourceSize,
};

fn rename(name: &str) -> Change {
    Change {
        command: "folder edit",
        typed: json!({"folder": "Docs", "rename": name}),
    }
}

/// One `airk folder edit Docs --rename Papers`, with `input` at a terminal.
fn edit(native: &Library, change: &Change, step: Step, input: &str) -> (Outcome, String) {
    let mut shown = Vec::new();
    let outcome = catalog(
        native,
        change,
        step,
        &mut Terminal {
            input: &mut input.as_bytes(),
            output: &mut shown,
        },
        |library, _| {
            let folder = library.folder("Docs")?;
            Ok(Edit::Operation(CatalogOperation::RenameIndex {
                id: folder.id,
                expected_definition_revision: folder.definition_revision,
                name: "Papers".into(),
            }))
        },
    );
    (outcome, String::from_utf8(shown).unwrap())
}

fn preview(native: &Library) -> String {
    let document = data(edit(native, &rename("Papers"), Step::Preview, "").0);
    document["request_id"].as_str().unwrap().to_owned()
}

fn apply_step(id: &str, confirm: Option<&str>) -> Step {
    ReviewOptions {
        preview: false,
        apply: Some(id.to_owned()),
        confirm: confirm.map(str::to_owned),
    }
    .step(false)
    .unwrap()
}

#[test]
fn a_request_id_holds_the_whole_request() {
    let id = RequestId {
        kind: Kind::Setup,
        key: RequestKey {
            namespace: Incarnation::from_bytes([0x11; 16]),
            epoch: 0x22,
            nonce: Incarnation::from_bytes([0x33; 16]),
        },
        caller: Incarnation::from_bytes([0x44; 16]),
        revision: CatalogRevision::try_from(0x55).unwrap(),
        change: Incarnation::from_bytes([0x66; 16]),
        request: Incarnation::from_bytes([0x77; 16]),
        review: Incarnation::from_bytes([0x88; 16]),
    };
    let text = format!(
        "req_02{}0000000000000022{}{}0000000000000055{}{}{}",
        "11".repeat(16),
        "33".repeat(16),
        "44".repeat(16),
        "66".repeat(16),
        "77".repeat(16),
        "88".repeat(16)
    );
    assert_eq!(id.to_string(), text);
    assert_eq!(text.parse::<RequestId>().unwrap(), id);
    for bad in [
        String::new(),
        "req_".into(),
        text[4..].to_owned(),
        text[..text.len() - 1].to_owned(),
        format!("{text}0"),
        text.replacen("req_02", "req_03", 1),
        text.replace("66", "6G"),
        text.replacen("11", "1é", 1),
    ] {
        assert_eq!(
            refusal_of(bad.parse::<RequestId>()),
            (ExitClass::Usage, "invalid_request_id".into()),
            "{bad}"
        );
    }
}

#[test]
fn the_step_is_decided_before_any_service_contact() {
    let step = |preview, apply: Option<&str>, can_ask| {
        ReviewOptions {
            preview,
            apply: apply.map(str::to_owned),
            confirm: None,
        }
        .step(can_ask)
    };
    assert_eq!(step(true, None, true).unwrap(), Step::Preview);
    assert_eq!(step(false, None, true).unwrap(), Step::Ask);
    assert_eq!(
        refusal_of(step(false, None, false)),
        (ExitClass::Refused, "review_required".into())
    );
    assert_eq!(
        refusal_of(step(false, Some("req_1"), true)).1,
        "invalid_request_id"
    );
}

#[test]
fn a_preview_changes_nothing_and_an_apply_does_what_was_shown() {
    let native = Library::new();
    let (shown, _) = edit(&native, &rename("Papers"), Step::Preview, "");
    let shown = shown.unwrap();
    assert!(shown.text.starts_with(
        "Rename folder Docs to Papers\nNothing was changed. To apply it, run the same command with:\n  --apply req_01"
    ));
    let document = data(Ok(shown));
    assert_eq!(document["preview"]["operation"]["name"], "Papers");
    assert_eq!(document["preview"]["catalog_revision"], 9);
    assert_eq!(document["confirm"], Value::Null);
    assert!(native.changes.borrow().is_empty());

    let id = document["request_id"].as_str().unwrap();
    let (applied, _) = edit(&native, &rename("Papers"), apply_step(id, None), "");
    let applied = data(applied);
    assert_eq!(applied["request_id"], id);
    assert_eq!(applied["receipt"]["catalog_revision"], 10);
    let changes = native.changes.borrow();
    assert_eq!(changes.len(), 1);
    let sent = &changes[0]["catalog_apply"];
    assert_eq!(sent["preview_digest"], document["preview_digest"]);
    assert_eq!(sent["request"]["expected_catalog_revision"], 9);
}

/// The same apply again gives the saved receipt, although the library moved.
#[test]
fn an_applied_request_gives_its_receipt_again() {
    let native = Library::new();
    let id = preview(&native);
    let first = data(edit(&native, &rename("Papers"), apply_step(&id, None), "").0);
    let (again, _) = edit(&native, &rename("Papers"), apply_step(&id, None), "");
    let again = again.unwrap();
    assert_eq!(again.text, "Already applied.");
    assert_eq!(data(Ok(again)), first);
    assert_eq!(native.changes.borrow().len(), 1);
}

#[test]
fn an_id_applies_only_to_the_change_it_was_made_for() {
    let native = Library::new();
    let id = preview(&native);
    let other_command = Change {
        command: "folder remove",
        ..rename("Papers")
    };
    for change in [&rename("Notes"), &other_command] {
        assert_eq!(
            refusal_of(edit(&native, change, apply_step(&id, None), "").0),
            (ExitClass::Refused, "request_mismatch".into())
        );
    }
    // The ID of a new folder is not one of a catalog change.
    let setup_id = id.replacen("req_01", "req_02", 1);
    assert_eq!(
        refusal_of(edit(&native, &rename("Papers"), apply_step(&setup_id, None), "").0).1,
        "request_mismatch"
    );
    assert!(native.changes.borrow().is_empty());
}

/// Any change of the library, or of the review itself, asks for a new
/// preview.
#[test]
fn a_library_that_moved_needs_a_new_preview() {
    let native = Library::new();
    let id = preview(&native);
    native.revision.set(10);
    assert_eq!(
        refusal_of(edit(&native, &rename("Papers"), apply_step(&id, None), "").0),
        (ExitClass::Refused, "review_changed".into())
    );
    // The same revision with another review.
    native.revision.set(9);
    let last = id.chars().last().unwrap();
    let forged = format!(
        "{}{}",
        &id[..id.len() - 1],
        if last == '0' { '1' } else { '0' }
    );
    assert_eq!(
        refusal_of(edit(&native, &rename("Papers"), apply_step(&forged, None), "").0).1,
        "review_changed"
    );
    // Another caller is another request.
    let other = replaced(&id, CALLER, &"0f".repeat(16));
    assert_eq!(
        refusal_of(edit(&native, &rename("Papers"), apply_step(&other, None), "").0).1,
        "review_changed"
    );
    assert!(native.changes.borrow().is_empty());
}

/// Byte offsets in an ID.
const NAMESPACE: usize = 1;
const CALLER: usize = 1 + 16 + 8 + 16;
const REQUEST: usize = CALLER + 16 + 8 + 16;

/// `id` with other hexadecimal digits from the byte `at`.
fn replaced(id: &str, at: usize, digits: &str) -> String {
    let at = "req_".len() + 2 * at;
    let mut id = id.to_owned();
    id.replace_range(at..at + digits.len(), digits);
    id
}

/// `airk doctor --request <id>`.
fn looked_up(native: &dyn Native, id: &str) -> Result<Value, CliFailure> {
    receipt(native, &id.parse()?).map(|saved| saved.document)
}

/// One reviewed change of each kind of receipt, on its own library.
struct Case {
    native: Library,
    run: fn(&Library, Step) -> Outcome,
    apply: &'static str,
}

fn both_kinds() -> [Case; 2] {
    [
        Case {
            native: Library::new(),
            run: |native, step| edit(native, &rename("Papers"), step, "").0,
            apply: "catalog_apply",
        },
        Case {
            native: Library::new(),
            run: |native, step| add_folder(native, step, true).0,
            apply: "catalog_index_setup_apply",
        },
    ]
}

impl Case {
    fn preview(&self) -> String {
        let document = data((self.run)(&self.native, Step::Preview));
        document["request_id"].as_str().unwrap().to_owned()
    }

    fn apply(&self, id: &str) -> Outcome {
        (self.run)(&self.native, apply_step(id, None))
    }

    /// Doctor and a repeated apply refuse `id` alike, and nothing is sent.
    fn refuses(&self, id: &str, code: &str) -> String {
        let before = self.native.count(self.apply);
        let failure = self.apply(id).err().unwrap();
        assert_eq!(failure.class, ExitClass::Refused);
        assert_eq!(failure.error.code, code, "{}", self.apply);
        let doctor = looked_up(&self.native, id).err().unwrap();
        assert_eq!(doctor.error.code, code);
        assert_eq!(doctor.error.message, failure.error.message);
        assert_eq!(self.native.count(self.apply), before);
        failure.error.message
    }
}

/// The key finds a receipt, but the ID names another request.
#[test]
fn a_receipt_answers_only_for_its_own_request() {
    for case in both_kinds() {
        let id = case.preview();
        assert!(case.apply(&id).is_ok());
        case.refuses(
            &replaced(&id, REQUEST, &"0f".repeat(16)),
            "request_mismatch",
        );
        assert_eq!(case.apply(&id).unwrap().text, "Already applied.");
        assert_eq!(case.native.count(case.apply), 1);
    }
}

/// The service keeps no list of the requests it forgot, so an expired ID
/// never says that nothing was applied.
#[test]
fn an_expired_id_without_a_receipt_may_have_been_applied() {
    for case in both_kinds() {
        let id = case.preview();
        case.native.epoch.set(2);
        let message = case.refuses(&id, "request_epoch_expired");
        assert!(message.contains("may have been applied before"));
        assert!(!message.contains("Nothing was changed"));
        assert_eq!(case.native.count(case.apply), 0);
    }
}

#[test]
fn an_expired_id_still_gives_its_receipt() {
    for case in both_kinds() {
        let id = case.preview();
        let first = data(case.apply(&id));
        case.native.epoch.set(2);
        let again = case.apply(&id).unwrap();
        assert_eq!(again.text, "Already applied.");
        assert_eq!(data(Ok(again)), first);
        assert_eq!(
            looked_up(&case.native, &id).unwrap()["receipt"],
            first["receipt"]
        );
        assert_eq!(case.native.count(case.apply), 1);
    }
}

/// Another library can be at the same revision and epoch. The lookup, which
/// would refuse the ID with a general code, is not even made.
#[test]
fn an_id_of_another_library_is_named_as_one() {
    for case in both_kinds() {
        let id = case.preview();
        case.native.namespace.set(0x0c);
        let message = case.refuses(&id, "review_changed");
        assert!(message.contains("another folder library"));
        assert_eq!(case.native.count("catalog_receipt"), 0);
        assert_eq!(case.native.count("catalog_index_setup_receipt"), 0);
        // The same ID with this library's name was never previewed here.
        let forged = replaced(&id, NAMESPACE, &"0c".repeat(16));
        assert_eq!(refusal_of(case.apply(&forged)).1, "review_changed");
        assert_eq!(case.native.count(case.apply), 0);
    }
}

/// Any other refusal of a lookup says nothing about the ID.
#[test]
fn an_expired_id_keeps_an_unrelated_refusal() {
    let native = Library::new();
    let id = preview(&native);
    native.epoch.set(2);
    native.push("catalog_receipt", failure("registry_unavailable"));
    assert_eq!(
        refusal_of(looked_up(&native, &id)).1,
        "registry_unavailable"
    );
}

/// A service that several commands use at once.
struct Shared(std::sync::Mutex<Library>);

impl Native for Shared {
    fn ask_until(
        &self,
        method: ControlMethod,
        until: Option<Instant>,
    ) -> Result<ControlResponse, CliFailure> {
        self.0.lock().unwrap().ask_until(method, until)
    }
}

fn remove(native: &dyn Native, step: Step, input: &str) -> (Outcome, String) {
    let change = Change {
        command: "folder remove",
        typed: json!({"folder": "Docs"}),
    };
    let mut shown = Vec::new();
    let outcome = catalog(
        native,
        &change,
        step,
        &mut Terminal {
            input: &mut input.as_bytes(),
            output: &mut shown,
        },
        |library, _| {
            Ok(Edit::Source(
                library.folder("Docs")?.id,
                SourceMutationSelection::RetireIndex,
            ))
        },
    );
    (outcome, String::from_utf8(shown).unwrap())
}

/// The first reply of a removal is lost. Doctor and every repeated apply give
/// the whole first answer, and the folder was removed once.
#[test]
fn a_lost_removal_is_answered_in_full_by_every_replay() {
    let native = Library::new();
    native.lose_next_apply.set(true);
    let document = data(remove(&native, Step::Preview, "").0);
    let id = document["request_id"].as_str().unwrap().to_owned();
    let lost = remove(&native, apply_step(&id, Some("Docs")), "")
        .0
        .err()
        .unwrap();
    assert_eq!(lost.class, ExitClass::OutcomeUnknown);
    assert_eq!(lost.error.request_id.as_deref(), Some(id.as_str()));
    let fenced = serde_json::to_value(&native.fenced.borrow()[0]).unwrap();
    assert_eq!(fenced["request"]["operation"]["operation"], "retire_index");

    let native = Shared(std::sync::Mutex::new(native));
    let answers = std::thread::scope(|scope| {
        let replay = || scope.spawn(|| data(remove(&native, apply_step(&id, Some("Docs")), "").0));
        let (first, second) = (replay(), replay());
        let mut doctor = looked_up(&native, &id).unwrap();
        doctor["request_id"] = json!(id);
        [doctor, first.join().unwrap(), second.join().unwrap()]
    });
    for answer in answers {
        assert_eq!(answer["request_id"], id);
        assert_eq!(answer["receipt"], fenced["metadata"]);
        assert_eq!(answer["fenced_receipt"], fenced);
        assert_eq!(answer.as_object().unwrap().len(), 3);
    }
    let native = native.0.into_inner().unwrap();
    assert_eq!(native.count("catalog_apply"), 1);
    assert_eq!(native.revision.get(), 10);
}

/// The service accepted a change and could not finish it at once, for example
/// because a worker still had to stop. The same command finishes it.
#[test]
fn an_accepted_change_is_finished_within_the_command() {
    for (method, run) in unfinished_kinds() {
        let native = Library::new();
        let document = data(run(&native, Step::Preview));
        native.unfinished_applies.set(1);
        let answer = run(
            &native,
            apply_step(document["request_id"].as_str().unwrap(), Some("Docs")),
        );
        assert!(data(answer)["receipt"].is_object(), "{method}");
        assert_eq!(native.count(method), 2);
        let sent = sent(&native, method);
        assert_eq!(sent[0], sent[1], "{method}");
    }
}

/// The reply is lost and the change is still unfinished. Doctor says so and
/// sends nothing, and the same request ID finishes the accepted request.
#[test]
fn an_unfinished_change_is_finished_by_its_request_id() {
    for (method, run) in unfinished_kinds() {
        let native = Library::new();
        let document = data(run(&native, Step::Preview));
        let id = document["request_id"].as_str().unwrap();
        let step = || apply_step(id, Some("Docs"));
        native.unfinished_applies.set(1);
        native.lose_next_apply.set(true);
        let failure = run(&native, step()).err().unwrap();
        assert_eq!(failure.class, ExitClass::OutcomeUnknown);
        assert_eq!(failure.error.request_id.as_deref(), Some(id));

        let saved = receipt(&native, &id.parse().unwrap()).unwrap();
        assert_eq!(saved.state(), State::Running, "{method}");
        assert_eq!(native.count(method), 1);
        // The library may have moved on in the meantime.
        native.revision.set(native.revision.get() + 1);
        let answer = data(run(&native, step()));
        assert_eq!(answer["request_id"], id);
        assert!(answer["receipt"].is_object());
        assert!(answer.get("fence").is_none());
        assert_eq!(native.count(method), 2);
        let sent = sent(&native, method);
        assert!(sent[0].is_object());
        assert_eq!(sent[0], sent[1], "{method}");
        assert_eq!(run(&native, step()).unwrap().text, "Already applied.");
        assert_eq!(native.count(method), 2);
    }
}

/// After the budget the change is pending, never lost and never refused.
#[test]
fn a_change_that_stays_unfinished_is_pending() {
    for (method, run) in unfinished_kinds() {
        let native = Library::new();
        let document = data(run(&native, Step::Preview));
        let id: RequestId = document["request_id"].as_str().unwrap().parse().unwrap();
        native.unfinished_applies.set(usize::MAX);
        native.lose_next_apply.set(true);
        assert!(run(&native, apply_step(&id.to_string(), Some("Docs"))).is_err());
        let saved = receipt(&native, &id).unwrap().unfinished.unwrap();
        let failure = apply(&native, &saved, &id, Duration::ZERO).err().unwrap();
        assert_eq!(failure.class, ExitClass::OutcomeUnknown, "{method}");
        assert_eq!(failure.error.code, "change_pending");
        assert!(failure.error.retryable);
        assert_eq!(failure.error.request_id, Some(id.to_string()));
        assert_eq!(
            failure.error.hint,
            Some(format!("airk doctor --request {id}"))
        );
    }
}

/// The catalog requests that were sent with `method`.
fn sent(native: &Library, method: &str) -> Vec<Value> {
    (native.changes.borrow().iter())
        .filter_map(|change| change.get(method))
        .map(|body| body.get("request").unwrap_or(&body["draft"]["request"]))
        .cloned()
        .collect()
}

type Run = fn(&Library, Step) -> Outcome;

/// The two kinds of change that the service can accept before it finishes.
fn unfinished_kinds() -> [(&'static str, Run); 2] {
    [
        ("catalog_apply", |native, step| remove(native, step, "").0),
        ("catalog_index_setup_apply", |native, step| {
            add_folder(native, step, true).0
        }),
    ]
}

/// The first apply returned the same document that a replay returns.
#[test]
fn a_replay_of_a_fenced_change_equals_the_first_answer() {
    let native = Library::new();
    let document = data(remove(&native, Step::Preview, "").0);
    let step = || apply_step(document["request_id"].as_str().unwrap(), Some("Docs"));
    let first = data(remove(&native, step(), "").0);
    assert!(first["fenced_receipt"].is_object());
    assert_eq!(data(remove(&native, step(), "").0), first);
}

/// A removal says what stays, and never that the index data is deleted.
#[test]
fn a_removal_keeps_the_files_and_the_index_data() {
    let shown = remove(&Library::new(), Step::Ask, "no\n").1;
    assert_eq!(
        shown,
        "Remove folder Docs from the library. AIRK stops indexing and searching it.\n\
         \x20 Your files stay.\n\
         \x20 The stored index stays on disk until you delete it with airk index purge.\n\
         \x20 Reads that are running may stop.\n\
         Type \"Docs\" to apply this change: "
    );
}

/// Two exclusions with the same folder and the same name still differ in the
/// proposal: another source root, and one file or everything below.
#[test]
fn an_exclusion_shows_its_root_its_path_and_its_reach() {
    let native = Library::new();
    let library = Catalog::read(&native).unwrap();
    let shown = |root: &str, kind: PathScope| {
        let change = SourceMutationSelection::TrimPath {
            source_root_id: root.parse().unwrap(),
            kind,
            path: "old".into(),
        };
        let reviewed = review(
            &native,
            Edit::Source(DOCS.parse().unwrap(), change),
            &mint(&native).unwrap(),
            Incarnation::from_bytes([1; 16]),
            library.revision,
        )
        .unwrap();
        proposal(&native, &reviewed, &library, None, None).unwrap()
    };
    assert_eq!(
        shown(DOCS_ROOT, PathScope::Exact),
        format!(
            "Leave one file out of folder Docs and delete what AIRK indexed there. Your files stay.\n\
             \x20 Source root: /source/{DOCS_ROOT}\n\
             \x20 Path: old (this file only)\n\
             \x20 If you rename this file, AIRK may index it again. Exclude its new path.\n\
             \x20 Reads that are running may stop.\n"
        )
    );
    assert_eq!(
        shown(SHARED_ROOT, PathScope::Subtree),
        format!(
            "Leave a directory out of folder Docs and delete what AIRK indexed there. Your files stay.\n\
             \x20 Source root: /source/{SHARED_ROOT}\n\
             \x20 Path: @shared/old (this directory and everything below it)\n\
             \x20 Reads that are running may stop.\n"
        )
    );
}

/// `airk folder edit Docs --exclude old`, or `old/` for a folder.
fn exclude(native: &Library, step: Step, kind: PathScope) -> (Outcome, String) {
    let change = Change {
        command: "folder edit",
        typed: json!({"folder": "Docs", "exclude": "old"}),
    };
    if matches!(step, Step::Preview) {
        // The state of the index decides only whether its size is measured.
        native.push("index_status", failure("registry_unavailable"));
    }
    let mut shown = Vec::new();
    let outcome = catalog(
        native,
        &change,
        step,
        &mut Terminal {
            input: &mut "y\n".as_bytes(),
            output: &mut shown,
        },
        |library, _| {
            Ok(Edit::Source(
                library.folder("Docs")?.id,
                SourceMutationSelection::TrimPath {
                    source_root_id: DOCS_ROOT.parse().unwrap(),
                    kind,
                    path: "old".into(),
                },
            ))
        },
    );
    (outcome, String::from_utf8(shown).unwrap())
}

/// The owner approved this sentence for every folder that AIRK cannot follow.
const CANNOT_TRACK: &str =
    "AIRK can’t track this folder if you rename or move it. If you do, exclude its new path.";

/// The review says what a rename means for this folder on this drive, also in
/// JSON. A service that says nothing gets no sentence.
#[test]
fn an_exclusion_of_a_folder_says_what_a_rename_means() {
    for (tracking, name, sentence) in [
        (
            FolderTracking::Tracked,
            "tracked",
            "If you rename this folder or move it inside Docs, it stays excluded.",
        ),
        (
            FolderTracking::NotThere,
            "not_there",
            "This folder doesn’t exist yet. AIRK excludes this path and will remember the folder when it first finds it here.",
        ),
        (
            FolderTracking::NoCreationTime,
            "no_creation_time",
            CANNOT_TRACK,
        ),
    ] {
        let native = Library::new();
        native.tracking.set(Some(tracking));
        let shown = exclude(&native, Step::Preview, PathScope::Subtree)
            .0
            .unwrap();
        assert!(
            shown.text.contains(&format!("  {sentence}\n")),
            "{}",
            shown.text
        );
        assert_eq!(data(Ok(shown))["folder_tracking"], name);
    }
    let shown = exclude(&Library::new(), Step::Preview, PathScope::Subtree)
        .0
        .unwrap();
    assert!(!shown.text.contains("rename"), "{}", shown.text);
    assert!(data(Ok(shown)).get("folder_tracking").is_none());
}

/// The service keeps in memory which folder a review saw. After a restart the ID
/// is refused, although the service answers the same review again: the folder of
/// now may be another one. Asking again does not help.
#[test]
fn an_exclusion_needs_a_new_review_after_a_restart_of_the_service() {
    let native = Library::new();
    native.tracking.set(Some(FolderTracking::Tracked));
    let id = |native: &Library| -> String {
        let shown = exclude(native, Step::Preview, PathScope::Subtree).0;
        data(shown)["request_id"].as_str().unwrap().to_owned()
    };
    let old = id(&native);
    native.run.set(native.run.get() + 1);
    for _ in 0..2 {
        let (outcome, _) = exclude(&native, apply_step(&old, Some("Docs")), PathScope::Subtree);
        assert_eq!(
            refusal_of(outcome),
            (ExitClass::Refused, "change_review_expired".into())
        );
    }
    let applies = |native: &Library| {
        let methods = native.methods.borrow();
        methods
            .iter()
            .filter(|name| *name == "catalog_apply")
            .count()
    };
    assert_eq!(applies(&native), 0);
    let fresh = id(&native);
    let applied = |id: &str| exclude(&native, apply_step(id, Some("Docs")), PathScope::Subtree).0;
    let first = data(applied(&fresh));
    // An applied change stays answered, whatever the service run is.
    native.run.set(native.run.get() + 1);
    assert_eq!(data(applied(&fresh)), first);
    assert_eq!(applies(&native), 1);
}

/// Other changes do not depend on what the service remembers.
#[test]
fn a_rename_is_still_applied_after_a_restart_of_the_service() {
    let native = Library::new();
    let id = preview(&native);
    native.run.set(native.run.get() + 1);
    let (outcome, _) = edit(&native, &rename("Papers"), apply_step(&id, None), "");
    assert!(outcome.is_ok());
    assert!(!native.methods.borrow().contains(&"health".to_owned()));
}

#[test]
fn a_changed_or_lost_review_says_what_to_do() {
    for (code, text) in [
        (
            "excluded_folder_changed",
            "This folder changed after you opened the review. Nothing changed in AIRK. Choose the folder again.",
        ),
        (
            "change_review_expired",
            "This review is too old, so nothing was changed. Review the change again.",
        ),
    ] {
        let native = Library::new().script("catalog_apply", [failure(code)]);
        let id = data(exclude(&native, Step::Preview, PathScope::Subtree).0)["request_id"]
            .as_str()
            .unwrap()
            .to_owned();
        let refused = exclude(&native, apply_step(&id, Some("Docs")), PathScope::Subtree)
            .0
            .err()
            .unwrap();
        assert_eq!(refused.class, ExitClass::Refused);
        assert_eq!(
            (&refused.error.code[..], &refused.error.message[..]),
            (code, text)
        );
    }
}

#[test]
fn a_lost_apply_names_the_request_that_settles_it() {
    let native = Library::new().script("catalog_apply", [lost()]);
    let id = preview(&native);
    let failure = edit(&native, &rename("Papers"), apply_step(&id, None), "")
        .0
        .err()
        .unwrap();
    assert_eq!(failure.class, ExitClass::OutcomeUnknown);
    assert_eq!(
        failure.error.hint,
        Some(format!("airk doctor --request {id}"))
    );
    assert_eq!(failure.error.request_id, Some(id));
    assert!(!failure.error.retryable);
}

/// A definite refusal of an apply is not an unknown outcome.
#[test]
fn a_refused_apply_exits_1() {
    let native = Library::new().script("catalog_apply", [failure("catalog_name_conflict")]);
    let id = preview(&native);
    let refused = edit(&native, &rename("Papers"), apply_step(&id, None), "")
        .0
        .err()
        .unwrap();
    assert_eq!(refused.class, ExitClass::Refused);
    assert_eq!(refused.error.code, "catalog_name_conflict");
    assert_eq!(refused.error.request_id, None);
}

/// At a terminal the proposal comes first, and only `y` or `yes` applies it.
#[test]
fn an_interactive_change_asks_after_the_proposal() {
    let native = Library::new();
    for refused in ["", "\n", "n\n", "yep\n", "Papers\n"] {
        let (outcome, shown) = edit(&native, &rename("Papers"), Step::Ask, refused);
        assert_eq!(
            shown,
            "Rename folder Docs to Papers\nApply this change? [y/N] "
        );
        assert_eq!(
            refusal_of(outcome),
            (ExitClass::Refused, "review_declined".into()),
            "{refused:?}"
        );
    }
    assert!(native.changes.borrow().is_empty());
    let (outcome, _) = edit(&native, &rename("Papers"), Step::Ask, "Yes\r\n");
    assert_eq!(outcome.unwrap().text, "Applied.");
}

/// An answer that is cut off, or longer than the limit, agrees to nothing,
/// also when it starts with an accepted word.
#[test]
fn only_one_complete_line_is_an_answer() {
    let long = format!("Docs{}\n", " ".repeat(5000));
    for cut in ["Docs", long.as_str()] {
        let native = Library::new();
        let (outcome, _) = remove(&native, Step::Ask, cut);
        assert_eq!(
            refusal_of(outcome),
            (ExitClass::Refused, "review_declined".into())
        );
        assert_eq!(native.count("catalog_apply"), 0);
    }
    // The rest of a long line is not left for the shell.
    let mut input = format!("{long}next\n");
    let mut reader = std::io::Cursor::new(std::mem::take(&mut input));
    let mut terminal = Terminal {
        input: &mut reader,
        output: &mut Vec::new(),
    };
    assert_eq!(terminal.line().unwrap(), None);
    assert_eq!(terminal.line().unwrap().as_deref(), Some("next"));
}

/// Removing a group asks for its name, at a terminal and in a script.
#[test]
fn a_destructive_change_asks_for_the_name() {
    let change = Change {
        command: "group remove",
        typed: json!({"group": "Specs"}),
    };
    let remove = |native: &Library, step: Step, input: &str| {
        let mut shown = Vec::new();
        let outcome = catalog(
            native,
            &change,
            step,
            &mut Terminal {
                input: &mut input.as_bytes(),
                output: &mut shown,
            },
            |library, _| {
                let group = library.group("Specs")?;
                Ok(Edit::Operation(CatalogOperation::DeleteProject {
                    id: group.id,
                    expected_definition_revision: group.definition_revision,
                    expected_scope_revision: group.scope_revision,
                    expected_defaults_revision: group.defaults_revision,
                }))
            },
        );
        (outcome, String::from_utf8(shown).unwrap())
    };
    let native = Library::new();
    let shown = remove(&native, Step::Preview, "").0.unwrap();
    assert!(shown.text.ends_with(" --confirm Specs\n"));
    let document = data(Ok(shown));
    assert_eq!(document["confirm"], "Specs");
    let id = document["request_id"].as_str().unwrap();
    for wrong in [None, Some("specs"), Some("Everything")] {
        assert_eq!(
            refusal_of(remove(&native, apply_step(id, wrong), "").0),
            (ExitClass::Refused, "confirmation_mismatch".into())
        );
    }
    let (declined, shown) = remove(&native, Step::Ask, "y\n");
    assert_eq!(
        shown,
        "Remove group Specs. Its folders stay in the library.\n  Reads that are running may stop.\nType \"Specs\" to apply this change: "
    );
    assert_eq!(refusal_of(declined).1, "review_declined");
    assert!(native.changes.borrow().is_empty());
    assert!(remove(&native, apply_step(id, Some("Specs")), "").0.is_ok());
}

fn rebuilt(selection: &IndexSetupSelection, watch: bool) -> IndexSetupDraft {
    let request = IndexSetupRequest {
        caller: Incarnation::from_bytes([0x44; 16]),
        key: selection.key.clone(),
        expected_catalog_revision: selection.expected_catalog_revision,
        name: selection.name.clone(),
        registration: ProjectRegistration::new(
            selection.primary_root.clone(),
            selection.data_root.clone(),
            selection.collection.clone(),
        )
        .unwrap(),
        sources: vec![SetupSource {
            canonical_path: selection.primary_root.clone(),
            aliases: Vec::new(),
            owner: true,
        }],
        setup_watch: watch,
        exclusions: Vec::new(),
        moves: None,
        generated_files: None,
    };
    IndexSetupDraft::new(
        request,
        SetupStorageAction::CreateMissingLeaf,
        Sha256Digest::from_bytes([6; 32]),
    )
    .unwrap()
}

fn select(key: RequestKey, expected_catalog_revision: CatalogRevision) -> IndexSetupSelection {
    IndexSetupSelection {
        key,
        expected_catalog_revision,
        name: "Work".into(),
        primary_root: absolute("work"),
        data_root: absolute("airk-work"),
        collection: "work".into(),
        additional_roots: Vec::new(),
        setup_watch: true,
        exclusions: Vec::new(),
        generated_files: None,
    }
}

fn absolute(name: &str) -> String {
    if cfg!(windows) {
        format!("C:\\{name}")
    } else {
        format!("/{name}")
    }
}

/// The review stands when the call that measures the folder fails.
#[test]
fn a_failed_measurement_does_not_end_the_review_of_a_new_folder() {
    let native = Library::new();
    native.push("catalog_index_setup_measure", lost());
    let shown = add_folder(&native, Step::Preview, true).0.unwrap();
    assert!(shown.text.contains("AIRK could not measure this folder"));
    let document = data(Ok(shown));
    assert_eq!(document["size_check"], json!({"state": "unavailable"}));
    assert!(
        document["request_id"]
            .as_str()
            .unwrap()
            .starts_with("req_02")
    );
}

/// One `airk folder add work --name Work`. The service drafts what it is asked
/// for, with `watch`.
fn add_folder(native: &Library, step: Step, watch: bool) -> (Outcome, Option<IndexSetupDraft>) {
    let change = Change {
        command: "folder add",
        typed: json!({"path": absolute("work"), "name": "Work"}),
    };
    let asked = std::cell::RefCell::new(None);
    let applying = matches!(step, Step::Apply { .. });
    let outcome = setup(
        native,
        &change,
        step,
        &mut Terminal {
            input: &mut std::io::empty(),
            output: &mut Vec::new(),
        },
        |key, revision| {
            let selection = select(key, revision);
            let draft = rebuilt(&selection, watch);
            native.push(
                "catalog_index_setup_draft",
                Ok(ControlResponse::CatalogIndexSetupDraft {
                    request_digest: draft.request.identity().unwrap(),
                    draft: draft.clone(),
                    likely_omitted: None,
                    untracked_folders: Vec::new(),
                }),
            );
            if !applying {
                native.push(
                    "catalog_index_setup_measure",
                    Ok(ControlResponse::CatalogIndexSetupMeasured {
                        request_digest: draft.request.identity().unwrap(),
                        size_check: too_large(),
                        generated_files: Some(generated(json!({"rule": 1, "state": "off"}))),
                    }),
                );
            }
            asked.replace(Some(draft));
            Ok(SetupChange {
                automatic_collection: false,
                method: ControlMethod::CatalogIndexSetupDraft { selection },
                from: None,
            })
        },
    );
    (outcome, asked.into_inner())
}

/// The first exclusions of a new folder are bound to the run of the service in
/// the same way. Without exclusions a restart does not matter.
#[test]
fn a_new_folder_with_exclusions_needs_a_new_review_after_a_restart() {
    for excluded in [true, false] {
        let native = Library::new();
        let run = |step| {
            let change = Change {
                command: "folder add",
                typed: json!({"path": absolute("work"), "name": "Work"}),
            };
            setup(
                &native,
                &change,
                step,
                &mut Terminal {
                    input: &mut std::io::empty(),
                    output: &mut Vec::new(),
                },
                |key, revision| {
                    let mut selection = select(key, revision);
                    if excluded {
                        selection.exclusions = vec![SetupExclusionSelection {
                            root: None,
                            kind: PathScope::Subtree,
                            path: "old".into(),
                        }];
                    }
                    let draft = rebuilt(&selection, true);
                    native.push(
                        "catalog_index_setup_draft",
                        Ok(ControlResponse::CatalogIndexSetupDraft {
                            request_digest: draft.request.identity().unwrap(),
                            draft,
                            likely_omitted: None,
                            untracked_folders: Vec::new(),
                        }),
                    );
                    native.push("catalog_index_setup_measure", lost());
                    Ok(SetupChange {
                        automatic_collection: false,
                        method: ControlMethod::CatalogIndexSetupDraft { selection },
                        from: None,
                    })
                },
            )
        };
        let id = data(run(Step::Preview))["request_id"]
            .as_str()
            .unwrap()
            .to_owned();
        native.run.set(native.run.get() + 1);
        let outcome = run(apply_step(&id, None));
        if excluded {
            assert_eq!(refusal_of(outcome).1, "change_review_expired");
            let methods = native.methods.borrow();
            assert!(!methods.contains(&"catalog_index_setup_apply".to_owned()));
        } else {
            assert!(outcome.is_ok());
        }
    }
}

/// A new folder is reviewed the same way, and the apply sends the draft that
/// was reviewed.
#[test]
fn a_new_folder_is_reviewed_and_then_added() {
    let native = Library::new();
    let shown = add_folder(&native, Step::Preview, true).0.unwrap();
    assert!(shown.text.starts_with(&format!(
        "Add folder Work\n  Path: {}\n  Storage: {}\n  Watching: on\n",
        absolute("work"),
        absolute("airk-work")
    )));
    assert!(shown.text.contains("indexing this folder would fail"));
    assert!(shown.text.contains("  Generated files: indexed."));
    let document = data(Ok(shown));
    assert_eq!(
        document["generated_files"],
        json!({"rule": 1, "state": "off"})
    );
    assert_eq!(document["draft"]["request"]["setup_watch"], true);
    assert_eq!(
        document["size_check"],
        serde_json::to_value(too_large()).unwrap()
    );
    let id = document["request_id"].as_str().unwrap();
    assert!(id.starts_with("req_02"));

    assert_eq!(
        refusal_of(add_folder(&native, apply_step(id, None), false).0),
        (ExitClass::Refused, "review_changed".into()),
        "the service would now do something else"
    );
    assert_eq!(native.count("catalog_index_setup_apply"), 0);

    native.lose_next_apply.set(true);
    let (outcome, draft) = add_folder(&native, apply_step(id, None), true);
    let failure = outcome.err().unwrap();
    assert_eq!(failure.class, ExitClass::OutcomeUnknown);
    assert_eq!(failure.error.request_id.as_deref(), Some(id));
    assert_eq!(
        native.changes.borrow().last().unwrap(),
        &json!({"catalog_index_setup_apply": {"draft": draft.unwrap()}})
    );

    // Doctor and a repeated apply read what the lost reply said.
    let saved = looked_up(&native, id).unwrap();
    assert_eq!(saved["receipt"]["index_id"], DOCS);
    assert_eq!(saved["receipt"]["stage"], "ready");
    let again = add_folder(&native, apply_step(id, None), true).0.unwrap();
    assert_eq!(again.text, "Already applied.");
    assert_eq!(data(Ok(again))["receipt"], saved["receipt"]);
    assert_eq!(native.count("catalog_index_setup_apply"), 1);
    assert_eq!(
        native.count("catalog_index_setup_measure"),
        1,
        "only a review measures, never an apply"
    );
}

/// A service that refuses some storage places and drafts every other one.
///
/// A place is a collection in the installation's data folder, written as the
/// collection alone, or a folder of the collection's name inside that data
/// folder, written `own:` and the collection. `*` is every collection in the
/// data folder itself: a data folder that already holds other files refuses
/// them all.
struct Storage {
    library: Library,
    refused: std::cell::Cell<&'static [(&'static str, &'static str)]>,
    asked: std::cell::RefCell<Vec<IndexSetupSelection>>,
}

/// The data folder of the installation in these tests.
fn shared_storage() -> String {
    absolute("airk-work")
}

/// The place that a draft asks for, as [`Storage`] writes it.
fn place(selection: &IndexSetupSelection) -> String {
    let shared = shared_storage();
    if selection.data_root == shared {
        return selection.collection.clone();
    }
    let own = std::path::Path::new(&shared).join(&selection.collection);
    assert_eq!(
        std::path::Path::new(&selection.data_root),
        own,
        "default storage is the data folder or a folder of the collection's name in it"
    );
    format!("own:{}", selection.collection)
}

impl Native for Storage {
    fn ask_until(&self, method: ControlMethod, until: Option<Instant>) -> Reply {
        if let ControlMethod::CatalogIndexSetupDraft { selection } = method {
            let draft = rebuilt(&selection, true);
            let asked = place(&selection);
            let refused = (self.refused.get().iter()).find(|(refused, _)| {
                *refused == asked || (*refused == "*" && !asked.starts_with("own:"))
            });
            self.asked.borrow_mut().push(selection);
            return Ok(match refused {
                Some((_, code)) => ControlResponse::Failure {
                    code: (*code).into(),
                },
                None => ControlResponse::CatalogIndexSetupDraft {
                    request_digest: draft.request.identity().unwrap(),
                    draft,
                    untracked_folders: Vec::new(),
                    likely_omitted: None,
                },
            });
        }
        self.library.ask_until(method, until)
    }
}

impl Storage {
    fn refusing(refused: &'static [(&'static str, &'static str)]) -> Self {
        Self {
            library: Library::new().script(
                "catalog_index_setup_measure",
                [Ok(ControlResponse::Failure {
                    code: "index_setup_measure_unavailable".into(),
                })],
            ),
            refused: std::cell::Cell::new(refused),
            asked: std::cell::RefCell::new(Vec::new()),
        }
    }

    /// `airk folder add work --name "AIRK click test"`. With `--storage` the
    /// storage is not automatic.
    fn add(&self, step: Step, automatic_collection: bool) -> Outcome {
        setup(
            self,
            &Change {
                command: "folder add",
                typed: json!({"name": "AIRK click test", "path": absolute("work")}),
            },
            step,
            &mut Terminal {
                input: &mut std::io::empty(),
                output: &mut Vec::new(),
            },
            |key, revision| {
                let mut selection = select(key, revision);
                selection.name = "AIRK click test".into();
                selection.collection = "airk-click-test".into();
                Ok(SetupChange {
                    method: ControlMethod::CatalogIndexSetupDraft { selection },
                    automatic_collection,
                    from: None,
                })
            },
        )
    }

    /// The places asked for since the last look, in order.
    fn asked(&self) -> Vec<String> {
        (self.asked.borrow_mut().drain(..))
            .map(|selection| place(&selection))
            .collect()
    }
}

const RETAINED: &str = "The storage folder still holds the index of a removed folder. Delete that index with 'airk index purge', or choose another folder.";
const OCCUPIED: &str =
    "The storage folder already holds other files. Choose an empty or new folder.";

#[test]
fn a_taken_collection_gets_a_number_and_apply_refuses_to_choose_again() {
    let taken: &'static [(&str, &str)] = &[("airk-click-test", "index_setup_already_registered")];
    let service = Storage::refusing(taken);
    let explicit = service.add(Step::Preview, false).err().unwrap();
    assert_eq!(explicit.error.code, "index_setup_already_registered");
    assert_eq!(
        explicit.error.message,
        "This storage folder already belongs to an indexed folder. Choose a different one."
    );
    assert_eq!(service.asked(), ["airk-click-test"]);

    let shown = service.add(Step::Preview, true).unwrap();
    assert!(
        shown.text.contains(
            "\n  Storage name: airk-click-test-2, because airk-click-test is already in use\n"
        ),
        "{}",
        shown.text
    );
    let document = data(Ok(shown));
    assert_eq!(
        document["draft"]["request"]["registration"]["collection"],
        "airk-click-test-2"
    );
    let attempts = service.asked.borrow_mut().drain(..).collect::<Vec<_>>();
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[0].collection, "airk-click-test");
    // The data folder stays: only the collection differs.
    let mut expected = attempts[0].clone();
    expected.collection = "airk-click-test-2".into();
    assert_eq!(attempts[1], expected);
    assert_eq!(service.library.count("catalog_index_setup_apply"), 0);

    // If a formerly taken place has freed up, Apply cannot switch to it.
    service.refused.set(&[]);
    let id = document["request_id"].as_str().unwrap();
    assert_eq!(
        refusal_of(service.add(apply_step(id, None), true)).1,
        "review_changed"
    );
    assert_eq!(service.library.count("catalog_index_setup_apply"), 0);

    // The original reviewed choice still applies if it is still the first free one.
    service.refused.set(taken);
    assert!(service.add(apply_step(id, None), true).is_ok());
    assert_eq!(service.library.count("catalog_index_setup_apply"), 1);
    assert_eq!(
        service.library.changes.borrow().last().unwrap()["catalog_index_setup_apply"]["draft"]["request"]
            ["registration"]["collection"],
        "airk-click-test-2"
    );
}

/// Feedback issue 35. Management keeps each index in a folder of its own
/// inside the data folder. The data folder itself then holds other files, and
/// the service refuses it for every collection, so another collection name
/// never helped.
#[test]
fn an_occupied_data_folder_gives_the_index_a_folder_of_its_own() {
    let occupied: &'static [(&str, &str)] = &[("*", "index_setup_storage_occupied")];
    let service = Storage::refusing(occupied);
    let explicit = service.add(Step::Preview, false).err().unwrap();
    assert_eq!(explicit.error.code, "index_setup_storage_occupied");
    assert_eq!(explicit.error.message, OCCUPIED);
    assert_eq!(service.asked(), ["airk-click-test"]);

    let shown = service.add(Step::Preview, true).unwrap();
    let own = std::path::Path::new(&shared_storage()).join("airk-click-test");
    let own = own.to_str().unwrap();
    assert!(
        shown.text.contains(&format!("\n  Storage: {own}\n")),
        "{}",
        shown.text
    );
    // The collection keeps its name, so no line explains another one.
    assert!(!shown.text.contains("Storage name:"), "{}", shown.text);
    let document = data(Ok(shown));
    let registration = &document["draft"]["request"]["registration"];
    assert_eq!(registration["collection"], "airk-click-test");
    assert_eq!(registration["data_root"], own);
    let attempts = service.asked.borrow_mut().drain(..).collect::<Vec<_>>();
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[0].data_root, shared_storage());
    // Only the storage folder differs.
    let mut expected = attempts[0].clone();
    expected.data_root = own.into();
    assert_eq!(attempts[1], expected);
    assert_eq!(service.library.count("catalog_index_setup_apply"), 0);

    // If the data folder has become free, Apply cannot switch to it.
    service.refused.set(&[]);
    let id = document["request_id"].as_str().unwrap();
    assert_eq!(
        refusal_of(service.add(apply_step(id, None), true)).1,
        "review_changed"
    );
    assert_eq!(service.library.count("catalog_index_setup_apply"), 0);

    // The reviewed folder is applied while it is still the first free place.
    service.refused.set(occupied);
    assert!(service.add(apply_step(id, None), true).is_ok());
    assert_eq!(service.library.count("catalog_index_setup_apply"), 1);
    assert_eq!(
        service.library.changes.borrow().last().unwrap()["catalog_index_setup_apply"]["draft"]["request"]
            ["registration"]["data_root"],
        own
    );
}

/// A folder of the same name can be in use inside an occupied data folder.
/// The next ones carry the number in the folder and in the collection.
#[test]
fn a_taken_folder_of_its_own_gets_a_number() {
    let service = Storage::refusing(&[
        ("*", "index_setup_storage_occupied"),
        ("own:airk-click-test", "index_setup_already_registered"),
        ("own:airk-click-test-2", "index_setup_storage_occupied"),
    ]);
    let shown = service.add(Step::Preview, true).unwrap();
    assert!(
        shown.text.contains(
            "\n  Storage name: airk-click-test-3, because airk-click-test is already in use\n"
        ),
        "{}",
        shown.text
    );
    let document = data(Ok(shown));
    let registration = &document["draft"]["request"]["registration"];
    assert_eq!(registration["collection"], "airk-click-test-3");
    assert_eq!(
        registration["data_root"],
        std::path::Path::new(&shared_storage())
            .join("airk-click-test-3")
            .to_str()
            .unwrap()
    );
    assert_eq!(
        service.asked(),
        [
            "airk-click-test",
            "own:airk-click-test",
            "own:airk-click-test-2",
            "own:airk-click-test-3"
        ]
    );
}

/// The person decides about the index of a removed folder. AIRK names it and
/// how to delete it, also when it chose the storage itself.
#[test]
fn storage_with_the_index_of_a_removed_folder_is_never_passed_over() {
    let first: &'static [(&str, &str)] = &[("airk-click-test", "index_setup_storage_retained")];
    let second: &'static [(&str, &str)] = &[
        ("airk-click-test", "index_setup_already_registered"),
        ("airk-click-test-2", "index_setup_storage_retained"),
    ];
    let own: &'static [(&str, &str)] = &[
        ("*", "index_setup_storage_occupied"),
        ("own:airk-click-test", "index_setup_storage_retained"),
    ];
    for (refused, automatic, asked) in [
        (first, true, &["airk-click-test"][..]),
        (first, false, &["airk-click-test"][..]),
        (second, true, &["airk-click-test", "airk-click-test-2"][..]),
        (own, true, &["airk-click-test", "own:airk-click-test"][..]),
    ] {
        let service = Storage::refusing(refused);
        let failure = service.add(Step::Preview, automatic).err().unwrap();
        assert_eq!(failure.error.code, "index_setup_storage_retained");
        assert_eq!(failure.error.message, RETAINED);
        assert_eq!(service.asked(), asked);
        assert_eq!(service.library.count("catalog_index_setup_apply"), 0);
    }
}

const NO_FREE_STORAGE: &str = "AIRK could not find free storage for this name. Choose a different --name, or name a storage folder with --storage.";

#[test]
fn free_default_storage_is_looked_for_eight_times() {
    let service = Storage::refusing(&[
        ("airk-click-test", "index_setup_already_registered"),
        ("airk-click-test-2", "index_setup_already_registered"),
        ("airk-click-test-3", "index_setup_already_registered"),
        ("airk-click-test-4", "index_setup_already_registered"),
        ("airk-click-test-5", "index_setup_already_registered"),
        ("airk-click-test-6", "index_setup_already_registered"),
        ("airk-click-test-7", "index_setup_already_registered"),
        ("airk-click-test-8", "index_setup_already_registered"),
    ]);
    let failure = service.add(Step::Preview, true).err().unwrap();
    assert_eq!(failure.error.code, "index_setup_already_registered");
    assert_eq!(failure.error.message, NO_FREE_STORAGE);
    assert_eq!(service.asked().len(), 8);

    // The look at the occupied data folder is one of the eight.
    let service = Storage::refusing(&[
        ("*", "index_setup_storage_occupied"),
        ("own:airk-click-test", "index_setup_storage_occupied"),
        ("own:airk-click-test-2", "index_setup_storage_occupied"),
        ("own:airk-click-test-3", "index_setup_already_registered"),
        ("own:airk-click-test-4", "index_setup_storage_occupied"),
        ("own:airk-click-test-5", "index_setup_storage_occupied"),
        ("own:airk-click-test-6", "index_setup_storage_occupied"),
        ("own:airk-click-test-7", "index_setup_storage_occupied"),
    ]);
    let failure = service.add(Step::Preview, true).err().unwrap();
    assert_eq!(failure.error.code, "index_setup_storage_occupied");
    assert_eq!(failure.error.message, NO_FREE_STORAGE);
    assert_eq!(
        service.asked(),
        [
            "airk-click-test",
            "own:airk-click-test",
            "own:airk-click-test-2",
            "own:airk-click-test-3",
            "own:airk-click-test-4",
            "own:airk-click-test-5",
            "own:airk-click-test-6",
            "own:airk-click-test-7"
        ]
    );
}

#[test]
fn a_proposal_names_folders_and_paths() {
    let native = Library::new();
    let library = Catalog::read(&native).unwrap();
    let draft = |index: &str, root: &str, path: &str, mode| GroupRuleDraft {
        at: at(index, root, path),
        mode,
    };
    let rules = [
        draft(PAYMENTS, PAYMENTS_ROOT, "", RuleMode::Subtree),
        draft(DOCS, DOCS_ROOT, "old", RuleMode::Exclude),
        draft(DOCS, SHARED_ROOT, "libs", RuleMode::Repository),
    ];
    let folders = rules.iter().map(|rule| rule.at.index_id);
    let places = Places::read(&native, &library, folders).unwrap();
    assert_eq!(
        places.rules(&library, &rules),
        "  subtree Payments:.\n  exclude Docs:old\n  repository Docs:@shared/libs\n"
    );
    assert_eq!(
        places.withheld(&[at(DOCS, SHARED_ROOT, "keys")]),
        format!("  Withheld: @shared/keys and everything below it, in /source/{SHARED_ROOT}\n")
    );
}

#[test]
fn unknown_apply_outcome_replays_the_same_request_until_a_receipt() {
    let failure = |code: &str| ControlResponse::Failure { code: code.into() };
    let far = Instant::now() + Duration::from_secs(30);
    // Two unknown outcomes, then the saved answer: three identical sends.
    // The first is unbounded; each replay's wait ends at the deadline.
    let mut replies = vec![
        failure("registry_response_unknown_retry_with_key"),
        failure("registry_response_unknown_retry_with_key"),
        failure("fixture_saved_answer"),
    ]
    .into_iter();
    let mut bounds = Vec::new();
    let last = replay_unknown_apply(
        |until| -> Result<_, ()> {
            bounds.push(until);
            Ok(replies.next().expect("no extra replay"))
        },
        far,
        Instant::now,
        |_| {},
    )
    .unwrap();
    assert_eq!(bounds, vec![None, Some(far), Some(far)]);
    assert!(matches!(last, ControlResponse::Failure { code } if code == "fixture_saved_answer"));
    // Any other refusal is final and never resent.
    for code in ["registry_busy", "catalog_changed", "confirmation_mismatch"] {
        let mut sends = 0;
        let last = replay_unknown_apply(
            |_| -> Result<_, ()> {
                sends += 1;
                Ok(failure(code))
            },
            far,
            Instant::now,
            |_| {},
        )
        .unwrap();
        assert_eq!(sends, 1, "{code}");
        assert!(matches!(last, ControlResponse::Failure { code: got } if got == code));
    }
    // The budget bounds an outcome that stays unknown.
    let mut sends = 0;
    let last = replay_unknown_apply(
        |_| -> Result<_, ()> {
            sends += 1;
            Ok(failure("registry_response_unknown_retry_with_key"))
        },
        Instant::now(),
        Instant::now,
        |_| {},
    )
    .unwrap();
    assert_eq!(sends, 1);
    assert!(matches!(last, ControlResponse::Failure { code }
        if code == "registry_response_unknown_retry_with_key"));
}

#[test]
fn unknown_apply_replay_never_starts_or_runs_past_the_deadline() {
    use std::cell::Cell;
    let unknown = || ControlResponse::Failure {
        code: "registry_response_unknown_retry_with_key".into(),
    };
    let start = Instant::now();
    let deadline = start + Duration::from_secs(15);
    // A pause that overruns: the scheduler wakes the CLI past the deadline.
    let now = Cell::new(start);
    let mut sends = 0;
    let last = replay_unknown_apply(
        |_| -> Result<_, ()> {
            sends += 1;
            Ok(unknown())
        },
        deadline,
        || now.get(),
        |_| now.set(deadline + Duration::from_millis(1)),
    )
    .unwrap();
    assert_eq!(sends, 1, "no replay after an overrun pause");
    assert!(matches!(last, ControlResponse::Failure { code }
        if code == "registry_response_unknown_retry_with_key"));
    // A replay whose bounded wait expires keeps the outcome unknown; it is
    // not reported as a transport failure and nothing is sent after it.
    let now = Cell::new(start);
    let mut bounds = Vec::new();
    let last = replay_unknown_apply(
        |until| -> Result<_, &str> {
            bounds.push(until);
            if until.is_none() {
                return Ok(unknown());
            }
            now.set(deadline);
            Err("fixture_wait_expired")
        },
        deadline,
        || now.get(),
        |pause| now.set(now.get() + pause),
    )
    .unwrap();
    assert_eq!(bounds, vec![None, Some(deadline)]);
    assert!(matches!(last, ControlResponse::Failure { code }
        if code == "registry_response_unknown_retry_with_key"));
    // A replay error before the deadline is still reported.
    let now = Cell::new(start);
    let error = replay_unknown_apply(
        |until| -> Result<_, &str> {
            match until {
                None => Ok(unknown()),
                Some(_) => Err("fixture_service_unavailable"),
            }
        },
        deadline,
        || now.get(),
        |pause| now.set(now.get() + pause),
    )
    .err();
    assert_eq!(error, Some("fixture_service_unavailable"));
}

/// The name of a folder or group can hold what PowerShell changes. The command
/// then says how to answer the question at the terminal, which takes any name.
#[test]
fn a_confirmation_carries_the_exact_name_or_shows_it() {
    use crate::cli::printed::tests::{CHANGED, REASON, disclosed, words};
    let id: RequestId = preview(&Library::new()).parse().unwrap();
    for name in CHANGED.into_iter().chain(["it's Payments"]) {
        let applied = ["--apply", &id.to_string(), "--confirm", name].map(str::to_owned);
        for shell in [Shell::Posix, Shell::PowerShell] {
            let shown = next(&id, Some(name), shell);
            if shell == Shell::PowerShell && CHANGED.contains(&name) {
                let request = shown
                    .strip_prefix("Nothing was changed. To apply it, run the same command without --preview and type the name when it asks.\nWith --apply, ")
                    .unwrap_or_else(|| panic!("{shown}"));
                assert_eq!(
                    disclosed(request, REASON),
                    json!({"apply": id.to_string(), "confirm": name})
                );
            } else {
                let line = shown
                    .strip_prefix(
                        "Nothing was changed. To apply it, run the same command with:\n  ",
                    )
                    .unwrap_or_else(|| panic!("{shown}"));
                assert_eq!(words(line.trim_end(), shell), applied);
            }
        }
    }
    for shell in [Shell::Posix, Shell::PowerShell] {
        assert_eq!(
            unconfirmed("Specs", shell),
            "To apply this change, add --confirm Specs."
        );
    }
    assert_eq!(
        unconfirmed(CHANGED[0], Shell::Posix),
        "To apply this change, add --confirm 'say \"hi\"'."
    );
    let refused = unconfirmed(CHANGED[0], Shell::PowerShell);
    let request = refused
        .strip_prefix("To apply this change, run the command without --apply and type the name when it asks. With --apply, ")
        .unwrap_or_else(|| panic!("{refused}"));
    assert_eq!(disclosed(request, REASON), json!({"confirm": CHANGED[0]}));
}

/// The question shows every character of the name, and takes the name itself:
/// only the line ending is no part of the answer.
#[test]
fn a_named_question_shows_escapes_and_takes_the_exact_name() {
    let ask = |name: &str, answer: &str| {
        let mut shown = Vec::new();
        let agreed = Terminal {
            input: &mut answer.as_bytes(),
            output: &mut shown,
        }
        .agrees("", Some(name))
        .is_ok();
        (agreed, String::from_utf8(shown).unwrap())
    };
    let name = " say \"hi\"\u{202E}";
    let question = "Type \" say \\\"hi\\\"\\u{202e}\", with the character itself for each escape, to apply this change: ";
    for (answer, agreed) in [
        (format!("{name}\n"), true),
        (format!("{name}\r\n"), true),
        (format!("{}\n", name.trim()), false),
        (format!("{name} \n"), false),
        (format!("{name}\r\r\n"), false),
        (" say \\\"hi\\\"\\u{202e}\n".to_owned(), false),
    ] {
        assert_eq!(
            ask(name, &answer),
            (agreed, question.to_owned()),
            "{answer:?}"
        );
    }
    assert_eq!(
        ask("Specs", "Specs\n"),
        (true, "Type \"Specs\" to apply this change: ".to_owned())
    );
    // The answer to the plain question may have spaces around it.
    let mut shown = Vec::new();
    let mut terminal = Terminal {
        input: &mut " Yes \r\n".as_bytes(),
        output: &mut shown,
    };
    assert!(terminal.agrees("", None).is_ok());
}

/// Issue #2: adding a folder that is the same as, inside, or a parent of an
/// already-added folder says so on the review without blocking approval.
#[test]
fn setup_proposal_names_overlapping_added_folders() {
    let existing = [
        ("Trip".to_owned(), r"\\?\D:\Long Folder\Trip".to_owned()),
        ("Sibling".to_owned(), r"\\?\D:\Long Folder\Trip2".to_owned()),
    ];
    let make = |root: &str| {
        let selection = IndexSetupSelection {
            key: RequestKey {
                namespace: Incarnation::from_bytes([2; 16]),
                epoch: 1,
                nonce: Incarnation::from_bytes([3; 16]),
            },
            expected_catalog_revision: CatalogRevision::try_from(1).unwrap(),
            name: "New".into(),
            primary_root: root.into(),
            data_root: r"D:\airk-data\new".into(),
            collection: "new".into(),
            additional_roots: Vec::new(),
            exclusions: Vec::new(),
            setup_watch: true,
            generated_files: None,
        };
        rebuilt(&selection, true)
    };
    let same = setup_proposal(
        &make(r"D:/Long Folder/Trip/"),
        SetupLocation::default(),
        &existing,
        &[],
        None,
        None,
        Shell::Posix,
    );
    assert!(
        same.contains("This folder is already added as Trip. You can still add it."),
        "{same}"
    );
    let case_different = setup_proposal(
        &make(r"d:/long folder/trip/"),
        SetupLocation::default(),
        &existing,
        &[],
        None,
        None,
        Shell::Posix,
    );
    assert!(
        !case_different.contains("already added"),
        "different canonical casing must not report an overlap: {case_different}"
    );
    let parent = setup_proposal(
        &make(r"D:\Long Folder"),
        SetupLocation::default(),
        &existing,
        &[],
        None,
        None,
        Shell::Posix,
    );
    assert!(
        parent.contains(
            "This folder contains Trip and Sibling, which are already added. You can still add it."
        ),
        "{parent}"
    );
    let child = setup_proposal(
        &make(r"D:\Long Folder\Trip\notes"),
        SetupLocation::default(),
        &existing,
        &[],
        None,
        None,
        Shell::Posix,
    );
    assert!(
        child.contains("This folder is inside Trip, which is already added. You can still add it."),
        "{child}"
    );
    let separate = setup_proposal(
        &make(r"D:\Other"),
        SetupLocation::default(),
        &existing,
        &[],
        None,
        None,
        Shell::Posix,
    );
    assert!(!separate.contains("already added"), "{separate}");

    // F7-B3-9: `airk folder add` prints likely left-out files and skipped links.
    let with_links = setup_proposal(
        &make(r"D:\Other"),
        SetupLocation::default(),
        &[],
        &[],
        Some(&LikelyOmissions::Complete {
            files: 4,
            formats: vec![
                LikelyFormat {
                    extension: "pdf".into(),
                    files: 3,
                },
                LikelyFormat {
                    extension: String::new(),
                    files: 1,
                },
            ],
            truncated: false,
            skipped_links: 3,
        }),
        None,
        Shell::Posix,
    );
    assert!(
        with_links.contains("Likely left out: About 4 files (3 .pdf, 1 other). This is judged from file names, so the number can change. AIRK does not follow links and will skip 3 of them."),
        "{with_links}"
    );
    let zero_with_one_link = setup_proposal(
        &make(r"D:\Other"),
        SetupLocation::default(),
        &[],
        &[],
        Some(&LikelyOmissions::Complete {
            files: 0,
            formats: Vec::new(),
            truncated: false,
            skipped_links: 1,
        }),
        None,
        Shell::Posix,
    );
    assert!(
        zero_with_one_link.contains("Likely left out: None found by name. AIRK checks the contents while it indexes. AIRK does not follow links and will skip 1."),
        "{zero_with_one_link}"
    );
}

/// One change of the exclusions of Docs, as `airk folder edit` sends it.
fn exclusions(
    native: &Library,
    step: Step,
    change: SourceMutationSelection,
    input: &str,
) -> (Outcome, String) {
    let mut shown = Vec::new();
    let outcome = catalog(
        native,
        &Change {
            command: "folder edit",
            typed: json!({"folder": "Docs", "test": true}),
        },
        step,
        &mut Terminal {
            input: &mut input.as_bytes(),
            output: &mut shown,
        },
        |_, _| Ok(Edit::Source(DOCS.parse().unwrap(), change)),
    );
    (outcome, String::from_utf8(shown).unwrap())
}

fn atom(root: &str, kind: PathScope, path: &str) -> ScopeAtom {
    ScopeAtom {
        source_root_id: root.parse().unwrap(),
        kind,
        path: path.into(),
    }
}

fn measured_as(size_check: SizeCheck) -> Reply {
    Ok(ControlResponse::CatalogPolicyMeasured {
        request_digest: Sha256Digest::from_bytes([1; 32]),
        size_check,
        generated_files: None,
    })
}

fn generated(document: Value) -> GeneratedFilesStatus {
    serde_json::from_value(document).unwrap()
}

/// The review names the new choice, what stays of the old one, the folders that
/// come back although they were too large, and what is left out then.
#[test]
fn a_choice_about_generated_files_is_reviewed_with_everything_that_it_changes() {
    let native = Library::new().left_out_for_size(&[
        (DOCS_ROOT, "runs/a/logs", 3),
        (DOCS_ROOT, "media", 1),
        (SHARED_ROOT, "runs/a/logs", 1),
    ]);
    let class = |root: &str| json!({"root": root, "parent": "runs", "name": "logs"});
    let one = |path: &str| json!({"root": SHARED_ROOT, "path": path});
    (native.policy.borrow_mut().as_mut().unwrap()).generated_files =
        serde_json::from_value(json!({"rule": 1, "on": true, "kept": [one("old"), one("z")]}))
            .unwrap();
    let choice = |on: bool, kept: Value| {
        let change = json!({"operation": "choose_generated_files", "on": on, "kept": kept});
        serde_json::from_value::<SourceMutationSelection>(change).unwrap()
    };
    let measured = json!({"rule": 1, "state": "on", "left_out": {
        "files": 60, "source_bytes": 2048, "total_folders": 1, "places": [
            {"root": SHARED_ROOT, "alias": "shared", "place": {"path": "old"}, "folders": 1,
             "reason": "generated_files", "files": 60, "source_bytes": 2048}]}});
    native.push(
        "catalog_policy_measure",
        Ok(ControlResponse::CatalogPolicyMeasured {
            request_digest: Sha256Digest::from_bytes([1; 32]),
            size_check: too_large(),
            generated_files: Some(generated(measured.clone())),
        }),
    );
    let on = choice(true, json!([class(DOCS_ROOT), one("z")]));
    let (previewed, _) = exclusions(&native, Step::Preview, on, "");
    let previewed = previewed.unwrap();
    let expected = "Choose what AIRK does with the generated files of folder Docs. These are files that a program wrote by itself, such as logs. Your files stay.\n  Generated files: left out\n  Kept in the index from now on:\n    logs/ in every subfolder of runs/\n  Kept as before:\n    @shared/z/\n  Not kept any more:\n    @shared/old/\n  Indexed again, although AIRK left this out because of the size of the folder:\n    runs/a/logs/ (3.0 GiB, 1000 files)\n  Left out then: 60 files (2.0 KiB) in 1 folder\n    @shared/old/ (2.0 KiB, 60 files)\n  AIRK then updates the index.\n";
    assert!(previewed.text.starts_with(expected), "{}", previewed.text);
    assert!(previewed.text.contains("Size after this change"));
    let document = data(Ok(previewed));
    assert_eq!(document["generated_files"], measured);
    assert_eq!(document["size_check"]["state"], "over");

    // The folder is looked through also if no size exclusion is there.
    let native = Library::new().left_out_for_size(&[(DOCS_ROOT, "media", 1)]);
    {
        let mut policy = native.policy.borrow_mut();
        let own = &mut policy.as_mut().unwrap().denies[0];
        (own.reason, own.size) = (airk_core::source_policy::DenyReason::Trim, None);
    }
    native.push("catalog_policy_measure", measured_as(too_large()));
    // The exclusion of the user holds one of these folders, and wins.
    let media = |path: &str| json!({"root": DOCS_ROOT, "path": path});
    let kept = json!([class(SHARED_ROOT), media("media/raw"), media("media2")]);
    let off = choice(false, kept);
    let (previewed, _) = exclusions(&native, Step::Preview, off, "");
    let text = previewed.unwrap().text;
    assert!(
        text.contains(
            "  Generated files: indexed\n  Kept when you leave out generated files again:\n    media/raw/\n    media2/\n    logs/ in every subfolder of @shared/runs/\n  Note: media/raw/ stays out of the index, because you excluded media\n  AIRK then updates the index.\n"
        ),
        "{text}"
    );
    assert!(text.contains("Size after this change"), "{text}");
}

/// The review of a replacement names both sides and says whether the folder
/// then fits. One answer applies it.
#[test]
fn a_replacement_is_measured_and_applied_in_one_step() {
    let native = Library::new().left_out_for_size(&[
        (DOCS_ROOT, "testdata/a/logs", 3),
        (DOCS_ROOT, "testdata/b/logs", 2),
        (SHARED_ROOT, "media", 1),
    ]);
    let rule = |byte: &str| format!("deny_{}", byte.repeat(16)).parse().unwrap();
    let replacement = || SourceMutationSelection::ReplaceSizeExclusions {
        removed: vec![rule("60"), rule("61")],
        added: vec![
            atom(DOCS_ROOT, PathScope::Exact, "testdata/a/big.bin"),
            atom(SHARED_ROOT, PathScope::Subtree, "old"),
        ],
    };
    let fits = || SizeCheck::Fits {
        limits: SourceSize {
            source_bytes: 4 << 30,
            files: 100_000,
        },
        measured: SourceSize {
            source_bytes: 3 << 30,
            files: 7,
        },
    };
    let expected = "Choose what to leave out of folder Docs, instead of what AIRK chose because \
                    of its size. Your files stay.\n  Indexed again:\n    logs/ in 2 \
                    subfolders of testdata/ (5.0 GiB, 2000 files)\n  Left out instead:\n    \
                    testdata/a/big.bin\n    @shared/old and everything below it\n  AIRK then \
                    updates the index.\n  Reads that are running may stop.\n  Size after this \
                    change: at most 3.0 GiB in 7 files. The limits are 4.0 GiB and 100000 \
                    files.\n  A third limit, on the extracted text, is checked only while \
                    indexing.\n";
    native.push("catalog_policy_measure", measured_as(fits()));
    let (previewed, _) = exclusions(&native, Step::Preview, replacement(), "");
    let previewed = previewed.unwrap();
    assert!(previewed.text.starts_with(expected), "{}", previewed.text);
    assert_eq!(
        data(Ok(previewed))["size_check"],
        json!({"state": "fits",
            "limits": {"source_bytes": 4_294_967_296_u64, "files": 100_000},
            "measured": {"source_bytes": 3_221_225_472_u64, "files": 7}})
    );
    assert!(native.changes.borrow().is_empty());

    native.push("catalog_policy_measure", measured_as(fits()));
    let (applied, shown) = exclusions(&native, Step::Ask, replacement(), "Docs\n");
    let applied = applied.map(|answer| answer.text);
    assert_eq!(
        applied.map_err(|failure| failure.error),
        Ok("Applied.".into())
    );
    assert_eq!(
        shown,
        format!(
            "Measuring the folder. This can take up to 30 seconds.\n{expected}Type \"Docs\" to apply this change: "
        )
    );
    assert_eq!(native.count("catalog_apply"), 1);
    // A measurement that failed says so, and the review stands. What a rename
    // means for the only folder is said beside a file too.
    native.push("catalog_policy_measure", lost());
    native.tracking.set(Some(FolderTracking::NoCreationTime));
    let (previewed, _) = exclusions(&native, Step::Preview, replacement(), "");
    let text = previewed.unwrap().text;
    assert!(text.contains("could not measure this folder"), "{text}");
    assert!(text.contains(&format!("  {CANNOT_TRACK}\n")), "{text}");
}

/// A path inside a folder that AIRK left out is not in the index already. The
/// review offers the replacement. Without such a folder nothing is measured.
#[test]
fn an_exclusion_inside_an_automatic_one_offers_the_replacement() {
    let trim = |kind, path: &str| SourceMutationSelection::TrimPath {
        source_root_id: SHARED_ROOT.parse().unwrap(),
        kind,
        path: path.into(),
    };
    let native = Library::new().left_out_for_size(&[(SHARED_ROOT, "media", 6)]);
    let text = |native: &Library, kind, path| {
        exclusions(native, Step::Preview, trim(kind, path), "")
            .0
            .unwrap()
            .text
    };
    native.push("catalog_policy_measure", measured_as(too_large()));
    let deeper = text(&native, PathScope::Subtree, "media/raw");
    assert!(
        deeper.contains(&format!(
            "  Note: AIRK already leaves out @shared/media/ because of the size of the folder, \
             so this changes nothing in the index now.\n  To leave out only your path instead: \
             airk folder edit {DOCS} --replace-size-exclusion {media} --exclude {raw} --preview\n",
            media = quoted_for_host("@shared/media/"),
            raw = quoted_for_host("@shared/media/raw/"),
        )),
        "{deeper}"
    );
    assert!(deeper.contains("Size after this change"), "{deeper}");
    for (kind, path) in [
        (PathScope::Subtree, "media"),
        (PathScope::Exact, "mediathek"),
    ] {
        native.push("catalog_policy_measure", measured_as(too_large()));
        assert!(!text(&native, kind, path).contains("Note:"), "{path}");
    }
    let current = json!({"content": [], "structuredContent": {"freshness": {"state": "current"}}});
    let plain = Library::new().script(
        "index_status",
        [Ok(ControlResponse::ToolResult { result: current })],
    );
    let text = text(&plain, PathScope::Exact, "media/raw");
    assert!(!text.contains("Note:") && !text.contains("Size"), "{text}");
    assert_eq!(plain.count("catalog_policy_measure"), 0);
}

fn quoted_for_host(path: &str) -> String {
    line(&[path.into()], Shell::host()).unwrap()
}

/// Admin measures an exclusion change also when the last scan stopped for the
/// size and AIRK left nothing out yet. So does the CLI, before the first
/// exclusion and after one that was not enough.
#[test]
fn a_change_after_a_scan_that_stopped_for_the_size_is_measured() {
    let trim = || SourceMutationSelection::TrimPath {
        source_root_id: SHARED_ROOT.parse().unwrap(),
        kind: PathScope::Subtree,
        path: "media/raw".into(),
    };
    let status = |document: serde_json::Value| -> Reply {
        Ok(ControlResponse::ToolResult {
            result: json!({"content": [], "structuredContent": document}),
        })
    };
    let limit = "source_limit_exceeded";
    let cases = [
        (status(json!({"freshness": {"failure": limit}})), true),
        (status(json!({"index_error": {"code": limit}})), true),
        // The newest failure counts, like in Admin.
        (
            status(json!({"freshness": {"failure": "source_unavailable"},
                "index_error": {"code": limit}})),
            false,
        ),
        (status(json!({"freshness": {"state": "current"}})), false),
        (lost(), false),
    ];
    for (row, (answer, measured)) in cases.into_iter().enumerate() {
        let native = Library::new().script("index_status", [answer]);
        native.push("catalog_policy_measure", measured_as(too_large()));
        let text = exclusions(&native, Step::Preview, trim(), "")
            .0
            .unwrap()
            .text;
        assert_eq!(
            text.contains("Size after this change"),
            measured,
            "{row}: {text}"
        );
        assert_eq!(
            native.count("catalog_policy_measure"),
            usize::from(measured),
            "{row}"
        );
    }
    // Another change of the same folder asks for neither.
    let native = Library::new().script("index_status", []);
    preview(&native);
    assert_eq!(native.count("index_status"), 0);
}

/// With several folders, the sentence stands below each one that AIRK cannot
/// follow, in the order of the change. A folder of the same path in another source
/// folder, a file and a path without a folder get none. JSON has the same list.
/// Nobody reads a path as two lines, and the request ID does not change.
#[test]
fn a_replacement_by_several_folders_says_which_ones_airk_cannot_track() {
    let native = Library::new().left_out_for_size(&[(DOCS_ROOT, "media", 1)]);
    let rule = format!("deny_{}", "60".repeat(16)).parse().unwrap();
    let hidden = "a\u{202e}b\n  Left out c";
    let change = || SourceMutationSelection::ReplaceSizeExclusions {
        removed: vec![rule],
        added: vec![
            atom(SHARED_ROOT, PathScope::Subtree, "old"),
            atom(DOCS_ROOT, PathScope::Exact, "old"),
            atom(DOCS_ROOT, PathScope::Subtree, "old"),
            atom(DOCS_ROOT, PathScope::Subtree, "later"),
            atom(DOCS_ROOT, PathScope::Subtree, hidden),
        ],
    };
    let previewed = |native: &Library| {
        native.push("catalog_policy_measure", lost());
        exclusions(native, Step::Preview, change(), "").0.unwrap()
    };
    let printed = |answer: &Answer| printable(&answer.text).into_owned();
    let plain = previewed(&native);
    assert!(!printed(&plain).contains("track"), "{}", printed(&plain));
    let document = data(Ok(plain));
    assert!(document.get("untracked_folders").is_none(), "{document}");

    let folder = |root: &str, path: &str| Location {
        index_id: DOCS.parse().unwrap(),
        source_root_id: root.parse().unwrap(),
        path: path.into(),
    };
    let untracked = vec![folder(SHARED_ROOT, "old"), folder(DOCS_ROOT, hidden)];
    native.untracked.replace(untracked.clone());
    let named = previewed(&native);
    let below = " and everything below it";
    assert!(
        printed(&named).contains(&format!(
            "  Left out instead:\n    @shared/old{below}\n      {CANNOT_TRACK}\n    old\n    old{below}\n    later{below}\n    a\\u{{202e}}b\\u{{a}}  Left out c{below}\n      {CANNOT_TRACK}\n  AIRK then updates the index.\n"
        )),
        "{}",
        printed(&named)
    );
    assert_eq!(
        data(Ok(named))["untracked_folders"],
        serde_json::to_value(&untracked).unwrap()
    );
    // The list is there before the question, and an apply of the review holds
    // with or without it.
    native.push("catalog_policy_measure", lost());
    let (declined, shown) = exclusions(&native, Step::Ask, change(), "no\n");
    assert_eq!(refusal_of(declined).1, "review_declined");
    assert_eq!(shown.matches(CANNOT_TRACK).count(), 2, "{shown}");
    let id = data(Ok(previewed(&native)))["request_id"].clone();
    native.untracked.take();
    let step = apply_step(id.as_str().unwrap(), Some("Docs"));
    assert!(exclusions(&native, step, change(), "").0.is_ok());
}

/// The review of a new folder says it in the same way, for one folder too. The
/// path of another source folder has its name.
#[test]
fn a_new_folder_says_which_exclusions_airk_cannot_track() {
    let shared = absolute("shared");
    let excluded = |source: &str, kind, path: &str| SetupExclusion {
        source: source.into(),
        kind,
        path: path.into(),
        size: None,
    };
    let folder = |source: &str, path: &str| UntrackedSetupFolder {
        source: source.into(),
        path: path.into(),
    };
    let work = absolute("work");
    let several = vec![
        excluded(&shared, PathScope::Subtree, "old"),
        excluded(&work, PathScope::Subtree, "later"),
        excluded(&work, PathScope::Exact, "old"),
        excluded(&work, PathScope::Subtree, "old"),
        excluded(&work, PathScope::Subtree, "secret"),
    ];
    let below = " and everything below it";
    for (exclusions, untracked, expected) in [
        (
            several[4..].to_vec(),
            vec![folder(&work, "secret")],
            format!("  Left out: secret{below}\n    {CANNOT_TRACK}\n"),
        ),
        (
            several.clone(),
            vec![folder(&shared, "old"), folder(&work, "secret")],
            format!(
                "  Left out: @shared/old{below}\n    {CANNOT_TRACK}\n  Left out: later{below}\n  Left out: old\n  Left out: old{below}\n  Left out: secret{below}\n    {CANNOT_TRACK}\n"
            ),
        ),
        (
            several[3..].to_vec(),
            vec![],
            format!("  Left out: old{below}\n  Left out: secret{below}\n"),
        ),
    ] {
        let native = Library::new();
        let count = untracked.len();
        let mut said = Vec::new();
        let mut run = |step, input: &str| {
            let change = Change {
                command: "folder add",
                typed: json!({"path": work, "name": "Work"}),
            };
            let terminal = &mut Terminal {
                input: &mut input.as_bytes(),
                output: &mut said,
            };
            setup(&native, &change, step, terminal, |key, revision| {
                let selection = select(key, revision);
                let mut request = rebuilt(&selection, true).request;
                request.sources.push(SetupSource {
                    canonical_path: shared.clone(),
                    aliases: vec!["shared".into()],
                    owner: false,
                });
                request.exclusions = exclusions.clone();
                let draft = IndexSetupDraft::new(
                    request,
                    SetupStorageAction::CreateMissingLeaf,
                    Sha256Digest::from_bytes([6; 32]),
                );
                let draft = draft.unwrap();
                native.push(
                    "catalog_index_setup_draft",
                    Ok(ControlResponse::CatalogIndexSetupDraft {
                        request_digest: draft.request.identity().unwrap(),
                        draft,
                        likely_omitted: None,
                        untracked_folders: untracked.clone(),
                    }),
                );
                native.push("catalog_index_setup_measure", lost());
                Ok(SetupChange {
                    automatic_collection: false,
                    method: ControlMethod::CatalogIndexSetupDraft { selection },
                    from: None,
                })
            })
        };
        let shown = run(Step::Preview, "").unwrap();
        let start = "  Watching: on\n";
        assert!(
            shown.text.contains(&format!("{start}{expected}")),
            "{}",
            shown.text
        );
        let document = data(Ok(shown));
        let listed = document.get("untracked_folders").cloned();
        assert_eq!(
            listed,
            (count > 0).then(|| serde_json::to_value(&untracked).unwrap())
        );
        assert!(!document["draft"].to_string().contains("untracked"));
        assert_eq!(refusal_of(run(Step::Ask, "no\n")).1, "review_declined");
        let said = String::from_utf8(said).unwrap();
        assert_eq!(said.matches(CANNOT_TRACK).count(), count, "{said}");
    }
}
