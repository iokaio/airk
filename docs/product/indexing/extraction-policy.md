# Collection extraction policy

AIRK 1.10 uses the built-in extraction profiles for supported formats. Use the folder review for source exclusions and **Diagnostics → Index health** or `airk index status --in <folder-or-group>` for coverage. The policy configuration procedures below describe earlier AIRK versions. [Formats](formats.md)

[Permanent source exclusions](source-policy.md) are a separate index-owned
policy. Changing extraction detail or overrides, reindexing or rebuilding cannot
unblock a source. Configuration inputs inside an excluded source scope also
require the native source-policy check before capture; selecting a different
extraction policy does not bypass that check.

If analysis of an eligible text file fails or exceeds its work limit, AIRK may retain lexical text as `partial-text-only` without structural facts. The bounded selection diagnostics explain the fallback. Office and non-text sources need their supported extractor. [Indexing contract](../../../crates/airk-kernel/src/current/indexing/CONTRACT.md)

## Earlier extraction policies

**AIRK 1.8 and 1.9.**

Extraction policy selects an existing native adapter for each eligible source file and, in version 3, the collection’s indexing detail. It is persisted in collection state, separately from source files and editor settings. It does not install parsers, execute build files, follow imports, or enable an external producer.

## Inspect, validate and save

**AIRK 1.8 and 1.9 policy commands.**

```powershell
airk settings project extraction_policy
airk settings project extraction_policy --validate-file extraction-policy.json
airk configure --file set-extraction-policy.json
airk index
```

Global `--root`, `--data-dir` and `--collection` select the collection as on other commands. `settings project extraction_policy` observes current policy; `--validate-file` checks a proposed policy without saving or indexing. `configure` with a draft such as `{"operation":"extraction_policy","path":"/absolute/path/extraction-policy.json"}` saves the policy under the collection writer lock. Its effect becomes visible only in the next successful index publication. Existing reads continue using their published profiles if indexing has not run or fails.

Both read the policy from a file. Input is limited to 128 KiB and 256 rules. Versions 1 through 3 reject unknown fields and adapter IDs. Versions 2 and 3 accept captured header-context rules. Version 3 additionally accepts `detail`: `agent_lean`, `essential`, `balanced` or `detailed`. An explicit reset to Balanced with no adapter overrides saves a policy file with an empty rule list:

```json
{"version":3,"detail":"balanced","rules":[]}
```

From 1.2.3, new collections default to version 3, Agent Lean detail and no overrides. Existing indexed collections without a saved policy keep their published detail; legacy indexes and version 1/2 policies use Detailed. A version 3 policy without `detail` also retains the legacy Detailed interpretation. No policy file is automatically read from the source workspace.

