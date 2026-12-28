// SPDX-License-Identifier: Apache-2.0
//! Custody of the verified Unix installer payload across setup invocations.
use super::*;
use airk_core::install_record::setup_recovery::{
    PublicationReceipt,
    active::{ActiveSetup, Stage, Target},
};
use airk_process::directory::{ObjectIdentity, OpenedDirectory};
use effects::program_files::{self, Removal};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
};

mod place;

#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests;

#[cfg(target_os = "macos")]
pub(super) use place::swap_entries;
pub(super) use place::{install, preflight_swap};

const REQUEST: &str = "operation-request.json";
const PAYLOAD: &str = "payload";
const PLACEMENT: &str = "placement";
const APP: &str = "AIRK.app";
const PARTIAL: &str = "partial";
/// These prove the rest of a stage, so its deletion removes them last.
const PROOF: [&str; 2] = [REQUEST, INVENTORY_FILE];

pub(super) fn stage_name(operation: &SetupOperation) -> String {
    format!("{STAGE_PREFIX}{}", operation.operation_id)
}

pub(super) struct Pending {
    pub version: String,
    pub setup_image: PathBuf,
    pub operation: PathBuf,
    pub recovery_note: Option<String>,
}

fn package_payload(inventory: &PayloadInventory, image: &Path) -> Option<PathBuf> {
    let relative = Path::new(&inventory.executables.airk);
    let root = image.ancestors().nth(relative.components().count())?;
    (root.join(relative) == image).then(|| root.to_owned())
}

fn source_inventory(
    inventory: &PayloadInventory,
    expected: Sha256Digest,
    image: &Path,
    allow_wrapper: bool,
) -> Result<(PathBuf, Vec<u8>)> {
    let running_payload = package_payload(inventory, image);
    let wrapper_payload = if allow_wrapper {
        Some(std::env::current_dir()?.join(PAYLOAD))
    } else {
        None
    };
    for source in running_payload.into_iter().chain(wrapper_payload) {
        if !source.try_exists()? {
            continue;
        }
        let _root = OpenedDirectory::open(&source)?;
        let inventory_file = source.join(INVENTORY_FILE);
        if !inventory_file.try_exists()? {
            continue;
        }
        let raw = files::read_bounded(
            &inventory_file,
            airk_core::install_record::payload_inventory::MAX_INVENTORY_BYTES,
            false,
        )?;
        if files::digest_bytes(&raw) != expected {
            continue;
        }
        let (names, _) = files::list_program(&source)?;
        let exact = names
            .iter()
            .map(String::as_str)
            .filter(|name| {
                *name != INVENTORY_FILE && !(cfg!(all(test, windows)) && *name == REQUEST)
            })
            .eq(inventory.files.keys().map(String::as_str));
        if !exact {
            continue;
        }
        for (relative, listed) in &inventory.files {
            let file = source.join(relative);
            let metadata = std::fs::symlink_metadata(&file)?;
            ensure!(
                metadata.is_file(),
                "installer payload entry {relative} is not a regular file"
            );
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                ensure!(
                    metadata.nlink() == 1,
                    "installer payload entry {relative} has multiple links"
                );
            }
            ensure!(
                files::digest_file(&file)? == (listed.sha256, listed.bytes),
                "installer payload file {relative} changed"
            );
        }
        let signing = inventory
            .signing
            .as_ref()
            .context("package signing identity missing")?;
        let service = source.join(&inventory.executables.airk);
        let client = source.join(&inventory.executables.airkctl);
        verify_signature(signing, &[&service, &client])
            .map_err(|refusal| anyhow::anyhow!("{}: {}", refusal.code, refusal.message))?;
        if matches!(signing, Signing::Macos { .. }) {
            verify_signature(signing, &[&source.join(APP)])
                .map_err(|refusal| anyhow::anyhow!("{}: {}", refusal.code, refusal.message))?;
        }
        return Ok((source, raw));
    }
    bail!("the verified installer payload is unavailable or its file roster changed")
}

const STAGE_PREFIX: &str = ".airk-replacement-";

/// Both setup locks are held. An admitted operation or a prior settlement
/// keeps its stage, even if it was moved aside or contains a displaced app.
pub(super) fn clean_unadmitted_stages(
    setup: &mut Setup,
    pointer: &Path,
    program: &OpenedDirectory,
) -> Result<()> {
    let root = setup.program();
    for entry in std::fs::read_dir(&root)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(suffix) = name
            .to_str()
            .and_then(|name| name.strip_prefix(STAGE_PREFIX))
        else {
            continue;
        };
        let checked = || -> Result<()> {
            let id = stage_operation(suffix)?;
            let stage = program.open_child(&name)?;
            airk_ipc::endpoint::require_private_directory_handle(stage.as_file())?;
            let operation = read_stage_request(&stage)?;
            ensure!(
                operation.operation_id == id
                    && operation.locations == setup.operation.locations
                    && in_place::is_unix_installer_request(setup.host, &operation)
                    && in_place::is_replacement_request(&operation),
                "its request does not identify this stage and installation"
            );
            if transaction::has_stage_owner(pointer, &operation)? {
                return Ok(());
            }
            let path = entry.path();
            verify_unadmitted_contents(&path, program, &stage, &operation)?;
            drop(stage);
            std::fs::remove_dir_all(&path)?;
            program.sync_all()?;
            Ok(())
        };
        if let Err(error) = checked() {
            let reason = kept_stage_reason(&error);
            eprintln!("{}: {reason}", entry.path().display());
            setup.leave(entry.path().display().to_string(), reason, false);
        }
    }
    Ok(())
}

fn stage_operation(suffix: &str) -> Result<Incarnation> {
    suffix
        .strip_suffix(".partial")
        .unwrap_or(suffix)
        .parse()
        .context("the folder name does not identify a setup operation")
}

fn kept_stage_reason(error: &anyhow::Error) -> String {
    format!("AIRK kept this staging entry because it could not verify ownership. {error:#}")
}

