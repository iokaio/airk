# UI test harness

The shared DOM harness uses the newest complete Chromium installation in
[Playwright's browser cache](https://playwright.dev/docs/browsers#managing-browser-binaries)
on Windows, macOS and Linux. Run `npx playwright install chromium` to provision it.
Set `AIRK_BROWSER` to use a specific executable, including for package-local
Playwright installs. Without an available executable the DOM tests skip and
show how to install or select one. The sidebar and usage render scripts use
the same browser selection. Windows Edge qualification requires `AIRK_BROWSER`
to name `msedge.exe` explicitly.

The harness creates a fresh profile under the test process's temporary directory.
The test browser disables browser extensions and component extensions with
background pages. These DOM tests load the Admin and editor JavaScript bundles
directly. The harness launches without a startup window, creates an
`about:blank` page through DevTools and attaches by the returned target ID.
The fixture owns that page even when the browser opens additional tabs.

Close Chromium before waiting for a fixture HTTP server to finish. If the
server hook runs first, call the harness helper `closeFixtureServer` to stop
listening and end its open connections.

On Windows, the harness disables OneAuth WAM for its isolated Edge process.
Edge account-change work can occupy the browser workers that handle
synchronous system font requests. A renderer waiting for a font cannot lay
out the Admin DOM or run its animation-frame observers.

On Windows, the chosen browser and its descendants enter a private Job Object at process
creation. After the browser-level CDP close, the harness terminates the job
and waits for the kernel to report zero active processes before removing the
profile. If a test worker exits abruptly, its launcher's input closes. The
launcher terminates the job on EOF, and Windows also kills the job when its
last handle closes. The existing job and launcher deadlines are 10 and 12
seconds. After the last job member exits, the launcher walks the leased profile
and probes each entry for delete access. The entire walk uses the time left on
the job deadline. Sharing, locking and mapped-file errors can wait, along with
access-denied errors whose native status identifies a pending deletion. A pending
entry is checked until it disappears or can be opened for deletion. The walk
probes reparse entries without descending into them. Regressions hold exclusive
handles on root files and a nested database across job drain, verify that handles
sharing delete access allow unlink, release an entry that Windows has marked for
deletion, and keep a locked bystander intact behind a nested junction.

The integrated browser suite supplies its private Edge profile path to the job
owner. After the job reaches zero active processes, the owner checks Edge
command lines for that exact profile and Crashpad directories beneath it. It
waits for those processes to signal exit and checks again before probing delete
access. The process and file checks share the original job deadline. A process
timeout records each remaining holder's PID, executable and role. Process
termination stays scoped to the private job. The integrated suite
records a failed browser verdict if shared Edge cleanup fails.

Each DOM harness profile has a sibling ownership marker bound to its UUID and
the canonical test temp root. A per-worker named pipe identifies a live owner
even if Windows reuses a PID. On startup, a worker claims stale markers,
checks each named job in the kernel, then removes its profile. The launcher
holds the marker against rename until its job closes. The sweep skips live
workers and unmarked directories, including profiles from older harness
versions. A directory replaced by a junction fails the containment check.
The marker survives incomplete removal. Only Windows `EBUSY`, `EPERM` and
`ENOTEMPTY` errors are retried, for at most seven retries within a two-second
backoff budget.

Run the focused CDP, worker exit, job ownership and profile controls from the
repository root:

    node --test --test-concurrency=1 packages/ui/test/browserCdp.test.mjs packages/ui/test/browserWorkerDiagnostics.test.mjs packages/ui/test/windowsBrowserJob.test.mjs packages/ui/test/browserProfileLifecycle.test.mjs

For back-to-back qualification, install the regular Admin and editor test
dependencies, explicitly set `AIRK_BROWSER` to `msedge.exe`, and compile the editor. Then run:

    npm run compile --prefix packages/vscode
    node packages/ui/test/runEdgeSuitesTwice.mjs

The runner executes the full Admin, shared UI and editor suites twice in
the same isolated temp root. After each pass it checks the recorded job names
against the Windows kernel and scans for remaining profiles and markers.

For installer qualification, put the CI-pinned Node 24.15.0 first on `PATH`,
compile the editor with it, select Microsoft Edge with `AIRK_BROWSER`, and run
`node packages/ui/test/runEdgeSuitesTwice.mjs --runs=20`. The runner prints
the resolved executables and runs one test file worker at a time. It stops the
series on the first failed suite. Each pass and suite has a TAP file, a startup
journal and a worker-exit report. A qualification failure includes an exit
before the worker emits its first result, even if the worker exits with code
zero. The worker-exit report records the last startup step and the profile,
marker and DevToolsActivePort state visible to the reporter.

The harness enables page events before the first caller command. A navigation
deadline or socket closure records the selected target, its attachment state
at connection, the initial frame, the request sequence and the recent CDP
events with timings. A load event and a navigation reply appear as separate
entries.

Node fatal errors and uncaught exceptions can leave a diagnostic report in
the printed private temp root. Reports exclude environment variables. A
Windows fail-fast can end a worker before Node writes a report. Retain the
worker-exit report and original exit status for that run.
