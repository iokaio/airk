# AIRK 1.10.3 plan

**Branch:** `fix/1.10.3-fixes`, from `main` at `d008af67b`. **Started:** 24 December 2026.

AIRK 1.10.3 is a fix release. The owner expects to add more fixes. Each gets its own numbered section, acceptance checks and status row here before work starts.

**Goal of the owner, 25 December 2026:** a release with all of these fixes on 26 December 2026. New fixes are done by pairs of Opus 5.6 and Antigravity.

**Release condition, owner, 25 December 2026:** automatic exclusions by size (F1, slice C) must be in 1.10.3, even if the release then misses 26 December. The release waits for it. Other work that is not accepted by about noon on 26 December may move to 1.10.4 if it would delay the release further. The first to move is the recovery of a missing or damaged settings database (F3, part 2b), which is built last. The owner approved the further delay for F8. The reviewer of each pair accepts every batch. Fable and Astra review again only after the pairs have fixed all planned bugs, as the owner decided on 25 December 2026. They then check all fixes in the branch.

The owner has authorized the branch and the implementation. A pull request, merge, tag, release or publication each needs a new yes.

**Release on 26 December, owner, the same day:** the owner agreed to a shorter final review, fewer installed checks and moving the rebuild of a damaged index to 1.10.4. Push, pull request, merge and publication are authorized once the owner's checklist has passed. [Decision 203](../workbench-v2/decisions.md#decision-203--what-1103-leaves-for-1104) lists it.

## Status

