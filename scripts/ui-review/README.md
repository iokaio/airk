# Windows Workbench review captures

The I4 role-board drivers capture controlled development scenarios. For candidate review, run `installed-fidelity.py` on the installed browser and editor receipt directories. It reports both appearances for each surface and identifies the exact component compared with each of the 14 light-only role boards. Pass --i4-role-boards with a complete capture-parity.mjs batch to add all 28 full-scene development comparisons. A supplied batch with a missing board or appearance fails with fidelity_role_capture_missing.

The ignored `combined_reads::ui_review::capture_ui_review` test starts a disposable I4 service, seeds a fictional catalog, and opens the installed fixture client. Project 2 has a ready default index containing `wb_probe`. The test requests one short-lived browser entry and shuts down the service after the captures. No provider turn is required.

Use the pinned Windows toolchain, Node, Python with pywin32, and a local copy of Visual Studio Code. Set `TEMP` and `TMP` to the checkout's approved `-source-scratch` sibling, owned by the current human with private inherited permissions. Build the Admin bundle and compile the extension through the normal package scripts. From the repository root, stage the compiled editor using `python -B scripts/package-extension.py --stage-only --output artifacts/ui-review-editor`. This uses the release manifest and import checks.

Build matching `airkctl` and `airk-cli` binaries, with `test-i4-fixture` on the service. Set `AIRK_TEST_I4_AIRKCTL` to the resulting `airk.exe`, `AIRK_TEST_UI_NODE` to the pinned Node executable and `AIRK_UI_REVIEW_EDITOR` to the private Code executable. Run the ignored integration test from the repository root. For a suite that also runs the passage-revision console journey, set `AIRK_TEST_I4_CONSOLE` to the separately built private `i4_console.exe`. That journey can still use `AIRK_TEST_I4_AIRKCTL` when run on its own with the console adapter.

```powershell
cargo test -p airk-cli --no-default-features --features test-i4-fixture --test combined_reads --locked --offline --timings -- --exact combined_reads::ui_review::capture_ui_review --ignored --nocapture
```

Set `AIRK_UI_REVIEW_BROWSER_GATE=1` and `AIRK_TEST_BROWSER_PYTHON` to Python's absolute path to run the installed-suite Search, citation, recipe picker and process observation helpers against the private I4 service. This selection uses the integrated-suite npm dependencies and Edge. It compares the complete ordinary Search page through the CLI and browser, opens its indexed publication, selects the owning recipe index and checks the service process tree. It produces console output and needs neither Code nor agent access.

Set `AIRK_UI_REVIEW_ADMIN_DESTINATIONS=1` for the focused Admin run. It captures Index library, Service Help, the Records chooser and Local scoring. It checks the operations requested by Records and Local scoring, then follows the project link to scoring settings. Windows OCR and the rendered text audit cover all four screenshots.

To capture built-in scoring, set `AIRK_UI_REVIEW_SCORING=1`, pass `--features test-i4-fixture,local-inference` and set `AIRK_BUNDLED_MODEL_DIR` to the verified two-model cache when compiling the service. The driver searches for the `boundaryneedle` passage seeded in the fictional index, checks the revision, verification, active route and both default-on settings, and captures the passage outcome and the Admin and project Local scoring screens. The audit checks all three PNGs and their rendered text.

The Edge driver opens authenticated Admin and project pages and checks that browser Search returns the fixture symbol. The Code driver opens two contributed commands in the verified stage using an isolated extension directory, user data and a disabled native execution setting. The editor captures cover rendering and recovery before connection to a native scope. The console driver exercises both entry forms, project selection, the command list, indexed search and a numbered passage read in four separate Win32 consoles. The console regression requires a selectable native result and a numbered read returning the indexed hit.

Private PNGs and terminal text land in a fresh `temp/wb-final-ui-review/captures-*` directory on each run. The driver prints its path after the browser, editor and console have returned successfully. Inspect them before copying the selected captures to the public inventory. The owning sources are [the I4 review test](../../crates/airk-cli/tests/combined_reads/ui_review.rs), [the shared browser harness](../../packages/ui/test/browserHarness.mjs) and [the editor DOM driver](../editor-ui.cjs).

## Headless fixture screenshots

