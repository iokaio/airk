# Windows Workbench review captures

The I4 role-board drivers capture controlled development scenarios. For candidate review, run `installed-fidelity.py` on the installed browser and editor receipt directories. It reports both appearances for each surface and identifies the exact component compared with each of the 14 light-only role boards. Pass --i4-role-boards with a complete capture-parity.mjs batch to add all 28 full-scene development comparisons. A supplied batch with a missing board or appearance fails with fidelity_role_capture_missing.

The ignored `combined_reads::ui_review::capture_ui_review` test starts a disposable I4 service, seeds a fictional catalog, and opens the installed fixture client. Project 2 has a ready default index containing `wb_probe`. The test requests one short-lived browser entry and shuts down the service after the captures. No provider turn is required.

Use the pinned Windows toolchain, Node, Python with pywin32, and a local copy of Visual Studio Code. Set `TEMP` and `TMP` to the checkout's approved `-source-scratch` sibling, owned by the current human with private inherited permissions. Build the Admin bundle and compile the extension through the normal package scripts. From the repository root, stage the compiled editor using `python -B scripts/package-extension.py --stage-only --output artifacts/ui-review-editor`. This uses the release manifest and import checks.

Build matching `airkctl` and `airk-cli` binaries, with `test-i4-fixture` on the service. Set `AIRK_TEST_I4_AIRKCTL` to the resulting `airk.exe`, `AIRK_TEST_UI_NODE` to the pinned Node executable and `AIRK_UI_REVIEW_EDITOR` to the private Code executable. Run the ignored integration test from the repository root. For a suite that also runs the passage-revision console journey, set `AIRK_TEST_I4_CONSOLE` to the separately built private `i4_console.exe`. That journey can still use `AIRK_TEST_I4_AIRKCTL` when run on its own with the console adapter.

```powershell
cargo test -p airk-cli --no-default-features --features test-i4-fixture --test combined_reads --locked --offline --timings -- --exact combined_reads::ui_review::capture_ui_review --ignored --nocapture
```

Set `AIRK_UI_REVIEW_BROWSER_GATE=1` and `AIRK_TEST_BROWSER_PYTHON` to Python's absolute path to run the installed-suite Search, citation, recipe picker and process observation helpers against the private I4 service. This selection uses the integrated-suite npm dependencies. Set `AIRK_BROWSER` to your `msedge.exe` path to select Edge explicitly. It compares the complete ordinary Search page through the CLI and browser, opens its indexed publication, selects the owning recipe index and checks the service process tree. It produces console output and needs neither Code nor agent access.

Set `AIRK_UI_REVIEW_ADMIN_DESTINATIONS=1` for the focused Admin run. It captures Index library, Service Help, the Records chooser and Local scoring. It checks the operations requested by Records and Local scoring, then follows the project link to scoring settings. Windows OCR and the rendered text audit cover all four screenshots.

To capture built-in scoring, set `AIRK_UI_REVIEW_SCORING=1`, pass `--features test-i4-fixture,local-inference` and set `AIRK_BUNDLED_MODEL_DIR` to the verified two-model cache when compiling the service. The driver searches for the `boundaryneedle` passage seeded in the fictional index, checks the revision, verification, active route and both default-on settings, and captures the passage outcome and the Admin and project Local scoring screens. The audit checks all three PNGs and their rendered text.

The Edge driver opens authenticated Admin and project pages and checks that browser Search returns the fixture symbol. The Code driver opens two contributed commands in the verified stage using an isolated extension directory, user data and a disabled native execution setting. The editor captures cover rendering and recovery before connection to a native scope. The console driver exercises both entry forms, project selection, the command list, indexed search and a numbered passage read in four separate Win32 consoles. The console regression requires a selectable native result and a numbered read returning the indexed hit.

Private PNGs and terminal text land in a fresh `temp/wb-final-ui-review/captures-*` directory on each run. The driver prints its path after the browser, editor and console have returned successfully. Inspect them before copying the selected captures to the public inventory. The owning sources are [the I4 review test](../../crates/airk-cli/tests/combined_reads/ui_review.rs), [the shared browser harness](../../packages/ui/test/browserHarness.mjs) and [the editor DOM driver](../editor-ui.cjs).

## Verify shared controls against the private I4 service

