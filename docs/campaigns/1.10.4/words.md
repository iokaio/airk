# Words for G4 to G6

Agreed on 26 December 2026 after Astra and Fable checked each other's texts. The owner approved them the same day.

## Copy location (G4)

| When | On the page | For a screen reader |
| --- | --- | --- |
| Copied | Copied the location to the clipboard | Location copied. |
| The clipboard refuses | The location could not be copied. Select it and copy it yourself: *location, selectable* | The location could not be copied. |

## Freshness (G5)

| Case | Workbench | Terminal | Copied text |
| --- | --- | --- | --- |
| Watching off, a check has finished | Last checked 2 min ago · Watching off | last checked 2 min ago, watching off | AIRK last checked this folder on 2026-03-04 11:58 UTC, and watching is off. Later changes may be missing. |
| A watched Mac folder, or another folder checked without proof of every change | Last checked 2 min ago · Later changes may be missing | last checked 2 min ago, later changes may be missing | AIRK last checked this folder on 2026-03-04 11:58 UTC. Later changes may be missing. |
| Several such folders with different times | Oldest check 3 hours ago · Later changes may be missing | as of the last checks (Alpha last checked 2 hours ago, watching off; Beta last checked 2 min ago, later changes may be missing) | The oldest check of these folders was on 2026-03-04 09:00 UTC. Later changes may be missing. |
| Unknown for another reason, with a finished check | Freshness unknown · Last checked 2 min ago (warning) | unknown, last checked 2 min ago | It is not known whether the index is current. |
| No finished check, or a report about a part of a folder | Freshness unknown (warning) | unknown | It is not known whether the index is current. |
| The reader waited for its own refresh | Index current · checked just now | current | The index is current. |

If watching is off for all folders in the third row, Workbench adds "Watching off". The first three rows have no warning color. Details give each folder its own line. "Last checked" also replaces "Indexed" before a number of detected changes.

## Refresh (G6)

| Where | Words |
| --- | --- |
| Terminal, `--wait`, success | `Trip: refresh finished. 4 files in the index.` The number appears only if the status read after the wait belongs to this refresh. Otherwise `Trip: refresh finished.` |
| Terminal, every other case | Unchanged, with the job ID |
| Workbench | Refresh finished for Trip. |
| Admin | Refresh finished. Only if the job of that request succeeded |

No text says that files changed or that nothing changed.

## Next steps in Terminal after a Mac installation (G2)

The owner approved these words and the pictures of G4 to G6 on 26 December 2026. The text lives in `installers/unix-finish.sh.in`. One sentence about the short name depends on the Mac:

| Case | Sentence |
| --- | --- |
| `airk` already works | You can also type just airk. If a new window can't find it, see GUIDE.txt. |
| The folder is not on PATH | To type just airk, open a new window and try it. If Terminal can't find it, paste this line. (Then the `export` line.) |
| Another program has the name | Another command uses the name airk. Keep using the full path above. |
| The link is broken | The link at *path* does not work. Keep using the full path above. |