/// A Mac setup that did not start the service keeps its stage. The admitted
/// removal of that installation retires every such stage it can prove, so that
/// a new installation finds an empty program folder. Returns each kept entry
/// with its reason. Both setup locks are held.
pub(super) fn retire_settled_stages(
    owner: &transaction::Owner,
    program: &OpenedDirectory,
    host: Host,
) -> Vec<(PathBuf, String)> {
    if host != Host::Macos {
        return Vec::new();
    }
    let root = Path::new(&owner.active.operation.locations.program);
    let list = || -> std::io::Result<Vec<OsString>> {
        let mut names = Vec::new();
        for entry in std::fs::read_dir(root)? {
            let name = entry?.file_name();
            if name
                .to_str()
                .is_some_and(|name| name.starts_with(STAGE_PREFIX))
            {
                names.push(name);
            }
        }
        names.sort();
        Ok(names)
    };
    let names = match list() {
        Ok(names) => names,
        Err(error) => {
            return vec![(
                root.to_owned(),
                format!("AIRK could not inspect this folder. {error}"),
            )];
        }
    };
    let mut kept = Vec::new();
    for name in names {
        if let Err(error) = retire_settled_stage(owner, program, host, &name) {
            // A deletion that stopped has already renamed the stage.
            let named = root.join(&name);
            let path = if named.symlink_metadata().is_ok() {
                named
            } else {
                named.with_extension(PARTIAL)
            };
            kept.push((path, kept_stage_reason(&error)));
        }
    }
    kept
}

/// Prove the whole stage, then rename it to its `.partial` name and delete
/// exactly the proved entries. The new name lets a resumed removal tell an
/// interrupted deletion from a damaged stage.
fn retire_settled_stage(
    owner: &transaction::Owner,
    program: &OpenedDirectory,
    host: Host,
    name: &OsStr,
) -> Result<()> {
    let text = name
        .to_str()
        .and_then(|name| name.strip_prefix(STAGE_PREFIX))
        .context("the folder name does not identify a setup operation")?;
    let (placement, receipt) = owner.settled_placement(stage_operation(text)?)?;
    let operation = &placement.operation;
    ensure!(
        in_place::is_unix_installer_request(host, operation)
            && in_place::is_replacement_request(operation),
        "its request does not identify this stage and installation"
    );
    let ready = stage_name(operation);
    let retiring = format!("{ready}.{PARTIAL}");
    let interrupted = name == OsStr::new(&retiring);
    ensure!(
        interrupted || name == OsStr::new(&ready),
        "the folder name does not identify a setup operation"
    );
    let contents = settled_contents(
        program,
        host,
        &placement,
        receipt.as_ref(),
        name,
        interrupted,
    )?;
    if !interrupted {
        program.publish_new_to(name, program, OsStr::new(&retiring))?;
        program.sync_all()?;
    }
    let stage = program.open_child(OsStr::new(&retiring))?;
    ensure!(
        stage.identity()? == contents.identity,
        "directory removal identity changed"
    );
    let remove = |file: &StagedFile| -> Result<()> {
        ensure!(
            program_files::remove(&stage, &file.relative, file.sha256, Some(file.bytes))?
                == Removal::Removed,
            "could not verify retained file {}",
            file.relative
        );
        Ok(())
    };
    // The sorted order is part of the proof that `settled_contents` accepts
    // from an interrupted deletion.
    let (proof, rest): (Vec<_>, Vec<_>) = contents
        .files
        .iter()
        .partition(|file| PROOF.contains(&file.relative.as_str()));
    for file in rest {
        remove(file)?;
    }
    for relative in &contents.directories {
        program_files::empty_folder(&stage, relative)?;
    }
    // Sorted names put the inventory after the request.
    for file in proof.into_iter().rev() {
        remove(file)?;
    }
    drop(stage);
    program_files::remove_verified_empty_child(program, OsStr::new(&retiring), contents.identity)
}

struct StagedFile {
    relative: String,
    sha256: Sha256Digest,
    bytes: u64,
}

struct SettledContents {
    identity: ObjectIdentity,
    /// Sorted by name.
    files: Vec<StagedFile>,
    /// Children first.
    directories: Vec<String>,
}

