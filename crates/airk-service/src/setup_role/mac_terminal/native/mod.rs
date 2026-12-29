// SPDX-License-Identifier: Apache-2.0
//! Observe and edit only the logged-in user's macOS login profiles.
use super::*;
#[cfg(test)]
mod tests;
use crate::setup_role::{display_path, files, plan::LINK_RECEIPT, unix_replacement};
use airk_process::{
    child_group::GroupChild,
    directory::{EntryKind, OpenedDirectory, identity},
    user_folders,
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    ffi::{CString, OsStr, OsString},
    fs::{self, File, Metadata},
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{ffi::OsStringExt, fs::MetadataExt},
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
#[cfg(test)]
pub(in crate::setup_role) use tests::with_login_home;

const UNCERTAIN: &str = "Setup could not check the airk command in a new Terminal window. Use the full path in Try AIRK in Terminal.";
const UNAVAILABLE: &str = "Setup could not make the airk command available in Terminal. Use the full path in Try AIRK in Terminal.";
const FOLDER_KNOWN: &str = "New Terminal windows already search the folder for the airk command.";

const PROBE_LIMIT: Duration = Duration::from_millis(750);
const PROFILE_LIMIT: u64 = 1024 * 1024;
const OUTPUT_LIMIT: usize = 32768;
const RECEIPT_LIMIT: usize = 8192;
const REVIEW_TOKEN: &str = "__AIRK_MAC_TERMINAL_REVIEW__=";

struct Account {
    home: PathBuf,
    shell: PathBuf,
    zdot: Option<OsString>,
    uid: u32,
    probe_limit: Duration,
}

impl Account {
    fn native() -> Option<Self> {
        // Native test journeys also use the Setup entry points. They get no
        // account, or the private home that one of them made for itself.
        #[cfg(test)]
        if cfg!(test) {
            return tests::login_home();
        }
        // A compiled Setup that runs with a private HOME gets no account.
        let home = user_folders::home()
            .ok()
            .filter(|home| is_account_home(home, std::env::var_os("HOME").as_deref()))?;
        Some(Self {
            home,
            shell: user_folders::login_shell().ok()?,
            zdot: std::env::var_os("ZDOTDIR"),
            // SAFETY: geteuid reads the identity of this process.
            uid: unsafe { libc::geteuid() },
            probe_limit: PROBE_LIMIT,
        })
    }

    fn shell_name(&self) -> Option<&str> {
        self.shell.file_name()?.to_str()
    }

    fn command_link(&self) -> PathBuf {
        self.home.join(".local/bin/airk")
    }

    /// See what a new login shell finds, without a terminal or input.
    fn observe(&self) -> Result<Login> {
        let program = match self.shell_name() {
            Some("zsh" | "bash") => r#"printf 'AIRK\0%s\0%s\0' "$PATH" "${ZDOTDIR:-$HOME}""#,
            Some("fish") => r#"printf 'AIRK\0%s\0%s\0' (string join : -- $PATH) "$HOME""#,
            _ => bail!("it uses another login shell"),
        };
        let mut command = Command::new(&self.shell);
        command
            .args(["-l", "-c", program])
            .current_dir(&self.home)
            .env("HOME", &self.home)
            .env("SHELL", &self.shell)
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .env_remove("ENV")
            .env_remove("BASH_ENV")
            .env_remove("CDPATH")
            .env_remove("ZDOTDIR")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(zdot) = &self.zdot {
            command.env("ZDOTDIR", zdot);
        }
        let mut child = GroupChild::spawn_without_terminal(&mut command)?;
        let result = read_probe(&mut child, Instant::now() + self.probe_limit);
        // Never reap the leader before signaling the group. A login profile
        // can leave a background child even if the shell itself has exited.
        let _ = child.kill();
        std::thread::spawn(move || drop(child));
        parse_probe(&result?)
    }

    fn profile(&self, login: &Login) -> Option<PathBuf> {
        match self.shell_name() {
            Some("zsh") => Some(login.zdot.join(".zprofile")),
            Some("bash") => Some(self.home.join(bash_profile(|name| {
                // An unsafe or unreadable higher-priority name is preserved.
                !matches!(
                    fs::symlink_metadata(self.home.join(name)),
                    Err(error) if error.kind() == io::ErrorKind::NotFound
                )
            }))),
            _ => None,
        }
    }
}

struct Login {
    path: OsString,
    zdot: PathBuf,
}

fn read_probe(child: &mut GroupChild, deadline: Instant) -> Result<Vec<u8>> {
    let mut output = child.stdout.take().context("missing probe output")?;
    let mut errors = child
        .stderr
        .take()
        .context("missing probe diagnostic pipe")?;
    for file in [&output, &errors] {
        // SAFETY: these read descriptors stay open during both calls.
        unsafe {
            let fd = file.as_raw_fd();
            let flags = libc::fcntl(fd, libc::F_GETFL);
            if flags == -1 || libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) == -1 {
                return Err(io::Error::last_os_error().into());
            }
        }
    }
    let mut bytes = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        ensure!(Instant::now() < deadline, "login shell check timed out");
        let mut error_byte = [0];
        match errors.read(&mut error_byte) {
            Ok(0) => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            _ => bail!("login shell printed other text"),
        }
        match output.read(&mut chunk) {
            Ok(size @ 1..) => {
                bytes.extend_from_slice(&chunk[..size]);
                ensure!(
                    bytes.len() <= OUTPUT_LIMIT,
                    "login shell printed too much text"
                );
                continue;
            }
            Ok(0) => {
                if let Some(status) = child.try_wait()? {
                    ensure!(status.success(), "login shell exited unsuccessfully");
                    // Read stderr after the final child status as well.
                    ensure!(
                        matches!(errors.read(&mut error_byte), Ok(0)),
                        "login shell printed other text or left its pipe open"
                    );
                    return Ok(bytes);
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(error) => return Err(error.into()),
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn parse_probe(output: &[u8]) -> Result<Login> {
    let parts: Vec<_> = output.split(|&byte| byte == 0).collect();
    let [tag, path, zdot, tail] = parts.as_slice() else {
        bail!("login shell printed other text");
    };
    ensure!(
        *tag == b"AIRK" && tail.is_empty(),
        "login shell printed other text"
    );
    let zdot = PathBuf::from(OsString::from_vec(zdot.to_vec()));
    ensure!(
        zdot.is_absolute(),
        "login shell startup directory was not absolute"
    );
    Ok(Login {
        path: OsString::from_vec(path.to_vec()),
        zdot,
    })
}

fn executable(path: &Path) -> Option<Metadata> {
    fs::metadata(path)
        .ok()
        .filter(|metadata| metadata.is_file() && metadata.mode() & 0o111 != 0)
}

fn look_up(login: &Login, account: &Account, cli: &Path) -> Lookup {
    let folders: Vec<_> = std::env::split_paths(&login.path)
        .filter(|folder| folder.is_absolute())
        .collect();
    match folders
        .iter()
        .map(|folder| folder.join("airk"))
        .find(|path| executable(path).is_some())
    {
        Some(found) if same_executable(&found, cli) => Lookup::Client,
        Some(_) => Lookup::Foreign,
        None if folders.contains(&account.home.join(".local/bin")) => Lookup::Folder,
        None => Lookup::Missing,
    }
}

fn read_link(link: &Path, cli: &Path) -> Link {
    match fs::symlink_metadata(link) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Link::Open,
        Err(_) => Link::Foreign,
        Ok(_) if fs::read_link(link).is_ok_and(|target| target == cli) => Link::Open,
        Ok(_) if same_executable(link, cli) => Link::Client,
        Ok(metadata) if metadata.is_symlink() && !link.exists() => Link::Open,
        Ok(_) => Link::Foreign,
    }
}

fn same_executable(left: &Path, right: &Path) -> bool {
    match (executable(left), executable(right)) {
        (Some(left), Some(right)) => (left.dev(), left.ino()) == (right.dev(), right.ino()),
        _ => false,
    }
}

fn ensure_link(account: &Account, cli: &Path) -> Result<()> {
    use airk_ipc::{endpoint, private_record};
    use std::os::unix::ffi::OsStrExt;
    let link = account.command_link();
    match fs::symlink_metadata(&link) {
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    // A direct continuation must be able to finish even if the shell wrapper
    // did not reach the link step. Never replace a link here.
    let mut parent = protected_directory(&account.home, account.uid)?;
    let mut leaf_path = account.home.clone();
    for leaf in [".local", "bin"] {
        let name = OsStr::new(leaf);
        leaf_path.push(name);
        if matches!(parent.entry_kind(name), Err(error) if error.kind() == io::ErrorKind::NotFound)
        {
            endpoint::create_root_at(&parent, name)?;
        }
        parent = protected_directory(&leaf_path, account.uid)?;
    }
    let program = cli
        .ancestors()
        .nth(4)
        .context("installed program has no root")?;
    let program = protected_directory(program, account.uid)?;
    let receipt = format!(
        "airk-airkctl-link/1\n{}\n{}\n",
        link.to_str().context("link path is not UTF-8")?,
        cli.to_str().context("client path is not UTF-8")?
    );
    ensure!(
        super::super::plan::owned_link(&receipt, cli) == Ok(link),
        "link receipt is not valid"
    );
    let record = read_link_receipt(&program)?;
    if let Some(record) = &record {
        ensure!(
            record == receipt.as_bytes(),
            "there is another link receipt"
        );
    } else {
        private_record::write_owner_at(
            &program,
            LINK_RECEIPT,
            receipt.as_bytes(),
            RECEIPT_LIMIT,
            false,
        )?;
    }
    let target = CString::new(cli.as_os_str().as_bytes())?;
    // SAFETY: the parent and both strings are live. symlinkat requires the
    // destination name to be absent and follows neither its leaf nor target.
    if unsafe {
        libc::symlinkat(
            target.as_ptr(),
            parent.as_file().as_raw_fd(),
            c"airk".as_ptr(),
        )
    } != 0
    {
        let error = io::Error::last_os_error();
        if record.is_none() {
            let _ = private_record::remove_private_at(&program, LINK_RECEIPT, receipt.as_bytes());
        }
        return Err(error.into());
    }
    let _ = parent.sync_all();
    Ok(())
}

/// Read the receipt as Setup's other program records are read. Others may list
/// the program folder and never change it, and the receipt itself is private.
fn read_link_receipt(program: &OpenedDirectory) -> Result<Option<Vec<u8>>> {
    let file = match program.open_file(OsStr::new(LINK_RECEIPT)) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    airk_ipc::endpoint::require_private_metadata_handle(&file)?;
    let mut bytes = Vec::new();
    file.take(RECEIPT_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= RECEIPT_LIMIT,
        "the link receipt is too large"
    );
    Ok(Some(bytes))
}

fn protected_directory(path: &Path, uid: u32) -> Result<OpenedDirectory> {
    let root = OpenedDirectory::open(path).context("its parent folder is unavailable or linked")?;
    let held = root.as_file();
    ensure!(
        held.metadata()?.uid() == uid,
        "its parent folder belongs to another account"
    );
    for entry in std::iter::once(held).chain(root.ancestor_files()) {
        airk_ipc::endpoint::require_unshared_handle(entry)
            .context("its parent folders are not protected")?;
    }
    Ok(root)
}

struct Profile {
    path: PathBuf,
    root: OpenedDirectory,
    original: Option<Original>,
}

struct Original {
    file: File,
    metadata: Metadata,
    bytes: Vec<u8>,
}

impl Original {
    /// The same file with the same owner, access, times and bytes. The change
    /// time is left out, because a new name for the file may set it.
    fn is_same(&self, other: &Self) -> bool {
        let stamp = |metadata| FileStamp {
            ctime: (0, 0),
            ..signature(metadata)
        };
        stamp(&self.metadata) == stamp(&other.metadata) && self.bytes == other.bytes
    }
}

type Swap<'a> = &'a dyn Fn(&OpenedDirectory, &OsStr, &OsStr) -> Result<()>;

/// Exchange the startup file and the file beside it in one step.
fn swap_names(root: &OpenedDirectory, name: &OsStr, second: &OsStr) -> Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let name = CString::new(name.as_bytes())?;
    let second = CString::new(second.as_bytes())?;
    unix_replacement::swap_entries(root, &name, root, &second)?;
    Ok(())
}

/// The file that Setup would put beside `path`.
fn second_path(path: &Path) -> PathBuf {
    let mut second = path.as_os_str().to_owned();
    second.push(SECOND_NAME);
    second.into()
}

fn has_second_file(path: &Path) -> bool {
    fs::symlink_metadata(second_path(path)).is_ok()
}

impl Profile {
    fn open(path: PathBuf, uid: u32) -> Result<Self> {
        let root =
            protected_directory(path.parent().context("profile has no parent folder")?, uid)?;
        let name = path.file_name().context("profile has no file name")?;
        let original = Self::observe(&root, name, uid)?;
        Ok(Self {
            path,
            root,
            original,
        })
    }

    fn observe(root: &OpenedDirectory, name: &OsStr, uid: u32) -> Result<Option<Original>> {
        match root.entry_kind(name) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Ok(EntryKind::File) => {}
            Ok(EntryKind::Redirected) => bail!("it is a link to another file"),
            Ok(_) => bail!("it is not a regular file"),
            Err(error) => return Err(error.into()),
        }
        let file = root.open_regular_file(name).map_err(|error| {
            anyhow::anyhow!(if error.kind() == io::ErrorKind::PermissionDenied {
                "it cannot be read"
            } else {
                "it has a second name on this Mac"
            })
        })?;
        let metadata = file.metadata()?;
        ensure!(metadata.uid() == uid, "it belongs to another account");
        ensure!(metadata.mode() & 0o200 != 0, "it cannot be written");
        airk_ipc::endpoint::require_unshared_handle(&file)
            .context("another account can change it")?;
        let mut bytes = Vec::new();
        (&file).take(PROFILE_LIMIT + 1).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 <= PROFILE_LIMIT,
            "it is too large to check safely"
        );
        let after = file.metadata()?;
        ensure!(signature(&after) == signature(&metadata), CHANGED);
        Ok(Some(Original {
            file,
            metadata,
            bytes,
        }))
    }

    fn bytes(&self) -> Option<&[u8]> {
        self.original
            .as_ref()
            .map(|original| original.bytes.as_slice())
    }

    fn token(&self) -> String {
        let mut material = format!("{:?}\n{:?}\n", self.path, self.root.identity());
        if let Some(original) = &self.original {
            material.push_str(&format!(
                "{:?}\n{}",
                signature(&original.metadata),
                files::digest_bytes(&original.bytes)
            ));
        }
        files::digest_bytes(material.as_bytes()).to_string()
    }

    fn require_unchanged(&self, uid: u32) -> Result<()> {
        let reopened = Self::open(self.path.clone(), uid).context(CHANGED)?;
        ensure!(
            reopened.root.identity()? == self.root.identity()? && reopened.token() == self.token(),
            CHANGED
        );
        Ok(())
    }

    fn require_writable(&self) -> Result<()> {
        let Some(original) = &self.original else {
            return Ok(());
        };
        use std::os::unix::ffi::OsStrExt;
        let name = CString::new(
            self.path
                .file_name()
                .context("profile has no name")?
                .as_bytes(),
        )?;
        // SAFETY: the pinned parent and the single-component C name are live.
        // No truncate or create flag is used. This checks effective write access.
        let fd = unsafe {
            libc::openat(
                self.root.as_file().as_raw_fd(),
                name.as_ptr(),
                libc::O_WRONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
            )
        };
        ensure!(fd >= 0, "it cannot be written");
        // SAFETY: successful openat returned an owned descriptor.
        let writable = unsafe { File::from_raw_fd(fd) };
        ensure!(identity(&writable)? == identity(&original.file)?, CHANGED);
        Ok(())
    }

    fn name(&self) -> Result<&OsStr> {
        self.path.file_name().context("profile has no name")
    }

    /// Write Setup's text beside the startup file, which stays as it is.
    fn stage(self, text: &[u8], uid: u32) -> Result<Staged> {
        self.require_writable()?;
        let mut second = self.name()?.to_owned();
        second.push(SECOND_NAME);
        let mut file = match self.root.create_file(&second) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                return Err(Beside::Kept.into());
            }
            file => file?,
        };
        let filled = self
            .fill(&mut file, &second, text, uid)
            .and_then(|setup| self.require_unchanged(uid).map(|()| setup));
        match filled {
            Ok(setup) => Ok(Staged(Settling {
                profile: self,
                setup: Some(setup),
                second,
                uid,
            })),
            Err(_) if !self.discard(&file, &second, text) => Err(Beside::Kept.into()),
            Err(error) => Err(error),
        }
    }

    fn fill(&self, staged: &mut File, second: &OsStr, text: &[u8], uid: u32) -> Result<Original> {
        staged.write_all(text)?;
        if let Some(original) = &self.original {
            let expected = &original.metadata;
            // SAFETY: both descriptors are valid, the destination is our
            // private sibling, and metadata copy does not access file data.
            let status = unsafe {
                libc::fcopyfile(
                    original.file.as_raw_fd(),
                    staged.as_raw_fd(),
                    std::ptr::null_mut(),
                    libc::COPYFILE_METADATA,
                )
            };
            if status != 0 {
                return Err(io::Error::last_os_error())
                    .context("its file settings could not be preserved");
            }
            let copy = staged.metadata()?;
            ensure!(
                (copy.uid(), copy.gid(), copy.mode())
                    == (expected.uid(), expected.gid(), expected.mode()),
                "its file settings could not be preserved"
            );
        }
        staged.sync_all()?;
        // Read it back under its name. Only this exact file is Setup's.
        let setup = Self::observe(&self.root, second, uid)
            .ok()
            .flatten()
            .context(NOT_SAFE)?;
        ensure!(
            identity(&setup.file)? == identity(staged)? && setup.bytes == text,
            NOT_SAFE
        );
        Ok(setup)
    }

    /// Take back Setup's text before it was ever the startup file, also when
    /// only a part of it was written. `false` when another file stands there.
    fn discard(&self, staged: &File, second: &OsStr, text: &[u8]) -> bool {
        let is_ours = || -> Result<bool> {
            let found = self.root.open_regular_file(second)?;
            let mut bytes = Vec::new();
            (&found)
                .take(text.len() as u64 + 1)
                .read_to_end(&mut bytes)?;
            Ok(identity(&found)? == identity(staged)? && text.starts_with(&bytes))
        };
        if is_ours().unwrap_or(false) {
            let _ = self.root.unlink_file(second);
        }
        !has_second_file(&self.path)
    }

    /// The file holds only Setup's lines. It moves aside first, so that it can
    /// be checked once more before it is deleted.
    fn stage_deletion(self, uid: u32) -> Result<Staged> {
        self.require_writable()?;
        if has_second_file(&self.path) {
            return Err(Beside::Kept.into());
        }
        self.require_unchanged(uid)?;
        let mut second = self.name()?.to_owned();
        second.push(SECOND_NAME);
        Ok(Staged(Settling {
            profile: self,
            setup: None,
            second,
            uid,
        }))
    }
}

