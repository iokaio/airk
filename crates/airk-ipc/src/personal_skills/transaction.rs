// SPDX-License-Identifier: Apache-2.0
//! The one sequence that changes a personal folder: list and create a staging
//! folder, compare everything again, change one skill at a time, clear up. It
//! happens in one run under the lock. Nothing continues a run that stopped.
use super::{
    ApplyFailure, PersonalSkills,
    lock::{self, AccountLock},
    plan::{Plan, RequestId, Scene, Seen, checks, records_unusable, shown},
    records::{Installed, Proof, Receipt, Records, new_stage_name},
    refused,
    tree::{
        Contents, Entry, FILE_WAIT, Place, RETRY, discard, look, object, remove_empty,
        write_package,
    },
};
use airk_core::personal_skills::{
    SkillAction, SkillApply, SkillOutcome, SkillOutcomeCounts, SkillOutcomeRow, SkillPlan,
    SkillRefusal, SkillResult, SkillState,
};
use anyhow::Result;
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    io,
    time::{Duration, Instant},
};

/// Another writer needs well under a second for its skills.
const LOCK_WAIT: Duration = Duration::from_secs(2);

/// Where a test can stop the program, change the disk or report a fault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Moment {
    Locked,
    /// The staging folder is on the list of leftovers and does not exist yet.
    Listed,
    StageCreated,
    Staged,
    BeforeChange,
    ReceiptWritten,
    FolderCreated,
    MovedAside,
    /// A rename is done and the directories are not yet on the disk.
    Renamed,
    Published,
    Changed,
    BeforeCleanup,
    StageCleared,
    Ended,
}

#[cfg(test)]
pub(super) type Hook = Box<dyn FnMut(Moment) -> io::Result<()>>;

#[cfg(test)]
thread_local! {
    pub(super) static HOOK: std::cell::RefCell<Option<Hook>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn reached(moment: Moment) -> io::Result<()> {
    // Taken out while it runs, because it may call the operation itself.
    let Some(mut hook) = HOOK.with_borrow_mut(Option::take) else {
        return Ok(());
    };
    let result = hook(moment);
    HOOK.with_borrow_mut(|slot| *slot = Some(hook));
    result
}

#[cfg(not(test))]
#[expect(clippy::unnecessary_wraps, reason = "a test can report a fault here")]
const fn reached(_: Moment) -> io::Result<()> {
    Ok(())
}

/// Asked directly before each visible change that begins something: each missing
/// folder, and each try of the first rename of a skill.
type Permitted<'a> = &'a dyn Fn() -> bool;

pub(super) fn apply(
    of: &PersonalSkills<'_>,
    request: &SkillApply,
    now_unix_ms: &dyn Fn() -> u64,
    permitted: Permitted<'_>,
) -> Result<SkillResult, ApplyFailure> {
    let id = RequestId::parse(&request.request_id)?;
    let operation = &request.operation();
    let confirm = request.confirm.as_deref();
    let observe = || Scene::observe(of, operation.folder());

    let scene = observe()?;
    let plan = scene.plan(operation)?;
    // The usual reason is a repeat after a lost answer.
    if !plan.writes() {
        return Ok(answer(
            &scene,
            operation.action,
            &selected(&plan),
            &Attempts::new(),
        ));
    }
    plan.approve(&id, confirm, now_unix_ms())?;

    let _lock = lock_account(&scene.home)?;
    drop(scene);
    if !permitted() {
        return Err(access_ended(None).into());
    }
    reached(Moment::Locked).map_err(not_started)?;
    // Only what is seen and approved under the lock counts. This check can
    // refuse without preparing records or staging any files.
    let mut scene = observe()?;
    let plan = scene.plan(operation)?;
    plan.approve(&id, confirm, now_unix_ms())?;
    if !permitted() {
        return Err(access_ended(None).into());
    }

    // State preparation is the first possible write. From this point an error
    // without a result cannot establish what the filesystem contains.
    let mut stage = (|| -> Result<Stage, SkillRefusal> {
        Records::prepare(&of.state, &scene.path()).map_err(records_unusable)?;
        let records = Records::open(&of.state, &scene.path()).map_err(records_unusable)?;
        Stage::create(&scene, &records).map_err(not_started)
    })()
    .map_err(ApplyFailure::AfterWrite)?;
    let staged = stage.fill(&scene, &plan);
    let selected = selected(&plan);
    let steps = plan.steps;
    let left = std::mem::take(&mut scene.left);
    drop(scene);

    let changed = staged.and_then(|()| {
        if !permitted() {
            return Err(access_ended(None));
        }
        // That took time. Everything that was approved must still hold. The
        // staging folder of this run is not a leftover.
        let mut now = observe()?;
        now.left.retain(|path| *path != stage.path);
        let plan = now.plan(operation)?;
        plan.approve(&id, confirm, now_unix_ms())?;
        Writer {
            scene: &now,
            stage: &stage,
            skills: now.skills().cloned(),
            created: None,
            permitted,
        }
        .change(&plan)
    });
    let observe_after = || {
        observe().map_err(|mut refusal| {
            refusal.message = format!(
                "Skills may have changed, but AIRK cannot read the folder now. List them again. {}",
                refusal.message
            );
            refusal
        })
    };
    let after = observe_after();
    // After a fault here the staging folder stays, and the list still names it.
    if let Ok(after) = &after {
        let _ = stage.clear(&left, after, &steps, changed.as_ref().ok());
    }
    let attempts = changed.map_err(ApplyFailure::AfterWrite)?;
    drop(after.map_err(ApplyFailure::AfterWrite)?);
    Ok(answer(
        &observe_after().map_err(ApplyFailure::AfterWrite)?,
        operation.action,
        &selected,
        &attempts,
    ))
}

#[derive(Debug)]
struct AccessEnded;

impl std::fmt::Display for AccessEnded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the session ended")
    }
}

