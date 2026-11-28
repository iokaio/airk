# Back to Rust: what the prototype taught, and how to keep experimenting inside the product

Written 28 November 2026 at the user's request, after the single-Arbiter
end-to-end comparison. This is analysis and a proposed plan. Nothing here is
decided or built. It draws on the
[research record](topical-index-research.md), the
[handoff](topical-index-handoff.md), the
[kernel loop page](gather-context-loop.md), the kernel and index contracts,
and the two private result files of series `E2E-single-r1`.

## 1. Summary

1. **The last comparison measured the price of offering AIRK, not the
   quality of Gather Context.** In three of four AIRK sessions the agent
   never called `gather_context`. Those three still cost 27 to 78 percent
   more. The one session that called it was 8 percent cheaper and took 3
   turns instead of 5.
2. **Most of the extra cost is a fixed charge at session start.** Three AIRK
   sessions wrote about 12,900 more tokens to the one-hour cache than their
   ordinary pairs (17,130, 16,895 and 17,089 against 4,258, 4,023 and
   4,217). At the comparison's $4 per million that is $0.052 a session. On
   the Munarium narrow task that charge is the whole difference ($0.1253
   against $0.0730). The likely content is the seven tool definitions and
   the skill; the receipts do not itemize it, so that is an inference.
3. **The Python prototype is a poor stand-in for the product.** It scans
   live files with Python regular expressions (5 to 10 seconds a call), runs
   Qwen in a separate Python process (58 seconds for the one live call),
   serves a subset of the Gather options, and borrows the other six tools
   from the native service. Its replay numbers are useful for comparing
   rules with each other. They do not predict product cost or latency.
4. **What the prototype did establish is a set of levers.** About sixty
   things were varied across the experiments. Section 2 lists them with
   what each one did.
5. **Recommendation.** Stop tuning in Python. Move the levers into the Rust
   kernel as one policy value read from a JSON runbook, add a free replay
   command over real indexes, and port the prototype's gathering strategy
   as switchable steps. Keep the lexical index. Add the topical map and
   live reads beside it. Section 7 is the plan.

## 2. Inventory of experiment levers

Every variable that an experiment changed, from 27 and 28 November 2026.
"Free" means replay with no agent. "Paid" means agent sessions. Effects are
the measured ones; where a result was inside the noise it says so.

### 2.1 What the agent sees before it calls anything

| # | Lever | Values tried | Measured effect |
| --- | --- | --- | --- |
| 1 | Number of MCP tools | about 30, 10, 7 | Not measured as a cost by itself. The 7-tool surface plus skill still adds about 12,900 prefix tokens (E2E). |
| 2 | Tool names | old names; review names (`find_identifier_occurrences`) | Not measured separately. |
| 3 | `gather_context` description | `d0-build`, `d0b-no-untrusted`, `d1-selective`, `d2-build` | With the prototype's own content, no visible difference. `d1-selective` was never run. |
| 4 | Server guidance text | distrust sentence; none; trust line | Paid, munarium-T1, perfect content: distrust 9 percent saving, trust line 41 percent. |
| 5 | Skill | none; explicit invocation (Badger); natural, original text; natural, revised text (Caribou) | Explicit: Gather use 0 of 5 to 5 of 5, correct patches 4 of 5 to 2 of 5. Natural: used in 7 of 10 live sessions; 1 of 4 in E2E. |
| 6 | Scope | agent chooses; configured on the connection | Decision, not measured. Removes a listing round trip. |
| 7 | Tool offered at all | plain arm against offered arm | E2E: offering costs 37 percent more over four pairs. Aardvark: within noise on three tasks. |

### 2.2 Whether the tool answers

| # | Lever | Values tried | Measured effect |
| --- | --- | --- | --- |
| 8 | Decline rule | off; version 1; version 2 (wide words in task only, files that define named symbols, language scoping) | Free: declines 4 narrow tasks, passes the 5 required. Paid: loss on munarium-N-C2 falls from 74.8 to 4.4 percent, on bookbuilder-N-C4 from 82.9 to 36.9. |
| 9 | `NARROW_FILES` threshold | 3 | Only value tried. |
| 10 | Refusal wording | three drafts; the user's sentence | Not compared in paid runs. |
| 11 | Refusal file list | with; without | With: the list was wrong on bookbuilder-N-C4 and agents ignored it. Dropped. |

