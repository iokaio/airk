# Opened directory and native object identity primitives

Owner: `airk-process::directory`. This foundation has no AIRK dependencies,
record formats, ownership policy or source content reads. Its narrow raw
flush and exact-object disposition APIs require the caller's authorization.
The installer and agent-config owners adapt these raw facts into their own
reviewed Rust receipt contracts. No runtime or recovery consumer lands here.

## API and guarantees

- `OpenedDirectory::open(absolute_path)` opens every component without
  following a symlink/reparse point, except a Linux host link (below). Parent
  traversal, unsupported roots and regular-file final objects refuse. It neither
  creates a directory nor changes permissions. Native errors stay observable.
- **Host links (Linux).** Some systems put the home folders behind a symbolic
  link, such as `/home -> var/home`. `open` follows a link above the folder it
  opens when only the system administrator can make or change it: root owns the
  link and every folder on the way to it, the root folder included, and no group
  and no other account may write to these folders (an access list with a writer
  shows as group write). A link in the target is followed under the same rule,
  eight in one walk. Every other link refuses with the error of the ordinary
  open: a link of an ordinary account, a link in a folder of such an account or
  in a shared folder, sticky or not, and a link that is the opened folder
  itself. AIRK makes its folders as the account, so no link at or below one of
  them is followed. For the root account nothing is a host link, because root
  also owns what AIRK makes. `open_child` follows no link. `ancestor_files()`
  gives the folders that the walk opened, so behind a host link they are those
  of the target. Windows and macOS follow no link.
- `open_executable` provides the held local executable handle for an OS
  image-mapping comparison. It enforces the normal regular, single-linked
  leaf checks and denies write and delete sharing on Windows.
- `open_child(single_component)` refuses absolute names, separators and parent
  traversal. On Unix it uses `openat` against the original directory descriptor
  with `O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC`. It never resolves through a new
  directory appearing at the original parent path.
  The shared `validate_child_name` checks raw native separators as well as
  parsed components: `child/` and `child/.` cannot normalize into accepted
  names. Windows also refuses alternate streams and embedded NUL; Host's
  rooted publication adapter uses the same checker.
- Unix descriptors pin objects, not their names. Another actor can rename the
  original directory and install a replacement at its old path. Relative
  operations still address the pinned object; callers must reobserve the live
  named root before claiming path continuity. Object identity is not authority.
- Windows opens every drive-path component with `OPEN_REPARSE_POINT` and
  `BACKUP_SEMANTICS`, checks the opened metadata and retains all ancestor
  handles without `FILE_SHARE_DELETE`. Those names cannot be renamed/deleted
  while this pin or a descendant pin remains alive. Sharing read/write is
  allowed; this does not freeze directory contents or exclude file writers.
  The handle requests list-directory, read-attributes and read-control rights.
  Windows excludes metadata-only opens from sharing checks; list-directory
  access makes omission of delete sharing effective even for empty directories.
  This grants no write/delete access and performs no directory enumeration.
  Later native ACL/owner checks can query the exact opened object.
  Local drive and verbatim-drive paths are supported. UNC, device and other
  roots refuse until their native semantics have separate qualification.
- `identity()` and `identity(&File)` return raw Windows volume-serial-64 plus
  FILE_ID_128 bytes, or Unix device/inode. A file ID is neither a path nor an
  ownership statement; unsupported identity observation refuses. The free
  function does not assert how its caller opened that file.
- `as_file()` exposes the pinned directory object for native handle-based
  privacy/ownership checks. The API deliberately exposes no path-as-authority
  shortcut. No check here proves current user/SID, private ACL/mode, same-volume
  publication, signature, ignore eligibility, root enrollment or receipt truth.
  Those remain the owning adapter's prerequisites. `ancestor_files()` exposes
  the pinned ancestors in immediate-parent-first order for those same
  handle-based checks.
- `sync_all()` flushes the pinned directory object. Unix syncs the held
  descriptor. Windows opens a separate write-capable, nofollow directory
  handle while all ancestor name pins remain live, checks its exact native
  identity against the original handle, then calls `sync_all`. It does not
  widen the readonly pin's rights or change ACLs. Permission, unsupported
  filesystem and flush errors propagate. API success is not evidence of
  power-loss/reboot ordering on every filesystem.
- `remove_child_if_matches(single_component, expected_native_identity)` is a
  narrowly qualified empty-directory operation. Windows retains the parent
  name pins, opens the child without following reparse points with DELETE and
  list/read/control access, omits delete sharing, and compares its exact native
  identity before handle-disposition deletion. Mismatch, redirection, sharing
  conflicts and nonempty children refuse; there is no pathname deletion
  fallback. Callers first release their own readonly child pins, then this
  reacquisition checks identity before any effect. Unix returns Unsupported
  without attempting fstat/unlinkat as an atomic identity check; callers retain
  an empty owned root and disclose it when no qualified primitive exists.
- Windows `remove_file_if(single_component, predicate(&mut File, &PendingFileProof))`
  opens a nofollow single-linked file with read/delete access, excluding
  write/delete sharing, then marks ordinary reversible deletion pending.
  Its opaque non-clone proof validates that exact native identity, regular
  unredirected object, DeletePending=true and zero remaining links (Windows
  removes the one link from its reported count while pending). A raced alias
  is refused; this does not relax ordinary one-link validators. The caller
  checks its ACL/owner/content policy through the same handle and proof.
  False/error cancels pending; true closes that same pending object and
  flushes the pinned parent. Panic unwinding attempts cancellation. Unknown
  OS cancellation failures are reported, never called preservation. Unix
  returns Unsupported; no path unlink follows the predicate.
