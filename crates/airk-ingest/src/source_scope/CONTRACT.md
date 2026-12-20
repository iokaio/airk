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
All naming/probe failures refuse or return an unchecked verification state.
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
The ordinary ignore adapter, used where no index exclusion applies, still
resolves a worktree's shared `info/exclude` as Git does.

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

With active index exclusions, the protected matcher refuses a `.git` that is a
file, a link or a directory with a `commondir`, because it cannot qualify the
rules behind it. A `commondir` that is a link counts even when its target is
missing. A `.git` or `commondir` that cannot be inspected is treated like a
reference and never as absent. This used
to end the whole scan of any folder that contained a worktree or submodule, and
the matcher then refused every later path.

A nested directory of that kind is now withheld as one branch. The walk does not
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
  refused it because its contents are not text. A malformed Office file, an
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

Each row belongs to the root that was walked, even when a folder in the primary
root has the same name as another root's `@alias`. Each sampled path is in its
extension's named row if that row exists. The unnamed row holds paths without a
usable extension and, when all 64 named rows are occupied, paths whose
extensions have no named row. No path occurs in two rows. A file that the
folder's rules exclude is never counted or named. Tests for both sections are in
`repository_discovery/tests.rs`. The watch planner's is
`withheld_watch.rs` in the kernel's integration tests.

## Turn change witness (decision 88)

`change_witness.rs` owns "what changed" in a Workbench turn's write folder.
`source_scope::WitnessRules` classifies each path with the indexer's own
rules, in walk order: hard build exclusions (`build_excluded`), the private
data directory and permanent-policy exclusions are ignored and counted;
sensitive names (`sensitive_name`) and the credential defaults are kept
with path and change kind only; then the user's ignore files decide. The
walk starts at the write folder, never follows links or junctions, and
counts them. Reads use the no-follow, root-contained `source_read::read`,
bracketed by size and modification-time checks. Sensitive files are never
opened: their size and modification time alone give the path and change
kind, and a same-stat change inside the coarse-timestamp window is counted
as unlisted with the `unreadable` limit. Paths keep the walk's exact
spelling. A baseline file counts as still present only when a regular file
has exactly that spelling in its directory listing and every ancestor is a
real directory, checked with `symlink_metadata` so no link is followed. A
case-only or Unicode-only rename on an insensitive or normalizing volume is
a removal plus an addition, and a file replaced by a link, junction or
directory, or under a folder replaced by a link, is a removal. No content
outlives a read. `excluded` keeps its behavior as the union of
`build_excluded` and `sensitive_name`.

```console
cargo nextest run --profile ci -p airk-ingest --lib --locked --timings -E 'test(witness_) | test(line_counts_)'
```