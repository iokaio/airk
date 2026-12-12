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