### 2.3 The reply

| # | Lever | Values tried | Measured effect |
| --- | --- | --- | --- |
| 12 | Layout | full (16 files, census, outline); focus (6 files); ranges without text; passages | Paid, perfect content, munarium-T1: passages 20 to 29 percent saving, ranges 15 to 20. Full layout with prototype content: 7 to 19 percent dearer than no tool. |
| 13 | `use` line | none; assurance; plus no-reread; plus completeness; the old line with a partial-read instruction | Paid, perfect content: 20.0, 17.9, 14.6, 23.3 and 40.8 percent saving. Only the old line is clearly outside noise. Its partial-read instruction is untested alone. |
| 14 | Files in the reply | 6, 16 | Free: 47 truth files in the first 6, 72 in the first 16, of 168. |
| 15 | Passage byte cap | 8,000; 14,000; 16,000; 20,000 | Free with Qwen: 14,000 to 20,000 moves 40 to 46 of 113 notes for 29.5 percent more bytes. No paid evidence that the extra bytes pay. |
| 16 | Whole-reply cap | 8,192; 14,000; 20,000; 24,000; 131,072 | Free: a tight complete-frame cap removes most of the gain from extra passages. |
| 17 | Ranges per file | 4 | Free trace: the cut at 4 loses 12 of 61 overlapping notes. Other values not tried. |
| 18 | Range width | 60 lines; passages of 14 lines | Free: shorter excerpts lose one line hit. |
| 19 | First turn per file | off; on | Free: 28 to 30 notes at the lines, 43 to 53 files pointed at, two passage losses. |
| 20 | Offer ranges before full-layout trimming | off; on | Free: 43 to 44 at file level. |
| 21 | Spare-capacity expansion | off; up to 16 adjacent lines each side, originals protected | Free: 29 to 35 of 86 needs get a whole reference; 1,187 more bytes on average; no loss. |
| 22 | Novelty rule for extra ranges | half the lines new | Free: dropped real evidence (an OpenAPI range). Rejected. |
| 23 | Need-first ordering | off; on | Free: part of the adaptive-budget comparison; no clear gain. |
| 24 | Per-need status | covered; "not individually scored" | Kept for honesty; not measured. |
| 25 | Census section | present (10 files, 8 lines a term) | Not isolated. |
| 26 | Outline section | 10 files, 40 names | Not isolated. |

### 2.4 Finding and ranking files (deterministic)

| # | Lever | Values tried | Measured effect |
| --- | --- | --- | --- |
| 27 | Term sources | anchors, quoted strings, identifiers in task and needs, map names holding feature words | The base design. 89 of 113 notes get a search hit in their lines. |
| 28 | Map-name expansion | 28 names; a name needs two words or a rare word | Not varied. |
| 29 | Too-common cut | a term in more than 20 percent of files is not listed | Not varied. |
| 30 | Term weights by source | anchor, quoted, named 2.0; wiring 0.9; enclosing definition 0.7; referred name 0.6 | Not varied. |
| 31 | Defining-file bonus | 1.6 | Not varied. |
| 32 | Distinct-term multiplier | 1 + 0.25 a term | Not varied. Interacts with extra hop terms. |
| 33 | Role weights | source 1.0, test 0.8, configuration 0.7, build 0.6, document 0.35, guidance 0.9; test 1.2 when a test is wanted | Document boost on literal match: 12 of 22 documents reach the first 16, but 6 truth files leave the first 6. Rejected. |
| 34 | Named-language rule | off; other-language siblings at 0.3 | Free: 43 to 47 in the first 6. Kept. |
| 35 | Second hop | 6 files, 24 terms, 40-file cut; all terms at 0.15; score only | All terms: 9 of 113 at the lines (was 28). Score only: reaches 5 more files at ranks 113 to 283, trades 3 gains for 4 losses in the first 6. Rejected. |
| 36 | Hop term order | alphabetical; by use in the top files | No difference. |
| 37 | Sibling test by name | off; on | One file reached at rank 109. No note changed. |
| 38 | Nearest project file | off; on | Two manifests at ranks 87 and 90. No note changed. |
| 39 | File nomination by need | off; on | First 6 fall 47 to 41. Rejected. |
| 40 | Path named in the request | direct credit | Not varied. |
| 41 | Path-word credit | 0.5 of rarity | Not varied. |
| 42 | Map version | `topical`, `topical-v3` | v2 used throughout the later work. |
| 43 | Definition patterns and role tables | one set of regular expressions | Not varied. Language coverage is whatever the patterns catch. |

