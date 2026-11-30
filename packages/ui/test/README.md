# UI test harness

DOM tests launch a Chromium browser with a fresh profile under the OS temporary
directory. Set AIRK_BROWSER to the executable path when the default Edge
installation is unavailable. For example, run the Help gate and the Windows
process ownership regression with:

    node --test packages/ui/test/help.dom.test.mjs packages/ui/test/windowsBrowserJob.test.mjs

On Windows, the harness starts the browser in a private Job Object using
Windows PowerShell. Closing the CDP session starts a bounded drain. The job
owner waits for process notifications and checks the kernel's active-process
count before reporting success. The launcher can exit before the browser
finishes, so only the empty job authorizes profile removal. A failed or timed
out drain fails teardown and leaves the profile for diagnosis. Profile removal
has no retry.
