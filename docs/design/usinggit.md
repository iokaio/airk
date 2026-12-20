# Using local Git history in AIRK

**Proposal for an owner decision · 20 December 2026 · source snapshot `tylerje/trim-usinggit` at `9f5cb12e3`.** Nothing here is approved, built or measured. One independent peer review round is incorporated. Where the reviewer and I still differ, a **Peer disagreement** note gives both positions.

The owner asked how local Git history, on the current or other branches, could help AIRK answer questions a developer has while working, given the [Trim campaign](../drastically-simplify.md).

## Recommendation

**Ship no history feature in 1.10. After 1.10, approve one trial: the user asks what their branch has committed relative to a local base branch, on their own CLI and Workbench routes.** The history reader runs inside the service. It reads the repository's Git files on request within fixed budgets, starts no process, uses no model, contacts no network and writes nothing to the repository. The trial returns commit IDs, commit dates and paths that are in the index today. It returns no commit message, no author, no content from old revisions and nothing to agents.

Approving the trial approves nothing after it. Joining history to Map change, test co-change evidence, other branches, file history and agent access are separate decisions, each taken with the trial's measurements.

The trial's whole surface is:

- `--focus history` and `--since <local-branch>` on the proposed `overview` read, with the same view in Workbench.
- One reviewed consent per repository, default off, in Admin and the matching local management command.
- `verify` on a history citation.

This needs the owner's decision because the Trim design currently says the opposite. It tells repository discovery never to "turn Git metadata into search results" ([search-and-locations.md:38](../drastically-simplify/search-and-locations.md#L38)). It keeps "Git execution" outside the product ([drastically-simplify.md:153](../drastically-simplify.md#L153)). It defers `--changed` and `--staged` "until a separate decision on Git access" ([search-and-locations.md:133](../drastically-simplify/search-and-locations.md#L133)). This proposal is that decision. It keeps the promise that AIRK "runs no Git commands" ([skills.md:59](../drastically-simplify/skills.md#L59)).

## The questions, ranked