impl std::error::Error for AccessEnded {}

fn require_access(permitted: Permitted<'_>) -> Result<()> {
    if permitted() {
        Ok(())
    } else {
        Err(AccessEnded.into())
    }
}

fn not_started(error: impl Into<anyhow::Error>) -> SkillRefusal {
    refused(
        "skill_write_failed",
        format!(
            "AIRK could not prepare the skills. This change was not made: {:#}",
            error.into()
        ),
    )
}

fn lock_account(home: &Place) -> Result<AccountLock, SkillRefusal> {
    let started = Instant::now();
    loop {
        match lock::try_lock(home) {
            Ok(Some(lock)) => return Ok(lock),
            Ok(None) if started.elapsed() < LOCK_WAIT => std::thread::sleep(RETRY),
            Ok(None) => {
                return Err(refused(
                    "skill_folder_busy",
                    "Another AIRK program is changing skills. Try again when it is done.",
                )
                .retryable());
            }
            Err(error) => return Err(not_started(error.context("the lock cannot be taken"))),
        }
    }
}

fn selected(plan: &Plan<'_>) -> Vec<(SkillPlan, String)> {
    plan.steps
        .iter()
        .map(|(plan, seen)| (*plan, seen.row.name.clone()))
        .collect()
}

/// The names in the staging folder. A skill name has no dot.
fn new_name(name: &str) -> String {
    format!("{name}.new")
}

fn old_name(name: &str) -> String {
    format!("{name}.old")
}

/// The staging folder of this run, with the copies that this run made in it.
struct Stage {
    parent: Place,
    name: String,
    /// As it stands in the list of leftovers.
    path: String,
    /// The folder as an object.
    id: String,
    dir: Place,
    /// The complete new copies, by skill.
    copies: BTreeMap<String, Contents>,
}

impl Stage {
    /// The list names the folder before it exists. A stop at any later moment
    /// leaves it listed.
    fn create(scene: &Scene<'_>, records: &Records) -> Result<Self> {
        let parent = scene.stage_parent()?;
        let name = new_stage_name()?;
        let path = shown(&parent.path.join(&name));
        let mut left = scene.left.clone();
        left.push(path.clone());
        records.write_left(&left)?;
        reached(Moment::Listed)?;
        let dir = parent.make(&name).inspect_err(|error| {
            // Certainly somebody else's folder. After any other fault AIRK's
            // own may stand there.
            let error = error.downcast_ref::<io::Error>();
            if error.is_some_and(|error| error.kind() == io::ErrorKind::AlreadyExists) {
                let _ = records.write_left(&scene.left);
            }
        })?;
        reached(Moment::StageCreated)?;
        Ok(Self {
            id: dir.id()?,
            parent,
            name,
            path,
            dir,
            copies: BTreeMap::new(),
        })
    }

    /// Write every new copy and read it back, before any skill changes.
    fn fill(&mut self, scene: &Scene<'_>, plan: &Plan<'_>) -> Result<(), SkillRefusal> {
        let mut write = || -> Result<()> {
            for (plan, seen) in &plan.steps {
                if matches!(plan, SkillPlan::Install | SkillPlan::Update) {
                    let name = &seen.row.name;
                    let skill = scene.of.catalog.skill(name)?;
                    let copy = write_package(&self.dir, &new_name(name), skill)?;
                    self.copies.insert(name.clone(), copy);
                }
            }
            Ok(reached(Moment::Staged)?)
        };
        write().map_err(not_started)
    }

