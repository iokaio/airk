# AIRK 1.9: the final three days (9–11 December 2026)

This is a dated record of the Workbench v2 campaign from 9 to 11 December 2026. It describes the tree and decisions of those days, and is not current guidance. The detailed per-step evidence, commands and receipts are in the [Workbench ledger](../../../campaigns/workbench-v2/ledger.md), the [decision records](../../../campaigns/workbench-v2/decisions.md) (90–96) and the [UI fix inventory](../../../campaigns/workbench-v2/ui-fix-inventory.md).

## Summary

On 9 December, 1.9 looked close to release: the Windows candidates 1.8.227–1.8.229 were built, a `release/1.9.0` branch was prepared and PR #84 was open. Over the next two days the work changed shape three times:

1. **ONNX Runtime was removed.** On 10 December the owner replaced it with candle, keeping FP16 weights on disk and widening them to FP32 when they load. The local search scorer was rebounded to re-rank the top ten results, within 6 or 12 seconds per search.
2. **The UI was rebuilt.** Installing 1.8.230 on the owner's machine showed that Management and Help dumped raw native results and JSON on users. The owner ordered a full design review, approved mock-ups before any implementation, and then had the redesign built surface by surface.
3. **Every control was proven to work.** The owner required each control on every surface to be traced to its code, exercised against a real private AIRK service, and covered by an automated test.

By the end of 11 December:

- **Approval and merge.** Every surface was implemented, design-reviewed, owner-approved, Copilot-reviewed and merged into the integration branch `onnx/integrate`.
- **Final audit.** It found all 604 original raw-data and unfinished-UI findings either corrected (564) or outside any route users can reach (40).
- **What remained before an installer.** The local validation, a single CI run, and the owner's manual checks on a new 1.8.x installer.

## 9 December: release preparation and storage hardening

- **Registry durability (decision 91).** The owner chose write-ahead logging for the index registry before release. Two Windows test cycles covered writer timing, interrupted commit and checkpoint writes, damaged or orphaned WAL files (`registry_wal_recovery_required`), Backup-API export and import, and setup, uninstall and purge handling of the registry file set.
- **Worker and registry contention.** A worker-start circuit was added after registry contention, with Admin status kept consistent while fixtures retired.
- **Release preparation.**
  - A `release/1.9.0` branch moved versions and locks from 1.8.219 to 1.9.0 and recorded decisions 86 and 88–91.
  - PR #84 CI was restored: Contracts and VS Code jobs, Windows and Intel Contracts failures, and the dependency audit.
  - The owner asked for one signed squashed commit from `feat/workbench2`'s tree, in a new PR replacing #84.
- **CPU-only scoring.** Indexing and scoring were made CPU-only on all platforms, with INT8 gte for reranking and screen context and MiniLM unchanged. The GPU and alternate-producer paths and their tools were removed, each with a recorded reason. A static ONNX Runtime container failure in PR #84 was traced and its inputs verified.
- **Editor consolidation.** The owner's decisions retired persisted form autosave and the secondary notebook's clone, rename and retry-save. VS Code was consolidated to a single Activity Bar launcher for the Workbench editor, with Management and Help as their own panels.

## 10 December: ONNX Runtime out, 1.8.230 installed, and the UI found wanting

### Process reset

The owner stopped intermediate CI pushes: CI runs once, after the code is complete and the local suites pass. The owner also asked for a more methodical working relationship, with clear knowledge of what each agent is doing and what the coordinator understands is needed. Combined multi-index reads lost their performance target: members are verified independently, and slow is acceptable (decision 95).

### Candle replaces ONNX Runtime (decisions 92–94)

The owner asked what ONNX Runtime still provided once its accelerators were off, then chose a pure-Rust engine.

- **Engine.** Candle 0.11.1, engine ID `candle-cpu`.
- **Models.** MiniLM and gte are stored as FP16 safetensors and widened to FP32 at load. The FP16 hashes are pinned: MiniLM 45,441,912 bytes, gte 299,225,378 bytes.
- **Reindex required on upgrade (`vector_engine_reindex_required`).** There is no automatic re-embedding.
- **Model build.** CI fetches the publisher's FP32 files from Hugging Face and converts them; the GitHub model-input asset was retired.
- **Receipts and threading.** Build and runtime receipts moved to new schema versions. The service sets its own CPU thread counts from its budget.
- **Delivery.** Astra agents did the work in four packages, each reviewed independently. Antigravity verified that no ONNX remained.

