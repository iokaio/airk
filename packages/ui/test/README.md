# UI test harness

The shared DOM harness starts a real Chromium browser with a fresh profile under
the test process's temporary directory. Set `AIRK_BROWSER` to select the
executable. The Windows teardown qualification uses Microsoft Edge.

On Windows, Edge and its descendants enter a private Job Object at process
creation. After the browser-level CDP close, the harness terminates the job
and waits for the kernel to report zero active processes before removing the
profile. If a test worker exits abruptly, its launcher's input closes. The
launcher terminates the job on EOF, and Windows also kills the job when its
last handle closes. The existing job and launcher deadlines are 10 and 12
seconds.

Each profile has a sibling ownership marker bound to its UUID and the
canonical test temp root. A per-worker named pipe identifies a live owner
even if Windows reuses a PID. On startup, a worker claims stale markers,
checks each named job in the kernel, then removes its profile. The launcher
holds the marker against rename until its job closes. The sweep skips live
workers and unmarked directories, including profiles from older harness
versions. A directory replaced by a junction fails the containment check.
The marker survives incomplete removal. Only Windows `EBUSY`, `EPERM` and
`ENOTEMPTY` errors are retried, for at most seven retries within a two-second
backoff budget.

Run the focused job ownership, worker crash and removal controls from the
repository root:

    node --test --test-concurrency=1 packages/ui/test/windowsBrowserJob.test.mjs packages/ui/test/browserProfileLifecycle.test.mjs

For back-to-back qualification, install the regular Admin and editor test
dependencies and compile the editor, then run:

    npm run compile --prefix packages/vscode
    node packages/ui/test/runEdgeSuitesTwice.mjs

The runner executes the full Admin, shared UI and editor suites twice in
the same isolated temp root. After each pass it checks the recorded job names
against the Windows kernel and scans for remaining profiles and markers.
