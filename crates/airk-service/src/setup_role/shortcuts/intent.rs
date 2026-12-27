// SPDX-License-Identifier: Apache-2.0
//! Original-operation alias selection. Probes do not reserve or adopt output.
use super::*;
use crate::setup_role::CliAliasSelection;
use airk_ipc::private_record;
use airk_process::directory::OpenedDirectory;
use std::{collections::BTreeMap, ffi::OsStr, io};

const INTENT: &str = "cli-alias-intent.json";
const MAX_PATH_ENTRIES: usize = 256;
// The existing intent plus one compact entry position and reason per PATH slot.
const INTENT_LIMIT: usize = LIMIT + 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::setup_role) enum PathSkipReason {
    AccessDenied,
    UntrustedMountPoint,
}

impl PathSkipReason {
    pub(in crate::setup_role) fn receipt_reason(self) -> &'static str {
        match self {
            Self::AccessDenied => "cli_alias_path_skipped: Windows access denied (5)",
            Self::UntrustedMountPoint => {
                "cli_alias_path_skipped: Windows untrusted mount point (448)"
            }
        }
    }
}

pub(in crate::setup_role) type PathSkips = BTreeMap<usize, PathSkipReason>;

pub(in crate::setup_role) struct AliasContext {
    pub program: PathBuf,
    pub home: PathBuf,
    pub target: PathBuf,
    pub install_id: Incarnation,
    pub allow_owned: bool,
    pub lookup_directory: PathBuf,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::setup_role) struct Intent {
    schema: String,
    operation_sha256: Sha256Digest,
    pub alias: Option<String>,
    pub search_path: String,
    pub path_extensions: Vec<String>,
    pub lookup_directory: PathBuf,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub skipped_paths: PathSkips,
}

pub(in crate::setup_role) fn extensions() -> Result<Vec<String>> {
    #[cfg(windows)]
    {
        let mut values = vec![".exe".into(), ".com".into(), ".bat".into(), ".cmd".into()];
        if let Some(raw) = std::env::var_os("PATHEXT") {
            let raw = raw
                .into_string()
                .map_err(|_| anyhow::anyhow!("PATHEXT must be UTF-8"))?;
            ensure!(raw.len() <= 4096, "PATHEXT exceeds bound");
            for value in raw.split(';').filter(|s| !s.is_empty()) {
                ensure!(
                    value.starts_with('.')
                        && value.len() <= 32
                        && value[1..].bytes().all(|b| b.is_ascii_alphanumeric()),
                    "unsafe PATHEXT"
                );
                let value = value.to_ascii_lowercase();
                if !values.contains(&value) {
                    values.push(value);
                }
            }
        }
        ensure!(values.len() <= 32, "too many executable extensions");
        Ok(values)
    }
    #[cfg(not(windows))]
    {
        Ok(Vec::new())
    }
}

fn occupied(path: &Path) -> io::Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