The Windows `combined_reads` test runner can exercise controls against its owned service and fictional catalog. Build the runner from the top-level verification checkout so its native scratch check can use the approved checkout `-source-scratch` sibling. Retain the exact published debug pair: the runner copies its compiled-in service path and the build can refresh that path, so verify both images again before launching. The test stages both copies and admits them using the fixture's native install record.

Use a checked, unique child under that sibling for `TEMP` and `TMP`. Set `AIRK_TEST_I4_AIRKCTL` to the verified private CLI copy, `AIRK_TEST_UI_NODE` to Node, `AIRK_UI_REVIEW_DRIVER` to the maintained driver, and `NODE_OPTIONS` to `--import=` followed by the absolute file URL of `scripts/ui-review/fixture-hook.mjs`. The hook runs only from the existing `capture_ui_review` launcher and verifies the private loopback entry. A driver exports `run({ entry, project, client, control, folder, catalogRoot })` and finishes before the Rust launcher shuts down its service. The entry URL carries an ephemeral grant and stays private.

Run the hash-verified test executable with `--exact combined_reads::ui_review::capture_ui_review --ignored --nocapture`. For `foundation-controls.mjs`, set `AIRK_FOUNDATION_CONTROL_RECEIPT` to a fresh absolute JSON path under the worktree's private `temp/`. The receipt records the bound images, observed replies, UI checks and owned browser shutdown. Retain the Rust test transcript and confirm that its scratch child is gone.

When the shared service still embeds the previous Admin seal, use `node packages/admin/build.mjs --output <new-checked-directory>` to emit private branch assets. Set `AIRK_FOUNDATION_BROWSER_ASSETS` to that directory and `AIRK_FOUNDATION_ASSET_REVISION` to the full source commit. The browser substitutes only the successful same-origin Admin shell and static CSS and JavaScript responses. The service handles authentication and every API request. The receipt retains the bundle hashes and the served shell hash.

The existing `editor.mjs` driver checks the real editor preference when `AIRK_UI_REVIEW_VERIFY_APPEARANCE=1`. Pass the private Code executable, the checked output directory and a fictional fixture folder containing `api/policy.md`. Use `AIRK_UI_REVIEW_EXTENSION_STAGE` to select the private allowlisted stage, and check `appearance-controls.json` for the Workbench, Management and Help results. This mode needs the visible editor lane and writes its receipt without a screenshot.

## Headless fixture screenshots

The browser DOM tests can capture the real AIRK page served by a disposable loopback fixture. Import `captureFixturePage` from [capture-fixture.mjs](capture-fixture.mjs) and use the browser returned by the [private headless Chromium harness](../../packages/ui/test/browserHarness.mjs). Wait for the application state you want to review, then pass the fixture's exact HTTP origin, a checked, existing directory in the worktree's private `temp/` output, and a lowercase scene name such as `overview-ready`.

```js
const screenshots = await captureFixturePage(browser, {
  origin: fixture.origin,
  directory: captureDirectory,
  scene: 'overview-ready',
});
```

The helper returns four PNG paths. It selects Dark and Light through the shared Dark switch and captures each at 1280 × 800 and 1520 × 1000. Capture the full page with its title bar, selected navigation and return controls visible. Use a fresh output folder or unique scene name for each capture. The helper restores the original appearance and clears its viewport override. The fixture owner closes the browser, checks its profile teardown and audits the output paths before sharing them. These screenshots show fixture renderings.

The Evidence and Context tests of both hosts call `captureScene(browser, scene)` at each state of their drawing. It takes the whole page, and only when `AIRK_WORKBENCH_CAPTURE_DIRECTORY` names an existing, empty directory that you have checked. Run `workbenchEvidence`, `workbenchContext` and, for VS Code, `workbenchImpact` and test 26e of `workbenchDelayed` with that variable set. Scene names begin with `browser-` or `editor-`. A second run into the same directory fails instead of replacing an image.

### Control inventory

Set `AIRK_UI_REVIEW_CONTROL_INVENTORY=1` when running the existing private headless capture tests to retain a `<scene>-controls.json` sidecar beside the PNGs. It lists the rendered controls, selector choices, table and summary fields, and status messages, with their page and local section. Compare those observations against the source handler and the separately exercised private service. An inventory shows which controls the fixture rendered. It makes no service verification claim.

### Browser Admin against a private service