The browser DOM tests can capture the real AIRK page served by a disposable loopback fixture. Import `captureFixturePage` from [capture-fixture.mjs](capture-fixture.mjs) and use the browser returned by the [private headless Chromium harness](../../packages/ui/test/browserHarness.mjs). Wait for the application state you want to review, then pass the fixture's exact HTTP origin, a checked, existing directory in the worktree's private `temp/` output, and a lowercase scene name such as `overview-ready`.

```js
const screenshots = await captureFixturePage(browser, {
  origin: fixture.origin,
  directory: captureDirectory,
  scene: 'overview-ready',
});
```

The helper returns four PNG paths. It selects Dark and Light through the page's appearance control and captures each at 1280 × 800 and 1520 × 1000. Use a fresh output folder or unique scene name for each capture. The helper restores the original appearance and clears its viewport override. The fixture owner closes the browser, checks its profile teardown and audits the output paths before sharing them. These screenshots show fixture renderings.

## Public display paths

The browser saves its original view under the batch’s ignored `raw` directory. Before taking the public PNG, its capture driver replaces the two known fixture directory prefixes in display text with the relative labels `fixture` and `installation`. Role-board captures also replace the exact path to the deterministic vendor test executable with `vendor-fixture.exe`. This leaves the input values, links, native requests, and installed product untouched. For the terminal scope frame, the driver reads the live cells, checks that the wrapped folder resolves to the selected fixture directory, and repaints that line with the equivalent relative label into a separate Win32 screen buffer at the original width. The public text is read back from those cells. Other frames retain their native text.

The final audit reads every public text frame. It runs local Windows OCR on all eight PNGs and independently checks the rendered text of all eight surfaces. It checks for the account name, host, absolute local paths, emails and common credential formats. The private batch retains the untouched observations and audit receipt. Only the public PNG and text roster belongs in the inventory.

The accepted visual baseline has a separate source in `docs/campaigns/workbench-v2/design/images2`. With the design renderer dependencies installed (Python, Pillow and the documented fonts), run `python scripts/ui-review/images2_inventory.py --check` from the repository root. The generator traces visible elements and requires the reconstructed pixels to match each of the fourteen accepted PNGs. Omit `--check` to regenerate the counts in the inventory and the companion ui-review-images2.md element tables. The element assessments describe the dated integration baseline.

For the search result and composer routes, the Edge capture stores the served HTML and asset bodies, rendered DOM, stylesheet rule count and computed geometry under the private batch's raw directory. The public captures use the same projection described above.

## Console publication and scope regression

With the same paired CLI, run the I4 test named console_refuses_stale_passages_after_live_publication_and_catalog_changes. Its Win32 driver, passage_revision.py, confirms Send with the disposable fixture vendor and compares the received attachment and admission receipt to the frozen preview. A second confirmation waits for a new publication, checks the snapshot warning and sends exactly the reviewed bytes after Send anyway. The driver reopens and attaches the original passage at its recorded revision, then injects grant revocation while `/exc` is visible. It checks the idle refusal, completes `/excerpt 1` and requires one refusal on F2 before submitting `/more`. The I1 tests cover status deadlines, foreign roots, publication substitution and scope revocation.

The `console_and_cli_share_clipped_citation_ranges` I4 case uses `search_parity.py` to capture one real console Search response. It indexes 16 deterministic passages in a private project and compares the full native response from the console and the ordinary CLI. It also checks each retained line range against the fixture source. Select it with Nextest and set `AIRK_TEST_I4_CONSOLE` to the debug `i4_console.exe` and `AIRK_TEST_UI_PYTHON` to the Python runtime with pywin32. The `project_record_browsing_preserves_pages_across_native_transports` case reuses that driver with an explicit project and two index IDs. For its Windows console lane, point `AIRK_ISOLATED_FIXTURE_CLIENT` at the debug `i4_console.exe`. The driver issues `/records --limit 3` and retains the native JSON reply for comparison with CLI and framed I2. The filtered check uses `--continue-records` to submit the console's own cursor with the original options in the same session and retain both native replies.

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