### 2.5 The model

| # | Lever | Values tried | Measured effect |
| --- | --- | --- | --- |
| 44 | Model | none; Qwen3-Reranker-4B, 8-bit weights, FP16 compute | Free: first 6 from 47 to 64 of 168; qualifying passages 28 to 40 of 113; 17 gains, 5 losses. |
| 45 | What is scored | file cards; ranges; both | File cards chosen. Range scoring with 80 judgments gains 8 needs and loses 7. Joint adds nothing. |
| 46 | Candidate pool | first 40 files | Ceiling with perfect choice and packing: 60 to 70 of 113. |
| 47 | Card content | path plus 480 characters from each of up to 4 ranges; short line-complete card | The short card is worse (19 against 29 of 86). |
| 48 | Query form | task, needs and anchors bundled; one need per judgment; labeled fields; direct-evidence wording; anchors omitted | Bundled 29 of 86 with 800 judgments. Per-need full matrix also 29 with 3,920. Direct wording 25. Anchors omitted 27. |
| 49 | Judgments per call | 40; 80; full matrix | 80 range judgments: 30 against 29. |
| 50 | Input token limit | 1,024 | 3 of 800 cards clipped. |
| 51 | Protected deterministic leader | off; on | 41 against 40, with two new task regressions. Rejected. |
| 52 | Second judgment, weak-need handling, rounds | earlier loop prototype | Weak-need handling changed nothing. Rounds beyond the first help only open needs. |
| 53 | Judging cost | 600 against 2,300 to 4,250 judgments a task | 600 keeps most of the delivery. |

### 2.6 The agent and the harness

| # | Lever | Values tried | Measured effect |
| --- | --- | --- | --- |
| 54 | Evidence source | perfect (oracle); hand-selected; prototype; native kernel | Perfect evidence saves 6 to 9 percent over 20 tasks, 22 to 32 on five of them. |
| 55 | Test access | none; `run_tests` in the session | E2E: both arms 4 of 4 with tests. Without tests, munarium-T1 passes 1 of 5. |
| 56 | Repair turn with test output | without; with | Dragonfly: same repairs, 70.3 percent cheaper with output. |
| 57 | Task kind and width | coding, research; broad, narrow | Narrow tasks lose with any Gather reply. The gain is in broad tasks. |
| 58 | Acting model | Sonnet 5.5 | Only one tried. A weaker actor is untested. |
| 59 | Price basis | invoice; one price for all cache writes | Required for any comparison; cache lifetime alone moves cost. |
| 60 | Session start state | cold prefix; cached prefix | Not controlled. It decides whether the fixed charge in summary point 2 appears. |

### 2.7 What the inventory says

- The levers with a measured effect larger than noise are few: the `use`
  line (13), the reply layout (12), declining narrow tasks (8), the model
  choosing files (44), spare expansion (21) and whether the tool is called
  at all (5, 7).
- Most ranking constants (28 to 32, 40, 41) were never varied. They are
  guesses that worked on twenty tasks.
- Two things dominate cost and are outside retrieval: the fixed charge for
  offering the tools, and whether the agent chooses to call Gather.
- Free replay scores and paid results disagree often enough that a free
  gain is a reason to test, not a result.

## 3. Why the prototype misleads

| Aspect | Prototype | Product |
| --- | --- | --- |
| Search | Python regular expressions over every text file per term; 5 to 10 s a call | SQLite FTS5 and selector lookups; milliseconds |
| Source text | Live files of a frozen snapshot | Stored extraction payloads, with a check against live bytes |
| Documents (PDF, Office, notebooks) | Skipped as binary | Extracted and indexed |
| Model | Separate Python process, block-rounded weights, 58 s for one live call | Native inference lane; a native 4B Arbiter is not qualified yet |
| Gather options | A subset (`budget`, `known`, continuations and several modes are missing) | Full contract |
| Scope, exclusions, denied paths | Re-implemented in the harness; one denied-path leak was found and fixed | Enforced by the kernel |
| Freshness | A changing inventory could expire mid-call | Publications and pinned readers |
| Other six tools | Borrowed from the native service | Native |