`browser-admin-controls.mjs` exercises the current Admin shell against the native response on the real fixture origin. It verifies the two fixture images against the shared `SHA256SUMS`, compares the native CLI bookmark with the fixture's authenticated entry, and records observed API replies and rendered controls in `admin-overview-controls.json`. The private browser uses the original service's admitted shell and asset URLs, their response security headers, and the current source's bundled bytes and integrity attributes. API requests and responses stay on the original transport.

Use the warmed Windows `combined_reads` runner and the verified local copies of the shared binaries. Set `TEMP` and `TMP` to the fresh owner-checked `browser-admin-<timestamp>` child of the approved checkout's external `-source-scratch` sibling. Keep the receipt directory under the current worktree's private `temp`, outside the disposable fixture. Set the following environment variables in the guarded validation shell. The file URL must use the absolute path to this checkout.

```powershell
$env:AIRK_TEST_UI_NODE = (Get-Command node).Source
$env:AIRK_TEST_I4_AIRKCTL = '<private copied airk.exe>'
$env:AIRK_ADMIN_CONTROL_SHA256SUMS = '<private copied SHA256SUMS>'
$env:AIRK_ADMIN_CONTROL_BUILD = '<shared native build commit>'
$env:AIRK_ADMIN_CONTROL_UI_COMMIT = (git rev-parse HEAD)
$env:AIRK_ADMIN_CONTROL_RECEIPTS = '<existing private output directory>'
$env:NODE_OPTIONS = '--import=file:///C:/foundation-checkout/scripts/ui-review/fixture-hook.mjs'
$env:AIRK_UI_REVIEW_DRIVER = 'C:\checkout\scripts\ui-review\browser-admin-controls.mjs'
& $runner --exact combined_reads::ui_review::capture_ui_review --ignored --nocapture
```

The shared fixture hook selects the control journey for the native runner's `capture.mjs` callback. The Rust case still seeds the catalog, starts its own service, and shuts it down after the callback. The result measures the control journey described in the receipt. To use an already running owned fixture under worktree `temp`, call `node scripts/ui-review/browser-admin-controls.mjs` with the absolute `--fixture`, `--cli`, `--control`, `--receipt`, `--sums` paths and the `--build` commit. Supply the fixture owner's one-time entry in the process's `AIRK_UI_REVIEW_ENTRY`. The fixture owner verifies cleanup and removes the disposable data after the journey.

To exercise Run activity from a recorded Send, stage the hash-verified matching `airkctl --lib` test image as `AIRK_TEST_I4_AIRKCTL`. Set `AIRK_ADMIN_CONTROL_RECORDER_SHA256` to that image’s expected hash and `AIRK_ADMIN_CONTROL_COMMAND_CLI` to the verified ordinary CLI copy used for bookmark and settings commands. The disposable I4 install must identify the recorder as its companion. Run builds that include the named saved-session picker. The driver registers its deterministic browser owner, sends and stops a single private turn, then selects the recorded index and session and checks its event rows. It checks the continuation when the service returns one.

To verify additional Usage measurements, set `AIRK_ADMIN_CONTROL_USAGE_MEASUREMENTS=1` for the native runner. The driver reads the indexed fixture folder through Workbench and uses the corresponding native Usage binding. It resumes the selected disposable index, previews two fictional imports, pins their exact bytes and waits for their original jobs before reading Usage. The receipt retains the requests, native observations and rendered measurements.

The native capture normally leases the scratch beside this worktree. When reusing a verified runner compiled in another worktree under the same parent, set `AIRK_ADMIN_CONTROL_SOURCE_SCRATCH` to the approved scratch beside that runner’s worktree. The driver still requires a dedicated `browser-admin-*` child and checks the native fixture paths against that lease.

Set `AIRK_ADMIN_CONTROL_REACHABLE=1` to run the extended Browser Admin journeys. They compare displayed Usage measurements and export bytes, verify the named Management and Workbench destinations, inspect native Review and evidence results, and exercise the Help and session recovery paths. These journeys use only the disposable fixture. The Usage checks import fictional measurements, clear the selected fixture index’s measurements and turn its recording off. The recovery check delays only the browser’s health transport, then removes the delay and checks the live service again. Individual assertions and incomplete steps appear under `inventory.reachable` in the receipt. Set `AIRK_ADMIN_CONTROL_EMPTY_INDEXES=1` to exercise the empty Overview after retiring the fictional fixture’s indexes. The driver validates each backing folder under its disposable scratch lease and checks the whole catalog page before retiring any index.