/// The edit is ready beside the startup file, and nothing has changed yet.
struct Staged(Settling);

impl Staged {
    fn exchange(self) -> Result<Settling> {
        self.exchange_with(&swap_names)
    }

    /// The earlier version is proved before this returns. No caller may run a
    /// login shell on an edit whose displaced file is still unknown.
    fn exchange_with(self, swap: Swap) -> Result<Settling> {
        let Self(settling) = self;
        let Settling {
            profile, second, ..
        } = &settling;
        if settling.setup.is_none() {
            let moved = profile.root.publish_file(profile.name()?, second, false);
            settling.check_moved(moved.is_ok())?;
            let _ = profile.root.sync_all();
            return Ok(settling);
        }
        let exchanged = if profile.original.is_some() {
            swap(&profile.root, profile.name()?, second)
        } else {
            // A new file never replaces one that appeared meanwhile.
            profile.root.publish_file(second, profile.name()?, false)
        };
        let exchange = if exchanged.is_ok() {
            Exchange::Done
        } else {
            Exchange::Failed
        };
        settling.check(exchange, swap)?;
        let _ = settling.profile.root.sync_all();
        Ok(settling)
    }
}

/// An edit that stands, with the earlier version perhaps still beside it.
struct Settling {
    profile: Profile,
    /// Setup's own file. None while a file that Setup created is removed.
    setup: Option<Original>,
    second: OsString,
    uid: u32,
}

