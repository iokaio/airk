# AIRK 1.10.6 plan

**Branch:** `feat/1.10.6-all-clients`, from `main` at `150b4be6b`. **Started:** 31 December 2026.

AIRK 1.10.6 adds **All clients** to Agent setup: one default search location, one review and one save for every coding agent that AIRK knows. It is phase 1 of a proposal that the owner accepted on 31 December. Phase 2, entries for a single project, is a [proposal on the roadmap](../../roadmap/agent-setup-projects.md) and is not built.

**Authority, owner, 31 December 2026.** Build phase 1 and document phase 2 in the roadmap. Test on Windows only; the extensive tests for every platform are waived. The change is in TypeScript. Set the version to 1.10.6 and walk the process through to the release.

## Status

Fable 5.2 wrote the change and ran the checks. Two agents that wrote none of the code read it: one the combined change, one the corrections that followed; see [Review](#review).

| Part | State |
| --- | --- |
| **All clients** in Agent setup, in Admin in the browser and in VS Code | Built. Browser tests, extension tests and one live journey with the real service pass on Windows |
| The open workspace folder as the first default search location in VS Code | Built. Extension tests pass |
| Phase 2, entries for one project | [Proposed](../../roadmap/agent-setup-projects.md), with the questions for the owner |

## What the page does

The view is [AllClients.tsx](../../../packages/admin/src/manage/AllClients.tsx). Admin in the browser and the VS Code extension show the same page, so both get it. It uses the operations that the page of one client already uses and adds none: `agents.status`, `agents.preview`, `agents.apply`, `agents.test`, `skills.list`, `skills.preview` and `skills.apply`. The service, its wire shapes, its digests and its stored formats are unchanged.

1. The page reads the settings files of the six clients and the two skills folders, and offers one default search location.
2. **Review changes** asks the service for the review of each ticked client, one after another, and then for the reviews of the skills folders that those clients read. Nothing is written.
3. The review lists each change with its before and after text. The person can clear any of them.
4. **Save** sends each remaining change once, in order, with the identity of its review, and reports each result.

| Promise | Enforced in | Counterexample | Preserved |
| --- | --- | --- | --- |
| Nothing is written before the review, and a save writes only what the review showed and the person left ticked | `prepare` asks only for reviews. `saveOne` sends `agents.apply` and `skills.apply` with the `request_id` of the shown review | Clearing **Update 1 skill** leaves that folder's update unsent | The page of one client is unchanged. Connecting one client still never adds a skill |
| Each change is sent once. After a lost answer the page looks and does not send again | `saveOne`, `entryNow` | An update that keeps the default, whose answer was lost and whose file was not written, is not reported as saved | A lost answer whose file was written is reported as saved |
| A refused file does not hold back the others | The loop in `ReviewAll` | `review_changed` for the second file: the third file and the skills are still saved | After the service stops answering, the remaining changes are not sent and are named "Not attempted" |
| A save goes on when the person opens another page | `ReviewAll` hands the save to Admin's list of followed changes (`openSent`, `leaveSent`) | Leaving after the first of three changes: the two others are still sent once, and Admin names the one that failed | A save that ends while the page is open shows its results there and leaves no notice |
| Two skills reviews for one folder can both be saved | Each review names its skills (`selection.kind = names`) | A review of every skill for install and one for update cancel each other with `review_changed` | A copy that somebody changed, or that AIRK did not install, is neither installed nor updated, and the review names it |
| The page learns the folders of the editor window only when it may | `workspace-folders` in [serviceExtension.ts](../../../packages/vscode/src/serviceExtension.ts) | An untrusted window, a virtual folder and a page other than Admin get no folder | The page compares the paths with the approved folders and sends them nowhere |
| One connection test runs at a time | `Tests`; the button waits for the read of the settings files and for a running test | A second press during a test is not possible | The page of one client keeps its own test |

## Decisions

- **Skills are part of the review, and on by default.** The owner asked for one action that makes "the necessary MCP add/update and skills add/update". The review lists the skills as changes of their own, and **Install or update the skills** leaves them out. The Help topic `skills` used to say that connecting an agent never adds a skill. It now says that connecting one agent never does, and that the review for all clients lists the skills.
- **Each skills review names its skills.** The service's review identity covers everything that the review shows ([plan.rs](../../../crates/airk-ipc/src/personal_skills/plan.rs)). A review of every skill would also show the skills that the other review writes, and the second save would be refused. The new test `reviews_of_other_names_in_one_folder_can_both_be_saved` records the behaviour that the page relies on. No Rust behaviour changed.
- **The look after a lost answer is a new review.** `agents.status` reports the default of an entry, which an update can keep. A new review of the same request says "No change" exactly when the file has the change, and it writes nothing. The [Admin contract](../../../crates/airk-https/src/admin_plane/CONTRACT.md) asks for a read of the current state and forbids a second save.
- **One new question from the page to the extension.** `workspace-folders` joins the `Ask` union in [protocol.ts](../../../packages/vscode/src/views/protocol.ts). It passes between a page and the extension host of the same build. It is not a shared native contract and nothing stores it, so no contract decision of the kind that [AGENTS.md](../../../AGENTS.md) requires was needed. The answer is at most 16 local folders of a trusted window.
- **The first default search location.** In order: the location that the person picked, the one that the page remembers while Admin is open, the approved folder that holds the open workspace folder (VS Code only), and the location that all connected clients share. Otherwise the person must choose.
- **The Help topic has one sentence about it.** A Help topic may hold 2,000 bytes, and `agents` had 119 to spare. The [setup guide](../../product/setup/agent-integration.md#set-up-every-client-at-once) has the description.
- **The skills folders come from the client catalog.** The page installs into the own folder of each client that reads no shared folder. Today those are the shared `~/.agents/skills`, which is Codex's own, and Claude Code's `~/.claude/skills`. The service names the clients that read each folder, so the other clients are reached through them. The page holds no list of client names, as the rule in `agentCatalogConsumers.test.mjs` requires.
- **Two source files joined the container inputs.** `AllClients.tsx` and `openFolder.ts` are listed in `Dockerfile`, `.dockerignore` and `scripts/container-inputs.json`, which name every Admin source.

## Validation on Windows

Everything ran on 31 December on Windows 11, as the owner's account, on `main` at `150b4be6b` with the changes of this release and version 1.10.6. The Clippy and Nextest rows ran before the last corrections to the page. Those corrections change the page, its tests and its bundle, and no Rust source. Every other row ran on the final tree. Cargo used the target `target/` with incremental compilation off. Logs are in the private folder `artifacts/1.10.6/`.

| Check | Command | Result |
| --- | --- | --- |
| Format | `cargo fmt --all --check` | Passed |
| Clippy | `cargo clippy --workspace --all-targets --no-default-features --features airk-cli/test-i4-fixture --locked --timings -- -D warnings` | Passed, 140 s. The Rust sources did not change afterwards |
| Rust tests for skills and Help | `cargo nextest run --profile ci --workspace --all-features --locked --timings --no-fail-fast -E 'test(personal_skills) \| package(airk-mcp)'` | 170 run, all passed, 52 s |
| Agent setup with the real service | The same, with `--run-ignored all -E 'test(=the_editor_agent_setup_runs_the_reviewed_owner_commands)'` | Passed, 294 s. It ran before the corrections of the second review, which change only the page. The journey does not use the page |
| All clients in a browser | `node --test packages/admin/test/allClients.dom.test.mjs packages/admin/test/openFolder.test.mjs` | 8 and 4 passed, in two runs |
| Admin and shared UI | `npm test --prefix packages/admin` | 645 passed, 596 s |
| Sealed Admin bundle | `npm run check --prefix packages/admin` | Up to date |
| Extension | `npm test --prefix packages/vscode` | 456 passed, 139 s |
| Script tests | `python -m unittest discover -s scripts/tests` | 1,504 run, 26 skipped, all passed, 815 s |
| Repository | `pwsh -NoProfile -File scripts/check-repo.ps1` | Passed for 6,361 files |
| Boundaries, archive, whitespace, version | `python scripts/dev/boundary_check.py`, `python scripts/dev/d6_archive_docs.py --check`, `git diff --check`, `python scripts/release-version.py check --expected 1.10.6` | Passed |
| Service and clients | `python scripts/build-service-runtime.py --destination target/service-runtime-1.10.6 --profile debug`, then `python scripts/check-service-clients.py --runtime-dir target/service-runtime-1.10.6 --files 16 --preserve-pair-metadata` | Passed: build 76 s, check 352 s |
| Extension lockfile | `npm audit --package-lock-only` in `packages/vscode` | No vulnerability |

The full Rust suite did not run. The Rust change is one test and the Help text, and the owner waived the full tests. The tests for personal skills need a folder that no other account may change, so they ran with `AIRK_PRIVATE_CENSUS_BASE`, `TEMP` and `TMP` set to a new owner-only folder, `%USERPROFILE%\.airk-test-1.10.6`, as the [contribution guide](../../../CONTRIBUTING.md#required-qualification) prescribes. It was created for this run and removed afterwards, and so was the runtime folder of the last row. A first run without the private folder refused 61 of these tests with "parent grants foreign mutation".

`Cargo.lock` differs only in the version of AIRK's own crates. `cargo-audit` and `cargo-vet` are not installed on this workstation, so the whole dependency audit runs in hosted CI.

### What the live journey covers

`the_editor_agent_setup_runs_the_reviewed_owner_commands` starts a real service and drives the extension's Agent setup host with the commands that the page sends. Its new part reviews all six clients for one folder, installs named skills into the two folders, saves three settings files in order, tests the three connections and removes the three entries. It shows that the service accepts this sequence of reviews and saves. It does not show the page itself in a VS Code window; the browser tests show the page against written answers.

### Checks that the first run failed

The checks failed five times before they passed. Three failures were defects in the change, one was a defect in a test, and one came from changing sources during a run. All are corrected:

- The Help topic `agents` grew to 2,328 bytes, above the limit of 2,000. `authored_help_topics_fit_source_byte_limit` and `docs_are_well_formed_unique_and_small` failed. The topic now has one sentence about **All clients**.
- `test_admin_relative_imports_are_copied_and_covered_by_the_runtime_source_seal` named `AllClients.tsx` as missing from the container inputs.
- `production source adds no hand-written agent lists outside the catalog owners` refused the two skills folders, which the page named by client. They now come from the client catalog.
- One browser test read the focus before the page had moved it, and failed in the whole suite only. It now waits for the focus.
- Two tests of the extension's packaging reported a stale compilation, because sources changed while they ran. They pass after `npm run compile --prefix packages/vscode`.

## Review

Two agents that wrote none of the code read the change on 31 December. Neither built or ran anything, so their findings come from reading.

### First review, of the combined change

It found one defect that had to be fixed and five that should be.

**Found sound.** No sequence writes what the review did not show. No change is sent twice. The page updates nothing after it was left. `workspace-folders` is limited to a trusted window, local folders and the Admin page. The headings take the focus and have their roles. The expectations of the tests are written by hand.

**Corrections made after the review.**

- **A false "Saved".** After a lost answer the page compared the default that `agents.status` reports with the requested one. For an update that keeps the default, that was true before the save. The page now asks for a new review, and reports the change as saved only when that review says "No change". The test `an answer that never came is looked up in the file, and the change is not sent again` fails with the earlier rule.
- **Leaving during a save.** The client list and the tabs stay usable while AIRK saves. Leaving used to drop the answer in flight and skip the remaining changes without a word. The save now goes on, and Admin shows a notice that names every change that was not made.
- **Claude Code.** The documents said that AIRK leaves out every client that was never started. Claude Code keeps its settings in a file in the home folder, so that folder is never missing. The release note and the setup guide now say that the review offers Claude Code, and the review says "This file does not exist yet. AIRK creates it." for a file that it would create.
- **Test all connections.** The button used the last finished read of the settings files and stayed usable during a test. It now waits for the read and for the running test. A session that ended or a service that stopped is no longer shown as a certain failure of the change.
- **Skills that stay.** A copy that somebody changed, or that AIRK did not install, was skipped without a word. The review now names these skills, and each skills line lists its skills and names its folder.
- **Several AIRK entries.** A file with several AIRK entries was shown as "No AIRK entry" and left out of **Disconnect all**. The table now says "Several AIRK entries", and **Disconnect all** includes the file.
- **Labels.** The button "Add by hand" had the accessible name "Open …". The visible text and the name now agree, and a removal says "Remove by hand". Opening the page of one client moves the focus to its heading.
- **Roadmap.** The proposal said that `AgentSetupTest` carries a default and that only `airk mcp status --setup` excludes `--project-folder`. Both are corrected.

### Second review, of the corrections

The second reader tried to break five claims against the source of the service and the page: no false "Saved" and no second save after a lost answer, a save that goes on after the page is left, no request after the service or the session ended, no skills change that the review did not list, and one connection test at a time. It found no wrong write, no false success and no repeated write. It found four things to fix and four smaller ones.

**Corrections made after it.**

- **Focus.** After **Disconnect all** no default search location is left, so the button that should take the focus is off, and the focus was lost. The heading of the page takes it now.
- **A fault in the page.** If the page could not read an answer, the save or the tests stayed busy for good. A fault now counts as an unknown outcome and ends the run.
- **Unknown outcomes after leaving.** Admin's notice called a change with an unknown outcome "not made". It now says how many changes were not made and how many have an unknown outcome.
- **A folder that cannot be read.** A refused read of the first skills folder kept the page from reading the second. It now reads the second. A folder that changes between the two reads of a review gets a line of its own.
- **A lost answer that the service outlived.** When the answer broke off and the new review then came back, the page still treated the service as gone and did not send the remaining changes. It sends them now.
- **A finished save.** A save whose page was left stayed listed as open until its notice was closed, so a later sign-out named it as unknown.
- **The name of a skills box.** The service reports Codex's own folder, which the other clients share, as not shared. "The shared folder" was therefore wrong with the real service. Each box is now named with the path of its folder.

**Tests that are still missing.** A lost answer for a removal and for a skills change, a sign-out during a save, and a `signed_out` answer while the session lives. Each uses code that a tested case of this view, or the page of one client, also uses.

### Accepted and left open

- For one frame after a save, **Test all connections** can be pressed with the list of clients from before the save. A person cannot reach it.
- AIRK cannot tell whether Claude Code is in use, so a first review ticks it. The person clears the box.
- A connection test that the person interrupts by opening a review can still run in the service. The next test of that session then reports `agent_test_running`.
- Closing the VS Code panel or the browser tab during a save ends the page, so the changes that were not sent yet stay unsent. A change that was sent is still completed by the service.
- A skill that is still being written after a lost answer is reported as not finished, and the page of one client shows when it has ended.
- The page forgets which clients were cleared when it is left.

## Before a release

On 31 December the owner waived the extensive tests for every platform for 1.10.6 and limited the tests to Windows. WSL and the Mac were not used. The locally signed installer, the guarded installed suite and the manual checklist of [Before a release PR](../../../CONTRIBUTING.md#before-a-release-pr) did not run, as for 1.10.4 and 1.10.5. Signing and packaging are left to the hosted release workflow.

## Publication of 1.10.5

These facts were known only after the release pull request of 1.10.5 merged, so they are recorded here.

| Step | Result |
| --- | --- |
| Pull request | [iokaio/airk#103](https://github.com/iokaio/airk/pull/103), merged on 30 December 2026 as `150b4be6b71416e54be1b6cda4d0a726741c6e3d`. Its head was `e6032266e22c21298824b373cfeac860db08c765`, with the same tree |
| `main` after the merge | CI run 52879535936, dependency audit run 52879535935 and downloads page run 52879535892 passed |
| Release rehearsal, publication off | Run 52881438168 passed. 32 artifacts with the same names as the rehearsal of 1.10.4. The assembled release has SHA-256 `241654519a49b79dc729ff07eb6bbfe116b4b2948cd8aed1033d7f1136cd0ad9` |
| GitHub release | Run 52890665623 published `v1.10.5` at the merge commit on 31 December 2026, 03:04 UTC, with 38 assets, as the latest release |
| Marketplace | Run 52891182297 published the extension 1.10.5 once and verified the four packages: `win32-x64`, `linux-x64`, `darwin-x64` and `darwin-arm64` |
| Feedback reports | [33](https://github.com/iokaio/airk-feedback/issues/33), [35](https://github.com/iokaio/airk-feedback/issues/35), [45](https://github.com/iokaio/airk-feedback/issues/45) and [47](https://github.com/iokaio/airk-feedback/issues/47) are commented and closed. [34](https://github.com/iokaio/airk-feedback/issues/34) is commented and open, because only its mitigation was made. [49](https://github.com/iokaio/airk-feedback/issues/49) is untouched |
