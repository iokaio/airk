# Manual checks before the 1.10.3 release

The owner works through this list on the installed release candidate, after the upgrade from 1.10.2. It takes about 45 minutes. AIRK 1.10.3 is published only after it has passed.

Mark each item **Pass**, **Fail** with a note, or **Not tried**. A failed item stops the release unless the owner defers it as a known issue.

## Prepared for you

- The candidate is installed over 1.10.2 on this computer, with the matching VS Code extension.
- Three practice folders exist: one over the size limit, one with many generated files, and one small folder. They hold invented content only.
- A group of ten small folders exists for item 6.

## Checks

| # | Check | How | Expected | Result |
| --- | --- | --- | --- | --- |
| 1 | The upgrade kept everything | Open **Folders** in Admin, then run a search that you know. | Your folders, exclusions and settings are as before. The search gives the same result. | Pass |
| 2 | A folder over the limit | Add the large practice folder. | The review names the subfolders to leave out, with sizes. You can change the choice. The rest is indexed. | Pass |
| 3 | Your own choice | On that folder select **Choose what to leave out** and pick another subfolder. | The review says whether the folder then fits. The index refreshes. | Pass |
| 4 | Generated files | Add the practice folder with generated files, then open **Exclusions**. | You see what was left out and why. **Keep in the index** brings one folder back. | Pass |
| 5 | Existing indexes are only advised | Open **Exclusions** of a folder that you had before the upgrade. | At most a suggestion. Nothing was left out by itself. | Pass |
| 6 | A group with many folders | Search the group of ten folders, open its overview, and run `airk index status --in` with its name. Repeat each once. | Complete answers every time. | Pass |
| 7 | A renamed exclusion | In the small folder exclude a subfolder in Admin, then rename it in Explorer. Open the folder in Admin. | A note says that the excluded path is gone. | Pass |
| 8 | A file in use | Open a Word or Excel file in the small folder and refresh the index. | The other files are indexed. The open file is named. | Pass |
| 9 | What a job is doing | Watch the folder of item 2 while it is indexed. | The page names the step and shows progress. | Pass |
| 10 | Workbench and VS Code | Search in Workbench in the browser and in VS Code, and open a citation. | Results, preview and file paths look right. | Pass |
| 11 | An agent | Ask Claude Code or Codex a question about an indexed folder. | The agent uses AIRK and cites files. | Pass |
| 12 | Setup says what it cleaned up | Read the last page of the upgrade, or the saved copy that the coordinator shows. | It names what stayed and why, in words that you understand. | Pass |

## Result

Accepted by the owner on 26 December 2026 on the signed candidate built from `ea97ddcdb`, with one change: "The list of excluded files and folders should be collapsed by default and allow the user to expand to see them." The rest was accepted as it is, without a note for a single item.

The change was made the same day: **Left out of the index** and **Skipped links** on the Folders page are closed until the user opens them, in the browser and in VS Code. The summary with the number of files stays visible.