/// What a login shell reads after the edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Live {
    Setup,
    Newer,
}

impl Settling {
    fn look(&self, name: &OsStr) -> Found {
        let is = |known: &Option<Original>, file: &Original| {
            known.as_ref().is_some_and(|known| known.is_same(file))
        };
        match Profile::observe(&self.profile.root, name, self.uid) {
            Ok(None) => Found::Missing,
            Ok(Some(file)) if is(&self.setup, &file) => Found::Setup,
            Ok(Some(file)) if is(&self.profile.original, &file) => Found::Original,
            _ => Found::Other,
        }
    }

    fn look_live(&self) -> Result<Found> {
        Ok(match self.look(self.profile.name()?) {
            // There was no file, and there is none.
            Found::Missing if self.profile.original.is_none() => Found::Original,
            found => found,
        })
    }

    fn look_second(&self) -> Found {
        match self.look(&self.second) {
            // A new startup file displaces nothing, so another file with this
            // name is not a save that could go back.
            Found::Other if self.profile.original.is_none() => Found::Missing,
            found => found,
        }
    }

    fn check(&self, exchange: Exchange, swap: Swap) -> Result<Live> {
        let next = after_exchange(exchange, self.look_live()?, self.look_second());
        let next = if next == Next::Return {
            // What stands under both names shows whether this worked.
            let _ = swap(&self.profile.root, self.profile.name()?, &self.second);
            after_exchange(Exchange::Returned, self.look_live()?, self.look_second())
        } else {
            next
        };
        match next {
            Next::Stands => Ok(Live::Setup),
            Next::Newer => Ok(Live::Newer),
            Next::Keep(beside) => Err(beside.into()),
            Next::Changed | Next::Refused | Next::Return => {
                self.delete_second(Found::Setup)?;
                bail!(if next == Next::Refused {
                    NOT_SAFE
                } else {
                    CHANGED
                })
            }
        }
    }