/// Every entry of a settled stage, or the reason that one of them is not
/// proved. The expected bytes never come from the stage itself: they come from
/// the settled request, its approved packages and the settled receipt. A ready
/// stage must be complete. A `.partial` name alone proves nothing, because
/// staging uses it too. There, the absent files must be exactly the first ones
/// that the deletion removes.
fn settled_contents(
    program: &OpenedDirectory,
    host: Host,
    placement: &ActiveSetup,
    receipt: Option<&SetupReceipt>,
    name: &OsStr,
    interrupted: bool,
) -> Result<SettledContents> {
    let operation = &placement.operation;
    let Target::Place { publication } = &placement.target else {
        bail!("replacement program is missing");
    };
    let root = Path::new(&operation.locations.program);
    let path = root.join(name);
    let stage = program.open_child(name)?;
    airk_ipc::endpoint::require_private_directory_handle(stage.as_file())?;
    require_stage_volume(program, &stage)?;
    let mut contents = SettledContents {
        identity: stage.identity()?,
        files: Vec::new(),
        directories: Vec::new(),
    };
    let (names, directories) = files::list_program(&path)?;
    if interrupted && names.is_empty() && directories.is_empty() {
        return Ok(contents);
    }
    ensure!(
        read_stage_request(&stage)? == *operation,
        "its request does not identify this stage and installation"
    );
    let inventory = airk_ipc::private_record::read_private_at(
        &stage,
        INVENTORY_FILE,
        airk_core::install_record::payload_inventory::MAX_INVENTORY_BYTES,
    )?
    .map(|bytes| PayloadInventory::decode(&bytes, operation.payload_inventory_sha256))
    .transpose()?;
    // Setup wrote its reports before any removal renamed the stage.
    let reports = settled_reports(&root.join(stage_name(operation)), receipt);
    let holds = |folder: &str| directories.iter().any(|name| name == folder);
    let displaced = holds("placement/AIRK.app");
    // `discard_stage` keeps only the request, inventory and reports of a
    // healthy direct recovery.
    let reclaimed = !holds(PAYLOAD)
        && !holds(PLACEMENT)
        && receipt.is_some_and(|receipt| {
            receipt.reached(SetupPhase::Healthy)
                && (!receipt.leftovers.is_empty() || receipt.stays_stopped())
        });
    // The placement folder holds the app that setup displaced. If the
    // installed app already matched, it is the copy of the new app.
    let prior;
    let mut apps: Vec<&PayloadInventory> = Vec::new();
    if interrupted {
        prior = displaced
            .then(|| displaced_inventory(publication).ok())
            .flatten();
        if displaced {
            apps.extend(inventory.as_ref());
            apps.extend(prior.as_ref().map(|(inventory, _)| inventory));
        }
    } else {
        let inventory = inventory
            .as_ref()
            .context("original payload inventory is missing")?;
        let candidate = &publication.candidate.record;
        if !reclaimed {
            verified_retained_stage(program, operation, candidate, host)?;
        }
        let app = path.join(PLACEMENT).join(APP);
        if displaced && verify_app(&app, inventory, &candidate.signing).is_err() {
            let (original, signing) = displaced_inventory(publication)?;
            verify_app(&app, &original, &signing)?;
            prior = Some((original, signing));
        } else {
            prior = None;
        }
        if displaced {
            apps.push(prior.as_ref().map_or(inventory, |(original, _)| original));
        }
    }
    for relative in directories {
        let directory = path.join(&relative);
        files::owned_folder(&directory)?;
        require_stage_volume(&stage, &OpenedDirectory::open(&directory)?)?;
        let prefix = |name: &str| format!("{name}/");
        ensure!(
            relative == PAYLOAD
                || relative == PLACEMENT
                || staged_packages(&relative, inventory.as_ref(), &apps).any(|(name, package)| {
                    package
                        .files
                        .range(prefix(name)..)
                        .next()
                        .is_some_and(|(file, _)| file.starts_with(&prefix(name)))
                }),
            "a stage directory is not part of the retained payload: {relative}"
        );
        contents.directories.push(relative);
    }
    let mut staged = BTreeMap::new();
    for relative in names {
        let private = |limit: usize| -> Result<Vec<u8>> {
            airk_ipc::private_record::read_private_at(&stage, &relative, limit)?
                .with_context(|| format!("could not verify retained file {relative}"))
        };
        let (sha256, bytes) = if relative == REQUEST {
            let raw = canonical(operation);
            (files::digest_bytes(&raw), raw.len() as u64)
        } else if relative == INVENTORY_FILE {
            let raw = private(airk_core::install_record::payload_inventory::MAX_INVENTORY_BYTES)?;
            (operation.payload_inventory_sha256, raw.len() as u64)
        } else if let Some((_, text)) = reports.iter().find(|(name, _)| *name == relative) {
            ensure!(
                private(text.len())? == text.as_bytes(),
                "could not verify retained file {relative}"
            );
            (files::digest_bytes(text.as_bytes()), text.len() as u64)
        } else {
            let file = path.join(&relative);
            in_place::require_replacement_payload(&file)?;
            let found = files::digest_file(&file)?;
            ensure!(
                staged_packages(&relative, inventory.as_ref(), &apps)
                    .filter_map(|(name, package)| package.files.get(name))
                    .any(|entry| (entry.sha256, entry.bytes) == found),
                "the folder contains an unlisted file: {relative}"
            );
            staged.insert(relative.clone(), found);
            found
        };
        contents.files.push(StagedFile {
            relative,
            sha256,
            bytes,
        });
    }
    let first = if interrupted {
        contents
            .files
            .iter()
            .map(|file| file.relative.as_str())
            .find(|name| !PROOF.contains(name))
    } else {
        Some("")
    };
    if let Some(first) = first {
        let listed = |app: Option<&PayloadInventory>| -> BTreeMap<String, (Sha256Digest, u64)> {
            let payload = inventory.iter().filter(|_| !reclaimed).flat_map(|package| {
                let files = package.files.iter();
                files.map(|(name, entry)| (format!("payload/{name}"), entry))
            });
            let placed = app.into_iter().flat_map(|package| {
                let files = package.files.iter().filter(|(name, _)| inside_app(name));
                files.map(|(name, entry)| (format!("placement/{name}"), entry))
            });
            payload
                .chain(placed)
                .filter(|(name, _)| name.as_str() >= first)
                .map(|(name, entry)| (name, (entry.sha256, entry.bytes)))
                .collect()
        };
        let complete = if apps.is_empty() {
            listed(None) == staged
        } else {
            apps.iter().any(|app| listed(Some(app)) == staged)
        };
        ensure!(
            complete,
            "the verified installer payload is unavailable or its file roster changed"
        );
    }
    Ok(contents)
}

/// The reports that a direct recovery of this settled setup wrote into its
/// `ready` stage. Without the receipt, no report can be proved.
fn settled_reports(ready: &Path, receipt: Option<&SetupReceipt>) -> Vec<(&'static str, String)> {
    let Some(receipt) = receipt else {
        return Vec::new();
    };
    let mut reports = leftovers::published(ready, &receipt.leftovers);
    if receipt.stays_stopped() {
        reports.push((STAYS_STOPPED_FILE, STAYS_STOPPED_TEXT.into()));
    }
    reports
}

/// The packages that can own a staged entry, with its name in the package.
fn staged_packages<'a>(
    relative: &'a str,
    candidate: Option<&'a PayloadInventory>,
    apps: &'a [&'a PayloadInventory],
) -> impl Iterator<Item = (&'a str, &'a PayloadInventory)> {
    let payload = relative.strip_prefix("payload/").zip(candidate);
    let placed = relative
        .strip_prefix("placement/")
        .filter(|name| *name == APP || inside_app(name));
    payload.into_iter().chain(
        placed
            .into_iter()
            .flat_map(move |name| apps.iter().map(move |package| (name, *package))),
    )
}

/// The approved package of the installation that this setup replaced.
fn displaced_inventory(publication: &PublicationReceipt) -> Result<(PayloadInventory, Signing)> {
    let prior = publication
        .prior
        .as_ref()
        .context("replacement has no predecessor")?;
    let digest = transaction::replacement_inventory(&files::pointer_path()?, prior)?
        .context("the original program inventory is unverified")?;
    let state = Path::new(&publication.candidate.record.locations.state);
    let inventory = transaction::find_prior_inventory_in_state(state, digest)?
        .context("original payload inventory is missing")?;
    Ok((inventory, prior.record.signing.clone()))
}

fn read_stage_request(stage: &OpenedDirectory) -> Result<SetupOperation> {
    let bytes = airk_ipc::private_record::read_private_at(
        stage,
        REQUEST,
        airk_core::install_record::MAX_SETUP_OPERATION_BYTES,
    )?
    .context("the staging folder has no original setup request")?;
    let preview: SetupOperation = serde_json::from_slice(&bytes)?;
    let operation = SetupOperation::decode(&bytes, preview.created_unix_ms)
        .map_err(|error| anyhow::anyhow!("{}", error.code()))?;
    ensure!(
        bytes == canonical(&operation),
        "the staging request is not canonical"
    );
    Ok(operation)
}