Set `AIRK_ADMIN_CONTROL_COVERAGE_FIXTURE=1` with reachable controls and Usage measurements to test populated and bounded evidence. Pass the verified Windows SID from the guarded shell as `AIRK_UI_REVIEW_EXPECTED_SID`. The driver audits a new fictional source tree under the disposable fixture’s selected index, queues its native scan, narrows the map and test read budgets through the revision-checked settings owner, and compares the browser’s results and warnings with the actual native response.

Run `node scripts/ui-review/browser-control-report.mjs --inventory <capture-directory> --output <new-private-report> --native <native-receipt> --journey <reachable-receipt>` to join the observed controls to their source and validation evidence. Repeat `--journey` to include evidence from multiple private runs. The report joins capture sidecars to the numbered gallery under `temp/ui-admin` and gives a separate total for controls seen only on fixture routes. Unverified controls remain visible in the reachable table.

## Public display paths

The browser saves its original view under the batch’s ignored `raw` directory. Before taking the public PNG, its capture driver replaces the two known fixture directory prefixes in display text with the relative labels `fixture` and `installation`. Role-board captures also replace the exact path to the deterministic vendor test executable with `vendor-fixture.exe`. This leaves the input values, links, native requests, and installed product untouched. For the terminal scope frame, the driver reads the live cells, checks that the wrapped folder resolves to the selected fixture directory, and repaints that line with the equivalent relative label into a separate Win32 screen buffer at the original width. The public text is read back from those cells. Other frames retain their native text.

The final audit reads every public text frame. It runs local Windows OCR on all eight PNGs and independently checks the rendered text of all eight surfaces. It checks for the account name, host, absolute local paths, emails and common credential formats. The private batch retains the untouched observations and audit receipt. Only the public PNG and text roster belongs in the inventory.

The accepted visual baseline has a separate source in `docs/campaigns/workbench-v2/design/images2`. With the design renderer dependencies installed (Python, Pillow and the documented fonts), run `python scripts/ui-review/images2_inventory.py --check` from the repository root. The generator traces visible elements and requires the reconstructed pixels to match each of the fourteen accepted PNGs. Omit `--check` to regenerate the counts in the inventory and the companion ui-review-images2.md element tables. The element assessments describe the dated integration baseline.

For the search result and composer routes, the browser capture stores the served HTML and asset bodies, rendered DOM, stylesheet rule count and computed geometry under the private batch's raw directory. The public captures use the same projection described above.

## Console publication and scope regression

The stale-passage test holds the disposable service after the replacement
window has been admitted. The Win32 driver observes the restored draft and
checks that the retained command filter still accepts and removes a paced
keystroke. It releases the service before the next scoped command.

With the same paired CLI, run the I4 test named `console_keeps_passages_until_the_project_read_scope_changes`. Its Win32 driver, `passage_revision.py`, confirms Send with the disposable fixture vendor and compares the received attachment and admission receipt to the frozen preview. A second confirmation waits for a new publication, checks the snapshot warning and sends exactly the reviewed bytes after Send anyway. The driver reopens and attaches the original passage at its recorded revision. It then creates an unrelated project while `/exc` is visible and checks that `/excerpt 1` opens the retained result. Narrowing the open project’s membership removes access to that passage. The driver checks that AIRK reports the scope change, asks for a new search, clears the old result and continuation, and keeps the draft. The I1 tests cover status deadlines, foreign roots, publication substitution and scope revocation.

The `console_and_cli_share_clipped_citation_ranges` I4 case uses `search_parity.py` to capture one real console Search response. It indexes 16 deterministic passages in a private project and compares the full native response from the console and the ordinary CLI. It also checks each retained line range against the fixture source. Select it with Nextest and set `AIRK_TEST_I4_CONSOLE` to the debug `i4_console.exe` and `AIRK_TEST_UI_PYTHON` to the Python runtime with pywin32. The `project_record_browsing_preserves_pages_across_native_transports` case reuses that driver with an explicit project and two index IDs. For its Windows console lane, point `AIRK_ISOLATED_FIXTURE_CLIENT` at the matching debug `airk.exe` built with `test-i4-fixture`. The driver issues `/records --limit 3` and retains the native JSON reply for comparison with CLI and framed I2. The filtered check uses `--continue-records` to select `/records more` in the same session and retain both native replies. Paginated cases supply the expected loaded count with `--records-loaded`. The driver waits for that count and the label in `airkctl`'s `records-more-label.txt` before paging, then checks the empty terminal page. The witness case waits for a completed Records screen because the entire list fits on one page. The Rust harness checks full-text disclosure on every captured Records reply before comparing the native results.