A rule that wins in the prototype has shown that an idea is worth trying.
It has not shown what the product would do with it.

## 4. Porting the best of the prototype, with levers

### 4.1 What is already in Rust

- The seven-tool surface, configured scope, the passage assurance and the
  removal of distrust text (commits of 27 November 2026).
- A gathering loop with seven switchable rules
  (`crates/airk-kernel/src/arbiter/answer/rules.rs`, `GatheringRules`:
  lanes, standing, guidance, cited, structure, cross, delivery). A private
  evaluation build can bind another set for its process.
- About seventy compiled constants that are levers in all but name: reads
  per sub-need, search limits, lane hits, callers and callees followed,
  merge gap, read lines, held share, brief and passage byte caps
  (`answer/extend.rs`, `retrieve.rs`, `deliver.rs`, `nominate.rs`,
  `airk-core/src/arbiter/answer_loop.rs`, `airk-mcp/src/response/brief.rs`).

### 4.2 What to port

In order of evidence:

1. **Decline for narrow requests** (lever 8). Cheap, deterministic, and the
   only change that turned a large loss into a small one in paid runs.
2. **The focused reply** (12, 14, 15, 19): six files, a passage cap, a
   first turn for each file.
3. **Spare-capacity expansion** (21): fill unused reply space with adjacent
   lines, never displacing an original passage.
4. **Term extraction and the census** (27 to 29): anchors, quoted strings,
   identifiers, and index names that hold the request's feature words; exact
   counts for each term. The index already answers exact name lookups well
   (90 of 97 truth items); the prototype's gain came from asking it this
   way.
5. **Ranking weights** (30 to 34): term source, defining file, role and the
   named-language rule.
6. **File scoring by the Arbiter over the first 40 files** (44 to 50), once
   a native 4B lane is qualified. Until then the step exists and is off.

Not ported: file nomination by need, the novelty rule, the protected
leader, uncapped hop terms, the document boost. They stay recorded as
rejected.

### 4.3 The shape: one policy value

- One Rust owner, in `airk-core`: `GatherPolicy`. It holds every lever as a
  typed field with a compiled default and a compiled hard limit. The
  existing `GatheringRules` switches become fields of it.
- The kernel reads the policy once per request and passes it down. No step
  reads a constant directly.
- The first change is mechanical: move constants into the default policy
  and prove replies are byte-identical on the retained fixtures. Behavior
  changes come after, each behind a lever that defaults to today's
  behavior.
- Every reply receipt records the digest of the resolved policy, so a
  result can always be tied to the settings that produced it.

## 5. Topical index: replace the lexical index, or add to it

### 5.1 What the two hold

| | Lexical index (`airk-index/1`) | Topical map (prototype) |
| --- | --- | --- |
| Unit | Chunk of extracted text | File |
| Stored | Chunk terms (FTS5), selectors (fact name, kind, call edges), extraction payloads, vectors | Per file: role, defined names with lines, path words. Two tables: word to names, word to files |
| Source text | Stored payload | Not stored; read live |
| Finds | Chunks holding all query terms, BM25 order; definitions and call sites by name | Names by feature word; files by name, role and path |
| Size | Proportional to content | A few percent of content |
| Freshness | As of the last publication | The map as of its build; text always live |

### 5.2 Work to replace lexical with topical

1. Build the map in the scan: role classification, definition lines, word
   tables. Most inputs exist already (selectors, file records, language).
2. A live search engine in Rust: parallel exact and case-insensitive scans
   of the root's text files, limited to the index's file inventory so that
   exclusions and denied paths hold.
3. Re-implement `search_passages`, `find_identifier_occurrences` and the
   Gather lanes on live scans. `find_definition`, `outline_file` and
   `list_indexed_files` move to the map.
4. A new persisted format and a rebuild of every index. This needs a
   recorded contract decision.
5. Remove FTS5 chunks, or keep them only for extracted documents.

