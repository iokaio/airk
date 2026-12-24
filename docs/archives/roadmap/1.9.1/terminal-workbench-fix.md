# Make the terminal Workbench and its launch commands usable on first try

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: remediation plan written on 13 December 2026 for 1.9.1, from the seven-agent UI audit. No code has changed. The owner approves the fix before work starts.

**Owner decision, 13 December 2026, from the simplification review ([README](README.md#owner-choices-between-this-plan-and-the-simplification-proposal-13-december-2026)):** Choice 8: Terminal Actions entries that cannot act yet stay listed with a reason (item #1's rule). S-165 is rejected; S-164's grouping still applies. Choice 9: The terminal header strip becomes a plain "[project] / [view]" label; F1 and typed commands switch views. #19 does not make it navigable. Where this overrides the plan below, the decision wins.

This note covers the console opened by `airk workbench`, the browser helper started by `airk workbench --web`, `airk open`, and the `airk workbench send` subcommand. Code is in `crates/airkctl/src/cli/workbench/` and `crates/airkctl/src/workbench/`.

## What the user sees

- **Keys work against expectation.** The help line says "Type a command and press F2. Enter previews text as a draft." A user who types `/search foo` and presses Enter gets an outgoing-turn preview of the text "/search foo". **Ctrl+C** with no turn running prints "There is no active turn to stop." and does not exit; only **F10** or `/exit` + F2 leaves. On laptops F2 and F10 often need the Fn key.
- **The header looks like tabs.** "[Search]   Chat   Sub-agents   Records   Help" is drawn like a tab strip, but Tab, arrows and the mouse do nothing to it.
- **Pasting on Windows** a multi-line diff (as `/impact` suggests) is unconfirmed to work: the console has no paste event on Windows, so each pasted line break is likely read as Enter.
- **Only the end of the draft is visible.** The input line shows the tail of the last line of a multi-line draft.
- **Project picker.** Typing an invalid number and pressing F2 clears the entry with no message; Enter with text typed does nothing. (The empty-picker message is covered in [project-spaces-and-terminology-fix.md](project-spaces-and-terminology-fix.md).)
- **`airk workbench --web`** fails with one sentence for every cause: "Could not register a local Workbench helper. Open from a catalog project or name it with --project." On success it opens the browser and prints nothing; the terminal looks frozen, and closing it silently breaks browser agent chat.
- **`airk open`** prints nothing on success and lands on **Indexes and sources**. When the desktop cannot open the URL it says "the desktop could not open the AIRK Admin bookmark" and nothing else.
- **`airk workbench send --preview-file …`** is listed in help but always fails with "The host has not admitted a live terminal owner. A local preview grants no Send authority."
- **Commands are hard to find.** About 55 slash commands; the palette summary hides several draft options, and some console-only features are not mentioned anywhere in the graphical surfaces.

## Causes

### Keys: Enter, F2 and Ctrl+C

- `live.rs:733-745`: Enter on an empty input with a highlighted choice runs that choice; any other Enter becomes `Input::Preview`, which moves the input into the draft prompt. Slash commands run only on `Input::Command`, which is **F2** (`terminal/windows.rs:230`; `\x1bOQ` and friends in `terminal/keys.rs:207`). The comment at `windows.rs:228-229` gives the reason: function keys have no text form, so pasted text cannot trigger a command or approval. That safety goal is valid; the cost is that the common key does the uncommon thing.
- **Ctrl+C** is `Input::Stop` (`windows.rs:241`, `keys.rs:169`), which runs `/stop` (`live.rs:816-818`). With no active turn, `stop()` returns "There is no active turn to stop." (`live.rs:2002-2007`). Disconnected, the same key quits (`terminal.rs:41`). The key's meaning changes with connection state.
- `project.rs:134` and `live.rs:81` describe the scheme, but there is no persistent footer of keys.

### Header strip

`layout.rs:243-251` draws the strip from the current view name. `windows.rs:221-242` maps no Tab or Left/Right key, and mouse input is not enabled. The strip is a view indicator styled like navigation.

### Windows paste

`Input::Paste` exists only under `#[cfg(any(unix, test))]` (`terminal.rs:68-69`, `83-91`, `156-160`). On Windows the console is read as key events with line input, echo, processed input, quick edit and VT input disabled (`windows.rs:124-132`). Terminal-side paste therefore arrives as individual key events; a pasted line break arrives as `VK_RETURN`, which is Enter, which previews the partial text. This is a reading of the code; the actual behaviour in Windows Terminal and conhost is unconfirmed and needs a manual check. AGY-CLI-07 says paste is "non-functional"; characters do arrive, so the likely failure is the line-break case, not all paste.

### Multi-line draft display

`layout.rs:277-279` renders only `input.rsplit('\n').next()`, fitted to the width from its end. `edit_text` (`terminal.rs:76-94`) appends and pops at the end only; there is no cursor movement. At `INPUT_LIMIT` (64 KiB) further characters are silently dropped.

### Project picker input

F2 takes the entry (`project.rs:105-106`); a non-number, an out-of-range number or "next" without a next page falls through with no output (`107-120`). Enter with text typed matches no arm (`100`) and is ignored. The empty-catalog text and the "no default read indexes" refusal (`project.rs:127-135`, `live.rs:358-363`) are covered in [project-spaces-and-terminology-fix.md](project-spaces-and-terminology-fix.md).

### `airk workbench --web`

`open_browser` (`workbench/host/browser.rs:20-102`) can fail at the endpoint read (service stopped or not installed), the Health request, helper registration ("Workbench helper registration refused", for example no project or an unknown one), the listener identity check, or the desktop launch inside `serve`. Except for the Linux peer-proof case, `cli/workbench.rs:368-384` maps every `Err(_)` to the single sentence above and drops the cause, though most errors already carry a code (`anyhow!(error.code)`). On success the helper takes the current directory as the agent working folder (`browser.rs:44-48`), opens `/admin/spaces/<project>/workbench/compose`, and blocks in `serve` with no output.

### `airk open`

- `PAGES` (`crates/airkctl/src/admin.rs:14-28`) has 13 pages and no `agent-settings`. clap rejects an unknown `--page` with its list of valid values (`cli.rs:303`, `value_parser = crate::admin::PAGES`), so AGY-CLI-08's claim that `--page agent-settings` silently falls back is wrong; it is refused. With no `--page`, `bookmark()` opens `index-library` (`admin.rs:44-46`).
- Success prints nothing (`cli.rs:3630-3631`). Desktop failure returns "the desktop could not open the AIRK Admin bookmark" (`admin.rs:147-148`), with no URL and no mention of `airk admin url`, which prints the bookmark (`cli.rs:1895-1913`).

### `airk workbench send`

`Send` is a visible subcommand documented as "Send a reviewed preview using a verified live terminal owner." (`workbench.rs:141-145`). `run` drops `preview_file` and always returns `owner_unavailable` (`cli/workbench.rs:77-80`, `chat.rs:24-30`). The refusal is deliberate (a local preview must not grant Send authority, tested by `workbench_preview_file_cannot_supply_send_authority`), but the subcommand and message do not say how to send.

### Command discoverability

`console_commands()` (`live.rs:137-150`) lists `COMMANDS` and collapses the draft commands from `draft::COMMANDS` to `/draft show`, `/context list`, `/history list` and `/skill list`, hiding budget, trim, edit, keep/exclude/undo and base on/off. Several console features (`/subagents on|off`, `/read-document`, `/map`, `/tests`, `/related`, `/scoring on|off`, `/case open`) have no equivalent in the same place in the graphical Workbench, and neither side says so.

### Draft evidence messages

The `/evidence add` and `/evidence trim` message problems (SOL-041, SOL-042) are covered in [context-briefs-conflicts-fix.md](context-briefs-conflicts-fix.md).

## Proposed fix

1. **Enter runs slash commands.** In `live.rs`, when Enter is pressed and the input starts with `/` and arrived by typing (not as part of a paste burst), treat it as `Input::Command`. Plain text with Enter still previews. Keep F2 as an alternative. On Unix, bracketed paste already separates pasted text; on Windows, see step 4. Keep `SEND <n>` confirmation unchanged.
2. **Ctrl+C exits when idle.** With no active turn, the first Ctrl+C shows "Press Ctrl+C again to exit"; a second within two seconds exits. With a turn running, Ctrl+C stops it as now. Make the disconnected path use the same rule. Add **Ctrl+Q** as a quit key alongside F10 for keyboards where F10 is awkward.
3. **Persistent key footer.** Show "Enter: run /command or preview text · F5 preview · Ctrl+C stop/exit · F1 commands" in the footer in every view. Print a five-line getting-started block on first open: `/search`, `/excerpt`, `/evidence add`, `/preview`, `/send`.
4. **Windows paste.** Detect a paste burst on Windows (several key events queued in one read with no key-up gaps) and convert it to `Input::Paste`, so line breaks become newlines and never Enter. Confirm the current behaviour manually in Windows Terminal and conhost first; record it in the ledger.
5. **Header strip.** Either make it navigable (Tab and Shift+Tab cycle Search, Chat, Sub-agents, Records, Help, and the bracketed item is the current view) or restyle it as a plain "View: Search" label. Recommendation: make it navigable on both `windows.rs` and `keys.rs`.
6. **Multi-line draft.** Render up to three lines of the input plus "(N lines, F5 to review)" and show a visible notice when the 64 KiB limit drops characters. Cursor movement is a separate, larger change; defer unless the owner wants it in 1.9.1.
7. **Empty project picker.** See [project-spaces-and-terminology-fix.md](project-spaces-and-terminology-fix.md).
8. **Picker input feedback.** On an invalid entry print "No project numbered N. Type a number from 1 to M." or "There is no next page." Let Enter with a typed number open that project.
9. **`--web` errors.** Match the error codes in `cli/workbench.rs:368-384` and print a specific line for each: service not running (with `airk service start`), no project (list projects with IDs and say `--project <id>`), registration refused (the service's reason), desktop launch failed (print the URL to open by hand). If exactly one project exists, open it.
10. **`--web` success banner.** (The helper-lifetime wording is also in [agent-chat-readiness-fix.md](agent-chat-readiness-fix.md); use one text.) Before `serve`, print to stderr: "Workbench is open in your browser for <project>. Agent working folder: <cwd>. Keep this terminal open while you use agent chat; press Ctrl+C to stop."
11. **`airk open`.** Print the opened URL on success. On desktop failure, print the URL and "Open it in a browser, or run `airk admin url` to print it again." Add `agent-settings` to `PAGES` if the owner wants it bookmarkable. The default landing page follows the Overview decision in [browser-management-pages-fix.md](browser-management-pages-fix.md).
12. **`send` subcommand.** Hide it from help (`#[command(hide = true)]`) and append to `owner_unavailable`: "Run `airk workbench`, then use /preview and /send to send a reviewed turn." Keep the refusal and its test.
13. **Discoverability.** List every draft option in the palette summary. Publish a console/graphical parity table in the bundled Help, and in the graphical Workbench mark features that are terminal-only.

## Tests

- Unit tests in `chat/live/tests.rs`: Enter on `/search x` runs the command; Enter on plain text previews; a pasted `/send` line does not run.
- Unit tests for Ctrl+C: idle double press exits; single press during a turn stops it; disconnected behaves the same.
- `keys.rs` and `windows.rs` tests for Tab navigation and the Windows paste-burst detector.
- `project.rs` tests: invalid entries print a reason; Enter with a typed number opens that project.
- `cli/workbench.rs` tests: each `open_browser` failure code maps to its own message; the success banner is written to stderr.
- A clap test that `airk workbench send` is hidden and still refuses.
- A manual Windows check of multi-line paste in Windows Terminal and conhost, recorded in the ledger.

## Owner decisions

1. Whether Enter may run slash commands (recommended), given the paste-safety reason for F2.
2. Whether the header strip becomes navigable or a plain label.
3. Whether cursor movement in the input line is in scope for 1.9.1.

## Findings covered

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| AGY-CLI-01 | Antigravity | blocker | Enter previews typed slash commands; only F2 runs them |
| AGY-CLI-02 | Antigravity | blocker | Ctrl+C stops instead of exiting; meaning flips when disconnected |
| AGY-CLI-03 | Antigravity | blocker | --web swallows every error and prints nothing on success |
| ASTRA-041 | Astra | major | Unrelated --web failures all suggest choosing a project |
| SOL-043 | Sol | major | Browser or helper failure reported as one sentence |
| grok-024 | Grok | major | --web should open the only project or the picker |
| AGY-CLI-06 | Antigravity | major | Header tab strip is decorative |
| AGY-CLI-07 | Antigravity | major | No paste event or cursor editing on Windows; one-line input display |
| OPUS-044 | Opus | minor | Input model: F2 runs, Enter previews, F10 exits |
| grok-033 | Grok | minor | Command help is easy to miss; no getting-started text |
| fable-TRM-03 | Fable | minor | --web refusal does not list projects or IDs |
| AGY-CLI-08 | Antigravity | minor | airk open prints nothing and lands on index-library; PAGES lacks agent-settings |
| ASTRA-042 | Astra | minor | Desktop launch failure has no fallback |
| ASTRA-014 | Astra | minor | Invalid picker entries disappear without feedback |
| SOL-039 | Sol | minor | Invalid project input clears without guidance |
| ASTRA-043 | Astra | minor | Only the draft tail is shown; overflow silently dropped |
| ASTRA-044 | Astra | minor | Palette hides most draft options |
| fable-TRM-02 | Fable | minor | Console and graphical feature sets differ with no parity table |
| AGY-CLI-09 | Antigravity | minor | Public send subcommand always refuses |
| grok-015 | Grok | minor | send refusal does not say how to get a live owner |