Use `airk configure --stdin` with `{"operation":"detail","level":"balanced"}` (or `agent_lean` / `essential` / `detailed`) to change only detail while preserving adapter rules. Status includes `configured_detail`, `published_detail` and `pending_reindex`; [index detail](ingestion-limits.md#index-detail) explains the evidence retained at each level.

Agent Lean is the new-collection default from 1.2.3; it was opt-in in 1.2.0–1.2.2. The display labels are **Agent Lean**, **Rich Structure** (`balanced`) and **Search Only** (`essential`); Detailed remains an advanced option. Agent Lean retains selected declarations/signatures/imports, local structure and useful document facts, while omitting continuity fingerprints and broad document inventories. It retains supported call occurrences as unresolved syntax candidates, and exception handlers (`exception_handler` facts for written `catch`/`except`/`rescue` clauses) since adapter detail 3. Its default vector policy skips reviewed lockfile basenames and minified JS/CSS; saved explicit vector policies keep their semantics. See [1.2.3 defaults](../../releases/release-1.2.3.md) and [1.2.0 operation and limits](../../releases/release-1.2.0.md).

## Detail-aware extraction

**AIRK 1.8 and 1.9 extraction-detail control.**

For qualified common grammar profiles, detail is selected before rich syntax evidence is built. Essential still parses and walks the source, but captures only cheap written definition/signature spans for semantic planning. It does not build optional code facts, scope/documentation metadata or continuity fingerprints. Balanced retains generic call evidence alongside declarations, imports, structural facts, recognized framework call/annotation cues and declaration continuity. Detailed keeps the existing supported evidence. The qualified shared path covers Rust, Python, JavaScript, TypeScript/TSX, Go, Java, C/C++, C#, Bash, PowerShell, Lua, Swift, Kotlin, JSON, YAML, TOML and CSS; this optimization does not expand those adapters' language understanding.

Essential Markdown, instruction Markdown and plain text collect heading spans without date, quantity, modality or requirement classification. PPTX applies that selected prose work after native text extraction. Qualified Markdown/code children in composite hosts receive the parent detail, with child coordinates and native locations preserved. Detailed document continuity uses a separate unit-only pass that does not repeat factual classification. DOCX/XLSX, repaired PHP/Ruby/SQL, repository/project/specialist adapters and other unqualified producers still build their supported raw evidence before detail selection. Composite host structure likewise retains its existing producer path. Native Office conversion still runs before prose classification.

Transient semantic seeds hold bounded written coordinates separately from retained facts. They produce the same complete semantic projection under all detail levels, including gaps and original native/mapped domains; they are not a second set of published facts. After selection, retained fact references and syntax-node references are normalized in separate namespaces before continuity generation. Complete selected-payload tests compare optimized paths with full-analysis references, including facts, identities, continuity, chunks and locations. Specialized fallbacks are kept until equivalent selected output is qualified.

The current extraction identity is `native-facts/11`, native adapter versions include `/sizing-1/detail-3` (detail 3: Agent Lean and the Lean retained profile also keep `exception_handler` facts), and chunk strategy remains 3. This is a rebuild boundary for older derived indexes. Open the index in **Indexes and sources** in AIRK Management. If it shows **Rebuild required**, select **Review rebuild** to rebuild from source while preserving saved collection configuration. Supporting extraction-policy versions 1–3 preserves configuration semantics; it does not make old index formats readable. Worker count is separate from policy and identity; see [bounded extraction workers](ingestion-limits.md#bounded-extraction-workers).

## Rules and selection

**AIRK 1.8 and 1.9 selection policy and overrides.**

```json
{
  "version": 3,
  "detail": "balanced",
  "rules": [
    {
      "selector": {"kind": "exact", "path": "src/generated.rs"},
      "case_sensitive": true,
      "adapter_id": "text"
    },
    {
      "selector": {"kind": "scoped", "prefix": "include", "suffix": ".h", "basename": null},
      "case_sensitive": true,
      "adapter_id": "cpp"
    }
  ]
}
```

Selectors use collection-relative paths with `/` separators. Absolute paths, backslashes, empty path components, `.` and `..` are rejected. `exact` matches one path. `scoped` matches descendants of its prefix, optionally restricted by literal suffix and/or basename; an empty prefix covers the collection. These are literal selectors, not glob patterns. A case-insensitive rule uses ASCII case folding; source paths retain their original spelling.

An exact match precedes scoped matches. Among scoped matches, the longest prefix wins; case-sensitive matches precede case-insensitive matches at equal specificity. Multiple matching rules with equal precedence cause selection to fail rather than silently choosing the first rule. `validate` checks rule shape and registered adapters; it does not scan source paths, so a path-specific conflict can first appear during indexing.

Without an override, selection uses the registry's known basenames, registered compound suffixes, ordinary suffixes, bounded content discriminators, then text fallback. Available adapters and their capability limitations appear in `show`. Selecting an adapter does not expand its supported dialects or turn syntax references into resolved references. For ambiguous formats, choose a qualified adapter explicitly rather than assuming a filename establishes project semantics.

Index reports expose bounded `selection_diagnostics` warnings, including the adapter actually selected, and `selection_diagnostics_truncated` when the list exceeds its limit. These warnings are regenerated during scans, including extraction reuse. If a text adapter fails, the warning uses `extraction_failed` or `extraction_budget_exceeded` and the file retains its lexical text with `partial-text-only` status. They do not mean the file was skipped and do not replace native parse status.

### Captured header context

**AIRK 1.8 and 1.9 configuration contract; see [current format support](formats.md).**

Version 2 can select C/C++ headers from explicitly declared local compilation arguments:

```json
{
  "version": 2,
  "rules": [{
    "selector": {"kind": "header_context", "prefix": "build/include", "configuration": "build/compile_commands.json"},
    "case_sensitive": true,
    "adapter_id": "cpp"
  }]
}
```

This rule accepts a bounded JSON array of compilation entries whose relative `file` is resolved beneath the configuration file's directory. An eligible entry has `directory` absent, empty or `.` and an `arguments` array containing explicit `-x c++` or `-xc++` (likewise `c`). The rule's adapter must agree. Compiler names and shell command strings are not interpreted. Absolute paths, escaping paths, unsupported bases, conflicting entries and missing context do not imply C++ selection; unresolved headers retain C and a warning. Exact/scoped overrides take precedence over context rules.

Only the declared configuration files are captured, using registered-root discovery, ignore and symlink rules. At most 16 files, 128 KiB per file, 1,024 entries and 128 arguments per entry are admitted; argument strings are capped at 4,096 bytes. Discovery and reads consume the existing scan budgets. The same captured bytes supply the indexed configuration artifact, and the actual SHA-256 enters affected header profiles. Changes apply on publication and invalidate only affected effective profiles. AIRK does not run a compiler or claim build-accurate configuration. Version 1 rejects header-context rules.

## Configured versus published state

**AIRK 1.8 and 1.9 policy contract.**

All three commands return policy status:

| Field | Meaning |
|---|---|
| `policy`, `digest` | Configured policy, or the proposed policy for validation, and its canonical digest |
| `origin` | `default`, `explicit`, or `preview` |
| `applied_digest` | Policy digest recorded by the published inventory, or null when unavailable |
| `pending_reindex` | Configured/proposed digest differs from the published digest; true when no applied digest exists |
| `publication` | Current exact publication token, or null when unavailable |
| `adapters` | Registered profiles, capability dimensions and limitations |

Selection is recomputed before extraction reuse. Files whose effective profile remains unchanged can reuse extraction; changing a relevant profile invalidates that file's evidence without pretending its source bytes changed. Saving a policy does not rewrite existing citations or reinterpret a reader's pinned publication. A full rebuild from **Review rebuild** runs extraction again.

## Inspecting a policy

**AIRK 1.8 and 1.9 policy commands.**

Open **AIRK: Manage Indexes and Sources** in VS Code to find the target index. From the CLI, `airk settings project extraction_policy` reports its native policy. Follow the validation and configuration steps above to change it. Run `airk index` when you are ready to publish the new extraction.

## Explicit versioned retained profiles

**AIRK 1.8 and 1.9 format evidence.**

The **locally accepted P11b working build**, on working version **1.8.8**, introduces Lean and Rich as separate retained
profiles under extraction-profile contract 3 and policy version 4. Existing
`essential`, `agent_lean`, `balanced` (Rich Structure, legacy) and `detailed`
settings retain their existing meanings and defaults. Reply projection remains
independent. A missing historical profile is unknown; an existing historical
profile without `index_detail` retains its original Detailed meaning.

On a native owned index with a published baseline, prepare an explicit reviewed
configuration draft such as `{"operation":"retained_profile","target":"lean"}`
through the existing native configuration preparation/receipt path. Preparation
returns the exact publication and configured/applied policy digests for review.
Workbench offers the same native review through its existing configuration flow. Saving the desired policy
and publishing the new representation are separate outcomes. Pause, manual
updates, watches, vector eligibility and model settings are preserved. The current
publication remains available to the supported runtime if indexing fails or is
canceled. An interrupted request must be reconciled by its exact saved receipt;
unknown outcomes never authorize mutation replay. A known failed request requires
current review before a new request.

The implementation selects the exact current Rust, manifest, Markdown,
instruction Markdown and DOCX producers. Lean preserves supported package,
dependency, script, workspace and configuration evidence in manifests; Rich keeps
that core plus supported additions. Other versions/families keep their recorded
legacy fallback. Rich retains evidence from supported producers. The initial
full-producer path runs the same parser regardless of retention profile.

Policy 4 stores the selected `retained_profile` and an explicit
`legacy_fallback_detail`; its legacy `detail` field is absent. Existing policy
versions retain their bytes and semantics. Adapter-rule edits may retain an
already published new profile, while changing the profile requires native review.
Per-file cache identity includes only effective producer inputs and the selected
family algorithm, rather than the entire collection policy. A repeated applied
choice queues no new source pass; restoring the applied choice over a different
pending desired policy still saves that choice. Previously queued independent
source work is preserved.

Scoped P11b qualification passed: 52 native cases on the original functional
source, two current-source resource cases, actual release CLI/MCP migration,
native clients/fault/replay gates, 746 UI tests and 11 focused Mac ARM tests across
the recorded initial batch/supplement. Their exact identities, the original Mac
zero-test command failure and resource limits remain in the
[ledger](../../research/implementation-v190.md#p11b--local-phase-checkpoint-6-november-2026).
P11b is accepted for unpublished local development.
Migration requires an already published baseline; this does not add a
first-publication picker for an empty index. The measurements describe only the tested platform and extraction workload.