    /// Delete what this run made or moved itself, if it is still the same. The
    /// folder leaves the list only after it is gone.
    fn clear(
        self,
        left: &[String],
        after: &Scene<'_>,
        steps: &[(SkillPlan, Seen)],
        attempts: Option<&Attempts>,
    ) -> Result<()> {
        reached(Moment::BeforeCleanup)?;
        for (plan, seen) in steps {
            let name = &seen.row.name;
            if !changes(*plan) {
                continue;
            }
            // The old copy goes only when this run moved it here and nothing about
            // the change is in doubt.
            let attempt = attempts.and_then(|attempts| attempts.get(name));
            if let Entry::Folder(old) = &seen.entry
                && attempt.is_some_and(|attempt| attempt.done)
                && outcome(*plan, &after.skill(name), attempt).1.is_none()
            {
                discard(&self.dir, &old_name(name), old)?;
            }
            // An old copy that has to stay keeps the new one beside it.
            if let Some(copy) = self.copies.get(name)
                && self.dir.kind(&old_name(name))?.is_none()
            {
                discard(&self.dir, &new_name(name), copy)?;
            }
        }
        // An open directory cannot be removed on Windows.
        drop(self.dir);
        if remove_empty(&self.parent, &self.name, &self.id)? {
            reached(Moment::StageCleared)?;
            after.records.write_left(left)?;
            reached(Moment::Ended)?;
        }
        Ok(())
    }
}

const fn changes(plan: SkillPlan) -> bool {
    matches!(
        plan,
        SkillPlan::Install | SkillPlan::Update | SkillPlan::Remove
    )
}

/// What this run did to one skill. A skill that is absent was not attempted.
#[derive(Default)]
struct Attempt {
    /// The new copy has its name, or may have it.
    published: bool,
    /// Every move is done, and AIRK found the result that it wanted.
    done: bool,
    error: Option<SkillRefusal>,
    /// A rename is done, and the disk did not confirm it.
    not_durable: Option<String>,
}

type Attempts = BTreeMap<String, Attempt>;

impl Attempt {
    fn rename(
        &mut self,
        (from, name): (&Place, &str),
        (to, target): (&Place, &str),
        permitted: Permitted<'_>,
    ) -> Result<()> {
        if let Some(fault) = rename(from, name, to, target, permitted)? {
            self.not_durable.get_or_insert(format!("{fault:#}"));
        }
        Ok(())
    }
}

struct Writer<'a> {
    scene: &'a Scene<'a>,
    stage: &'a Stage,
    /// Absent until this run creates the personal folder.
    skills: Option<Place>,
    /// The last folder that this run created on the way to it.
    created: Option<String>,
    permitted: Permitted<'a>,
}