For VS Code role captures, use the same `capture_graphical_role_boards` I4 fixture with `AIRK_TEST_UI_EDITOR_BOARDS=1`, `AIRK_UI_REVIEW_EDITOR` set to the Code executable, and `AIRK_UI_REVIEW_BOARDS=01,09`. Build the matching `airkctl` library test image with `test-support` and set `AIRK_TEST_WB_SCOPE_HOST_IMAGE` to that image. `capture-editor-boards.mjs` opens the three folders for the fictional Manuscript exports or Payout CSV project in a fresh editor profile for each board. `editor-fixture/extension.cjs` registers the production Workbench panel and selects the project through the production WindowScope. It launches the framed libtest child whose control root is the disposable I4 install. The W4 broker uses the deterministic owner in that install. The editor fixture checks the location of the selected `combined_reads-*.exe` and source helper. If Cargo emits them under `target/debug/build/<crate>/<unit>/out`, stage byte-identical copies of the two matched executables under their original names in the worktree's `target/debug/deps`, verify both hashes, and launch the staged test image with the staged helper. Raw frames, rendered text and diagnostics belong to `temp/wb-vscode-parity/boards-*`. Audit those frames with `audit.ps1 -Boards` before using `parity_pair.py --host "Workbench VS Code"`.

For editor boards that send a deterministic fixture turn, set `AIRK_TEST_UI_EDITOR_RECORDING=1` in the isolated capture process. Both the framed session and the Workbench owner run from the installed I4 helper under the test temporary directory. The capture checks the installed helper against its original libtest binary. `installed_editor_records_the_live_window_and_refuses_foreign_peers` exercises the native Window recording and its peer, image, state and scope checks. After building `airk` with `cargo build --release -p airkctl --features test-support --bin airk`, run `node scripts/ui-review/check-editor-recording-release.mjs <debug-libtest.exe> <target/release/airk.exe>` to check the fixture entry point and its identifying strings.

## Foreground console role boards

Set `AIRK_UI_REVIEW_CONSOLE=1`, `AIRK_TEST_I4_AIRKCTL` to the matching `target/debug/examples/i4_console.exe` built with `cargo build -p airkctl --example i4_console --features test-support`, and `AIRK_UI_REVIEW_BOARDS=01,09` before running `combined_reads::ui_parity::capture_graphical_role_boards`. The console driver uses the same isolated projects as the graphical boards. Its private Python environment needs pywin32, Pillow, pywinpty 3.0.2 and pyte 0.8.2. At each width, the driver reads the Win32 console buffer while a second observer decodes the same ConPTY output. The text in every visible row must agree before Pillow renders the observed foreground, background and underline. Native Search results and ready previews stay in the private batch. The first two terminal mock states accompany the role boards. The driver keeps the untouched folder display in the batch's private raw directory and projects only the verified fixture folder in the public start frame.

For terminal restoration, pass the matching `airkctl` library test executable to `python -B scripts/ui-review/terminal_restore.py`. The driver uses an isolated Win32 console or a fresh Unix PTY and compares terminal modes after normal return, error, unwinding panic and native control events. On Windows the close callback is also exercised directly so the observer can inspect the still-live console. Set `AIRK_TEST_TERMINAL_RESTORE_DIR` to an empty checked directory to retain the completion markers.


For the installed console search journeys, select board 04 in its own capture batch to use the unpublished Payments spec. Boards 05, 06 and 12 can share a steady fixture with all three indexes published. Each board and width receives a separate ConPTY. Board 06 trims the native writer excerpt by UTF-8 offsets, removes the consumer test, prepares the turn and verifies the attachment against the native receipt.

The eight role-review captures use `editor-review-journeys.mjs` and the same `review-board-journeys.mjs` as the browser. Boards 02, 03, 07, 08, 10, 13 and 14 start the isolated client from the editor and require the native recording witnesses. Board 11 opens the independent build and output witness, exercises the mismatched build and accepts only the qualified case. Use the board 11 witness prerequisites above and the complete VS Code `npm run compile` output. The trusted editor dialog confirms each save. Board 07 publishes the fixture's local exporter test log through focused Management before inspecting it. The remaining captures run on a separate stable publication.

Board 04 captures both partial results before changing the private service. The last viewport opens ordinary index management, confirms Resume and Queue separately, and verifies the returned query, the newly published workbook and a different native window ID. Build the fixture client with `airkctl/test-i4-fixture`. After each successful scope grant it appends its actual window ID to the private capture file supplied by the driver. The driver checks that returning from management adds exactly one new ID. The fixture preflight verifies that both expected published roots are ready before the first bounded multi-index read.

