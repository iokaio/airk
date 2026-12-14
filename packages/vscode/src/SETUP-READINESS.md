# VS Code setup readiness

The extension host owns the folder observations in `setupObservation.ts`. The AIRK sidebar and status bar use the same snapshot through `serviceExtension.ts` and the shared setup rows. In a multi-root window, this surface checks only the first local workspace folder in VS Code's folder order. It does not infer readiness for the other roots from a project grant or from an open editor.

The host reads the existing folder resolver, index status and indexed job progress. An explicit check requested during a progress read waits for that read to settle, then reads once. When the text publication becomes ready, it resolves the folder once more before publishing the project and window rows. An unavailable agent inventory is optional and does not make required setup facts stale. A failed required read retains the last good facts and marks them as possibly out of date.

Progress reads concern one identified index. While the window has focus, the host schedules one read at a time. With the sidebar visible it waits 10 seconds after a read for the first five minutes of the observed build, then 30 seconds. With the sidebar hidden it waits 60 seconds because the status bar remains visible. A failed progress read retains the last reported count and also waits 60 seconds. The window stops polling when it loses focus, the service is unavailable, the index changes or the build ends. Returning focus starts one fresh read of an active build. Late replies from another folder, index or focus interval cannot change the current view.

Add this folder opens the prefilled editor Management form. A temporary service interruption keeps the draft in the editor tab. A review from an earlier service connection must be run again. A sent apply stays with the original request. Workbench search completion and opening a recent project by its catalog ID are kept with the owners of those routes.

Recent project shortcuts are stored in VS Code globalState. Two windows opening different projects at the same time can each write their own copy of the list, so one shortcut can be lost.
