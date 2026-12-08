# Paid sessions for the agent study: plan

Part B of [the study](agent-needs-study.md), for
[the back-to-Rust plan](back-to-rust.md#52-part-b-new-sonnet-sessions-with-ordinary-tools-only).
Written 28 November 2026. **No session has run. No session starts until
the user gives consent for the three added repositories and says go.**
Free preparation began the same day; its findings are in section 11 and
change sections 3, 4.3 and 8.

## 1. What the sessions are for

1. Watch what an unaided agent does on realistic work in four
   repositories, and take the eight measurements of
   [section 5.6](back-to-rust.md#56-measurements-the-paid-sessions-must-produce).
2. Test by hand the leading candidate of
   [section 6.10](back-to-rust.md#610-the-proposed-design-for-full-review-hooks-a-session-map-and-two-tools):
   a map that is always present, two tools, and what a stale map costs.

## 2. Budget and series

Hard ceiling $200, counted from session receipts. A series stops when its
ceiling is reached, whatever is left to run.

| Series | Tranche | Sessions planned | Expected cost | Ceiling |
| --- | --- | ---: | ---: | ---: |
| Pilot (part of Egret) | 1 | 4 | under $2 | within Egret |
| Egret | 1, breadth | 64 | $8 to $25 | $40 |
| Firefly | 2, depth | 60 | $8 to $25 | $60 |
| Gecko | 3, hand-supplied help | 128 | $15 to $45 | $60 |
| Reserve | reruns after harness faults | | | $40 |

Expected costs assume $0.10 to $0.35 a session. Sessions so far cost
$0.05 to $0.25 without tests; sessions with tests and with guidance
loaded have not been run in this form, so the first four pilot sessions
set the real figure. If the pilot shows more than $0.60 a
session, the counts below are cut before Egret starts and the user is
told.

## 3. Conditions common to every session

- **Agent.** Claude Code headless, `claude-sonnet-5-5`. The client
  version and every model setting are recorded in each receipt; an
  unexplained threefold cost difference between identical runs on
  consecutive days is on record.
- **Tools.** Read, Grep, Glob, Edit, Write, and a test tool that runs the
  repository's tests. No AIRK, no MCP retrieval tools, no skill, except in
  Gecko arm C.
- **Guidance loaded as in normal use.** The repository's own `CLAUDE.md`
  or `AGENTS.md` is in context at session start. The harness currently
  starts sessions with project settings off; this is changed and checked
  in the pilot. (User decision 5 in the plan.)
- **One task a session,** from a frozen snapshot of tracked files only.
  `artifacts/`, `temp/` and `.airk/` are never in a snapshot.
- **Limits.** 80 round trips. The session ends when the agent stops.
- **Comparison.** One price for all token categories. Arms that are
  compared run interleaved in the same hour. Two repeats at least.
- **Grading.** Independent of the solver: for coding, tests the solver
  never saw; for research, a rubric of facts with source lines, written
  before any session. The primary agent grades directly. No judge agents.
- **Identity and outputs.** The checked same-human procedure for every
  launch and output; receipts retained; outputs under the campaign folder.

## 4. Tasks

### 4.1 Where tasks come from

From each repository's own history, so that the work is real and the
check is independent of whoever writes the task.

1. Pick a commit that changed code together with tests.
2. The snapshot is its parent commit.
3. The task statement says what a developer would have been asked, in two
   to five sentences. A narrow task names the symbol or file. A broad task
   names the behavior only.
4. The check is that commit's tests, applied by the grader after the
   session, plus the existing tests of the touched project.
5. Research tasks are questions whose answer is in the snapshot: how a
   request flows, where a limit is set, what a decision document
   requires. The rubric lists each required fact with its file and lines.

Tasks are fixed, with their checks and rubrics, before any session of
their series runs.

### 4.2 Task matrix for Egret: eight tasks a repository

Each repository's eight tasks sit in **two areas of four related tasks**,
so that repeated facts and failures within a repository can be seen.

| # | Kind | Width | What it exercises |
| --- | --- | --- | --- |
| 1 | Fix a bug, with the failing test named | narrow | Verification first |
| 2 | Small change to a named symbol | narrow | Whether ordinary tools are already enough |
| 3 | Feature across several files | broad | Hidden dependencies, reading waves |
| 4 | Change that needs a rule found only in documents | broad | Intent: decisions and contracts |
| 5 | Write tests for existing behavior | broad | Finding how tests are built and run |
| 6 | Trace how something works, across components | broad research | Structure |
| 7 | Where is one thing set or decided | narrow research | Lookup |
| 8 | Two-step change: the second step depends on the first edit | broad | Whether earlier reading goes stale |

32 tasks in all. Two repeats each: 64 sessions.

### 4.3 Repository notes

| Repository | Tracked files | Main languages | Tests run with | Note |
| --- | ---: | --- | --- | --- |
| `bookbuilder` | 8,250 | C#, TypeScript, Vue | `dotnet test`, front-end test runner | Used before; new tasks only |
| `munarium` | 1,038 | Rust, Python, Java | `cargo test`, `pytest` | Used before; new tasks only |
| `askthefiles` | 839 | C#, Razor, PowerShell | `dotnet test` | New |
| `ServiceWire` | 161 | C# | `dotnet test` | New. Smallest. No guidance file |

- **Rust builds.** A cold Cargo build is slow and large. Rust coding tasks
  are limited to crates whose tests build and run in a few minutes from a
  warm target. Sessions that run Cargo go one at a time, one owner per
  target, per the standing rules. Disk is measured before the series and
  the D: floor is kept.
- **`airk` is not in the study.** The user removed it on 28 November 2026
  as too large and too volatile.
- **`ServiceWire`** has no guidance file. It is the natural test of a
  map with nothing else beside it.
- **Test profiles.** Each repository gets a small profile saying which
  commands the test tool may run. Writing and checking the four profiles
  is preparation work and costs nothing.

## 5. Egret: breadth

- **Design.** 32 tasks, two repeats, ordinary tools with tests. Arms: one.
- **Pilot first.** One task from each repository, one session each. It
  checks that guidance files load, the test tool works in each
  repository, receipts and transcripts are complete, and what a session
  costs. Faults are fixed before the other 60 sessions.
- **Coding of each session,** by `session_study.py`, extended before the
  series with rules written down in advance:

  | Measurement | What is recorded for each session |
  | --- | --- |
  | 1 | Each late fact, classed: hidden dependency, covering test, build or run, intent, other |
  | 2 | Bytes read from files and ranges never edited, cited or used in the answer, as a share of bytes read |
  | 3 | Reads classed as finding (led only to another search) or understanding (file later used) |
  | 4 | Tool-result bytes never drawn on again, weighted by the round trips they were carried |
  | 5 | Late facts and failure causes that recur within a repository's area |
  | 6 | Verification cost split: choosing tests, running, reading results, repairing; whether the first run was the right tests |

- **Stop rule.** If the first repeat of all 32 tasks shows no late fact or
  failure cause that the second repeat could add to, the second repeat is
  run only for the tasks with the most avoidable work.
- **Output.** A table of late facts by kind and repository; the cost split
  by phase with tests available; the waste and carried-context shares;
  failures by cause. Reported to the user before Firefly.

## 6. Firefly: depth

- **Design.** The 12 Egret tasks with the most avoidable work, five
  repeats each: 60 sessions. At least one task from each repository and
  from each kind in section 4.2 that showed avoidable work.
- **Purpose.** Tell what is stable from what is chance. One session of a
  task varies about twofold; five repeats show which late facts and
  failures occur every time.
- **Also measured.** How much of the variance in cost is explained by the
  number of read waves, and by whether the first test run was the right
  one.
- **Output.** For each task: the facts that arrived late in at least four
  of five sessions, and what each cost. These become the hand-supplied
  help in Gecko. Reported to the user before Gecko.

## 7. Gecko: hand-supplied help

### 7.1 Design

16 fresh tasks, four a repository: two broad coding, one narrow coding,
one research. None is a task from Egret or Firefly. Four arms, two
repeats: 128 sessions. Arms run interleaved.

| Arm | What the agent has | What it answers |
| --- | --- | --- |
| A, control | Ordinary tools with tests | The baseline, at the same time |
| B, map | A plus a hand-written map, always in context | Does an up-front map reduce read waves and cost with correctness held? Which map lines get used? |
| C, map and two tools | B plus stand-in `find` and `related` tools, a pointer and a skill | Are the tools used when the pointer and map mention them? Do they help beyond the map? |
| D, stale map | B's map, built from an older commit | How much does a stale map hurt? |

### 7.2 The map

- One map a repository, written by hand to the contents list of section
  6.10: what the repository is, how to build and test, where tests live,
  main components and entry points, conventions and traps, where
  decisions are written.
- Written from the repository and from Egret and Firefly findings,
  **before the Gecko tasks are drawn**, and never from a task's reference
  answer.
- Target 1,500 to 5,000 tokens. Its actual size and the session-start
  cost it adds are reported, cold and cached.
- Delivered by a short pointer in the guidance file that includes the map
  file. For `ServiceWire`, which has no guidance file, one is created in
  the snapshot for arms B to D.

### 7.3 The two stand-in tools

Arm C tests the form of the tools and whether they are used. It does not
test AIRK.

- A small stand-in MCP server, built from the existing evaluation
  server, offers `find` and `related` with the definitions of section
  6.10.
- Replies are produced mechanically from the snapshot by a script: exact
  search, enclosing definition ranges, uses by name, tests by naming
  convention and by reference, and the test command from the map. No
  model, no index, no reference answers.
- Where the script is wrong, it is wrong; its misses are recorded per
  session so that a poor result can be told from a poor stand-in.
- The pointer and skill state what the tools return. They do not tell the
  agent to use them.
- Recorded: whether each tool was called, on which round trip, what the
  agent did next, and the definitions' token cost.

### 7.4 The stale map

Arm D uses a map written for an older commit of the same repository,
chosen so that real drift has happened since: a file moved or renamed, a
test command changed, a component added. The drift is listed beforehand.
The measure is whether the agent is misled (reads a path that no longer
exists, runs a command that fails, misses the new component), what that
costs, and whether correctness falls. This sets how fresh the map must
be kept.

A free companion check, with no sessions: take each hand-written map's
facts and count over the repository's last 100 commits how many would
have changed them. That is the expected rewrite rate.

### 7.5 What decides the result

| Outcome | Reading |
| --- | --- |
| B cheaper than A, correctness held, fewer read waves | The map earns its tokens; build its generator |
| B no cheaper, or correctness lower | The map as written does not help; look at which lines were used before changing it |
| C tools called in most sessions where they could help, and C cheaper than B | Two tools are worth building |
| C tools rarely called | Presence and information are not enough; in-loop delivery (section 6.8) is the route |
| D clearly worse than B | Freshness machinery is required before any release |
| D about the same as B | The map tolerates drift; regeneration can be coarse |

With two repeats and twofold variance, a difference under about 15
percent on a single task means nothing. Results are read across the 16
tasks and by kind, and reported with their spread.

## 8. Preparation, in order

All free. Each is done before the series it serves.

1. Verify how the harness loads guidance files; change it to match normal
   use; confirm in a dry run.
2. Write and check the four test profiles. Measure disk and build times
   for the Rust repositories.
3. Draw the 32 Egret tasks from history, with checks and rubrics. Freeze
   them.
4. Extend `session_study.py` for measurements 1 to 6 and write the coding
   rules down.
5. Pilot: four sessions. Fix faults. Report the cost a session.
6. Egret, then its report.
7. Firefly, then its report.
8. Write the four maps and the four stale maps. Run the rewrite-rate
   check.
9. Build the stand-in `find` and `related` server and its reply script,
   with tests.
10. Draw the 16 Gecko tasks, with checks and rubrics. Freeze them.
11. Gecko, then the study report.

## 9. What the user must decide before any session

1. Consent, in explicit words, to send task text, source and test output
   from `askthefiles` and `ServiceWire` to Anthropic through the
   user's Claude account, as given before for `bookbuilder` and
   `munarium`.
2. Go for the pilot and Egret. Firefly and Gecko each wait for the
   previous report.
3. Sessions load each repository's own guidance files.
4. Whether the $200 ceiling includes Gecko, as planned here.

## 10. Limits

- The session test tool does not yet run .NET or Rust tests (section
  11.2). Until it does, coding tasks in the .NET and Rust parts of all
  four repositories cannot have test access.

- One acting model and one client. Nothing here says how another agent
  behaves.
- Tasks from history are biased toward work that was committed with
  tests.
- Measurements 2 to 4 rest on judging what the agent used.
- Arm C tests a stand-in. A good result shows the form works; a poor one
  may be the stand-in's fault.
- Arm D tests one kind of staleness for each repository.
- The test tool runs approved commands only. A developer's shell is
  wider.

## 11. Preparation record

### 11.1 Guidance files were never loaded in earlier sessions (28 November 2026)

Confirmed from the transcripts. The first model call of a `bookbuilder`
session and of a `munarium` session each carried about 4,100 tokens of
context in total, although `munarium`'s guidance file alone is 23 KB, and
no guidance text appears in any transcript. Every result so far describes
an agent working without the repository's own instructions.

What the client's documentation says, as read for this plan
(code.claude.com/docs, pages on memory, CLI reference, settings, skills
and environment variables):

| Point | Documented behavior | Consequence for the harness |
| --- | --- | --- |
| Which flag blocked loading | Not stated. The harness passes `--setting-sources ""` and replaces the system prompt; the documentation ties neither to `CLAUDE.md` | Must be found by a small probe (below) |
| Parent folders | `CLAUDE.md` is loaded from the working folder and every folder above it | Session work folders sit under the `airk` checkout today. With loading on, `airk`'s own `CLAUDE.md` would enter every session. Work folders must move outside any repository, or that file must be excluded with the documented `claudeMdExcludes` setting |
| `AGENTS.md` | Read only when no `CLAUDE.md` exists in the folder or above, unless a setting says both | Four repositories have both files, byte-identical or close; `CLAUDE.md` is what loads. A map pointer goes in `CLAUDE.md`, or in both |
| Imports | `@path` in `CLAUDE.md` pulls in another file at launch, up to four levels | The map can be its own file, included by one line. Behavior in headless mode is not documented and is part of the probe |
| Skills | Project skills load from `.claude/skills/`; only name and description are in context until used. `--disable-slash-commands` turns all skills off | The harness passes that flag today. Gecko arm C must drop it |
| User-level content | Excluding the user setting source is not documented to exclude the user's own `CLAUDE.md` | Exclude it explicitly, and disable automatic memory with the documented environment variable, so sessions do not carry this machine's personal context |
| Receipt of what loaded | Interactive only | The harness records first-call token counts and checks for a marker line from each expected file |

**Probe needed before the pilot.** Three or four one-turn headless calls
in a synthetic folder that holds only a made-up `CLAUDE.md` with a marker
line, an imported file with a second marker, and a parent folder with a
third. Each call asks the model to repeat the markers it can see. This
establishes which flags load the project file, whether imports work
headless, and whether the parent exclusion works. No repository content
is sent. Expected cost under $0.05 in total. It is a paid call, so it
waits for the user's word.

### 11.2 The session test tool is narrower than this plan assumed

`session_verify.py` offers `run_tests` in two forms only: pytest modules
under `clients/python/tests/` (written for `munarium`'s Python client),
and a fixed set of contract cases for one `bookbuilder` front-end module.
Its time limit is 120 seconds.

What the four repositories need:

| Repository | Tests found | Runner needed |
| --- | --- | --- |
| `askthefiles` | 1 .NET test project; 2 pytest files | `dotnet test` with a filter |
| `ServiceWire` | 7 .NET test and integration projects | `dotnet test` with a filter |
| `bookbuilder` | 4 .NET test projects; 421 front-end test files | `dotnet test`; the front-end runner by file |
| `munarium` | 27 Cargo packages, 49 Rust integration test files; 32 pytest files; 1 .NET test project | `cargo test` by package and test name; pytest; `dotnet test` |

Work to do, free:

1. Add profile kinds to the test tool: `dotnet-test` (project and filter),
   `cargo-test` (package and test filter, a warm target folder outside the
   session, offline), a general `pytest` (module pattern set by the
   profile), and a front-end runner by file.
2. Keep the tool's safety: only listed projects and selectors, no free
   command text, output capped, a longer and per-kind time limit.
3. One profile a repository, checked by running a known passing test and
   a known failing one.
4. Measure warm build and test times. A task whose tests take more than a
   few minutes warm is not used.
5. Tests for the new kinds, in `test_session_verify.py`.

.NET 10.0.204 is installed. D: has 730 GB free against the 200 GB floor.

### 11.3 Changes to this plan from the two findings

- **Section 3.** "Guidance loaded as in normal use" depends on the probe.
  Work folders move outside the `airk` checkout, or `airk`'s file is
  excluded. Moving the campaign's work location needs the user's
  approval.
- **Section 4.3.** Test access for .NET and Rust tasks depends on the
  test tool work above.
- **Section 8.** New first steps: the probe; then the test tool kinds and
  profiles. Task drawing can proceed in parallel, since tasks come from
  history and need no session.
- **Interpretation of earlier results.** The baseline and every series so
  far ran without repository guidance and, mostly, without tests. The
  study record says so already for tests; it now applies to guidance too.

### 11.4 Probe of guidance loading in headless mode (28 November 2026)

Run with the user's word. Five one-turn calls in a synthetic folder under
the session's scratch area, holding a made-up `CLAUDE.md` with a marker
line, an imported file, a parent `CLAUDE.md`, an `AGENTS.md` and a project
skill. No repository content was sent. Reported cost $0.038 in total.

| Call | Flags | Markers the model reported |
| --- | --- | --- |
| B | Harness flags, with `--setting-sources project` | None |
| C | As B, with the system prompt appended instead of replaced | None |
| D | As C, with the parent session's environment variables removed and skills not disabled | None. The project skill was listed in the session's start record |
| E | Almost no flags: model, one tool, turn limit | None |
| F | As E, asked directly what the project notes say | "NO-NOTES" |

**Result.** In headless mode here, client 2.1.330, the project's
`CLAUDE.md` did not reach the model under any flag combination tried. No
flag in the harness is the cause.

**Follow-up call G, from a trusted folder.** With the user's word, one
more call ran from `D:\code\Github\airk`, which the client's records
list as a trusted workspace, with the same near-empty flags as call E. The
model returned the first heading of that folder's `CLAUDE.md`. Reported
cost $0.029; probe total $0.067. So guidance does load in headless mode,
and the difference between this call and calls E and F is the folder.

**Cause, as far as it is established.** Headless mode delivered project
guidance in a folder the client records as trusted and did not in a new
folder it has no record of. Workspace trust is the likely rule. Two
things are still not separated: the earlier harness sessions ran in new
folders *and* with `--setting-sources ""`, so either alone may be enough
to block loading; and whether a folder under a trusted parent inherits
trust was not tested. How a folder becomes trusted without the
interactive prompt is not documented in what was read, and changing the
client's trust records by hand is a security setting that stays with the
user.

**What this means for the plan.**

- Every study session runs in a newly created folder, which the client
  does not trust, so repository guidance will not load there by itself.
  The always-present map of section 6.10 cannot be delivered through
  `CLAUDE.md` in the harness as it stands.
- A route that does not depend on it exists and is under the harness's
  control: put the guidance and the map into the session's system prompt
  with `--append-system-prompt`, which the harness already sets. That
  delivers the same text at the same point. It is a stand-in for how a
  client loads guidance, and the study must say so.
- The same rule matters for the product: a fresh clone, a build agent or
  any folder the user has not opened interactively would skip guidance,
  and a map delivered only through `CLAUDE.md` would be absent exactly
  there. The server's own instructions text and a
  session-start hook do not have that dependency.

### 11.5 Test tool extended; first real run (28 November 2026)

`session_verify.py` has two new profile kinds.

| Kind | The profile lists | The agent may select | What runs |
| --- | --- | --- | --- |
| `dotnet-test` | Test projects (`.csproj` paths), the `dotnet` runtime, a time limit up to 900 s | A listed project, optionally `project::Name` to run tests whose full name contains `Name` | `dotnet test` on that project, packages restored from the machine's cache only, build output reduced to errors |
| `cargo-test` | Packages, the workspace manifest, a target folder outside the session, the `cargo` runtime, a time limit | A listed package, optionally `package::name` | `cargo test --offline -p package` with that target folder |

- The agent never supplies command text. Anything that is not a listed
  project or package, or a filter outside letters, digits, underscore and
  the separator, is refused. One project or package a call.
- A missing package fails the run. Nothing is downloaded.
- **These two kinds are not a sandbox.** They build and run the edited
  checkout's code under the launching account, as a developer's own test
  run does. The existing Python and front-end kinds keep their tight
  workers. The difference is stated in the tool's source.
- Unit tests: 5 pass (`test_session_verify.py`), including the new
  selection and profile checks, with literal expected values.

**Real run, .NET.** A clean copy of `ServiceWire` at its head commit, under
the campaign folder. The unit test project built and ran through the
tool: 72 tests (66 passed, 6 skipped) in 17.5 s cold, then 5 tests by name
filter in 4.3 s with 712 bytes of output. Outputs owned by the human
account; 15.8 MB on disk. The checked-session guard was stubbed for this
run, so the tool's command and environment are proven and its guard path
is as it was.

**Not yet run for real.** The `cargo-test` kind: it needs a warm target
folder for `munarium`, whose first build is long and large, and is
scheduled with the disk measurement. The front-end tests of `bookbuilder`
need installed packages in the session copy and have no kind yet.

### 11.6 Task candidates from history (28 November 2026)

`study_task_candidates.py` lists non-merge commits that changed source
files together with test files, at most 25 such files, over the last 400
commits. A candidate is "narrow" when it touched one or two source files.

| Repository | Candidates | Narrow | Broad |
| --- | ---: | ---: | ---: |
| `ServiceWire` | 33 | 12 | 21 |
| `askthefiles` | 14 | 4 | 10 |
| `munarium` | 77 | 17 | 60 |
| `bookbuilder` | 191 | 39 | 152 |

- All four have enough for eight tasks. `askthefiles` is thin: 14
  candidates, 4 narrow. Its research tasks and its two-step task do not
  need a commit with tests, which leaves five coding tasks to find among
  the 14.
- Many commit subjects say little ("more fixes", "4.0.7"). The task
  statement is written from the change itself, not from the subject.
- The lists are private inputs under the campaign folder. Choosing the 32
  tasks, writing their statements and freezing their checks is the next
  step and is done by hand.

### 11.7 Preparation still to do

1. Run `cargo-test` for real on `munarium` with a warm target; measure
   build time and disk.
2. Profiles for `askthefiles`, `bookbuilder` and `munarium`, each checked
   with a passing and a failing test.
3. Choose and freeze the 32 Egret tasks with their checks and rubrics.
4. Deliver repository guidance through the session's system prompt in the
   harness (section 11.4), and record what was delivered in each receipt.
5. Extend `session_study.py` for measurements 1 to 6, with the coding
   rules written down first.
6. Run the real tool through its checked-session guard once, end to end.

### 11.8 Real test runs in the four repositories (28 November 2026)

Each ran through the session test tool on a clean `git archive` copy under
the campaign folder, offline.

| Repository | What ran | Result |
| --- | --- | --- |
| `ServiceWire` | Unit test project | 72 tests in 17.5 s cold |
| `askthefiles` | Web test project | 342 tests (231 passed, 111 skipped) |
| `munarium` | .NET client test project | 112 tests passed |
| `munarium` | Rust package `munarium-api-types`, `cargo test --offline` | **Fails before building.** A locked dependency (`zip 9.8.0`) is not in this machine's Cargo cache, so the server has not been built here with its current dependencies. Its toolchain file also names a Linux target |
| `bookbuilder` | Not yet run | |

**Consequence for `munarium`.** Rust server tasks cannot have test access
here unless the missing crates are fetched once, which is a download and
needs the user's word, and the server then builds on Windows, which is not
known. Until then `munarium`'s coding tasks are drawn from its Python and
.NET clients, whose tests run. Its research tasks can still cover the Rust
server, since they need no tests.

### 11.9 How a task's check is proven

A commit often bundles several changes, and its tests then call things the
other changes added. A task therefore usually cannot use the commit's test
file whole. The check is a small test file written by hand from the
commit's own tests for that one change, kept beside the task.

`study_task_check.py` proves each task before it is used. It makes two
clean copies, the task's base commit and its solution commit, lays the
check file over each, runs the task's selectors through the test tool, and
requires the base to fail and the solution to pass. It writes the proof,
with digests, beside the task. A task without a sound proof is not used.

- For a bug-fix task that names its failing test, the check file is also
  placed in the session's starting copy (`"visible": true`). Otherwise the
  solver never sees it.
- The test tool gained an unguarded mode for this: no acting agent is
  present, so the checked-session procedure around each call is skipped.

**First task proven.** `servicewire-E1`, a narrow bug fix (console logging
prints `System.String[]` in place of the formatted message; from the
v6.0.1 fixes). Base commit: 1 test failed on its assertion. Solution
commit: 1 passed.

### 11.10 What the first tasks showed about drawing tasks

- **Old history is unusable for tests.** `ServiceWire` has 33 candidate
  commits, but only those from 2026 target a framework the installed
  toolchain builds. Earlier ones target frameworks that are not installed.
  Each repository's usable window has to be found the same way.
- **Stage commits hold several tasks each.** One 2026 `ServiceWire`
  commit fixes five reported issues; another lists nine changes. A task is
  one of those changes, stated from the release notes and the code.
- **Some tests fix an interface the solver could not guess.** A test that
  calls a new constructor argument added only for testing cannot check a
  task unless the task statement gives that interface. Such changes are
  used only when the statement can reasonably specify it.
- **Writing 32 tasks is hours of careful work,** one at a time: read the
  change, write the statement, extract the check, prove it. It will take
  several working sessions.

Preparation still to do, replacing section 11.7:

1. The other 31 Egret tasks, each with a sound proof: 7 more for
   `ServiceWire`, 8 each for the other three.
2. A real test run for `bookbuilder`'s .NET tests.
3. The user's decision on fetching `munarium`'s missing crates.
4. Deliver repository guidance through the session's system prompt in the
   harness, recorded in each receipt.
5. Extend `session_study.py` for measurements 1 to 6, with the coding
   rules written down first.
6. Run the test tool once through its checked-session guard, end to end.

### 11.11 `munarium`'s Rust tests now run (28 November 2026)

The user authorized fetching the missing crates. `cargo fetch --locked`
on the clean copy's `server/Cargo.toml` took 23 s and added about 0.4 GB
to the machine's Cargo cache (2.01 GB to 2.40 GB). Nothing in the user's
checkout was touched.

`cargo test --offline -p munarium-api-types` then ran through the session
test tool: built cold and passed in 22.4 s (10 and 3 tests in its two
test files), with 0.71 GB in the study's own target folder and no compiler
left running. So the server workspace does build on Windows for this
package, despite its toolchain file naming a Linux target.

This supersedes the consequence stated in section 11.8: `munarium`'s Rust
server can now supply coding tasks with tests. Still to measure: the cold
and warm build of the larger packages (the server itself), before a task
that needs them is accepted. Sessions that run Cargo share one target
folder and so run one at a time.

### 11.12 `ServiceWire`'s eight Egret tasks are written (28 November 2026)

The task files are private inputs under the campaign folder. Two areas of
four related tasks each.

| Slot | Kind | Width | Area | Check | State |
| --- | --- | --- | --- | --- | --- |
| E1 | Bug fix, failing test visible | narrow | Host lifecycle and logging | One extracted test | Proven |
| E2 | Small change to a named class | narrow | Host lifecycle and logging | One extracted test | Proven |
| E3 | Feature across several files | broad | Host lifecycle and logging | One extracted test | Proven |
| E4 | Bug fix | narrow | Parameter wire format | One extracted test | Proven |
| E5 | Write tests for existing behavior | broad | Parameter wire format | Four planted faults the new tests must catch | Faults located; grader not built |
| E6 | Trace a call, client to host and back | broad research | Call path | Rubric of 8 facts, 6 essential | Written |
| E7 | Where settings are decided | narrow research | Compression settings | Rubric of 5 facts | Written |
| E8 | Two-step change, second depends on first | broad | Parameter wire format | One extracted test | Proven |

"Proven" means `study_task_check.py` ran the check on clean copies and saw
it fail on the base commit and pass on the solution commit.

Departures from the task matrix of section 4.2:

- **No task needs a rule found only in documents.** At the commits these
  tasks start from, `ServiceWire` has no documents beyond its README. Slot
  4 is a second bug fix instead. That kind has to come from the other
  repositories.
- **The test-writing task is graded by planted faults.** The solver's new
  tests must pass on its own final copy, the library must be unchanged,
  and each of four single-line faults (a changed type code) must make at
  least one new test fail. The grader for this is still to write.
- **A feature task's check fails on the base by not compiling,** since the
  check calls what the feature adds. The other proofs fail on an
  assertion or an exception.

**A leftover compiler server, found and fixed.** After the proofs, one
proof folder could not be deleted: `dotnet test` had left its shared C#
compiler server running, holding files inside the folder. The test tool
now turns off the shared compiler and build-node reuse for every .NET
run. A re-run of the E1 proof left no build process behind, and the proof
copies are removed once each proof is written. Each study session's test
runs will be a little slower for it.

Preparation still to do, replacing the list in section 11.10:

1. 24 more Egret tasks: 8 each for `askthefiles`, `munarium` and
   `bookbuilder`, with at least one that needs a rule from documents.
2. The planted-fault grader for test-writing tasks.
3. A real test run for `bookbuilder`'s .NET tests, and for `munarium`'s
   larger Rust packages.
4. Deliver repository guidance through the session's system prompt in the
   harness, recorded in each receipt.
5. Extend `session_study.py` for measurements 1 to 6, with the coding
   rules written down first.
6. Run the test tool once through its checked-session guard, end to end.

### 11.13 `askthefiles`: two obstacles (28 November 2026)

**Older commits do not build offline.** A commit from September needs
package versions of its time, and the machine's NuGet cache holds only
the current ones, so the restore fails. Fetching old packages would be a
download for every such commit.

The answer adopted needs no download: a task may start from the current
head with one change taken back out. `study_task_check.py` builds the
base copy from the head commit and applies the chosen commit's changes to
named paths in reverse (`"revert": {"commit": ..., "paths": [...]}`); the
solution copy is the head itself. Everything then builds with what is
installed. It works only where the old change still applies cleanly in
reverse to today's code, which the proof shows case by case. The same
function builds a session's starting copy. This also reopens older
history in `ServiceWire`.

**Most `askthefiles` tests need a database that is not running.** Of its
342 tests, 111 are skipped here. They are marked to run only when
`ASKTHEFILES_TEST_DATABASE` points at the project's isolated local
PostgreSQL test service, defined in `deploy/compose.account-tests.yaml`
(image `postgres:16`, bound to the loopback address only, data in memory).
The first `askthefiles` task drawn, a change to how cited originals are
authorized whose rule is written in a document, has its only test among
the skipped ones. Its proof was correctly refused: the check "passed" on
the starting code because the test did not run.

About 100 tests in some 20 files need no database: email provider API,
data connectors, scaffolding, help, canonical URLs, provider
configuration, presentation intake and others.

**Decision for the user.**

- *Run the test database for the study.* Start the project's own compose
  service while `askthefiles` sessions and proofs run, and pass its
  connection setting to the test tool. All of the repository's tests
  become usable, including the tasks closest to real work there. It needs
  Docker running, the `postgres:16` image (a download if it is not already
  present), a container alive for the duration, and the agent's test runs
  then touch a local database. The container is stopped and removed when
  the series ends.
- *Stay with tests that need no database.* Nothing to start or download.
  `askthefiles` tasks are then limited to the areas listed above, and the
  document-rule task above is dropped.

Docker 29.8.0 is installed; its service was not running when checked.

### 11.14 `askthefiles` test database in use; first task proven (28 November 2026)

The user chose to run the project's test database for the study.

- **Docker.** Its service was not running. Docker Desktop was started; its
  disk image (`docker_data.vhdx`, 265.7 GB) and WSL's configured 16 GB swap
  are on C:, which has 2,425 GB free. The `postgres:16` image (468 MB) was
  pulled.
- **Container.** Started from the repository's own
  `deploy/compose.account-tests.yaml` under the project name
  `airk-study-askthefiles-tests`: loopback address only, port 55432, data
  in memory. Nothing in the user's checkout was changed. It is started for
  each batch of proofs or sessions and taken down afterwards.
- **The test tool.** A profile may now carry up to eight settings its
  tests need (`"env": {...}`), written by the profile's author and never
  by the acting agent. Names that steer the tool chain itself (`PATH`,
  the package and Cargo cache locations and similar) are refused. The
  `askthefiles` profile passes the connection setting from the project's
  own compose file.

**A fault in the take-back-out mode, found by its own proof.** The first
attempt still reported the check passing on the starting code. The copy
had not been changed at all: session folders sit inside the `airk`
checkout, so Git treated the copy as part of that repository, skipped
every path in the patch and reported success. `study_task_check.py` now
gives Git a ceiling at the copy's parent folder and refuses to continue
unless every named path actually changed.

**`askthefiles-E4` is proven.** A change whose rule is written only in a
document (`docs/operations/munarium-vocabulary.md`): which identities are
compared when a cited original is opened. It starts from head f8081f5 with
commit 15f54ba taken back out of two files. Base: 2 tests failed.
Solution: 5 passed, 2 skipped (those two need a live server).

Lesson recorded for every later proof: a check that "passes" on the
starting code can mean the test was skipped or the starting code was
never changed. The proof step exists to catch exactly that, and did,
twice.

### 11.15 `askthefiles`' eight Egret tasks are written (28 November 2026)

**How most tasks are now formed.** Whole commits rarely reverse cleanly
against today's code: 4 of 14 candidates in `askthefiles`, 2 of 33 in
`ServiceWire`, 12 of 77 in `munarium`, 10 of 191 in `bookbuilder`. So a
task usually starts from the head commit with one behavior taken out by a
small hand-written edit (`start_edits`, `start_delete`). The repository's
own existing tests for that behavior are the check. When the check is
hidden, those tests are deleted from the starting copy and laid back from
head for grading. History still chooses the behavior; the edit is by
hand.

| Slot | Kind | Width | Area | Check | State |
| --- | --- | --- | --- | --- | --- |
| E1 | Bug fix, failing test visible | narrow | Identity and multi-factor rules | One existing test | Proven |
| E2 | Small change to a named method | narrow | Identity and multi-factor rules | An existing test class | Proven |
| E3 | Feature | broad | Page addresses | An existing test class | Proven |
| E4 | Change whose rule is only in a document | broad | Knowledge catalog and cited originals | An existing test class | Proven |
| E5 | Write tests for existing behavior | broad | Licensing rules | Four planted faults | Proven fair |
| E6 | Trace the checks before a cited original is returned | broad research | Knowledge catalog and cited originals | Rubric of 8 facts, 5 essential | Written |
| E7 | Where a rule is decided and enforced | narrow research | Identity and multi-factor rules | Rubric of 4 facts | Written |
| E8 | Two-step change | broad | Identity and multi-factor rules | Two existing test classes | Proven |

**Test-writing tasks, proven fair.** `study_task_check.py` now proves a
planted-fault task: the repository's existing tests pass on the starting
copy and still pass under each planted fault, one at a time, so only tests
the solver adds can catch them. Both such tasks pass: `askthefiles-E5`
(four faults in the license rules) and `servicewire-E5` (four changed
type codes). Grading a session against the faults is a separate step,
still to write.

Limits of these eight:

- E3 changes one file. It is broad in its rule, not in the files touched.
- E1, E2, E7 and E8 share one source file. That is by design, for seeing
  repeated facts within an area, but it is a narrow slice of the
  repository.
- Several checks need the test database, so it must be up for those
  sessions and their grading.

Count so far: 16 of 32 Egret tasks. `munarium` and `bookbuilder` remain.

### 11.16 `munarium`'s eight tasks, a Cargo hazard, and the session tools (28 November 2026)

The user directed on this date that the study proceed without stopping for
input, the only stop being an action that would take paid spend over the
$200 ceiling.

**`munarium` tasks.** All eight are written. Larger Rust packages were
measured first: `munarium-store-mem` and `munarium-datastore` each build
cold and run their tests in about 33 s.

| Slot | Kind | Width | Area | Tests | State |
| --- | --- | --- | --- | --- | --- |
| E1 | Bug fix, failing test visible | narrow | Streaming turn parser (Python client) | pytest | Proven |
| E2 | Small change to named types | narrow | Client models for turn execution (.NET client) | .NET | Proven |
| E3 | Feature | broad | Client models for turn execution (Python client) | pytest | Proven |
| E4 | Change whose rule is only in a document | broad | Vector index build inputs (Rust server) | Cargo, a non-default feature | Proven |
| E5 | Write tests for existing behavior | broad | Streaming turn parser | pytest, three planted faults | Proven fair |
| E6 | Trace the streaming turn from bytes to result | broad research | Streaming turn parser | Rubric of 7 facts, 6 essential | Written |
| E7 | What the event size limit is and what passing it does | narrow research | Streaming turn parser | Rubric of 4 facts | Written |
| E8 | Two-step change | broad | Streaming turn parser | pytest | Proven |

E2 and E3 are the same server feature exposed on two clients, which gives
a repeated fact across sessions by design. The first version of E5 was
refused twice by its proof: once because the edit that removed two tests
also removed a helper, and once because existing tests already caught two
of its three faults. Its faults were replaced with three the existing
tests do not catch.

**Two copies sharing a Cargo build folder ran each other's test binary.**
The proof of E4 reported the real change failing. Cargo names a workspace
package by its path inside the workspace, so the base copy and the
solution copy looked identical to it, and a freshly extracted copy's files
carry old timestamps, so Cargo judged the earlier build current. Two study
sessions on one repository would have had the same fault. A `cargo-test`
profile now always builds in the session's own folder
(`"target_dir": "session"`); the shared folder was removed. This costs a
cold build per copy, about 35 s for these packages, and about 0.7 to 2.5
GB a session until the session is settled.

**Other changes to the session test tool.**

- A `cargo-test` profile may name up to eight Cargo features, for tests
  behind a non-default feature.
- .NET runs now show each failing test's message and stack. The setting
  that quieted build warnings had also silenced the tests, leaving only a
  count, which is useless to an agent.

**`study_session.py`** connects a proven task to the runner. `prepare`
builds the starting copy once for a task (with a visible check in place),
a solver file that holds the instruction and nothing about the check, the
test profile, and the repository's guidance file. `grade` copies a
finished session's files, lays the hidden check over the copy and runs it;
for a test-writing task it also requires the product code unchanged and
every planted fault caught; a research answer is set beside its rubric
for a person to judge. Dry run on `servicewire-E1`: an untouched starting
copy grades FAIL and the real change grades PASS.

**Guidance delivery.** `agent_cost_run.py` takes `--guidance-file`. The
file's text is placed before the task in the form a client uses for
project instructions, and its name, size and digest are recorded in the
session receipt. This is the stand-in of section 11.4.

**`bookbuilder`.** Its test project builds in 47 s in a clean copy. Some
of its tests fail there because they expect an installed pipeline
catalog, so only tests a proof shows passing on a clean copy are used.
Two tasks are proven so far (E1, a visible-test bug fix in scene planning
progress; E2, a load-time rule for versioned planners). For both, the
project's bug log at head describes the cause and the fix, so that entry
is removed from the starting copy.

Count: 26 of 32 Egret tasks.

### 11.17 Task set closed at 28; pilot run (28 November 2026)

**`bookbuilder` supplies four tasks, not eight.** Two proven coding tasks
(E1, E2) and two research tasks (E6, E7).

- Its desktop application (`ironspire/factory`) does not compile from a
  clean copy of head: a name it uses is not in the tracked files. Two
  tasks drawn there (collapsible navigation categories; two navigation
  faults) were refused by their proofs and are dropped. The two research
  tasks on the same code stay, since reading needs no build.
- Its main test project takes 8.5 minutes to run whole in a clean copy,
  and at least 275 tests fail there because they expect an installed
  pipeline catalog.
- Its front-end tests have no runner in the test tool.
- Finding four more sound tasks there would take hours with uncertain
  return. The gap is recorded instead: `bookbuilder` has no feature,
  document-rule, test-writing or two-step task.

The Egret set is therefore 28 tasks: 8 `ServiceWire`, 8 `askthefiles`, 8
`munarium`, 4 `bookbuilder`. By kind: 5 bug fixes, 4 small changes, 3
features, 2 document-rule changes, 3 two-step changes (17 coding tasks,
each with a proven check), 3 test-writing tasks proven fair, and 8
research tasks with rubrics.

**Authorization.** The user's instruction to proceed without stopping,
within the $200 ceiling, is taken as the go for the paid series and as
consent to send task text, source and test output from `askthefiles` and
`ServiceWire` to Anthropic, both repositories having been named by the
user for these sessions.

**Pilot.** One session in each repository, the visible-test bug fix (E1),
ordinary tools with tests, the repository's guidance placed before the
task.

| Session | Cost | Round trips | Test runs | Guidance bytes | Check |
| --- | ---: | ---: | ---: | ---: | --- |
| `servicewire-E1` | $0.055 | 5 | 1 | none (no file) | Passed |
| `munarium-E1` | $0.083 | 4 | 1 | 23,039 | Passed |
| `askthefiles-E1` | $0.153 | 8 | 3 | 2,790 | Passed |
| `bookbuilder-E1` | $0.173 | 9 | 2 | 10,198 | Passed |

Total $0.463, about $0.12 a session, well under the $0.60 at which the
plan would have been cut back.

- In `bookbuilder` the agent also wrote an entry in the project's bug log,
  which that repository's guidance asks for and the task did not. Guidance
  changes what the agent does; earlier series, run without it, did not
  show this.
- **A fault found by the pilot.** The runner deleted each session's files
  after saving a patch, so the hidden check had nothing to run against.
  `agent_cost_run.py --keep-work` now leaves them, and the four pilot
  sessions were graded from their starting copies plus their saved
  patches.
- The runner's list of changed files includes build output, because tests
  build inside the session's files. Measurements ignore build folders.

**Series tooling.** `study_series.py` prepares, runs, grades and logs each
session one at a time, resumes after an interruption, and will not start a
session once counted spending plus a one-dollar allowance would pass the
ceiling.

## 12. Measurement rules, fixed before Egret was read

Applied by `session_measures.py`. Nothing here judges correctness.

A file is **used** by a session when the session edited it, or its name
appears in the final answer, or a test the session ran named it. Any other
file the session read is **unused**.

| # | Measurement | Rule |
| --- | --- | --- |
| 1 | Late facts by kind | A late fact is a used file first read in a second or later read wave, or after the first edit or test run. Kind by file: a test file is a covering test; a project, build or configuration file is build or run; a document is intent; other source is a dependency. An unused late read is waste, not a fact |
| 2 | Waste | Bytes returned by reads of unused files, as a share of all bytes returned by reads |
| 3 | Finding and understanding | Bytes from reads of used files are understanding. Bytes from searches and from reads of unused files are finding |
| 4 | Carried context | A tool result's bytes times the round trips after it is its carried weight. The measure is the share of carried weight belonging to searches and unused reads |
| 5 | Repeats | A late-fact file, or a failed grade, seen in two or more sessions of one repository |
| 6 | Verification | From the first test run on: cost of rounds that ran tests, rounds that edited (repair) and other rounds; number of test runs; whether the first run passed |

Known weaknesses, stated in advance:

- "Used" by name in the final answer over-counts common file names and
  under-counts files the agent learned from but did not mention.
- File kind is taken from the path and extension.
- For a bug-fix task whose failing test is visible, a first test run that
  fails is the agent reproducing the fault, not choosing the wrong test.
  Measurement 6's "first run passed" is read with the task kind.
- Bytes are counted, not tokens.

## 13. Egret: what ran

Results are in
[back-to-rust.md section 5.7](back-to-rust.md#57-egret-results-for-review-28-november-2026).
This section records the run.

- 28 November 2026, `study_series.py`, 28 tasks, 2 repeats, ceiling $40.
  56 sessions logged, none failed to run, $11.81 by receipts. The four
  pilot sessions are the first repeat of their tasks.
- `askthefiles` test database up for the whole series and taken down
  after; no build process or container left running.
- Grading: `study_session.py grade` for coding and test-writing sessions.
  Research answers: a citation check (same file, overlapping lines, with
  the short names answers define for long paths) passed 12 outright; the
  other four were read. Two used a citation form the check does not parse;
  one named enforcement sites the rubric had not listed
  (`askthefiles-E7`: authorization policies in the program's start-up
  file); one traced the current wire path where the rubric cited the older
  one (`servicewire-E6`). All four were judged correct, and both rubrics
  need correcting before reuse.
- One failure: `munarium-E5`, first repeat, caught two of three planted
  faults.
- Measurements: `session_measures.py` and `session_study.py`, outputs
  beside the series (`measures.json`, `phases.json`).
- Disk: the series folder is 16 GB, mostly per-session build output kept
  for grading. It can be reduced to transcripts, receipts, patches and
  grades once the user has reviewed the results. D: has 712 GB free
  against the 200 GB floor.
- **Fault to fix before the next series.** The test tool's .NET output
  setting lists every passing test. A passing run returned a median of 7
  KB and 31 KB in `askthefiles`. It should return a few lines when tests
  pass and full detail only for failures.

## 14. Firefly: what ran

Results are in back-to-rust.md section 5.7, under "Measured again with
concise test output".

- 28 November 2026, after `session_verify.py` was changed from
  `console;verbosity=normal` to `minimal` (a failing test still shows its
  message and stack; 50 passing tests return 420 bytes).
- `study_series.py --repeats 1 --ceiling 60 --count-spend Egret` over the
  20 tasks that have tests. 20 sessions, exit 0, $3.77 by receipts.
- 18 of 20 passed. `askthefiles-E3`: one of ten hidden test cases failed
  (a redirect placed after a check that answers 503 for account pages).
  `munarium-E5`: two of three planted faults caught, the same one missed
  as in Egret's first repeat.
- Test database up for the series and down after; no build process or
  container left running.
- The name Firefly was planned for the depth series. Series take the next
  letter as they are run, so later series move on from G.