- Handles are owned, non-inheritable and shared through retained `Arc` parents;
  dropping a parent value does not release a live child's ancestor pins. No
  handle or identity is serialized, cached by pathname or transferred over IPC.

## Checks and scope

```console
python scripts/dev-check.py -p airk-process --target-dir artifacts/v190/p10-target
cargo nextest run --profile ci -p airk-process --no-default-features --lib --locked --timings -E 'test(directory::tests::)'
```

The selection is eleven tests on Windows and eight on Unix. They cover stable
identity, single-component child admission, file refusal, retained ancestors,
Windows name pinning/junction refusal and Unix rename/rebinding/symlink
refusal. Junction creation must succeed; no privilege skip establishes a pass.
The tests use isolated fixture directories and no sleeps. A Windows pass does
not compile or qualify the Unix implementation or network filesystems.

This foundation precedes handle-based private policy and recovery consumers.
No config archive, installation receipt writer, permission mutation or
filesystem publication is implemented or qualified by these tests.


`test(directory::host_link::)` selects the four Linux host link tests. They use
the system's own `/var/run -> /run`; no unprivileged test can make a link that
root owns, so the refusal of root's link in another account's folder is tested
on the ownership rule alone.

## Rooted mutation foundation

`publication::{publish_new,publish_new_at}` owns the existing exclusive rename
backend; Host retains compatibility reexports and its original tests.
`OpenedDirectory::{open_file,create_file,create_child_directory,publish_file}`
accept single component names. Unix file/directory creation and publication use
the original dirfd after namespace rebinding. Windows uses absolute native
operations only while all ancestor name pins remain alive. Directory creation
runs the caller's Windows security initializer against the exact child name;
Unix applies the supplied mode with mkdirat instead. This foundation supplies no
privacy policy. Every opened file is nofollow, regular and single-linked;
Windows file opens exclude write/delete sharing. `open_regular_file` adds a
metadata preflight before opening for read access. Unix checks the leaf
relative to the pinned parent descriptor. Windows checks the leaf by path
while the ancestor handles pin their names. The opened handle receives the
regular-file, nofollow and single-link checks to catch a raced replacement. Replace publication replaces
only the selected directory entry and does not follow the old leaf. The owner
must provide serialization and any expected-old-byte authorization. File data
must be synced before publication, followed by directory sync. Unsupported,
sharing and durability errors propagate. No arbitrary uncooperative same-user
writer exclusion or power-loss qualification follows from these APIs.

Windows publication and stream enumeration convert lexical absolute paths to
extended native paths, preserving UTF-16 filenames beyond MAX_PATH.
`require_default_stream(path,File)` is the relocated existing config NTFS stream
observer; the caller retains the exact named file and ancestor pins. Any extra
stream or incomplete enumeration refuses. Installer payload hashing/copying,
portable full-tree proof, Inno custody and native payload deletion use it;
unchanged config observers call the same owner. This adds no permission policy
or stream deletion/ignore behavior.


Windows exact file removal now opens one READ|DELETE/shareREAD object and sets reversible ordinary delete-pending before invoking the content predicate. This prevents creation of another named stream, which default-stream write sharing alone does not prevent. It rechecks single-link/current-object proof, queries the sole default stream by GetFileInformationByHandleEx(FileStreamInfo) through that actual handle, and lets the caller hash/read that handle. False/error clears pending before close and preserves content; a failure to restore pending is explicitly reported, never called successful preservation. True closes the pending handle and flushes the held parent. This remains qualified only on tested Windows filesystems; Unix does not gain this claim.

The sole shared stream observer uses bounded aligned handle-based FileStreamInfo, including while deletion is pending. Extra records, a different default name/size, malformed or incomplete/oversized native query all refuse. Path parameters remain compatibility inputs; no second per-path stream observer exists. This raw adapter does not grant record ownership or choose deletion targets.

A pending-state RAII owner attempts cancellation on unwinding and retries when the normal false/error cancellation itself fails. An unrecoverable OS cancellation failure remains an explicitly unknown outcome, not proof of preservation. Predicate panics do not deliberately commit deletion. The actual Windows panic regression catches unwinding, verifies the same original identity/bytes, then verifies stream mutation remains possible only after cancellation.

`OpenedDirectory::publish_new_to` moves one validated component between two pinned directories on the same filesystem. The destination must be absent at publication. Linux and macOS use the original directory descriptors and an exclusive native rename. Windows verifies both directory identities against the held handles before its non-replacing move. The caller determines ownership and decides what to do on a collision.

## Entries of a pinned directory

`entry_names(limit)` lists the names below the pinned object, and more names than the limit refuse. `entry_kind(name)` tells a directory, a file, a redirection and any other object apart and never follows the last name. Unix asks the held descriptor for both. Windows asks by path while the ancestor handles keep every name in place. Neither is a check for a later use: the caller opens the entry and compares its identity.

`remove_verified_file(name, verify)` exists on Windows only. It opens the file as `remove_file_if` does, which excludes other writers, and runs the stream check and `verify` before any deletion is pending. A program that ends during the check leaves the file. Then it takes the path of `remove_file_if`, which repeats the stream check while the deletion is pending. `directory_has_streams` reports named data streams on a directory. The system never adds one, so it is somebody's content.

`remove_verified_directory(name, verify)` exists on Windows only and removes one empty directory. It runs `verify` on the handle that then deletes, so the caller compares the identity and looks for streams there. A stream that is added after `verify` returned is lost with the directory. `remove_child_if_matches` uses it with the identity check alone.

`unlink_empty_directory(name)` exists on Unix only and removes one empty directory below the held descriptor. Like `unlink_file` it does not compare the identity. The caller does that directly before, and it must accept the instant in between.