### 5.3 Is replacement worth it

No. Four reasons.

1. **The measured gain did not come from storage.** The kernel's Gather
   reply named 32 of 113 notes at their lines; the prototype named 74. But
   the index's own exact lookups find 90 of 97 truth items. The difference
   is how the request was turned into lookups, which is section 4.2 item 4
   and needs no new index.
2. **Live scanning does not cover what the product indexes.** PDFs, Office
   files, notebooks and OCR text cannot be searched live. Sources that are
   not checked out or are slow to reach cannot either.
3. **Cost grows with repository size.** A live scan reads every file for
   every term. That is acceptable at the evaluation repositories' size and
   wrong for a large monorepo, where the index is the point.
4. **Concept search needs content terms.** `search_passages` on a question
   with no identifier in it has nothing to look up in a map of names.

### 5.4 What is worth keeping

- **The map as a derived view.** Word to names, word to files, roles and
  path words, built from records the index already holds. First version: in
  memory when a reader opens, with no format change. Persist it only if the
  build time is a problem, and then by a contract decision.
- **Roles as a first-class attribute.** Source, test, configuration, build,
  document, guidance. They drive weights, standing needs and the runbook's
  matching (section 6).
- **Live reads as a lane, read-only.** Three uses, each a lever:
  1. *Delivery from live bytes.* The index gives the location. The passage
     text is read from the file. If the file's hash differs from the
     indexed revision, re-locate by the enclosing definition's name, or
     fall back to the stored payload and say so in the citation.
  2. *Exact census.* A bounded live scan for the request's rare terms, to
     count occurrences the chunking may have split. Bounded by bytes
     scanned and by the request deadline.
  3. *Freshness.* A file changed since publication is read live for the
     ranges being returned, instead of being reported as differing.
- **Rules that must hold.** Reads only, never writes. Only paths in the
  index's inventory for the configured scope. Root and collection isolation
  as today. Citations keep the indexed revision and add the live
  observation. If the source cannot be read, the reply uses the index and
  reports it. This is consistent with the standing rule that sources are
  read-only to indexing and retrieval.

## 6. Runbooks: changing behavior without rebuilding

### 6.1 What a runbook is

A JSON file that resolves to one `GatherPolicy` and one tool-surface
description for a request. The compiled program holds a fixed vocabulary of
steps and limits. The runbook chooses, orders and tunes them. It is data,
not code.

```json
{
  "runbook": "airk.runbook/1",
  "name": "egret-a",
  "layers": [
    { "when": {}, "set": { "reply.files": 6, "reply.passage_bytes": 14000 } },
    { "when": { "scope.primary_language": "csharp", "scope.has_role": "test" },
      "set": { "rank.role.test": 1.0, "gather.standing": ["project_file", "di_registration"] } },
    { "when": { "request.named_symbols": { "max": 2 }, "request.wide_words": false },
      "set": { "decline.enabled": true } },
    { "when": { "request.deliverable": "document" },
      "set": { "rank.role.document": 1.0 } }
  ],
  "pipeline": ["terms", "expand_names", "search_exact", "search_lexical",
               "hop", "rank", "arbiter_files", "ranges", "expand", "pack"],
  "tools": {
    "gather_context": { "description": "…", "use_line": "assurance" },
    "search_passages": { "default_limit": 8, "hit_bytes": 768 }
  }
}
```

### 6.2 Stacks

"Stack" works in two senses and both are useful.

- **A stack of layers.** Layers apply in order; later ones win. A typical
  resolution is: built-in defaults, then the base runbook, then a layer for
  the technology stack, then a layer for the request class, then an
  experiment layer. `airkctl runbook explain` prints which layer set each
  final value.
- **The technology stack of the scope.** Layers match on attributes the
  index can compute once per publication:

  | Attribute | Source |
  | --- | --- |
  | Primary language and language shares | File records |
  | Role mix (share of tests, documents, configuration) | Topical roles |
  | Frameworks and build systems (.NET solution, Cargo workspace, Vue, pytest) | Project and manifest files already parsed by ingest adapters |
  | Size class (files, bytes) | Index meta |
  | Several clients of one API, generated code present | Path and role patterns |

  and on attributes of the request: deliverable, named symbols and how
  widely they are defined, wide words, a named language, a named path,
  number of needs, the caller's budget.

  So a C# and Vue desktop application can get dependency-injection
  registrations and message routers as standing needs, and a repository with
  five language clients can get the named-language rule, without either
  rule touching the other.

