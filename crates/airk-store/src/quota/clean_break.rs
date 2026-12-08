// SPDX-License-Identifier: Apache-2.0
//! Typed, noncreating census of the native quota metadata retired by a clean break.
use super::*;
use crate::store_fs::{SetupDirectory, SetupFileMode};
use airk_core::service::ProjectRegistration;
use std::{collections::BTreeSet, ffi::OsStr};

#[derive(Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct MalformedReservation(PathBuf);

impl std::fmt::Display for MalformedReservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "clean_break_reservation_invalid_json: ignored quota credit in {:?}",
            self.0
        )
    }
}

#[derive(Default)]
pub(crate) struct CleanBreakInventory {
    pub files: Vec<(Vec<String>, u64, bool)>,
    pub directories: Vec<Vec<String>>,
    pub staging: BTreeMap<airk_core::service::ProjectBinding, BTreeSet<PathBuf>>,
    pub malformed_reservations: BTreeSet<MalformedReservation>,
}
impl CleanBreakInventory {
    pub(crate) fn file(&mut self, path: &[&str], maximum: u64, lock: bool) {
        self.files.push((
            path.iter().map(|value| (*value).into()).collect(),
            maximum,
            lock,
        ));
    }
    pub(crate) fn directory(&mut self, path: &[&str]) {
        self.directories
            .push(path.iter().map(|value| (*value).into()).collect());
    }
}
pub(crate) fn missing(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<io::Error>()
        .is_some_and(|error| error.kind() == io::ErrorKind::NotFound)
}

/// Whole-root reset validates credit ownership without converting old operations
/// into successful or terminal work. Native callers separately prove complete
/// logical absence and hold every existing advisory before discarding the rows.
pub(crate) fn clean_break_inventory(
    root: &SetupDirectory,
    data: &Path,
    registrations: &[ProjectRegistration],
) -> Result<CleanBreakInventory> {
    let known = registrations
        .iter()
        .filter(|row| Path::new(&row.data_root) == data)
        .map(|row| row.collection.as_str())
        .collect::<BTreeSet<_>>();
    let control = match root.open_dir(OsStr::new(".quota-1.4")) {
        Ok(directory) => directory,
        Err(error) if missing(&error) => return Ok(CleanBreakInventory::default()),
        Err(error) => return Err(error),
    };
    ensure!(
        control.identity()?.0 == root.identity()?.0,
        "quota cleanup crosses filesystem"
    );
    let mut result = CleanBreakInventory::default();
    result.directory(&[".quota-1.4"]);
    for (count, name) in control.entries()?.enumerate() {
        ensure!(count < 5, "unknown clean-break quota metadata");
        let name = name?;
        let text = name.to_str().context("invalid quota metadata name")?;
        match text {
            "ledger.lock" => {
                ensure!(
                    control
                        .open_file(&name, SetupFileMode::Read)?
                        .metadata()?
                        .len()
                        == 0,
                    "unknown quota ledger lock"
                );
                result.file(&[".quota-1.4", text], 0, true);
            }
            pending if scratch_name(pending, "policy-") => {
                result.file(&[".quota-1.4", pending], POLICY_MAX, false);
            }
            "policy.json" => {
                let policy: QuotaPolicy =
                    serde_json::from_slice(&control.read_file(&name, POLICY_MAX)?)?;
                policy.validate()?;
                ensure!(
                    policy
                        .collections
                        .keys()
                        .all(|name| known.contains(name.as_str())),
                    "foreign clean-break quota policy collection"
                );
                result.file(&[".quota-1.4", text], POLICY_MAX, false);
            }
            "reservations" => {
                let records = control.open_dir(&name)?;
                ensure!(
                    records.identity()?.0 == root.identity()?.0,
                    "reservation cleanup crosses filesystem"
                );
                result.directory(&[".quota-1.4", text]);
                let mut published = Vec::new();
                let mut leases = BTreeSet::new();
                for (count, name) in records.entries()?.enumerate() {
                    ensure!(
                        count < MAX_RESERVATIONS * 2 + 2,
                        "excessive clean-break reservations"
                    );
                    let name = name?;
                    let value = name.to_str().context("invalid reservation name")?;
                    let kind = ReservationEntry::classify(value)?;
                    if kind != ReservationEntry::Record {
                        // A process may stop before publishing a record, or after
                        // removing it but before removing its empty lease.
                        let file = records.open_file(&name, SetupFileMode::Read)?;
                        ensure!(
                            file.metadata()?.len() <= kind.maximum(),
                            "invalid reservation scratch or lease"
                        );
                        if kind == ReservationEntry::Lease {
                            leases.insert(value.to_owned());
                        }
                        result.file(
                            &[".quota-1.4", text, value],
                            kind.maximum(),
                            kind == ReservationEntry::Lease,
                        );
                    } else {
                        let bytes = records.read_file(&name, RECORD_MAX)?;
                        result.file(&[".quota-1.4", text, value], RECORD_MAX, false);
                        let Ok(record) = serde_json::from_slice::<Record>(&bytes) else {
                            // A pre-atomic writer could die before granting credit.
                            // Keep its exact file in the retirement census, without
                            // deriving any collection or staging authority from it.
                            result.malformed_reservations.insert(MalformedReservation(
                                data.join(".quota-1.4").join(text).join(value),
                            ));
                            continue;
                        };
                        ensure!(
                            record.bytes > 0
                                && (record.collection.is_empty()
                                    || known.contains(record.collection.as_str())),
                            "foreign clean-break reservation credit"
                        );
                        if !record.collection.is_empty() {
                            let registration = registrations
                                .iter()
                                .find(|row| {
                                    Path::new(&row.data_root) == data
                                        && row.collection == record.collection
                                })
                                .context("reservation staging registration missing")?;
                            let quota = Quota {
                                root: data.to_path_buf(),
                                namespace: Namespace::Service,
                            };
                            let stage = staging_path(
                                &quota,
                                &record.collection,
                                &data.join(".quota-1.4/reservations").join(value),
                            )?;
                            result
                                .staging
                                .entry(registration.binding)
                                .or_default()
                                .insert(stage);
                        }
                        published.push(format!("{value}.lease"));
                    }
                }
                ensure!(
                    published.iter().all(|lease| leases.contains(lease)),
                    "published reservation without its lease is preserved"
                );
            }
            "current-grants" => {
                let records = control.open_dir(&name)?;
                ensure!(
                    records.identity()?.0 == root.identity()?.0,
                    "current grants cross filesystem"
                );
                result.directory(&[".quota-1.4", text]);
                let mut grants = 0;
                for (count, name) in records.entries()?.enumerate() {
                    ensure!(
                        count < MAX_RESERVATIONS * 2 + 2,
                        "excessive clean-break current grant entries"
                    );
                    let name = name?;
                    let grant_name = name.to_str().context("invalid current grant name")?;
                    if current::is_scratch(grant_name) {
                        result.file(&[".quota-1.4", text, grant_name], RECORD_MAX, false);
                        continue;
                    }
                    ensure!(
                        grants < MAX_RESERVATIONS,
                        "excessive clean-break current grants"
                    );
                    grants += 1;
                    let bytes = records.read_file(&name, RECORD_MAX)?;
                    let row = current::decode_inventory_record(&name, &bytes)?;
                    ensure!(
                        known.contains(row.record.collection.as_str()),
                        "foreign clean-break current credit"
                    );
                    result.file(&[".quota-1.4", text, grant_name], RECORD_MAX, false);
                }
            }
            _ => anyhow::bail!("unresolved or unknown quota metadata is preserved: {text}"),
        }
    }
    Ok(result)
}