impl Writer<'_> {
    fn change(mut self, plan: &Plan<'_>) -> Result<Attempts, SkillRefusal> {
        let mut attempts = Attempts::new();
        for (plan, seen) in plan.steps.iter().filter(|(plan, _)| changes(*plan)) {
            let mut attempt = Attempt::default();
            let result = self.change_one(*plan, seen, &mut attempt);
            // A receipt that stays by a fault names one object and its files.
            // No other copy can pass for it.
            let _ = self.tidy(*plan, &seen.row.name);
            match result {
                Ok(()) => {}
                // Nothing of this skill is visible yet.
                Err(error) if error.is::<AccessEnded>() => {
                    if attempts.is_empty() {
                        return Err(access_ended(self.created.as_deref()));
                    }
                    break;
                }
                Err(error) => attempt.error = Some(refusal(error)),
            }
            let stop = attempt.error.is_some() || attempt.not_durable.is_some();
            attempts.insert(seen.row.name.clone(), attempt);
            if stop {
                break;
            }
        }
        Ok(attempts)
    }

    fn change_one(&mut self, plan: SkillPlan, seen: &Seen, attempt: &mut Attempt) -> Result<()> {
        reached(Moment::BeforeChange)?;
        let name = seen.row.name.as_str();
        require_same(&self.live(name), &seen.entry)?;
        let copy = self.stage.copies.get(name);
        if let Some(copy) = copy {
            require_same_copy(&look(&self.stage.dir, &new_name(name)), copy)?;
            self.scene.records.write(&Receipt::new(
                &self.scene.path(),
                name,
                Installed::of_release(self.scene.of.catalog, name, copy)?,
                // An install after a stopped update can stop as well.
                seen.copy().or_else(|| seen.replacing().cloned()),
            ))?;
            reached(Moment::ReceiptWritten)?;
        }
        let skills = self.personal_folder()?;
        if plan == SkillPlan::Install {
            self.publish(&skills, name, copy, self.permitted, attempt)?;
        } else {
            let old = old_name(name);
            attempt.rename((&skills, name), (&self.stage.dir, &old), self.permitted)?;
            // From here on the skill is finished, whatever the session does.
            let moved = object(&self.stage.dir, &old);
            let rest = self.finish(&skills, seen, copy, attempt);
            let is_moved = || moved.is_some() && object(&self.stage.dir, &old) == moved;
            if rest.is_err() && !attempt.published && is_moved() {
                // Back to its name, if that is still free. Otherwise, and when
                // the object cannot be told, it stays in the staging folder,
                // which stays listed.
                let _ = attempt.rename((&self.stage.dir, &old), (&skills, name), &|| true);
            }
            rest?;
        }
        attempt.done = true;
        Ok(reached(Moment::Changed)?)
    }

    fn live(&self, name: &str) -> Entry {
        self.skills
            .as_ref()
            .map_or(Entry::Missing, |skills| look(skills, name))
    }

    /// Let the receipt describe the copy that is there, and only that one.
    fn tidy(&self, plan: SkillPlan, name: &str) -> Result<()> {
        let records = &self.scene.records;
        let Proof::Receipt(receipt) = records.proof(name) else {
            return Ok(());
        };
        let copy = match &self.live(name) {
            // What cannot be read now may still be the recorded copy.
            Entry::Unreadable | Entry::WritableByOthers => return Ok(()),
            // The next update offers to install this skill again.
            Entry::Missing if plan != SkillPlan::Remove && receipt.previous.is_some() => {
                return Ok(());
            }
            Entry::Folder(contents) => receipt.of(contents),
            Entry::Missing | Entry::Linked | Entry::NotAFolder => None,
        };
        match copy {
            None => records.forget(name),
            Some(_) if receipt.previous.is_none() => Ok(()),
            Some(copy) => {
                records.write(&Receipt::new(&self.scene.path(), name, copy.clone(), None))
            }
        }
    }

    /// The old copy is aside. Check it, and put the new one in its place.
    fn finish(
        &self,
        skills: &Place,
        seen: &Seen,
        copy: Option<&Contents>,
        attempt: &mut Attempt,
    ) -> Result<()> {
        reached(Moment::MovedAside)?;
        let name = seen.row.name.as_str();
        require_same(&look(&self.stage.dir, &old_name(name)), &seen.entry)?;
        if copy.is_some() {
            self.publish(skills, name, copy, &|| true, attempt)?;
        }
        Ok(())
    }

    fn publish(
        &self,
        skills: &Place,
        name: &str,
        copy: Option<&Contents>,
        permitted: Permitted<'_>,
        attempt: &mut Attempt,
    ) -> Result<()> {
        let copy = copy.ok_or_else(|| anyhow::anyhow!("{name} has no staged copy"))?;
        let new = new_name(name);
        require_same_copy(&look(&self.stage.dir, &new), copy)?;
        attempt.rename((&self.stage.dir, &new), (skills, name), permitted)?;
        attempt.published = true;
        reached(Moment::Published)?;
        // Whatever stands there now stays, and so does the old copy.
        require_same_copy(&look(skills, name), copy)
    }

    /// The personal folder. Each directory that is missing on the way to it is
    /// a visible change.
    fn personal_folder(&mut self) -> Result<Place> {
        if let Some(skills) = &self.skills {
            return Ok(skills.clone());
        }
        let mut place = self.scene.at.nearest.clone();
        for name in &self.scene.at.missing {
            require_access(self.permitted)?;
            place = place.make(name)?;
            self.created = Some(shown(&place.path));
            reached(Moment::FolderCreated)?;
        }
        self.skills = Some(place.clone());
        Ok(place)
    }
}

/// Something else than what AIRK checked stands there now.
#[derive(Debug)]
struct Replaced;

impl std::fmt::Display for Replaced {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("This skill changed after the review, so AIRK left it as it is.")
    }
}

impl std::error::Error for Replaced {}

fn require_same(now: &Entry, approved: &Entry) -> Result<()> {
    if now == approved {
        Ok(())
    } else {
        Err(Replaced.into())
    }
}