## Help controls with a private service

Use the browser entry from an isolated AIRK instance with a fictional project
in its catalog. Pass the one-use loopback entry URL in
`AIRK_HELP_TEST_ENTER_URL`, then run
`node --test scripts/ui-review/help-control-journey.mjs` with the suite's
private headless browser. The authenticated browser reads release guides
and the project catalog from the running service. The test compares those
replies with rendered titles, counts and guide content. The offline case
interrupts the browser connection, checks the installed guides, and then
reconnects to exercise Retry. Choosing the report project stops at the
project's Help page. Set `AIRK_HELP_SESSION_GATE=1` on a branch with the
Browser Admin session gate to verify the expired-session Help and Overview
return. This test clears the disposable browser's cookies and checks the
real service's authentication refusal before opening the installed guides.

The matching `combined_reads` binary can provision the private I4 service
through its ignored `combined_reads::ui_review::capture_ui_review` case.
Use an approved scratch parent outside the checkout for `TEMP` and `TMP`.
Set `AIRK_HELP_FIXTURE_PARENT` to that disposable parent and
`AIRK_HELP_RUN_RECEIPTS` to an empty directory under `temp/help`.
Set `AIRK_PRIVATE_CENSUS_BASE` to the same scratch child. Run the callback
Node process with the `fixture-hook.mjs` preloader via `NODE_OPTIONS` and
set `AIRK_UI_REVIEW_DRIVER` to the absolute path of `help-fixture-entry.mjs`.
The preloader selects the Help tests only for this callback. It compares the two fixture
executables against the verified copies in `temp/help/shared-bin`, then
records the fixture paths, image digests and elapsed time. The callback
uses the ordinary Admin asset emitter in the receipt directory and serves
only those static files through browser CDP at the fixture's origin. It
records the asset hashes and keeps the original document security headers,
native responses and authentication. Without `AIRK_HELP_BROWSER_ASSETS`,
the browser driver uses the sealed assets from the service directly. Set
`AIRK_HELP_PYTHON` to the verified Python executable with pywin32.
The default mode runs the headless browser and hidden Win32 console.
The editor mode requires `AIRK_HELP_FIXTURE_MODE=editor`,
`AIRK_HELP_CODE` and an assigned visible window slot. It copies the
compiled editor code into a private development extension and binds the
production Help panel to the fixture CLI's framed session. Set
`AIRK_HELP_EDITOR_HANDOFFS=1` to open one fresh, empty editor window
with default Workspace Trust. The driver opens the native trust manager
from the Workspace Trust guide, returns to Help, then checks that Report
a problem opens an empty feedback draft with submission disabled.

## Workbench web role boards

The ignored capture_graphical_role_boards I4 test seeds the maintained role workspace and registers the local deterministic Claude Code and Codex fixture helpers. capture-parity.mjs opens the project routes in the selected browser and selects activities, sources, context and previews through the running application. AIRK_UI_REVIEW_BOARDS optionally selects comma-separated board numbers for a focused run. parity_pair.py puts the public observation beside the accepted PNG. Run audit.ps1 with -Boards on the capture batch before copying a pair.

Role captures select Ask before editing through the isolated project helper. The private raw directory also retains the source-outline observations used for the displayed titles. Only audited comparison PNGs are copied to the public parity directory.

Boards 02, 03, 13 and 14 exercise reviewer-entered drafts, a real prepared turn sent to the isolated deterministic client, and scoped indexed sources. The two decision boards save through the project record operation, navigate to Records, reopen the receipt with its details closed, and explicitly read the saved note. The client fixture replies only to the matching prompt with a frozen attachment containing the selected contract. The role driver reads the maintained fictional source files to include the cited SHA-256 values in the reviewer's note.

For decisions 62, 63 and 65, the role fixture installs the matched library test image as its own companion and starts that exact helper. Its private recorder connects to the real isolated service. Architect and writer capture checks require a Workbench process launch, a client-stream statement and the Workbench OS exit from their own click. The separate `registered_click_reads_only_its_live_recording_on_three_transports` I4 test also checks the content-free address and an unrelated recording session through the ordinary trail read.


