# Windows Workbench review captures

The ignored `combined_reads::ui_review::capture_ui_review` test starts a disposable I4 service, seeds a fictional catalog, and opens the installed fixture client. Project 2 has a ready default index containing `wb_probe`. The test requests one short-lived browser entry and shuts down the service after the captures. No provider turn is required.

Use the pinned Windows toolchain, Node, Python with pywin32, and a local copy of Visual Studio Code. Set `TEMP` and `TMP` to a private directory in this worktree. Build the Admin bundle and compile the extension through the normal package scripts. From the repository root, stage the compiled editor using `python -B scripts/package-extension.py --stage-only --output artifacts/ui-review-editor`. This uses the release manifest and import checks.

Build matching `airkctl` and `airk-cli` binaries, with `test-i4-fixture` on the service. Set `AIRK_TEST_I4_AIRKCTL` to the resulting `airk.exe`, `AIRK_TEST_UI_NODE` to the pinned Node executable and `AIRK_UI_REVIEW_EDITOR` to the private Code executable. Run the ignored integration test from the repository root.

```powershell
cargo test -p airk-cli --no-default-features --features test-i4-fixture --test combined_reads --locked --offline --timings -- --exact combined_reads::ui_review::capture_ui_review --ignored --nocapture
```

Set `AIRK_UI_REVIEW_ADMIN_DESTINATIONS=1` for the focused Admin run. It captures the Records chooser and Local scoring status, checks the operations each page requested, and follows the project link to Local scoring. Windows OCR and the rendered text audit cover both public screenshots.

The Edge driver opens authenticated Admin and project pages and checks that browser Search returns the fixture symbol. The Code driver opens two contributed commands in the verified stage using an isolated extension directory, user data and a disabled native execution setting. The editor captures cover rendering and recovery before connection to a native scope. The console driver exercises both entry forms, project selection, the command list, indexed search and a numbered passage read in four separate Win32 consoles. The console regression requires a selectable native result and a numbered read returning the indexed hit.

Private PNGs and terminal text land in a fresh `temp/wb-final-ui-review/captures-*` directory on each run. The driver prints its path after the browser, editor and console have returned successfully. Inspect them before copying the selected captures to the public inventory. The owning sources are [the I4 review test](../../crates/airk-cli/tests/combined_reads/ui_review.rs), [the shared browser harness](../../packages/ui/test/browserHarness.mjs) and [the editor DOM driver](../editor-ui.cjs).

## Public display paths

The browser saves its original view under the batch’s ignored `raw` directory. Before taking the public PNG, its capture driver replaces the two known fixture directory prefixes in display text with the relative labels `fixture` and `installation`. Role-board captures also replace the exact path to the deterministic vendor test executable with `vendor-fixture.exe`. This leaves the input values, links, native requests, and installed product untouched. For the terminal scope frame, the driver reads the live cells, checks that the wrapped folder resolves to the selected fixture directory, and repaints that line with the equivalent relative label into a separate Win32 screen buffer at the original width. The public text is read back from those cells. Other frames retain their native text.

The final audit reads every public text frame. It runs local Windows OCR on all eight PNGs and independently checks the rendered text of all eight surfaces. It checks for the account name, host, absolute local paths, emails and common credential formats. The private batch retains the untouched observations and audit receipt. Only the public PNG and text roster belongs in the inventory.

The accepted visual baseline has a separate source in `docs/Workbench-v2/design/images2`. With the design renderer dependencies installed (Python, Pillow and the documented fonts), run `python scripts/ui-review/images2_inventory.py --check` from the repository root. The generator traces visible elements and requires the reconstructed pixels to match each of the fourteen accepted PNGs. Omit `--check` to regenerate the counts in the inventory and the companion ui-review-images2.md element tables. The element assessments describe the dated integration baseline.

For the search result and composer routes, the Edge capture stores the served HTML and asset bodies, rendered DOM, stylesheet rule count and computed geometry under the private batch's raw directory. The public captures use the same projection described above.

## Console publication and scope regression

