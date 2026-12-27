# AIRK 1.10.4 plan

**Branch:** `fix/1.10.4-fixes`, from `main` at `b9d86585f`. **Started:** 26 December 2026.

AIRK 1.10.4 is a fix release. It begins with five reports from a newcomer who installed AIRK 1.10.2 on a Mac. More reports may join. Each gets its own section, acceptance checks and status row before work starts.

**Goal of the owner, 26 December 2026:** get it ready, then decide together when to push and publish.

**Authority.** The branch, the plan, local commits and tests on the Mac Neo are authorized. So is sending reviewed test candidates of the Mac installer to Apple for notarization. A push, pull request, merge, tag, release or publication each needs a new yes. The owner sees new and changed screens and texts before the branch counts as ready.

## Status

GPT-6.3 Astra and Fable 5.2 investigated the reports, tried solutions and checked each other. They do not write the final code. GPT-6.2 Sol writes and Opus 5.6 reviews.

| Fix | Report | Subject | Pair | State |
| --- | --- | --- | --- | --- |
| G1 | [#25](https://github.com/iokaio/airk-feedback/issues/25) | macOS blocks the installer | 1 | The app works on the Mac Neo. Its window is being reworked, and five findings of the review are being corrected |
| G2 | [#26](https://github.com/iokaio/airk-feedback/issues/26) | `airk` is not found in new Terminal windows | 1 | Committed. Accepted by its reviewer and by the owner. An installation from the finished image is open |
| G3 | Found in the tests | Removal succeeds and then says that it was refused | 1 | Committed and accepted by its reviewer. The removal on a Mac and on Linux is open |
| G4 | [#27](https://github.com/iokaio/airk-feedback/issues/27) | **Copy location** gives no confirmation | 2 | Committed. Accepted by its reviewer; the owner approved the pictures and words. The installed check is open |
| G5 | [#28](https://github.com/iokaio/airk-feedback/issues/28) | "Unknown" after a refresh | 2 | Committed. Accepted by its reviewer; the owner approved the pictures and words. The installed check is open |
| G6 | [#29](https://github.com/iokaio/airk-feedback/issues/29) | A refresh does not say what it did | 2 | Committed. Accepted by its reviewer; the owner approved the pictures and words. The installed check is open. The Map change part was fixed in 1.10.3 |
| G7 | Every 1.10 release so far | The Marketplace check fails although the release succeeds | 2 | Committed. Accepted by its reviewer. The next publication will show it at work |
| G8 | Seen on 26 December 2026 | On the downloads page it is easy to take the installer for the wrong system | 2 | Committed. Accepted by its reviewer after small corrections. The answer of the owner to the pictures is open |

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

## Before a release

[Before a release PR](../../../CONTRIBUTING.md#before-a-release-pr) applies to the final commit. In addition a new user's path is run on the Mac Neo with the signed candidate: a new installation, an update from 1.10.3, a repair and a removal. The owner opens the candidate once in Finder.