### 6.3 The step vocabulary

Each step is compiled Rust with typed parameters. A runbook can omit a
step, order the retrieval steps and set parameters within hard limits.

| Step | Parameters (examples) |
| --- | --- |
| `terms` | sources used, stop list, minimum length, quoted and dotted handling |
| `expand_names` | names added, words required, rarity floor |
| `search_exact` | selector kinds, hits a term, too-common share |
| `search_lexical` | lanes (all, source only, configuration only), limit, hit bytes |
| `search_vector` | on or off, limit, share of budget |
| `search_live` | bytes scanned, deadline share, roles included |
| `hop` | files followed, terms, kinds (enclosing definition, referred name, wiring key), weight |
| `structure` | callers, callees, users, bases, margins |
| `rank` | weights by term source, role, definition, language, path |
| `arbiter_files` | pool size, card form, query form, token limit |
| `ranges` | ranges a file, width, merge gap, first turn |
| `expand` | adjacent lines, protect originals |
| `pack` | files, passage bytes, need ordering, reply cap |
| `decline` | thresholds, wide-word list, refusal text |

### 6.4 The other six tools

The same file carries a section for each tool:

- description and field documentation served by `tools/list` (so a
  description experiment is an edit, not a build);
- defaults and caps: hits returned, hit bytes, context lines, page size;
- reply form: terse or full fields, whether a hit carries its enclosing
  definition, whether `outline_file` includes line ranges;
- cross-tool hints: whether a `find_definition` reply lists the top call
  sites, saving a second call;
- whether the tool is offered at all, which makes surface size (lever 1)
  testable down to one or two tools.

### 6.5 More variables a runbook could control

- A prefix budget: a cap on the bytes of `tools/list` plus server guidance,
  with the runbook choosing what to cut first. This targets the fixed
  charge directly.
- Reply shaping by caller budget: different packing below 8 KB, 14 KB and
  24 KB.
- Second-call behavior: what a repeat `gather_context` in the same session
  returns (only new passages, or a wider pool).
- Per-need treatment: standing needs by deliverable and stack, weak-need
  handling, per-need byte shares.
- Citation density: full provenance, or path and lines only.
- Passage form: numbered lines or plain; enclosing definition header or
  not.
- Decline alternatives: refuse, or answer with a three-line pointer.
- Freshness policy: live delivery always, never, or only when hashes
  differ.
- Deadlines by step, so a slow step is cut rather than the whole call.

### 6.6 How far toward a scripting language

Start declarative: layers, a step list and typed parameters. This covers
every lever in section 2 and is checkable before it runs.

If conditions outgrow simple matching, two steps up are possible, each a
user decision because each adds a dependency:

1. A small expression form in `when` (`and`, `or`, comparisons, set
   membership), written as JSON and evaluated by AIRK's own code. No new
   dependency.
2. An embedded scripting engine for custom scoring. Powerful, but it makes
   results harder to reproduce and review. Not recommended until the
   declarative form has been outgrown by evidence.

### 6.7 Guard rails

- A runbook can never widen scope, read outside the index's inventory,
  exceed a compiled hard limit, skip an exclusion or change an identity or
  digest input. Those are not in the vocabulary.
- Unknown keys or out-of-range values reject the whole runbook. The request
  then runs on built-in defaults and the reply says so.
- Wire shapes stay under contract. A reply-form lever may only choose among
  fields the reply schema already allows. A new field is a contract
  change, not a runbook edit.
- The runbook is read from the service's own configuration folder, owned by
  the same user as the service. The release build ships one built-in
  runbook; loading another is an explicit setting.
- The resolved policy digest and the runbook name go into every receipt.

### 6.8 The fast loop

The point is to iterate inside the compiled program on real indexes:

- `airkctl gather replay --runbook <file> --calls <calls.json> --scope <name>`
  runs recorded calls against a real index and scores placement against
  task notes. No agent, no cost.
- `--trace` reports, for each step, how many candidates entered and left
  and where each reference item was lost. This is the stage trace Codex
  built in Python, as a product diagnostic.