Board 04 uses a separate I4 project fixture with two published indexes and one registered index that has never published. The browser driver submits the query from the header, opens a returned source, and captures the service’s per-index coverage. It then opens the existing Payments spec index, requests indexing through Settings and returns to the retained query. After the progress panel becomes idle, the driver reads that submission’s exact job ID with the test CLI against the same private service. A later verification job can already occupy the progress panel. The other payout boards use the fully published fixture.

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

## Management public screenshot check

Run the native Management capture in a scheduled private Code slot. Compile the pinned application revision, then run `node packages/vscode/scripts/management-native-capture.cjs <Code.exe> <private-capture-directory>` with `AIRK_MANAGEMENT_VISIBLE_CAPTURE=1`. The folder must be empty and directly under the worktree's Management review output. The real Save picker gets a fictional example destination and is canceled after capture.

Use Windows PowerShell to run `scripts/ui-review/audit.ps1 -ManagementGallery <numbered-manifest.csv>` against Management PNGs. Review the flagged frames in context. The checks look for local account, host and workspace markers. Fictional folder paths can remain visible.

## Management controls against a private service

Compile the VS Code extension and use the native `combined_reads::ui_review::capture_ui_review` runner with the matching verified service and CLI images. Set `AIRK_UI_REVIEW_DRIVER` to the absolute path of `management-service-journey.mjs` and load `fixture-hook.mjs` through `NODE_OPTIONS`. Set `AIRK_MANAGEMENT_LIVE_CLI_SHA256`, `AIRK_MANAGEMENT_LIVE_SERVICE_SHA256` and `AIRK_MANAGEMENT_LIVE_NATIVE_REVISION` to identify the copies. The runner supplies the private catalog, folder, control path and authenticated browser entry. Set `AIRK_MANAGEMENT_LIVE_RECEIPT` to a new JSON path under the checkout's `temp/management-review` directory.

The default tests both hosts. Use `AIRK_MANAGEMENT_LIVE_HOST=browser` or `editor` to select one. For browser runs set `AIRK_MANAGEMENT_STATIC_OVERLAY` to the absolute path of `branch-admin-assets.mjs` and `AIRK_MANAGEMENT_RENDERER_REVISION` to the signed revision supplying the renderer. The overlay serves the unsealed branch HTML, CSS and JavaScript at the native origin. Authentication and every API reply still come from the private native service. Editor runs load the compiled Management renderer and use the verified CLI's real framed session. The driver supplies a local VS Code API bridge for the headless run and records original read and action receipts.

Set `AIRK_MANAGEMENT_LIVE_HOST=editor` and `AIRK_MANAGEMENT_EDITOR_SETUP_ONLY=1` for the focused Add this folder proof. It opens the real editor prefill with a fictional folder in the private fixture. It follows the reviewed apply with a separate read of the original receipt and checks that both confirmed replies refresh the setup observer without sending another apply.

The project agent connection case runs only when the launching process has set `COPILOT_HOME`, `CODEX_HOME` and `CLAUDE_CONFIG_DIR` to separate empty directories in its private scratch root. Pass those same three paths as a JSON object in `AIRK_MANAGEMENT_FIXTURE_AGENT_HOMES` because the runner clears vendor selectors from the Node child. The driver passes them explicitly to the CLI processes, checks the native hook destination before connecting and verifies the resulting hook file under the private Copilot home. Retain receipts in the worktree and remove the owned scratch root when the run exits.

Set `AIRK_MANAGEMENT_FIXTURE_GIT` to an absolute Git executable for the additional exact-removal check. After observing the expected refusal in an ordinary fixture folder, the driver prepares a fictional Git checkout with a package allowlist and scoped ignore rule. The second check requires AIRK to remove the reviewed entry and retain a recovery copy, and records any further refusal.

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

The delayed Search console check uses the private I4 client and service. It types the command at the shared pace, holds only the attested fixture service, observes `Searching…` on the console before releasing the service, and then verifies the Search results and native excerpt. The check runs at 80 and 120 columns with both console entry points.

The installed stale-passage journey uses psutil to locate the single owner-stdio child of its disposable I4 console and checks its executable against that installation before terminating it. The journey verifies that the active palette filter, underlying composer and selected evidence survive reconnection. It also checks a fresh preview before Send, exact packet delivery and terminal mode restoration.

