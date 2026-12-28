// SPDX-License-Identifier: Apache-2.0
//! Ignore rules captured through the same protected source reader as documents.
//! The ignore crate compiles/matches supplied lines, but opens no policy inputs.
//!
//! The walker also keeps a digest of what it captured, for file checks
//! (Decision 186): for each directory, the state of its `.git` and each of its
//! four controls, present with its bytes or absent; for the walk, the
//! locations of the global configuration and each global control it captured.
//! A file's stamp is the chain from the global digest through every directory
//! from the volume root down to the file's own ([`ProtectedIgnore::rules_of`]).
//! These are the bytes that built the matcher that admitted the file, so no
//! control is read twice.
use crate::{
    file_checks::Environment, native_name_boundary::NativeNameBoundaryUnavailable,
    remembered_folders::RememberedFolders,
};
use airk_core::{
    identity::{Sha256Digest, framed_digest},
    source_policy::SourcePolicy,
};
use anyhow::{Context, Result, ensure};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

mod git_reference;
pub use git_reference::GitReferenceFailure;

pub(crate) const MAX_FILE_BYTES: usize = 64 * 1024;
pub(crate) const MAX_CONTROL_BYTES: usize = 1024 * 1024;
pub(crate) const MAX_DIRECTORIES: usize = 32768;

fn refused(reason: &'static str) -> anyhow::Error {
    NativeNameBoundaryUnavailable::new(reason).into()
}

/// A protected walk that stood in for the ordinary one withheld a branch or
/// refused. Its caller repeats the walk as the ordinary one.
#[derive(Debug)]
pub(crate) struct WalkRepeated;

impl std::fmt::Display for WalkRepeated {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "the protected walk withheld a branch or refused; it is repeated as the ordinary walk",
        )
    }
}

impl std::error::Error for WalkRepeated {}

/// One captured control as a digest field: its bytes, or its absence.
fn captured_field(text: Option<&str>) -> Vec<u8> {
    match text {
        Some(text) => [b"present:".as_slice(), &Sha256::digest(text.as_bytes())].concat(),
        None => b"absent".to_vec(),
    }
}

fn path_field(path: &Path) -> Vec<u8> {
    path.as_os_str().as_encoded_bytes().to_vec()
}

fn optional_field(value: Option<&OsStr>) -> Vec<u8> {
    match value {
        Some(value) => [b"some:".as_slice(), value.as_encoded_bytes()].concat(),
        None => b"none".to_vec(),
    }
}

