// SPDX-License-Identifier: Apache-2.0
//! What stands in the folder now, what an operation would do about it, and
//! the identity that binds an approval to both.
use super::{
    PersonalSkills,
    locate::{Located, locate, unavailable},
    lock,
    records::{Installed, Proof, Records},
    refused,
    tree::{Entry, Place, look, package},
};
use airk_core::{
    identity::{Sha256Digest, framed_digest},
    personal_skills::{
        SkillAction, SkillChange, SkillChecks, SkillClient, SkillDestination, SkillFact,
        SkillFolder, SkillFolderSource, SkillOperation, SkillOtherCopy, SkillPlan, SkillPlanCounts,
        SkillPrecedence, SkillReason, SkillRefusal, SkillReview, SkillRow, SkillSelection,
        SkillState,
    },
    skill_catalog::SkillNameRefused,
};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

const REVIEW_LASTS_MS: u64 = 60 * 60 * 1000;

/// AIRK can judge only the files. The other two facts show in the client.
pub(super) fn checks(files_settled: bool) -> SkillChecks {
    SkillChecks {
        files: if files_settled {
            SkillFact::Verified
        } else {
            SkillFact::NeedsReview
        },
        client_discovery: SkillFact::NotObserved,
        verified_read: SkillFact::NotObserved,
    }
}

/// One personal folder and its records, at one moment.
pub(super) struct Scene<'a> {
    pub of: &'a PersonalSkills<'a>,
    asked: SkillFolder,
    chosen_by: SkillFolderSource,
    pub home: Place,
    pub at: Located,
    readers: Vec<SkillClient>,
    /// The other folders that this client reads and that exist.
    others: Vec<(Place, SkillPrecedence)>,
    /// The other folders of this client that AIRK does not look into.
    not_checked: Vec<String>,
    pub records: Records,
    /// The staging folders of this and earlier runs that still stand.
    pub left: Vec<String>,
}

/// One skill as it stands.
pub(super) struct Seen {
    pub row: SkillRow,
    pub proof: Proof,
    pub entry: Entry,
}

impl Seen {
    /// AIRK's own unchanged copy, as its receipt describes it.
    pub fn copy(&self) -> Option<Installed> {
        match (&self.proof, &self.entry) {
            (Proof::Receipt(receipt), Entry::Folder(contents)) if self.row.managed => {
                receipt.of(contents).cloned()
            }
            _ => None,
        }
    }

    /// The copy that an update was replacing when it stopped.
    pub fn replacing(&self) -> Option<&Installed> {
        match &self.proof {
            Proof::Receipt(receipt) => receipt.previous.as_ref(),
            Proof::None | Proof::Unreadable => None,
        }
    }
}

impl<'a> Scene<'a> {
    pub fn observe(of: &'a PersonalSkills<'_>, asked: SkillFolder) -> Result<Self, SkillRefusal> {
        let profile = &of.profile;
        let (path, chosen_by) = profile.folder(asked.client, asked.shared)?;
        let mut handles = airk_process::directory::DirectoryHandles::default();
        let home = locate(&profile.home, &mut handles)?;
        if !home.missing.is_empty() {
            return Err(refused(
                "skill_folder_unavailable",
                format!("Your profile folder {} does not exist.", shown(&home.path)),
            ));
        }
        let home = home.nearest;
        let at = locate(&path, &mut handles)?;
        at.require_unshared(&home)?;
        let same = |other: &Located| other.path == at.path;
        let mut looked_at = BTreeMap::new();
        let mut is_this = |path: PathBuf| {
            *looked_at.entry(path).or_insert_with_key(|path| {
                locate(path, &mut handles).is_ok_and(|other| same(&other))
            })
        };
        let readers = SkillClient::ALL
            .into_iter()
            .filter(|client| {
                let mut folders = profile.read_by(*client).into_iter();
                folders.any(|(path, _)| is_this(path))
            })
            .collect();
        let mut others = Vec::new();
        let mut not_checked = Vec::new();
        for (path, wins) in profile.read_by(asked.client) {
            // A folder that is missing has no copy, whoever could create one.
            match locate(&path, &mut handles) {
                Ok(other) if same(&other) || !other.missing.is_empty() => {}
                Ok(other) if other.require_unshared(&home).is_ok() => {
                    others.push((other.nearest, wins));
                }
                _ => not_checked.push(shown(&path)),
            }
        }
        let records = Records::open(&of.state, &shown(&at.path)).map_err(records_unusable)?;
        let left = records.left().map_err(records_unusable)?;
        Ok(Self {
            of,
            asked,
            chosen_by,
            home,
            at,
            readers,
            others,
            not_checked,
            records,
            left,
        })
    }

    pub fn path(&self) -> String {
        shown(&self.at.path)
    }