The installed reconnect and publication test keeps its command transcript in the disposable install's `passage-observations/` directory. Successful shutdown removes it. A failed run retains the exact commands' native responses, viewport and content-free admission timings for the owner and foreground client. The private owner journal records hashes and generated claim coordinates. The normal test requires the post-publication Send to settle with the same previewed attachment.

The ignored `console_send_after_delayed_post_claim_observation` diagnostic exercises the same scenario and keeps the same success assertion. The Rust fixture passes the PID of its owned I4 service to the Python observer. The observer verifies its executable and state root, pauses the service during the post-claim status read and resumes it as soon as the broker finishes that read. The resulting turn must launch with a “could not verify” warning and the exact frozen bytes. The observer writes the timing to `controlled-read.json`. Run this selector explicitly with its matching debug I4 example.

For the light terminal comparison, select console board T03 alone and set `AIRK_UI_REVIEW_LIGHT_PREVIEW=1`. The driver verifies black text on a bright white background in its private ConPTY before starting AIRK. The observer checks the light canvas, panel and active tab in the emitted colors at each width. Board T05 starts with child admission off. Its explicitly confirmed local turn then starts two fixture children, selects the one waiting for approval, and denies its proposed edit after capturing the roster.

## Management control follow-up

Run the private `combined_reads::ui_review::capture_ui_review` fixture with `AIRK_UI_REVIEW_DRIVER` pointing to `management-service-journey.mjs` and `AIRK_MANAGEMENT_FOLLOW_UP=1`. Use the fixture's verified CLI and service images and separate, empty agent configuration homes under its scratch directory. The headless browser uses branch assets on the authenticated service origin and observes unmodified API replies. The grouped checks include the exact project-scoped request made by Check folder logs. Set `AIRK_MANAGEMENT_AUDIT_PRESENTATION=1` in that mode for the targeted audit. It checks the saved-folder chooser, retirement evidence, pending source change, source policy, a reviewed additional folder and the observed semantic setting. The browser also checks the original setup receipt, scopes the proposed membership and follows a reviewed source change. Set `AIRK_MANAGEMENT_AUDIT_CHOOSER_ONLY=1` to run the chooser alone or `AIRK_MANAGEMENT_AUDIT_SEMANTIC_ONLY=1` to run the settings comparison and job phase. The settings journey first queues and observes the private fixture's native inspection, which the service requires before reviewing configuration. An optional `AIRK_MANAGEMENT_LIVE_CAPTURE_DIRECTORY` receives full-page browser chooser captures. The receipt distinguishes completed checks from unavailable fixture states.

For the real editor, set `AIRK_MANAGEMENT_LIVE_HOST=returns`, `AIRK_MANAGEMENT_RETURN_EDITOR` to the Code executable, `AIRK_MANAGEMENT_RETURN_DIRECTORY` to an empty private capture directory and `AIRK_MANAGEMENT_VISIBLE_CAPTURE=1`. Compile the extension first. The driver invokes the production commands in a temporary profile with sign-in extensions disabled, then drives the Management webview and records the real calls. The fixture owns the services and shuts down its child processes. Keep only the private JSON receipts after the scratch folder is removed. A blocked row records the actual observed state and does not establish that the control worked.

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
For the recorded-session check, set `AIRK_WORKBENCH_SWEEP=activity`. The native fixture seeds a visible turn and the extension checks its agent, date and opened activity in the private Code host.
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
`search`, `tree`, `recipes`, `recipe-details`, `evidence` and `context` to run
control journeys together in the same isolated service. The browser and private
Code verifiers record individual outcomes. `evidence` uses the reads of the
Evidence page and Impact. `context` fills the Context page to its limit of 128
items and 32 removed ones, changes excerpts, previews, and takes a folder out of
the project. Each result is read back from the request or the reply of the
service, and no agent turn starts. For the Code recipe journey, set
`AIRK_WORKBENCH_EDITOR_RECIPE_SEED_RECEIPT` to a fresh checked sibling of the
editor receipt and set `AIRK_VERIFY_ASSET_COMMIT` for the headless recipe seed.
Run `AIRK_WORKBENCH_SWEEP=conversation` to use the Search and conversation
controls at a person's pace: the missing helper, Collapse, passages, file lines,
the outgoing review, the Project menu, Find unindexed folders, and a search, a
passage and an added row that fail and recover. It needs the deterministic owner
below, starts it after the page has shown that the helper is missing, and reads
each result back from the request or reply of the service.
The tree, evidence, context and conversation sweeps index 104 disposable
files through the verified
private `airk` executable and pause the fixture index after publication.
The Code profile redirects each agent configuration home under its owned
scratch folder before opening the window. The browser and headless owner
drivers use the same child-only profile variables and verify every
resolved home before spawning the deterministic peer.

