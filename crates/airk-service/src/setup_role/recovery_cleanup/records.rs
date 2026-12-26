// SPDX-License-Identifier: Apache-2.0
//! Proof and retirement of records of the just-completed Remove everything.

use super::*;
use crate::setup_role::kept;
use airk_core::install_record::{
    MAX_POINTER_BYTES, MAX_RECORD_BYTES, MAX_SETUP_RECEIPT_BYTES, Refusal, canonical,
    payload_inventory::{MAX_INVENTORY_BYTES, PayloadInventory},
    setup_recovery::{MAX_RECOVERY_BYTES, active::Target},
};
use airk_ipc::private_record::{read_private_at, remove_private_at};

const HISTORY: &str = "setup-history";
const OPERATIONS: &str = "removal-operations";
const INVENTORY: &str = "payload-inventory.json";
const COPY: &str = "recovery-program";
const PRIOR: &str = "prior-inventories";
const FAILURES: &str = "failures";

fn optional_dir(parent: &OpenedDirectory, name: &str) -> Result<Option<OpenedDirectory>> {
    match parent.entry_kind(OsStr::new(name)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Ok(EntryKind::Directory) => open_dir(parent, OsStr::new(name)).map(Some),
        Ok(_) => anyhow::bail!("unexpected item named {name}"),
        Err(error) => Err(error.into()),
    }
}

pub(in crate::setup_role) fn retire_records(
    pointer: &Path,
    active: &ActiveSetup,
    kept_recovery: bool,
    notices: &mut Vec<Notice>,
) -> Result<()> {
    let Target::Remove { .. } = &active.target else {
        return Ok(());
    };
    let authority_path = pointer.parent().context("install authority missing")?;
    let authority = observed_directory(authority_path)?;
    require_private_directory_handle(authority.as_file())?;
    ensure!(
        transaction::native(&authority)? == active.authority_root,
        "installation authority changed"
    );
    ensure!(
        active.stage == Stage::Settled
            && transaction::read_active(pointer)?.is_some_and(|(observed, _)| observed == *active),
        "settled removal changed before record cleanup"
    );
    ensure!(
        matches!(std::fs::symlink_metadata(pointer), Err(error) if error.kind() == io::ErrorKind::NotFound),
        "an installation pointer still exists"
    );
    ensure!(
        !kept_recovery,
        "a retained setup folder may still need its receipt"
    );

    let history = optional_dir(&authority, HISTORY)?;
    let archived = read_history(history.as_ref(), active)?;
    let (related, keeps) = settlements(active, &archived)?;
    for (record, _) in &archived {
        if matches!(record.validate(), Err(Refusal::UnknownSchema))
            && !kept::same_storage(&active.operation.locations, &record.operation.locations)
            && !keeps
                .iter()
                .any(|keep| keep.operation.operation_id == record.operation.operation_id)
        {
            notices.push(Notice::keep(
                authority_path
                    .join(HISTORY)
                    .join(format!("{}.json", record.operation.operation_id)),
                None,
                "Setup kept this record from an earlier installation that used other folders.",
            ));
        }
    }
    for keep in keeps {
        kept::require_apart(
            &active.operation.locations,
            std::slice::from_ref(&keep.operation.locations),
        )?;
        let data = &keep.operation.locations.data;
        notices.push(Notice::keep(
            authority_path.join(HISTORY).join(format!("{}.json", keep.operation.operation_id)),
            None,
            format!("Setup kept this record because an earlier uninstall kept indexes and settings in {data}."),
        ));
    }
    let owner = transaction::Owner::observe(pointer)?.context("settled removal owner missing")?;
    let state_path = Path::new(&active.operation.locations.state);
    let state = owner.pinned_root("state")?;
    ensure!(
        state.is_some()
            || matches!(std::fs::symlink_metadata(state_path), Err(error) if error.kind() == io::ErrorKind::NotFound),
        "the removed installation's state could not be verified"
    );
    let setup = state
        .as_ref()
        .map(|state| optional_dir(state, "setup"))
        .transpose()?
        .flatten();
    let current_name = format!("{}.json", active.operation.operation_id);
    let state_plan = setup
        .as_ref()
        .map(|setup| check_state(pointer, setup, active, &related, &current_name))
        .transpose()?;
    let operations = optional_dir(&authority, OPERATIONS)?;
    let kits = operations
        .as_ref()
        .map(|root| check_removal_operations(root, &authority_path.join(OPERATIONS), &related))
        .transpose()?
        .unwrap_or_default();

    // All candidate records have been inspected. If a deletion now fails,
    // retain the active removal so an older Keep cannot become current.
    if let Some(root) = operations {
        retire_removal_operations(&root, kits, false)?;
        for name in root.entry_names(MAX_ENTRIES)? {
            notices.push(Notice::keep(authority_path.join(OPERATIONS).join(name), None,
                "Setup kept these files because it could not tie them to a finished removal of this installation."));
        }
        remove_empty(&authority, OPERATIONS, root)?;
    }
    let current_receipt = match (&setup, state_plan) {
        (Some(setup), Some(plan)) => apply_previous_state(setup, plan, state_path)?,
        _ => None,
    };
    if let Some(history) = history {
        for record in &related {
            let id = record.operation.operation_id;
            if let Some((_, raw)) = archived
                .iter()
                .find(|(old, _)| old.operation.operation_id == id)
            {
                remove_record_file(
                    &history,
                    &format!("{id}.json"),
                    raw,
                    &authority_path.join(HISTORY),
                )?;
            }
        }
        if !remove_empty(&authority, HISTORY, history)? {
            notices.push(Notice::keep(
                authority_path.join(HISTORY),
                None,
                "Setup kept history from other installations or earlier recovery attempts.",
            ));
        }
    }
    if let (Some(state), Some(setup)) = (state, setup) {
        if let Some(raw) = current_receipt {
            remove_record_file(&setup, &current_name, &raw, &state_path.join("setup"))?;
        }
        remove_empty(&state, "setup", setup)?;
    }
    let active_bytes = canonical(active);
    remove_private_at(&authority, transaction::ACTIVE_FILE, &active_bytes).with_context(|| {
        format!(
            "could not delete {} ({} bytes)",
            authority_path.join(transaction::ACTIVE_FILE).display(),
            active_bytes.len()
        )
    })?;
    authority.sync_all()?;
    Ok(())
}