    pub fn destination(&self) -> SkillDestination {
        SkillDestination {
            client: self.asked.client,
            shared: self.asked.shared,
            path: self.path(),
            chosen_by: self.chosen_by,
            exists: self.at.missing.is_empty(),
            readers: self.readers.clone(),
            not_checked: self.not_checked.clone(),
        }
    }

    /// The folder itself, if it exists.
    pub fn skills(&self) -> Option<&Place> {
        self.at.missing.is_empty().then_some(&self.at.nearest)
    }

    /// The directory for a staging folder. It is on the same file system as
    /// the personal folder, and outside of it.
    pub fn stage_parent(&self) -> Result<Place, SkillRefusal> {
        let nearest = &self.at.nearest;
        match (self.skills(), nearest.path.parent()) {
            (Some(_), Some(parent)) => {
                Place::open(parent).map_err(|error| unavailable(parent, &error))
            }
            _ => Ok(nearest.clone()),
        }
    }

    /// Every skill of this release and every other skill with a receipt.
    pub fn every_name(&self) -> Result<Vec<String>, SkillRefusal> {
        let catalog = self.of.catalog;
        let mut names: Vec<_> = catalog.skills.iter().map(|s| s.name.clone()).collect();
        let recorded = self.records.names().map_err(records_unusable)?;
        names.extend(
            recorded
                .into_iter()
                .filter(|name| catalog.skill(name).is_err()),
        );
        Ok(names)
    }

    pub fn require_known(&self, name: &str) -> Result<(), SkillRefusal> {
        match self.of.catalog.skill(name) {
            Err(SkillNameRefused::Unknown)
                if matches!(self.records.proof(name), Proof::Receipt(_)) =>
            {
                Ok(())
            }
            other => released(other),
        }
    }

    /// What stands under the name in the personal folder.
    pub fn live(&self, name: &str) -> Entry {
        self.skills()
            .map_or(Entry::Missing, |skills| look(skills, name))
    }

    pub fn skill(&self, name: &str) -> Seen {
        let entry = self.live(name);
        let proof = self.records.proof(name);
        let row = self.judge(name, &proof, &entry);
        Seen { row, proof, entry }
    }

    fn judge(&self, name: &str, proof: &Proof, entry: &Entry) -> SkillRow {
        let release = self.of.catalog.release;
        let skill = self.of.catalog.skill(name).ok();
        let wanted = skill.map(package);
        let mut row = SkillRow {
            name: name.into(),
            recommended: skill.is_some_and(|skill| skill.recommended),
            state: SkillState::Missing,
            reason: None,
            managed: false,
            installed_release: None,
            files: Vec::new(),
            other_copies: self.other_copies(name),
        };
        let mut without_files = |state, reason| {
            row.state = state;
            row.reason = Some(reason);
        };
        let contents = match entry {
            Entry::Folder(contents) => contents,
            Entry::Missing => return row,
            Entry::Linked => {
                without_files(SkillState::Unsupported, SkillReason::Linked);
                return row;
            }
            Entry::Unreadable => {
                without_files(SkillState::Unsupported, SkillReason::Unreadable);
                return row;
            }
            Entry::WritableByOthers => {
                without_files(SkillState::Unsupported, SkillReason::WritableByOthers);
                return row;
            }
            Entry::NotAFolder => {
                without_files(SkillState::Conflicting, SkillReason::NotAFolder);
                return row;
            }
        };
        let copy = match proof {
            Proof::Receipt(receipt) => receipt.of(contents),
            Proof::None | Proof::Unreadable => None,
        };
        row.managed = copy.is_some_and(|copy| copy.unchanged(contents));
        row.installed_release = copy.map(|copy| copy.release.clone());
        let is_release = wanted.as_ref().is_some_and(|files| contents.equals(files));
        // The receipt is judged first. Equal files alone decide only for a copy
        // without one.
        (row.state, row.reason) = match copy {
            Some(copy) if !row.managed => {
                row.files = contents.differences(&copy.files);
                (SkillState::Modified, None)
            }
            Some(_) if wanted.is_none() => {
                (SkillState::Unsupported, Some(SkillReason::NotInRelease))
            }
            Some(copy) if newer(&copy.release, release) => {
                (SkillState::Unsupported, Some(SkillReason::NewerRelease))
            }
            Some(_) if is_release => (SkillState::Current, None),
            Some(_) => (SkillState::Older, None),
            None if is_release => (SkillState::Current, None),
            None => {
                row.files = wanted.map_or_else(Vec::new, |files| contents.differences(&files));
                let reason = if *proof == Proof::Unreadable {
                    SkillReason::ReceiptUnreadable
                } else {
                    SkillReason::NoReceipt
                };
                (SkillState::Conflicting, Some(reason))
            }
        };
        row
    }