With the same paired CLI, run the I4 test named console_refuses_stale_passages_after_live_publication_and_catalog_changes. Its Win32 driver, passage_revision.py, confirms Send with the disposable fixture vendor and compares the received attachment and admission receipt to the frozen preview. A second confirmation waits for a new publication and must refuse without admitting a turn. Later actions also check that publication and catalog changes invalidate the prior Search selection. Three non-ignored console tests also exercise Search, excerpt, attachment and continuation through an I1 endpoint with controlled observations.

## Workbench web role boards

The ignored capture_graphical_role_boards I4 test seeds the maintained role workspace and registers the local deterministic Claude Code and Codex fixture helpers. capture-parity.mjs opens the project routes in Edge and selects activities, sources, context and previews through the running application. AIRK_UI_REVIEW_BOARDS optionally selects comma-separated board numbers for a focused run. parity_pair.py puts the public observation beside the accepted PNG. Run audit.ps1 with -Boards on the capture batch before copying a pair.

Role captures select Ask before editing through the isolated project helper. The private raw directory also retains the source-outline observations used for the displayed titles. Only audited comparison PNGs are copied to the public parity directory.

Boards 02, 03, 13 and 14 exercise reviewer-entered drafts, a real prepared turn sent to the isolated deterministic client, and scoped indexed sources. The two decision boards save through the project record operation, navigate to Records, reopen the receipt with its details closed, and explicitly read the saved note. The client fixture replies only to the matching prompt with a frozen attachment containing the selected contract. The role driver reads the maintained fictional source files to include the cited SHA-256 values in the reviewer's note.

For decisions 62, 63 and 65, the role fixture installs the matched library test image as its own companion and starts that exact helper. Its private recorder connects to the real isolated service. Architect and writer capture checks require a Workbench process launch, a client-stream statement and the Workbench OS exit from their own click. The separate `registered_click_reads_only_its_live_recording_on_three_transports` I4 test also checks the content-free address and an unrelated recording session through the ordinary trail read.


Board 04 uses a separate I4 project fixture with two published indexes and one registered index that has never published. The Edge driver submits the query from the header, opens a returned source, and captures the service’s per-index coverage. It then opens the existing Payments spec index, requests indexing through Settings and returns to the retained query. After the progress panel becomes idle, the driver reads that submission’s exact job ID with the test CLI against the same private service. A later verification job can already occupy the progress panel. The other payout boards use the fully published fixture.

For boards 07, 08 and 10, set AIRK_TEST_UI_PYTHON to an absolute path to the local Python interpreter. The isolated fixture client runs the repository's six exporter checks in its own registered root after the browser sends the workbook and candidate. Board 07 uses its own disposable service because indexing the resulting log changes the catalog. The driver checks the published hash against the client report and verifies the saved review by reopening it. The QA worksheet selects both actual DOCX passages, and the retest review saves and reopens its hold with the two scoped citations.

For Workbench web board 11, select the serde_json rlib from the matched
worktree Cargo artifact receipt in `AIRK_UI_REVIEW_SERDE_JSON`. The private
I4 test compiles the patched role writer, runs the installed case witness
and passes the run reference and independently measured build and fixture
digests to the browser driver. The driver checks a missing run, a wrong
build, both output assertions, Decision save and separate note and receipt
disclosure through the project route.

For the decision 69 editor Send test, select board 06 with `AIRK_TEST_UI_SNAPSHOT_SEND=1` in the private editor I4 capture. The test sends an unchanged preview, publishes a new revision for one member, and checks that the second preview reports a warning before Send anyway. The deterministic client reports the exact attachment digest for both turns. The same journey refreshes the retained evidence and checks the snapshot badge and attachment digest.

For VS Code role captures, use the same `capture_graphical_role_boards` I4 fixture with `AIRK_TEST_UI_EDITOR_BOARDS=1`, `AIRK_UI_REVIEW_EDITOR` set to the Code executable, and `AIRK_UI_REVIEW_BOARDS=01,09`. Build the matching `airkctl` library test image with `test-support` and set `AIRK_TEST_WB_SCOPE_HOST_IMAGE` to that image. `capture-editor-boards.mjs` opens the three folders for the fictional Manuscript exports or Payout CSV project in a fresh editor profile for each board. `editor-fixture/extension.cjs` registers the production Workbench panel and selects the project through the production WindowScope. It launches the framed libtest child whose control root is the disposable I4 install. The W4 broker uses the deterministic owner in that install. Raw frames, rendered text and diagnostics belong to `temp/wb-vscode-parity/boards-*`. Audit those frames with `audit.ps1 -Boards` before using `parity_pair.py --host "Workbench VS Code"`.