#[cfg(windows)]
pub(super) fn verified_history(pointer: &Path, active: &ActiveSetup) -> Result<Vec<ActiveSetup>> {
    let authority = observed_directory(pointer.parent().context("install authority missing")?)?;
    require_private_directory_handle(authority.as_file())?;
    ensure!(
        transaction::native(&authority)? == active.authority_root,
        "installation authority changed"
    );
    let history = optional_dir(&authority, HISTORY)?;
    Ok(read_history(history.as_ref(), active)?
        .into_iter()
        .filter_map(|(record, _)| {
            (record.operation.operation_id != active.operation.operation_id).then_some(record)
        })
        .collect())
}

fn read_history(
    directory: Option<&OpenedDirectory>,
    active: &ActiveSetup,
) -> Result<Vec<(ActiveSetup, Vec<u8>)>> {
    let Some(directory) = directory else {
        return Ok(Vec::new());
    };
    let mut records = Vec::new();
    for name in directory.entry_names(MAX_ENTRIES)? {
        if name == "superseded" {
            // Setup's Keep selector does not consult this archive.
            optional_dir(directory, "superseded")?.context("superseded setup history changed")?;
            continue;
        }
        let name = name.to_str().context("setup history has an unknown name")?;
        let id: Incarnation = name
            .strip_suffix(".json")
            .context("setup history has an unknown name")?
            .parse()?;
        let raw = read_private_at(directory, name, MAX_RECOVERY_BYTES)?
            .context("setup history entry changed")?;
        let preview: ActiveSetup = serde_json::from_slice(&raw)?;
        let record = match ActiveSetup::decode(&raw, &preview.operation) {
            Err(Refusal::UnknownSchema) => {
                super::super::settled_predecessor::validate_legacy_bytes(&preview, &raw)
                    .map(|()| preview)
            }
            outcome => outcome,
        }
        .map_err(|error| anyhow::anyhow!("setup history {name}: {}", error.code()))?;
        ensure!(
            record.stage == Stage::Settled
                && record.operation.operation_id == id
                && record.authority_root == active.authority_root,
            "setup history {name} has an unverified owner"
        );
        if id == active.operation.operation_id {
            ensure!(&record == active, "the active and archived removal differ");
        }
        records.push((record, raw));
    }
    Ok(records)
}

