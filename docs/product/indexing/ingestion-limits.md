# Ingestion limits

In AIRK 1.10, check indexing progress, coverage and refusals with `airk index status --in <folder-or-group>` or **Diagnostics → Index health**. The extraction-level and scan-limit commands below describe earlier versions.

Collections without a saved policy use machine-aware sizing. AIRK detects physical RAM on Windows and macOS, and physical RAM constrained by readable standard cgroup memory limits on Linux. The eligible-source budget is **one eighth of that capacity, capped at 4 GiB**. With unavailable or invalid memory information it uses **512 MiB**. It uses total capacity, not fluctuating free RAM; it does not reserve memory or promise that indexing fits in that much RAM. Unusual cgroup mounts and other process-specific memory restrictions may not be detected.

| Limit | Automatic policy on a machine with at least 32 GiB RAM |
|---|---:|
| Raw source file | 256 MiB |
| Eligible source per collection | 4 GiB |
| Extracted text per collection | 8 GiB |
| Successfully extracted files | 100,000 |
| Visited non-ignored entries | 1,000,000 |
| Raw reads per index pass | 16 GiB |
| UTF-8 or extracted text per file | 32 MiB |

For 16 GiB RAM the source/extracted/read budgets are 2/4/8 GiB; for 8 GiB RAM the source/extracted/read budgets are 1/2/4 GiB; for 4 GiB they are 512 MiB/1/2 GiB. The per-file admission limit never exceeds the source budget. These are admission limits, **not qualified workload sizes**. [Scale qualification](../../archives/architecture/scale-qualification.md) records measurements.

## When you add a folder

The review of a new folder measures it before anything is saved. It follows the rules of the first index: the ignore files, your exclusions and the files that AIRK can read as text. It compares the result with the limits on source size and on files from the table. A new folder has no saved limits, so the automatic ones apply.