### Scorer budget (decision 96)

The scorer re-ranks the top ten results, with a total budget per search of 6 seconds when every pair is at most 256 tokens and 12 seconds otherwise. The scoring wire count was updated in place, since there is no installed base to keep compatible with.

### 1.8.230 on the owner's machine

1.8.230 was built and copied, hash-verified, to `D:\airkinstallers`. An in-place upgrade from 1.8.229 was refused because the earlier ONNX build's model runtime was unbound. The owner ruled that the ONNX builds had no real users and chose a fresh install. The old leftovers were moved to a backup.

### The UI problem

Screenshots of the installed product showed:

- a white strip above the UI, and no view naming itself;
- "(v2)" in labels;
- a Help page that asked for topic IDs;
- Management and Help screens that dumped "Complete native results" and raw JSON.

The owner's response set the rules for the rest of the campaign:

- **Title bar.** The title bar holds the logo and the view name ("AIRK Workbench", "AIRK Management", "AIRK Help") on the left and the appearance switch on the right. "(v2)" is gone everywhere, and Help is called "Help".
- **No raw data.** Nothing raw reaches users. Native data appears only behind a collapsed "Technical details", and never on Help.
- **Mock-ups first.** An Astra design lead reviews all web and VS Code UI and produces sample images, plus an inventory of every screen that shows raw data (604 rows). The owner approves the images before implementation.
- **IDE density.** The UI looks like a developer tool, not a website: 13–14 px text, compact rows, panels and toolbars, minimal whitespace.
- **Light/Dark.** A single Light/Dark switch replaces the "AIRK style / VS Code native" choice. Dark is the default.
- **No installer build** until the owner says the UI list is done.

### Implementation plan

The owner approved the proposal and an implementation plan:

- one Sol agent per surface, each paired with the Astra design lead;
- independent Copilot code reviews;
- a midpoint report with dark and light screenshots.

The surfaces were the shared foundation, Help, Workbench, browser Admin, VS Code Management, and the VS Code result panels and console.

## 11 December: build, prove and audit

### Midpoint corrections

At the midpoint the owner found screens with no navigation and no way back, and Light and Dark as two buttons. New rules followed:

- every state keeps its navigation and a way back;
- appearance is one slider switch;
- review evidence is full pages only;
- **the owner approves every screen personally.** Design-lead approval alone is not enough.

### Owner approvals

Owner approvals were given from numbered galleries:

- Help: 43 screens;
- Workbench: 46;
- browser Admin: 106, then 107;
- the VS Code panels and console: 47;
- Management: 128 entries;
- the significant layout changes: 70 entries.

Technical fixes to approved screens no longer went back to the owner after the owner left for the day. Only significant layout changes were collected for later review, and they didn't block the work.

### Every control proven

Each surface's agent built a control table, with one row per control: its handler, a run against a real private AIRK service, and the test that covers it.

- **Real defects found.** The checks found many defects that screenshots alone had hidden, including:
  - Send and Stop staying enabled when they shouldn't;
  - the Review hand-off landing on Search;
  - folder logs that could never be enabled;
  - requests carrying fields the service refuses;
  - a Conflicts view that claimed a disagreement nobody recorded;
  - change results that contradicted newer receipts;
  - a Resume control offered where the service refuses it.
- **"Count-only" screens.** A new defect class was swept on every surface: screens that showed a count instead of the items.
- **The manual checklist.** Controls that a private fixture couldn't produce (real agent CLIs, transient states, Windows service registration and similar) went into a 71-item checklist for the owner to run on the next installer: [ui-manual-verification-1.9.md](../../../campaigns/workbench-v2/ui-manual-verification-1.9.md).

### Unreachable pages

The control check showed that 60 browser Admin "Management bridge" screens (rows 22–80 and 86) have no route in the product: users reach the equivalent Workbench pages instead. The owner kept the hand-off for 1.9. Removing the bridge pages is proposed for after 1.9 in [docs/roadmap/cleanup.md](../../../roadmap/cleanup.md).