For editor boards that send a deterministic fixture turn, set `AIRK_TEST_UI_EDITOR_RECORDING=1` in the isolated capture process. Both the framed session and the Workbench owner run from the installed I4 helper under the test temporary directory. The capture checks the installed helper against its original libtest binary. `installed_editor_records_the_live_window_and_refuses_foreign_peers` exercises the native Window recording and its peer, image, state and scope checks. After building `airk` with `cargo build --release -p airkctl --features test-support --bin airk`, run `node scripts/ui-review/check-editor-recording-release.mjs <debug-libtest.exe> <target/release/airk.exe>` to check the fixture entry point and its identifying strings.

## Foreground console role boards

Set `AIRK_UI_REVIEW_CONSOLE=1`, `AIRK_TEST_I4_AIRKCTL` to the matching `target/debug/examples/i4_console.exe` built with `cargo build -p airkctl --example i4_console --features test-support`, and `AIRK_UI_REVIEW_BOARDS=01,09` before running `combined_reads::ui_parity::capture_graphical_role_boards`. The console driver uses the same isolated projects as the graphical boards. Its private Python environment needs pywin32, Pillow, pywinpty 3.0.2 and pyte 0.8.2. At each width, the driver reads the Win32 console buffer while a second observer decodes the same ConPTY output. The text in every visible row must agree before Pillow renders the observed foreground, background and underline. Native Search results and ready previews stay in the private batch. The first two terminal mock states accompany the role boards. The driver keeps the untouched folder display in the batch's private raw directory and projects only the verified fixture folder in the public start frame.

For terminal restoration, pass the matching `airkctl` library test executable to `python -B scripts/ui-review/terminal_restore.py`. The driver uses an isolated Win32 console or a fresh Unix PTY and compares terminal modes after normal return, error, unwinding panic and native control events. On Windows the close callback is also exercised directly so the observer can inspect the still-live console. Set `AIRK_TEST_TERMINAL_RESTORE_DIR` to an empty checked directory to retain the completion markers.


For the installed console search journeys, select board 04 in its own capture batch to use the unpublished Payments spec. Boards 05, 06 and 12 can share a steady fixture with all three indexes published. Each board and width receives a separate ConPTY. Board 06 trims the native writer excerpt by UTF-8 offsets, removes the consumer test, prepares the turn and verifies the attachment against the native receipt.

The eight role-review captures use `editor-review-journeys.mjs` and the same `review-board-journeys.mjs` as the browser. Boards 02, 03, 07, 08, 10, 13 and 14 start the isolated client from the editor and require the native recording witnesses. Board 11 opens the independent build and output witness, exercises the mismatched build and accepts only the qualified case. Use the board 11 witness prerequisites above and the complete VS Code `npm run compile` output. The trusted editor dialog confirms each save. Board 07 publishes the fixture's local exporter test log through focused Management before inspecting it. The remaining captures run on a separate stable publication.

Board 04 captures both partial results before changing the private service. The last viewport opens ordinary index management, confirms Resume and Queue separately, and verifies the returned query, the newly published workbook and a different native window ID. The read-only `console_management_window` test observes the disposable W5 list. The fixture preflight verifies that both expected published roots are ready before the first bounded multi-index read.

Console board 11 uses the verified I4 client as the foreground `airk case run` producer. It compiles the maintained patched exporter with the matching Cargo dependency receipt, then checks independently supplied build and fixture digests and two sentinel literals in the console. Set `AIRK_UI_REVIEW_SERDE_JSON` to the matched serde_json rlib in the build's dependency directory. The role driver checks rejection, qualification, explicit acceptance and the separate saved-note and receipt actions. The emitter and inputs stay under the disposable installation.
