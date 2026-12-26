# Source policy: live reservation predicates

`source_policy.rs` owns the pure live predicates `source_root_is_reserved` and
`retained_agent_edit_path`. This addition changes no serialized source policy,
root type, digest framing, schema identity or retained-fixture validation.
`validate_root_path` remains syntax-only so historical state remains readable
for diagnostics and recovery.

`source_root_is_reserved` recognizes any ASCII-insensitive `.airk` component
in the complete source root. Selecting a deeper root cannot erase that private
ancestor. `retained_agent_edit_path` recognizes consecutive `.airk` and
`agent-edits` components, including that root and all descendants/versions.
It fences explicit administrative capture independently of source policy,
while unrelated legacy `.airk` administrative inputs keep their existing
explicit authorization behavior. Similar names do not match.

Windows drive/UNC/verbatim path strings split both native slash spellings;
POSIX strings split `/`, preserving literal Unix backslashes. These are lexical
reservation checks, not OS identity/canonicalization or authorization proof.
Native callers must preserve admission, canonicalize metadata as appropriate,
retain no-follow traversal, and refuse unknown native boundaries. Never use
the helpers to follow a redirect or substitute a newly resolved capture path.

The stored exclusions, with those that AIRK makes for size, are in the
[registry contract](../../../airk-store/src/service/registry/CONTRACT.md#folders-that-airk-leaves-out-for-their-size-decision-194).

## Generated files (Decision 201)

A policy can hold the object `generated_files` `{rule, on, kept}`: the choices of
the user about files that a program wrote. A policy without it keeps its bytes and
digest.

- **One answer.** `GeneratedFilesSetting::of` takes the default of the index
  (`generated-files.json`) and this object, and says `on`, `off` or `suggested`
  with the kept places. The object replaces the default as a whole, also after
  the last kept place was taken back. Nothing else derives this answer.
- **Kept places.** `{root, path}` is one folder with everything in it.
  `{root, parent, name}` is every folder `name` in a subfolder of `parent`, also
  a later one. At most 64, in ascending order, and each in a source folder of the
  policy.
- **Size exclusions.** `choose_generated_files` takes back every automatic
  exclusion that a kept place lies in, holds or is. A policy with both is
  invalid. An exclusion of the user stays and wins.
- **Turned on by AIRK.** `leave_out_for_size` can carry the object, only with
  `on: true`, and only if the user never chose. Then its list of folders can be
  empty.
- **Digest.** `GeneratedFilesSetting::digest` is absent while the rule is only
  suggested. Rule number, switch and kept places are its input.

Tests: `airk_core::generated_files::tests` and `source_policy/tests.rs`.

The independent component cases live in the separate `source_policy/tests.rs`
test module. The per-platform ingestion and actual public-read tests belong
to their consumers; passing pure cases does not qualify native path aliases,
archive creation, privacy, Git/package exclusions or OS publication.