    fn check_moved(&self, moved: bool) -> Result<()> {
        let live = self.look(self.profile.name()?);
        match after_move(moved, live, self.look(&self.second)) {
            Next::Refused => bail!(NOT_SAFE),
            Next::Keep(beside) => Err(beside.into()),
            Next::Return => {
                let name = self.profile.name()?;
                let _ = self.profile.root.publish_file(&self.second, name, false);
                let live = self.look(name);
                let second = self.look(&self.second);
                if let Next::Keep(beside) = after_exchange(Exchange::Returned, live, second) {
                    return Err(beside.into());
                }
                bail!(CHANGED)
            }
            Next::Changed => bail!(CHANGED),
            Next::Stands | Next::Newer => Ok(()),
        }
    }

    /// Delete the file beside the startup file only if it is `expected` now.
    fn delete_second(&self, expected: Found) -> Result<()> {
        if self.look(&self.second) == expected {
            let _ = self.profile.root.unlink_file(&self.second);
        }
        if has_second_file(&self.profile.path) {
            return Err(Beside::Kept.into());
        }
        Ok(())
    }

    fn settle(self) -> Result<Live> {
        self.settle_with(&swap_names)
    }

    /// Look once more, so that an editor with the earlier file open could
    /// finish its save, and then delete the exact original.
    fn settle_with(self, swap: Swap) -> Result<Live> {
        let live = if self.setup.is_some() {
            self.check(Exchange::Done, swap)?
        } else {
            self.check_moved(true)?;
            Live::Setup
        };
        // A file that stays is named with the result.
        let _ = self.delete_second(Found::Original);
        Ok(live)
    }
}

