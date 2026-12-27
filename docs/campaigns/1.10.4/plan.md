# AIRK 1.10.4 plan

**Branch:** `fix/1.10.4-fixes`, from `main` at `b9d86585f`. **Started:** 26 December 2026.

AIRK 1.10.4 is a fix release. It begins with five reports from a newcomer who installed AIRK 1.10.2 on a Mac. More reports may join. Each gets its own section, acceptance checks and status row before work starts.

**Goal of the owner, 26 December 2026:** get it ready, then decide together when to push and publish.

**Authority.** The branch, the plan, local commits and tests on the Mac Neo are authorized. So is sending reviewed test candidates of the Mac installer to Apple for notarization. A push, pull request, merge, tag, release or publication each needs a new yes. The owner sees new and changed screens and texts before the branch counts as ready.

## Status

GPT-6.3 Astra and Fable 5.2 investigated the reports, tried solutions and checked each other. They do not write the final code. GPT-6.2 Sol writes and Opus 5.6 reviews.

| Fix | Report | Subject | Pair | State |
| --- | --- | --- | --- | --- |
| G1 | [#25](https://github.com/iokaio/airk-feedback/issues/25) | macOS blocks the installer | 1 | Committed. Accepted by its reviewer; the owner approved the window. Real signing, the test in Finder and a start on an Intel Mac are open |
| G2 | [#26](https://github.com/iokaio/airk-feedback/issues/26) | `airk` is not found in new Terminal windows | 1 | Committed. Accepted by its reviewer and by the owner. An installation from the finished image is open |
| G3 | Found in the tests | Removal succeeds and then says that it was refused | 1 | Committed and accepted by its reviewer. The removal on a Mac and on Linux is open |
| G4 | [#27](https://github.com/iokaio/airk-feedback/issues/27) | **Copy location** gives no confirmation | 2 | Committed. Accepted by its reviewer; the owner approved the pictures and words. The installed check is open |
| G5 | [#28](https://github.com/iokaio/airk-feedback/issues/28) | "Unknown" after a refresh | 2 | Committed. Accepted by its reviewer; the owner approved the pictures and words. The installed check is open |
| G6 | [#29](https://github.com/iokaio/airk-feedback/issues/29) | A refresh does not say what it did | 2 | Committed. Accepted by its reviewer; the owner approved the pictures and words. The installed check is open. The Map change part was fixed in 1.10.3 |
| G7 | Every 1.10 release so far | The Marketplace check fails although the release succeeds | 2 | Committed. Accepted by its reviewer. The next publication will show it at work |
| G8 | Seen on 26 December 2026 | On the downloads page it is easy to take the installer for the wrong system | 2 | Committed. Accepted by its reviewer after small corrections. The owner approved the pictures |
| G9 | [Known issue](../../releases/known-issues.md) of 1.10.3 | Windows: **Back** and then **Install** fail after Setup was refused | 1 | Committed. Accepted by its reviewer. The installed check is open |
| G10 | Known issue of 1.10.3 | Windows: the folder of a setup that failed and was continued stays | 1 | Committed. Accepted by its reviewer. The installed check is open |
| G11 | Known issue of 1.10.3 | Setup stops when the settings database is missing or damaged | 1 | Committed. Accepted by its reviewer. The installed check, and Linux and the Mac on the committed source, are open |
| G12 | Known issue of 1.10.3 | The rebuild of an unreadable index can fail | 2 | Committed. Accepted by its reviewer on Windows. Linux and the Mac on the committed source are open |
| G13 | Known issue, older than 1.10.3 | A Git worktree or submodule cannot be indexed with an exclusion | 2 | Committed. Accepted by its reviewer on Windows. Linux and the Mac on the committed source are open |
| G14 | Known issue of 1.10.3 | The message for reads during a folder change does not say that trying again helps | 2 | Committed. The code is accepted by its reviewer on Windows. A read over HTTP that is already running can still be cut without a message, which is a known issue |
| G15 | [Decision 203](../workbench-v2/decisions.md#decision-203--what-1103-leaves-for-1104) | Four small faults of the 1.10.3 review | 1 and 2 | Committed. Accepted by their reviewers |
| G16 | Found in the review of G14, older than 1.10.4 | An exclusion stops while the folder is still being read | 2 | Committed. Accepted by its reviewer on Windows. Linux and the Mac are open |

For G9 to G15 the owner approved the new windows and texts in advance on 26 December 2026. They have not seen the pictures yet.

## G1: A signed installer app for the Mac

**Cause.** The disk image and `AIRK.app` are signed and notarized. `Install AIRK.command`, the file that people are told to open, has no signature, so macOS refuses it. The release checks never assess that file.

[Decision 204](../workbench-v2/decisions.md#decision-204--a-signed-installer-app-for-the-mac) holds the design.

**Work, in this order:**

1. The app bundle with its window, built for both architectures, and its signing, notarization and release inventory.
2. The check of the mounted image that assesses every item a person opens. It fails when the installer app is unsigned, changed or has no ticket.
3. A signed candidate, tested by hand in Finder. It must show whether macOS asks a question before the app may read the other files of its own image. If it does, the app offers the standard file picker.
4. README, the README and guide on the image, and the testing guide. They say what to do if macOS refuses, and never advise approving an app that macOS could not verify.

**Acceptance**

- A person who only knows Finder installs AIRK without **Open Anyway**, an administrator password or Terminal. The ordinary question for a downloaded app is allowed.
- Install, update, replacement of 1.9, repair and "already installed" each show the complete plan before consent, and the complete result after it. Zero exit alone is never shown as success.
- Cancel before consent changes nothing. During the change the window does not close and does not promise a rollback.
- A removal of earlier installations is never approved by the app.
- `Install AIRK.command` keeps its place, options, exit codes and results. `airk service repair`, the VSIX and silent use still work with it.
- Both architectures are signed, notarized and stapled. The Intel app runs at least on the hosted Intel Mac.

## G2: Next steps that work in every Terminal window

**Cause.** Setup creates `~/.local/bin/airk`, but macOS does not look there. The `export` line that Setup prints works in one window only, and Setup prints it in a window that has finished. After an update or repair it prints nothing about it.

**Result.** Setup leads with the full command, which works in any window. It explains the short name, and the guide shows how to make it permanent and how to undo that. Setup still edits no shell startup file.

**Acceptance**

- The text appears after a new installation, an update, a replacement and a repair, also if the service is stopped.
- Every printed command works in a new zsh and a new bash window, with spaces and apostrophes in the path. The shorter link is used when it exists.
- If another program owns the name `airk`, Setup says so and prints no `export` line.
- The text asks the reader to keep the window open until the lines are copied. The link to the VS Code extension and the guide stays.
- The installer app and the command take these texts from one source. An installation through the app creates the same link as one in Terminal.

## G3: Removal says that it was refused

**Cause.** On macOS and Linux the last cleanup step looks for `operation.json`, which the finished removal has already used up. The copy to look for is `operation-request.json`. The error is real: the recovery copy of about 220 MB stays.

**Acceptance.** After a successful removal no refusal appears and the verified recovery copy is gone. Files that cannot be verified stay, with a truthful note. Windows does not change. Confirmed by a real removal on a Mac and on Linux.

## G4 to G6: What the user reads

The full table of words is in [words.md](words.md). JSON, agent replies and stored records do not change.

- **G4.** Copying shows a line in the preview. A refused copy shows the location, so that it can be copied by hand.
- **G5.** With watching off, and on every Mac, a finished check is shown with its age instead of "unknown". AIRK never says "current" when it does not know. The first read after a pause gets the folder's state before it is answered, so a pause of 15 seconds no longer changes the answer to "unknown".
- **G6.** A finished refresh says so, with the number of files in the index when it is certain. The job ID stays in JSON and for jobs that have not finished.

**Acceptance**

- The three counterexamples of the review pass: a watched Mac folder, folders with different states, and a page whose results are not reloaded yet.
- Pending, failed, interrupted and partial states keep their warnings. A report about a part of a folder never shows a date.
- The first read after a pause is tested against the real supervisor. No read waits for a fixed time.
- CLI, Workbench, Admin and VS Code agree. Contract texts, Help, README and the testing guide follow.

**Not in 1.10.4:** the number of changed files. It needs new fields in the stored job record.

## G7: The Marketplace check waits long enough

**Cause.** After the upload the check gives up after about one minute. The Marketplace needed 10 to 13 minutes for each 1.10 release until the last of the four packages was listed. It has no option to wait, and none is planned ([vscode-vsce #975](https://github.com/microsoft/vscode-vsce/issues/975)).

**Result.** The check asks every 30 seconds for up to 30 minutes and names the packages that are still missing. It runs as its own job after the upload, without the Marketplace login.

**Acceptance**

- A package that appears after 12 minutes passes, tested with an injected clock. A package that never appears still fails at the limit.
- A wrong package, a wrong channel or a refused download fails at once.
- The upload job is green when the upload succeeded. Running the failed check again uploads nothing and opens no pull request.
- [The release procedure](../../development/release-workflow.md) says what to do when the check fails.

## G8: The right download for this computer

**What went wrong.** During a test on the Mac Neo the owner downloaded the Linux installer first. The four cards of the downloads page look alike, and all their buttons say **Download installer**.

**Result.** Each button names its system. The page highlights the card that fits the visitor's computer. On a Mac it highlights both Mac cards and says how to find out which processor the Mac has.

**Acceptance**

- The name of the system is part of each download link, also for a screen reader.
- The page works without scripts, and then highlights nothing. It sends nothing and asks no other server. All downloads stay visible on every computer.
- An unknown system, a phone or a wrong guess hides nothing and says nothing false.
- The owner sees pictures for Windows, Mac and Linux before it is done. The page goes live when the release pull request is merged, shortly before the new files are published. It must therefore be right for the release published before it as well.

## G9 to G15: What 1.10.3 promised for 1.10.4

The known issues of 1.10.3 name six faults that are planned for 1.10.4. On 26 December 2026 the owner decided that all six go in, although this delays the release ([Decision 205](../workbench-v2/decisions.md#decision-205--the-six-known-issues-go-into-1104)). Pair 1 takes Setup, pair 2 the index and its reads. Within a pair the order is that of the table.

- **G9.** After a refusal that changed nothing, **Back** and then **Install** in the same window start a new attempt. A setup that did change something still keeps its recovery request.
- **G10.** When a continued setup has finished, Setup removes the recovery folder of the failed attempt. If it cannot prove that the folder belongs to that finished setup, or a file is in use, the folder stays and the report names it, as today.
- **G11.** Setup recognizes a missing or damaged settings database and starts with new settings. It renames the old state folder and the old data folder, names both, and deletes no index. For a damaged database a person must confirm this. A silent run stops instead. A database that is locked, unreadable for lack of permission, on a disconnected drive or from a newer version never counts as damaged.
- **G12.** A rebuild of an index whose selected copy is gone or whose selection cannot be read runs through the folder's worker and ends in a searchable index. Additional source folders, exclusions, limits and the setting for generated files come from the registry or another verified record. What cannot be recovered is named. AIRK never continues with silent defaults. The same applies when the file with the selection is missing ([Decision 207](../workbench-v2/decisions.md#decision-207--repair-the-selection-before-an-unreadable-index-is-rebuilt)).
- **G13.** A linked worktree or a submodule can be indexed with an exclusion, also when AIRK leaves folders out by itself and when the indexed folder lies inside the worktree or submodule. A failure names its reason.
- **G14.** A read that meets a folder change says so and says that it can be tried again after a few seconds. CLI, MCP, Workbench, Admin and VS Code agree. The words cover a change to folders or access ([Decision 206](../workbench-v2/decisions.md#decision-206--a-read-says-that-a-change-is-being-saved)).
- **G15.** A damaged wait record no longer keeps its folder out of automatic updates. An interrupted rebuild keeps the early retry for a file in use. An interrupted cleanup leaves no marker file. Setup no longer calls an index missing when its first indexing failed before the index existed. A fault that turns out to be large is reported before work continues.

**Acceptance**

- Every fault has a test that fails without its correction. For G9 to G11 the real compiled Windows Setup shows the result, with private folders and a private registry location where the test needs them.
- G11 and G12 also pass on Linux and on the Mac. A healthy second index keeps its exact bytes.
- G12 runs through Setup and the real worker, once for each form of the damage, with a search at the end. Locks, unsupported formats, settings errors and other kinds of jobs are refused as before.
- G13 is tested with a real linked worktree and a real submodule. The protection of Git's own files and of folders outside the source stays.
- The owner sees new windows and texts. The known issues, Help and contracts follow each correction.

**Not in 1.10.4:** taking over an installation without any record of it, which was planned together with G11 but was never announced.

## G16: An exclusion while the folder is being read

**Cause.** AIRK applies an exclusion only when nobody reads the previous index. If a read was still running, the job failed at once and nothing repeated it. The folder then stayed unavailable and refused further changes until a refresh. AIRK 1.10.3 has the same fault. The reviewer met it in 13 of 15 rounds without the correction and in none of 15 with it.

**Result.** AIRK tries the same exclusion again, three times in all, over about 10 seconds. The excluded files stay hidden during that time.

**Acceptance**

- A read that ends in time no longer stops an exclusion. The same job finishes, without a refresh.
- The attempts end at three and do not use up the budget of the folder for ordinary indexing.
- While the job waits, no search, read, tree or agent tool returns an excluded file.
- [Known issues](../../releases/known-issues.md#an-exclusion-can-stop-while-airk-is-still-reading-the-folder) says what remains: a read that runs longer than that.

## Before a release

[Before a release PR](../../../CONTRIBUTING.md#before-a-release-pr) applies to the final commit. In addition a new user's path is run on the Mac Neo with the signed candidate: a new installation, an update from 1.10.3, a repair and a removal. The owner opens the candidate once in Finder.