pub(super) fn path_skip_reason(error: &io::Error) -> Option<PathSkipReason> {
    #[cfg(windows)]
    match error.raw_os_error().map(|code| code as u32) {
        Some(windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED) => {
            Some(PathSkipReason::AccessDenied)
        }
        Some(windows_sys::Win32::Foundation::ERROR_UNTRUSTED_MOUNT_POINT) => {
            Some(PathSkipReason::UntrustedMountPoint)
        }
        _ => None,
    }
    #[cfg(not(windows))]
    {
        let _ = error;
        None
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        a == b
            || a.to_string_lossy()
                .eq_ignore_ascii_case(&b.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

pub(in crate::setup_role) fn probe(
    context: &AliasContext,
    alias: &str,
    search_path: &str,
    path_extensions: &[String],
    skipped_paths: &mut PathSkips,
) -> Result<&'static str> {
    validate_alias(alias)?;
    ensure!(
        search_path.len() <= LIMIT && !search_path.contains('\0'),
        "PATH exceeds bound"
    );
    let wanted = expected(&context.home, &context.target, context.install_id, alias)?;
    let program = match OpenedDirectory::open(&context.program) {
        Ok(program) => Some(program),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let slot_exists = occupied(&wanted.launcher_path)?;
    #[cfg(unix)]
    let orphan_slot = slot_exists
        && !context.allow_owned
        && super::is_orphaned_launcher(&context.home, &context.target, alias)?;
    #[cfg(not(unix))]
    let orphan_slot = false;
    let owned = if slot_exists && context.allow_owned {
        match &program {
            Some(program) => available(
                program,
                &context.home,
                &context.target,
                context.install_id,
                alias,
            )?,
            None => false,
        }
    } else {
        orphan_slot
    };
    if slot_exists && !owned {
        return Ok("collision");
    }
    // A stage collision is relevant even before a destination exists.
    if let Some(program) = &program
        && !available(
            program,
            &context.home,
            &context.target,
            context.install_id,
            alias,
        )?
    {
        return Ok("collision");
    }
    let folders: Vec<_> = std::env::split_paths(OsStr::new(search_path)).collect();
    ensure!(
        folders.len() <= MAX_PATH_ENTRIES,
        "PATH has too many entries"
    );
    // The future alias directory is mandatory even when also on caller PATH.
    let destination = wanted
        .launcher_path
        .parent()
        .context("alias parent missing")?;
    let mut suffixes = vec![String::new()];
    suffixes.extend_from_slice(path_extensions);
    ensure!(suffixes.len() <= 33, "too many executable extensions");
    'folders: for (entry, folder) in folders
        .into_iter()
        .enumerate()
        .map(|(index, folder)| (Some(index), folder))
        .chain(std::iter::once((None, destination.to_owned())))
    {
        if entry.is_some_and(|index| skipped_paths.contains_key(&index)) {
            continue;
        }
        let folder = if folder.is_absolute() {
            folder
        } else {
            context.lookup_directory.join(folder)
        };
        for suffix in &suffixes {
            ensure!(
                suffix.is_empty()
                    || suffix.starts_with('.')
                        && suffix.len() <= 32
                        && suffix[1..].bytes().all(|b| b.is_ascii_alphanumeric()),
                "invalid extension snapshot"
            );
            let path = folder.join(format!("{alias}{suffix}"));
            if same_path(&path, &wanted.launcher_path) && owned {
                continue;
            }
            match occupied(&path) {
                Ok(true) => return Ok("collision"),
                Ok(false) => {}
                Err(error) => {
                    if let (Some(index), Some(reason)) = (entry, path_skip_reason(&error)) {
                        skipped_paths.insert(index, reason);
                        continue 'folders;
                    }
                    return Err(error.into());
                }
            }
        }
    }
    Ok(if owned { "owned" } else { "available" })
}

fn installed_choice(context: &AliasContext) -> Result<Option<Option<String>>> {
    if !context.allow_owned {
        return Ok(None);
    }
    let root = match OpenedDirectory::open(&context.program) {
        Ok(root) => root,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let previous = previous_alias(&root, &context.home, &context.target, context.install_id)?;
    let note = read_owner(&root, airk_ipc::install_shortcut::NOTE_OWNER)?
        .map(|bytes| {
            airk_ipc::install_shortcut::decode_note(
                &bytes,
                &context.home,
                &context.target,
                context.install_id,
            )
        })
        .transpose()?;
    if let Some((note, _)) = note {
        ensure!(
            note.alias == previous,
            "installed CLI alias receipts disagree"
        );
        return Ok(Some(note.alias));
    }
    Ok(previous.map(Some))
}

pub(in crate::setup_role) fn select(
    context: &AliasContext,
    choice: &CliAliasSelection,
    search_path: &str,
) -> Result<Intent> {
    let retained = if matches!(choice, CliAliasSelection::Auto) {
        installed_choice(context)?
    } else {
        None
    };
    let path_extensions = if matches!(choice, CliAliasSelection::None) || retained == Some(None) {
        Vec::new()
    } else {
        extensions()?
    };
    let mut skipped_paths = PathSkips::new();
    let alias = match choice {
        CliAliasSelection::None => None,
        CliAliasSelection::Named(name) => {
            if probe(
                context,
                name,
                search_path,
                &path_extensions,
                &mut skipped_paths,
            )? == "collision"
            {
                #[cfg(unix)]
                if let Some((launcher, old_target, reason)) =
                    super::unverified_orphaned_launcher(&context.home, &context.target, name)
                {
                    anyhow::bail!(
                        "cli_alias_collision: selected alias is occupied (left {} in place because {} could not be confirmed deleted: {reason})",
                        launcher.display(),
                        old_target.display()
                    );
                }
                anyhow::bail!("cli_alias_collision: selected alias is occupied");
            }
            Some(name.clone())
        }
        CliAliasSelection::Auto if retained.is_some() => {
            let alias = retained.flatten();
            if let Some(name) = &alias {
                ensure!(
                    probe(
                        context,
                        name,
                        search_path,
                        &path_extensions,
                        &mut skipped_paths
                    )? != "collision",
                    "cli_alias_collision: previously selected alias is occupied"
                );
            }
            alias
        }
        CliAliasSelection::Auto => {
            let mut chosen = None;
            for index in 0..10000 {
                let name = if index == 0 {
                    "rk".into()
                } else {
                    format!("rk{index}")
                };
                if probe(
                    context,
                    &name,
                    search_path,
                    &path_extensions,
                    &mut skipped_paths,
                )? != "collision"
                {
                    chosen = Some(name);
                    break;
                }
            }
            Some(chosen.context("cli_alias_exhausted: rk through rk9999 are occupied")?)
        }
    };
    Ok(Intent {
        schema: "airk-cli-alias-intent/1".into(),
        operation_sha256: Sha256Digest::from_bytes([0; 32]),
        alias,
        search_path: search_path.into(),
        path_extensions,
        lookup_directory: context.lookup_directory.clone(),
        skipped_paths,
    })
}

pub(in crate::setup_role) fn load_intent(
    operation_path: &Path,
    operation_sha256: Sha256Digest,
) -> Result<Option<Intent>> {
    let root = OpenedDirectory::open(
        operation_path
            .parent()
            .context("operation parent missing")?,
    )?;
    let Some(bytes) = private_record::read_private_at(&root, INTENT, INTENT_LIMIT)? else {
        return Ok(None);
    };
    Ok(Some(validate_intent(&bytes, operation_sha256)?))
}

fn validate_intent(bytes: &[u8], operation_sha256: Sha256Digest) -> Result<Intent> {
    let saved: Intent = serde_json::from_slice(bytes)?;
    ensure!(
        saved.schema == "airk-cli-alias-intent/1" && saved.operation_sha256 == operation_sha256,
        "CLI alias intent differs from original operation"
    );
    ensure!(
        saved.lookup_directory.is_absolute(),
        "alias lookup directory must be absolute"
    );
    if let Some(alias) = &saved.alias {
        validate_alias(alias)?;
    }
    ensure!(
        saved.search_path.len() <= LIMIT && !saved.search_path.contains('\0'),
        "invalid intent PATH"
    );
    let entries = std::env::split_paths(OsStr::new(&saved.search_path)).count();
    ensure!(
        entries <= MAX_PATH_ENTRIES && saved.skipped_paths.keys().all(|index| *index < entries),
        "invalid skipped PATH entry position"
    );
    Ok(saved)
}

#[cfg(windows)]
pub(in crate::setup_role) fn has_recovery_intent(root: &OpenedDirectory) -> bool {
    // Refuse a malformed or unowned intent during the authenticated copy.
    !matches!(
        private_record::read_private_at(root, INTENT, INTENT_LIMIT),
        Ok(None)
    )
}

#[cfg(windows)]
pub(in crate::setup_role) fn retain_intent(
    source: &OpenedDirectory,
    destination: &OpenedDirectory,
    operation_sha256: Sha256Digest,
) -> Result<()> {
    let bytes = private_record::read_private_at(source, INTENT, INTENT_LIMIT)?
        .context("the admitted setup shortcut choice disappeared")?;
    validate_intent(&bytes, operation_sha256)?;
    if let Some(prior) = private_record::read_private_at(destination, INTENT, INTENT_LIMIT)? {
        ensure!(
            prior == bytes,
            "the continued setup has a different saved shortcut choice"
        );
    } else {
        private_record::write_private_at(destination, INTENT, &bytes, INTENT_LIMIT, false)?;
        destination.sync_all()?;
    }
    Ok(())
}

pub(in crate::setup_role) fn bind(
    operation_path: &Path,
    operation_sha256: Sha256Digest,
    context: &AliasContext,
    choice: Option<&CliAliasSelection>,
    search_path: Option<&str>,
    admitted: bool,
) -> Result<Option<Intent>> {
    let saved = load_intent(operation_path, operation_sha256)?;
    let Some(choice) = choice else {
        ensure!(search_path.is_none(), "alias search path without selection");
        return Ok(saved);
    };
    ensure!(
        !admitted,
        "CLI alias choice overrides the original admitted setup intent"
    );
    let search_path = match choice {
        CliAliasSelection::None => {
            ensure!(
                search_path.is_none(),
                "no-alias does not accept search path"
            );
            ""
        }
        _ => search_path.context("alias selection requires original PATH")?,
    };
    let mut intent = select(context, choice, search_path)?;
    intent.operation_sha256 = operation_sha256;
    let root = OpenedDirectory::open(
        operation_path
            .parent()
            .context("operation parent missing")?,
    )?;
    private_record::write_private_at(
        &root,
        INTENT,
        &serde_json::to_vec(&intent)?,
        INTENT_LIMIT,
        saved.is_some(),
    )?;
    Ok(Some(intent))
}

pub(super) use airk_ipc::install_shortcut::read_owner;