#[derive(Debug, PartialEq, Eq)]
struct FileStamp {
    object: (u64, u64),
    access: (u32, u32, u32),
    bytes: u64,
    mtime: (i64, i64),
    ctime: (i64, i64),
}

fn signature(metadata: &Metadata) -> FileStamp {
    FileStamp {
        object: (metadata.dev(), metadata.ino()),
        access: (metadata.uid(), metadata.gid(), metadata.mode()),
        bytes: metadata.len(),
        mtime: (metadata.mtime(), metadata.mtime_nsec()),
        ctime: (metadata.ctime(), metadata.ctime_nsec()),
    }
}

enum Plan {
    Ready,
    Folder,
    Foreign,
    Unknown,
    /// The file and reason are known only if Setup would have edited it.
    Leave(Shell, Option<(PathBuf, anyhow::Error)>),
    Edit(Box<Profile>, Vec<u8>),
}

impl Plan {
    fn token(&self) -> String {
        match self {
            Self::Edit(profile, _) => profile.token(),
            _ => NO_EDIT.to_owned(),
        }
    }

    fn text(&self, reviewed: bool) -> String {
        match self {
            Self::Ready => if reviewed { ALREADY } else { READY }.into(),
            Self::Folder => if reviewed { FOLDER_KNOWN } else { READY }.into(),
            Self::Foreign => FOREIGN.into(),
            Self::Unknown => UNCERTAIN.into(),
            Self::Leave(shell, None) => left_alone(reviewed, *shell, None),
            Self::Leave(shell, Some((path, error))) => {
                not_edited(reviewed, *shell, &display_path(path), error)
            }
            Self::Edit(profile, _) => format!(
                "Setup will add the airk command to new Terminal windows by updating {}.",
                display_path(&profile.path)
            ),
        }
    }
}

