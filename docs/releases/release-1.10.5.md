# AIRK 1.10.5

[Release status and downloads](https://github.com/iokaio/airk/releases)

AIRK 1.10.5 fixes five problems that a tester reported in AIRK 1.10.4.

**Upgrading from 1.10.3 or earlier with excluded folders?** After updating, run Refresh now and wait for it to finish before moving or renaming an excluded folder. If you already moved or renamed it, exclude its new path too. [Why this matters for agent searches](known-issues.md#moving-an-excluded-folder-before-the-first-refresh)

## AIRK in VS Code

- AIRK's pages in VS Code work again after a long break. AIRK ends the session of a window that was idle for 30 minutes. After that, AIRK Nav, Management and Workbench showed "AIRK did not answer.", **Try again** changed nothing, and only **Developer: Reload Window** helped. Now the page opens a new session and answers. The fix is in the AIRK service, so update the AIRK installation to 1.10.5. The 1.10.5 extension with an older AIRK installation still needs the reload. ([Report 33](https://github.com/iokaio/airk-feedback/issues/33))

## Agents

- An agent that reopens a search result by its reference after the file was edited is now told that the file changed, and that it can read the file by its path or search again. Before, it was told that nothing an agent may read was there and to check the sharing settings, which were fine. A file that an agent may not read, a removed file and an unknown place still give that earlier answer, so the reply does not show that such a file exists. ([Report 45](https://github.com/iokaio/airk-feedback/issues/45))
- A read that starts after the last line of a file now says how many lines the indexed copy has, for example "The indexed copy of this file has only 4 lines. Choose lines from 1 to 4." Before, `airk read` said that the input or its limits were invalid, and the `read_source` tool asked for a larger `max_bytes`, which could not help. ([Report 47](https://github.com/iokaio/airk-feedback/issues/47))

## Folders and the command line

- `airk folder add` works again without `--storage` after you added a folder in AIRK Management. Management keeps each index in a folder of its own inside AIRK's data folder, and the command then found the data folder occupied and stopped with "AIRK could not find free storage for this name." Now it uses a folder with the name of the index inside the data folder, as Management does, and the review shows the place before you approve. ([Report 35](https://github.com/iokaio/airk-feedback/issues/35))

## Map change

- Map change no longer reports complete coverage when a JavaScript or TypeScript file that writes the target's name loads the target's file with `require("./file")`. AIRK does not follow the names that a script takes from `require()`, so such a caller was missing from the map without a word. Now the map says that its coverage is partial, gives its total as "at least", and names the first file and line with such a `require()` so that you can read it. The callers in that file are still not listed, and [some forms of `require()`](known-issues.md#map-change-does-not-list-callers-that-use-require) still get no note. A caller written with `import` is followed as before. ([Report 34](https://github.com/iokaio/airk-feedback/issues/34), [what Map change follows](../product/indexing/code-facts-and-relationships.md#queries))

## Install or upgrade

An ordinary upgrade from AIRK 1.10 keeps your folders, indexes and settings. If you use AIRK 1.9, follow the [upgrade instructions](release-1.10.0.md#install-or-upgrade).

## Known issues

- [Map change does not list callers that use `require()`](known-issues.md#map-change-does-not-list-callers-that-use-require).
- [Search can report the service busy for minutes after a restart](known-issues.md#airk-index-status-and-airk-search-can-report-the-service-busy-for-a-few-minutes-after-a-forced-stop). The cause is unknown ([report 49](https://github.com/iokaio/airk-feedback/issues/49)).

See [known issues](known-issues.md).
