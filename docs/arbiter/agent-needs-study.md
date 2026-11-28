# What a coding agent does and where its cost goes: study record

Stage 1 of [the back-to-Rust plan](back-to-rust.md#5-the-study-evidence-before-design).
This page holds the findings as they land. Outside sources are in
[agent-needs-sources.md](agent-needs-sources.md).

**State on 28 November 2026:** Part A (existing transcripts) has a first
result. Part C (online research) has a second pass, with the sources read. Part B (new paid
sessions) has not started and waits on the user's consent for the three
added repositories.

## Part A: the transcripts we already have

### Method

`scripts/arbiter-answer-eval/session_study.py` reads each session's
`stream.jsonl`. It classes every round trip by the tools it used, prices it
from its own token usage at one price ($2 input, $10 output, $0.10 cache
read, $4 cache write per million tokens), and splits the session into
phases: *discovery* (before the first edit, or everything but the final
answer when nothing is edited), *writing* (first edit to first test run)
and *verification* (first test run onward). It also counts read waves (round
trips that read files before the first edit), files first read in a later
wave, repeated reads, and files first read after editing began. It judges
nothing about correctness.

Sessions coded: 62 unaided baseline sessions (20 tasks; no shell, no
tests), 8 of series E2E-single-r1 (tests available), 22 of Aardvark and 50
Dragonfly repair sessions.

### Findings

1. **Without tests, most of the cost is spent before the first edit.**

   | Sessions | Count | Discovery | Writing | Verification | Final answer |
   | --- | ---: | ---: | ---: | ---: | ---: |
   | Baseline, coding tasks | 44 | 73% | 27% | none available | 0% |
   | Baseline, research tasks | 18 | 94% | 0% | none available | 6% |
   | E2E-single, ordinary tools, tests available | 4 | 51% | 15% | 23% | 12% |

   The last row is four sessions and is a first indication only. With
   tests, about a quarter of the cost moved to verification.

2. **Reading is sequential.** Baseline sessions read 824 distinct files in
   all, and only 150 of them in the first wave. The median session had 5
   read waves, and the median coding session made its first edit on round
   trip 8. Coding tasks read
   a median of 10.5 files, research tasks 15.

3. **The files read late were mostly already on screen.** Of 639 files
   first read in a second or later wave, 575 had been named in an earlier
   search result before the previous wave, and 64 were first named by the
   search just before. The agent usually had the path. What it lacked was
   the knowledge that the file mattered. This count is generous: a search
   that lists 250 paths "shows" all of them. It still points the same way
   as the cases read by hand: the missing fact is a file's role, not its
   location.

4. **The newly found files arrive by following names.** In the 64 cases the
   preceding search was almost always for a class, function or message
   name taken from the file just read: a handler leads to its service, the
   service to a scope class, a front-end call to the back-end handler
   through a message name. These are call and wiring links.

5. **Search-only round trips are common but short.** 19 of 62 baseline
   sessions spent two or more round trips searching before the first read.
   None spent more than three.

6. **Agents do not re-read files they edited.** Of 110 repeated reads in
   the baseline, 2 followed the agent's own edit to that file. The rest
   read another part of a file read before. These sessions had no tests,
   so this says nothing about re-reading after a failed test.

7. **Files are still being discovered after editing begins.** 35 files in
   the baseline were first read after the first edit, in 17 of 44 coding
   sessions.

8. **The unaided baseline is not stable from day to day.** Munarium-T1 with
   the same task file, system prompt and tools cost $0.55 with 28 tool
   calls on 27 November and $0.17 with 12 tool calls twelve hours later.
   The cause is not established. Any comparison needs controls run at the
   same time, and the study must record every model setting.

### What this suggests, to be tested

- The largest block of cost is discovery, and discovery is a chain of read
  waves. A reply that turns five waves into two is the saving to aim for.
  Whether that is possible is what the hand-supplied-fact sessions test.
- Naming files is not enough; the agent already has the names. The fact
  that would shorten the chain is "these are the files on the path, and
  this is each one's part in it".
- The links the agent follows by hand (handler to service, call to
  handler through a message name) are the kind an index of definitions and
  call edges holds. Cross-language wiring by message name is not a call
  edge and needs checking against what the index stores.
- With tests available, verification takes a real share of the cost.
  Whether the agent runs the right tests first is not yet measured.

### Limits

- Two repositories, twenty tasks, one model. The baseline sessions had no
  shell and no tests, which is not how agents normally work.
- No session loaded the repository's own guidance file (`CLAUDE.md`).
  Confirmed on 28 November 2026 from first-call token counts; see the
  [session plan](agent-needs-sessions.md#111-guidance-files-were-never-loaded-in-earlier-sessions-28-november-2026).
  Normal use loads it.
- Phase costs are assigned by round trip. A round trip that both reads and
  edits counts as writing.
- "Already on screen" is matched by file name, which over-counts common
  names and long listings.
- Finding 8 means absolute costs in this page should not be compared
  across series.

## Part B: new unaided sessions

Planned in [agent-needs-sessions.md](agent-needs-sessions.md), across
`bookbuilder`, `munarium`, `askthefiles` and `ServiceWire`, under the $200
ceiling.

**Egret has run** (28 November 2026): 28 tasks, two sessions each, 56
sessions, $11.81. Results and their limits are in
[back-to-rust.md section 5.7](back-to-rust.md#57-egret-results-for-review-28-november-2026),
and they await the user's review. In brief: 34 of 34 coding sessions and
16 of 16 research answers correct, 5 of 6 test-writing sessions; with
tests available verification took 52 percent of a coding session's cost
and discovery 42; 27 of 93 test runs ran everything; 30 percent of files
read were never used; late facts in coding sessions were tests and
documents as often as source files.

**Firefly has run** (28 November 2026): the 20 tasks with tests, one
session each, after the test tool was changed to report a passing run in a
few lines. $3.77. Verification is 37 percent of a coding session on this
measurement (52 in Egret, inflated by verbose test output) and discovery
47. Concise output alone cut the cost of a session by 16 percent. The
agent's test-running behavior was unchanged. 18 of 20 passed. The
hand-supplied-help series has not started.

## Part C: online research

Second pass recorded in [agent-needs-sources.md](agent-needs-sources.md),
with the sources read and five first-pass errors corrected. What it adds
to Part A:

- Others also find that a strong agent usually reaches the right code and
  fails in the change or its verification, and that agents read many times
  more files than they need.
- A structural tool offered to Claude Code was called in 42 percent of
  trials despite an instruction. Adoption limits a separate tool's value.
- Giving the agent a code-to-test map helped; instructing it to test did
  not, and in one study made things worse.
- Time spent before the first edit goes with success, so shortening
  discovery must be checked against correctness every time.
- Identical runs vary about twofold on average, which fits finding 8.