fn verify_unadmitted_contents(
    path: &Path,
    program: &OpenedDirectory,
    stage: &OpenedDirectory,
    operation: &SetupOperation,
) -> Result<()> {
    require_stage_volume(program, stage)?;
    let (files, directories) = files::list_program(path)?;
    let mac = operation.requested_by == "dmg";
    let payload_relative = |relative: &str| -> Option<String> {
        relative
            .strip_prefix("payload/")
            .or_else(|| {
                if mac {
                    relative
                        .strip_prefix("placement/")
                        .filter(|name| *name == APP || inside_app(name))
                } else {
                    None
                }
            })
            .map(str::to_owned)
    };
    let inventory = airk_ipc::private_record::read_private_at(
        stage,
        INVENTORY_FILE,
        airk_core::install_record::payload_inventory::MAX_INVENTORY_BYTES,
    )?
    .map(|bytes| PayloadInventory::decode(&bytes, operation.payload_inventory_sha256))
    .transpose()?;
    #[cfg(unix)]
    let device = {
        use std::os::unix::fs::MetadataExt;
        stage.as_file().metadata()?.dev()
    };
    for relative in directories {
        let directory = path.join(&relative);
        files::owned_folder(&directory)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            ensure!(
                std::fs::metadata(&directory)?.dev() == device,
                "a stage directory is on another volume"
            );
        }
        ensure!(
            inventory.as_ref().is_some_and(|inventory| {
                if relative == PAYLOAD || (mac && relative == PLACEMENT) {
                    return true;
                }
                let Some(name) = payload_relative(&relative) else {
                    return false;
                };
                let prefix = format!("{name}/");
                inventory
                    .files
                    .range(prefix.clone()..)
                    .next()
                    .is_some_and(|(name, _)| name.starts_with(&prefix))
            }),
            "a stage directory is not part of the retained payload: {relative}"
        );
    }
    for relative in files {
        let file = path.join(&relative);
        in_place::require_replacement_payload(&file)?;
        if relative == REQUEST || relative == INVENTORY_FILE {
            continue;
        }
        let expected = payload_relative(&relative)
            .and_then(|name| inventory.as_ref()?.files.get(&name))
            .with_context(|| format!("the folder contains an unlisted file: {relative}"))?;
        let bytes = std::fs::metadata(&file)?.len();
        ensure!(
            bytes <= expected.bytes,
            "an unadmitted payload file has grown: {relative}"
        );
        if bytes == expected.bytes {
            verify_file(&file, expected)?;
        }
    }
    Ok(())
}

fn require_stage_volume(program: &OpenedDirectory, stage: &OpenedDirectory) -> Result<()> {
    use airk_process::directory::ObjectIdentity::{Unix, Windows};
    let same_volume = match (program.identity()?, stage.identity()?) {
        (
            Unix {
                device: installed, ..
            },
            Unix { device: staged, .. },
        ) => installed == staged,
        (
            Windows {
                volume_serial: installed,
                ..
            },
            Windows {
                volume_serial: staged,
                ..
            },
        ) => installed == staged,
        _ => false,
    };
    ensure!(
        same_volume,
        "the staging folder is mounted from another volume"
    );
    Ok(())
}

pub(super) fn check_staging_space(setup: &Setup) -> Result<()> {
    let program = setup.program();
    let capacity = airk_store::capacity::probe(&program).with_context(|| {
        format!(
            "Could not check the space available for AIRK in {}",
            program.display()
        )
    })?;
    let sizes = setup.inventory.files.values().map(|file| file.bytes);
    let exchange_app = setup.inventory.files.iter().filter_map(|(name, file)| {
        (setup.host == Host::Macos && inside_app(name)).then_some(file.bytes)
    });
    require_staging_space(
        sizes.chain(exchange_app),
        capacity.available_to_caller_bytes,
    )
}

fn require_staging_space(mut sizes: impl Iterator<Item = u64>, available: u64) -> Result<()> {
    use airk_store::capacity::SAFETY_HEADROOM_BYTES;
    let (payload, largest) = sizes
        .try_fold((0_u64, 0_u64), |(total, largest), bytes| {
            Some((total.checked_add(bytes)?, largest.max(bytes)))
        })
        .context("The size of the AIRK package exceeds the supported limit")?;
    // Placement can briefly need a second copy of the largest staged file.
    let required = payload
        .checked_add(largest)
        .and_then(|bytes| bytes.checked_add(SAFETY_HEADROOM_BYTES))
        .context("The size of the AIRK package exceeds the supported limit")?;
    ensure!(
        available >= required,
        "There is not enough free space on the AIRK program volume. Setup needs {required} bytes and {available} bytes are available. Free up space on that volume and run the installer again."
    );
    Ok(())
}

#[cfg(test)]
#[test]
fn staging_space_accounts_for_the_payload_copy_and_margin() -> Result<()> {
    let error = require_staging_space([6, 10].into_iter(), 16_777_241).unwrap_err();
    assert!(error.to_string().contains("needs 16777242 bytes"));
    require_staging_space([6, 10].into_iter(), 16_777_242)?;
    assert!(require_staging_space([u64::MAX].into_iter(), u64::MAX).is_err());
    Ok(())
}

/// Copy only into the private stage. No ActiveSetup is required or created.
pub(super) fn stage_package(setup: &Setup, program_pin: &OpenedDirectory) -> Result<()> {
    let operation = &setup.operation;
    let program = Path::new(&operation.locations.program);
    let stage_name = stage_name(operation);
    let (image, _) = own_image()?;
    let (source, raw_inventory) = source_inventory(
        &setup.inventory,
        operation.payload_inventory_sha256,
        &image,
        true,
    )?;
    let partial_name = format!("{stage_name}.{PARTIAL}");
    let partial_path = program.join(&partial_name);
    let partial = private_directory(program_pin, OsStr::new(&partial_name))?;
    program_pin.sync_all()?;
    airk_ipc::private_record::write_private_at(
        &partial,
        REQUEST,
        &canonical(operation),
        airk_core::install_record::MAX_SETUP_OPERATION_BYTES,
        false,
    )?;
    airk_ipc::private_record::write_private_at(
        &partial,
        INVENTORY_FILE,
        &raw_inventory,
        airk_core::install_record::payload_inventory::MAX_INVENTORY_BYTES,
        false,
    )?;
    private_directory(&partial, OsStr::new(PAYLOAD))?;
    let payload = partial_path.join(PAYLOAD);
    if setup.host == plan::Host::Macos {
        copy_app(&source, &payload, &setup.inventory)?;
    }
    for relative in setup.inventory.files.keys() {
        if setup.host == plan::Host::Macos && inside_app(relative) {
            continue;
        }
        let from = source.join(relative);
        let to = payload.join(relative);
        std::fs::create_dir_all(to.parent().context("staged payload parent missing")?)?;
        std::fs::copy(&from, &to).with_context(|| format!("could not stage {relative}"))?;
    }
    verify_stage(setup.host, &payload, &setup.inventory)?;
    sync_payload(&payload)?;
    if setup.host == Host::Macos {
        // Keep the authenticated setup image at its original path even after
        // the exchange puts the previous app in the placement folder.
        private_directory(&partial, OsStr::new(PLACEMENT))?;
        let placement = partial_path.join(PLACEMENT);
        copy_app(&payload, &placement, &setup.inventory)?;
        sync_payload(&placement)?;
    }
    partial.sync_all()?;
    drop(partial);
    program_pin
        .publish_new_to(
            OsStr::new(&partial_name),
            program_pin,
            OsStr::new(&stage_name),
        )
        .context("could not publish the exact replacement stage")?;
    program_pin.sync_all()?;
    Ok(())
}

