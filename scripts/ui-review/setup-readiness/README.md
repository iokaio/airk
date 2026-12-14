# VS Code setup readiness on the private Windows service

This driver uses the existing run callback in scripts/ui-review/fixture-hook.mjs. The ignored combined_reads::ui_review::capture_ui_review test owns and shuts down the service. The driver opens no editor or browser. It creates a fictional source folder and index in the disposable catalog, adds the index to another project through the CLI, and grants that project to the test window's real session.

Build and seal the VS Code output with npm run compile --prefix packages/vscode. Build the runner and matching debug CLI in one checked Cargo target, from the same Rust source:

~~~powershell
cargo test -p airk-cli --no-default-features --features test-i4-fixture --test combined_reads --no-run --locked --offline --timings
cargo build -p airkctl --features test-i4-fixture --bin airk --locked --offline --timings
~~~

Use a new checked TEMP and TMP under native Windows Temp or the checkout's approved -source-scratch sibling. Set AIRK_TEST_I4_AIRKCTL to the built airk.exe, AIRK_TEST_UI_NODE to Node, and AIRK_UI_REVIEW_DRIVER to the absolute path of this folder's driver.mjs. Set NODE_OPTIONS to --import= followed by the absolute file URL of scripts/ui-review/fixture-hook.mjs, as for the other private UI review drivers. Set AIRK_SETUP_READINESS_CLI_SHA256 and AIRK_SETUP_READINESS_SERVICE_SHA256 to the matching build's airk.exe and airksvc.exe hashes. Set AIRK_SETUP_READINESS_RECEIPT to a fresh absolute JSON file under the checked temp/setup-readiness folder in this checkout.

Run the hash-checked combined_reads test executable printed by Cargo:

~~~powershell
& $runner --exact combined_reads::ui_review::capture_ui_review --ignored --nocapture
~~~

The private receipt contains the native CLI status stdout, complete catalog detail and Progress replies, the observed setup rows, and the chosen timer delays and whether those timers fired. The test waits for native progress and reader state changes under deadlines. It checks the first text build, then the ready state, then the selected project row. It checks that the readiness timer stops when text becomes searchable and records the completed text job afterwards. The receipt omits the launch grant. Do not copy unredacted fixture paths into the public test fixtures.
