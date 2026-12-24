# End every installer with a clear next step

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: remediation plan written on 13 December 2026 for 1.9.1, from the seven-agent UI audit. No code has changed. The owner approves the fix before work starts.

## What the user sees

**Windows.** Setup walks through licence, program folder, "AIRK data locations", "CLI shortcut", "Earlier AIRK installations" and progress. It ends on Inno Setup's stock finish page. That page has nothing to tick, no next step, and no reminder that `airk` works only in a new terminal. The Start menu gets one entry, **AIRK Admin** ("Open the AIRK admin pages in your browser"). It opens the browser on Indexes and sources, not on a setup page. There is no Workbench entry, and the product's pages call the same thing "AIRK Management".

**Fresh Windows install.** Even when no earlier AIRK exists, the wizard shows a page titled "Earlier AIRK installations", subtitled "Review what this installation changes before anything is changed", with a read-only box of plan text. The acknowledgement checkbox is hidden, but the title suggests something is about to be removed.

**macOS and Linux.** The scripts end with lines such as:

```
Canonical CLI: /home/u/.local/lib/airk-service/bin/airk
If these commands are not found, add ~/.local/bin to PATH; no profile was edited.
For this shell: export PATH="$HOME/.local/bin:$PATH"
AIRK Service 1.9.0 is installed. Use the canonical CLI path above with the open command
```

The Linux last line has no full stop and does not say what `open` does. macOS ends with "…with service status or service start." Neither names indexing, the Workbench or the VS Code extension. When `~/.local/bin` does not exist, the script creates no link and prints "airk is … (add its folder to PATH yourself…)", then tells the user to add `~/.local/bin` to PATH anyway. That folder still has no `airk` in it.

**Package READMEs.** The macOS and Linux `README.txt` files first say "Every earlier AIRK installation is stopped and removed with its indexes, which must be rebuilt". A few paragraphs later they say "Running … again repairs or upgrades the installation in place and keeps the indexes." Their first line reads `AIRK Service 1.9.0 â€" Linux x86-64` (or `… macOS …`), with a garbled dash.

## Causes

### Windows finish page and shortcut

- `installers/windows/airk-service.iss` has `[Setup]`, `[Dirs]`, `[Files]`, `[Icons]` and `[Code]` sections, and no `[Run]` section. So the finish page has no post-install option.
- `CurPageChanged` (lines 1037-1045) changes `FinishedLabel` only when `FinalizationFailed`. On success the stock text stays.
- `[Icons]` (line 71) creates only `{userprograms}\AIRK Admin`, running `airk.exe open`.
- `airk open` with no `--page` opens `index-library` (`crates/airkctl/src/admin.rs:42-45`). That is the Indexes and sources page with the project picker on top. It is not Overview, so fable-INS-01's statement that the shortcut lands on Overview is wrong.
- The shortcut runs the console program `airk.exe` directly, so a console window probably flashes. This is unconfirmed; check it on the installed build.
- The note that open terminals keep their old PATH is only in `installers/windows/README.md:16-19`.

### The disclosure page on a fresh install

`ShouldSkipPage` (lines 851-856) skips `DisclosurePage` only for a recovery operation. `LoadPlan` sets `NeedsAcknowledgement` (line 520), and `NextButtonClick` hides the checkbox when it is false (line 1029). The page title "Earlier AIRK installations" (line 955) is fixed.

The page is also the plan review page for upgrade and repair: "The GUI shows the same plan on its review page" (`installers/CONTRACT.md:66`). So it should be retitled, not skipped.

### macOS and Linux finish text

`installers/linux/install.sh.in:409-434` and `installers/macos/Install AIRK.command.in:360-384`:

- The link is created only when `~/.local/bin` already exists and is not a link (line 414 and line 364).
- The two PATH lines (Linux 432-433, macOS 382-383) are printed unconditionally.
- The closing sentence is hard-coded (Linux 434, macOS 384).

### README contradictions and mojibake

- `installers/linux/README.txt.in:28-34` and `installers/macos/README.txt.in:7-14` describe the reset as applying to every earlier installation. The scripts ask for consent only when the native plan reports `"removed":true` (`install.sh.in:356`, `Install AIRK.command.in:305`). A current-format installation is upgraded or repaired in place and keeps its indexes (`installers/CONTRACT.md:53-66`). The later sentences (Linux 56-57, macOS 34-35) are the correct ones.
- Line 1 of both templates holds the bytes `C3 A2 E2 82 AC E2 80 9D`. That is an em dash encoded as UTF-8, read as Windows-1252, then encoded again.