fn sync_payload(payload: &Path) -> Result<()> {
    let (files, dirs) = files::list_program(payload)?;
    for relative in files {
        let path = payload.join(relative);
        #[cfg(unix)]
        let file = std::fs::File::open(path)?;
        #[cfg(windows)]
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)?;
        file.sync_all()?;
    }
    for relative in dirs.into_iter().rev() {
        OpenedDirectory::open(&payload.join(relative))?.sync_all()?;
    }
    OpenedDirectory::open(payload)?.sync_all()?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn copy_app(source: &Path, destination: &Path, inventory: &PayloadInventory) -> Result<()> {
    let to = destination.join(APP);
    copy_bundle(&source.join(APP), &to)?;
    let signing = inventory
        .signing
        .as_ref()
        .context("missing application signing identity")?;
    verify_app(&to, inventory, signing)
}

#[cfg(target_os = "macos")]
fn copy_bundle(from: &Path, to: &Path) -> Result<()> {
    use std::{
        ffi::CString,
        os::unix::{ffi::OsStrExt, fs::PermissionsExt},
    };
    let native_from = CString::new(from.as_os_str().as_bytes())?;
    let native_to = CString::new(to.as_os_str().as_bytes())?;
    // Copy within the setup process so no copy can outlive its outer lease.
    // SAFETY: both terminated paths are live, the target is absent in the private
    // partial stage, and a null state selects the call's temporary default state.
    let result = unsafe {
        libc::copyfile(
            native_from.as_ptr(),
            native_to.as_ptr(),
            std::ptr::null_mut(),
            libc::COPYFILE_RECURSIVE
                | libc::COPYFILE_EXCL
                | libc::COPYFILE_NOFOLLOW
                | libc::COPYFILE_DATA
                | libc::COPYFILE_XATTR,
        )
    };
    if result != 0 {
        return Err(std::io::Error::last_os_error()).context("could not copy signed AIRK.app");
    }
    for name in files::list_files(to)? {
        let mode = std::fs::metadata(from.join(&name))?.permissions().mode() & 0o755;
        std::fs::set_permissions(to.join(name), std::fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn copy_app(_source: &Path, _destination: &Path, _inventory: &PayloadInventory) -> Result<()> {
    bail!("AIRK.app staging requires macOS")
}

fn private_directory(parent: &OpenedDirectory, name: &OsStr) -> Result<OpenedDirectory> {
    let directory = parent.create_child_directory(name, 0o700, |path| {
        airk_ipc::endpoint::prepare_root(path).map_err(std::io::Error::other)
    })?;
    airk_ipc::endpoint::require_private_directory_handle(directory.as_file())?;
    Ok(directory)
}

pub(super) fn pending(
    pointer: &Path,
    host: plan::Host,
    incoming: &SetupOperation,
    inventory: &PayloadInventory,
    request: &Path,
    image: &Path,
    now_unix_ms: u64,
) -> Result<Option<Pending>> {
    if !in_place::is_unix_installer_request(host, incoming) {
        return Ok(None);
    }
    let Some(owner) = transaction::Owner::observe_unsettled(pointer)? else {
        return Ok(None);
    };
    if !matches!(
        owner.active.stage,
        Stage::Admitted | Stage::Prepared | Stage::PairPublished
    ) {
        return Ok(None);
    }
    if owner.unsettled_completion_receipt(pointer)?.is_some()
        || transaction::abandoned_owner(pointer, incoming, now_unix_ms)?
            .is_some_and(|(found, _)| found.published())
    {
        return Ok(None);
    }
    let Target::Place { publication } = &owner.active.target else {
        return Ok(None);
    };
    let Some(prior) = &publication.prior else {
        return Ok(None);
    };
    let operation = &owner.active.operation;
    if !in_place::same_package(host, operation, &prior.record)
        || !in_place::is_unix_replacement(operation, &prior.record)
    {
        return Ok(None);
    }
    let stage_error = match load_stage(&owner, host) {
        Ok(staged) => return Ok(Some(staged)),
        Err(error) => error,
    };
    let version = &publication.candidate.record.version;
    let unavailable = || {
        anyhow::anyhow!(
            "AIRK {version} replacement is pending, but its retained files could not be verified. {stage_error:#}\n\
             Keep the installation folders. Get the exact AIRK {version} installer and run it again.\n\
             in_place_recovery_unverified"
        )
    };
    if incoming.payload_inventory_sha256 != operation.payload_inventory_sha256 {
        return Err(unavailable());
    }
    let (source, raw) =
        source_inventory(inventory, operation.payload_inventory_sha256, image, true)
            .map_err(|_| unavailable())?;
    let work = request
        .parent()
        .context("installation plan folder missing")?;
    let work = OpenedDirectory::open(work)?;
    airk_ipc::endpoint::require_private_directory_handle(work.as_file())?;
    let folder = request
        .parent()
        .context("installation plan folder missing")?
        .join("retained-replacement");
    if std::fs::symlink_metadata(&folder)
        .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    {
        private_directory(&work, OsStr::new("retained-replacement"))?;
    }
    let recovery = work.open_child(OsStr::new("retained-replacement"))?;
    airk_ipc::endpoint::require_private_directory_handle(recovery.as_file())?;
    for (name, bytes, limit) in [
        (
            REQUEST,
            canonical(operation),
            airk_core::install_record::MAX_SETUP_OPERATION_BYTES,
        ),
        (
            INVENTORY_FILE,
            raw,
            airk_core::install_record::payload_inventory::MAX_INVENTORY_BYTES,
        ),
    ] {
        if let Some(existing) = airk_ipc::private_record::read_private_at(&recovery, name, limit)? {
            ensure!(existing == bytes, "the retained recovery request changed");
        } else {
            airk_ipc::private_record::write_private_at(&recovery, name, &bytes, limit, false)?;
        }
    }
    let stage = Path::new(&operation.locations.program).join(stage_name(operation));
    let recovery_note = if std::fs::symlink_metadata(&stage).is_ok() {
        format!(
            "The staging folder {} could not be verified. Move it outside the AIRK program folder and keep it. To restore the staged files and finish, run:",
            stage.display()
        )
    } else {
        "The staging folder is missing. To restore the staged files and finish, run:".into()
    };
    Ok(Some(Pending {
        version: version.clone(),
        setup_image: canonical_or_same(&source.join(&inventory.executables.airk)),
        operation: folder.join(REQUEST),
        recovery_note: Some(recovery_note),
    }))
}

pub(super) fn recovery_command(stage: &Pending) -> String {
    let opted_out =
        cfg!(target_os = "macos") && std::env::var_os("AIRK_MAC_SKIP_TERMINAL_PATH").is_some();
    continuation(stage, opted_out)
}

/// The command keeps the choice to leave the Mac login startup file alone.
fn continuation(stage: &Pending, opted_out: bool) -> String {
    let image = Setup::posix_quote(&stage.setup_image.display().to_string());
    let operation = Setup::posix_quote(&stage.operation.display().to_string());
    let kept_choice = if opted_out {
        "AIRK_MAC_SKIP_TERMINAL_PATH=1 "
    } else {
        ""
    };
    format!("{kept_choice}{image} __airk_role setup --operation {operation}")
}

/// After a failure, how to finish a replacement that already owns the installation.
/// `None` means that this request changed nothing or is settled.
pub(super) fn unfinished_notice(request: &Path, host: plan::Host) -> Option<String> {
    let operation: SetupOperation =
        serde_json::from_slice(&files::read_operation(request).ok()?).ok()?;
    let pointer = files::pointer_path().ok()?;
    let owner = transaction::Owner::observe(&pointer).ok()??;
    if owner.unsettled_completion_receipt(&pointer).ok()?.is_some() {
        return None;
    }
    let Target::Place { publication } = &owner.active.target else {
        return None;
    };
    if owner.active.operation != operation
        || owner.active.stage == Stage::Settled
        || !in_place::is_unix_replacement(&operation, &publication.prior.as_ref()?.record)
    {
        return None;
    }
    let command = recovery_command(&load_stage(&owner, host).ok()?);
    let state = if owner.active.start_refusal().is_some() {
        "AIRK cannot start again until setup is finished."
    } else {
        "Setup is not finished."
    };
    Some(format!("{state} To finish it, run:\n{command}"))
}

pub(super) fn is_direct_request(path: &Path) -> bool {
    if !cfg!(any(target_os = "linux", target_os = "macos"))
        || !matches!(wrapper_lease::inherited(), Ok(false))
    {
        return false;
    }
    files::read_operation(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<SetupOperation>(&bytes).ok())
        .is_some_and(|operation| {
            in_place::is_replacement_request(&operation)
                && in_place::is_unix_installer_request(Host::current(), &operation)
        })
}

pub(super) fn show_completion(setup: &Setup) {
    let client = setup.program().join(&setup.inventory.executables.airkctl);
    let from_path = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|directory| directory.join("airk"))
            .find(|path| is_executable(path))
    });
    if let Some(text) =
        settings_reset::completed_text(&setup.inventory.version, &setup.receipt, "\n")
    {
        print!("{text}");
        let command = Setup::posix_quote(&client.display().to_string());
        if setup.receipt.stays_stopped() || !setup.operation.options.start {
            println!("First run {command} service start to start AIRK Service.");
        }
        println!("Next: run {command} open to open AIRK Management.");
        return;
    }
    let (has_rebuilds, rebuilds) = kept::repair_rebuild_completed_text(&setup.receipt, "\n");
    let text = completion_text(
        &setup.inventory.version,
        &client,
        from_path.as_deref(),
        setup.operation.options.start && !setup.receipt.stays_stopped(),
        (has_rebuilds, &rebuilds),
    );
    print!("{text}");
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

fn completion_text(
    version: &str,
    client: &Path,
    from_path: Option<&Path>,
    start: bool,
    indexes: (bool, &str),
) -> String {
    let (has_rebuilds, rebuilds) = indexes;
    let command =
        if from_path.is_some_and(|found| canonical_or_same(found) == canonical_or_same(client)) {
            "airk".to_owned()
        } else {
            Setup::posix_quote(&client.display().to_string())
        };
    let first = if start {
        String::new()
    } else {
        format!("First run {command} service start to start AIRK Service.\n")
    };
    let kept_line = kept::kept_status_sentence(has_rebuilds);
    format!(
        "AIRK Service {version} is installed.\n{kept_line}\n{rebuilds}{first}Next: run {command} open to open AIRK Management.\n"
    )
}

#[cfg(test)]
#[test]
fn a_continuation_command_keeps_the_terminal_choice() {
    let pending = Pending {
        version: "1.10.4".into(),
        setup_image: "/tmp/My stage/airk".into(),
        operation: "/tmp/My stage/operation.json".into(),
        recovery_note: None,
    };
    let command =
        "'/tmp/My stage/airk' __airk_role setup --operation '/tmp/My stage/operation.json'";
    assert_eq!(continuation(&pending, false), command);
    assert_eq!(
        continuation(&pending, true),
        format!("AIRK_MAC_SKIP_TERMINAL_PATH=1 {command}")
    );
}

#[test]
fn direct_completion_prints_the_short_unix_recovery_commands() {
    let client = Path::new("/tmp/My AIRK/bin/airk");
    for (from_path, command) in [(None, "'/tmp/My AIRK/bin/airk'"), (Some(client), "airk")] {
        for start in [true, false] {
            let first = if start {
                String::new()
            } else {
                format!("First run {command} service start to start AIRK Service.\n")
            };
            assert_eq!(
                completion_text("1.9.1", client, from_path, start, (false, "")),
                format!(
                    "AIRK Service 1.9.1 is installed.\nYour indexes and saved service settings were kept.\n{first}Next: run {command} open to open AIRK Management.\n"
                )
            );
            let first_pass_note = "AIRK has not indexed this folder yet: \"new-folder\". Open it in AIRK Management to see why.\n";
            let first_pass =
                completion_text("1.9.1", client, from_path, start, (false, first_pass_note));
            assert!(
                first_pass.contains(kept::KEPT_INDEXES_AND_SETTINGS),
                "{first_pass}"
            );
            assert!(first_pass.contains(first_pass_note), "{first_pass}");
            let rebuild_note = "AIRK queued these indexes for rebuilding. Check their status in AIRK Management.\nIndexes: \"Notes\".\n";
            let with_rebuild =
                completion_text("1.9.1", client, from_path, start, (true, rebuild_note));
            assert!(
                !with_rebuild.contains(kept::KEPT_INDEXES_AND_SETTINGS),
                "direct completion with rebuilds must not claim all indexes were kept: {with_rebuild}"
            );
            assert_eq!(
                with_rebuild,
                format!(
                    "AIRK Service 1.9.1 is installed.\nYour saved service settings and any healthy indexes were kept.\n{rebuild_note}{first}Next: run {command} open to open AIRK Management.\n"
                )
            );
        }
    }
}

pub(super) fn preadmission_stage(
    setup: &Setup,
    program_pin: &OpenedDirectory,
    candidate: &InstallRecord,
) -> Result<Pending> {
    let pending = verified_retained_stage(program_pin, &setup.operation, candidate, setup.host)?;
    if setup.host == Host::Macos {
        let folder = pending.operation.parent().context("stage parent missing")?;
        verify_app(
            &folder.join(PLACEMENT).join(APP),
            &setup.inventory,
            &candidate.signing,
        )?;
    }
    Ok(pending)
}

pub(super) fn resume_stage(setup: &Setup) -> Result<Pending> {
    let owner = setup.owner.as_ref().context("placement owner missing")?;
    let program_pin = owner
        .pinned_root("program")?
        .context("program root not pinned")?;
    let stage = setup.program().join(stage_name(&setup.operation));
    if std::fs::symlink_metadata(&stage)
        .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    {
        // Complete may come from the verified matching package after the
        // retained stage was lost. A ready but invalid stage stays untouched.
        let partial = stage.with_extension(PARTIAL);
        if partial.symlink_metadata().is_ok() {
            let discard = || -> Result<()> {
                let pin =
                    program_pin.open_child(partial.file_name().context("stage name missing")?)?;
                airk_ipc::endpoint::require_private_directory_handle(pin.as_file())?;
                ensure!(
                    read_stage_request(&pin)? == setup.operation,
                    "the partial stage belongs to a different request"
                );
                verify_unadmitted_contents(&partial, &program_pin, &pin, &setup.operation)?;
                drop(pin);
                std::fs::remove_dir_all(&partial)?;
                Ok(())
            };
            discard().with_context(|| format!(
                "The partial staging folder {} could not be verified or removed. Move it outside the AIRK program folder and keep it. Then run the same installer again and follow its recovery command",
                partial.display()
            ))?;
            program_pin.sync_all()?;
        }
        stage_package(setup, &program_pin)?;
    }
    load_stage(owner, setup.host)
}

pub(super) fn require_direct_image(
    owner: &transaction::Owner,
    host: plan::Host,
    inventory: &PayloadInventory,
    image: &Path,
) -> Result<()> {
    if let Ok(staged) = load_stage(owner, host) {
        ensure!(
            canonical_or_same(&staged.setup_image) == image,
            "role_admission_refused: use the verified setup executable retained for this replacement"
        );
    } else {
        source_inventory(
            inventory,
            owner.active.operation.payload_inventory_sha256,
            image,
            false,
        )
        .context("role_admission_refused: this image is not from the exact original package")?;
    }
    Ok(())
}

fn load_stage(owner: &transaction::Owner, host: plan::Host) -> Result<Pending> {
    let program = owner
        .pinned_root("program")?
        .context("the retained program folder is missing")?;
    verified_retained_stage(
        &program,
        &owner.active.operation,
        &owner.candidate()?.record,
        host,
    )
}

fn verified_retained_stage(
    root: &OpenedDirectory,
    operation: &SetupOperation,
    candidate: &InstallRecord,
    host: plan::Host,
) -> Result<Pending> {
    let program = Path::new(&operation.locations.program);
    let name = stage_name(operation);
    let stage = program.join(&name);
    let pin = root
        .open_child(OsStr::new(&name))
        .context("the staging folder is missing or unavailable")?;
    airk_ipc::endpoint::require_private_directory_handle(pin.as_file())?;
    require_stage_volume(root, &pin)?;
    let raw_operation = airk_ipc::private_record::read_private_at(
        &pin,
        REQUEST,
        airk_core::install_record::MAX_SETUP_OPERATION_BYTES,
    )?
    .context("the retained operation request is missing")?;
    ensure!(
        raw_operation == canonical(operation),
        "the retained operation request changed"
    );
    let operation_path = stage.join(REQUEST);
    let inventory = files::read_inventory(
        &stage.join(INVENTORY_FILE),
        operation.payload_inventory_sha256,
    )?;
    ensure!(
        inventory.version == candidate.version
            && inventory.executables.airk == candidate.executables.airk.path
            && inventory.executables.airkctl == candidate.executables.airkctl.path
            && inventory.signing.as_ref() == Some(&candidate.signing),
        "the retained payload inventory names a different installation"
    );
    pin.open_child(OsStr::new(PAYLOAD))?;
    let payload = stage.join(PAYLOAD);
    let setup_image = verify_stage(host, &payload, &inventory)?;
    Ok(Pending {
        version: candidate.version.clone(),
        setup_image,
        operation: operation_path,
        recovery_note: None,
    })
}

/// Verify the complete retained package. The macOS exchange never changes it.
fn verify_stage(host: plan::Host, payload: &Path, inventory: &PayloadInventory) -> Result<PathBuf> {
    let signing = inventory
        .signing
        .as_ref()
        .context("the staged package has no signing information")?;
    let (staged_files, _) = files::list_program(payload).context("cannot read staged payload")?;
    for relative in staged_files {
        ensure!(
            inventory.files.contains_key(&relative),
            "the staging folder contains an unlisted file: {relative}"
        );
    }
    let source = |relative: &str| payload.join(relative);
    for (relative, entry) in &inventory.files {
        verify_file(&source(relative), entry)
            .with_context(|| format!("could not verify retained file {relative}"))?;
    }
    if host == plan::Host::Macos {
        verify_app(&payload.join(APP), inventory, signing)?;
    }
    let service = source(&inventory.executables.airk);
    let client = source(&inventory.executables.airkctl);
    verify_signature(signing, &[&service, &client])
        .map_err(|refusal| anyhow::anyhow!("{}: {}", refusal.code, refusal.message))?;
    Ok(service)
}

pub(super) fn finish_app(setup: &mut Setup) {
    if setup.host != plan::Host::Macos || setup.readiness.is_some() {
        return;
    }
    let stage = setup.program().join(stage_name(&setup.operation));
    let placement = stage.join(PLACEMENT);
    let app = placement.join(APP);
    if !app.exists() {
        return;
    }
    if !setup.receipt.reached(SetupPhase::Healthy) {
        setup.leave(
            app.display().to_string(),
            "AIRK kept the previous app because the replacement service was not started.",
            false,
        );
        return;
    }
    let retire = || -> Result<()> {
        let (original, program) = in_place::retained_prior_inventory(setup)?;
        let placement_pin = OpenedDirectory::open(&placement)?;
        require_stage_volume(&program, &placement_pin.open_child(OsStr::new(APP))?)?;
        let signing = original
            .signing
            .as_ref()
            .context("original signing identity missing")?;
        verify_app(&app, &original, signing)?;
        std::fs::remove_dir_all(&app)?;
        placement_pin.sync_all()?;
        Ok(())
    };
    if let Err(error) = retire() {
        setup.leave(
            app.display().to_string(),
            format!(
                "AIRK preserved the displaced app because it could not remove it safely. {error:#}"
            ),
            false,
        );
    }
}

pub(super) fn discard_stage(setup: &Setup) -> Result<()> {
    if setup.host == plan::Host::Macos && !setup.receipt.reached(SetupPhase::Healthy) {
        return Ok(());
    }
    let owner = setup.owner.as_ref().context("placement owner missing")?;
    let program = owner
        .pinned_root("program")?
        .context("program root not pinned")?;
    let pending = load_stage(owner, setup.host)?;
    let stage = pending.operation.parent().context("stage parent missing")?;
    let payload = stage.join(PAYLOAD);
    if setup.host == plan::Host::Macos {
        let placement = stage.join(PLACEMENT);
        match std::fs::read_dir(&placement) {
            Ok(mut entries) => {
                if entries.next().is_some() {
                    return Ok(());
                }
                std::fs::remove_dir(placement)?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    // Direct recovery leaves the reports and Stop result beside the request.
    // The staged program payload can be reclaimed independently.
    if setup.operation_path.parent() == Some(stage)
        && (!setup.receipt.leftovers.is_empty() || setup.receipt.stays_stopped())
    {
        match std::fs::remove_dir_all(payload) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        OpenedDirectory::open(stage)?.sync_all()?;
        return Ok(());
    }
    for entry in std::fs::read_dir(stage)? {
        let entry = entry?;
        let name = entry.file_name();
        if ![
            REQUEST,
            INVENTORY_FILE,
            PAYLOAD,
            "error.txt",
            "leftovers.txt",
            "leftovers-summary.txt",
            super::STAYS_STOPPED_FILE,
        ]
        .contains(&name.to_str().unwrap_or_default())
        {
            bail!(
                "the staging folder contains an unrecognized entry: {}",
                entry.path().display()
            );
        }
    }
    std::fs::remove_dir_all(stage)?;
    program.sync_all()?;
    Ok(())
}

fn inside_app(relative: &str) -> bool {
    relative.starts_with("AIRK.app/")
}

pub(super) fn verify_original_app(program: &Path, original: &PayloadInventory) -> Result<()> {
    let signing = original
        .signing
        .as_ref()
        .context("original application signing identity missing")?;
    verify_app(&program.join(APP), original, signing)
        .context("in_place_payload_unverified: AIRK.app could not be verified")
}

pub(super) fn verify_inventory_destination(setup: &Setup) -> Result<()> {
    let owner = setup.owner.as_ref().context("placement owner missing")?;
    let Target::Place { publication } = &owner.active.target else {
        bail!("replacement program is missing");
    };
    let prior = publication
        .prior
        .as_ref()
        .context("replacement has no predecessor")?;
    let approved = transaction::replacement_inventory(&files::pointer_path()?, prior)?
        .context("the original program inventory is unverified")?;
    let path = setup.program().join(INVENTORY_FILE);
    if let Err(error) = std::fs::symlink_metadata(&path) {
        if error.kind() == std::io::ErrorKind::NotFound {
            return Ok(());
        }
        return Err(error.into());
    }
    in_place::require_replacement_payload(&path)?;
    let raw = files::read_bounded(
        &path,
        airk_core::install_record::payload_inventory::MAX_INVENTORY_BYTES,
        false,
    )?;
    let digest = files::digest_bytes(&raw);
    ensure!(
        digest == approved || digest == setup.operation.payload_inventory_sha256,
        "AIRK will not replace {INVENTORY_FILE} because it cannot recognize the file. Restore it from the installed AIRK package and run the installer again."
    );
    Ok(())
}

fn verify_app(app: &Path, inventory: &PayloadInventory, signing: &Signing) -> Result<()> {
    let root = OpenedDirectory::open(app).context("the application bundle is unavailable")?;
    let expected: Vec<_> = inventory
        .files
        .iter()
        .filter_map(|(relative, entry)| {
            relative.strip_prefix("AIRK.app/").map(|name| (name, entry))
        })
        .collect();
    ensure!(
        !expected.is_empty(),
        "the inventory does not list an application bundle"
    );
    files::owned_folder(app)?;
    let (actual, directories) = files::list_program(app)?;
    for relative in directories {
        let directory = app.join(relative);
        files::owned_folder(&directory)?;
        require_stage_volume(&root, &OpenedDirectory::open(&directory)?)?;
    }
    ensure!(
        actual
            .iter()
            .map(String::as_str)
            .eq(expected.iter().map(|(name, _)| *name)),
        "the application bundle's files differ from the inventory"
    );
    for (name, entry) in expected {
        verify_file(&app.join(name), entry)
            .with_context(|| format!("could not verify application file {name}"))?;
    }
    verify_signature(signing, &[app])
        .map_err(|refusal| anyhow::anyhow!("{}: {}", refusal.code, refusal.message))?;
    ensure!(
        OpenedDirectory::open(app)?.identity()? == root.identity()?,
        "the application bundle changed during verification"
    );
    Ok(())
}

fn verify_file(
    path: &Path,
    entry: &airk_core::install_record::payload_inventory::InventoryFile,
) -> Result<()> {
    in_place::require_replacement_payload(path)?;
    ensure!(
        files::digest_file(path)? == (entry.sha256, entry.bytes),
        "its bytes differ from the payload inventory"
    );
    Ok(())
}