/// The same folder object, with the same files as objects and bytes.
fn require_same_copy(now: &Entry, copy: &Contents) -> Result<()> {
    match now {
        Entry::Folder(now) if now == copy => Ok(()),
        _ => Err(Replaced.into()),
    }
}

fn access_ended(created: Option<&str>) -> SkillRefusal {
    let folder = created.map_or_else(String::new, |path| {
        format!(" AIRK had already created the empty folder {path}.")
    });
    refused(
        "skill_access_ended",
        format!("The session ended before the first change. No skill was changed.{folder}"),
    )
}

fn refusal(error: anyhow::Error) -> SkillRefusal {
    if error.is::<Replaced>() {
        refused("skill_changed", error.to_string())
    } else {
        refused(
            "skill_change_failed",
            format!("This skill could not be changed. A program may have it open: {error:#}"),
        )
    }
}

/// Move one entry to a free name, in one step on every platform. A returned
/// fault means that the move is done and the disk did not confirm it.
fn rename(
    from: &Place,
    name: &str,
    to: &Place,
    target: &str,
    permitted: Permitted<'_>,
) -> Result<Option<anyhow::Error>> {
    let started = Instant::now();
    loop {
        require_access(permitted)?;
        let Err(error) = from
            .dir
            .publish_new_to(OsStr::new(name), &to.dir, OsStr::new(target))
        else {
            break;
        };
        let free = matches!(to.kind(target), Ok(None));
        if !cfg!(windows) || !free || started.elapsed() >= FILE_WAIT {
            return Err(error);
        }
        std::thread::sleep(RETRY);
    }
    let synced = reached(Moment::Renamed)
        .and_then(|()| to.dir.sync_all())
        .and_then(|()| from.dir.sync_all());
    Ok(synced.err().map(Into::into))
}

/// A change needs both: AIRK's own completed move, and its result on the disk.
fn outcome(
    plan: SkillPlan,
    seen: &Seen,
    attempt: Option<&Attempt>,
) -> (SkillOutcome, Option<SkillRefusal>) {
    let (done, on_disk) = match plan {
        SkillPlan::Unchanged => return (SkillOutcome::Unchanged, None),
        SkillPlan::Kept => return (SkillOutcome::Kept, None),
        SkillPlan::Install => (SkillOutcome::Installed, seen.row.managed),
        SkillPlan::Update => (SkillOutcome::Updated, seen.row.managed),
        SkillPlan::Remove => (SkillOutcome::Removed, seen.entry == Entry::Missing),
    };
    let Some(attempt) = attempt else {
        return (SkillOutcome::Pending, None);
    };
    if attempt.done && on_disk {
        let fault = attempt.not_durable.as_ref().map(|fault| {
            refused(
                "skill_not_durable",
                format!(
                    "This skill did change, but the disk did not confirm it. List the skills again after a restart: {fault}"
                ),
            )
        });
        return (done, fault);
    }
    let error = attempt.error.clone();
    (
        SkillOutcome::Failed,
        Some(error.unwrap_or_else(|| refused("skill_changed", Replaced.to_string()))),
    )
}

fn answer(
    scene: &Scene<'_>,
    action: SkillAction,
    selected: &[(SkillPlan, String)],
    attempts: &Attempts,
) -> SkillResult {
    let mut counts = SkillOutcomeCounts::default();
    let results: Vec<_> = selected
        .iter()
        .map(|(plan, name)| {
            let seen = scene.skill(name);
            let (outcome, error) = outcome(*plan, &seen, attempts.get(name));
            *match outcome {
                SkillOutcome::Installed => &mut counts.installed,
                SkillOutcome::Updated => &mut counts.updated,
                SkillOutcome::Removed => &mut counts.removed,
                SkillOutcome::Unchanged => &mut counts.unchanged,
                SkillOutcome::Kept => &mut counts.kept,
                SkillOutcome::Failed => &mut counts.failed,
                SkillOutcome::Pending => &mut counts.pending,
            } += 1;
            SkillOutcomeRow {
                outcome,
                error,
                skill: seen.row,
            }
        })
        .collect();
    let requested = if action == SkillAction::Remove {
        SkillState::Missing
    } else {
        SkillState::Current
    };
    let complete = counts.failed == 0
        && counts.pending == 0
        && results.iter().all(|row| row.skill.state == requested);
    let confirmed = results.iter().all(|row| row.error.is_none());
    SkillResult {
        action,
        release: scene.of.catalog.release.into(),
        destination: scene.destination(),
        results,
        counts,
        complete,
        checks: checks(complete && confirmed && scene.left.is_empty()),
        left_behind: scene.left.clone(),
    }
}