fn plan(account: &Account, may_add: bool, cli: &Path) -> Plan {
    plan_with_file(account, may_add, cli).0
}

/// The plan, and the startup file of the login shell where it is known.
fn plan_with_file(account: &Account, may_add: bool, cli: &Path) -> (Plan, Option<PathBuf>) {
    let shell = Shell::named(account.shell_name());
    let login = if shell == Shell::Other {
        None
    } else {
        account.observe().ok()
    };
    let lookup = login
        .as_ref()
        .map_or(Lookup::Unknown, |login| look_up(login, account, cli));
    let link = read_link(&account.command_link(), cli);
    let opted_out = std::env::var_os("AIRK_MAC_SKIP_TERMINAL_PATH").is_some();
    let file = login.and_then(|login| account.profile(&login));
    let decision = decide(shell, lookup, link, opted_out, may_add);
    let plan = match (decision, file.clone()) {
        (Decision::Ready, _) => Plan::Ready,
        (Decision::Folder, _) => Plan::Folder,
        (Decision::Foreign, _) => Plan::Foreign,
        (Decision::Unknown, _) => Plan::Unknown,
        (Decision::OptedOut, Some(profile)) => Plan::Leave(
            shell,
            Some((profile, anyhow::anyhow!("you used --no-terminal-path"))),
        ),
        (Decision::Edit, Some(profile)) => plan_edit(account, shell, profile),
        (Decision::Leave | Decision::OptedOut | Decision::Edit, _) => Plan::Leave(shell, None),
    };
    (plan, file)
}