The review first leaves out [generated files](#generated-files), such as logs, and shows how many there are and how large. The sizes below are without them.

- **The folder fits.** The review shows the most that it can hold.
- **The folder is too large.** The review shows its size, the limits and the largest subfolders. It marks some that are enough to leave out ([how AIRK chooses](#how-airk-chooses-what-to-leave-out)). You can mark others. Admin then shows what stays. **Leave out and review again** adds your choice to the exclusions of the review. In a terminal, `airk folder add` prints the `--exclude` options to add. If you approve the folder without a choice, its first index stops at the limit, and AIRK then tries to leave out enough subfolders by itself ([next section](#when-a-folder-that-you-added-is-too-large)).
- **No choice of subfolders is enough.** The review says so. It counts at most 64 exclusions, because a new folder cannot have more. Add a smaller folder, or exclude single files.
- **The measurement did not finish.** It ends after about 25 seconds, and you can stop it earlier. The review then says that it is not known whether the folder fits. If all files were counted but not all of them were checked for text, it shows sizes with "up to" and marks nothing.

You can approve the folder in each case. The limit on extracted text is not measured, because that text is known only after AIRK has read each file completely. A folder that fits here can therefore still reach that limit while it is indexed.

## Generated files

Generated files are files that a program wrote by itself, such as logs. They can be most of a folder, and a search in them seldom helps. AIRK leaves them out of a new folder. Your files stay as they are.

| What | When AIRK leaves it out |
|---|---|
| A folder with such files | At least 50 of its files, and at least 95 percent of them, have a name with a date and a time to the second and also a fraction of a second or a long ID, such as `run-2026-12-01T10-30-00.123.json`. The names must also be of few kinds. |
| Folders of one name | At least three such folders lie in subfolders of one folder, for example `logs` in each subfolder of `runs`. A further `logs` folder there is then judged from its first file. |
| Python packages | Everything in `site-packages` of a Python environment. |

Only the generated files of such a folder are left out. Source code, SQL, project files, documents, YAML, XML and `README` files stay in the index whatever their name is. AIRK judges the names again at each complete check, so a folder can come to this list or leave it.

**See what is left out.** The review of a new folder, **Exclusions** in Admin and `airk index status` show the number of files, their size and the folders. A search or an overview says that generated files were left out. An agent that may read only part of the folder learns no names or numbers.

**Keep some of them.** In Admin, select **Keep in the index** beside a folder, or enter one under **Folder to keep in the index**. In a terminal:

```console
airk folder edit <folder> --keep-generated runs/nightly/logs/
airk folder edit <folder> --keep-generated 'runs/*/logs/'
```

The second form keeps every `logs` folder in a subfolder of `runs`, also those that come later. `--stop-keeping-generated` takes a kept folder back. An index can keep 64 such places. If that is not enough, keep a folder further up or index all of them.

**Index all of them.** Select **Index them all**, or use `--leave-out-generated off`. AIRK does not turn this on again by itself. What you kept is remembered for the time when you leave them out again.

Each choice has a review, which measures the folder and says whether it then fits. When you confirm, AIRK refreshes the index.

- **An index from an earlier version** keeps its generated files. AIRK suggests to leave them out, and you can accept that or end the suggestion. If such an index is over a size limit and you have not chosen, AIRK leaves its generated files out before it leaves out other folders.
- **Your own exclusions win.** A file that you excluded stays out, also in a folder that you keep.
- **What AIRK left out for the size** comes back if it lies in a folder that you keep, holds it or is that folder. The review names it first, with its size, and says whether the index is then over a limit. AIRK then leaves out other folders, but not one that you keep.
- After the first choice, [the source folders of the index are fixed](source-roots.md).

## When a folder that you added is too large

A folder can be over a limit in its first index, or grow over it later. The refresh then fails, and the last index stays. AIRK measures the folder, leaves out subfolders until the rest fits, and refreshes the index. You do not have to do anything. This works for the limits on source size, extracted text and files.

**Folders** in Admin and `airk index status` name the subfolders that AIRK left out, how large each one was, and the limit that the folder was over. Folders of one name can share a line, such as "`logs` in 28 subfolders of `testdata`". A search or an overview says that part of the folder was left out, and never reports complete coverage. An agent that may read only part of the folder learns that something was left out, but no names, numbers or sizes.

To leave out something else:

- In Admin, select **Choose what to leave out** on the folder. **Exclusions** lists what AIRK left out in its own group. **Choose something else** takes back one subfolder, or all of one name, and lets you pick files or a folder further down.
- In a terminal, use `airk folder edit <folder> --replace-size-exclusion <subfolder> --exclude <path>`. Repeat either option for more paths. `--replace-size-exclusion .` takes back everything that AIRK left out.

The review measures the folder with your choice and says whether it then fits. When you confirm, one step replaces the exclusion and starts the refresh.

- AIRK never changes an exclusion that you made.
- What AIRK left out stays out, also when the folder becomes smaller, until you change it.
- If you only remove such an exclusion while the folder is still too large, the next refresh fails and AIRK leaves the subfolder out again. The review says so first.
- AIRK does this once. If the refresh after it fails for size too, AIRK reports that and leaves nothing else out. After a complete refresh, or a change of the exclusions by you, it can do it again.
- While the folder stays over a limit, AIRK looks at it again one hour after something in it changed, or after a day without a change. If the system reports no changes in the folder, it looks once an hour. It does not wait after you change the exclusions or refresh the folder.
- If no choice of subfolders is enough, AIRK changes nothing and says so. Exclude some of the folder yourself, then refresh it.
- If you change the exclusions or the source folders while AIRK measures, your change wins.

One index can hold 128 exclusions, and one change must fit a fixed size. In practice AIRK can leave out about 45 subfolders at once, fewer if their paths are long. If more would be needed, it changes nothing.

To find the extracted text of each subfolder, AIRK reads the files once more after a refresh fails for that limit. For a large folder this can take minutes.

### How AIRK chooses what to leave out

AIRK looks at subfolders of every level and leaves out as little as possible, in few folders that you can recognize:

- one subfolder that is enough,
- all subfolders of one name below one folder, if there are at least three, or
- the largest subfolders of one folder, at most 16.

It takes the choice that leaves out least. Folders that are mostly source code or documents count three times, and several folders without a common name count half again as much. A choice never leaves out all source code of an index that has some, however little it is. AIRK then leaves some room, up to 5 percent of the limit, if this costs little. If no single choice is enough, it leaves out the largest subfolder and looks again. Equal sizes always give the same choice.

## Index detail

**AIRK 1.8 and 1.9 detail settings.**

Each collection selects how much derived evidence to retain. **Agent Lean (`agent_lean`) is the default for new collections from 1.2.3.** Existing saved extraction policies retain their selected level until explicitly changed; existing collections without a saved policy retain their published level.

| Level | Retained native evidence | Deliberate omissions |
|---|---|---|
| Search Only (`essential`) | Searchable text, source paths/hashes, exact original locations | Structured facts, relationships and symbol/document-unit continuity |
| Rich Structure (`balanced`) | Essential plus adapter-supported declarations, signatures, imports, structural/configuration/document facts, call occurrences and declaration continuity | Document-unit continuity |
| Agent Lean (`agent_lean`) | Searchable text, exact locations, declarations/signatures/imports, supported call occurrences, exception handlers, selected local structure and document facts | Continuity fingerprints and broad document inventories |
| Detailed | The full existing adapter-supported fact/relationship and continuity output | Adapter limitations still apply; no claim of complete resolution |

Start lean and fast. Move to Rich Structure when broader structural facts or declaration continuity help the task, or Detailed when document-unit tracking or its other supported evidence is needed. Search Only suits workflows that require text and citations without structured facts. Richer detail can add extraction work and retained data; semantic inference remains separate, so this is not a guarantee of faster vector indexing.

Review the extraction policy for the selected collection, then submit the detail level you want to apply at its next index. Changing the level preserves adapter-selection overrides.

```console
airk settings project extraction_policy
echo '{"operation":"detail","level":"agent_lean"}' | airk configure --stdin
echo '{"operation":"detail","level":"essential"}' | airk configure --stdin
echo '{"operation":"detail","level":"balanced"}' | airk configure --stdin
echo '{"operation":"detail","level":"detailed"}' | airk configure --stdin
```

Detail is included in extraction identity. An ordinary index pass re-extracts files whose level changed and publishes current evidence through the recovery journal. Progressive scheduled batches can become readable before the complete scan finishes; the panel reports the configured and applied levels separately. A failure retains previously committed evidence and reports the incomplete work. Increasing detail requires re-extraction; historical generations and history-retention settings are unavailable in 1.2. Explicit provider imports remain separately bound evidence.

All levels keep text and citation accuracy, including original document locations. Qualified common grammar adapters apply detail during their syntax walk: Search Only avoids rich code metadata and fingerprints, while Agent Lean and Rich Structure retain supported call occurrences and recognized framework cues. Search Only Markdown/plain-text extraction collects heading boundaries without classifying dates, quantities or requirements. PPTX applies the selected prose detail after native text extraction; DOCX/XLSX and other unqualified producers retain full extraction followed by selection. [Extraction policy](extraction-policy.md#detail-aware-extraction) lists the qualified scope. Parsers still run within their existing source/node budgets; reduced detail does not promise proportional time savings.

Written definition and heading spans are captured independently of optional facts. They preserve vector-planning boundaries, written context and native/mapped locations even when Search Only retains no facts. File, parsing, memory-work and disk quotas remain independent. Fact and relationship responses include an `indexing` object naming the published level and deliberate omissions. An empty result at a reduced level must not be interpreted as proof that the source has no such facts.

### Execution and compression

**AIRK 1.8 and 1.9 controls and format evidence.**

The former `execution` command (no longer available; `airk` has no equivalent) reported CPU/memory admission and the storage-root slot policy. `AIRK_EXECUTION_MODE` selects `automatic`, `interactive` or `throughput`; existing worker settings remain bounded ceilings. These estimates do not enforce an RSS limit. The former `index --scheduled --progress` emitted committed progress as JSON on stderr, preserving final stdout JSON; `airk index` has neither option. Discovery totals remain unknown until a complete inventory.

Optional retained-object compression is off by default. The former `compression set automatic` command affected future immutable writes, and `compression repack --max-files 32` rewrote a bounded batch through the recovery journal, continued with the returned `next_after` using `--after`. Neither command exists any longer and `airk` has no equivalent. See [the release notes](../../releases/release-1.2.0.md#optional-lossless-retained-object-compression) for byte limits, exact evidence guarantees and accounting scope.

## Inspect and configure

**AIRK 1.8 and 1.9 commands.**

In **AIRK: Manage Indexes and Sources**, choose the index under **Registered indexes**, set **Project settings view** to **scan limits** and select **Read settings**. The policy reports the automatic recommendation and any saved override. **Inspect source status** reads the cached inspection. For a fresh measurement, run `airk inspect` for the selected project, then read the inspection again after the job finishes.

To change a limit, validate the policy file first. In Management, enter the configuration draft under **Configuration draft (JSON)**, choose **Review configuration**, inspect the request and select **Apply this reviewed configuration**. From the CLI:

```console
airk settings project scan_limits
airk settings project scan_limits --validate-file limits.json
airk configure --file set-limits.json
echo '{"operation":"reset_scan_limits"}' | airk configure --stdin
```

If indexing stops at a source, extracted-text, file-count, discovery or read budget, inspect the reported limit before changing the policy. Larger limits can increase indexing time, memory use and disk usage. Per-file extraction limits and disk quotas still apply. After applying a reviewed change, choose **Queue reindex** for the selected registration. Unattended workers continue to enforce the configured limits.

`airk settings project scan_limits` returns the effective policy with the detected memory, automatic recommendation and whether a saved policy is active (the former `describe` view). `set-limits.json` is a draft such as `{"operation":"scan_limits","path":"/absolute/path/limits.json"}`. `reset_scan_limits` removes the current collection's explicit override. Existing saved limits are never silently increased or replaced; an old 64 MiB policy stays in force until explicitly changed or reset. All changes apply on the next index; they do not publish or discard evidence.

An explicit policy equivalent to the largest automatic defaults is:

```json
{
  "file_bytes": 268435456,
  "corpus_bytes": 4294967296,
  "extracted_bytes": 8589934592,
  "files": 100000,
  "discovery_entries": 1000000,
  "read_bytes": 17179869184
}
```

All six settings are required; unknown fields are rejected. Explicit validation ceilings are 256 MiB/file, 64 GiB eligible source, 128 GiB extracted text, 1,000,000 files ([more than 100,000 files does not work fully](../../releases/known-issues.md#a-file-limit-above-100000-does-not-work-fully)), 10,000,000 discovery entries and 128 GiB pass reads. The **4 GiB cap applies to automatic defaults**, not a deliberate larger policy. Memory detection does not override explicit settings.

## Extraction, storage and failure behavior

Raw source size and extraction cost have separate bounds. UTF-8 sources above 4 MiB and up to 32 MiB retain their complete text and original line locations, with `partial-text-only` status. They do not run syntax, structured-data, embedded-language or prose-fact extraction and do not claim symbols, relationships or continuity. Smaller files also retain lexical-only text if their text or composite adapter fails or exceeds a structured work limit. The same text size and publication limits apply. Office packages, non-UTF-8 and NUL-containing input, and files excluded by policy are ineligible for lexical fallback. Files beyond the text limit are explicitly skipped, never silently truncated.

Office sources can be admitted up to the raw file limit. Extracted text and individual OOXML parts remain bounded to 32 MiB. Slide, sheet, cell, aggregate XLSX XML, fact and nesting limits also apply. Office parser calls run to completion. Byte ceilings limit input and output sizes.

Scanning defaults to serial extraction and can admit a bounded batch of pure extraction jobs as described below. Protected source reads, hashing, profile/reuse decisions, binding and retention stay on the coordinator. Eligible corpus totals include all source aliases and count successfully extracted files, including reused files. Unsupported candidates still consume discovery/read budgets. Oversized or unextractable individual files are reported as skipped. Exhausted collection/discovery/read budgets fail the whole pass and preserve the previous published generation. If a folder's first full pass fails after publishing intermediate batches, AIRK reports it as a partial index instead of claiming a complete previous index is kept. AIRK then leaves out subfolders if that helps ([when a folder is too large](#when-a-folder-that-you-added-is-too-large)). Collection-limit errors include measured totals, configured limits and the file that crossed the limit.

The compact catalog remains bounded to 512 MiB; extracted-object JSON to 256 MiB; retained sources to 256 MiB; facts and metadata retain independent bounds. Storage quotas and physical free-space admission remain separate and authoritative. A 4 GiB source allowance does **not** imply a 4 GiB index: text, postings, facts, original sources, current retained objects and temporary publication files all consume storage. Collections without a saved quota policy default to a 256 GiB collection quota within a 500 GiB data-root quota. Existing explicit quotas remain in effect. Inspect [storage quotas](storage-quotas.md) before raising them; automatic memory sizing never raises disk quotas.

Use an isolated data root for workload qualification. Inspect skipped files, measured peak RSS, disk use, retrieval quality and full-disk recovery before treating a larger permitted workload as supported performance.

The 512 MiB inventory ceiling includes full change-tracking metadata. Code-heavy repositories can exceed the former 128 MiB ceiling even with less than 100 MiB of source. Writers, retrieval readers and retained-catalog readers share this ceiling; AIRK does not discard continuity records to fit it. Decoded metadata, serialization and validation can consume substantially more memory than the encoded inventory. Inventory overflow still fails publication and retains the previous generation.

## Bounded extraction workers

**AIRK 1.8 and 1.9 rollout evidence.**

`AIRK_EXTRACT_WORKERS` requests 1–4 extraction workers; the default remains **1** pending workload qualification. Invalid values fail explicitly. Worker count is an execution setting and does not change extraction identity or evidence. DOCX, XLSX, PPTX and sources above the 4 MiB structured-input ceiling always run serially after pending work drains. Reuse and storage callbacks also run on the coordinator.

Worker admission uses a separate memory heuristic: one eighth of detected capacity, capped at 4 GiB, or 512 MiB when unknown. It allows 256 MiB for the coordinator's protected read and 580 MiB per admitted worker: two 256 MiB allowances for serialized result/validation work, 4 MiB of source and 64 MiB of parser allowance. The admitted count is at least one and never exceeds the request or four. With a request of four, 8 GiB RAM admits one worker, 16 GiB admits three, and 32 GiB or more admits four. This heuristic does not reserve memory and is **not an RSS cap**; decoded payloads and native allocations can exceed their encoded sizes. The collection-source sizing cap is 4 GiB independently.

At most the admitted worker count of jobs can be queued, running or waiting for delivery together, with at most 4 MiB of source per worker. Results must pass the existing 256 MiB serialized-payload limit. The coordinator may additionally hold one source while draining a batch. Results, skips and retention callbacks follow the scan's captured discovery order, regardless of worker completion order; this is not a guarantee of filename sorting or identical discovery order across runs. An earlier fatal extraction/retention error takes precedence over a later coordinator error. Shutdown closes channels, discards queued work and joins in-progress workers; it does not forcibly preempt a parser.

Reports distinguish requested/admitted/spawned workers, parallel/serial jobs, in-flight source high water, the encoded-result allowance, coordinator source high water and time waiting for results. `extraction_work_us` sums wall time spent inside pure extraction jobs, excluding coordinator reads, hashing, reuse, binding and retention; it is not CPU time and can exceed elapsed indexing time when jobs overlap. The [optimization qualification ledger](../../history/indexingenhancements.md) records measured throughput and memory separately from these admission bounds.