- `airkctl runbook check | explain | diff` validates a file, shows the
  resolved policy for a scope and request, and compares two runbooks.
- `airkctl tools surface --runbook <file>` prints the bytes and estimated
  tokens of `tools/list` plus guidance: the fixed charge, measured without
  an agent.
- The service picks up a changed runbook on the next request. No restart.

## 7. Implementation plan

Each phase is small, ends in a commit, and names its check. Phases 1 to 3
change no behavior.

| Phase | Work | Check |
| --- | --- | --- |
| 0 | Decisions in section 8. Record them in the kernel CONTRACT before code. | Recorded. |
| 1 | `GatherPolicy` in `airk-core`. Move the loop's constants and `GatheringRules` into its defaults. Mechanical only. | Retained fixtures reply byte-identically. Clippy and the loop tests pass. |
| 2 | Runbook loader: parse, validate, layer resolution, digest in receipts, `airkctl runbook check/explain/diff`. Built-in runbook equals the defaults. | Unit tests with literal expected policies. A bad runbook falls back and reports. |
| 3 | `airkctl gather replay` with `--trace`, and `airkctl tools surface`. Port the 20 recorded calls and notes as private inputs. | Replay of the default runbook is compared with the kernel's recorded placement (32 of 113) on the frozen indexes, and any difference explained. |
| 4 | Scope attributes: roles, language shares, size class, frameworks, computed per publication in memory. The derived topical tables. | Attributes for Munarium and Bookbuilder match a hand-written expectation. |
| 5 | Port steps behind levers, default off, one commit each: `terms` and `expand_names`; exact census; rank weights and the language rule; focused packing with first turn; spare expansion; decline. | For each: default replay unchanged; with the lever on, free replay compared with the Python figure in section 2 and the difference explained. |
| 6 | Live-read lane: delivery from live bytes, bounded census, hash check and fallback. | Edit a file after publication: the passage shows the new bytes and the citation says so. Denied paths are never opened. |
| 7 | Tool-surface section of the runbook for all seven tools. `tools/list` served from the resolved runbook. | Surface bytes reported. Catalog fixtures regenerate from the built-in runbook unchanged. |
| 8 | `arbiter_files` step on the native inference lane, when a native 4B Arbiter is qualified. | Model identity bound in the receipt. Free replay against the Python Qwen figures (64 of 168 in the first six). |
| 9 | Stack layers for the two evaluation repositories, then a third unseen repository. | Free replay per stack. No rule set from a task's reference notes. |
| 10 | With the user's word: one paid series (the next name is E, for example Egret) on unseen tasks. Report the prefix charge, Gather use, turns, cost at one price and final correctness separately. | The user reviews before any default changes. |

Order of value if time is short: phases 1 to 3 and 7 first. They give a
free loop on the real product and a direct measure of the fixed charge,
which is the largest measured cost.

## 8. Decisions needed from the user

1. Approve `GatherPolicy` and the runbook as described, including that a
   release build may load a non-built-in runbook only by explicit setting.
2. Keep the lexical index and add the topical map as a derived in-memory
   view (recommended), or commission the replacement in section 5.2.
3. Allow read-only live reads of indexed source files at request time, with
   the rules in section 5.4.
4. Whether tool descriptions and field documentation may come from the
   runbook. They are part of the catalog fixtures today.
5. Whether a reply-form lever may omit optional fields of the brief reply,
   or whether each form needs its own schema tag.
6. Whether to reduce the prefix: fewer tools offered by default, shorter
   descriptions, or guidance moved out of the skill.
7. The measure for the next paid series: report the session-start charge
   separately, and decide whether a cold prefix in every session is the
   right model of real use, where the prefix is written once an hour and
   read cheaply after.

## 9. Limits of this analysis

- The E2E comparison is four pairs, one session each. The arithmetic on the
  prefix charge is exact; its cause is inferred from token categories.
- The lever effects in section 2 come from two repositories, twenty
  development tasks and one acting model. Many were measured on one task.
- The Rust survey read contracts, module lists and constants. It did not
  trace every call path. Phase 1 will find levers this inventory missed.
- No code was changed and nothing was run to produce this document.