### Uninstaller hook clients

`MaintainHookEntries` (lines 440-445) calls `airk agents hooks <action> --client` for `claude`, `codex` and `copilot`.

AGY-IN-05 says this leaves other agents' hooks behind. That is wrong. These are the only hook clients that exist: `HookClient` in `crates/airk-core/src/agent_assist/hook.rs:43-47` has `ClaudeCode`, `Codex` and `Copilot`, and the CLI accepts only those three (`crates/airkctl/src/cli.rs:416-419`). The per-client calls are deliberate, so the setup log names a refused edit (`agents/manage.rs:343`). The real risk is that the Pascal list drifts when a client is added.

### "AIRK Admin" naming

User-visible strings still say Admin:

- the Start-menu shortcut and its comment (`airk-service.iss:71`);
- "AIRK admin Storage page" on the data-locations page (line 917);
- the VS Code command **Open AIRK Admin** (`packages/vscode/package.json:260`), shown as "AIRK: Open AIRK Admin";
- the walkthrough description (`package.json:138`);
- CLI messages: "AIRK Admin is not opened over SSH…" (`crates/airkctl/src/admin.rs:89`) and "the desktop could not open the AIRK Admin bookmark" (line 148);
- the CLI help for `airk admin` (`cli.rs:199`, `cli.rs:289`);
- the extension error "AIRK Admin cannot open this page" (`packages/vscode/src/airkctl/features/adminOpener.ts:19`);
- the feature label "Open AIRK Admin" (`packages/vscode/src/airkctl/version.ts:27`).

The browser title, the VS Code panels and the docs say "AIRK Management".

## Proposed fix

1. **Windows finish page.** Add a `[Run]` entry:

   ```
   Filename: "{app}\bin\airk.exe"; Parameters: "open --page overview"; Description: "Open AIRK Management to add your first folder"; Flags: postinstall nowait skipifsilent runhidden; Check: SetupSucceeded
   ```

   `SetupSucceeded` is a new `[Code]` function that returns `not FinalizationFailed` (a `Check` must name a function, not a variable). It is ticked by default, never runs for silent installs, and runs as the installing user (`PrivilegesRequired=lowest`). In `CurPageChanged`, on success, set `FinishedLabel` to three short lines:
   - "AIRK Service is installed and running."
   - "Next: add a folder to index in AIRK Management, then search it in the Workbench. For VS Code, install the AIRK extension from the Marketplace."
   - "Open a new terminal to use `airk` (and `<alias>` when one was chosen)."

   Overview carries the setup checklist from [setup-readiness-and-first-run.md](setup-readiness-and-first-run.md).
2. **Start-menu shortcuts.** Rename the shortcut to **AIRK Management** with the comment "Open AIRK Management in your browser". If the console flash is confirmed, set the shortcut to start minimised (`[Icons]` has no hidden flag); a windowless launcher is a larger change and is not proposed for 1.9.1. A second shortcut, **AIRK Workbench**, needs a route that does not require a project on the command line (see Owner decisions).
3. **Disclosure page.** When `NeedsAcknowledgement` is false, set the page caption to "Review the installation plan" and the description to "Setup has not changed anything yet. Check the folders below, then click Next." Keep "Earlier AIRK installations" and the checkbox only when a predecessor needs removal. Do not skip the page, because it is the upgrade review page.
4. **macOS and Linux finish text.** Replace the last four lines of both scripts with one block built from what actually happened:
   - If the link was created, or `airk` is already on PATH: "Next: run `airk open` to add your first folder."
   - Otherwise: print `export PATH="<folder that holds airk>:$PATH"` with the real folder, and the same next step using the full path. Print the `~/.local/bin` lines only when the link is in `~/.local/bin`.
   - Add one line each for the VS Code extension and for `airk workbench --web`.
   - macOS, when `login_consent_required` was reported: name the System Settings pane (General › Login Items on current macOS; confirm the exact name on the Mac Neo).

   Generate the block from the same template in both scripts so they do not drift.
