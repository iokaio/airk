# Plan: AIRK documentation that reviewers, agents and casual readers can trust

Branch `docs/reorg-docs`, commit `67a6b96fa` (AIRK 1.10.2). Planned by Claude Fable; reviewed by GPT Sol. Every file's fate is in [dispositions.tsv](dispositions.tsv).

## What readers get

- **A casual reader** learns from the README what AIRK does, who it is for, how to install it and where the manual is.
- **A user** following the downloads site's link finds the 1.10 instructions first. Today that page has 959 lines, about 90 current.
- **An AI agent** gets one map with current owners, and every dated page or section says which versions it describes.
- **A reviewer** gets a route from each claim to its evidence, limits and open issues.
- **Anyone following a procedure** gets one that matches 1.10. Seven do not today.

Package A corrects pages where they stand and moves no file: 35 pages revised, 69 labelled, 3,185 files untouched. Package B is structural, and you decide it after A's results.

## Owner decisions, 24 December 2026

| Decision | Answer |
| --- | --- |
| Package A | Approved, with one change: documents that do not apply to 1.10.x move to `docs/archives/`. |
| Edits to `SECURITY.md` and `CONTRIBUTING.md` | Approved, including the changed instruction at CONTRIBUTING line 20. |
| Known-issues page | Approved. Whoever writes a release note updates it. |
| Checks on an installed AIRK or with agent turns | Declined. This work is documentation only; those checks are reported as not run. |
| Package B | Replaced by the archive rule below. The moves do not wait for reader tests. |

### Archive rule

These rules replace "Package B, decided later" and every statement below that no file moves.

1. A document moves to `docs/archives/<its path under docs/>` when nothing in it applies to 1.10.x. If a dated page holds a few statements that still apply, put them on the current page that owns the subject, checked against code or a contract, and then move the dated page.
2. A dated page stays, with a notice, when code, a test, a tool, a crate contract, packaging or a published link reads its path, or when 1.10 readers still need most of it.
3. The earlier text of `service-installation.md`, `mcp.md` and `agent-integration.md` moves to pages at the matching path in `docs/archives/`. The other mixed pages keep labelled sections.
4. `docs/roadmap/1.9.1/` and `docs/design/proposal/` move. `docs/history/`, `docs/split/`, `docs/research/`, `docs/indexing/`, `docs/campaigns/`, release notes and published image folders stay: code, fixtures, tools, live decisions or published links use those paths. The hub states their status.
5. `docs/archives/` holds documentation for earlier versions. `docs/history/` holds the record of how the project was built. `docs/archives/README.md` says so and lists what the folder holds.

## Package A

### What is wrong, and what the reader gets

| Pages | Wrong now | After |
| --- | --- | --- |
| README | Description buried; the 1.9 upgrade case implicit (line 34); three links present dated pages as current | Entry page; the 1.9 case first |
| `docs/README.md` | Says a path tells whether a page is current (line 5), which is false | Compact map with real status; reviewer section |
| `llms.txt`, six `docs/ai` pages | Send agents to 1.9 decisions and known issues | One agent map; current owners |
| `docs/HISTORY.md`, release index, SUPPORT, roadmap index | Stop at 1.9; "early scaffold"; a removed crate | Current through 1.10.2 |
| `agent-integration.md` | The client test calls `index_status`, which no client is offered (line 236) | A test through the six real tools |
| `docs/testing/guide.md` | A volunteer turns off other shared folders (365-367); only one is restored (522) | Leaves other sharing alone by default; records and restores sharing and client settings; safe to skip |
| `read-interface-parity.md` | The validation rules point at ten test selectors; six have no test | Each mapped to its live test or marked missing |
| `integrated-suite.md` | Contradicts itself on case 4.9 and the number of images; says 1.10 has no Usage page | Matches the suite and product: 4.9 runs, three images, Usage exists |
| `ci-and-builds.md`, `macos-build.md`, `native-signing.md` | Model checks and a `--model` flag that 1.10 lacks | Model-free recipes |
| `versioning.md`, `user-scenarios.md`, `cli-developer-guide.md` | A removed command; finished or dead references | Current commands and owners |
| Architecture guide, `operations.md`, `formats.md`, `service-freshness.md`, six others | PDF and DiskANN as present; container use without the 1.10 limit; stale lines | Checked against code; figures stay |
| `service-installation.md`, `mcp.md`, `agent-integration.md` | A short current opening on a long earlier body | Current text first; earlier text under one dated heading; every heading kept |
| 23 other mixed pages | Earlier sections look current | Dated sections labelled; current statements kept |
| 46 dated pages in current folders | Most give no version or current owner on the first screen | A first-line notice with both; accurate labels stay |

