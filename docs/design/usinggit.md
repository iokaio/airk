# Using local Git history in AIRK

**Research · 20 December 2026 · source snapshot `tylerje/trim-usinggit` at `9f5cb12e3`.** This is research, not bounded by current product rules. **Nothing here is built for 1.10.** Any trial or slice below is for a later release and needs its own owner decision. Nothing is approved, built or measured.

The owner asked how local Git history, on the current or other branches, could help AIRK answer questions a developer has while working. Fable wrote this document as research lead. Astra wrote independent findings and reviewed the first draft. Where the two differ, both ideas are given, and a **Peer disagreement** note states each position without choosing.

## Summary

- **What history adds.** Git already says what changed. AIRK can join that to what its index knows about consumers, tests, requirements and documents, and return one bounded, cited answer to a person or an agent.
- **Seven questions are worth answering.** Four need only commits and directory listings. Three need the content of old revisions.
- **There are two candidate first trials.** Fable's: what has my branch committed relative to a base, as a starting point for Map change. Astra's: for a file I am editing, which of the tests AIRK already found changed in the same commits.
- **The trade-offs are disclosure, cost and correctness.** A repository's history holds material that approving a folder never covered: other branches, deleted files, messages and identities. Reading Git safely needs a parser AIRK owns, a dependency or the `git` program. A wrong history answer, such as "no changes" or "unmerged", is worse than none.
- **The peers differ on fifteen points:** the ranking and fourteen of the sixteen [open questions](#open-questions-for-a-future-release). Each is set out with both positions.

## The questions, with both rankings

| # | Question | What AIRK adds beyond `git` and the editor | Needs | Fable | Astra |
| --- | --- | --- | --- | --- | --- |
| 1 | What has my branch committed relative to its base, and what might those changes affect? | The changed files mapped to consumers, tests and requirements in one read. | Commits and listings | 1 | 2 |
| 2 | What last changed this file: when, by whom and with what stated reason? | The facts of `git log`, attached to a citation and available to an agent without a shell. | Commits, listings and commit text | 2 | 3, with question 6 |
| 3 | Which other local branches hold work mine lacks, and does any of it touch what I am changing? | Other branches' work filtered to the current target, for repositories shared by several worktrees or agents. | Commits, listings and branch names | 3 | 5 |
| 4 | Which tests changed in the same commits as this file? Which other files? | A reason to open a test or file where no static reference exists, labeled **inferred**. | Commits and listings | 4 | 1 for tests, 6 for other files |
| 5 | When did this requirement ID or symbol appear, disappear or return? | A requirement traced through time. | Old content | 5 | 4 |
| 6 | Which commit last changed this line? | Editors show this already. AIRK would add it to citations and for agents. | Old content | 6 | 3, with question 2 |
| 7 | Can I recover code that was removed? | Finding and reading a deleted file or an earlier version. | Old content | 7 | 7 |

> **Peer disagreement: the ranking.** Fable ranks by how often a developer asks the question and how directly the answer feeds a read AIRK already plans. Branch impact comes first, and the file log second because it is the commonest history question and cheap to answer. Astra ranks the test question first because it "helps choose the next check", and holds that "A Git log viewer by itself adds little". She puts line history with its stated reason third and requirement history fourth, both ahead of other branches. The peers agree that branch impact belongs in the top two and recovery last.

**Left out by both peers, for reasons that no rule change would remove:**

- Pull requests, reviews, issues, CI results and anything that needs a fetch. They need a remote service, and this research covers local history.
- Rankings of who knows a file, and totals by author. They profile people.
- Meaning-based search over history. It needs a model. Plain word search over commit subjects does not, and appears under [stored history](#ideas-on-their-merits).
- Inferring motive, test adequacy or production impact. History cannot establish them. A commit subject or a cited decision record states a reason and proves none.
- Writing to the repository: checkout, restore, patch, fetch, repair or removing a lock. Every idea here is read-only.

## Ideas on their merits

Each idea is weighed on its value, cost and risk. The last two columns give each peer's view.

| Idea | Value | Cost and risk | Fable | Astra |
| --- | --- | --- | --- | --- |
| **Agent access** | Fable expects agents to be major users of Map change. A history read could help agents without a shell and save others turns interpreting raw `git` output. | The local gateway cannot tell which agent is calling ([mcp-and-skills.md:17](../drastically-simplify/mcp-and-skills.md#L17)), so a grant to one client is a grant to all. History can describe paths agents may not see. | Offer it in the first trial behind a separate consent, for repositories wholly available to agents, with structural rows only. A trial without agents measures half the value. | User routes only in a pilot. Shared history comes later, by a separate opt-in for all clients, after isolation is demonstrated. A shared first trial "is a larger privacy commitment". |
| **Commit subjects and author names** | The subject is the cheapest statement of why. Without it, question 2 returns a list of IDs. | Arbitrary text can hold a secret, an email or an instruction, and it describes the whole commit, hidden paths included. No scanner can guarantee it is safe. A recorded author is a claim. | Show both to the user, labeled as recorded and unverified. The user can already read them with `git log`. Show them to agents only in a wholly available repository, as quoted data, where an agent already reads untrusted file text. | Keep both out of ordinary results, logs, URLs, errors and caches. Any later display needs new consent, inert rendering and copy review. "Prefer cited current decisions over commit prose." |
| **Commit IDs and dates** | A user needs the ID to act on a result with Git. | An ID or date can point at work outside the visible scope. | Show them on user routes. Give agents opaque references. | No raw object IDs or commit timestamps in ordinary results. Use opaque, short-lived references bound to the scope. |
| **Other branches** | Finds overlapping work before it conflicts, which matters when several agents work in parallel worktrees. | Branch names are free text, and a list of them reveals work. "Unmerged" misleads after a cherry-pick or squash. | List the local branches that hold commits mine cannot reach, with the limit applied after filtering. | One other local branch, expressly chosen, with separate approval. No list of branches and no enumeration of other worktrees. |
| **Tags and remote-tracking branches as a base** | `origin/main` is the usual base. A local `main` that is behind gives a longer, noisier answer. | Short names are ambiguous, and remote-tracking state is only as new as the last fetch. | Allow them when written in full, labeled "as last fetched". Never fetch. | Exact local branches only. No remotes and no tags. |
| **Names of deleted, renamed and other-branch-only paths** | A deletion is among the highest-impact changes, because its consumers break. | Today's exclusion and ignore rules cannot be fully evaluated for a path that no longer exists, and a name alone can be sensitive. | Show a name when it passes today's exclusion patterns, marked "not in the index". Pair exact renames by identical content ID. | Withhold behind a generic gap. Name only currently indexed, admitted files. No rename following and no lookup by content ID. Deleted paths stay "inaccessible by default". |
| **Old-revision content** (questions 5 to 7) | Requirement and symbol history, line history and recovery. | The most expensive reads. Old text can hold deleted secrets. Today's line numbers do not apply to old text. | After the structural slices: text history of currently admitted paths first, then line history, then deleted files on user routes. | Only after a separate content decision: bounded parent-and-child text comparison for approved paths and exact matches. Line history is deferred. Recovery is deferred and at most a bounded preview, never a restore. |
| **Uncommitted work** | "What have I changed" usually includes work not yet committed. | It needs Git's staging index or hashes of saved files, and staged and saved content can differ. The editor already forwards its own list. | Later: compare saved bytes with HEAD and ignore the staging index. | Her trial excludes the staging index and unsaved buffers. Her findings take no position on later work. |
| **A stored history table** | Makes co-change discovery, churn ("which areas change most") and word search over subjects fast and independent of repository size. | A persisted format, a first walk of the whole history, invalidation on every rewrite and purging on revocation. A stored copy can outlive history the user rewrote. Storing subjects stores free text. | Read on demand first. Add a table of commit IDs and changed paths when discovery or churn is wanted, decided together with its invalidation and deletion rules. | No persisted index, graph, cache or watcher in a pilot. Weigh the maintenance before any extension. |
| **Linked worktrees** | AIRK's own repository and parallel-agent workflows use them. A trial that refuses them cannot run here. | The Git data lies outside the folder, in two directories that each need checking. | Support them in the first trial or directly after it. | Only after separate approval of both metadata directories, never inferred from the main checkout. First measure how often users meet unsupported layouts. |
| **Reflog, stash and notes** | The reflog can find lost commits. A stash can show unfinished work on a file. | They hold abandoned and unfinished private work, and Git already serves the user directly. | Leave out: the least added value for the highest sensitivity. | Leave out. |

How to read Git data, including running the `git` program, is weighed in [its own section](#how-to-read-git-data).

## Two candidate first trials

Both are for a release after 1.10. Both are read-only, on demand and in process, and both start with ordinary SHA-1 repositories. The [access and safety analysis](#access-and-safety-analysis) applies to either.

### Trial A, from Fable: what has my branch committed?

**Question.** What has my branch committed relative to a base branch, and which of those paths should Map change start from?

**Scope.** `rk overview --focus history [--since <base>]` and the same view in Workbench, per repository, behind a per-repository consent that is off by default. The reply gives the branch or detached HEAD, the base and whether it was named or defaulted to local `main` then `master`, the outcome, the activity, the net changes, the history coverage and "Uncommitted changes are not included." Whether agents, subjects, deleted names and remote bases are in the trial is left to the open questions. The core below is the same either way.

**Worked example.** `main` and `topic` both start at commit X. `main` then changes `P`. `topic` adds `Q`, removes `Q` again, then edits `R`. On `topic`, the read reports:

- **Base:** X, the one best common ancestor of the two tips.
- **Activity:** three commits, those reachable from `topic` and not from `main`.
- **Net changes:** `R`, modified. `Q` is absent because X and the tip agree about it. `P` is absent because `topic` never changed it.
- **Impact:** a follow-on `map --since main` would start Map change from `R` alone. If the index publication is older than the tip or lacks `R`, the reply states that gap and marks the consumers of `R` unchecked.

**What the reply means.** Activity is the set of commits reachable from the current tip H and not from the base tip B, which Git writes as [`B..H`](https://git-scm.com/docs/gitrevisions#_specifying_ranges). A one-parent commit touches a path when its directory listing differs from its parent's there. A merge is listed as a merge and credited with no paths. Net changes compare the listing of the [best common ancestor](https://git-scm.com/docs/git-merge-base) with the listing of H. That ancestor moves forward whenever the base is merged in, so the reply says "base" and never "fork point".

| Situation | Reply |
| --- | --- |
| One best common ancestor | `compared`: activity and net changes. |
| H is the base tip or one of its ancestors | `nothing_ahead`, stated in words. |
| The current branch is the base branch | `same_branch`: an explicit self-comparison that asks for another base. |
| Detached HEAD | Compared from the HEAD commit and shown as detached. |
| A branch with no commits | `no_commits`. |
| Several best common ancestors, as after criss-cross merges | `ambiguous_base`: activity is still exact. Net changes are withheld. |
| Both ancestries walked to their ends with no shared commit | `unrelated`: activity, and no net changes. |
| The walk stopped at a budget | `unknown`: no rows and no claim. |

**Acceptance criteria.**

- With consent off, every route behaves exactly as it does without the feature.
- Access is settled before any Git file is opened. Two fixtures that differ only in hidden data give identical replies, counts, order, pages, errors and diagnostics.
- The history reader starts no process, leaves the repository byte-for-byte unchanged and checks every object for type, size and ID.
- The CLI, Workbench, the editor view and copied or exported results agree for the same effective inputs ([AGENTS.md:41](../../AGENTS.md#L41)), and each rechecks access when it delivers.
- Changed, unreadable, incomplete, unsupported and corrupt repositories each return their own typed result. None is presented as "no changes".
- Fixtures are built from commits written out by hand, so expected results do not come from the reader ([AGENTS.md:76](../../AGENTS.md#L76)). They cover the worked example, a merge of `main` into `topic`, a criss-cross, a revert, each outcome in the table, hidden-data pairs, revocation during a read, a branch switch at the same commit, `git gc` during a read on Windows, a corrupt object and each unsupported layout.

**Cost.** The larger of the two. It needs a general comparison of two directory listings, a search for best common ancestors through all parents, branch resolution and a scan budget near two seconds. AIRK's existing reader does none of this: its range walk fails unless the base is an ancestor of the head ([store.rs:925-952](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L925)).

**Risks.** A user can misread the base as the point where the branch began. A local `main` that is behind lengthens the answer. The reply discloses a branch name, commit IDs and path names. If hidden path names stay withheld, deletions are invisible. A reader that refuses linked worktrees refuses this repository.

### Trial B, from Astra: which tests changed with this file?

**Question.** When I edit this file, which of the tests AIRK already found changed in the same commits? In her words, it gives "a reason to open a test and a precise way to check that reason".

**Scope.** In one approved checkout, the user selects an exact current source path in Map change, tests focus, and opts in with one explicit "Include local history" choice. AIRK compares up to four current, authorized test candidates that its existing relationship rules already return ([related.rs:271-295](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-kernel/src/agent_assist/related.rs#L271)), in their stable order. Each gets a separate co-edit annotation and at most two witnesses. The trial runs on protected user routes only. It shows no subject, author, timestamp, branch list or raw commit ID, and uses opaque references that `read` reopens and `verify` rechecks. An empty candidate set means "no eligible candidate to compare". The trial cannot discover a new test. Detached and unborn HEAD are excluded at first.

**Worked example.** A writer W has tests A and B. Commit 1 changes W and A. Commit 2 changes A. Commit 3 changes W and B. Commit 4 changes W and A. Three commits changed W. The read reports:

- **A:** "Changed together in 2 of 3 file changes examined", with witnesses 4 and 1.
- **B:** 1 of 3, with witness 3.
- **Limits stated with it:** what the test checks comes from current evidence. Whether it runs, and whether it covers the change, remain unknown.

**What the reply means.** AIRK pins the checked-out local branch and its tip, then walks first parents for up to 32 changes to the target within 128 steps. A change counts when the file's content ID differs between parent and child. Mode-only changes are ignored. Merge steps are skipped and the reply says so. Test paths are compared only on commits that changed the target, once per commit, and each test keeps its own count of comparable changes. A physical cut before the sample is complete gives incomplete coverage and never a smaller sample that looks complete. No file content is opened and nothing is stored.

**Acceptance criteria.**

- The linear example gives A 2 of 3 and B 1 of 3, from loose and from packed objects. Equal times and reversed author dates leave the order unchanged.
- Mode-only changes, merges, a deleted and recreated path, a symbolic link, a submodule pointer and a rename across an exclusion produce no false pair and no inferred rename. A test is never marked as run.
- With secret canaries in an email, a message, a deleted file and another branch, and a hidden path changed in a visible commit, the authorized rows, counts and order are identical, and no canary reaches output, errors, copies, logs or references.
- A test saved at an unchanged HEAD is a discovery gap until a refresh succeeds. A moved HEAD, or a branch switch at the same tip, rejects old witnesses and pages.
- Unsupported, locked, corrupt and over-budget repositories give no false zero, no process, no network use and no write.
- MCP, the equivalent HTTP routes and `airk mcp call` deny history.

**Cost.** The smaller of the two. It needs a first-parent walk and directory-entry lookups for at most five paths, within 500 ms and 8 KiB of history output. It needs no user-supplied branch name, comparison base or common-ancestor search. It still pins and rechecks the checked-out branch and tip. It reuses the candidates Map change already has.

**Risks.** Changing together is observed. A relationship between the files is inferred, and a reader can mistake it for test coverage. Samples are small. Astra asks that its value be compared "with simply opening the candidates before extending it" and would drop the feature if the extra evidence does not improve decisions. She would stop the trial on any disclosure, source mutation or false verification.

> **Peer disagreement: which trial comes first.** Fable would run trial A first. It answers the question he ranks first, and its result is the changed-path list that Map change's planned [path-list pilot](../drastically-simplify/search-and-locations.md#review-a-list-of-changes) needs. He also expects trial B to return thin samples where work lands through merge commits, because a first-parent walk that skips merges sees few changes to the target. Astra would run trial B first. It tests one decision, which check to open next, with no cross-branch comparison, no base selector and no names beyond paths the user may already see, so it discloses less and costs less. She would precede either with a comparison that needs no Git access at all: a path list the user supplies, against separate maps. Astra accepts trial A as a first step "if H1 is narrowed", H1 being the first draft's name for it. Fable accepts trial B as sound and smaller.

## Open questions for a future release

None of these is decided, and none concerns 1.10. Options are lettered. The last two columns give each peer's recommendation. Fuller reasons are in [Ideas on their merits](#ideas-on-their-merits).

| # | Question | Options | Fable | Astra |
| --- | --- | --- | --- | --- |
| 1 | Should local history become evidence in AIRK at all? | (a) No. (b) One trial, then decide again. (c) A committed roadmap. | (b) | (b), after first comparing a user-supplied path list against separate maps with no Git access. |
| 2 | Which trial comes first? | (a) Trial A, branch comparison. (b) Trial B, test co-change. (c) Both. | (a) | (b) |
| 3 | Who may see history? | (a) The user only. (b) Agents too, by a separate consent. (c) Agents wherever MCP is available. | (b), from the first trial, for wholly available repositories. | (a) in a pilot. (b) later, after isolation is demonstrated. |
| 4 | Are commit subjects and author names shown? | (a) Never. (b) To the user, labeled as recorded. (c) Also to agents in wholly available repositories, as quoted data. | (c) | (a) by default. Later only with new consent, inert rendering and copy review. |
| 5 | Are commit IDs and dates shown? | (a) Opaque references only. (b) IDs and dates to the user, opaque references to agents. | (b) | (a) |
| 6 | What may be named as a base? | (a) An exact local branch. (b) Also tags and remote-tracking branches, written in full. | (b) | (a) |
| 7 | How are other branches reached? | (a) Not at all. (b) One branch the user names. (c) A list of local branches holding commits the current one lacks. | (c) | (b), with separate approval. |
| 8 | May a reply name a path that is not in today's index? | (a) No: one generic gap. (b) Yes, when it passes today's exclusion patterns, with exact renames paired. | (b) | (a) |
| 9 | Does co-change only annotate, or also discover? | (a) Annotate the candidates Map change already has. (b) Also propose files and tests it has not found. | (b) as a later step, with a stored table. | (a) first. Discovery ranks sixth, needs repeated examples and marks broad edits as weak evidence. |
| 10 | How far does old-revision content go? | (a) Nowhere. (b) Text of currently admitted paths. (c) Also line history. (d) Also deleted files, for the user. | (b), then (c), then (d). | (b) after a separate content decision. (c) deferred. Recovery deferred, and at most a bounded preview. |
| 11 | Is any history stored? | (a) No. (b) A table of commit IDs and changed paths, with invalidation and deletion rules. | (b), when discovery or churn is wanted. | (a) in a pilot. Weigh maintenance before more. |
| 12 | How is Git data read? | (a) AIRK's own reader. (b) An audited library. (c) The `git` program. (d) libgit2. | Compare (a) and (b) in a spike. Keep (c) as a measured fallback on user routes. | (a) or (b), chosen by a comparative review. If neither fits, keep the feature out. |
| 13 | When are linked worktrees supported? | (a) After ordinary repositories work and demand is measured. (b) In the first trial or directly after it. | (b) | (a), with separate approval of both metadata directories. |
| 14 | What form does consent take? | (a) A persistent setting per repository. (b) A short-lived grant per repository. | (a) | (b) |
| 15 | Where does history appear? | (a) `overview --focus history` and `map --since`. (b) One "Include local history" choice on Map change. Read and Verify handle its opaque references in the trial. Search for historical text waits for a separate decision. Overview stays about current published facts. | (a) | (b) |
| 16 | Is uncommitted work included? | (a) No. (b) Later, by comparing saved bytes with HEAD. | (b) | (a) for her trial. No position on later work. |

The peers differ on questions 2 to 15. They agree on question 1 and on everything in the [access and safety analysis](#access-and-safety-analysis) that does not depend on an option above. On question 16 Astra has stated no position beyond her trial.

## What AIRK does with Git today

| Current behavior | Source |
| --- | --- |
| Repository discovery checks for `.git`, `.hg`, `.svn` and `.jj` at a root and, on request, its immediate children, under a two-second cooperative deadline. For a `.git` file it makes a 4,097-byte probe, reports truncation above 4,096 bytes and opens nothing behind the text. The module states "Never registration or Git execution." | [source_observations.rs:2](../../crates/airk-kernel/src/source_observations.rs#L2), [:12](../../crates/airk-kernel/src/source_observations.rs#L12), [:157-160](../../crates/airk-kernel/src/source_observations.rs#L157), [:197-207](../../crates/airk-kernel/src/source_observations.rs#L197), [:245-297](../../crates/airk-kernel/src/source_observations.rs#L245); [source_read.rs:33-52](../../crates/airk-ingest/src/source_read.rs#L33) |
| Indexing permanently excludes every `.git` directory. The code says these exclusions "cannot be re-included". | [lib.rs:1631-1641](../../crates/airk-ingest/src/lib.rs#L1631) |
| Ignore handling reads `.gitignore` and `.git/info/exclude`. It refuses a `.git` that is not a plain directory or that has a `commondir`, which is how a linked worktree looks. | [policy_ignore.rs:251-284](../../crates/airk-ingest/src/policy_ignore.rs#L251), [:310-314](../../crates/airk-ingest/src/policy_ignore.rs#L310) |
| An indexed revision is a publication, identified by an incarnation, a sequence and a digest. I found no code that records a Git commit with a publication. | [runtime.rs:46-59](../../crates/airk-kernel/src/current/runtime.rs#L46); [indexing CONTRACT.md:30-33](../../crates/airk-kernel/src/current/indexing/CONTRACT.md#L30) |
| File-system events are hints. Durable intents and periodic inventory decide what changed, so index freshness does not depend on Git. | [watcher.rs:2](../../crates/airk-kernel/src/watcher.rs#L2), [:315-320](../../crates/airk-kernel/src/watcher.rs#L315); [indexing CONTRACT.md:19-26](../../crates/airk-kernel/src/current/indexing/CONTRACT.md#L19) |
| The service contains a 1,473-line in-process Git reader, written for the Bearing agent hooks: "The product never runs Git." It resolves HEAD, branches and tags, walks commit parents, and reads loose and packed objects through read-only directory handles with byte, time and depth limits. | [store.rs:2](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L2), [:16-30](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L16); [agent_assist CONTRACT.md:1446-1479](../../crates/airk-core/src/agent_assist/CONTRACT.md#L1446) |
| That reader is compiled and called from the hook module, which Trim retires. The Trim plan and removal inventory do not name it, and neither does this branch's ledger. The live [campaign ledger](../campaigns/trim/ledger.md) names it in its entries for this research. | [service_runtime.rs:19](../../crates/airk-service/src/service_runtime.rs#L19); [agent_hooks.rs:54](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks.rs#L54), [:1842-1849](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks.rs#L1842); [drastically-simplify.md:150](../drastically-simplify.md#L150) |
| One production path starts the `git` program: a five-second check in the CLI before it edits an agent's configuration file. It disables optional locks and the file-system monitor and removes inherited Git variables. | [eligibility.rs:169-201](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/agents/config/eligibility.rs#L169); [check-self-spawn.py:120-123](../../scripts/check-self-spawn.py#L120) |
| The VS Code extension collects the editor's own list of changed files and forwards it to a review read, so AIRK does not compute it. | [workingTree.ts:75-81](https://github.com/iokaio/airk/blob/a0944e8dc3aaf59d7a97da45ce7a86ac5356daa6/packages/vscode/src/workingTree.ts#L75); [workbenchImpact.ts:86-94](https://github.com/iokaio/airk/blob/a0944e8dc3aaf59d7a97da45ce7a86ac5356daa6/packages/vscode/src/workbenchImpact.ts#L86); [review.rs:69-81](../../crates/airk-core/src/changes/review.rs#L69) |

## Current rules, for context

Today's rules do not limit this research. They matter in one way: a future release that adopted an idea would have to change them.

| To adopt | What would change |
| --- | --- |
| Any history evidence | Trim's design tells repository discovery never to "turn Git metadata into search results" ([search-and-locations.md:38](../drastically-simplify/search-and-locations.md#L38)) and defers `--changed` and `--staged` "until a separate decision on Git access" ([:133](../drastically-simplify/search-and-locations.md#L133)). An owner decision would replace both. |
| Running the `git` program | Trim keeps "Git execution" outside the product ([drastically-simplify.md:153](../drastically-simplify.md#L153)) and says AIRK "runs no Git commands" ([skills.md:59](../drastically-simplify/skills.md#L59)). Each process start also joins a reviewed roster ([check-self-spawn.py:14-18](../../scripts/check-self-spawn.py#L14), [:380-393](../../scripts/check-self-spawn.py#L380)). |
| Agent access | The shared MCP availability policy ([mcp-and-skills.md:25-28](../drastically-simplify/mcp-and-skills.md#L25)) would gain a history grant. The proposed catalog can stay at six tools, with `focus` and `since` arguments on `project_overview` and `map_change`. |
| A consent, new replies or a stored table | A stored setting, a wire shape and a persisted format each need a recorded contract decision ([AGENTS.md:24](../../AGENTS.md#L24); [trim-plan.md:49-59](../trim-plan.md#L49)). |
| A library | A dependency audit and policy decision ([dependency-advisories.md:13-27](../development/dependency-advisories.md#L13); [CONTRIBUTING.md:129](../../CONTRIBUTING.md#L129)). libgit2 would also need a change to the license list ([deny.toml:41-48](../../deny.toml#L41)). |

Timing is separate from rules. Trim's release scope is fixed ([trim-plan.md:16](../trim-plan.md#L16)), and the reads these ideas extend, T06 to T11, are not built yet ([phase-trial.md:40](../campaigns/trim/phase-trial.md#L40)). Nothing is built for 1.10. If Trim deletes the existing reader with the hook module, on its own deletion evidence ([AGENTS.md:40](../../AGENTS.md#L40)), one ledger line naming the last commit that contains it keeps the source findable.

## Access and safety analysis

This analysis holds for either trial and for every option above. Where an open question changes a step, the step says so.

### Who grants what

- **Consent is bound to identities.** It names the stable folder identity, the repository's relative root and the identity of that worktree's `.git` directory. A replaced root, a moved repository or a swapped `.git` voids it.
- **Nothing inherits it.** A repository found later, including a new child of a consenting one, has no history until it is reviewed. Approving a folder, editing a group, choosing a client default or connecting a client never turns history on.
- **Consent to parse is not permission to show.** Branches share one object store, so reading any history means parsing commits and directory listings that belong to all of them. The consent covers that parsing. Each row is then admitted or withheld by the access order.

### Access order

1. Resolve the effective selection exactly as for any read: authorized folders, the group or location with whole, root-qualified path components ([index_catalog.rs:162-206](../../crates/airk-core/src/index_catalog.rs#L162)), exclusions, then request narrowing ([search-and-locations.md:38-45](../drastically-simplify/search-and-locations.md#L38)). A subtree selection can include several repositories, each needing its own consent. A repository selection stops at nested checkouts.
2. Apply the route rule (question 3). If agents are excluded, their routes refuse here in one uniform way. If they are admitted, intersect shared MCP availability and its exceptions, and keep a repository only when all of it is available to agents, because commit-level facts cannot be split by path without leaking.
3. Keep the repositories whose consent still matches their identities. If only some selected repositories qualify, answer for those and report one generic gap that neither names nor counts the rest.
4. For trial B, resolve the authorized source and up to four admitted test paths from the current publication before opening Git files. If there is no eligible candidate, stop here. Open Git files only after the applicable checks, under the scan budget.
5. Build the set of paths a reply may name (question 8). The narrow option is the regular files admitted in the selected publication today, inside this repository's own boundary. The wider option adds paths that pass today's exclusion patterns.
6. Keep a changed path only if it is in that set. Both sides of every comparison are filtered before any limit, count, ranking or total. Everything else is withheld behind one generic gap, including anything below a nested repository or submodule pointer.
7. Drop each commit left with no eligible path. It is not counted.
8. Apply the visible limits, order and paging.
9. Recheck authority and identities at delivery: for a reply still in flight, each page, each copy or export and each verification, on every route that serves history.

### What a reply may contain

- **Structural facts carry the least risk:** eligible paths, change kinds, counts, outcomes and coverage.
- **Free text carries the most.** A substring screen such as the existing one ([prompt.rs:776-827](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-core/src/agent_assist/prompt.rs#L776)) cannot guarantee that a subject holds no email, secret or instruction. Showing subjects (question 4) is therefore a choice to accept that risk for a given audience. It cannot be made safe by filtering.
- **Names are data.** Paths and branch names come from the repository and may hold misleading text. Replies carry them as bounded, quoted fields and never as guidance.
- **An ID can identify hidden work.** Where a commit ID, base or paging position would do that, an opaque reference bound to the scope stands in for it (question 5).
- **The same rules cover every copy.** Diagnostics, logs, copied results, URLs, caches and exports may hold no withheld name, ID or count. AIRK cannot take back a result already delivered.

### Base and branch selection

- A base or second branch is one exact name resolved in one namespace. Revision expressions such as `main~2` and a name found in two namespaces are rejected. The short name `origin/main` can also be a local branch, `refs/heads/origin/main`, which is why question 6's wider option requires full names.
- An arbitrary commit ID is rejected as a base. If it were accepted, "reachable from the base" would admit any dropped or amended commit someone can name.
- The existing selector is wider than either option: it accepts a 40-character ID, a branch or a tag ([prompt.rs:856-879](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-core/src/agent_assist/prompt.rs#L856); [store.rs:631-654](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L631)).
- For another branch, the direction reverses: commits reachable from it and not from the current tip. The reply says "not reachable from your branch" and never "unmerged". After a cherry-pick or a squash merge the original commits stay unreachable although their changes have arrived.

### Freshness, witnesses and verification

- **Witness.** Every reply, page and citation carries a witness bound to the policy revision, the selection, the selected publications, the repository and worktree identities, the branch that HEAD names and the commit it resolves to, any base and its commit, the direction of comparison, the rule version, the sort and the filters.
- **Recheck.** Before delivery AIRK resolves again and compares. The reader does this today for a root and two selectors ([revision_history.rs:74-83](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history.rs#L74)), and for HEAD and tags in another path ([:233-238](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history.rs#L233)). The branch name behind HEAD, the publication and the policy would be new checks. A switch to another branch at the same commit changes what the answer means.
- **Five states, kept apart.** An observed change in the repository gives a retryable `history_changed`. A changed policy, selection or publication gives the existing stale result. A locked or unreadable file gives `history_unreadable`. An exhausted budget or a missing object gives incomplete coverage. A failed type, size or ID check gives `history_corrupt`.
- **No snapshot is claimed.** The reader's file check compares length and modification time on one handle ([store.rs:317-331](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L317)). That cannot detect every replacement and is not an atomic view of the repository. A reply claims "no change observed" and nothing stronger.
- **Two clocks.** History is read live. Index evidence comes from a publication that may be older. Saving a file can leave HEAD and the published index unchanged. A new test may be missing until reconciliation and publication succeed. Report index freshness and the Git observation separately.
- **Three proofs.** A history witness proves what was committed. It never stands in for verifying a cited source's saved bytes or for index reconciliation ([cli.md:147-159](../drastically-simplify/cli.md#L147)).

### Budgets

Two kinds of limit are kept apart, because a limit applied before filtering lets hidden data displace or reveal visible rows.

- **The scan budget bounds physical work.** It is charged across the whole request: wall time, metadata files, pack indexes, compressed and expanded bytes, delta-chain depth, directory entries, commits visited and memory, with cancellation checked throughout. The existing reader's values ([agent_assist CONTRACT.md:1462-1469](../../crates/airk-core/src/agent_assist/CONTRACT.md#L1462)) were sized for a 500 ms hook. Trial B keeps that size. Trial A needs more and should be measured.
- **Visible limits shape the answer.** Page size, the number of branches listed and the candidates ranked apply only to rows that passed the access order.

When the scan budget runs out, the reply reports incomplete coverage and gives no boundary commit, date, hidden count or cursor into the walk. An unfinished walk never yields a negative claim such as "unrelated" or "no changes". Cost should follow the budget and not the repository's size. Today the reader loads each pack index whole, up to 4 MiB ([store.rs:17](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L17), [:1072-1087](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L1072)).

## How to read Git data

| Option | Value | Cost and risk | Fable | Astra |
| --- | --- | --- | --- | --- |
| Extract primitives from AIRK's existing reader | It already starts no process, reads through read-only handles rooted at the repository, bounds decompression and honors cancellation and a deadline, with libraries already in the workspace ([Cargo.toml:62](../../Cargo.toml#L62), [:81](../../Cargo.toml#L81)). | Its ID check is optional ([store.rs:203-213](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L203), [:1042-1061](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L1042)). It refuses common layouts and has no general listing comparison. Every later question means more parser code to own. | A candidate for the structural questions. | A candidate, if it is still maintained, taking only its verified subset and not the hook lifecycle. |
| Adopt an audited Rust library, such as components of [gitoxide](https://github.com/GitoxideLabs/gitoxide) | Pure Rust under MIT or Apache-2.0. It may cover layouts, diffs and line history that AIRK would otherwise build. | A large dependency tree to review and pin. Whether it honors these budgets, ignores the user's wider Git configuration, stays inside the folder and starts no process is unverified. | A candidate, and the likelier one if old-revision content is wanted. | A candidate, as a minimal decoder. Measure build size, dependencies, cancellation and offline behavior first. |
| Run the `git` program | It reads every layout Git supports and supplies rename detection, text diffs and line history with no parser to maintain. AIRK already has one hardened start ([eligibility.rs:169-201](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/agents/config/eligibility.rs#L169)). | Git may be absent, and the portable ZIP cannot assume it. Versions differ. Configuration can make Git start filters, converters, monitors and helpers unless each is disabled. In a partial clone Git can fetch missing objects unless that is disabled. Git computes before AIRK filters, so the scan budget is enforced only by stopping the process. | Keep as a measured fallback on user routes, for layouts an in-process reader refuses, when Git is installed and the user turns it on. | Not an option. Read in process, and "if neither approach satisfies these constraints, keep the feature out". |
| Link libgit2 | Mature, in process, with diffs and line history. | A C library: a second native parser of untrusted repository data and a C build step on every target. Its license is [GPL-2.0 with a linking exception](https://sources.debian.org/copyright/license/libgit2/1.9.2+ds-5). | Reject. A Rust option gives the same without the C parser. | Her findings prefer "reviewed in-process Rust code" and do not weigh libgit2. |

> **Peer disagreement: the `git` program.** Fable would measure it as a fallback, because it is the only option that opens every repository today, this one included, and the cheapest route to diffs and line history. Astra excludes it: the reader must be in-process Rust with rooted handles and no ambient configuration, helpers, filters, hooks, locks, writes or network, and a feature that cannot meet that should not ship. Both prefer an in-process reader for a first trial and want the two in-process candidates compared on the same fixtures before one is chosen.

### What Git data the ideas read

| Git data | Needed by | Note |
| --- | --- | --- |
| `HEAD`, local branches and `packed-refs` | Both trials | Trial B reads only the checked-out branch. |
| Tags and remote-tracking branches | Question 6, wider option | Never fetched. |
| Commits: parents and listing ID | Both trials | Trial B uses first-parent order and needs no commit date, identity or message. Trial A may use dates under open question 5 and recorded author names and subjects under open question 4. Neither option requests the author email field. |
| Trees (directory listings), compared by ID | Both trials | They give changed paths without reading file content. |
| File content, text diffs and line history | Questions 5 to 7 only | Today's path lookup returns the file's bytes ([store.rs:451-466](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L451)). The trials need one that stops at the directory entry. |
| The staging index | Uncommitted work only | Fable's later idea avoids it by comparing saved bytes. |
| Reflog, stash, notes, hooks, `FETCH_HEAD` and similar files | Nothing | Left out by both peers. |
| Replace refs and grafts | Nothing | They rewrite history. A repository that has them is refused, as today ([store.rs:250-273](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L250), [:595-598](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L595)). |
| Configuration | Format detection only | No included file, user-level configuration or helper is read or run. |
| Unreachable commits | Nothing | Only commits reachable from an allowed branch are visited. |

### What an in-process reader must do

- **Verify every object** for type, size and ID, in every mode.
- **Keep messages out unless admitted.** The existing reader's parent cache omits messages ([store.rs:197-198](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L197)), but one of its calls returns up to 16 KiB of message text ([:832-848](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L832)).
- **Fail safely.** Unsupported or malformed packed input gives a typed result and no partial rows.
- **Open ordinary repositories.** The existing reader refuses linked worktrees, shallow clones, alternates, commit-graph files, multi-pack indexes, replace refs, format extensions and partial-clone settings ([store.rs:250-283](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L250), [:1366-1368](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L1366)). The checkout this document was written in is a linked worktree whose main repository has a commit-graph and a multi-pack index, so that reader cannot open AIRK's own repository. Those two files are caches of the objects. Skipping them where ordinary pack indexes exist is Fable's assessment and needs a test.
- **Scale.** Limits of 1,024 commits, 256 entries per directory and eight path components ([store.rs:25](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L25), [:386](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L386), [:453](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/store.rs#L453)) suit trial B's small sample and are too small for trial A.
- **Qualify a linked worktree before reading it.** The existing parser derives a main checkout from the `.git` file's text, which is only a hint ([locate.rs:170-177](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-core/src/agent_assist/locate.rs#L170)). A qualified reader opens the worktree's private Git directory and the shared one separately under protected handles, and confirms that the shared directory lists this worktree back. It follows no alias, reads no included configuration and uses no external object store. Ignore handling refuses linked worktrees today ([policy_ignore.rs:251-284](../../crates/airk-ingest/src/policy_ignore.rs#L251)), so what the index admits there must be settled first.
- **Keep Git in tests only**, unless the `git` option is chosen. The existing reader's tests build fixtures by running real `git` in test code ([tests.rs:25-26](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/service_runtime/agent_hooks/revision_history/tests.rs#L25)).

### Platforms and repository states

- **Windows.** Git deletes and replaces pack files during maintenance, and an open handle can block that. Open files per request and cache no handle between requests. Git stores names with exact case. Match history paths to indexed paths by the index's own rule, treat a collision as a gap and follow no reparse point.
- **macOS.** A file name can be normalized differently in Git and on disk. Use the same mapping rule and treat a mismatch as a gap.
- **Linux.** A name that is not UTF-8 cannot be matched to the index and is a gap. A symbolic link recorded in a directory listing is not a regular file. A `.git` reached through a symbolic link is not followed.
- **Every platform.** AIRK reads with the service user's rights and never elevates. It never creates, waits on or removes a lock file, and it repairs nothing.
- **Formats.** An in-process reader starts with SHA-1 repositories and file-based branches. SHA-256 repositories and reftable storage get a typed refusal.
- **Shallow and partial clones.** A first trial refuses both as unsupported layouts. That differs from an incomplete read. If either is supported later, the recorded shallow boundary or a missing object ends the walk with incomplete coverage, and nothing is fetched.

## If a future release adopts history

Both trials stand on parts of Trim that are not built yet: repository boundaries and stable identities (T06), selection and paging (T07) and Map change relationships (T11). Each peer would proceed in a different order.

| Peer | Order |
| --- | --- |
| Fable | A reader comparison on shared fixtures. Trial A. `map --since` on the path-list pilot. Co-change. Other branches. File history. Old-revision content. |
| Astra | A user-supplied path list against separate maps, with no Git access. Trial B. A decision on whether its value justifies the maintenance. Then one expressly chosen second branch, and content only after a separate decision. |

## Prior art

- Git's own documentation defines the behavior to match: [commit ranges](https://git-scm.com/docs/gitrevisions#_specifying_ranges), [best common ancestors](https://git-scm.com/docs/git-merge-base) and path-limited history in [git log](https://git-scm.com/docs/git-log).
- [Change coupling](https://codescene.io/docs/guides/technical/change-coupling.html), as CodeScene and Code Maat use it, treats files that repeatedly change in the same commits as related. That guide describes the signal. It sets no universal cutoff for large commits, so any cutoff here is a rule to test.
- [gitoxide](https://github.com/GitoxideLabs/gitoxide) shows that Git's formats can be read in Rust without the `git` program. Its fitness for these rules is unverified.

## Evidence and limits

- Fable read the Trim plan and specifications, Decisions 176 to 181 and the code cited above at `9f5cb12e3`. Line numbers refer to that snapshot. Astra's positions come from her independent findings and her review of the first draft, both in the campaign's run records, and she has not yet checked this statement of them.
- T06 to T11 are not built, so every statement about Trim's reads and tools comes from the plan.
- No build, test or measurement ran. The existing reader's fitness and the work it needs are judgments from reading its code, plus one observation of this checkout's Git layout.
- No budget value is a commitment. No history read has been timed. The cost of starting `git` per read is unmeasured.
- The outcome names, typed results and counting rules are illustrations, not existing identifiers.