fn digest(domain: &[u8], fields: &[Vec<u8>]) -> Sha256Digest {
    framed_digest(
        domain,
        &fields.iter().map(Vec::as_slice).collect::<Vec<_>>(),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Decision {
    None,
    Ignore,
    Whitelist,
    /// The path lies in a branch whose own rules cannot be established.
    Withheld,
}

impl Decision {
    /// For a caller that checks one path and has no branch to report.
    pub(crate) fn established(self) -> Result<Self> {
        ensure!(
            self != Self::Withheld,
            refused("ignore_control_git_reference")
        );
        Ok(self)
    }
}

/// A symbolic link, a junction or another reparse point.
pub(crate) fn is_alias(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

/// What `.git` offers as the holder of a directory's `info/exclude`.
enum GitControl {
    Absent,
    Directory,
    /// A marker file, a link, or a directory that shares another repository's
    /// rules. Its target is never followed.
    Reference,
}

fn git_control(git: &Path) -> Result<GitControl> {
    let unavailable = |what: &str, path: &Path, error: std::io::Error| {
        refused("ignore_control_metadata").context(format!(
            "{what} {}: {error} (native {:?})",
            path.display(),
            error.raw_os_error()
        ))
    };
    match entry(git) {
        Ok(None) => return Ok(GitControl::Absent),
        Ok(Some(found)) if !found.is_dir() || is_alias(&found) => {
            return Ok(GitControl::Reference);
        }
        Ok(Some(_)) => (),
        Err(error) => return Err(unavailable("ignore directory metadata", git, error)),
    }
    let shared = git.join("commondir");
    match entry(&shared) {
        Ok(None) => Ok(GitControl::Directory),
        Ok(Some(_)) => Ok(GitControl::Reference),
        Err(error) => Err(unavailable("ignore commondir metadata", &shared, error)),
    }
}

/// One directory entry itself, never what it links to. Only a definite absence is
/// `None`: a link without a target is present, and an unreadable entry is an error.
fn entry(path: &Path) -> std::io::Result<Option<fs::Metadata>> {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    match fs::symlink_metadata(path) {
        Ok(found) => Ok(Some(found)),
        Err(error) if matches!(error.kind(), NotFound | NotADirectory) => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) struct ProtectedIgnore {
    root: PathBuf,
    policy: Option<SourcePolicy>,
    charged: usize,
    directories: BTreeMap<PathBuf, [Gitignore; 4]>,
    /// Nested branches whose own rules cannot be established. None of their
    /// rules was read, so no other branch depends on them.
    withheld: BTreeSet<PathBuf>,
    failure: Option<&'static str>,
    global: Gitignore,
    /// The administrative directories of ancestor worktrees with proved backlinks.
    git_worktrees: BTreeMap<PathBuf, PathBuf>,
    /// Checkouts proved by a backlink, including those inside Git metadata.
    git_checkouts: BTreeSet<PathBuf>,
    /// Proved administrative directories are unavailable as source evidence.
    git_metadata: BTreeSet<PathBuf>,
    captures: crate::control_capture::Owner,
    remembered: RememberedFolders,
    root_blocked: bool,
    controls: Option<std::sync::Arc<crate::control_snapshot::ControlSnapshot>>,
    /// The digest of each loaded directory's captured controls.
    digests: BTreeMap<PathBuf, Sha256Digest>,
    /// The digest of the global locations and controls captured.
    global_digest: Option<Sha256Digest>,
    /// Stamps by directory, from the global digest down.
    chains: BTreeMap<PathBuf, Sha256Digest>,
}

impl ProtectedIgnore {
    /// The walker of a folder with permanent restrictions, or of a scan with
    /// file checks; `policy`, if any, is checked for every control.
    /// `environment` locates the global configuration.
    pub(crate) fn new(
        root: &Path,
        policy: Option<&SourcePolicy>,
        remembered: &RememberedFolders,
        environment: &Environment,
    ) -> Result<Self> {
        let mut selected = Self::local_with_controls(root, policy, remembered, None)?;
        if !selected.root_blocked {
            selected.global = selected.global_rules(environment)?;
        }
        Ok(selected)
    }

    pub(crate) fn tracked(
        root: &Path,
        policy: Option<&SourcePolicy>,
        remembered: &RememberedFolders,
        controls: std::sync::Arc<crate::control_snapshot::ControlSnapshot>,
    ) -> Result<Self> {
        let mut selected = Self::local_with_controls(root, policy, remembered, Some(controls))?;
        if !selected.root_blocked {
            selected.global = selected.global_rules(&Environment::native())?;
        }
        Ok(selected)
    }
    #[cfg(test)]
    fn local(root: &Path, policy: &SourcePolicy) -> Result<Self> {
        Self::local_with_controls(root, Some(policy), &RememberedFolders::none(), None)
    }
    fn local_with_controls(
        root: &Path,
        policy: Option<&SourcePolicy>,
        remembered: &RememberedFolders,
        controls: Option<std::sync::Arc<crate::control_snapshot::ControlSnapshot>>,
    ) -> Result<Self> {
        let root = root.to_path_buf();
        let mut selected = Self {
            global: Gitignore::empty(),
            captures: crate::control_capture::Owner::new(remembered.clone()),
            remembered: remembered.clone(),
            git_worktrees: BTreeMap::new(),
            git_checkouts: BTreeSet::new(),
            git_metadata: BTreeSet::new(),
            root,
            policy: policy.cloned(),
            charged: 0,
            directories: BTreeMap::new(),
            withheld: BTreeSet::new(),
            failure: None,
            root_blocked: false,
            controls,
            digests: BTreeMap::new(),
            global_digest: None,
            chains: BTreeMap::new(),
        };
        if let Some(controls) = &selected.controls {
            controls.record_environment(&selected.root)?;
        }
        let root_text = selected
            .root
            .to_str()
            .ok_or_else(|| refused("ignore_control_locator"))?;
        selected.root_blocked = policy
            .map(|policy| crate::permanent_policy::allows_checked(policy, root_text, "", true))
            .transpose()?
            .is_some_and(|allowed| !allowed);
        if selected.root_blocked {
            return Ok(selected);
        }
        if let Some(policy) = policy {
            crate::permanent_policy::qualify_discovery_directory(policy, root_text, "")?;
        } else {
            crate::native_name_boundary::qualify(&selected.root, "", true)?;
        }
        // The explicit walk root has its own controls even when no child is
        // eligible. Ancestor controls retain their existing precedence.
        let ancestors = selected
            .root
            .ancestors()
            .map(Path::to_path_buf)
            .collect::<Vec<_>>();
        ensure!(ancestors.len() <= 256, refused("ignore_control_depth"));
        for parent in ancestors.into_iter().rev() {
            selected.directory(&parent)?;
        }
        ensure!(
            !selected.is_git_metadata(&selected.root),
            git_reference::GitReferenceFailure::Unsupported
        );
        Ok(selected)
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    fn is_git_metadata(&self, path: &Path) -> bool {
        use git_reference::at_or_below;
        self.git_metadata.iter().any(|metadata| {
            at_or_below(path, metadata)
                && !self.git_checkouts.iter().any(|checkout| {
                    at_or_below(path, checkout)
                        && at_or_below(checkout, metadata)
                        && !at_or_below(metadata, checkout)
                })
        })
    }

    fn capture(&mut self, path: &Path) -> Result<Option<String>> {
        self.capture_with_limit(path, MAX_FILE_BYTES, false)
    }

    fn reference_control(&mut self, path: &Path, limit: usize) -> Result<Option<String>> {
        self.capture_with_limit(path, limit, true)
    }

    fn capture_with_limit(
        &mut self,
        path: &Path,
        limit: usize,
        git_reference: bool,
    ) -> Result<Option<String>> {
        let path = std::path::absolute(path).map_err(|_| refused("ignore_control_locator"))?;
        let captured = if git_reference {
            crate::control_capture::strict_path(&path, &self.remembered)?
        } else if let Some(controls) = &self.controls {
            controls.capture_path(&path)?
        } else {
            self.captures.path(&path)?
        };
        if git_reference || self.controls.is_some() {
            captured.qualify(false)?;
        }
        let metadata = match captured.metadata() {
            Ok(value) => value,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if let Some(controls) = &self.controls {
                    controls.absent_qualified(&path)?;
                }
                return Ok(None);
            }
            Err(error) => {
                let error = anyhow::Error::new(error);
                let error = if git_reference {
                    error.context("Git control metadata")
                } else {
                    error.context(format!("ignore control metadata {}", path.display()))
                };
                return Err(error.context(NativeNameBoundaryUnavailable::new(
                    "ignore_control_metadata",
                )));
            }
        };
        ensure!(
            metadata.file && !metadata.symlink,
            refused("aliased_ignore_control")
        );
        #[cfg(windows)]
        {
            ensure!(
                metadata.attributes & 0x400 == 0,
                refused("aliased_ignore_control")
            );
        }
        ensure!(
            self.policy
                .as_ref()
                .map(
                    |policy| crate::permanent_policy::allows_absolute_control_input_checked(
                        policy, &path
                    )
                )
                .transpose()?
                .unwrap_or(true),
            refused("excluded_ignore_control")
        );
        // A local control may have a second native spelling, such as a
        // Windows short name. Enforce denies on both before opening bytes.
        let physical = if git_reference {
            git_reference::canonical_control_file(&path)?
        } else {
            captured.physical()
        };
        if physical != path
            && let Some(policy) = &self.policy
        {
            ensure!(
                crate::permanent_policy::allows_absolute_control_input_checked(policy, &physical)?,
                refused("excluded_ignore_control")
            );
        }
        let length =
            usize::try_from(metadata.bytes).map_err(|_| refused("ignore_control_budget"))?;
        let allowance = length
            .checked_add(1)
            .ok_or_else(|| refused("ignore_control_budget"))?;
        ensure!(
            length <= limit && allowance <= MAX_CONTROL_BYTES.saturating_sub(self.charged),
            refused("ignore_control_budget")
        );
        // A failed capture still consumes its allowance. The reader never follows
        // an input/ancestor link and verifies held identity and pathname afterward.
        self.charged += allowance;
        let bytes = {
            let _stage = airk_core::stage_timing::scope("scan.control.ignore");
            captured.read(limit, allowance).map_err(|error| {
                if git_reference {
                    error.context(NativeNameBoundaryUnavailable::new(
                        "ignore_control_unavailable",
                    ))
                } else {
                    refused("ignore_control_unavailable")
                }
            })?
        };
        crate::read_counts::read(crate::read_counts::Kind::Ignore, bytes.len());
        ensure!(bytes.len() <= limit, refused("ignore_control_budget"));
        if let Some(controls) = &self.controls {
            controls.file(&path, &bytes)?;
        }
        String::from_utf8(bytes)
            .map(Some)
            .context(NativeNameBoundaryUnavailable::new(
                "ignore_control_encoding",
            ))
    }

    /// The matcher of one control, and the control as a digest field.
    fn compile(&mut self, base: &Path, path: &Path) -> Result<(Gitignore, Vec<u8>)> {
        let captured = self.capture(path)?;
        Self::compile_captured(base, path, captured)
    }

    fn compile_captured(
        base: &Path,
        path: &Path,
        captured: Option<String>,
    ) -> Result<(Gitignore, Vec<u8>)> {
        let mut builder = GitignoreBuilder::new(base);
        let field = captured_field(captured.as_deref());
        if let Some(text) = captured {
            for line in control_lines(&text) {
                builder
                    .add_line(Some(path.to_path_buf()), line)
                    .context(NativeNameBoundaryUnavailable::new("ignore_control_pattern"))?;
            }
        }
        let matcher = builder
            .build()
            .context(NativeNameBoundaryUnavailable::new("ignore_control_pattern"))?;
        Ok((matcher, field))
    }

    /// Whether this nested directory must be withheld with everything below it.
    /// Ask on admitting a directory, before any child is examined. The answer
    /// reads metadata only, and other branches keep their own rules.
    ///
    /// Only a reference that was seen withholds a branch. A refused check says
    /// nothing about the branch, and a walk that left it out would report its
    /// files as gone. It fails the matcher, like a rule file that cannot be read.
    pub(crate) fn withholds(&mut self, path: &Path) -> Result<bool> {
        if self.withheld.contains(path) {
            return Ok(true);
        }
        if !self.may_withhold(path) {
            return Ok(false);
        }
        match git_control(&path.join(".git")) {
            Ok(GitControl::Reference) => {
                self.withheld.insert(path.to_path_buf());
                Ok(true)
            }
            Ok(GitControl::Absent | GitControl::Directory) => Ok(false),
            Err(error) => Err(self.latch(git_reference::capture_failure(error))),
        }
    }

    /// No later question to this matcher is answered after a failure. Only a
    /// fresh matcher may observe repaired controls.
    fn latch(&mut self, error: anyhow::Error) -> anyhow::Error {
        self.failure = Some(
            error
                .downcast_ref::<NativeNameBoundaryUnavailable>()
                .map_or(
                    "ignore_control_unavailable",
                    NativeNameBoundaryUnavailable::reason,
                ),
        );
        error
    }

    /// The withheld directory at or above a path.
    pub(crate) fn branch_of<'a>(&self, path: &'a Path) -> Option<&'a Path> {
        path.ancestors()
            .find(|ancestor| self.withheld.contains(*ancestor))
    }

    /// Rules of the root and its ancestors govern every path, so their failure
    /// stays fatal. A tracked refresh cannot record a withheld branch in its
    /// baseline and refuses as a whole.
    fn may_withhold(&self, path: &Path) -> bool {
        self.failure.is_none()
            && self.controls.is_none()
            && path != self.root
            && path.starts_with(&self.root)
            && self.withheld.len() < MAX_DIRECTORIES
    }

    /// `false` means the directory is withheld.
    fn directory(&mut self, path: &Path) -> Result<bool> {
        if let Some(reason) = self.failure {
            return Err(refused(reason));
        }
        if self.directories.contains_key(path) {
            return Ok(true);
        }
        if self.withholds(path)? {
            return Ok(false);
        }
        // A partial directory snapshot cannot be retried by another source
        // reference.
        match self.load_directory(path) {
            Ok(()) => Ok(true),
            Err(error) => Err(self.latch(error)),
        }
    }

    fn load_directory(&mut self, path: &Path) -> Result<()> {
        ensure!(
            self.directories.len() < MAX_DIRECTORIES,
            refused("ignore_control_budget")
        );
        let git = path.join(".git");
        let restricted_ancestor = self.root.starts_with(path)
            && self
                .policy
                .as_ref()
                .is_some_and(crate::permanent_policy::restricts);
        let git_entry = if restricted_ancestor {
            entry(&git)
                .context("Git marker metadata")
                .map_err(git_reference::capture_failure)?
        } else {
            None
        };
        if restricted_ancestor
            && git_entry.is_none()
            && git_reference::is_repository_directory(path)
        {
            self.git_metadata.insert(path.to_path_buf());
        }
        let in_metadata = self.is_git_metadata(path);
        let reference = git_entry
            .as_ref()
            .is_some_and(|entry| !entry.is_dir() || is_alias(entry));
        // Only the marker of a proved checkout can reopen source scope below
        // a Git directory. Preserve user rules on its way to the checkout.
        if in_metadata && !reference {
            if let Some(controls) = &self.controls
                && git_entry.is_none()
            {
                controls.absent_qualified(&git)?;
            }
            let (airk, airk_field) = self.compile(path, &path.join(".airkignore"))?;
            let (ignore, ignore_field) = self.compile(path, &path.join(".ignore"))?;
            self.digests.insert(
                path.to_path_buf(),
                digest(
                    b"airk/ignore-rules/directory/2",
                    &[b"git:metadata".to_vec(), airk_field, ignore_field],
                ),
            );
            self.directories.insert(
                path.to_path_buf(),
                [airk, ignore, Gitignore::empty(), Gitignore::empty()],
            );
            return Ok(());
        }
        let (git_state, linked_exclude) = if reference {
            let exclude = git_reference::excludes(self, path, &git, in_metadata)?;
            (b"git:linked".to_vec(), Some(exclude))
        } else {
            if self.controls.is_some() {
                crate::control_snapshot::qualify_locator(&git, true)?;
            }
            let git_state = match git_control(&git)? {
                GitControl::Reference => return Err(refused("ignore_control_git_reference")),
                GitControl::Directory => {
                    if restricted_ancestor && git_reference::at_or_below(&self.root, &git) {
                        self.git_metadata.insert(git.clone());
                    }
                    if let Some(controls) = &self.controls {
                        controls.directory_qualified(&git)?;
                    }
                    b"git:directory".to_vec()
                }
                GitControl::Absent => {
                    if let Some(controls) = &self.controls {
                        controls.absent_qualified(&git)?;
                    }
                    b"git:absent".to_vec()
                }
            };
            (git_state, None)
        };
        if linked_exclude.is_none()
            && let Some(controls) = self.controls.clone()
        {
            let commondir = git.join("commondir");
            crate::control_snapshot::qualify_locator(&commondir, false)?;
            ensure!(
                matches!(fs::symlink_metadata(&commondir),Err(error) if error.kind()==std::io::ErrorKind::NotFound),
                refused("ignore_control_git_reference")
            );
            controls.absent_qualified(&commondir)?;
        }
        let (airk, airk_field) = self.compile(path, &path.join(".airkignore"))?;
        let (ignore, ignore_field) = self.compile(path, &path.join(".ignore"))?;
        let (git_rules, git_field) = self.compile(path, &path.join(".gitignore"))?;
        let (exclude, exclude_field) = if let Some(exclude) = linked_exclude {
            let captured = self
                .reference_control(&exclude, MAX_FILE_BYTES)
                .map_err(git_reference::capture_failure)?;
            Self::compile_captured(path, &exclude, captured)
                .map_err(git_reference::capture_failure)?
        } else {
            self.compile(path, &git.join("info").join("exclude"))?
        };
        let fields = [
            git_state,
            airk_field,
            ignore_field,
            git_field,
            exclude_field,
        ];
        self.digests.insert(
            path.to_path_buf(),
            digest(b"airk/ignore-rules/directory/2", &fields),
        );
        self.directories
            .insert(path.to_path_buf(), [airk, ignore, git_rules, exclude]);
        Ok(())
    }

    /// The stamp of the controls that apply to the files directly in
    /// `directory`: the global digest, then each directory from the volume
    /// root down, with its name and the digest of its captured controls.
    /// `None` if a directory on the way was not loaded, or the walker has
    /// failed: such a file has no stamp and is opened. A withheld branch is
    /// never walked, so no file below it asks.
    pub(crate) fn rules_of(&mut self, directory: &Path) -> Option<Sha256Digest> {
        if self.failure.is_some() {
            return None;
        }
        let global = self.global_digest?;
        let mut missing = Vec::new();
        let mut current = Some(directory);
        let mut chain = loop {
            let Some(at) = current else {
                break global;
            };
            if let Some(chain) = self.chains.get(at) {
                break *chain;
            }
            missing.push(at.to_path_buf());
            current = at.parent();
        };
        for directory in missing.into_iter().rev() {
            let own = *self.digests.get(&directory)?;
            chain = digest(
                b"airk/ignore-rules/chain/2",
                &[
                    chain.as_bytes().to_vec(),
                    path_field(&directory),
                    own.as_bytes().to_vec(),
                ],
            );
            self.chains.insert(directory, chain);
        }
        Some(chain)
    }

    pub(crate) fn decision(&mut self, relative: &Path, is_dir: bool) -> Result<Decision> {
        if self.root_blocked {
            return Ok(Decision::Ignore);
        }
        ensure!(
            relative
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_))),
            refused("ignore_control_locator")
        );
        let path = self.root.join(relative);
        if self.is_git_metadata(&path) {
            return Ok(Decision::Ignore);
        }
        let parents = path
            .parent()
            .ok_or_else(|| refused("ignore_control_locator"))?
            .ancestors()
            .map(Path::to_path_buf)
            .collect::<Vec<_>>();
        ensure!(parents.len() <= 256, refused("ignore_control_depth"));
        for parent in parents.iter().rev() {
            if !self.directory(parent)? {
                return Ok(Decision::Withheld);
            }
        }
        // AIRK custom rules outrank .ignore, which outranks Git rules. Within a
        // family the nearest directory wins, including explicit negation.
        #[expect(
            clippy::needless_range_loop,
            reason = "each precedence level selects the same rule family across all ancestors"
        )]
        for family in 0..4 {
            for parent in &parents {
                match self.directories[parent][family].matched(&path, is_dir) {
                    ignore::Match::Ignore(_) => return Ok(Decision::Ignore),
                    ignore::Match::Whitelist(_) => return Ok(Decision::Whitelist),
                    ignore::Match::None => (),
                }
            }
        }
        Ok(match self.global.matched(&path, is_dir) {
            ignore::Match::Ignore(_) => Decision::Ignore,
            ignore::Match::Whitelist(_) => Decision::Whitelist,
            ignore::Match::None => Decision::None,
        })
    }

    fn global_rules(&mut self, environment: &Environment) -> Result<Gitignore> {
        let located = [
            optional_field(environment.current_dir.as_deref().map(Path::as_os_str)),
            optional_field(environment.home.as_deref().map(Path::as_os_str)),
            optional_field(environment.git_config_global.as_deref()),
            optional_field(environment.git_config_system.as_deref()),
            optional_field(environment.xdg_config_home.as_deref()),
        ];
        // WalkBuilder anchors global rules to its current working directory,
        // independently of each selected source root. If CWD is unavailable,
        // the ordinary adapter skips global controls entirely.
        let Some(base) = environment.current_dir.clone() else {
            self.global_digest = Some(digest(b"airk/ignore-rules/global/2", &located));
            return Ok(Gitignore::empty());
        };
        let home = environment.home.clone();
        let xdg = environment
            .xdg_config_home
            .clone()
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|p| p.join(".config")));
        let mut candidates = Vec::new();
        if let Some(path) = &environment.git_config_global {
            candidates.push(PathBuf::from(path));
        }
        if let Some(home) = &home {
            candidates.push(home.join(".gitconfig"));
        }
        if let Some(xdg) = &xdg {
            candidates.push(xdg.join("git").join("config"));
        }
        candidates.push(
            environment
                .git_config_system
                .clone()
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("/etc/gitconfig")),
        );
        let fallback = xdg.map(|xdg| xdg.join("git").join("ignore"));
        let mut fields = located.to_vec();
        let global = self.global_rules_from(
            &base,
            &candidates,
            fallback.as_deref(),
            home.as_deref(),
            &mut fields,
        )?;
        self.global_digest = Some(digest(b"airk/ignore-rules/global/2", &fields));
        Ok(global)
    }

    /// The global matcher. `fields` receives each location captured and what
    /// it held, in order.
    fn global_rules_from(
        &mut self,
        base: &Path,
        candidates: &[PathBuf],
        fallback: Option<&Path>,
        home: Option<&Path>,
        fields: &mut Vec<Vec<u8>>,
    ) -> Result<Gitignore> {
        for config in candidates {
            let text = self.capture(config)?;
            fields.push(path_field(config));
            fields.push(captured_field(text.as_deref()));
            if let Some(text) = text
                && let Some(path) = excludes_path(&text, home)?
            {
                return self.excludes(base, &path, fields);
            }
        }
        match fallback {
            Some(path) => self.excludes(base, path, fields),
            None => {
                fields.push(b"excludes:none".to_vec());
                Ok(Gitignore::empty())
            }
        }
    }

    fn excludes(
        &mut self,
        base: &Path,
        path: &Path,
        fields: &mut Vec<Vec<u8>>,
    ) -> Result<Gitignore> {
        let (matcher, field) = self.compile(base, path)?;
        fields.push(path_field(path));
        fields.push(field);
        Ok(matcher)
    }
}