| Fix | Subject | Writer | Reviewer | State |
| --- | --- | --- | --- | --- |
| F1 | Folders that are too large to index | Antigravity, Gemini 4 Neon, high effort | Grok 4.7, high effort | Slice A is committed with its corrections. Slices B and C started on 25 December 2026 with a new pair in its own worktree: Opus 5.6 writes, Antigravity (Gemini 4 Neon) reviews. Both slices are committed on their own branch and accepted. The owner approved the 13 pictures of slice C on 25 December 2026 |
| F2 | A running job shows what it is doing | The same pair | The same pair | Committed. Both final reviewers accepted it on 25 December 2026. The owner approved its pictures the same day |
| F3 | Setup recovers when the installed files were deleted by hand | The same pair | The same pair | Part 1 is committed: leftover uninstall, sign-in, `PATH` and Start menu entries. All three reviewers accepted it on 25 December 2026. Part 2a, the repair of partly deleted installations, is committed and accepted. Part 2b, a missing or damaged settings database, moved to 1.10.4 on 25 December 2026: the writer's estimate goes past the agreed limit. Until then Setup stops safely in that case. No installed run yet. Designed together with F5 ([Decision 198](../workbench-v2/decisions.md#decision-198--setup-recovers-from-deleted-files-and-removes-its-own-copies)) |
| F4 | Ten issues from the public feedback repository | A second pair: Antigravity, Gemini 4 Neon, high effort | A second reviewer: Grok 4.7, high effort | Accepted by its reviewer and both final reviewers. Joined to this branch on 25 December 2026 |
| F5 | "Remove everything" and finished updates leave installer copies behind | Codex, GPT-6.2 Sol, high effort, in its own worktree | Antigravity, Gemini 4 Neon, high effort | Committed on 25 December 2026 and accepted by its reviewer, together with issue #17. Tested on Windows. The Linux, macOS and installed runs are open |
| F6 | An excluded folder that is renamed is indexed again without a warning | Codex, GPT-6.2 Sol, high effort, in its own worktree | Antigravity, Gemini 4 Neon, high effort | Committed on 26 December 2026 and accepted by its reviewer. Before that, the owner asked Astra and Fable for the best solution, which is [Decision 202](../workbench-v2/decisions.md#decision-202--a-separate-read-finds-missing-excluded-folders). Tested on Windows. The Linux, macOS and installed runs are open |
| F7 | Six more issues from the public feedback | Antigravity, Gemini 4 Neon, high effort, in its own worktree | Opus 5.6, high effort | Its five issues are committed on their own branch and accepted. Issue #17 goes with F5, because both change Setup |
| F8 | Folders that are not worth indexing | The F1 slice C writer, Opus 5.6 | The F1 slice C reviewer, Antigravity | Asked for by the owner on 25 December 2026. The rule is settled. The first part, the rule and its settings, was committed on 26 December 2026 and accepted by the reviewer. The second part, the screens, commands and Help, was committed the same day and accepted by the reviewer. Tested on Windows. The Linux, macOS and installed runs are open |
| F9 | A group with many folders cannot be searched | The F6 writer, Codex, GPT-6.2 Sol, high effort | The F6 reviewer, Antigravity, Gemini 4 Neon, high effort | Asked for by the owner on 26 December 2026. Committed the same day and accepted by its reviewer, together with the join with F8. Tested on Windows. The Linux, macOS and installed runs are open |

## F1: Folders that are too large to index

### What went wrong

On 24 December 2026 a large project folder of the owner failed to index with `index_scan_sources_source_byte_limit_exceeded`. It was well over the limit of 4 GiB, and one subfolder held most of it.

Admin said to exclude part of the folder. The exclusion was then refused with "Another change to this folder is still running", because AIRK's own background integrity check was waiting or running. The message did not name that check. Canceling a waiting check worked. A running check took more than a minute to stop, and new ones started. Even the preview was refused with `registry_busy` while a check ran.

[Decision 194](../workbench-v2/decisions.md#decision-194--folders-over-the-size-limit) holds the product rules for F1.

**Changed by the owner on 25 December 2026,** after seeing the screens of slice B: AIRK looks several folder levels down for the folders that are really too large, instead of leaving out a whole first-level folder. The owner accepts more analysis at run time for this. It applies to the review of a new folder and to the automatic exclusion. Where this plan says "first-level subfolders", this change counts. [Decision 201](../workbench-v2/decisions.md#decision-201--airk-finds-large-folders-at-every-level-and-leaves-out-generated-files) holds the rule.

### Slices

Work goes in this order. Each slice is reviewed and committed before the next one is handed off.

**Slice A: changes are not blocked by AIRK's own checks, and a refusal says why (parts 1, 2 and 5).**

1. A folder change cancels a waiting automatic check in the same transaction. If one is running, AIRK asks it to stop, waits for a short, fixed time and then applies the change. The check stops promptly at a safe point, well inside that time. No automatic check starts for the folder while a change is under review or being applied; it becomes due again afterwards, and an abandoned review does not suspend it for good. This covers every folder change that the same rule refuses today, not only exclusions. The preview works while a check runs.
2. Checks the user started, indexing and other accepted work still block a change. The refusal names each kind of job, whether it is waiting or running, and how to wait for it or cancel it. CLI, Admin, VS Code and JSON output carry the same facts.
3. A folder whose first full pass never finished shows "Partial index" in Admin and an equivalent in the CLI and the agent status. The text "The previous index is kept" appears only when a complete earlier index exists.

**Slice B: measure before indexing (part 4).**

1. The review for adding a folder measures eligible files and bytes with the same rules as the indexing scan, ignore files included. It compares them with the limits that will apply to that folder.
2. If the folder is over a limit, the review shows the first-level subfolders that AIRK would leave out, with sizes and file counts, and lets the user change that choice before anything is saved.
3. The measurement has a time limit and can be canceled. When it stops early, the review says that the count is incomplete and does not claim that the folder fits.

**Slice C: automatic exclusions by size (part 3).**

1. When a folder is over the source size, extracted size or file limit, AIRK leaves out first-level subfolders until the rest fits, as Decision 194 describes, and refreshes the folder without another action.
2. Admin shows a note on the folder: which subfolders were left out because of size, how large each was, and which limit applied. CLI status and the agent status give the same facts, so an agent knows that content is missing.
3. From the note, the user can pick files or a deeper folder to leave out instead. The review shows whether the folder then fits. Applying it replaces the automatic exclusion and starts the refresh in one step.
4. If excluding every first-level subfolder is not enough, for example because the files sit directly in the folder, AIRK excludes nothing and explains what the user can do.

### Acceptance

- A change is applied while an automatic check waits, and while one runs. A check the user started and an indexing job are neither canceled nor bypassed.
- A check that is asked to stop does so within the fixed time in a test that holds it in its longest step. If it cannot, the change is refused with the reason and nothing is half applied.
- A crash or service stop between stopping the check and applying the change leaves the folder as it was, and the check becomes due again.
- A folder over each of the three limits is indexed with the expected subfolders left out. The expected set is written by hand in the test.
- A folder at the limit is left alone. Folders of equal size give the same choice every time.
- Two source roots, an exclusion set by the user, a sharing exception, a change made at the same moment and a folder that grows during the scan are each covered.
- An automatic exclusion that the user replaces does not come back while the folder fits.
- Automatic exclusion cannot loop. A second failure after one adjustment is reported to the user.
- Admin tests run in Playwright Chromium. The owner sees pictures of every new or changed screen before release.
- Help, the ingestion limits guide, known issues, the owning `CONTRACT.md` files and the 1.10.3 release note match the behavior.

### Added by the final review

**Files that are not text use up the read budget** (25 December 2026). The scan reads videos, archives and photos completely before it refuses them, so a folder can fail although its text fits the limits. Neither the check before indexing nor the automatic exclusion covers that failure. In 1.10.3 the scan stops reading a file at the first content that is not text. The F7 pair does this after issue #19, because it works on the same code. Which files are indexed or left out does not change.

**Screens approved.** On 25 December 2026 the owner approved the 13 pictures of large folders and automatic exclusions by size. Later that day the owner approved the new screens of 1.10.3 in advance, as long as they are similar to the approved ones. A screen that clearly differs still waits for the owner.

### Not in F1

Raising the size limits and excluding by file type.

## F2: A running job shows what it is doing

### What went wrong

After the owner excluded that subfolder, Admin showed "Indexing", "AIRK is building the first index. 0 files read." for about 13 minutes. Nothing on the page changed. Observed on the installed 1.10.2, 24 December 2026:

- The job was `configure`, which removes excluded content from the index. It was not an indexing pass, so both the label and the file count were wrong for it.
- The service was busy, using most of one processor core and reading about 19 MB/s, but the job reported no progress. After ten minutes without progress AIRK's own watchdog recorded `owner_quarantined_work_stalled` for this healthy job. The job then succeeded.
- The cleanup after it ended with `current_object_cleanup_failed` ("service owner stopped at a safe boundary"), with physical cleanup still pending. Whether the watchdog caused that is not known.
- In the indexing pass that followed, the service still reported `processed: 0` half a minute after the start.
- The page said "first index" although many files from the unfinished first pass were already searchable. The CLI showed `Index: failed` while the new pass ran.

### Result

1. Admin, VS Code, the CLI and the agent status name the work in progress: applying an exclusion, looking for files, reading files, saving the index, checking the index, cleaning up. A job that is not an indexing pass is not called "Indexing" or "building the first index".
2. The display moves while work moves. It shows a count that fits the step, such as files found, files read or excluded files removed, with a total when AIRK knows one. It always shows how long the job has run. "0 files read" does not appear during a step that reads no files.
3. If AIRK sees no progress for a while, the page says so, with the time since the last progress. It never shows invented progress or a made-up percentage.
4. Applying an exclusion reports real progress, so the watchdog does not treat it as stalled. The watchdog limit stays as it is. A job that is truly stuck is still caught.
5. The cause of the 13 minutes is found. If a contained change makes it much faster, it is part of F2. Otherwise it is recorded as a known issue with the measurement. **Found on 25 December 2026:** 1.10.2 deleted the text index entries of each file with a statement that made SQLite write the text index to disk once for every removed file. On a synthetic index of 1 GB, removing 9,130 files took 77.6 seconds that way and 5.2 seconds when the entries are deleted by their exact row. The time on the owner's folder was not reproduced at its full size.
6. Pending cleanup finishes by itself later, or the page says what is left to do.

### Acceptance

- An exclusion that removes many files from a partly built index shows its step, a rising count and the elapsed time, and is not reported as stalled. A test with a controlled clock covers more than ten minutes of slow but moving work, and one covers a job that is stuck.
- Each step has a test on the text in Admin and in the CLI, with an existing index, a partial one and none.
- The same facts appear on every surface and in JSON output.
- The owner sees pictures of each state.

**Screens approved.** On 25 December 2026 the owner approved the F2 pictures: Folders, Diagnostics and Exclusions, each in light and dark.

### Follow-ups of slice A and F2

The two final reviewers accepted the fourth round of corrections. They named these remaining faults. Each is rare or small and ends safely, so none holds the release.

| Fault | What happens | Possible correction |
| --- | --- | --- |
| `airk search` or `airk map` with `--refresh` sends its next indexing job before the service has recorded a finished exclusion. This needs a worker that stops between two local writes. | The command says that nothing was searched. The exclusion is applied, and the same command works when repeated. | Hold the second write in a test, then wait for the record inside the original time limit. |
| The VS Code Folders view does not read a folder again after one failed read of its exclusion state. | "AIRK could not check whether an exclusion is still being applied" stays until the list is read again. Admin corrects itself after 5 seconds. | Read a folder in this state again, as Admin does. |
| A waiting exclusion has the badge **Updating**, the same as one that is being applied. | The line below the badge says that it waits. | Deferred by the owner on 25 December 2026. The badge stays **Updating** in 1.10.3. |
| After 256 different damaged check schedules in one run of the service, further ones are not logged. | The damaged schedules are still refused. | Log once that the limit was reached. |
| The record of an exclusion or folder change job cannot be read while its configuration row is damaged. | The read fails. Nothing wrong is shown. | None planned. |

Two paths have no test: a follow-up indexing job that runs out of time, and the once-per-job log line.

## F3: Setup recovers when the installed files were deleted by hand

### What went wrong

On 24 December 2026 the indexes on the owner's laptop became corrupt. The owner deleted the installed files and ran the 1.10.2 installer again. Setup reported "No earlier AIRK installation was found", listed the leftover Windows uninstall entry as `unproven_preserved`, and stopped with "Finish the original Windows uninstall and its registration cleanup before installing again." That advice cannot be followed, because the uninstaller was among the deleted files.

Setup can already remove a leftover uninstall entry, but only when AIRK's own records prove that the earlier removal finished (`RetiredRegistrationMatches` in `installers/windows/airk-service.iss`, fed by `crates/airk-service/src/setup_role/mod.rs`). Those records were deleted with the files.

### Result

1. If the Windows uninstall entry is AIRK's own, for this user, and both the program folder and the uninstaller it names are gone, Setup replaces the entry and installs. The review says so in one sentence. No extra step is needed, and the silent install behaves the same.
2. If part of the installation is left, for example the program without its uninstaller or the data without the program, Setup repairs it or installs over it. If indexes are left and readable, they are kept. Indexes it cannot read are named, and the review offers to build them again.
3. Leftover login startup, `PATH` and Start menu entries of AIRK are replaced by the new installation's own entries.
4. If Setup still has to stop, it says exactly what is in the way and gives an action that works in that state.

### Limits

- Setup never removes an entry that is not AIRK's, or one whose named folder or uninstaller still exists, without the matching repair or removal.
- A program folder on a drive that is not connected, or that Setup may not read, does not count as gone.
- A removal or installation that is still running, or that was saved to continue, keeps its present protection.
- Source folders are never touched.

### Acceptance

- Installed tests on real, isolated installations: the whole AIRK folder deleted; only the program deleted; only the uninstaller deleted; only the data deleted. Each is run with the normal and the silent installer and ends with a working AIRK.
- Refusal tests: a disconnected drive, an unreadable folder, an entry with other commands, a saved unfinished removal.
- The equivalent state on Linux and macOS is checked. A fault of the same kind there is fixed or recorded.

### Follow-up of part 1

If the deleted program folder was the AIRK default root itself (`%LOCALAPPDATA%\AIRK Service`) and the data lay elsewhere, Setup creates that folder again before its last check. It then refuses to remove the old uninstall entry, with a message about a retired uninstaller that does not name the folder. Nothing is lost. This was found by reading the code and was not reproduced. A possible correction is a message that names the folder. The check itself stays as strict as it is.

### Closed: why the indexes became corrupt

The cause was not found. AIRK was reinstalled on the laptop, and on 24 December 2026 the owner decided not to look further. The fix to Setup stays in this plan.

**Setup messages approved.** On 25 December 2026 the owner approved the messages of parts 1 and 2a, and those about a missing or damaged settings database. The two messages that tell a person to move the old files away also say that the folders must be added again.

## F4: Issues from the public feedback repository

**Owner decision, 24 December 2026:** fix every open issue of [airk-feedback](https://github.com/iokaio/airk-feedback/issues) in 1.10.3 except #6 and #12. Those two stay open without an answer for now. All were reported against 1.10.2 on Windows. The causes below come from reading the source and still need a failing test.

| Issue | Problem | Result | Batch |
| --- | --- | --- | --- |
| [#13](https://github.com/iokaio/airk-feedback/issues/13) | Map change labels files with the bare name, so two files with one name look the same | Every row and citation shows the path, or enough of it to tell the files apart, as visible text and to a screen reader | 1 |
| [#3](https://github.com/iokaio/airk-feedback/issues/3) | Add folder keeps an old error after the field changes | A change clears the error it belongs to. When Review folder is off, the page says what is missing | 1 |
| [#2](https://github.com/iokaio/airk-feedback/issues/2) | The review does not say that a folder is already added | The review names an added folder that is the same, a parent or inside it. Adding stays possible | 1 |
| [#7](https://github.com/iokaio/airk-feedback/issues/7) | "No matches" does not say that search needs whole words | One short tip where it applies | 1 |
| [#8](https://github.com/iokaio/airk-feedback/issues/8) | The footer covers a long message | No message and footer overlap at any panel size | 1 |
| [#10](https://github.com/iokaio/airk-feedback/issues/10) | `airk index status` prints only `selection_busy` | Plain text that names the folder and says to try again soon; the code stays in JSON. The cause of several busy minutes after a forced stop is found, then fixed if contained or recorded. **Left open:** three isolated attempts did not reproduce it. On 24 December 2026 the owner said to leave it open, so it stays a known issue with an unknown cause | 2 |
| [#9](https://github.com/iokaio/airk-feedback/issues/9) | Map change advises reading a test that does not exist, and calls a line past the end of a file a missing definition | Advice fits what was found. A line outside the file is named as such, with the valid range. If that needs a new value in the service's reply, the coordinator decides first | 2 |
| [#11](https://github.com/iokaio/airk-feedback/issues/11) | An open Admin page misses that a group needs review, and every save is refused | The page notices when it is shown again and after such a refusal. What the user typed is kept, and a change by someone else is never overwritten without a new review. The reason text is right after a folder returns | 2 |
| [#5](https://github.com/iokaio/airk-feedback/issues/5) | Overview says no tests although test files are recognized, because it counts only test projects with a project file | Overview reports recognized test files and does not present them as a test project or as tests that ran | 3 |
| [#4](https://github.com/iokaio/airk-feedback/issues/4) | The copied briefing omits the language and the first file | The briefing names the languages and a file to start with, when AIRK has evidence for them, inside its present size limit | 3 |

**Acceptance.** Each issue has a test that fails before the fix and repeats the reported steps. CLI, Admin, Workbench, VS Code, JSON and agent replies agree where they show the same fact. Batch 3 changes what agents read, so its design is approved by the coordinator and recorded as a decision before it is built. Ranking and the order of results do not change. The owner sees pictures of each changed screen.

**Screens approved.** On 24 December 2026 the owner approved the six changed screens of batch 1 (issues 13, 3, 2, 7 and 8). The same day the owner approved the four screens of batch 2 (issues 9 and 11), with one change: when Map change lists nothing because the line is past the end of the file, that message stands in the middle of the page.

On 25 December 2026 the owner approved the nine screens shown after the final review: the rename notice, two source folders, the message about the indexed copy, Overview with more than eight test files, the three screens of slice A of F1, and the two screens of batch 3.

## F5: Setup cleans up after itself

**Owner request, 25 December 2026:** add the uninstall problem from the feedback repository, [#16](https://github.com/iokaio/airk-feedback/issues/16).

### What went wrong

After "Remove everything" on Windows, 1.10.2 leaves 51 files, about 422 MB, in `AppData\Local`. Two of them are copies of `airk-setup.exe`, 210.8 MB each: one from the installation, one from the uninstall. The leftovers window lists the small setup records but not these copies.

The source agrees with the report. Every run of Setup or of the uninstaller creates `airk-setup-recovery-<id>` (`SetupPrivateFolder` in `installers/windows/airk-service.iss`) and copies a verified program image into it, so that an interrupted run can be continued. When the run completes, the folder stays. So each update adds another copy. The owner's test computer holds 618 such folders with 175 GB, 424 of them marked `complete`.

### Result

1. After "Remove everything" has finished, no installer copy and no `airk-setup-recovery-*` folder of a finished run is left, including those of earlier installations and updates.
2. After a finished installation or update, the copies of earlier finished runs are gone. At most one copy stays, and only if repair or removal of the installed version needs it.
3. If a file cannot be deleted because it is in use or for another reason, the leftovers window and `leftovers.txt` name it with its size and say whether it may be deleted.
4. The small setup records in `AIRK` and `AIRK Service` are removed too, or the window says why they stay. F3 uses such records as proof of a finished removal, so both fixes are designed together.

### Limits

- The folder of an unfinished, failed or running setup or removal stays, because it is needed to continue. Only a verified finished state allows deletion.
- Setup deletes only folders that it made: exact name pattern, a real folder and not a link, owned by this user, and only the files that it knows. Anything unexpected stays and is named.
- A cleanup that fails never turns a finished installation or removal into a failure.
- "Keep my data" keeps what it keeps today.

### Acceptance

- A test that fails before the fix repeats the report: install, update, remove everything, then list what is left.
- Installed runs cover the normal and the silent uninstaller, removal started by the CLI, several old folders, an unfinished folder that must stay, a file in use, and a link or foreign file in such a folder.
- Interrupting Setup at each saved step can still be continued.
- Linux and macOS use `.airk-setup-recovery.*` in the home folder. The same check runs there, and a fault of the same kind is fixed.
- **Real leftovers.** On 25 December 2026 the owner allowed the old setup folders on the test computer to be deleted by testing this fix. The run first lists every folder with its state and size. The fix, not a script, then deletes the finished ones. Folders that are unfinished, failed or hold anything unexpected must still be there afterwards. The list before and after is kept with the test records.
- The release note and the uninstall guide say what stays, and what a user of an earlier version can delete.

## F6: A warning when an excluded folder is missing

**Owner decision, 25 December 2026,** on [#24](https://github.com/iokaio/airk-feedback/issues/24): add the warning in 1.10.3. Keeping a renamed folder out by itself is not in 1.10.3.

### What goes wrong

An exclusion stores only a path. When the excluded folder is renamed or moved, nothing matches the exclusion, and the next refresh indexes the files under the new name. Nothing says so. The same happens in a group with a folder that was left out. If the parent folder is available to AI agents, agents can then read the files, because the agent review covers only the exceptions made for agents. This was found by reading the code and has not been reproduced yet.

### Result

1. Admin, the CLI and the group page say when an excluded path is no longer there, and that its files may now be indexed if it was renamed or moved. JSON output carries the same fact.
2. From the note the user can open Exclusions, exclude the new name, or remove the old exclusion.
3. The help for exclusions says that an exclusion follows the name of a folder and not the folder itself.

### Limits

- The note blocks nothing. Search, refresh and agents continue. Excluded build folders such as `target` disappear often, so the note stays quiet and makes no claim that content was exposed.
- A path that cannot be checked, for example on a disconnected drive, is not reported as missing.
- AIRK never changes or removes the exclusion. If the path returns, the note goes away and the exclusion applies again.
- No stored format changes.

### Acceptance

- A test repeats the report for a folder exclusion and for a group, and fails before the fix.
- Tests cover a returned folder, a removed build folder, an excluded file, a disconnected drive and a second source folder.
- The owner sees pictures of every changed screen.

## F7: More issues from the public feedback

**Owner decision, 25 December 2026,** after an evaluation of issues #17 to #23: fix or partly fix six of them in 1.10.3. [#22](https://github.com/iokaio/airk-feedback/issues/22) (a folder stayed locked after it was removed) stays open. It was seen once, the reporter could not repeat it, and no cause was found. The causes below come from reading the source and still need a failing test.

| Issue | Problem and cause | Result in 1.10.3 | Later |
| --- | --- | --- | --- |
| [#19](https://github.com/iokaio/airk-feedback/issues/19) | One locked file fails the refresh of the whole folder. After three failures automatic updates stay off until a refresh by hand succeeds, and nothing names the file | [Decision 199](../workbench-v2/decisions.md#decision-199--a-file-that-is-in-use-does-not-stop-a-folder): the other files are indexed, the file is named, and AIRK keeps trying | |
| [#20](https://github.com/iokaio/airk-feedback/issues/20) | **Copy location** copies a path that starts with `\\?\` | The normal path, for network folders too, wherever a location is shown or copied | |
| [#21](https://github.com/iokaio/airk-feedback/issues/21) | Links to folders and files are skipped, and nothing counts them | Links are still not followed. Admin, the CLI and JSON say how many were skipped, and name some of them | |
| [#18](https://github.com/iokaio/airk-feedback/issues/18) | Text files that are not UTF-8 are skipped. Only the JSON output names them | The normal output and Admin name the files and say how to fix them, such as saving the file as UTF-8 | Reading UTF-16, then ANSI |
| [#23](https://github.com/iokaio/airk-feedback/issues/23) | Map change does not find callers that import a function under another name, and still says that coverage is complete | When the selection holds a renamed import of the target that AIRK can see, Map change says that uses under the other name are not followed, and does not claim complete coverage | Following renamed imports |
| [#17](https://github.com/iokaio/airk-feedback/issues/17) | Setup shows nothing while it checks the shortcut name | The same "please wait" page as the next step. Writer: the F5 pair | |

### Acceptance

- Each issue has a test that fails before the fix and repeats the reported steps.
- CLI, Admin, Workbench, VS Code, JSON and agent replies agree where they show the same fact.
- Changes to service replies or stored data are proposed first and decided by the coordinator. Ranking and the order of results do not change.
- The owner sees pictures of every changed screen.

**Screens approved.** On 25 December 2026 the owner approved the four screens of the first batch (issues 18 and 20): Folders, Add folder, Diagnostics and the refresh review in Workbench. The same day the owner approved the three screens for issue 19: Folders in Admin, and Find and Details in Workbench. The owner also approved the four screens for issues 21 and 23: skipped links in Folders, in the review of a new folder and in Find, and the note about a renamed import in Map change.

## Before a release

[Before a release PR](../../../CONTRIBUTING.md#before-a-release-pr) applies to the final commit. The version becomes 1.10.3 just before the first installer is built. The owner's hand check includes adding that folder again as a new folder without a saved exclusion.

## F8: Folders that are not worth indexing

The owner asked for this on 25 December 2026: "There could be several sub folders that need to be excluded because they don't contain content worth indexing even if they're not too big. We need to intelligently discover that and exclude those sub folders, allowing users to override and include them later."

AIRK already skips six folder names, such as `node_modules` and `target`, and follows the ignore files. This fix adds a judgment by content, also for a source folder that is within every limit.

Rules for the design:

1. The judgment is made on the computer itself, without a model or network. It has a fixed bound, and the same folder always gives the same answer.
2. An ordinary name such as `output` or `backup` is not enough evidence. Without good evidence, the folder is indexed.
3. Each folder left out shows a plain reason, separate from "too large", in the review, Admin, the CLI status and the agent status.
4. The user can keep a folder in the review, or include it again later with one action. AIRK then does not leave it out for this reason again.
5. For folders that an older version already indexed, AIRK only suggests it. The owner decided this on 25 December 2026. Decision 201 names the one exception.

[Decision 201](../workbench-v2/decisions.md#decision-201--airk-finds-large-folders-at-every-level-and-leaves-out-generated-files) holds the rule and its evidence. The stored form follows before it is built. The owner approves the screens.

## F9: A group with many folders cannot be searched

The tests of the joined code found this on 26 December 2026. It is older than 1.10.3. The owner decided the same day to correct it in this release.

### What goes wrong

AIRK keeps a worker for each folder that it reads, and the number of workers depends on the memory of the computer: 2 below 30 GB, 4 at 32 GB, and 8 at 64 GB or more. A worker that has finished keeps its place for 15 seconds. A read of a group asks one folder after the other, and the next folder gives up after about 11 seconds. So a search or an overview of a group with more folders than places gives no result at all, for the user and for agents. Trying again does not help. `airk index status` ends after the first folders, and Admin shows "Unknown" for the others for about half a minute.

### Result

A worker that has nothing to do leaves its place as soon as another folder waits for one. The number of places and their memory limit stay the same.

### Acceptance

- With 2 places and three folders, and with 8 places and ten folders, search, overview and status of the group answer completely, for the user and for agents, also several times in a row.
- A worker with an open connection, a running or waiting job, or a read that is just starting never leaves for this reason. No read is lost or answered twice.
- If nobody waits, a worker stays for 15 seconds as before.
- Two large groups that are read at the same time both finish, or the refusal says truthfully what the user can do.
- The limits of memory and places hold at every moment.

## Qualification on 26 December 2026

### Found by real runs and corrected

The signed installer was run on the owner's computer from 1.10.2 before the owner's own check. That showed faults which the automated tests had not:

- **The end of Setup.** An upgrade ended with "The system cannot find the file specified", the cleanup report was never written, and the window after a full removal crashed. The closing steps now use the request that Setup keeps.
- **A busy index.** An index in use made Setup advise the user to restore or move the settings database. Setup now waits up to five seconds, then says that AIRK is in use and what to do.
- **Setup's own folder.** The started service kept Setup's folder as its working directory, so Setup could not delete it. The service now starts in a neutral directory.
- **A busy registry.** If the service database was in use while AIRK saved a folder change, all folder reads were refused until the service restarted, and an oversized folder was not adjusted. Reads now open again by themselves, each write has its own waiting time, and an adjustment that was due before a restart is made after it. The worker confirmation of a stopped worker had a related gap.

### Checks on the final code

| Where | Result |
| --- | --- |
| Windows | Clippy, 2,596 Rust tests of the changed packages, 1,389 script tests, 5 compiled Setup scenarios. The complete suites passed on earlier commits of the same day. |
| Linux, container with 2 processors and 7 GB | Clippy and 5,168 tests of all twelve packages. Tests that the container file system prevents ran separately. |
| macOS on Apple silicon | Clippy and 1,547 tests of the changed packages. The complete suites passed on an earlier commit of the same day. |
| Signed Setup on Windows | A repair, a full removal, and an upgrade from 1.10.2 while three folders were being indexed. Folders, exclusions and settings stayed the same. |
| A real folder above 4 GiB | AIRK left out the generated files by itself and completed the index in about six minutes when the computer was otherwise quiet. |

Not run: a signed installer on Linux and macOS before the release build, WSL, and a physical Intel Mac.

### For 1.10.4

[Decision 203](../workbench-v2/decisions.md#decision-203--what-1103-leaves-for-1104) lists the planned items. The qualification added these:

- Say "try again" when a read meets a folder change that is being saved.
- Let **Install** work again in the same Setup window after a refusal, and delete the folder of a setup that was continued.
- Leave AIRK's own files, such as `rk.cmd`, out of the list of unlisted files. Show progress between the removal question and its report. Speed up the first cleanup of many old folders.
- The review measured a folder of 110,000 files on a busy disk in more than its 25 seconds. A second look is much faster.
