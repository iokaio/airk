# Source admission and private retained agent edits

Owners: `source_scope.rs`, discovery/scan in `lib.rs`, coverage `inventory.rs`
and protected capture in `source_read.rs`. Core owns the shared
[live reservation predicates](../../../airk-core/src/source_policy/CONTRACT.md).
The approved private archive boundary is documented in
[D8 §3.13](../../../../docs/split/contracts.md#313-approved-d8-decision-retaining-displaced-agent-configuration).

Source roots with a reserved `.airk` ancestor refuse before loading ignore
controls or emitting payloads, including explicitly selected roots and aliases
rebased inside the archive. Native metadata canonicalization supplements the
lexical predicate. Coverage inventory and all scans share this admission.
The direct selected-source adapter returns false for reserved roots and
propagates unavailable root boundaries; it never silently treats unknown
metadata as permission to read. Ordinary descendant `.airk` exclusions remain
unreincludeable; similarly named neighboring source folders remain eligible.

Explicit administrative extraction, direct protected input and saved-source
verification reject `.airk/agent-edits` and every descendant/version even when
the caller or permanent policy would otherwise permit the path. This private
archive fence is narrower than source-root exclusion: unrelated legacy `.airk`
assets remain available through already authorized administrative inputs.

Authorization still precedes metadata resolution in `capture_input`. Resolution
is observed solely for exclusion, and never substitutes a newly resolved
spelling for authorized no-follow capture. Repeat the fence after opening and
pinning the existing source traversal, before reading source bytes. Windows
existing ancestor handles exclude delete sharing; Unix traversal keeps openat
directory handles and retains the existing post-read/reopen identity checks.
Windows protected source traversal refuses any reparse-point component,
including a folder-mounted volume. All naming/probe failures refuse or return
an unchecked verification state.
A confirmed private archive returns `OutOfScope`, no hash and zero bytes read.

The original ten Windows diagnostic assertions remain in
`tests/retained_archive_exclusion.rs`; Unix additionally observes a real
canonical symlink alias. Additive tests cover exact `before`, `prepared` and
`receipt.json` roles, authorization precedence, and a Windows dot-name alias
whose canonical equivalence is first observed on that host. No sleeps/retries,
real user config copies or archive writer consumers are introduced.

T0 selectors, for the primary Cargo owner after scoped Clippy:

```console
cargo nextest run --profile ci -p airk-core --lib --locked --timings -E 'test(live_reserved_source_paths_)'
cargo nextest run --profile ci -p airk-ingest --test retained_archive_exclusion --locked --timings -E 'test(retained_archive_)'
```

These gates establish exercised source/capture admission only. Store/Kernel
historical/public-result fencing, actual transport comparisons, all platform
native aliases/filesystems, handle-private archive creation and Git/package
admission remain separate obligations. This change neither enables archives
nor alters source policy formats, digests, user ignore files or publication.

Native ignore-control locators join each directory component separately,
including .git/info/exclude and XDG git/config and git/ignore. Windows canonical
verbatim paths do not treat a literal forward slash as an ordinary Win32
separator. Missing controls retain their existing absence handling; unavailable
metadata still refuses with the actual failing locator and native error code.
The focused verbatim-path regression loads an actual exclusion and confirms
source and control bytes remain unchanged. No naming normalization substitutes
a different source authority or changes policy/ignore precedence.

Native naming-open refusals preserve their original reason, public Display/Debug
and standard error source/downcast identity. Native syscall code, component class
and ordinal, and the attempted locator are retained only as private error metadata.
The diagnostic locator is an escaped UTF-8 prefix of at most 4096 bytes with an
explicit truncation flag, never a reopened capture path. The existing Kernel-to-Host
raw-error capture appends that metadata through its existing 8 KiB bounded/truncated
private sink; public read/control/error projections gain
no locator, field or changed refusal class. The no-follow flags, supported case-mode
checks and missing-future-suffix handling remain unchanged. This diagnostic does not
qualify a redirected or previously unsupported ancestor.

## Narrow macOS system ignore-control alias

The matcher/control capture owner alone may bind the exact macOS OS alias
`/etc` to literal `private/etc`. This is runtime control authority, never source
or administrative-input authority. It preserves original `/etc/...` locator
spelling, ignore precedence and the Core File/Absent/Directory baseline bytes,
schema and digest domains. No policy/path canonicalization grants the binding.

The owner retains root/private/etc directory descriptors opened separately
with O_NOFOLLOW and qualifies their actual native filesystem/case boundaries.
Each is UID0, non-group/other-writable and has a successful descriptor-bound
native security observation proving no ACL. Nonempty or unknown ACL state is
unsupported and refuses, even if an entry would only restrict access. The `/etc`
entry is observed no-follow relative to held root: root-owned symlink, exact
literal target, stable native identity/metadata. No open traverses the link.
Alias and named target/ancestor identity+security are rechecked before/after
control observations and at scan seal/revalidation; failures latch. All suffix
components and leaves remain no-follow; actual qualified ENOENT alone is absence.
The original and fixed target spellings both retain policy exclusion checks.
The existing bounded source-read buffer/metadata/reopen checks are shared through
a private descriptor-relative control hook; generic source opens remain strict.

The capability is fixed inside the existing Ingest control owner, with no caller
mapping, new wire type, stored alias field, changed source naming profile or state
format. Retained baseline File/Absent/Directory fixture bytes and identities must
remain exact. Adversarial injected security/alias observations and real owned
suffix capture tests precede an actual read-only Mac anchor control and reference
refresh. No root/system/ACL mutations or ignore-control omission is permitted.

## Repositories inside a source root

`repository_discovery.rs` owns what a source walk observes besides documents.
The type is `airk_core::repository_boundaries::SourceBoundaries`.

The walk probes `.git` in every directory it admits, the root included. A
directory that the hard exclusions, the ignore rules or the source policy reject
is never probed, counted or named.

| What `.git` is | Result |
| --- | --- |
| Absent | Nothing |
| A plain directory holding a plain `HEAD` | Repository, `git_directory` |
| A file of at most 4,096 bytes that holds one line: `gitdir: `, a path, and at most one LF or CRLF | Repository, `git_marker_file` |
| A link or junction, or a directory whose `HEAD` is one | Gap, `marker_alias` |
| Anything that cannot be inspected or read | Gap, `marker_unreadable` |
| Any other form | Gap, `marker_invalid` |

The probe reads a marker file through the no-follow source reader, checks its
form and drops the bytes. It never follows, stores, logs or returns the target.
The ordinary ignore adapter runs where no index exclusion applies. A file
named only in the shared `info/exclude` of a worktree or submodule remains
eligible for indexing on this path.

Each check looks at one entry itself and not at what it links to. The checks of
`.git`, `HEAD` and `commondir` are separate, and the directory is not held open
between them. The probe reads no content below a `.git` directory. A change
between two checks can therefore only give one repository the wrong label, until
the next full scan.

The probe has no budget of its own. It runs once for a directory that the walk
returns, and the walk's limit on entries counts that directory. With an index
exclusion, admission also checks `.git` and `commondir`. That is a few metadata
reads for each directory, and one read for a marker file of at most 4,096 bytes.
A withheld branch is not returned and not counted as an entry. The matcher
withholds at most 32,768 branches, and the next one ends the scan. Coverage and
the preview check cancellation before each entry. A scan checks it when it
retains documents, as it did before, and not for each directory.

`BoundaryGapReason::DirectoryUnreadable` is never produced. A directory that is
admitted and cannot be listed still ends the scan.

One directory is a repository or a gap, never both. When no portable path names
a directory that holds a marker, the gap is at its nearest nameable ancestor.
One root holds at most 4,096 repositories, 256 gaps and 1 MiB of paths. The
first bound reached sets `unlocalized`, and the walk then stops probing.

`ScanObservation::examined` holds the result of a complete scan for each admitted
root. A path-scoped scan leaves it empty, so the caller keeps the previous one.
Coverage and a path-scoped scan keep no roster and read no marker file. A root
that cannot be compared with the source policy ends the scan. It never looks like
an excluded or an empty root.

A change inside `.git` produces no watch event. It waits for the next periodic
full scan, and so does the repository label that depends on it, for example a
changed `HEAD` or `commondir`. A full scan follows at once when a `.git` entry
is created, removed or renamed in a watched folder, or when a `.git` file
changes. Such an event counts as a change, so the folder is not `current` until
that scan has run. It never becomes a path hint or evidence. A plain
modification of a `.git` directory starts nothing, because every Git command
causes one. No watch is placed inside `.git`. The kernel's `source_watch`
decides this (`marked_folder`), and the tests are in
`source_watch::continuity_tests`.

### A branch whose own rules are unavailable

With active index exclusions, a Git marker at the selected root or above it
can supply its repository's `info/exclude`. The protected matcher qualifies
the real local Git metadata path without following filesystem links. For a
linked worktree it checks the marker's backlink and common directory. For a
submodule it verifies the saved worktree path and requires a metadata directory
under `modules` in a containing repository's Git directory or proved worktree
record. A marker can also name an unredirected Git directory below its own
folder. Only the bounded Git controls needed for those checks and the ignore
match are read. The qualified Git directories are excluded as source evidence.
A checkout proved by a backlink remains eligible below a Git directory.
The enclosing administrative directories keep their `.airkignore` and
`.ignore` rules on the way to that checkout. They supply no `.gitignore` or
`info/exclude` rules of their own. A checkout still uses its proved Git
directory's shared `info/exclude`. An explicit source inside Git metadata
without a proved checkout fails as an unsupported layout.
Marker changes in watched folders trigger a scan. A change to shared
`info/exclude` waits for the next periodic full scan, which includes the rules
in the file check stamp. Broken links, unsupported layouts (including name
equivalence that the source policy cannot prove), and unavailable controls
give separate failure reasons when they govern the root.

Only a nested `.git` that AIRK has seen to be a reference is withheld. If the
system refuses to say what a directory's Git control files are, the walk, the
coverage and the watch plan fail with `ignore_control_git_unreadable`, and the
first such failure is the one reported. AIRK cannot tell a withheld branch from
an ordinary one then, and a withheld branch leaves the index. The scan
publishes nothing, so the previous index and its results stay. Watching falls
back to periodic checks. `refused_access_beside_an_exclusion_never_publishes_deletions`
in the kernel's `source_policy` tests checks this through publication and
search.

A nested reference below the selected root is withheld as one branch. The walk does not
enter it. It records the gap `ignore_rules_unavailable` and a skipped entry with
the same code. No rule of the branch was read, so the matchers of its siblings
are unaffected. Every user of the matcher treats the branch alike:

- Watch planning stops at the branch and never lists it. Removing its marker is
  therefore not seen either, and the branch returns with the next periodic full
  scan.
- Coverage counts it once under `excluded` and keeps `scan_complete`, so a rebuild
  is not blocked. The count does not name the branch. The index status and the
  diagnostics name the withheld branches from the stored roster under
  `omissions.withheld_folders`, for a caller who may read the whole folder. No
  user-facing reply carries the coverage report itself; a rebuild uses it
  internally.
- The change witness stops at the branch, also when the write folder is the branch
  or lies below it. It records one unchecked branch under `unreadable`, and lists
  nothing in it. As after any unread entry, a new file anywhere in the write folder
  is then counted as unlisted and not reported as added.
- Saved-source verification reports a file in it as unchecked.

Other files are handled as before.

The scan still fails when the root or one of its ancestors has such a marker,
when a nested rule file cannot be read or parsed, when a budget is reached, and
in a tracked control refresh. Those failures stay latched for the matcher.

## Files that indexing omits because of their format

The type is `airk_core::omitted_files::OmittedFiles`, one per root: a complete
count for each extension and a bounded sample of relative paths. The bounds are
64 extensions, 64 paths per extension and 256 KiB of paths.

- **A complete scan** counts every admitted PDF and never opens it, so its size and
  the read budget do not matter. It counts another file only when extraction
  refused it because its contents are not text, including such a refusal that
  a file check left standing without opening the file. A malformed Office file, an
  oversized file and a file over a parser budget keep their own skip codes and are
  not format omissions.
- **`repository_discovery::preview`** runs the same walk before indexing and opens
  no document. Its counts are likely omissions, judged from names: PDF, the old
  Office formats and similar binary documents. Only a PDF is certain. A text file
  named `notes.doc` is counted here and may still be indexed. Pictures, archives
  and other binary files appear after the first scan. When a bound ends the walk,
  the counts cover only the part walked, and there are no boundaries. It fails
  where a scan's discovery would fail. `preview_exact` also fails unless the
  given canonical path still resolves to itself, under the spelling rule of
  registered roots, and the folder's native identity is the same before and
  after the walk.
- **`folder_size::measure`** runs the same walk for the size of a folder under
  review. Files that a scan admits by name count with their size. When the total is
  over a limit, the start of each other candidate decides whether it is text, as
  in a scan. An answer is `Decided` only after a complete walk.

Each row belongs to the root that was walked, even when a folder in the primary
root has the same name as another root's `@alias`. Each sampled path is in its
extension's named row if that row exists. The unnamed row holds paths without a
usable extension and, when all 64 named rows are occupied, paths whose
extensions have no named row. No path occurs in two rows. A file that the
folder's rules exclude is never counted or named. Tests for both sections are in
`repository_discovery/tests.rs`. The watch planner's is
`withheld_watch.rs` in the kernel's integration tests.

## Generated files (Decision 201)

`generated_files.rs` decides which files of a source folder a program wrote by
itself. It reads names, sizes and the presence of two marker files, and never the
contents of a file.

- **A generated file** has a possible date and a time with seconds in its own
  name, and also a fraction of a second or a full ID (a UUID, or 32, 40 or 64
  hexadecimal digits). The extension does not count for this. Source code, SQL,
  project files, documents, YAML, XML, `README` files and text whose name holds
  only a time never are. A time zone (`Z`, `+0200`, `+02:00`, or `+02-00` and
  `+02_00` where a name cannot have a colon) belongs to the time. Digits that
  follow the seconds directly are a fraction from three digits on, and fewer are
  the number of a file. Numbers alone, `am`, `pm`, `UTC`, `GMT`, `copy` and `note`
  name nothing, so a note with only these and a time stays.
- **A folder** is judged by its files at every level below it. It needs at least
  50 generated files, at least 95 percent of the files that take part, and at most
  one form of name for every five files. A form is the name with its times and IDs
  taken out. The highest such folder counts. The source folder itself is never
  judged. Only the generated files of the folder are left out.
- **A class** is at least three folders of one name, each in a subfolder of one
  parent, that qualify by themselves. Another folder of that place is then judged
  from its first file, with the forms of name that the class has.
- **Packages** are everything in `site-packages` of a Python environment, which
  has `pyvenv.cfg` or `conda-meta`.
- **What takes no part:** a file that the user excluded or that a rule file
  ignores, a file in a folder excluded for its size, a kept folder, and a file that
  indexing could not take by its name or size (a PDF, a known binary format, a file
  over the limit). A dated document takes no part in the 95 percent, and it stays.
- **No memory.** The judgment is part of the walk of one scan. The same files with
  the same choices give the same answer in any order of the walk, and a second
  scan changes nothing. There is no margin: a folder that always holds about 50
  such files can come and go.
- **Incomplete walks.** A walk that ends early judges nothing, and a source folder
  that cannot be read fails the scan as before.

With the rule only suggested, the same judgment is reported and every file is
indexed. With the rule off, nothing is judged, and the scan does not keep the list
of the walk for it. A file in two classes counts once, in the higher folder.
`folder_size::measure` and the inventory for the coverage take the same
`SourceRules`, so they leave out what a scan leaves out.
`repository_discovery::preview` takes the exclusions and the choice of the draft in
its `SourceRules`. It judges with the rule only after a complete walk, and its
counts of likely omissions are then without the files that the rule leaves out, and
without the links in a folder that it leaves out as a whole. Until then the walk
holds the names that the rule could still leave out, at most `UNDECIDED_BYTES` of
them. It counts every other name at once. A walk that a limit ends, this one
included, does not count what it still holds. A
file over the size limit or of a binary format in such a folder is left out
without being counted.
Configuration files that the user declared are treated like any other file.
Tests: `generated_files/tests.rs` and `tests/generated_files.rs`.

## Files a check leaves unopened (Decision 186)

`file_checks.rs` owns the rule; the kernel decides which scans may use it.
The rule is: when AIRK cannot prove a file is unchanged under the same inputs,
it reads the file.

With `FileChecks`, a scan reads four values of every file it opens from the
opened handle (`airk_process::file_values`), before and after its content:
size, modified time, change time and native identity (volume and the full
128-bit file ID or inode). Then it reopens the path and reads the identity a
third time.

- **Change during the read.** Two reliable readings that differ fail the scan
  with `source changed during scan; retry indexing`; a reliable reopened
  identity that differs fails it with `source replaced during scan; retry
  indexing`. Where a reading is unreliable, the protected read's own checks
  apply unchanged.
- **What is kept.** The values are kept only if both readings are reliable and
  equal and the newest time is at least **3 seconds** (`MARGIN_NS`) before the
  start of the check. Otherwise none are kept. A file whose selection produced
  diagnostics keeps none either, so every check reads it and reports them again.
- **Clock.** The check reads the wall clock and a monotonic clock at its start
  and at its end. A caller that checked the clock's continuity itself passes
  its own reading as the start (`FileChecks::start`), from the same values, so
  no interval between the two checks goes unobserved. When the wall clock ran more than 1 s (`CLOCK_STEP_NS`) less
  than the monotonic one, it was set back. A check that left any file unopened
  then fails with `ClockStepped`, so that its result supports no `current`; a
  check that opened every file keeps no values and no refusals
  (`CheckedFiles::distrust`).
- **Ignore controls.** Each kept value is stamped with the digest of the ignore
  controls that applied to the file, taken from the captures of the protected
  walker that admitted it (`ProtectedIgnore::rules_of`), never from a second
  read. The digest chains the global digest (the environment fields that
  locate the git configuration, each configuration file read and its bytes or
  absence, and the excludes file and its bytes or absence) through every
  directory from the volume root down to the file's directory, each with its
  path and the digest of its `.git` state (absent or a directory) and of its
  `.airkignore`, `.ignore`, `.gitignore` and `.git/info/exclude` as captured,
  absence included. A control written after the walk is therefore not in any
  stamp of that check; the next check captures it and opens every file below.
- **One walk, or the ordinary one.** In a collection without permanent
  restrictions, a scan with file checks walks every root with the protected
  walker, before any document is read, and admits the files it admits; that
  walker applies the same rule families and precedence as the ordinary walk
  (AIRK rules, then `.ignore`, then Git rules, nearest directory first, then
  the global excludes). It also reads each control as the pinned ordinary
  reader does (`ignore` 0.4.33, `GitignoreBuilder::add` and
  `parse_excludes_file`; `policy_ignore::control_lines` and `excludes_path`):
  lines split after `\n` with that `\n` and one `\r` before it removed, a last
  line without `\n` kept as it is, every leading byte-order mark of the first
  line removed and none of a later line, and each line given to the same
  `GitignoreBuilder::add_line`; `core.excludesFile` is the first match of the
  same pattern in each configuration file in the same order (`$GIT_CONFIG_GLOBAL`,
  `~/.gitconfig`, the XDG `git/config`, the system file, then the XDG
  `git/ignore`), with `~` replaced by the home directory, and the global rules
  are anchored at the working directory. Where the ordinary reader would keep
  part of a control the protected one cannot reproduce (a line it cannot
  parse, bytes that are not UTF-8, an excludes value that is not one plain
  path or names `~` without a home directory), the protected walker refuses.
  If it withholds a branch (a nested `.git` file or link) or refuses (a control that cannot be read, is not
  UTF-8 or is over 64 KiB, the directory or control budget, an excludes
  setting that is not one plain path), the scan repeats the walk as the
  ordinary one in the same job, opens every file and keeps no values
  (`CheckedFiles::walk_repeated`). The protected walk holds at most
  `ScanLimits::discovery_entries` entries before the reads start. A
  collection with permanent restrictions streams through the protected walker
  as before and takes the stamps from it.

With stored values, the scan still walks every folder, applies every exclusion
and ignore rule, probes for `.git`, captures declared header configurations
and notices deleted files. A file stays unopened only if its stored stamp, of a
retained entry with its extraction profile or of a stored refusal, has the
controls digest of its directory now, and its values equal the values read now
(`source_read::probe`). The probe opens the file through the same no-follow
source boundary as a read and takes its values and file system from that
handle, without reading content. Every other file is opened: a new or renamed
file, a changed or missing value, an unreliable value or file system, a failed
probe, changed controls, and every file when the inputs digest differs.

- **Margin.** The coarsest timestamp of a trusted file system is one second
  (HFS+, ext with 128-byte inodes), the kernel's coarse clock may trail the
  clock AIRK reads by one tick (at most 16 ms), and the wall clock may step
  back by less than the 1 s that the check notices. A save after the check
  started therefore gets a time at most about 2 s older than the start, and
  newer than any value kept under the 3 s margin, however late in the check
  the file was read.
- **Reliable values.** `file_values::reliable` decides per platform, with
  portable tests. Windows: the handle's file system is NTFS or ReFS, the file is
  not under the network redirector (`\Device\Mup`), and the mount root of its
  final path is a `DRIVE_FIXED` volume with the handle's serial number
  (`GetVolumePathNameW`, `GetDriveTypeW`). A failed query, a removable, remote,
  optical or RAM drive, or an unresolved mount is unreliable. No change journal
  is required: the four values come from the file, not from the journal.
  Linux: ext2/3/4, XFS, Btrfs, tmpfs, F2FS and ZFS by `fstatfs` magic; NFS,
  SMB/CIFS, FUSE, 9P (WSL mounts), overlay, FAT, exFAT and others are
  unreliable. macOS: a local APFS or HFS volume. Other systems: unreliable. A
  directory, a link or reparse point, and any value that cannot be read count
  as unreliable.
- **Equal values.** A program that changes a file and restores its size,
  modified time, change time and identity is noticed only by the next full
  read. On the trusted file systems a write sets the change time, which
  ordinary programs cannot set back.
- **Inputs digest.** `inputs_digest` frames the extractor version, the
  extraction policy (profile, detail and rules), the adapter registry of the
  build, and each captured header configuration's path and SHA-256. The kernel
  also withholds stored entries for reuse when the stored producer differs from
  the running extractor.
- **Refusals.** Only a refusal of the format (`RefusalCause::Format`: the
  contents are not text) is remembered, with its stamp and reason (1 KiB). An
  unchanged one is not opened again; it keeps its skip report and its omitted
  count. A budget refusal, a parser or content failure, a refusal by name or
  size, and a read error are reported again by every check. One check remembers
  at most 100,000 refusals and 32 MiB of their paths and reasons
  (`RefusalLimits`); a refused file past either bound is reported as usual,
  counted in `refusals_withheld`, and opened again next time.
- **Measurement.** `read_counts` counts, per scan, the opens and bytes of
  documents, of ignore controls the protected walker captures, of repository
  markers and of header configurations, and the metadata probes
  (`read_counts::last`). The `airk-core/stage-timing` feature times
  `scan.read`, `scan.probe`, `scan.control.ignore`,
  `scan.control.repository` and `scan.control.headers`. The ordinary walk's
  own reads of ignore controls happen inside the `ignore` crate and are not
  counted.

Tests: `file_checks/tests.rs` (a scan with injected values and clocks over a
temporary folder), `source_read.rs`
`a_probe_through_a_replaced_directory_reports_no_values`, and `airk-process`
`file_values/tests.rs`. `file_checks::Environment` holds the working
directory, home directory and git configuration locations that the walk and
the controls digest share.

## Folders that exclusions remember (Decision 210)

Every protected reader and walk takes `remembered_folders::RememberedFolders`, so a
caller that has none must say so (`none()`). The walk asks it about each folder
before it reads the ignore files of the folder or enters it. A read asks it about
every folder on the way that it holds open, up to the last one, before the first
byte.

- A folder that the walk meets is left out like an excluded path. The scan does not
  report its new name.
- A folder that a read meets ends the scan with `ExcludedFolderMet`, because the
  walk was out of date. The next scan starts again.
- An identity that cannot be read is an error, never "another folder". `unknown()`
  refuses every walk and read.
- A folder that is new at the path of an exclusion is saved before anything else is
  read. If it cannot be saved, the scan ends.
- Results without a read, for example links and PDF files, count only while their
  folder is held and checked.
- The file watch asks `DirectoryIgnore::stays_out` about each folder before it looks
  at anything in it. `SourceWatcher::read_remembered_with` gives it the saved list in
  every turn that walks. While that list cannot be read, no walk begins or goes on.
- The place of a folder is the spelling of its exclusion if only its case differs.

Tests: `remembered_folders::tests` and, in `airk-kernel`,
`source_watch::continuity_tests` (`a_folder_that_a_scan_learned_stays_out_after_a_rename`,
`no_walk_goes_on_while_the_excluded_folders_cannot_be_read`).