/// The lines of a captured control as the pinned ordinary reader takes them
/// (`ignore` 0.4.33, `GitignoreBuilder::add`, which reads with
/// `BufRead::lines`): split after each `\n`, that `\n` and one `\r` before it
/// removed, a last line without `\n` kept as it is, and every leading
/// byte-order mark of the first line removed (`trim_start_matches`). Each line
/// then goes to the same `GitignoreBuilder::add_line`.
fn control_lines(text: &str) -> impl Iterator<Item = &str> {
    text.split_inclusive('\n')
        .enumerate()
        .map(|(number, line)| {
            let line = match line.strip_suffix('\n') {
                Some(line) => line.strip_suffix('\r').unwrap_or(line),
                None => line,
            };
            if number == 0 {
                line.trim_start_matches('\u{feff}')
            } else {
                line
            }
        })
}

/// `core.excludesFile` as the pinned ordinary reader finds it in one
/// configuration file (`ignore` 0.4.33, `parse_excludes_file`): the first
/// match of the same pattern anywhere in the file, `~` replaced by the home
/// directory. A file without a match gives `None`, so the next candidate is
/// read, as there. A value that is not one plain path, or a `~` without a
/// home directory, refuses, so the walk is repeated as the ordinary one
/// instead of reading another file.
fn excludes_path(text: &str, home: Option<&Path>) -> Result<Option<PathBuf>> {
    static PATTERN: std::sync::OnceLock<regex::bytes::Regex> = std::sync::OnceLock::new();
    let pattern = PATTERN.get_or_init(|| {
        regex::bytes::Regex::new(r#"(?im-u)^\s*excludesfile\s*=\s*"?\s*(\S+?)\s*"?\s*$"#)
            .expect("the excludes-file pattern compiles")
    });
    let Some(found) = pattern
        .captures(text.as_bytes())
        .and_then(|captures| captures.get(1))
    else {
        return Ok(None);
    };
    let Ok(value) = std::str::from_utf8(found.as_bytes()) else {
        return Ok(None);
    };
    ensure!(
        value.len() <= 4096
            && !value
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || c == '"'),
        refused("ignore_control_config")
    );
    let value = if value.contains('~') {
        let home = home
            .and_then(Path::to_str)
            .ok_or_else(|| refused("ignore_control_config"))?;
        value.replace('~', home)
    } else {
        value.to_owned()
    };
    Ok(Some(PathBuf::from(value)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::{
        identity::{Incarnation, Sha256Digest},
        index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, SourceRootId},
        source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourceRoot},
    };

    /// Each control is read by the pinned ordinary reader
    /// (`GitignoreBuilder::add` on the file) and through `control_lines`; both
    /// matchers decide every candidate alike. The expectations written by hand
    /// show that the cases matter: two byte-order marks before a whitelist,
    /// one before a later line (kept, so that line matches nothing), CRLF,
    /// a lone `\r` at the end, an escaped `!` and a trailing escaped space.
    #[test]
    fn control_lines_are_the_ordinary_readers_lines() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let base = dir.path().canonicalize()?;
        let control = base.join(".gitignore");
        // Each name, and whether the control ignores it (`Some(true)`),
        // whitelists it (`Some(false)`) or says nothing (`None`).
        type Decisions<'a> = &'a [(&'a str, Option<bool>)];
        let cases: [(&str, Decisions<'_>); 7] = [
            (
                "\u{feff}\u{feff}!keep.txt\r\n",
                &[("keep.txt", Some(false)), ("a.txt", None)],
            ),
            (
                "*.txt\r\n!keep.txt\n",
                &[("keep.txt", Some(false)), ("a.txt", Some(true))],
            ),
            (
                "*.md\n\u{feff}*.rs\n",
                &[("a.md", Some(true)), ("a.rs", None)],
            ),
            ("*.log\r", &[("a.log", Some(true)), ("a.lo", None)]),
            ("\\!bang\n#c\n", &[("!bang", Some(true)), ("#c", None)]),
            ("space\\ \n", &[("space ", Some(true)), ("space", None)]),
            ("", &[("a.txt", None)]),
        ];
        let decided = |matcher: &Gitignore, name: &str| {
            let found = matcher.matched(base.join(name), false);
            if found.is_ignore() {
                Some(true)
            } else if found.is_whitelist() {
                Some(false)
            } else {
                None
            }
        };
        for (text, expected) in cases {
            fs::write(&control, text)?;
            let mut ordinary = GitignoreBuilder::new(&base);
            assert!(ordinary.add(&control).is_none(), "{text:?}");
            let ordinary = ordinary.build()?;
            let mut protected = GitignoreBuilder::new(&base);
            for line in control_lines(text) {
                protected.add_line(Some(control.clone()), line)?;
            }
            let protected = protected.build()?;
            for (name, decision) in expected.iter().copied() {
                assert_eq!(decided(&ordinary, name), decision, "{text:?} {name}");
                assert_eq!(decided(&protected, name), decision, "{text:?} {name}");
            }
        }
        Ok(())
    }

    /// `core.excludesFile` is found where the ordinary reader finds it, and a
    /// value AIRK will not read as one plain path refuses.
    #[test]
    fn the_excludes_file_is_the_one_the_ordinary_reader_finds() {
        let home = Path::new("/home/me");
        let found = |text: &str| excludes_path(text, Some(home)).ok().flatten();
        assert_eq!(
            found("[core]\n\texcludesFile = /a/b\n"),
            Some(PathBuf::from("/a/b"))
        );
        // A line that does not match the pattern is passed over.
        assert_eq!(
            found("\u{a0}excludesfile = /x\nexcludesfile = /y\n"),
            Some(PathBuf::from("/y"))
        );
        assert_eq!(
            found("excludesfile = /a # note\nexcludesfile = /b\n"),
            Some(PathBuf::from("/b"))
        );
        assert_eq!(
            found("excludesFile = \"~/g\"\r\n"),
            Some(PathBuf::from("/home/me/g"))
        );
        assert_eq!(found("[core]\nexcludeFile = /a\n"), None);
        assert!(excludes_path("excludesfile = ~/g", None).is_err());
        assert!(excludes_path("excludesfile = a\"b", Some(home)).is_err());
    }

    fn fixture() -> Result<(tempfile::TempDir, SourcePolicy)> {
        let owned = tempfile::tempdir()?;
        let root = owned.path().canonicalize()?;
        let id = SourceRootId::from_identity(Incarnation::from_bytes([1; 16]));
        let policy = SourcePolicy {
            schema: POLICY_SCHEMA.into(),
            index_id: IndexId::from_identity(Incarnation::from_bytes([2; 16])),
            owner_binding: Sha256Digest::from_bytes([3; 32]),
            namespace: "collections-1.4".into(),
            collection: "fixture".into(),
            epoch: CatalogRevision::INITIAL,
            roots: vec![SourceRoot {
                id,
                canonical_path: root.to_str().unwrap().into(),
                aliases: vec![],
                owner: true,
            }],
            positive_includes: None,
            denies: vec![DenyRule {
                source_root_id: id,
                kind: PathScope::Subtree,
                path: "private".into(),
                rule_id: DenyId::from_identity(Incarnation::from_bytes([4; 16])),
                reason: DenyReason::Trim,
                created_epoch: CatalogRevision::INITIAL,
                size: None,
            }],
            generated_files: None,
        };
        Ok((owned, policy))
    }

    /// A NUL makes any system refuse the name, which is neither present nor absent.
    #[test]
    fn metadata_that_cannot_be_read_is_never_an_absent_control() -> Result<()> {
        let (_owned, policy) = fixture()?;
        let root = Path::new(&policy.roots[0].canonical_path);
        fs::write(root.join("file"), "not a directory\n")?;
        assert!(entry(&root.join("missing"))?.is_none());
        assert!(entry(&root.join("file/.git"))?.is_none());
        assert!(entry(&root.join("file"))?.is_some());
        let unreadable = root.join("odd\0name");
        assert!(entry(&unreadable).is_err());
        let mut selected = ProtectedIgnore::local(root, &policy)?;
        assert!(!selected.withholds(&root.join("file"))?);
        // It is no proof of a reference either, so the branch is not left out.
        let error = selected.withholds(&unreadable).unwrap_err();
        assert_eq!(
            error.downcast_ref::<GitReferenceFailure>(),
            Some(&GitReferenceFailure::Unreadable)
        );
        assert!(selected.withheld.is_empty());
        assert!(selected.decision(Path::new("file"), false).is_err());
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn native_verbatim_ignore_controls_use_native_components_and_preserve_source_bytes()
    -> Result<()> {
        let (_owned, policy) = fixture()?;
        let root = Path::new(&policy.roots[0].canonical_path);
        ensure!(
            root.to_string_lossy().starts_with(r"\\?\"),
            "fixture must exercise actual canonical Windows verbatim naming"
        );
        let info = root.join(".git").join("info");
        fs::create_dir_all(&info)?;
        let control = info.join("exclude");
        let rules = b"excluded.md\n";
        fs::write(&control, rules)?;
        let source = root.join("excluded.md");
        let bytes = b"original read-only source evidence\n";
        fs::write(&source, bytes)?;
        let mut selected = ProtectedIgnore::local(root, &policy)?;
        assert!(matches!(
            selected.decision(Path::new("excluded.md"), false)?,
            Decision::Ignore
        ));
        assert!(matches!(
            selected.decision(Path::new("eligible.md"), false)?,
            Decision::None
        ));
        assert_eq!(fs::read(&source)?, bytes);
        assert_eq!(fs::read(&control)?, rules);
        Ok(())
    }

    #[test]
    fn protected_patterns_preserve_native_family_and_nested_negation_precedence() -> Result<()> {
        let (_owned, policy) = fixture()?;
        let root = Path::new(&policy.roots[0].canonical_path);
        fs::create_dir(root.join("nested"))?;
        fs::write(root.join(".gitignore"), "*.secret\nnested/drop.txt\n")?;
        fs::write(root.join(".ignore"), "*.tmp\n")?;
        fs::write(root.join(".airkignore"), "!permit.secret\n")?;
        fs::write(root.join("nested/.gitignore"), "local.txt\n")?;
        fs::write(root.join("nested/.airkignore"), "!keep.tmp\n")?;
        let mut protected = ProtectedIgnore::local(root, &policy)?;
        let mut ordinary = crate::source_scope::builder(root);
        ordinary.git_global(false);
        let mut ordinary = ordinary.build_matchers().remove(0);
        for (path, expected) in [
            ("a.secret", false),
            ("permit.secret", true),
            ("nested/drop.txt", false),
            ("nested/local.txt", false),
            ("nested/no.tmp", false),
            ("nested/keep.tmp", true),
            ("good.txt", true),
        ] {
            let (baseline, error) = ordinary.matched_with_errors(path, false);
            assert!(error.is_none());
            assert_eq!(!baseline.is_ignore(), expected, "baseline {path}");
            assert_eq!(
                protected.decision(Path::new(path), false)? != Decision::Ignore,
                expected,
                "protected {path}"
            );
        }
        Ok(())
    }

    #[test]
    fn configured_global_excludes_cannot_capture_a_permanently_denied_control() -> Result<()> {
        let (_owned, policy) = fixture()?;
        let root = Path::new(&policy.roots[0].canonical_path);
        fs::create_dir(root.join("private"))?;
        let hidden = root.join("private/global.ignore");
        fs::write(&hidden, "public.txt\n")?;
        let config = root.join("global.config");
        fs::write(
            &config,
            format!(
                "[core]\nexcludesFile = \"{}\"\n",
                hidden.to_string_lossy().replace('\\', "/")
            ),
        )?;
        let mut selected = ProtectedIgnore::local(root, &policy)?;
        let error = selected
            .global_rules_from(root, &[config], None, None, &mut Vec::new())
            .expect_err("denied global control must refuse");
        assert!(format!("{error:#}").contains("excluded_ignore_control"));
        Ok(())
    }

    #[test]
    fn global_patterns_keep_the_ordinary_cwd_base_for_configured_and_default_controls() -> Result<()>
    {
        let (owned, mut policy) = fixture()?;
        let base = owned.path().canonicalize()?.join("host");
        let root = base.join("project");
        fs::create_dir_all(&root)?;
        policy.roots[0].canonical_path = root.to_str().unwrap().into();
        let control = owned.path().canonicalize()?.join("global.ignore");
        let config = owned.path().canonicalize()?.join("global.config");
        fs::write(
            &config,
            format!(
                "[core]\nexcludesFile=\"{}\"\n",
                control.to_string_lossy().replace('\\', "/")
            ),
        )?;
        for (pattern, relative, directory, expected) in [
            ("/generated/", "generated", true, false),
            ("/project/generated/", "generated", true, true),
            ("project/build.txt", "build.txt", false, true),
            ("*.tmp", "scratch.tmp", false, true),
        ] {
            fs::write(&control, format!("{pattern}\n"))?;
            // This is the dependency's native matcher/base used by
            // WalkBuilder::build_ignore, without mutating process CWD or env.
            let mut baseline = GitignoreBuilder::new(&base);
            assert!(baseline.add(&control).is_none());
            let baseline = baseline.build()?;
            assert_eq!(
                baseline.matched(root.join(relative), directory).is_ignore(),
                expected,
                "ordinary {pattern}"
            );
            for configured in [false, true] {
                let mut protected = ProtectedIgnore::local(&root, &policy)?;
                protected.global = if configured {
                    protected.global_rules_from(
                        &base,
                        std::slice::from_ref(&config),
                        None,
                        None,
                        &mut Vec::new(),
                    )?
                } else {
                    protected.global_rules_from(
                        &base,
                        &[],
                        Some(&control),
                        None,
                        &mut Vec::new(),
                    )?
                };
                assert_eq!(
                    protected.decision(Path::new(relative), directory)? == Decision::Ignore,
                    expected,
                    "protected {pattern}, configured={configured}"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn nested_control_failure_is_latched_until_a_fresh_snapshot() -> Result<()> {
        let (_owned, policy) = fixture()?;
        let root = Path::new(&policy.roots[0].canonical_path);
        let nested = root.join("nested");
        fs::create_dir(&nested)?;
        fs::write(nested.join(".airkignore"), "# capture before failure\n")?;
        fs::write(nested.join(".ignore"), [0xff])?;
        let mut protected = ProtectedIgnore::local(root, &policy)?;
        let before = protected.charged;
        let error = protected
            .decision(Path::new("nested/a.txt"), false)
            .expect_err("invalid nested control must refuse");
        assert_eq!(
            error
                .downcast_ref::<NativeNameBoundaryUnavailable>()
                .unwrap()
                .reason(),
            "ignore_control_encoding"
        );
        let after = protected.charged;
        assert!(
            after > before,
            "the first attempt must capture nested controls"
        );
        fs::write(nested.join(".ignore"), "b.txt\n")?;
        for relative in ["nested/a.txt", "nested/b.txt", "public.txt"] {
            let error = protected
                .decision(Path::new(relative), false)
                .expect_err("a failed snapshot cannot recover in place");
            assert_eq!(
                error
                    .downcast_ref::<NativeNameBoundaryUnavailable>()
                    .unwrap()
                    .reason(),
                "ignore_control_encoding"
            );
            assert_eq!(protected.charged, after, "controls were captured again");
        }
        let mut fresh = ProtectedIgnore::local(root, &policy)?;
        assert_eq!(
            fresh.decision(Path::new("nested/a.txt"), false)?,
            Decision::None
        );
        assert_eq!(
            fresh.decision(Path::new("nested/b.txt"), false)?,
            Decision::Ignore
        );
        Ok(())
    }

    #[test]
    fn control_budget_refuses_before_loading_oversized_rules() -> Result<()> {
        let (_owned, policy) = fixture()?;
        let root = Path::new(&policy.roots[0].canonical_path);
        fs::write(root.join(".airkignore"), vec![b'a'; MAX_FILE_BYTES + 1])?;
        let error = ProtectedIgnore::local(root, &policy)
            .err()
            .expect("oversized control must refuse");
        assert!(format!("{error:#}").contains("ignore_control_budget"));
        Ok(())
    }

    #[test]
    fn positive_partition_controls_do_not_expand_document_or_asset_eligibility() -> Result<()> {
        use airk_core::index_catalog::ScopeAtom;
        let (_owned, mut policy) = fixture()?;
        let root = PathBuf::from(&policy.roots[0].canonical_path);
        fs::create_dir_all(root.join("docs/nested"))?;
        fs::write(root.join(".airkignore"), "*.secret\n")?;
        fs::write(root.join("docs/.ignore"), "omit.md\n")?;
        policy.positive_includes = Some(vec![ScopeAtom {
            source_root_id: policy.roots[0].id,
            kind: PathScope::Subtree,
            path: "docs".into(),
        }]);
        let mut protected = ProtectedIgnore::local(&root, &policy)?;
        assert!(protected.charged > 0);
        assert_eq!(
            protected.decision(Path::new("docs/item.secret"), false)?,
            Decision::Ignore
        );
        assert_eq!(
            protected.decision(Path::new("docs/omit.md"), false)?,
            Decision::Ignore
        );
        assert_eq!(
            protected.decision(Path::new("docs/nested/keep.md"), false)?,
            Decision::None
        );
        assert!(!crate::permanent_policy::allows_checked(
            &policy,
            root.to_str().unwrap(),
            ".airkignore",
            false
        )?);
        assert!(!crate::permanent_policy::allows_absolute_input_checked(
            &policy,
            &root.join(".airkignore")
        )?);
        assert!(!crate::permanent_policy::allows_absolute_input_checked(
            &policy,
            &root.join("unselected/model.bin")
        )?);
        policy.denies[0].path = ".airkignore".into();
        policy.denies[0].kind = PathScope::Exact;
        let error = ProtectedIgnore::local(&root, &policy)
            .err()
            .expect("deny must also reject positive partition controls");
        assert!(format!("{error:#}").contains("excluded_ignore_control"));
        assert_eq!(fs::read_to_string(root.join(".airkignore"))?, "*.secret\n");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn positive_partition_control_alias_remains_unavailable() -> Result<()> {
        use airk_core::index_catalog::ScopeAtom;
        let (_owned, mut policy) = fixture()?;
        let root = PathBuf::from(&policy.roots[0].canonical_path);
        fs::create_dir(root.join("docs"))?;
        fs::write(root.join("unselected-rules"), "keep.md\n")?;
        std::os::unix::fs::symlink("unselected-rules", root.join(".airkignore"))?;
        policy.positive_includes = Some(vec![ScopeAtom {
            source_root_id: policy.roots[0].id,
            kind: PathScope::Exact,
            path: "docs/keep.md".into(),
        }]);
        let error = ProtectedIgnore::local(&root, &policy)
            .err()
            .expect("control dependencies must never follow a link");
        assert!(format!("{error:#}").contains("aliased_ignore_control"));
        assert_eq!(
            fs::read_to_string(root.join("unselected-rules"))?,
            "keep.md\n"
        );
        Ok(())
    }
}