fn settlements<'a>(
    active: &'a ActiveSetup,
    archived: &'a [(ActiveSetup, Vec<u8>)],
) -> Result<(Vec<&'a ActiveSetup>, Vec<ActiveSetup>)> {
    let earlier = archived
        .iter()
        .map(|(record, _)| record)
        .filter(|record| record.operation.operation_id != active.operation.operation_id);
    let newest = kept::newest_by_storage(
        earlier
            .clone()
            .cloned()
            .chain(std::iter::once(active.clone()))
            .collect(),
    );
    ensure!(
        !newest.iter().any(|(_, tied)| *tied),
        "setup history has equally recent Keep choices"
    );
    let location = &active.operation.locations;
    let mut related = Vec::new();
    for record in earlier.filter(|record| kept::same_storage(location, &record.operation.locations))
    {
        ensure!(
            record.admitted_unix_ms < active.admitted_unix_ms,
            "a recorded setup for these folders is as recent as this removal"
        );
        related.push(record);
    }
    related.push(active);
    let keeps = newest
        .into_iter()
        .filter_map(|(record, _)| {
            (!kept::same_storage(location, &record.operation.locations)
                && record.kept_installation().is_some())
            .then_some(record)
        })
        .collect();
    Ok((related, keeps))
}

type Files = Vec<(String, Vec<u8>)>;

struct StatePlan {
    receipts: Files,
    current: Option<Vec<u8>>,
    subfolders: Vec<(&'static str, OpenedDirectory, Files)>,
}

fn check_state(
    pointer: &Path,
    setup: &OpenedDirectory,
    active: &ActiveSetup,
    related: &[&ActiveSetup],
    current_name: &str,
) -> Result<StatePlan> {
    let mut receipts = Vec::new();
    let mut current = None;
    let mut subfolders = Vec::new();
    let owns_receipt = |receipt: &airk_core::install_record::SetupReceipt, archived_failure| {
        if let Some(record) = related
            .iter()
            .find(|record| record.operation.operation_id == receipt.operation_id)
        {
            if archived_failure {
                Ok(same_state(&record.operation, &active.operation)
                    && transaction::receipt_matches_owner(record, receipt))
            } else {
                Ok(finished_receipt(
                    receipt,
                    &record.operation,
                    record.operation_sha256,
                ))
            }
        } else {
            transaction::receipt_has_owner(pointer, active, receipt)
        }
    };
    for name in setup.entry_names(MAX_ENTRIES)? {
        let name = name
            .to_str()
            .context("setup records have an unknown name")?;
        if name == PRIOR {
            let root =
                optional_dir(setup, PRIOR)?.context("previous setup inventory folder changed")?;
            let mut files = Vec::new();
            for name in root.entry_names(MAX_ENTRIES)? {
                let name = name
                    .to_str()
                    .context("a previous setup inventory has an unknown name")?;
                record_for_name(name, related)?;
                let raw = read_private_at(&root, name, MAX_INVENTORY_BYTES)?
                    .context("previous setup inventory disappeared")?;
                PayloadInventory::decode(&raw, super::files::digest_bytes(&raw))
                    .context("previous setup inventory is invalid")?;
                files.push((name.to_owned(), raw));
            }
            subfolders.push((PRIOR, root, files));
        } else if name == FAILURES {
            let root =
                optional_dir(setup, FAILURES)?.context("previous setup failure folder changed")?;
            let mut files = Vec::new();
            for name in root.entry_names(MAX_ENTRIES)? {
                let name = name
                    .to_str()
                    .context("a previous setup failure has an unknown name")?;
                let raw = read_private_at(&root, name, MAX_SETUP_RECEIPT_BYTES)?
                    .context("previous setup failure disappeared")?;
                ensure!(
                    transaction::verify_receipt_file(name, &raw, true, |receipt| owns_receipt(
                        receipt, true
                    ))?,
                    "setup failure {name} does not belong to these folders"
                );
                files.push((name.to_owned(), raw));
            }
            subfolders.push((FAILURES, root, files));
        } else {
            let raw = read_private_at(setup, name, MAX_SETUP_RECEIPT_BYTES)?
                .context("setup receipt disappeared")?;
            ensure!(
                transaction::verify_receipt_file(name, &raw, false, |receipt| owns_receipt(
                    receipt, false
                ))?,
                "setup receipt {name} could not be tied to this removal"
            );
            if name == current_name {
                current = Some(raw);
            } else {
                receipts.push((name.to_owned(), raw));
            }
        }
    }
    Ok(StatePlan {
        receipts,
        current,
        subfolders,
    })
}

fn record_for_name<'a>(name: &str, related: &[&'a ActiveSetup]) -> Result<&'a ActiveSetup> {
    let id: Incarnation = name
        .strip_suffix(".json")
        .with_context(|| format!("unrecognized setup record {name}"))?
        .parse()?;
    related
        .iter()
        .copied()
        .find(|record| record.operation.operation_id == id)
        .with_context(|| format!("setup record {name} could not be tied to this removal"))
}

