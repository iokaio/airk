# Documentation reorganization

This folder holds the December 2026 reorganization of `docs/` as data and a script, so it can be applied again to a newer tree. Other work keeps adding and editing documents until the merge. A second run moves what arrived since the first and repoints its links.

## Purpose

The script moves the documents named in the move map with `git mv`. It then repoints every reference to them across the repository: Markdown and HTML links, and path strings in prose, code comments, scripts, tests and manifests. The new layout is described in the [documentation hub](../../../docs/README.md).

## Inputs

| File | Holds |
| --- | --- |
| `move-map.txt` | One rule per line, `old => new`. A path ending in `/` covers every tracked file under that folder, including files added later. `=` keeps a path in place inside a moved folder. |
| `exclusions.txt` | Files that are never edited, dated data whose paths are not live references, and links that are not checked. Each entry gives its reason. |
| `literal-edits.txt` | The few path spellings the scanners cannot see, such as a path built from parts in a script. |

The script reads the tracked file list from Git. It needs Python 3.10 or later and no packages.

## Outputs

`apply` changes the working tree and the index: renames, edited link targets and path strings. It writes no other file and makes no commit. `plan` and `check` only print.

## Use

Run from the repository root, in a clean working tree, as the verified human account.

```console
python scripts/dev/docs-reorg/docs_reorg.py plan --verbose
python scripts/dev/docs-reorg/docs_reorg.py apply
python scripts/dev/docs-reorg/docs_reorg.py check
```

1. `plan` lists each move and each path string it would change outside Markdown. Read the `string` lines. A line marked `BLOCKED` is a reference in a file that must not be edited, such as a wire fixture. Keep that document in place with an `=` rule, or leave its folder out of the map.
2. `apply` refuses while anything is blocked. It computes every edit against the old locations, moves the files, then writes the edits.
3. `check` exits 1 if a mapped file has not moved, a reference still names an old path, a literal edit is missing, or a relative link in any tracked `.md` or `.html` file does not resolve.

Commit the result of `apply` as its own commit. Keep hand-written documents in separate commits.

### Applying it to a newer branch

To rebase the reorganization, start from the newer `feat/workbench2`, restore this folder, and run `apply` again. Then commit, and cherry-pick the hand-written commits on top, in this order: `31af938fb` (documentation hub and history), `b6fab1395` (documents for AI agents, `llms.txt` and README pointers) and `f6e0e1dd9` (the pointer sentence in `CLAUDE.md` and `AGENTS.md`). The pointer commit links `docs/ai/README.md`, so it must follow the commit that adds that file. A run on a tree where the moves are already made changes nothing. It still repoints any reference to an old path that arrived later.

`docs/README.md` is a special case. The map moves the old index to `docs/history/superseded/` with the `no-retarget` flag, so links to `docs/README.md` keep pointing at that path. The new hub is added there by a hand-written commit. Until that commit is applied, links to `docs/README.md` do not resolve and `check` reports them.

## What the script leaves alone

- A `docs/` path below another folder, such as `server/docs/design.md` in a test corpus.
- An absolute local path, and a GitHub URL pinned to a tag or commit. Only `main` branch URLs are repointed.
- A bare file name in prose with no folder. Base names did not change, except `docs/grok-analyisis/`, which became `grok-analysis-2026-12-01/`.
- Files listed in `exclusions.txt`.

## Paths kept in place

These stay where they were because code, fixtures, packaging or published pages read the path, and changing them would need native test runs:

| Path | Read by |
| --- | --- |
| `docs/releases/` | Release tooling, model catalog fixtures and published release links |
| `docs/split/` | Wire fixtures and receipts under `fixtures/`, and a model catalog string in `airk-retrieval` |
| `docs/research/` | Tests and the container build read `contracts-v190/fixtures.json` |
| `docs/indexing/performance-plan.md` | Model catalog evidence strings |
| `docs/cli-reference.md`, `docs/cli.md`, `docs/headless-cli.md` | The generated CLI reference, its relative links, bundled Help and the CLI golden files |
| `docs/operations.md` | A runtime error message in `airk-store` |
| `docs/inspiration.md` | Links in shipped interfaces and the sealed Admin bundle |
| `docs/performance-improvements-1.8.2.md` | The `d6_archive_docs.py` test and published listing links |
| `docs/images/`, `docs/workbench/images/`, `docs/explorer/images/` | The VSIX packager, the downloads page and release notes |
| `docs/history/` existing files | The generated index checked by `scripts/dev/d6_archive_docs.py --check` |
