# Paid sessions for the agent study: plan

Part B of [the study](agent-needs-study.md), for
[the back-to-Rust plan](back-to-rust.md#52-part-b-new-sonnet-sessions-with-ordinary-tools-only).
Written 28 November 2026. **Nothing here has run. No session starts until
the user gives consent for the three added repositories and says go.**

## 1. What the sessions are for

1. Watch what an unaided agent does on realistic work in five
   repositories, and take the eight measurements of
   [section 5.6](back-to-rust.md#56-measurements-the-paid-sessions-must-produce).
2. Test by hand the leading candidate of
   [section 6.10](back-to-rust.md#610-the-leading-candidate-two-tools-a-skill-and-a-map-that-stays-fresh):
   a map that is always present, two tools, and what a stale map costs.

## 2. Budget and series

Hard ceiling $200, counted from session receipts. A series stops when its
ceiling is reached, whatever is left to run.

| Series | Tranche | Sessions planned | Expected cost | Ceiling |
| --- | --- | ---: | ---: | ---: |
| Pilot (part of Egret) | 1 | 5 | under $2 | within Egret |
| Egret | 1, breadth | 80 | $10 to $30 | $40 |
| Firefly | 2, depth | 60 | $8 to $25 | $60 |
| Gecko | 3, hand-supplied help | 160 | $20 to $55 | $60 |
| Reserve | reruns after harness faults | | | $40 |

Expected costs assume $0.10 to $0.35 a session. Sessions so far cost
$0.05 to $0.25 without tests in the larger repositories; `airk` and
`bookbuilder` are bigger than anything run before, so the first five
pilot sessions set the real figure. If the pilot shows more than $0.60 a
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

40 tasks in all. Two repeats each: 80 sessions.

### 4.3 Repository notes

| Repository | Tracked files | Main languages | Tests run with | Note |
| --- | ---: | --- | --- | --- |
| `bookbuilder` | 8,250 | C#, TypeScript, Vue | `dotnet test`, front-end test runner | Used before; new tasks only |
| `munarium` | 1,038 | Rust, Python, Java | `cargo test`, `pytest` | Used before; new tasks only |
| `askthefiles` | 839 | C#, Razor, PowerShell | `dotnet test` | New |
| `airk` | 10,966 | Python, Rust, TypeScript | `cargo nextest`, `pytest`, extension tests | New. Largest. See below |
| `ServiceWire` | 161 | C# | `dotnet test` | New. Smallest. No guidance file |

- **Rust builds.** A cold Cargo build is slow and large. Rust coding tasks
  are limited to crates whose tests build and run in a few minutes from a
  warm target. Sessions that run Cargo go one at a time, one owner per
  target, per the standing rules. Disk is measured before the series and
  the D: floor is kept.
- **`airk`.** Its own `CLAUDE.md` asks for identity checks through a
  shell that these sessions do not have. The file is loaded as it is,
  since that is normal use, and what the agent does about it is recorded.
  Tasks avoid the model-identity-hashed sources.
- **`ServiceWire`** has no guidance file. It is the natural test of a
  map with nothing else beside it.
- **Test profiles.** Each repository gets a small profile saying which
  commands the test tool may run. Writing and checking the five profiles
  is preparation work and costs nothing.

## 5. Egret: breadth

- **Design.** 40 tasks, two repeats, ordinary tools with tests. Arms: one.
- **Pilot first.** One task from each repository, one session each. It
  checks that guidance files load, the test tool works in each
  repository, receipts and transcripts are complete, and what a session
  costs. Faults are fixed before the other 75 sessions.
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

- **Stop rule.** If the first repeat of all 40 tasks shows no late fact or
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

20 fresh tasks, four a repository: two broad coding, one narrow coding,
one research. None is a task from Egret or Firefly. Four arms, two
repeats: 160 sessions. Arms run interleaved.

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
percent on a single task means nothing. Results are read across the 20
tasks and by kind, and reported with their spread.

## 8. Preparation, in order

All free. Each is done before the series it serves.

1. Verify how the harness loads guidance files; change it to match normal
   use; confirm in a dry run.
2. Write and check the five test profiles. Measure disk and build times
   for the Rust repositories.
3. Draw the 40 Egret tasks from history, with checks and rubrics. Freeze
   them.
4. Extend `session_study.py` for measurements 1 to 6 and write the coding
   rules down.
5. Pilot: five sessions. Fix faults. Report the cost a session.
6. Egret, then its report.
7. Firefly, then its report.
8. Write the five maps and the five stale maps. Run the rewrite-rate
   check.
9. Build the stand-in `find` and `related` server and its reply script,
   with tests.
10. Draw the 20 Gecko tasks, with checks and rubrics. Freeze them.
11. Gecko, then the study report.

## 9. What the user must decide before any session

1. Consent, in explicit words, to send task text, source and test output
   from `askthefiles`, `airk` and `ServiceWire` to Anthropic through the
   user's Claude account, as given before for `bookbuilder` and
   `munarium`.
2. Go for the pilot and Egret. Firefly and Gecko each wait for the
   previous report.
3. Sessions load each repository's own guidance files.
4. Whether the $200 ceiling includes Gecko, as planned here.

## 10. Limits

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