Many of the 46 describe mechanisms that survive in 1.10, so a notice says "dated record; check the owning contract", never "obsolete".

### Your text

- **`SECURITY.md` line 9** describes a PDF parser. The code refuses PDF (`crates/airk-ingest/src/documents.rs:154`).
- **`SECURITY.md` line 11** cites a 1.2 command recipe as the present statement on reclamation. Point it at the current purge route.
- **`CONTRIBUTING.md` pointers:** lines 10 (a 1.9.0 ledger), 24 (an architecture page that calls itself historical), 71 (status of 12 November), 116 (container check without the 1.10 limit), 137 (1.8 records), 167 (a 1.9 checklist as the example). Lines 10, 71 and 137 already say they are dated; only their place or pointer changes. Line 116 keeps its source-test step and line 167 keeps the manual check. Anchors, rules and the matrix stay.
- **`CONTRIBUTING.md` line 20** still tells people to reset the data of 1.8.213 or earlier. Your decision of 22 December ended that reset: Setup leaves those files in place and uses new storage (`crates/airk-service/src/setup_role/CONTRACT.md:50-65`). Replace the instruction and its two 1.9 links.
- `AGENTS.md` and the current assignment file are not edited.

### Order of work

1. Write what the checks compare against: answer keys, pinned addresses, links into files to be edited. Put the inventory and coverage scripts in `scripts/dev/docs-reorg/`, with a README entry.
2. Correct the wrong procedures, each against code or its contract.
3. Rewrite the entry pages, reviewer section and known-issues list.
4. Put current text first on the three most-visited pages.
5. Label the 69 pages.
6. Run the reader tests and record results.

## Package B, decided later

**Trigger.** In test A-08, readers and agents start from a retrieved passage or deep link inside a labelled page. A wrong answer about 1.10, or a retired step followed, means labels failed there.

**Whole pages.** Nothing moves before that evidence.

- *Planner:* then move the 17 pages whose subject 1.10 removed (models, vectors, change history, the 1.3 runtime) to `docs/history/`. A path travels with every search hit; a notice does not.
- *Reviewer:* then trial two pages, `recommendations.md` and `embedding-cache-packs.md`, and widen on evidence. Moves edit links inside dated records, and two current pages still link one of the 17.

**The three most-visited pages.**

- *Planner:* extract their earlier text to history pages without a further test. Ninety current lines in 959 is the evidence, and old section links keep working.
- *Reviewer:* test the reordered pages first; extract only where the test warrants it.

**You will be shown** the A-08 result for each page, the link edits each move would make by file and line, and a dry run proving the move tool leaves crate files, fixtures and protected records alone.

## Outlines

**README.md.** What AIRK is, in two sentences. Who it is for; what it does not do. Status and platforms. Install, the 1.9 case first. Use: manual, CLI reference, MCP tools. Evaluate: reviewer route, known issues, test guide. Contribute. Agents.

**docs/README.md.** One route each for users, testers, contributors and agents. For reviewers: claims and limits, what was checked for 1.10.2 and what was not, known issues, boundaries, security, decisions; a sentence and a link each. The map by family. Dated pages that stay in current folders.

**docs/ai/README.md.** Version and status rule. The six tools and `airk_help`. Routes to current owners. For a contributing agent: `AGENTS.md`, the assignment, the component map, the matrix row. Decisions 176 to 193 govern 1.10.

**docs/releases/known-issues.md.** "As of 1.10.2". Each issue: affected versions, condition, workaround, disposition. Seeded from the 1.10 notes, which stay unchanged.

## Acceptance checks

For A-01 to A-03: two readers each who did not write the pages; an answer key written beforehand from code, contracts and receipts; first page, route, answers and wrong turns recorded. Route length is never scored.