The ranking weighs how often a developer asks the question and what AIRK adds beyond `git` and the editor, against cost and privacy risk. H1 to H5 are the slices in [After 1.10](#after-110).

| # | Question | What AIRK adds | Where the answer would appear | Slice |
| --- | --- | --- | --- | --- |
| 1 | What has my branch committed relative to its base, and what might those changes affect? | Git lists the changed files. AIRK maps them to consumers, tests and requirements in one read. | `overview --focus history` lists the changes. `map --since <base>` maps them. | H1, H3 |
| 2 | What last changed this file, and when? With decision 6: by whom and with what stated reason? | The facts of `git log`, attached to a citation. | `map <path> --focus history` | H2 |
| 3 | Which other local branches hold commits my branch cannot reach, and does any of it touch what I am changing? | Other branches' work filtered to the current target. This helps when several worktrees share a repository. | `overview --focus history` and `map <target> --focus history` | H4 |
| 4 | Which tests and files changed in the same commits as this file? | A test or consumer candidate where no static reference exists, labeled **inferred**. | `map <path> --focus history` | H5 |
| 5 | When did this requirement ID or symbol appear or disappear? | A requirement traced through time. | `map <id> --focus history` | Later |
| 6 | Which commit last changed this line? | Editors already show this. | Detail on `read` and `verify` | Later |
| 7 | Can I recover code that was removed? | Finding and reading a deleted file or an earlier version. | A `read` of a path at a commit | Later |

Questions 1 to 4 need only commits and directory listings. Questions 5 to 7 need the content of old revisions, which costs more and can expose deleted secrets.

**Left out, because each needs a model, a remote service or profiling of people:** meaning-based search over history, rankings of who knows a file, pull requests, reviews, issues, CI results and anything that requires a fetch. AIRK also infers no motive. If decision 6 allows it, AIRK can quote a commit's subject, and it can already cite an indexed decision record that names a change. Both are stated reasons and neither establishes why a change was made.

## Decisions for the owner

| # | Decision | Recommendation |
| --- | --- | --- |
| 1 | May Git history become evidence in AIRK results? This reverses [search-and-locations.md:38](../drastically-simplify/search-and-locations.md#L38) for repositories that opt in. | Yes, as a trial after 1.10: H1 only, on the user's own routes. |
| 2 | Does anything belong in 1.10? | No. AIRK's existing Git reader, described [below](#what-airk-does-with-git-today), stays or goes on Trim's own evidence. It still has a caller. It is deleted only if removing the hook module leaves it with none after a clean compile and Clippy ([AGENTS.md:40](../../AGENTS.md#L40); [Decision 180](../campaigns/workbench-v2/decisions.md#decision-180--no-backward-compatibility-remove-unused-code-even-if-indexes-must-be-rebuilt)). If it goes, record the last commit that contains it in the Trim ledger. Nothing here commits to restoring the hook module. |
| 3 | Who consents, and to what? | One reviewed consent per repository and worktree, default off, never inherited by a repository found later. It lets AIRK parse that repository's commits and directory listings. What a reply may show is decided for each row by the [access order](#access-order). |
| 4 | How does AIRK read Git data? | In process. Never by running `git` and never through libgit2. Choose the reader in H0 by comparing two candidates on the same fixtures: primitives extracted from AIRK's existing reader, and a minimal audited library. See [the options](#how-to-read-git-data). |
| 5 | When do agents get history? | Not in the trial. Every agent route refuses in the same way. Decide after H1 has demonstrated the access rules, and then with no free text, no identities, no branch names and no raw commit IDs. |
| 6 | Are commit subjects and author names shown to the user? | Not in H1. Decide with file history (H2), where they are the answer. If shown: on the user's own routes only, labeled as text recorded in the commit and not verified. |
| 7 | Which bases may `--since` name? | In H1, one exact local branch. Tags, remote-tracking branches such as `origin/main` and commit IDs wait for a separate qualification. |
| 8 | Are linked worktrees and submodules read? | Not in H1. A linked worktree gets a typed refusal and needs the separate qualification listed under [What either reader must do](#what-either-reader-must-do). A submodule pointer is never crossed, and paths below it are withheld. |
| 9 | May a reply name a path that was deleted, renamed away or exists only on another branch? | Not in H1. Such changes are withheld behind one generic gap. Showing these names needs an explicit scope decision. |
| 10 | When are old-revision content (questions 5 to 7) and any stored history table decided? | Later, as two independent decisions, each with its own contract review. Storage is decided together with its invalidation, revocation and deletion rules. |

> **Peer disagreement: which trial comes first.** The reviewer would start with test co-change evidence (question 4): for one current source file, how often up to four already-authorized test files changed in the same commits. It needs no branch comparison, no base selector and no branch name, so it discloses less. I keep the branch comparison first. It is the top-ranked question, and Trim has already designed its consumer, the [path-list pilot](../drastically-simplify/search-and-locations.md#review-a-list-of-changes), and deferred `--changed` only for want of a decision on Git access ([search-and-locations.md:133](../drastically-simplify/search-and-locations.md#L133)). Co-change evidence is inferred and needs counting rules that no source establishes yet ([H5](#later-slices)). The reviewer also ranks question 4 above question 2. I agree if decision 6 withholds subjects and authors, because a file history without them says little. Either trial fits the rules below, and the owner can choose the reviewer's.

## The first trial, H1: what has my branch committed?

### A worked example

`main` and `topic` both start at commit X. `main` then changes `P`. `topic` adds `Q`, removes `Q` again, then edits `R`. On `topic`, `rk overview --focus history --since main` reports:

- **Base:** X, the one best common ancestor of the two branch tips.
- **Activity:** three commits, those reachable from `topic` and not from `main`.
- **Net changes:** `R`, modified. `Q` is absent because X and the tip agree about it. `P` is absent because `topic` never changed it.
- **Impact:** none in H1. After H3, `map --since main` would start Map change from `R` alone. If the index publication is older than the tip or lacks `R`, the reply states that gap and marks the consumers of `R` unchecked.

### What the reply means

- **Activity** is the set of commits reachable from the current tip H and not from the base tip B, which Git writes as [`B..H`](https://git-scm.com/docs/gitrevisions#_specifying_ranges). It needs no common ancestor. A commit with one parent touches a path when its directory listing differs from its parent's there, in content or in file mode. A first commit is compared with an empty listing. A merge commit is listed as a merge and credited with no paths. The commits it brought in appear themselves when they are in the range.
- **Net changes** compare the listing of the best common ancestor with the listing of H. A mode-only difference is reported as modified, with the kind `mode`.
- **The base is not where the branch started.** Git's [best common ancestor](https://git-scm.com/docs/git-merge-base) moves forward whenever the base branch is merged in. The reply says "base" and never "fork point".
- **Order.** Activity is newest first by commit date, then by commit ID. Net changes are in path order.

| Situation | Reply |
| --- | --- |
| One best common ancestor | `compared`: activity and net changes. |
| H is the base tip or one of its ancestors | `nothing_ahead`, stated in words, with empty lists. |
| The current branch is the base branch | `same_branch`: an explicit self-comparison that asks for another `--since`. |
| Detached HEAD | Compared from the HEAD commit and shown as detached. |
| A branch with no commits | `no_commits`. |
| Several best common ancestors, as after criss-cross merges | `ambiguous_base`: activity is still exact. Net changes are withheld. |
| Both ancestries walked to their ends with no shared commit | `unrelated`: activity, and no net changes. |
| The walk stopped at a budget | `unknown`: no rows and no claim about the base, the activity or the net changes. |

The existing reader cannot produce these. Its range walk collects every ancestor of the base and then fails unless the base is an ancestor of the head ([store.rs:925-952](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L925)), so it rejects any pair of diverged branches.

### Scope

- **Routes.** The user's CLI, Workbench and editor view, including copied and exported results. `/mcp`, the equivalent `/api/v1` tool reads and `airk mcp call` refuse.
- **Repositories.** A `.git` directory inside an approved folder, with SHA-1 objects and file-based branches. A linked worktree, a shallow or partial clone, alternates, replace refs, grafts, SHA-256 objects and reftable storage each get a typed refusal. Commit-graph and multi-pack-index files are skipped if H0 shows that is sound.
- **Reply, per repository.** The branch or detached HEAD, the HEAD commit, the base branch and whether it was named or defaulted, the base commit, the outcome, the activity with each commit's ID, date and eligible paths, the net changes, the history coverage, the publication the paths were checked against, and "Uncommitted changes are not included."
- **Storage.** The consent is the only thing persisted. Answers are transient.

### Acceptance criteria

- With consent off, every route behaves exactly as it does without this feature.
- Every agent route returns one refusal, identical whether history is on, off, unsupported or absent.
- Access is settled before any Git file is opened. Two fixtures that differ only in hidden data give identical replies, counts, order, pages, errors and diagnostics.
- The history reader starts no process. The reviewed start roster is unchanged and the read works on a machine with no Git installed. The CLI may still start the service as it does today ([product-design.md:20](../drastically-simplify/product-design.md#L20)).
- A read leaves the repository byte-for-byte unchanged and creates no file.
- Every object used is checked for type, size and ID.
- The CLI, Workbench, the editor view and copied or exported results agree for the same effective inputs ([AGENTS.md:41](../../AGENTS.md#L41)), and each rechecks access when it delivers.
- Changed, unreadable, incomplete, unsupported and corrupt repositories each return their own typed result. None is presented as "no changes".

### Independent test cases

A script builds each fixture repository from commits written out by hand, so expected results come from the script and not from the reader ([AGENTS.md:76](../../AGENTS.md#L76)).

| Case | Expected |
| --- | --- |
| The worked example | Base X, three commits, `R` as the only net change. |
| `main` merged into `topic`; a criss-cross; a revert | The merge is listed with no paths and `main`'s commits are not counted. `ambiguous_base` with exact activity. The reverted file is in the activity and not in the net changes. |
| Detached HEAD, no commits, H equal to the base, the base branch itself, unrelated histories | The outcomes in the table above. |
| Consent off, then on; a nested repository created afterwards | Unavailable everywhere, then available on the user's routes. The new repository has no history until it is reviewed. |
| Pairs that differ only in an excluded path, a commit touching only excluded paths, an extra branch or a nested repository | Identical replies. |
| Commits that add and remove `.env` and a `.pem` file; a deleted file; a file renamed out of an excluded directory | No such name appears and those commits are not counted. One generic gap. The rename is not followed. |
| Agent routes with consent on, with changed scope and headers | The uniform refusal every time. |
| Consent revoked during a read, between pages, before a copy and before `verify`, through an injected observer | Nothing is delivered after the revocation. |
| A new request after a file is saved and indexed at an unchanged HEAD; an exclusion moved; a replayed stale continuation | The same activity, checked against the new publication. The newly excluded path drops out. The stale-continuation error. |
| During one read: a switch to another branch at the same commit, a moved tip or a replaced root | `history_changed`, retryable, with no partial rows. |
| During one read: a changed policy, selection or publication | The existing stale result, with no partial rows. |
| A base beyond the scan budget; a deadline reached mid-walk | `unknown` with incomplete coverage and no boundary commit, date or count. `--strict` exits nonzero. |
| `git gc` during and after reads on Windows; a locked file | Maintenance succeeds. A read that lost a file reports `history_unreadable`. |
| One corrupted object; one object of the wrong type or size | `history_corrupt` for that repository. Search and other repositories still answer. |
| Each unsupported layout; a submodule inside a supported repository | The typed reason. The parent repository answers, and nothing at or below the pointer is opened or named. |
| A Windows case collision and reparse point; a macOS normalization difference; a Linux non-UTF-8 name and symbolic link | The path is a gap and is never guessed. No alias is followed. |
| A read-only batch that mixes a history read with ordinary reads | Each item has its own result. A history refusal fails only its item. |
| The three evaluation repositories ([acceptance-criteria.md:63](../drastically-simplify/acceptance-criteria.md#L63)) | Time, bytes read and commits examined are recorded as measurements. They are not a gate. |

## What AIRK does with Git today

| Current behavior | Source |
| --- | --- |
| Repository discovery checks for `.git`, `.hg`, `.svn` and `.jj` at a root and, on request, its immediate children, under a two-second cooperative deadline. For a `.git` file it makes a 4,097-byte probe, reports truncation above 4,096 bytes and opens nothing behind the text. The module states "Never registration or Git execution." | [source_observations.rs:2](../../crates/airk-kernel/src/source_observations.rs#L2), [:12](../../crates/airk-kernel/src/source_observations.rs#L12), [:157-160](../../crates/airk-kernel/src/source_observations.rs#L157), [:197-207](../../crates/airk-kernel/src/source_observations.rs#L197), [:245-297](../../crates/airk-kernel/src/source_observations.rs#L245); [source_read.rs:33-52](../../crates/airk-ingest/src/source_read.rs#L33) |
| Indexing permanently excludes every `.git` directory. The code says these exclusions "cannot be re-included". | [lib.rs:1631-1641](../../crates/airk-ingest/src/lib.rs#L1631) |
| Ignore handling reads `.gitignore` and `.git/info/exclude`. It refuses a `.git` that is not a plain directory or that has a `commondir`, which is how a linked worktree looks. | [policy_ignore.rs:251-284](../../crates/airk-ingest/src/policy_ignore.rs#L251), [:310-314](../../crates/airk-ingest/src/policy_ignore.rs#L310) |
| An indexed revision is a publication, identified by an incarnation, a sequence and a digest. I found no code that records a Git commit with a publication. The short hashes in the Trim mocks are illustrative. | [runtime.rs:46-59](../../crates/airk-kernel/src/current/runtime.rs#L46); [indexing CONTRACT.md:30-33](../../crates/airk-kernel/src/current/indexing/CONTRACT.md#L30); [gallery README.md:7](../drastically-simplify/README.md#L7) |
| File-system events are hints. Durable intents and periodic inventory decide what changed. Trim requires detecting a change at an unchanged HEAD, so freshness must not depend on Git. | [watcher.rs:2](../../crates/airk-kernel/src/watcher.rs#L2), [:315-320](../../crates/airk-kernel/src/watcher.rs#L315); [indexing CONTRACT.md:19-26](../../crates/airk-kernel/src/current/indexing/CONTRACT.md#L19); [acceptance-criteria.md:23](../drastically-simplify/acceptance-criteria.md#L23) |
| T06 to T11 are pending at this snapshot. Deeper repository discovery (T06) and Map change relationship evidence (T11) exist as plans. | [phase-trial.md:40](../campaigns/trim/phase-trial.md#L40); [trim-plan.md:128](../trim-plan.md#L128), [:133](../trim-plan.md#L133) |
| The service contains a 1,473-line in-process Git reader, written for the Bearing agent hooks: "The product never runs Git." It resolves HEAD, branches and tags, walks commit parents, and reads loose and packed objects through read-only directory handles with byte, time and depth limits. | [store.rs:2](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L2), [:16-30](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L16); [agent_assist CONTRACT.md:1446-1479](../../crates/airk-core/src/agent_assist/CONTRACT.md#L1446) |
| That reader is compiled and called from the hook module, which Trim's release scope retires. The Trim plan and the removal inventory do not name it. This branch's copy of the ledger does not either. The live [campaign ledger](../campaigns/trim/ledger.md) names it in its entries for this research. | [service_runtime.rs:19](../../crates/airk-service/src/service_runtime.rs#L19); [agent_hooks.rs:54](../../crates/airk-service/src/service_runtime/agent_hooks.rs#L54), [:1842-1849](../../crates/airk-service/src/service_runtime/agent_hooks.rs#L1842); [drastically-simplify.md:150](../drastically-simplify.md#L150) |
| One production path starts the `git` program: a five-second check in the CLI before it edits an agent's configuration file. | [eligibility.rs:169-201](../../crates/airkctl/src/agents/config/eligibility.rs#L169); [check-self-spawn.py:120-123](../../scripts/check-self-spawn.py#L120) |
| The VS Code extension collects the editor's own list of changed files and forwards it to a review read, so AIRK does not compute it. | [workingTree.ts:75-81](../../packages/vscode/src/workingTree.ts#L75); [workbenchImpact.ts:86-94](../../packages/vscode/src/workbenchImpact.ts#L86); [review.rs:69-81](../../crates/airk-core/src/changes/review.rs#L69) |

## How this fits Trim

Trim's reads and its six MCP tools are proposals too: T06 to T11 are pending, and the current tool catalog still differs ([mcp-and-skills.md:59](../drastically-simplify/mcp-and-skills.md#L59)). Trim asks to prefer "a new view or argument on an existing read" ([mcp-and-skills.md:130](../drastically-simplify/mcp-and-skills.md#L130)), and the proposed `overview` and `map` already take `--focus` ([cli.md:83](../drastically-simplify/cli.md#L83), [:85](../drastically-simplify/cli.md#L85)). History therefore adds no command and no tool.

| Proposed Trim surface | In the trial | Later, each by its own decision |
| --- | --- | --- |
| `overview` | `rk overview --focus history [--since <local-branch>]`, and the same view in Workbench and the editor | Other local branches (H4) |
| `map` | Nothing | `rk map --since <base>` (H3). `rk map <path> --focus history` (H2, H5). |
| `verify` | Checks a history citation | The same |
| `read` and `read_source` | Nothing | Reading a path at an old commit is question 7 and is deferred with decision 10. |
| Management | A reviewed consent change in Admin and the matching local command. Never in MCP. | The same |
| `project_overview` and `map_change` | Refuse | `focus=history` and `since` on both, under decision 5. The catalog stays at six tools. |
| `search`, `related_code`, `airk_help` | Unchanged. Help describes the feature and its refusals. | Unchanged |

Not added: `log`, `blame`, `diff` or `branch` commands, a seventh MCP tool, history in `--refresh`, a watcher on `.git`, or any background walk. An ordinary `tests` focus starts no history walk. Co-change evidence appears only on an explicit history request.

**History rows use Trim's evidence labels.** A commit that changed a path is **observed** in the repository's history. Paths that changed together are **inferred** to be related. History never establishes why a change was made or whether it is compatible. Each row shows its role, basis, commit and path, and whether it was checked, as [Why a result is here](../drastically-simplify/search-and-locations.md#why-a-result-is-here) requires.

**History coverage is a fourth disclosure, separate from the three Trim keeps distinct** ([search-and-locations.md:49-53](../drastically-simplify/search-and-locations.md#L49)). A reply says whether the walk was complete. It never folds that into index freshness.

**Contract review comes before code.** The consent is a new stored setting. The focus value, the outcomes, the typed results and the witness are new wire shapes. Each needs a recorded decision first ([AGENTS.md:24](../../AGENTS.md#L24); [trim-plan.md:49-59](../trim-plan.md#L49)).

## Rules for every history read

### Who grants what

- **Consent is bound to identities.** It names the stable folder identity, the repository's relative root and the identity of that worktree's `.git` directory. A replaced root, a moved repository or a swapped `.git` voids it.
- **Nothing inherits it.** A repository found later, including a new child of a consenting one, has no history until it is reviewed. Approving a folder, editing a group, choosing a client default or connecting a client never turns history on.
- **Consent to parse is not permission to show.** Branches share one object store, so reading any history means parsing commits and directory listings that belong to all of them. The consent covers that parsing. Each row is then admitted or withheld by the access order.

### Access order

1. Resolve the effective selection exactly as for any read: authorized folders, the group or location with whole, root-qualified path components ([index_catalog.rs:162-206](../../crates/airk-core/src/index_catalog.rs#L162)), exclusions, then request narrowing ([search-and-locations.md:38-45](../drastically-simplify/search-and-locations.md#L38)). A subtree selection can include several repositories, each needing its own consent. A repository selection stops at nested checkouts.
2. Refuse agent routes ([mcp-and-skills.md:25-28](../drastically-simplify/mcp-and-skills.md#L25) lists the routes).
3. Keep the repositories whose consent still matches their identities. If only some selected repositories qualify, answer for those and report one generic gap that neither names nor counts the rest.
4. Only now open Git files, under the [scan budget](#budgets).
5. Build the allowlist: regular files admitted in the selected publication today, inside this repository's own boundary, within the selection and the request's filters.
6. Keep a changed path only if it is on the allowlist. Both sides of every comparison are filtered before any limit, count, ranking or total. A path that is deleted, renamed away, present only on another branch, excluded, ignored or below a nested repository or submodule pointer is withheld. All such paths together produce one generic gap.
7. Drop each commit left with no eligible path. It is not counted.
8. Apply the visible limits, order and paging.
9. Recheck authority and identities at delivery: for a reply still in flight, each page, each copy or export and each verification. If agents are admitted later, the same holds for `/mcp`, the equivalent HTTP reads and `airk mcp call`.

Renames are never followed. A renamed file appears as an added path, if the new path is eligible.

### What a reply may contain

- **Structural facts only.** The trial returns commit IDs, commit dates, eligible paths, change kinds, outcomes and coverage.
- **No free text and no identities.** No subject, message body, author, committer or email is returned. A substring screen such as the existing one ([prompt.rs:776-827](../../crates/airk-core/src/agent_assist/prompt.rs#L776)) cannot guarantee that arbitrary text holds no email or secret, so this proposal makes no such guarantee and returns no such text. Decision 6 can change that for the user alone.
- **Names are data.** Paths and branch names come from the repository and may hold misleading text. Replies carry them as bounded, quoted fields and never as guidance. The only branch names in a trial reply are the current branch and the base the user named or the fixed default.
- **For agents, later.** No free text, identities, branch names or raw commit IDs. An opaque witness bound to the scope stands in for HEAD, the base and paging progress, so an ID cannot identify hidden work.
- **Everywhere.** Diagnostics, logs, copied results, URLs, caches and exports follow the same rules. None may hold a withheld name, ID or count.
- **Residual risk.** Eligible path names and commit dates show what was worked on and when. In the trial only the user sees them. AIRK cannot take back a result already delivered or copied.

### Base selection

- `--since` takes one exact local branch name, resolved only under `refs/heads/`. Commit IDs, tags, remote-tracking names, revision expressions such as `main~2` and a name found in two namespaces are rejected. If a commit ID could be the base, "reachable from the base" would admit any dropped or amended commit someone can name.
- This is narrower than the existing selector, which accepts a 40-character ID, a branch or a tag ([prompt.rs:856-879](../../crates/airk-core/src/agent_assist/prompt.rs#L856); [store.rs:631-654](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L631)).
- Without `--since`, the base is the local `main`, then the local `master`. The reply shows, per repository, which base was used and whether it was a default. With neither, the reply gives the branch facts and asks for `--since`.
- `origin/main` waits (decision 7). The short name can also be a local branch, `refs/heads/origin/main`. If remote-tracking bases are allowed later, they are written in full, labeled "as last fetched on this machine", and never fetched.
- A local `main` that is behind gives a correct but longer answer. That is a limit of the trial.

### Freshness, witnesses and verification

- **Witness.** Every reply, page and citation carries a witness bound to the policy revision, the group and selection, the selected publications, the repository and worktree identities, the branch that HEAD names and the commit it resolves to, the base name and its commit, the direction of comparison, the rule version, the sort and the filters.
- **Recheck.** Before delivery AIRK resolves again and compares. The reader does this today for a root and two selectors ([revision_history.rs:74-83](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history.rs#L74)), and for HEAD and tags in another path ([:233-238](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history.rs#L233)). The branch name behind HEAD, the publication and the policy are new checks. A switch to another branch at the same commit changes what the answer means.
- **Four states, kept apart.** An observed change in the repository gives the retryable `history_changed`. A changed policy, selection or publication gives the existing stale result instead. A locked or unreadable file gives `history_unreadable`. An exhausted budget or a missing object gives incomplete coverage. A failed type, size or ID check gives `history_corrupt`.
- **No snapshot is claimed.** The reader's file check compares length and modification time on one handle and reports incomplete history on a difference ([store.rs:317-331](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L317)). That cannot detect every replacement and is not an atomic view of the repository. A reply therefore claims "no change observed" and nothing stronger.
- **Two clocks.** History is read live. Index evidence comes from a publication that may be older. A file saved at an unchanged HEAD changes the publication and not the history, and a reply states both.
- **Three proofs.** A history witness proves what was committed. It never stands in for verifying a cited source's saved bytes or for index reconciliation, which Trim already keeps apart ([cli.md:147-159](../drastically-simplify/cli.md#L147)).
- **`verify` on a history citation** rechecks access, the witness, the cited path's eligibility, reachability in the stated direction, and the parent and child directory entries that showed the change.
- **Continuation** pages a completed walk under its witness. A stale replay fails with the existing typed error.
- **Uncommitted work** is not included, and the reply says so. Comparing the working tree with a commit needs Git's staging index, and Trim defers "staged versus saved content" ([search-and-locations.md:133](../drastically-simplify/search-and-locations.md#L133)).

### Budgets

Two kinds of limit are kept apart, because a limit applied before filtering lets hidden data displace or reveal visible rows.

- **The scan budget bounds physical work.** It is charged across the whole request and all its repositories: wall time under a two-second cooperative deadline that `--timeout` can reduce, metadata files, pack indexes, compressed and expanded bytes, delta-chain depth, directory entries, commits visited and memory, with cancellation checked throughout. The existing reader's values ([agent_assist CONTRACT.md:1462-1469](../../crates/airk-core/src/agent_assist/CONTRACT.md#L1462)) were sized for a 500 ms hook. H0 measures replacements.
- **Visible limits shape the answer.** Page size, `--max-bytes`, the number of branches listed (H4) and the candidates ranked (H5) apply only to rows that passed the access order.

When the scan budget runs out, the reply reports incomplete coverage and the budget class, and gives no boundary commit, date, hidden count or cursor into the walk. A page of results never stands in for an unfinished walk, and an unfinished walk never yields a negative claim such as "unrelated" or "no changes". `--strict` fails on incomplete history coverage. Cost should follow the budget and not the repository's size. Today the reader loads each pack index whole, up to 4 MiB ([store.rs:17](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L17), [:1072-1087](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L1072)).

## What is read

| Git data | Read | Reason |
| --- | --- | --- |
| `HEAD`, local branches and `packed-refs` | Yes | They name the current branch and resolve the base. The trial lists no other branch. |
| Tags and remote-tracking branches | No | Decision 7. |
| Commits | Parents, the directory-listing ID and the commit date | Names, emails and the message are skipped while parsing and not kept. |
| Trees (directory listings) | Yes, compared by ID | Two listings give the changed paths without reading file content. |
| File content (blobs), text diffs and blame | No | Questions 1 to 4 do not need them. |
| Reflog, stash, notes | Never | The reflog and stash hold abandoned and unfinished private work. Notes hold arbitrary tool data. |
| Staging index, `FETCH_HEAD`, `ORIG_HEAD`, `MERGE_HEAD`, hooks | Never | Transient state, or programs. |
| Replace refs and grafts | Never | They rewrite history. A repository that has them is refused, as today ([store.rs:250-273](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L250), [:595-598](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L595)). |
| Configuration | The repository's own file, only to detect an unsupported format | No included file, user-level configuration or helper is read or run. No value is returned or logged. |
| Unreachable commits | Never | Only commits reachable from the current tip or the named base branch are visited. |

Nothing contacts a remote. A missing object is never fetched.

## Later slices

Each is a sketch for a later decision. The counting rules are proposals, and no source establishes them.

- **H2, file history.** The commits that changed one eligible path. It is thin without decision 6.
- **H3, `map --since`.** The eligible net changes start the [path-list pilot](../drastically-simplify/search-and-locations.md#review-a-list-of-changes). An Office document is one changed path. Its slides and ranges come from the current publication with their original locators. History supplies no location inside a document, so T10 needs no extraction of old revisions.
- **H4, other local branches.** The direction reverses: commits reachable from another branch and not from H. The reply says "not reachable from your branch" and never "unmerged". After a cherry-pick or a squash merge the original commits stay unreachable although their changes have arrived. Listing branch names is a disclosure of its own, and the limit on branches applies after eligibility.
- **H5, co-change.** On an explicit history request for one eligible path W, walk first parents from HEAD. A comparable change is a non-merge commit on that walk that changed W. Merges are skipped. A candidate scores when an eligible path changed in the same commit. Counts and ranking use eligible paths only. The window is the most recent 32 comparable changes that the scan budget reaches. Commits that touch more than a set number of eligible paths count for neither side. For example, four commits change W and A, then A, then W and B, then W and A. The evidence is "A changed in 2 of the last 3 changes to W" and "B in 1 of 3", both labeled inferred.

## How to read Git data

| Option | Assessment | Verdict |
| --- | --- | --- |
| Extract primitives from AIRK's existing reader | It already starts no process, reads through read-only handles rooted at the repository, bounds decompression and honors cancellation and a deadline. It uses libraries already in the workspace ([Cargo.toml:62](../../Cargo.toml#L62), [:81](../../Cargo.toml#L81)). Its ID check is optional ([store.rs:203-213](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L203), [:1042-1061](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L1042)). It was sized for a 500 ms hook and refuses common layouts. | Candidate for H0 |
| Adopt a minimal audited library, such as components of [gitoxide](https://github.com/GitoxideLabs/gitoxide) | Pure Rust under MIT or Apache-2.0, which the license list allows ([deny.toml:41-48](../../deny.toml#L41)). Whether it reads the layouts AIRK's reader refuses, honors these budgets, ignores the user's wider Git configuration and stays inside the folder are things to verify. I established none of them. A new dependency needs a reviewed audit and policy decision ([dependency-advisories.md:13-27](../development/dependency-advisories.md#L13); [CONTRIBUTING.md:129](../../CONTRIBUTING.md#L129)). Its transitive process starts need a separate check, because the start roster scans AIRK's own crates ([check-self-spawn.py:301](../../scripts/check-self-spawn.py#L301)). | Candidate for H0 |
| Link libgit2 | A C library under [GPL-2.0 with a linking exception](https://sources.debian.org/copyright/license/libgit2/1.9.2+ds-5), which the license list does not allow. It adds a second native parser and a C build step. | Reject |
| Run `git` | Trim rules it out in three places. Git may be absent, and the portable ZIP cannot assume it. A repository's own configuration can make Git start other programs. Every external start also needs its own roster review, separately from the rule about AIRK starting itself ([check-self-spawn.py:14-18](../../scripts/check-self-spawn.py#L14), [:120-123](../../scripts/check-self-spawn.py#L120), [:380-393](../../scripts/check-self-spawn.py#L380)). | Reject |

### What either reader must do

- **Verify every object** for type, size and ID, in every mode.
- **Do new work.** Comparing two directory listings in general, finding best common ancestors of diverged branches within a budget, and rechecking the current scope do not exist today.
- **Look up a path without opening content.** Today's path lookup returns the file's bytes ([store.rs:451-466](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L451)).
- **Keep messages out.** The reader's parent cache omits messages ([store.rs:197-198](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L197)), but one of its calls returns up to 16 KiB of message text ([:832-848](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L832)).
- **Fail safely.** Unsupported or malformed packed input gives a typed result and no partial rows.
- **Open ordinary repositories.** The reader refuses linked worktrees, shallow clones, alternates, commit-graph files, multi-pack indexes, replace refs, format extensions and partial-clone settings ([store.rs:250-283](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L250), [:1366-1368](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L1366)). The checkout this document was written in is a linked worktree whose main repository has a commit-graph and a multi-pack index, so the reader cannot open AIRK's own repository. Those two files are caches of the objects. Skipping them where ordinary pack indexes exist is my assessment, and H0 must test it.
- **Scale.** Limits of 1,024 commits, 256 entries per directory and eight path components ([store.rs:25](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L25), [:386](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L386), [:453](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L453)) are too small for ordinary repositories.
- **Qualify linked worktrees before reading them (decision 8).** The existing parser derives a main checkout from the `.git` file's text, which is only a hint ([locate.rs:170-177](../../crates/airk-core/src/agent_assist/locate.rs#L170)). A qualified reader opens the worktree's private Git directory and the shared one separately under protected handles, and confirms that the shared directory lists this worktree back. It follows no alias, reads no included configuration, runs no helper and uses no external object store. Ignore handling refuses linked worktrees today ([policy_ignore.rs:251-284](../../crates/airk-ingest/src/policy_ignore.rs#L251)), so what the index admits there must be settled first.
- **Have one owner.** `airk-ingest` already owns the `.git` marker read and depends only on Core and Process ([airk-architecture.md:197](../architecture/airk-architecture.md#L197)). No new crate is needed. Move code first and change behavior afterwards ([AGENTS.md:38](../../AGENTS.md#L38)).
- **Keep Git in tests only.** The reader's tests build fixtures by running real `git` in test code ([tests.rs:25-26](../../crates/airk-service/src/service_runtime/agent_hooks/revision_history/tests.rs#L25)). Tests may run Git and the product may not.

### Platforms and repository states

- **Windows.** Git deletes and replaces pack files during maintenance, and an open handle can block that. Open files per request and cache no handle between requests. Git stores names with exact case. Match history paths to indexed paths by the index's own rule and treat a collision as a gap. Follow no reparse point.
- **macOS.** A file name can be normalized differently in Git and on disk. Use the same mapping rule and treat a mismatch as a gap.
- **Linux.** A name that is not UTF-8 cannot be matched to the index and is a gap. A symbolic link recorded in a directory listing is not a regular file and is not eligible. A `.git` reached through a symbolic link is not followed.
- **Every platform.** AIRK reads with the service user's rights and never elevates. It never creates, waits on or removes a lock file, and it repairs nothing.
- **Formats.** SHA-1 repositories with file-based branches only. SHA-256 repositories and reftable storage are refused with a typed reason.
- **Shallow and partial clones.** H1 refuses both as unsupported layouts. That differs from an incomplete read. If either is supported later, the recorded shallow boundary or a missing object ends the walk with incomplete coverage.

## Sequencing against Trim

### Before 1.10

**Nothing ships.** Three reasons:

1. Trim's release scope is fixed ([trim-plan.md:16](../trim-plan.md#L16)), and its design holds the opposite position on Git until the owner decides otherwise.
2. Every slice here stands on parts of Trim that are not built yet: repository boundaries (T06), selection and paging (T07) and Map change roles (T11).
3. The consent and the new rows change approved screens and add a stored setting.

Two points need attention during Trim, and neither adds work:

- **The existing reader (decision 2).** Trim decides its fate on deletion evidence alone. If it is deleted, one ledger line with its last commit keeps the source findable.
- **Nothing to reserve.** T06 already plans to record repository boundaries and marker kinds, and the path-list pilot already describes the join `map --since` needs. No wire shape or stored format should change in 1.10 for history's sake.

### Trim slices this touches

| Slice | Relationship |
| --- | --- |
| T06 | History uses its repository boundaries, stable identities and nested-repository rules. It adds a separate history line beside the three freshness answers and changes none of them. |
| T07 | History reuses selection resolution, ordering and continuation, and adds the allowlist filter before any count. |
| T08 | One focus value and one option enter command help, completion, JSON output and read-only batches. |
| T09 | `history` joins the overview focus list. |
| T10 | None. History extracts nothing from old revisions. |
| T11 | None in the trial. `--since` and history rows would extend Map change in H3 and later. |
| T15 | None in the trial beyond the uniform refusal. Later arguments come under the shared policy, and the catalog stays at six. |
| T12, T13, T16 | One Admin consent and one Overview section need approved designs. Help describes the feature. |

### After 1.10

| Slice | Delivers | Needs |
| --- | --- | --- |
| H0 | No user-visible change: the reader comparison of decision 4 on shared fixtures, a read-only survey of Git layouts in the three evaluation repositories, measured scan budgets, and the contract decisions for the consent, the wire shapes and the witness. | Decisions 1 to 4 |
| H1 | The trial: question 1, first half. | H0 |
| H3 | Question 1, second half: `map --since`. | H1 and Trim's path-list pilot |
| H5 | Question 4: test and file co-change. | H1 and its counting rules |
| H4 | Question 3: other local branches. | H1 and a decision on listing branch names |
| H2 | Question 2: file history. | Decision 6 |
| Agents | History on agent routes. | Decision 5, after H1's access tests pass |

Linked worktrees (decision 8), other bases (decision 7), hidden path names (decision 9) and content or storage (decision 10) attach to whichever slice first needs them.

## Prior art

- Git's own documentation defines the behavior to match: [commit ranges](https://git-scm.com/docs/gitrevisions#_specifying_ranges), [best common ancestors](https://git-scm.com/docs/git-merge-base) and path-limited history in [git log](https://git-scm.com/docs/git-log).
- [Change coupling](https://codescene.io/docs/guides/technical/change-coupling.html), as CodeScene and Code Maat use it, treats files that repeatedly change in the same commits as related. That guide describes the signal. It sets no universal cutoff for large commits, so H5's cutoff is a proposed rule to test.
- [gitoxide](https://github.com/GitoxideLabs/gitoxide) shows that Git's formats can be read in Rust without the `git` program. Its fitness for these rules is unverified.

## Evidence and limits

- I read the Trim plan and specifications, Decisions 176 to 181 and the code cited above at `9f5cb12e3`. Line numbers refer to that snapshot.
- T06 to T11 are not built, so every statement about Trim's reads and tools comes from the plan.
- I ran no build, test or measurement. The reader's fitness and the work it needs are judgments from reading its code, plus one observation of this checkout's Git layout.
- No budget value is proposed as a commitment. No history read has been timed.
- The outcome names, typed results and counting rules are proposals for contract review, not existing identifiers.
- The reviewer's findings and review are in the campaign's run records. The review's corrections are incorporated above, and the one remaining difference is marked.