fn remove_record_file(root: &OpenedDirectory, name: &str, raw: &[u8], path: &Path) -> Result<()> {
    remove_private_at(root, name, raw).with_context(|| {
        format!(
            "could not delete {} ({} bytes)",
            path.join(name).display(),
            raw.len()
        )
    })?;
    Ok(())
}

fn apply_previous_state(
    setup: &OpenedDirectory,
    plan: StatePlan,
    state: &Path,
) -> Result<Option<Vec<u8>>> {
    let path = state.join("setup");
    for (folder, root, files) in plan.subfolders {
        for (name, raw) in files {
            remove_record_file(&root, &name, &raw, &path.join(folder))?;
        }
        remove_empty(setup, folder, root)?;
    }
    for (name, raw) in plan.receipts {
        remove_record_file(setup, &name, &raw, &path)?;
    }
    Ok(plan.current)
}

struct RemovalKit {
    name: OsString,
    path: PathBuf,
    snapshot: Snapshot,
}

fn check_removal_operations(
    root: &OpenedDirectory,
    path: &Path,
    related: &[&ActiveSetup],
) -> Result<Vec<RemovalKit>> {
    let mut kits = Vec::new();
    for record in related.iter().filter(|record| {
        matches!(record.target, Target::Remove { .. }) && record.operation.requested_by == "airkctl"
    }) {
        let name = format!("airk-setup-{}", record.operation.operation_id);
        let Some(directory) = optional_dir(root, &name)? else {
            continue;
        };
        let path = path.join(&name);
        let snapshot = check_kit(&directory, record)
            .with_context(|| format!("unverified removal records in {}", path.display()))?;
        kits.push(RemovalKit {
            name: name.into(),
            path,
            snapshot,
        });
    }
    Ok(kits)
}

fn check_kit(root: &OpenedDirectory, record: &ActiveSetup) -> Result<Snapshot> {
    let Target::Remove { installation } = &record.target else {
        anyhow::bail!("not a removal")
    };
    ensure!(
        record.stage == Stage::Settled && record.operation.requested_by == "airkctl",
        "removal did not finish"
    );
    let expected_request = canonical(&record.operation);
    let raw = read_private_at(root, REQUEST, MAX_SETUP_OPERATION_BYTES)?
        .context("saved uninstall request missing")?;
    ensure!(
        raw == expected_request,
        "the saved uninstall request changed"
    );
    let raw_inventory = read_private_at(root, INVENTORY, MAX_INVENTORY_BYTES)?
        .context("saved uninstall inventory missing")?;
    let inventory =
        PayloadInventory::decode(&raw_inventory, record.operation.payload_inventory_sha256)?;
    let mut items = Vec::new();
    for name in root.entry_names(MAX_ENTRIES)? {
        let text = name.to_str().context("unrecognized removal record name")?;
        let relative = PathBuf::from(&name);
        if text == COPY {
            let copy = open_dir(root, &name)?;
            inventory_items(&copy, &relative, &inventory, &mut items)?;
            items.push(Item {
                relative,
                object: copy.identity()?,
                bytes: None,
                directory: true,
            });
            continue;
        }
        let expected = match text {
            "wrapper-handoff.json" | "leftovers.txt" | "leftovers-summary.txt" | "error.txt" => {
                None
            }
            REQUEST | "operation.json" => {
                Some((expected_request.clone(), MAX_SETUP_OPERATION_BYTES))
            }
            INVENTORY => Some((raw_inventory.clone(), MAX_INVENTORY_BYTES)),
            "expected-current.json" => Some((canonical(&installation.pointer), MAX_POINTER_BYTES)),
            "expected-install-record.json" => {
                Some((canonical(&installation.record), MAX_RECORD_BYTES))
            }
            _ => anyhow::bail!("Setup did not recognize {text}"),
        };
        let file = checked_file(root, &name)?;
        let item = Item {
            relative,
            object: identity(&file)?,
            bytes: Some(file.metadata()?.len()),
            directory: false,
        };
        if let Some((expected, limit)) = expected {
            ensure!(
                read(root, &item, limit)? == expected,
                "removal record {text} changed"
            );
        }
        items.push(item);
    }
    Ok(Snapshot {
        root: root.identity()?,
        items,
    })
}