fn plan_edit(account: &Account, shell: Shell, path: PathBuf) -> Plan {
    let checked = (|| {
        let profile = Profile::open(path.clone(), account.uid)?;
        match append(profile.bytes()) {
            Change::Write(bytes) => {
                profile.require_writable()?;
                if has_second_file(&path) {
                    return Err(Beside::Kept.into());
                }
                Ok((profile, bytes))
            }
            Change::Keep => bail!("it already contains Setup's airk lines"),
            Change::Edited => bail!("its AIRK command lines were edited"),
            Change::Delete => unreachable!("an addition never deletes a file"),
        }
    })();
    match checked {
        Ok((profile, bytes)) => Plan::Edit(Box::new(profile), bytes),
        Err(error) => Plan::Leave(shell, Some((path, error))),
    }
}

pub(in crate::setup_role) fn review(
    fresh_or_replace: bool,
    previous: Option<&str>,
    cli: &Path,
) -> Option<String> {
    let account = Account::native()?;
    let review = plan(&account, may_add(fresh_or_replace, previous), cli);
    // The wrapper carries this check in its environment across its lease
    // handoff. It is transient and is not part of any request or result.
    if std::env::var_os("AIRK_MAC_CAPTURE_TERMINAL_REVIEW").is_some() {
        let observed = review.token();
        let token = match std::env::var("AIRK_MAC_APPROVED_TERMINAL_REVIEW") {
            Ok(approved) if approved != observed => NO_EDIT,
            _ => &observed,
        };
        eprintln!("{REVIEW_TOKEN}{token}");
    }
    Some(review.text(true))
}

/// An installation that is used as it is. Nothing is edited, so only a
/// definite observation is reported.
pub(in crate::setup_role) fn reused(cli: &Path) -> Option<String> {
    let account = Account::native()?;
    let (found, file) = plan_with_file(&account, false, cli);
    matches!(found, Plan::Ready | Plan::Foreign)
        .then(|| name_second_file(found.text(true), file.as_deref()))
}

/// Setup never deletes a file that an earlier run left beside the startup
/// file. It names that file once, whatever else it has to say.
fn name_second_file(text: String, file: Option<&Path>) -> String {
    match file.filter(|path| has_second_file(path)) {
        Some(path) if !text.contains(&display_path(&second_path(path))) => {
            format!("{text}\n{}", Beside::Kept.text(&display_path(path)))
        }
        _ => text,
    }
}

/// The startup file as it is before Setup changes the installation. A direct
/// continuation has no review, and compares its later edit with this.
pub(in crate::setup_role) fn observe() -> Option<String> {
    observe_for(&Account::native()?)
}

fn observe_for(account: &Account) -> Option<String> {
    let path = account.profile(&account.observe().ok()?)?;
    Some(Profile::open(path, account.uid).ok()?.token())
}

/// Finish the Terminal step after the program is in place.
pub(in crate::setup_role) fn apply(
    fresh_or_replace: bool,
    previous: Option<&str>,
    cli: &Path,
    before: Option<String>,
) -> Option<String> {
    let account = Account::native()?;
    let reviewed = [
        "AIRK_MAC_APPROVED_TERMINAL_REVIEW",
        "AIRK_MAC_TERMINAL_REVIEW",
    ]
    .into_iter()
    .find_map(std::env::var_os)
    .or(before.map(OsString::from));
    let may_add = may_add(fresh_or_replace, previous);
    Some(finish_for(&account, may_add, cli, reviewed.as_deref()))
}

fn finish_for(account: &Account, may_add: bool, cli: &Path, reviewed: Option<&OsStr>) -> String {
    let (plan, file) = plan_with_file(account, may_add, cli);
    name_second_file(finish(account, plan, cli, reviewed), file.as_deref())
}