5. **READMEs.** Rewrite the reset paragraph in both `README.txt.in` files. "Setup upgrades or repairs a current AIRK installation in place and keeps its indexes. If it finds an older installation it cannot upgrade, it shows what it will remove, including that installation's indexes, and asks before it proceeds; an unattended install then needs `--acknowledge-reset`." Replace the garbled first-line dash with `-` (ASCII), so the template cannot be mis-encoded again.
6. **Hook clients.** Keep the per-client calls. Add a packaging test that compares the three names in `MaintainHookEntries` with the `--client` value list in `cli.rs`, so adding a hook client fails the build until the installer is updated.
7. **Naming.** Replace "AIRK Admin" with "AIRK Management" in every user-visible string listed above. Rename the VS Code command to **Open Management in Browser** ([vscode-entry-points-fix.md](vscode-entry-points-fix.md)). Keep command IDs, the `airk admin` subcommand name and the `admin-launch/1` contract name.

## Tests

- An installer packaging test that the `.iss` has the `[Run]` entry with `postinstall`, `skipifsilent` and the failure check, and that the shortcut is named "AIRK Management".
- A Windows installed check on a clean profile: the finish page shows the ticked option and the next-step text; leaving it ticked opens Overview; a silent install opens nothing.
- A Windows installed check, fresh install: the plan page is titled "Review the installation plan" with no checkbox. With a predecessor fixture it is titled "Earlier AIRK installations" with the checkbox.
- A shell test for both Unix scripts, with and without `~/.local/bin`: the printed PATH advice names the folder that actually holds `airk`.
- A byte check that both `README.txt.in` first lines are ASCII or valid single-encoded UTF-8.
- The hook-client comparison test from step 6.
- A string sweep test: no user-visible "AIRK Admin" in `packages/`, `installers/` or CLI messages.

## Owner decisions

1. **Workbench shortcut.** `airk workbench --web` needs a project and takes the current directory as the agent's working folder, so it does not suit a Start-menu shortcut. Choose one:
   - (a) Add a `workbench` page to `airk open` (`admin.rs` `PAGES` and `admin_contract/local.rs`). It applies the sidebar rule from [management-workbench-navigation-fix.md](management-workbench-navigation-fix.md): one project opens its Workbench, several open the picker. This is a small route-contract change.
   - (b) Ship only the Management shortcut. Management then links to the Workbench.

   Recommended: (b) for 1.9.1, (a) later.
2. **Create `~/.local/bin`.** Should interactive Unix installs offer to create `~/.local/bin` so the link can be made? The installers currently create nothing outside their own folders, so the proposal keeps that and prints the exact PATH line instead.
3. **Uninstall leaving files in use.** grok-023 also notes the known 1.9 uninstall file-in-use issue. It is tracked in `docs/campaigns/workbench-v2/known-issues.md` and is not part of this UI fix unless the owner adds it.

## Findings covered

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| COP-B01 | Copilot | blocker | Windows setup ends at "installed" with no first useful action |
| AGY-IN-01 | Antigravity | blocker | None of the three installers gives first-run guidance; Linux line lacks a full stop |
| grok-002 | Grok | blocker | Only an "AIRK Admin" Start-menu shortcut; no Workbench, extension or next-step guidance |
| ASTRA-045 | Astra | major | Each platform's install handoff differs and none leads to a first index |
| SOL-044 | Sol | major | Windows finish logic handles only the recovery label; no first-run launch |
| fable-INS-01 | Fable | major | No `[Run]` section; finish text changed only on failure; one shortcut, no Workbench |
| OPUS-046 | Opus | major | One "AIRK Admin" shortcut, no finish-page next steps, no launch after install |
| grok-023 | Grok | major | Wizard pages reviewed; finish needs next steps; uninstall file-in-use is a known issue |
| AGY-IN-02 | Antigravity | major | "Earlier AIRK installations" page shown on a fresh install |
| AGY-IN-03 | Antigravity | major | `~/.local/bin` link made only if the folder exists, yet PATH advice always names it |
| AGY-IN-04 | Antigravity | major | The new-terminal PATH caveat is only in the README, not on the finish page |
| ASTRA-015 | Astra | major | Package READMEs say indexes are removed, then that reinstall keeps them |
| grok-035 | Grok | major | Unix installers print no next steps; macOS consent message does not name the settings pane |
| SOL-045 | Sol | minor | Unix finish commands vary and give generic `~/.local/bin` advice even when no link was made |
| AGY-IN-05 | Antigravity | minor | Uninstaller hook list is hand-written (its claim that other agents' hooks are left behind is wrong) |
| fable-INS-02 | Fable | minor | "AIRK Admin" in the shortcut, a VS Code command, the walkthrough and CLI errors |
| AGY-IN-07 | Antigravity | cosmetic | Mojibake dash on line 1 of both `README.txt.in` templates |
