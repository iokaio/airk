# Documentation reorganization

This folder holds the December 2026 reorganization of `docs/` as data and a script, so it can be applied again to a newer tree. Other work keeps adding and editing documents until the merge. A second run moves what arrived since the first and repoints its links.

It also holds the [archive moves for AIRK 1.10](#archive-moves-for-airk-110), which run from their own map. `move-map.txt` is the December map and stays as a record: do not run it again.

## Purpose

The script moves the documents named in the move map with `git mv`. It then repoints every reference to them across the repository: Markdown and HTML links, and path strings in prose, code comments, scripts, tests and manifests. The new layout is described in the [documentation hub](../../../docs/README.md).

## Inputs

| File | Holds |
| --- | --- |
| `move-map.txt` | One rule per line, `old => new`. A path ending in `/` covers every tracked file under that folder, including files added later. `=` keeps a path in place inside a moved folder. |
| `exclusions.txt` | Files that are never edited, dated data whose paths are not live references, and links that are not checked. Each entry gives its reason. |
| `literal-edits.txt` | The few path spellings the scanners cannot see, such as a path built from parts in a script. |
| `readme-pointer.patch` | The two pointer paragraphs for the root `README.md`, placed under its title, before the opening paragraph. It is hand-written content kept here so it can be applied to a newer README. The script does not read it. |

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

This recipe served the December 2026 merge and is kept as a record of it.

`docs/reorg` was cut from `e5291f222`. Its commits fall into three groups:

- **Tool commits** change only this folder: `16c021cd6`, `7df3d3637`, `d0bbd20c2`, `bfb764a63` and the commit that added this recipe. List them with `git rev-list --reverse e5291f222..docs/reorg -- scripts/dev/docs-reorg`.
- **Generated commits** are output of `apply`: `8e446e1dc` and `9076a6a1a`. Never cherry-pick them. Run `apply` on the newer tree instead.
- **Hand-written commits**: `31af938fb` (documentation hub and history), `b6fab1395` (documents for AI agents, `llms.txt` and README pointers) and `f6e0e1dd9` (the pointer sentence in `CLAUDE.md` and `AGENTS.md`).

Run these steps from the repository root of a new branch cut from the newer head, in a clean working tree:

```console
git cherry-pick $(git rev-list --reverse e5291f222..docs/reorg -- scripts/dev/docs-reorg)
python scripts/dev/docs-reorg/docs_reorg.py plan
python scripts/dev/docs-reorg/docs_reorg.py apply
git commit -s -m "Reorganize docs by audience and status, and repoint references"
git cherry-pick 31af938fb
git cherry-pick --no-commit b6fab1395
git checkout HEAD -- README.md
git commit -s -m "Add documents for AI agents and llms.txt"
git apply --index scripts/dev/docs-reorg/readme-pointer.patch
git commit -s -m "Point readers and agents to the documentation hub from the README"
git cherry-pick f6e0e1dd9
python scripts/dev/docs-reorg/docs_reorg.py check
```

- `plan` must end with `0 blocked, 0 problems`. A new document under a folder rule moves with its folder. A new file directly under `docs/` stays where it is unless the map names it, so read the plan and add a rule for it.
- `b6fab1395` was written against the README opening at `e5291f222`. Its README hunk conflicts with the rewritten opening, so step 7 keeps the newer README and the pointer comes from `readme-pointer.patch` instead.
- The patch matches the README title and its opening paragraph, not the version line, which changes with each release. If `git apply` fails, the title or the opening paragraph has changed. Regenerate the patch against the new opening, keeping the two paragraphs word for word, and commit it here first.
- The `CLAUDE.md` and `AGENTS.md` pointer commit links `docs/ai/README.md`, so it must follow the commit that adds that file. The repository has had no root `CLAUDE.md` since AIRK 1.9, so only `AGENTS.md` carries the pointer now.
- Then run `pwsh -NoProfile -File scripts/check-repo.ps1` and `git diff --check <base>..HEAD`.

A run on a tree where the moves are already made moves nothing. It still repoints any reference to an old path that arrived later.

`docs/README.md` is a special case. The map moves the old index to `docs/history/superseded/` with the `no-retarget` flag, so links to `docs/README.md` keep pointing at that path. The new hub is added there by a hand-written commit. Until that commit is applied, links to `docs/README.md` do not resolve and `check` reports them.

## Archive moves for AIRK 1.10

On 24 December 2026 the pages that describe earlier versions moved to `docs/archives/<their path under docs/>`. The decisions and reasons are in `docs/campaigns/docs-reorg/dispositions.tsv`.

| File | Holds |
| --- | --- |
| `archive-map.txt` | The archive moves, in the move map format. |
| `archive-map.exclusions.txt` | Exclusions for this map, added to `exclusions.txt`. It freezes the plan and the dispositions table, which name the old paths on purpose. |
| `archive-pages.tsv` | For each archived page or folder: the versions it describes and the AIRK 1.10 page that replaces it. |
| `archive_notices.py` | Writes the opening notice of each archived page and the table in `docs/archives/README.md` from `archive-pages.tsv`. |
| `link_snapshot.py` | Lists every link and fragment that touches a page of a map, and compares the lists made before and after the move. |
| `disposition_coverage.py` | Checks that the dispositions table decides every document exactly once. |
| `doc_inventory.py` | Prints one row of facts for each document: size, last change, inbound links and title. It decides nothing. |

`docs_reorg.py --map <file>` runs a named map in place of `move-map.txt`. `exclusions.txt` still applies. A file named `<map>.exclusions.txt` beside the map adds exclusions, and `<map>.literal-edits.txt` gives its literal edits, where `<map>` is the map's name without `.txt`. The literal edits of `move-map.txt` are not used.

To archive another page, run from the repository root in a clean working tree:

1. Add its rule to `archive-map.txt` and its row to `archive-pages.tsv`. Confirm with `git grep` that no code, test, fixture, contract or packaging file names the path. If one does, leave the page in place and give it a notice.
2. Record the links before the move, in a file outside the repository:

   ```console
   python -B scripts/dev/docs-reorg/link_snapshot.py snapshot --map scripts/dev/docs-reorg/archive-map.txt --side old --out <before.tsv>
   ```

3. Read the plan, then apply it. `plan` must end with `0 blocked, 0 problems`, and each `string` line must be a path that should change.

   ```console
   python -B scripts/dev/docs-reorg/docs_reorg.py plan --verbose --map scripts/dev/docs-reorg/archive-map.txt
   python -B scripts/dev/docs-reorg/docs_reorg.py apply --map scripts/dev/docs-reorg/archive-map.txt
   ```

4. Compare the links. The comparison must report `0 missing or changed`.

   ```console
   python -B scripts/dev/docs-reorg/link_snapshot.py snapshot --map scripts/dev/docs-reorg/archive-map.txt --side new --out <after.tsv>
   python -B scripts/dev/docs-reorg/link_snapshot.py compare --map scripts/dev/docs-reorg/archive-map.txt <before.tsv> <after.tsv>
   ```

5. Write the notices and the index with `python -B scripts/dev/docs-reorg/archive_notices.py apply`.
6. Update the page's row in `docs/campaigns/docs-reorg/dispositions.tsv`.
7. Run the checks. Each must report `0 problems`.

   ```console
   python -B scripts/dev/docs-reorg/docs_reorg.py check --map scripts/dev/docs-reorg/archive-map.txt
   python -B scripts/dev/docs-reorg/archive_notices.py check
   python -B scripts/dev/docs-reorg/disposition_coverage.py
   python -B scripts/dev/d6_archive_docs.py --check
   python -B -m unittest scripts/tests/test_docs_reorg.py
   ```

Move a statement that still holds in 1.10 to the current page that owns its subject before archiving the page it was on.

## What the script leaves alone

- A `docs/` path below another folder, such as `server/docs/design.md` in a test corpus.
- An absolute local path, and a GitHub URL pinned to a tag or commit. Only `main` branch URLs are repointed.
- A path inside a commit, as in `git show <commit>:docs/...`.
- A named map and the input files beside it.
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