    fn other_copies(&self, name: &str) -> Vec<SkillOtherCopy> {
        self.others
            .iter()
            .filter(|(folder, _)| folder.kind(name).is_ok_and(|kind| kind.is_some()))
            .map(|(folder, wins)| SkillOtherCopy {
                path: shown(&folder.path.join(name)),
                wins: *wins,
            })
            .collect()
    }

    /// Whether an AIRK program of this account is changing skills now.
    pub fn running(&self) -> Result<bool, SkillRefusal> {
        lock::is_held(&self.home).map_err(|error| {
            refused(
                "skill_folder_unavailable",
                format!(
                    "AIRK cannot tell whether another AIRK program is changing skills: {error:#}"
                ),
            )
        })
    }

    pub fn plan<'s>(&'s self, operation: &'s SkillOperation) -> Result<Plan<'s>, SkillRefusal> {
        if let SkillSelection::Names { names } = &operation.selection {
            let distinct: BTreeSet<_> = names.iter().collect();
            if names.is_empty() || distinct.len() != names.len() {
                return Err(refused(
                    "skill_selection_invalid",
                    "Name each skill once, or choose all or the recommended skills.",
                ));
            }
            for name in names {
                if operation.action == SkillAction::Install {
                    released(self.of.catalog.skill(name))?;
                } else {
                    self.require_known(name)?;
                }
            }
        }
        let named = matches!(operation.selection, SkillSelection::Names { .. });
        let steps = self
            .select(operation)?
            .iter()
            .map(|name| {
                let seen = self.skill(name);
                (
                    decide(operation.action, &seen, self.of.catalog.skill(name).is_ok()),
                    seen,
                )
            })
            // `all` updates and removes what is there. A folder that the user
            // deleted is not there, even if its receipt is.
            .filter(|(plan, seen)| {
                *plan == SkillPlan::Install
                    || operation.action == SkillAction::Install
                    || named
                    || seen.row.state != SkillState::Missing
            })
            .collect();
        Ok(Plan {
            scene: self,
            operation,
            steps,
        })
    }

    fn select(&self, operation: &SkillOperation) -> Result<Vec<String>, SkillRefusal> {
        let catalog = self.of.catalog;
        let install = operation.action == SkillAction::Install;
        if let SkillSelection::Names { names } = &operation.selection {
            return Ok(names.clone());
        }
        let mut names = self.every_name()?;
        names.retain(|name| {
            let skill = catalog.skill(name);
            let there = if install {
                skill.is_ok()
            } else {
                self.records.proof(name) != Proof::None
            };
            there
                && (operation.selection == SkillSelection::All {}
                    || skill.is_ok_and(|skill| skill.recommended))
        });
        Ok(names)
    }
}

fn decide(action: SkillAction, seen: &Seen, released: bool) -> SkillPlan {
    match (action, seen.row.state) {
        (SkillAction::Install, SkillState::Missing) => SkillPlan::Install,
        // The user asked for this update once, and it stopped in between.
        (SkillAction::Update, SkillState::Missing) if released && seen.replacing().is_some() => {
            SkillPlan::Install
        }
        (SkillAction::Install | SkillAction::Update, SkillState::Current)
        | (SkillAction::Remove, SkillState::Missing) => SkillPlan::Unchanged,
        (SkillAction::Update, SkillState::Older) => SkillPlan::Update,
        (SkillAction::Remove, _) if seen.row.managed => SkillPlan::Remove,
        _ => SkillPlan::Kept,
    }
}

pub(super) struct Plan<'a> {
    scene: &'a Scene<'a>,
    operation: &'a SkillOperation,
    pub steps: Vec<(SkillPlan, Seen)>,
}