Console board 11 uses the verified I4 client as the foreground `airk case run` producer. It compiles the maintained patched exporter with the matching Cargo dependency receipt, then checks independently supplied build and fixture digests and two sentinel literals in the console. Set `AIRK_UI_REVIEW_SERDE_JSON` to the matched serde_json rlib in the build's dependency directory. The role driver checks rejection, qualification, explicit acceptance and the separate saved-note and receipt actions. The emitter and inputs stay under the disposable installation.

Console role turns use the debug I4 example as a bounded local stdio peer for the ordinary Claude Code or Codex adapter. The fixture pins the installed image pair, the private profile selectors and the registered role folders. Each capture submits a real preview challenge, compares the resulting receipt digest with the reviewed packet, and checks the scoped trail for launch, client statement and exit. The capture directory retains the driver hashes alongside the private observations.

For board 07, set `AIRK_TEST_UI_PYTHON` to the absolute Python interpreter used for the capture. The fixture pins its digest and invokes the maintained exporter checks with isolated Python flags. It records six v1 check outcomes and the writer and candidate digests in the disposable exporter folder. The ordinary index CLI publishes the log. A fresh console opens the indexed log, candidate and workbook for the review and save. The terminal mock selectors `T03,T04,T05,T07` capture the outgoing packet, permission choice, sub-agent view and command palette. Board 02 also captures the current click's recorded trail.

The Windows console drivers use `fixture_client_image` in `console.py` to bind the resolved client to `i4/program/runtime/airk.exe` in the fixture that owns the control state.

The installed stale-passage journey uses psutil to locate the single owner-stdio child of its disposable I4 console and checks its executable against that installation before terminating it. The journey verifies that the active palette filter, underlying composer and selected evidence survive reconnection. It also checks a fresh preview before Send, exact packet delivery and terminal mode restoration.

The installed reconnect and publication test keeps its command transcript in the disposable install's `passage-observations/` directory. Successful shutdown removes it. A failed run retains the exact commands' native responses, viewport and content-free admission timings for the owner and foreground client. The private owner journal records hashes and generated claim coordinates. The normal test requires the post-publication Send to settle with the same previewed attachment.

The ignored `console_send_after_delayed_post_claim_observation` diagnostic exercises the same scenario and keeps the same success assertion. The Rust fixture passes the PID of its owned I4 service to the Python observer. The observer verifies its executable and state root, pauses the service during the post-claim status read and resumes it as soon as the broker finishes that read. The resulting turn must launch with a “could not verify” warning and the exact frozen bytes. The observer writes the timing to `controlled-read.json`. Run this selector explicitly with its matching debug I4 example.

For the light terminal comparison, select console board T03 alone and set `AIRK_UI_REVIEW_LIGHT_PREVIEW=1`. The driver verifies black text on a bright white background in its private ConPTY before starting AIRK. The observer checks the light canvas, panel and active tab in the emitted colors at each width. Board T05 starts with child admission off. Its explicitly confirmed local turn then starts two fixture children, selects the one waiting for approval, and denies its proposed edit after capturing the roster.

## Workbench control verification

The ignored `combined_reads::ui_review::capture_ui_review` case owns a live I4
service, seeded project and one-time Admin entry. Use the hash-verified debug
runner and private client copy. Supply an approved disposable source-scratch
directory as `TEMP`, `TMP` and `AIRK_PRIVATE_CENSUS_BASE`. Use the
fixture hook as a Node preload and set these variables for the runner:

- `AIRK_TEST_UI_NODE` and `AIRK_TEST_I4_AIRKCTL` identify the verified executables.
- `AIRK_UI_REVIEW_DRIVER` identifies the absolute path to
  `verify-workbench-browser.mjs` or `verify-workbench-editor.mjs`.
- `AIRK_VERIFY_CLIENT_SHA256` and `AIRK_VERIFY_SERVICE_SHA256` identify the
  independently verified native pair.
- `AIRK_WORKBENCH_BROWSER_RECEIPT` or `AIRK_WORKBENCH_EDITOR_RECEIPT`
  identifies a fresh checked JSON output outside the disposable fixture.
- `AIRK_VERIFY_CODE` identifies the Code executable for the editor driver.