fn finish(account: &Account, plan: Plan, cli: &Path, reviewed: Option<&OsStr>) -> String {
    let _ = ensure_link(account, cli);
    if matches!(plan, Plan::Ready | Plan::Foreign | Plan::Unknown) {
        return plan.text(false);
    }
    // Everything else leads to the link. It must run this installation now,
    // whatever stood there when the plan was made.
    let link = account.command_link();
    if read_link(&link, cli) == Link::Foreign {
        return FOREIGN.to_owned();
    }
    if !same_executable(&link, cli) {
        return UNAVAILABLE.to_owned();
    }
    let Plan::Edit(profile, bytes) = plan else {
        return plan.text(false);
    };
    if !fs::read_link(&link).is_ok_and(|target| target == cli)
        || protected_directory(&account.home.join(".local/bin"), account.uid).is_err()
    {
        return UNAVAILABLE.to_owned();
    }
    let path = profile.path.clone();
    let left = |error: Option<anyhow::Error>| {
        let file = error.map(|error| (path.clone(), error));
        Plan::Leave(Shell::named(account.shell_name()), file).text(false)
    };
    match approval(reviewed, &profile.token()) {
        Approval::Granted => {}
        Approval::NotOffered => return left(None),
        Approval::Changed => return left(Some(anyhow::anyhow!(CHANGED))),
    }
    let settling = match profile
        .stage(&bytes, account.uid)
        .and_then(Staged::exchange)
    {
        Ok(settling) => settling,
        Err(error) => return left(Some(error)),
    };
    let finds_client = || {
        account
            .observe()
            .is_ok_and(|login| look_up(&login, account, cli) == Lookup::Client)
    };
    let found = finds_client();
    match settling.settle() {
        Ok(Live::Setup) if found => READY.to_owned(),
        Ok(Live::Setup) => UNCERTAIN.to_owned(),
        // The check above may have read an earlier version than this one.
        Ok(Live::Newer) if finds_client() => READY.to_owned(),
        Ok(Live::Newer) => left(Some(anyhow::anyhow!(CHANGED))),
        Err(error) => left(Some(error)),
    }
}

pub(in crate::setup_role) fn remove() -> Vec<String> {
    Account::native().map_or_else(Vec::new, |account| remove_for(&account))
}

fn remove_for(account: &Account) -> Vec<String> {
    let mut profiles: Vec<_> = BASH_PROFILES
        .into_iter()
        .chain([".zprofile"])
        .map(|name| account.home.join(name))
        .collect();
    if account.shell_name() == Some("zsh")
        && let Ok(login) = account.observe()
        && let Some(active) = account.profile(&login)
        && !profiles.contains(&active)
    {
        profiles.push(active);
    }
    // One of these names can be a link to another. Clean the file first.
    profiles.sort_by_key(|path| fs::symlink_metadata(path).is_ok_and(|entry| entry.is_symlink()));
    let mut notes = Vec::new();
    let mut settling = Vec::new();
    for path in &profiles {
        if !holds_lines(path) {
            continue;
        }
        match take_back(path, account.uid) {
            Ok(Taken::Nothing) => {}
            Ok(Taken::Edited) => notes.push(lines_kept(&display_path(path), None)),
            Ok(Taken::Out(edit)) => settling.push((path, edit)),
            Err(error) => notes.push(not_removed(&display_path(path), &error)),
        }
    }
    // Every file is done. An editor had this long to finish a save.
    for (path, edit) in settling {
        let shown = display_path(path);
        match edit.settle() {
            // Somebody saved the lines again.
            Ok(_) if holds_lines(path) => notes.push(lines_kept(&shown, Some(CHANGED))),
            Ok(_) => {}
            Err(error) => notes.push(not_removed(&shown, &error)),
        }
    }
    for path in &profiles {
        let second = display_path(&second_path(path));
        if has_second_file(path) && !notes.iter().any(|note| note.contains(&second)) {
            notes.push(Beside::Kept.text(&display_path(path)));
        }
    }
    notes
}

/// Look for Setup's lines as the login shell would read them, also through a
/// link. A file without them is no concern of a removal, whatever its kind.
fn holds_lines(path: &Path) -> bool {
    use std::os::unix::fs::OpenOptionsExt;
    let mut bytes = Vec::new();
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
        .ok()
        .filter(|file| file.metadata().is_ok_and(|metadata| metadata.is_file()))
        .and_then(|file| file.take(16 * PROFILE_LIMIT).read_to_end(&mut bytes).ok())
        .is_some()
        && contains_marker(&bytes)
}

enum Taken {
    Nothing,
    /// The person edited the lines, which then stay.
    Edited,
    Out(Box<Settling>),
}

fn take_back(path: &Path, uid: u32) -> Result<Taken> {
    let profile = Profile::open(path.to_owned(), uid)?;
    let staged = match profile.bytes().map_or(Change::Keep, subtract) {
        Change::Keep => return Ok(Taken::Nothing),
        Change::Edited => return Ok(Taken::Edited),
        Change::Write(bytes) => profile.stage(&bytes, uid)?,
        Change::Delete => profile.stage_deletion(uid)?,
    };
    Ok(Taken::Out(Box::new(staged.exchange()?)))
}