| ID | Check |
| --- | --- |
| A-01 | From the GitHub root and the downloads site's Docs link, a casual reader explains what AIRK does and does not do, follows the example to a cited result, and picks the package for a stated computer and for one running 1.9. |
| A-02 | From `llms.txt`, an agent names the six tools, the older catalog's status, an owning contract, the open issues and one governing decision. From `AGENTS.md`, it reaches identity, assignment, component map and matrix row. |
| A-03 | From the GitHub root, a reviewer finds a boundary and where it is enforced, a decision with its reason, a known limitation, and one exact 1.10.2 check with what it did not cover. |
| A-04 | Retired-term matches guide review. Fail on an obsolete instruction presented as current. |
| A-05 | Every link in an edited file is compared edge by edge, before and after, with rendered fragments. Counts are diagnostic. |
| A-06 | Old entry addresses and fragments, including those in dated records and published listings, still land on the same evidence. Already-broken addresses are listed apart. |
| A-07 | The hub covers entrances, current owners and history families. Readers decide the result; row counts do not. |
| A-08 | Deep links and retrieved passages are tested. Each states its version or leads directly to the right current action. |
| A-09 | Passages moved verbatim match by hash. Each retained guarantee in a rewrite is checked against its owner. |
| A-10 | Fixtures, study records and receipts stay byte-identical. Link edits come from a list approved beforehand. |
| A-11 | Each claim introduced or changed is checked against source by someone who did not write it. |
| A-12 | Repository and whitespace checks pass, with the matrix rows the change selects. Zero selected is a failure. |
| A-13 | Sharing and client settings match before and after the volunteer steps. A permitted read cites the known fixture; a withheld read returns no evidence. The suite page names case 4.9, Usage and three images. Installed parts need decision 4, or are reported "not run". |
| A-14 | `coverage_check.py` passes and every changed path has review evidence. Now: 3,287 inventory rows covered once each, plus `LICENSE` and `NOTICE`; 0 problems. |

**Unproven without installed or agent runs:** that the corrected volunteer steps restore sharing on a real installation, that the client test works in each client, and that the suite page matches a real run. Package A proves wording against code and contracts at this commit, not runtime behaviour.

## Risks

- **A label misses a section that reads as current.** A-08 tests deep links; package B exists for this.
- **A corrected procedure is still wrong.** A second reader checks each against code (A-11); installed proof needs decision 4.
- **The pull request selects code checks.** CI treats only two folders and three root files as prose.

## Left out, with reasons

- **Deleting anything; moving the three Trim records.** The assignment cites the Trim plan's anchors. The hub indexes all three.
- **Retitling the decision log; moving `docs/design/usinggit.md`.** Neither was read in full.
- **Removing diagrams, a hub row for every folder, a general link checker, a CI gate.** The Word edition is built from the guide, and reader tests do the rest.
- **Help, the install guide, crate contracts, `LICENSE`, `NOTICE`, released notes, records, and six pages I only opened** (marked in the table). Unchanged.

## Defects found, not fixed here

- Help says AIRK watches every folder you add, although `--watch off` exists (`docs/cli-reference.md:1649`).
- Six parity selectors have no test; coverage may be missing.
- Seven live mechanisms, such as `query_concurrency`, have no contract text.
- `scripts/import-scip.ps1` drives commands the 1.10 CLI lacks.
- The docs-reorg tool's map is stale, and its README asks for a `CLAUDE.md`.
- 40 paths linked by older Marketplace listings went missing on 12 December. The release procedure omits what a re-run does after a version is published; only the assignment file says it.
- Eight 1.9.0 known issues may still hold. Each needs a check and your approval before it is listed as open.

## Undo

Package A is ordinary edits, one commit per step; reverting restores every page. No path changes, so published page addresses keep working. Reordering can shift a link into a repeated heading, as in `agent-integration.md` lines 22 and 92; A-06 checks each one.

## Authority

This plan authorizes nothing. Execution, push, pull request and merge each need your approval.

## Execution result, 24 December 2026

- **Done.** The archive moves, the entry pages, the current procedures and the known-issues page are committed on `docs/reorg-docs`. The older part of `docs/cli.md` also moved, to `docs/archives/cli.md`.
- **Agents.** Claude Code Opus 5.6 coordinated, checked the results and wrote the last corrections. Claude Fable 5.2 and GPT-6.2 Sol were the writer and reviewer pair.
- **Review.** Fable and Sol wrote separate files and reviewed each other's. Together they reported 34 findings: 33 are fixed, and the owner declined the other. Each writer then checked the other's main corrections, and Sol checked the coordinator's last ones.
- **Reader tests.** Eight fresh readers tested the pages and two more repeated the failed areas. The repeat routing test answered all five questions by following links. The repeat test of everyday questions passed seven of ten; the three failures were corrected afterwards and were not tested with another reader.
- **Checks.** The repository check, the archive, map, notice and disposition checks, the documentation script tests and the whitespace check passed. No build, Cargo test, installation, service or agent turn against AIRK was run, by the owner's choice of documentation only. The README example was checked against the parser and output code, not run.
- **Linux gate, owner's answer.** The owner declined to require WSL only and said that the full Linux gate could also run on plain Ubuntu. `CONTRIBUTING.md` now allows that, and the Docker option stays.
- **Project history.** The owner then asked for the history of the project, including the models, providers and method that built it. Sol gathered the evidence, Fable rewrote `docs/HISTORY.md` and Sol reviewed it against the records. The owner authorized the pull request and its merge to `main`.