impl Plan<'_> {
    pub fn writes(&self) -> bool {
        self.steps
            .iter()
            .any(|(plan, _)| !matches!(plan, SkillPlan::Unchanged | SkillPlan::Kept))
    }

    pub fn review(self, now_unix_ms: u64) -> Result<SkillReview, SkillRefusal> {
        let mut review = self.shown(now_unix_ms.saturating_add(REVIEW_LASTS_MS))?;
        let digest = self.digest(&review)?;
        review.request_id = format!("skl_{:016x}{digest}", review.expires_at_unix_ms);
        Ok(review)
    }

    /// Everything that the user sees, without the identity.
    fn shown(&self, expires_at_unix_ms: u64) -> Result<SkillReview, SkillRefusal> {
        let mut counts = SkillPlanCounts::default();
        for (plan, _) in &self.steps {
            *match plan {
                SkillPlan::Install => &mut counts.install,
                SkillPlan::Update => &mut counts.update,
                SkillPlan::Remove => &mut counts.remove,
                SkillPlan::Unchanged => &mut counts.unchanged,
                SkillPlan::Kept => &mut counts.kept,
            } += 1;
        }
        Ok(SkillReview {
            request_id: String::new(),
            expires_at_unix_ms,
            action: self.operation.action,
            release: self.scene.of.catalog.release.into(),
            destination: self.scene.destination(),
            changes: self
                .steps
                .iter()
                .map(|(plan, seen)| SkillChange {
                    plan: *plan,
                    skill: seen.row.clone(),
                })
                .collect(),
            counts,
            confirm: self.confirm().map(Into::into),
            left_behind: self.scene.left.clone(),
        })
    }

    /// What the user must type.
    fn confirm(&self) -> Option<&'static str> {
        (self.operation.action == SkillAction::Remove).then(|| self.operation.client.id())
    }

    /// Everything that the user saw, and everything it depends on.
    fn digest(&self, shown_to_user: &SkillReview) -> Result<Sha256Digest, SkillRefusal> {
        let scene = self.scene;
        let account = crate::endpoint::caller_identity().map_err(records_unusable)?;
        let nearest = scene
            .at
            .nearest
            .id()
            .map_err(|error| refused("skill_folder_unavailable", format!("{error:#}")))?;
        let steps: Vec<_> = self
            .steps
            .iter()
            .map(|(_, seen)| {
                let entry = match &seen.entry {
                    Entry::Folder(contents) => contents.stamp(),
                    other => json!(format!("{other:?}")),
                };
                let proof = match &seen.proof {
                    Proof::Receipt(receipt) => json!(receipt),
                    other => json!(format!("{other:?}")),
                };
                let package = scene.of.catalog.skill(&seen.row.name).ok().map(package);
                json!([entry, proof, package])
            })
            .collect();
        let bound = json!([
            shown_to_user,
            account.to_string(),
            shown(&scene.of.state),
            self.operation,
            nearest,
            steps,
        ]);
        Ok(framed_digest(
            b"airk.personal-skills.review/1",
            &[bound.to_string().as_bytes()],
        ))
    }

    /// The identity of these facts, with the expiry of the user's approval.
    fn facts(&self, id: &RequestId) -> Result<Sha256Digest, SkillRefusal> {
        self.digest(&self.shown(id.expires_at_unix_ms)?)
    }

    /// Whether this is still the change that the user approved.
    pub fn approve(
        &self,
        id: &RequestId,
        confirm: Option<&str>,
        now_unix_ms: u64,
    ) -> Result<(), SkillRefusal> {
        id.require_current(now_unix_ms)?;
        if self.facts(id)?.to_string() != id.digest {
            return Err(refused(
                "review_changed",
                "Something is different from this review. This change was not made. Review it again.",
            ));
        }
        if confirm != self.confirm() {
            return Err(refused(
                "confirmation_mismatch",
                match self.confirm() {
                    Some(client) => format!(
                        "A removal must be confirmed with the client's name, {client}. This change was not made."
                    ),
                    None => "Only a removal takes a confirmation. This change was not made.".into(),
                },
            ));
        }
        Ok(())
    }
}

pub(super) struct RequestId {
    expires_at_unix_ms: u64,
    digest: String,
}

impl RequestId {
    pub fn require_current(&self, now_unix_ms: u64) -> Result<(), SkillRefusal> {
        if now_unix_ms < self.expires_at_unix_ms {
            return Ok(());
        }
        Err(refused(
            "review_expired",
            "This review is too old. This change was not made. Review it again.",
        ))
    }

    pub fn parse(text: &str) -> Result<Self, SkillRefusal> {
        let parse = || {
            let digits = text.strip_prefix("skl_")?;
            let plain = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
            if digits.len() != 80 || !digits.bytes().all(plain) {
                return None;
            }
            let (expiry, digest) = digits.split_at(16);
            Some(Self {
                expires_at_unix_ms: u64::from_str_radix(expiry, 16).ok()?,
                digest: digest.into(),
            })
        };
        parse().ok_or_else(|| {
            refused(
                "invalid_request_id",
                "This is not the identity of a skill review.",
            )
        })
    }
}

pub(super) fn records_unusable(error: anyhow::Error) -> SkillRefusal {
    refused(
        "skill_receipt_unreadable",
        format!("AIRK's own records of the installed skills cannot be used: {error:#}"),
    )
}

pub(super) fn shown(path: &Path) -> String {
    path.display().to_string()
}

fn released<T>(skill: Result<T, SkillNameRefused>) -> Result<(), SkillRefusal> {
    skill
        .map(|_| ())
        .map_err(|error| refused(error.code(), error.to_string()))
}

/// Whether release `left` came after release `right`.
fn newer(left: &str, right: &str) -> bool {
    let numbers = |release: &str| -> Vec<u64> {
        release
            .split(['.', '-', '+'])
            .map_while(|part| part.parse().ok())
            .collect()
    };
    numbers(left) > numbers(right)
}