`workbench-editor-private.mjs` runs the VS Code Workbench against the private
service without a Code window: the compiled extension host over its own session,
and its real page in Chromium. Compile the extension first, and set
`AIRK_VERIFY_RUNNER`, `AIRK_VERIFY_OWNER_PEER` and their digests as above.
`AIRK_WORKBENCH_EDITOR_PRIVATE` selects from `evidence`, `impact`, `limit` and
`folders`; without it all four run. `limit` prepares 128 long excerpts, which
VS Code refuses before the request leaves, and then a turn that fits.
`AIRK_WORKBENCH_EDITOR_PRIVATE_RECEIPT` names the checked JSON output. The page
starts one deterministic owner in each run, so a check that needs a second one
ends where the window connects again.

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

## Owner-authorized real-turn gate

Use this Windows development gate when a real subscription turn is authorized. The native I4 runner stages its own debug client, service, state, catalog, loopback port and test project outside Git. The project contains only gate.txt and reference.txt. The fixture cannot select the installed AIRK. It ends the service and removes the fixture after each run. Code and Chromium run in their own profiles. The native debug console companion uses real installed agents only in the explicitly selected gate with verified private vendor profiles. All other fixture modes keep their existing behavior.

Build the CLI companion and combined_reads runner with the test-i4-fixture feature, using the normal checked Cargo target. Compile the extension using its maintained Node compile command. Take the runner executable path from Cargo's JSON artifact output. The paired service is the airksvc.exe built by that runner.

    cargo build -p airkctl --example i4_console --features test-i4-fixture --locked --offline --timings
    cargo test -p airk-cli --test combined_reads --features test-i4-fixture --locked --offline --timings --no-run --message-format=json

Use the verified human's private source-scratch child and a fresh receipt path under ignored artifacts. Pass the installed Playwright Chromium executable, not the system default browser. Invoke from the checked Windows shell with an independently verified human SID.

    scripts/ui-review/invoke-real-turn-gate.ps1 -Agent claude -Runner <combined_reads.exe> -Client <i4_console.exe> -Service <airksvc.exe> -Chromium <playwright-chromium.exe> -Code <Code.exe> -Scratch <private-scratch-child> -Receipt <private-absolute-receipt.json> -HumanSid <human-SID>

Without -Send, the browser stops at the outgoing preview. With -Send, the three browser cases are claude, codex and copilot; the terminal case is codex-console and needs -Send. A .send marker records each attempt before Send. Run each case once using the same receipt directory and distinct paths, then compare the receipts. Use -HarnessRetest only for an authorized harness retest. It also has its own path and counts toward the assignment's turn budget. Commands fail if a review or saved result is incomplete. No signed package is built here.

The gate uses the signed-in subscription and a private per-run copy of the required Claude or Codex subscription credentials. It selects Haiku for Claude, a small available Codex model at low effort, and the native MAI Code 2 flag for Copilot. Use -CodexModel when the default is unavailable for the subscription. The real profile settings are read only to compare hashes, and the native gate removes vendor credential environment variables. The live review and native read receipts contain the inert proposed edit and private diagnostic information; keep them out of Git.

For each edit, the gate verifies the target and proposed new text before Allow once, then checks the actual file, recorded permission prompt and answer, exit, recorded file change and complete coverage. It compares the complete returned rows from Browser Activity, the scoped Code extension host read and the CLI. The read-only Codex console leg types the exact Send challenge and presses Enter. It verifies process settlement, the saved exit and unchanged files. It then lists the records under two admitted indexes and opens the numbered saved search belonging to the second index.

For the Copilot B04 live activity check, add `-TwoEdits` with `-Agent copilot`. It asks to edit both fixture files in one turn, approves each proposed edit once, and checks that the live Tool activity list shows the ten saved events in order before opening Browser Activity and comparing it with the CLI. This mode does not open the editor. Use a fresh receipt directory for its one authorized turn and, only for a harness failure, one authorized retest.