fn checked_file(root: &OpenedDirectory, name: &OsStr) -> Result<File> {
    let file = root.open_regular_file(name)?;
    require_owned(&file, false)?;
    #[cfg(windows)]
    root.require_default_stream(name, &file)?;
    Ok(file)
}

fn inventory_items(
    root: &OpenedDirectory,
    prefix: &Path,
    inventory: &PayloadInventory,
    items: &mut Vec<Item>,
) -> Result<()> {
    for name in root.entry_names(MAX_ENTRIES.saturating_sub(items.len()))? {
        let relative = prefix.join(&name);
        let payload = relative
            .strip_prefix(COPY)?
            .to_str()
            .context("unrecognized payload name")?
            .replace('\\', "/");
        if root.entry_kind(&name)? == EntryKind::Directory {
            ensure!(
                inventory.files.keys().any(|name| name
                    .strip_prefix(&payload)
                    .is_some_and(|tail| tail.starts_with('/'))),
                "Setup did not recognize {payload}"
            );
            let child = open_dir(root, &name)?;
            inventory_items(&child, &relative, inventory, items)?;
            items.push(Item {
                relative,
                object: child.identity()?,
                bytes: None,
                directory: true,
            });
        } else {
            let expected = inventory
                .files
                .get(&payload)
                .with_context(|| format!("Setup did not recognize {payload}"))?;
            let file = checked_file(root, &name)?;
            let object = identity(&file)?;
            ensure!(
                file.metadata()?.len() == expected.bytes
                    && files::digest_open_file(file)? == (expected.sha256, expected.bytes),
                "removal payload {payload} changed"
            );
            items.push(Item {
                relative,
                object,
                bytes: Some(expected.bytes),
                directory: false,
            });
        }
        ensure!(
            items.len() <= MAX_ENTRIES,
            "too many removal payload entries"
        );
    }
    Ok(())
}

/// The exact finished removal can release its verified program copy even
/// when an earlier recovery folder still needs its receipt.
pub(super) fn retire_present_kit_image(pointer: &Path, active: &ActiveSetup) -> Result<()> {
    let authority_path = pointer.parent().context("install authority missing")?;
    let authority = observed_directory(authority_path)?;
    require_private_directory_handle(authority.as_file())?;
    ensure!(
        transaction::native(&authority)? == active.authority_root
            && transaction::read_active(pointer)?.is_some_and(|(observed, _)| observed == *active),
        "settled removal changed before image cleanup"
    );
    let Some(root) = optional_dir(&authority, OPERATIONS)? else {
        return Ok(());
    };
    let kits = check_removal_operations(&root, &authority_path.join(OPERATIONS), &[active])?;
    retire_removal_operations(&root, kits, true)
}

fn retire_removal_operations(
    root: &OpenedDirectory,
    kits: Vec<RemovalKit>,
    image_only: bool,
) -> Result<()> {
    for kit in kits {
        let directory = open_dir(root, &kit.name)?;
        ensure!(
            directory.identity()? == kit.snapshot.root,
            "saved removal folder changed"
        );
        for item in kit
            .snapshot
            .items
            .iter()
            .filter(|item| item.relative.starts_with(COPY))
            .chain(
                kit.snapshot
                    .items
                    .iter()
                    .filter(|item| !item.relative.starts_with(COPY)),
            )
        {
            if image_only && !item.relative.starts_with(COPY) {
                continue;
            }
            remove_item(&directory, item).with_context(|| {
                let path = kit.path.join(&item.relative);
                match item.bytes {
                    Some(bytes) => format!("could not delete {} ({bytes} bytes)", path.display()),
                    None => format!("could not delete {}", path.display()),
                }
            })?;
        }
        drop(directory);
        if !image_only {
            remove_dir(root, &kit.name, kit.snapshot.root)?;
        }
    }
    Ok(())
}

fn remove_empty(parent: &OpenedDirectory, name: &str, directory: OpenedDirectory) -> Result<bool> {
    if directory.entry_names_prefix(0)?.1 {
        return Ok(false);
    }
    let object = directory.identity()?;
    drop(directory);
    remove_dir(parent, OsStr::new(name), object)?;
    Ok(true)
}