Run the test executable with
`--exact combined_reads::ui_review::capture_ui_review --ignored --nocapture`.
The browser driver operates a headless Chromium profile and compares rendered
values with the real responses captured by DevTools. The editor driver starts
a private Code profile and loads the compiled Workbench in an isolated
development extension. It binds to the fixture's native CLI, publishes the
admitted scope to the renderer and drives the editor's own export dialogs.
The editor driver cancels delivery so the run leaves the desktop clipboard
unchanged. Close and verify the process trees and remove the disposable
source-scratch child after each runner exits.

The browser verifier supplies freshly built branch assets at the service
origin through DevTools. It substitutes only the HTML shell and its exact
script and stylesheet URLs. The original Content Security Policy and
session cookie flow stay in place. All API responses come directly from the
private service. Set `AIRK_VERIFY_ASSET_COMMIT` to the clean product source
revision. The receipt records that revision, each asset hash, and the
SHA-256 of the sorted JSON asset-hash inventory. To include full-page
captures of the live Workflow guide outcome, set
`AIRK_WORKBENCH_GUIDE_CAPTURE_DIRECTORY` to a new checked directory.

For deterministic agent verification, set `AIRK_VERIFY_OWNER_PEER` and
`AIRK_VERIFY_OWNER_SHA256` to the verified matching
`cargo test -p airkctl --lib --no-run --features test-support` binary.
The editor also needs `AIRK_VERIFY_RUNNER` and
`AIRK_VERIFY_RUNNER_SHA256` for the matching `combined_reads` executable.
The peer implements the local test client and starts no real agent CLI.
Use `verify-workbench-owner.mjs` with `AIRK_WORKBENCH_OWNER_RECEIPT` for the
headless editor-owner reproduction. Set `AIRK_VERIFY_PREFERENCE_ONLY=1`
to exercise the editor host's Save and Clear handlers through its private
permission owner without starting an agent turn. The fixture frame adapter removes only
the runner's native recording diagnostic from its shared stderr stream and
preserves the bytes of every frame. Exercise it with
`node --test scripts/ui-review/verify-workbench-fixture-frames.test.mjs`.

Set `AIRK_WORKBENCH_SWEEP` to a comma-separated list of `navigation`,
`search`, `tree`, `recipes`, and `evidence` to run control journeys together
in the same isolated service. The browser and private Code verifiers record
individual outcomes. For the Code recipe journey, set
`AIRK_WORKBENCH_EDITOR_RECIPE_SEED_RECEIPT` to a fresh checked sibling of the
editor receipt and set `AIRK_VERIFY_ASSET_COMMIT` for the headless recipe seed.
The tree and evidence sweeps index 104 disposable files through the verified
private `airk` executable and pause the fixture index after publication.
The Code profile redirects each agent configuration home under its owned
scratch folder before opening the window. The browser and headless owner
drivers use the same child-only profile variables and verify every
resolved home before spawning the deterministic peer.

For the headless workspace diagnosis, select
`verify-workbench-scope.mjs` with the same native launcher and use
`AIRK_SCOPE_PROBE_RECEIPT` for the checked JSON output. It exercises
project-only, project plus folder, and folder-only scope requests against the
same service. It compares the verified grant with the project tree and a
native read of the fictional Evidence passage. The browser `recipes,recipe-details`
sweep also replays retained folder filters, executes a saved API workflow and
reviews, cancels and confirms removal of a disposable saved search.

Set `AIRK_VERIFY_FINAL_CONTROLS=1` for the final native delivery, review
decision and editing-preference sweep. It checks the complete native
export and writes the Code files under the checked fixture directory.
The browser also seeds 52 scoped decisions to exercise the continuation.
The deterministic peer does not send a tool permission request, launch
sub-agents or provide a vendor-backed Help chat.

For opt-in physical clipboard verification, the guarded Windows launcher
dot-sources `workbench-clipboard.ps1`. Call `Start-AirkFixtureClipboard`
before the fixture and set `AIRK_VERIFY_DESKTOP_CLIPBOARD=1` only if it
returns an enabled snapshot. In the launcher's cleanup, call
`Restore-AirkFixtureClipboard` with that snapshot, the checked JSON receipt
and the exact owned scratch root. The driver compares delivery to the native
export without logging the user's prior clipboard, and the launcher
restores plain text only if it still sees the fixture export.