### Safety near-misses

- **Agent configuration.** A Management test of Agents → Connect could have written Copilot hooks into the owner's real user configuration. A read-only check confirmed nothing had changed. From then on, every test that touches agents redirects all agent configuration homes into private scratch folders, and fails closed if any home resolves outside them.
- **Scratch folders.** Private test fixtures were refused in the Windows Temp folder, which grants write access to other accounts. They moved to scratch folders that only the owner, SYSTEM and Administrators can write.
- **Screenshots.** The screenshots destined for the repository were scanned with text recognition. Real local paths, including the account name, were found in a handful of native-dialog captures, and those were sent back for recapture with fictional paths.

### Integration and final audit

- **Merge order.** The surfaces merged in this order: the foundation, Help, Workbench, browser Admin, the VS Code panels and console, then Management. Copilot approved each before its merge.
- **Merge conflicts.** Resolution kept both sides of every ledger conflict, checked by diffing against each parent.
- **Sealed assets.** The sealed Admin assets were regenerated once, after all surfaces landed.
- **Final source audit.** At `a1ac311d0` it found 564 corrected and 40 outside any released route, with 0 partially addressed and 0 still present. Three additional findings (Briefs, Conflicts, and a console screen label) were also corrected: [ui-redesign-final-audit.md](../../../campaigns/workbench-v2/ui-redesign-final-audit.md).

### Full validation

The full local Windows validation found:

- **One packaging break.** A module was missing from the VSIX list.
- **Three regressions caused by the UI work.** The Help rewrite removed tool names that two contract tests require, and the console parity driver waited on old wording.

All four were fixed. The run also exposed two other facts:

- **Eleven failures predate the UI work.** They are the records database, recorder binding, Windows storage relocation and the skill roster, each failing identically on the pre-UI commit. The owner chose to ship them as known risks, recorded in [docs/roadmap/ui-known-issues.md](../../../roadmap/ui-known-issues.md).
- **The last hosted CI was already failing before the UI work began.** Its fixes sat on the unmerged branch `fix/ci-elevated-owner`, which also held the default service memory budget the scorer needs. That branch was reviewed, corrected and merged.

The owner also dropped a new Windows-only PDF test step from CI, because the full local suite already covers it.

## What went well

- **The owner's rules.** Mock-ups before implementation, no raw data, and approval of every screen turned a vague "the UI is bad" into an inventory with 604 rows and a clean final audit.
- **Pairing.** Each Sol implementer working with one Astra design lead kept the six surfaces visually consistent, while still letting them move in parallel.
- **Real-service control checks** found functional bugs that screenshot review and mocked tests had missed.
- **Independent reviews** found real issues on every surface. Examples: loosened tests, dropped coverage information, packaging gaps, a CI step that couldn't run, and an identifier that agents depend on silently changing.

## What went poorly

- **Raw output reached users.** It took the owner's own installation to show it, which cost a day of rework.
- **Too many approvals before testing.** Screenshots of isolated components, and screens that users cannot reach, were shown to the owner as if they were product screens.
- **Integration came late.** Cross-surface dependencies led to many disposable "capture joins" before integration, and to several merge conflicts in shared files.
- **CI state wasn't tracked.** An unmerged branch held CI and scorer fixes, and the last hosted CI was red, which wasn't noticed until final validation.
- **Test harness noise.** Many hours of visible-window runs were spent on driver faults (timing waits, stdio framing, command palette focus, extension identity) rather than product defects.

## State at the end of 11 December

- **Integration branch.** `onnx/integrate` contains everything above. It had not yet been fast-forwarded to `feat/workbench2` or pushed.
- **Remaining sequence:**
  1. Pre-CI validation of the merged code, then one CI run.
  2. Build 1.8.231 and install it on the owner's machine, pausing before the munarium reindex.
  3. The installed integrated suite and fresh screenshots.
  4. The owner's 71-item manual checklist.
  5. Release 1.9 as one squashed signed commit to `main`, a new PR replacing #84, CI, and publication.
- **The approved screens archive.** The screens, with images and browsable HTML, were being prepared for `docs/design/screens/`, pending the privacy recaptures.
