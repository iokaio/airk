<!-- SPDX-License-Identifier: Apache-2.0 -->
# Bounded command receipts

Proposed A4 amendment for the 0R decision. One completed Cargo invocation
can supply evidence for C1, N2's missing-execution review and N28's
same-session candidate report. The adapter parses the returned result once.
The service keeps the typed receipt briefly and verifies its applicability
before delivery. The user owns the contract decision. 0E pins the first
live event and fixture after review, and 1A implements the approved interface.
[Roadmap](product-roadmap.md#phase-0--freeze-what-counts-as-improvement) · [Coverage](coverage.md#runs-and-verification) · [Coding playbook](coding-playbook.md)

## Event and compatibility

Add an optional top-level `command_result` to `HookEvent`. It has its own
schema, `airk.agent.command-result/1`, within `airk.agent.hook/1`. It is
eligible only for `post_tool_use` with `tool = other` when a supported host
attributes a terminal result to one process invocation. A reported
cancellation or interruption is a terminal result with limited evidence.
Neither a Process Start event nor incidental command text establishes a
result. The read/search `observations` field retains its path and line
fingerprint contract.
[A4 and A5](../../../../crates/airk-core/src/agent_assist/CONTRACT.md#decision-a4-the-neutral-hook-event-and-reply-airkagenthook1) · [Hook types](../../../../crates/airk-core/src/agent_assist/hook.rs)

| Field | Meaning and proposed hard limit |
| --- | --- |
| `runner`, `format`, `versions` | Closed runner and format tags. The first runner is Cargo with a libtest text or Nextest JSON dialect. Cargo, Rust and harness versions used to select a dialect are at most 48 ASCII bytes each. An unqualified runner or dialect uses the explicit `unknown` tag. |
| `invocation_id`, `execution_dir` | A 64-character lowercase hexadecimal SHA-256 of a domain-separated, host-attributed execution ID, stable across duplicate delivery and distinct for a repeated run. Host IDs are never persisted. The effective command directory is the A4 `cwd` when the host attests it, or an explicit normalized path relative to that `cwd`, at most 512 UTF-8 bytes. The service resolves it under its authorized working root. |
| `selection` | Typed Cargo action, package/target selectors, target triple, profile, feature selection and effective filter and ignore mode. Limit package/target selectors and features to 16 each, names to 128 bytes, and the effective filter to 256 bytes. An exact test records its fully qualified name. A broader supported selector carries its mode and a 64-hex identity over its normalized terms. A selector that cannot be normalized carries `unknown`. Raw argv and environment values are excluded. |
| `termination` | Host-observed exit code (`i32`) or explicit signal, cancellation, timeout or unknown exit. Separate completion state distinguishes a finished test run, build failure, build or discovery only, interruption and unknown completion. Exit and completion are independently attributable. |
| `capture` | Complete, missing or truncated according to the host, with separate parser overflow flags for string, row, count and byte bounds. Unknown completeness cannot support a zero or absence claim. |
| `targets` | At most 16 distinct package/target/executable rows, with normalized target identifiers of at most 256 bytes. Record whether the roster and each row are complete, partial or unknown. Rows carry `selected`, `executed` and `ignored` as optional checked `u32` counts and at most 32 named terminal outcomes in total. Test names are at most 256 bytes. |
| `execution_witness` | Optional host-correlated start/completion times, build evidence and executable binding. Time is `u64` milliseconds on a verified same-host clock for interval comparisons, with wall-clock completion time only for display when available. A binary identity is a typed seal over the executable identity and a 64-hex SHA-256, at most one per relevant target. The service attaches its own worktree witness after validation. |

The adapter keeps A4's 1 MiB input ceiling. The parser admits at most
64 KiB of combined command output, 4 KiB per record and 1,024 records.
The serialized `command_result` is capped at 16 KiB and the enclosing I1
request still fits its 64 KiB method frame. Every object and tagged enum
uses strict decoding. Reject unknown or duplicate fields, invalid
types or tags, control characters in identifiers, ambiguous paths, and
out-of-range or inconsistent counts. The adapter omits an extension it
cannot encode safely. Truncation and overflow that fit the typed envelope
remain explicit and cannot turn unknowns into zeroes. A structurally
malformed request follows A4 fail-open behavior. A well-formed extension
that fails scope or evidence checks produces no receipt fact, and the
service still processes the ordinary event.
[I1 frame and peer checks](../../../../crates/airk-ipc/CONTRACT.md) · [Control contracts](../../../../crates/airk-core/src/service.rs)

Propose a separate I1 contract entry for a stateless
`AgentHookCapabilities` read. The new reply
names `command_result/1` and the serving instance. It leaves `Health` and
ordinary hook replies unchanged. Only an eligible new adapter probes, within
50 ms and the original hook deadline. It sends the extended event through
the same owner-checked endpoint with `expected_instance`. Missing support,
an unknown-method disconnect, timeout or unrecognized reply to the probe
leads to one ordinary `AgentHook` call with no extension. A typed
pre-admission `service_instance_changed` refusal permits one ordinary call
within the original budget. An uncertain send is never replayed. The adapter
continues to exit 0 with the ordinary client output or silence. An older
adapter sends the previous event shape and the newer service handles it as
before. Test both pairings and the restart race.
[Adapter request path](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/hook.rs) · [Fenced control client](../../../../crates/airkctl/src/service.rs)

Claude Code and Codex use the snake-case normalizer. Copilot accepts that
form or camelCase with the event named on the command line. Today shell
commands fall under `Other`. Merely reaching any of those branches does
not qualify its result. A client-specific extractor must identify the
actual invocation, result channels, completion and capture limits. 0E
proves one such surface on one version and platform. Other adapters and
event shapes retain their ordinary behavior until separately qualified.
[Client amendment](../../../../crates/airk-core/src/agent_assist/CONTRACT.md#a4-and-a7-amended-28-november-2026-codex-and-github-copilot-phase-6) · [Current observation extractor](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/hook/observations.rs)

## Shared parser and replay fixtures

Proposed owner `airk-core/src/agent_assist/receipt.rs`. Its single pure Rust
entry accepts `CommandResultInput`, a bounded view of the actual argument
tokens, host execution ID, effective directory, exit/completion metadata,
capture completeness and stdout/stderr channels. The adapter extracts
those fields from the qualified host envelope. It invokes the shared
parser once, before IPC, and sends only a `CommandResultObservation` or
an explicit unknown with a closed reason. The parser never executes a
command or opens a file. The service validates the typed observation and
constructs a `TestRunReceipt` with authorization, applicability and
candidate evidence. `CandidateEvidence` distinguishes `InvocationOnly`,
`CompletionWorktree` and `SealedExecutable`. A sealed executable can
carry the completion-worktree binding as well. Only the host result
supplies input to the parser, and the service consumes typed output.
[Architecture and owners](../../../architecture/airk-architecture.md#component-contract-map) · [Hook adapter](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/hook.rs)

| Dialect | Admissible attribution |
| --- | --- |
| Cargo with libtest text | A pinned direct `cargo test` invocation with attributable run boundaries, target labels and terminal libtest summaries in the expected order. Parse named outcomes only under their own executable. Reject ambiguous interleaving, custom harnesses and unframed output that can be mistaken for a summary. |
| Cargo with Nextest | A pinned `cargo nextest run` using the experimental `libtest-json-plus` dialect and explicit format version. Admit only records that the pinned stream links unambiguously to a binary, suite and terminal outcome. 0E must verify which fields and target rosters the observed version actually supplies. |
| Other runner or format | `Unknown(unsupported_runner_or_format)`. A shell success marker, log pasted into a prompt, or execution of a binary with an unverified recipe supplies no Cargo receipt. |

The dialect maps `selected` to the runner's selected cases after filtering,
with selected cases reported ignored tracked separately. `executed` is
the number of distinct tests with terminal pass or fail outcomes. Filtered,
ignored, discovered-only and canceled cases do not count as executed.
A terminal failure counts as execution and rules out a pass for that outcome.
Incomplete or conflicting counts remain unknown. A compile failure or
early stop leaves any unobserved target unknown. An invocation-wide zero
or named absence requires a complete applicable executable roster and
complete reconciled target summaries. A positive aggregate does not
identify a named test. Match a named execution on its exact qualified
identity and target, not a substring. No claim uses arbitrary mixed output
as a substitute for runner records.
[Cargo test](https://doc.rust-lang.org/cargo/commands/cargo-test.html) · [Nextest libtest JSON](https://www.nexte.st/docs/machine-readable/libtest-json/)

Parser fixtures use bounded captured input and independently expected
typed output, including target coverage, counts and unknown reasons. A
new optional `receipt_fixture` reference on a named completed
`post_tool_use` step identifies a bounded capture and its metadata.
Parser-to-service replay feeds that capture to the same Rust parser and
puts its typed output on the real `AgentHook` request. Direct typed
fixtures can exercise service refusal or expiry. The replay uses an
isolated fixture tree, with an injected clock and file observer for
controlled freshness cases. One fixed session and invocation bind the
completed step to a follow-up prompt. For R4 the later event uses a
distinct actor ID or session within the same case, so the real cache
lookup proves isolation. Sealed expectations
stay in the evaluator's external file.
[0G case format](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-cli/tests/bearing/README.md) · [Phase 1 fixtures](product-roadmap.md#phase-1--one-receipt-three-decisions)

R1 requires complete zero evidence for the scoped selector. R2 keeps the
later executable that actually ran T. R3 changes a relevant file before
the follow-up and retains only the historical invocation claim. R4
refuses the cross-actor receipt. R5 proves execution of the similar
name and leaves T unverified. The same fixture set covers ignored,
truncated, interrupted and repeated cases. 0E freezes the complete
member and target identities, expected decisions and delivery windows
against the real event and records the ordinary baseline before implementation.

## 0E surface pin

The qualification target is Windows Claude Code 2.1.330, a foreground `Bash`
call and its `PostToolUse` event for direct `cargo test`. The official hook
reference describes the general event and Bash result shape. The exact raw
Windows 2.1.330 payload remains unverified without a version-matched capture.

| Item | Evidence at the pin |
| --- | --- |
| Event and correlation | The reference documents `hook_event_name`, `tool_name`, `tool_input`, `tool_response`, `tool_use_id`, and common `session_id` and `cwd`. Bash's documented input is a `tool_input.command` string. `tool_use_id` identifies the tool call. The parser needs attribution to one actual process invocation. |
| Successful Bash result | The documented structured Bash result has strings `tool_response.stdout` and `tool_response.stderr`, plus booleans `tool_response.interrupted` and `tool_response.isImage`. Their exact presence and whether the two strings carry separate, complete process streams in the pinned build are unverified. |
| Exit and failure | A numeric Bash process exit-code field is unverified. The reference documents a separate `PostToolUseFailure` event with top-level `error` text and `is_interrupt`. Its illustrative exit code is text. Neither a tool success event nor the exit status of the hook command establishes Cargo's process exit. `PostToolUseFailure` is outside this first surface. |
| Capture limits | The tools reference documents bounded Bash output read-back and excerpts or saved-output previews. Whether the pinned hook receives the same shortened output and which fields reliably indicate truncation are unverified. Short text or an absent flag cannot establish completeness. |
| Directory and arguments | The adapter can observe the reported command string, session directory and tool-call ID. The reference does not establish child `argv`, shell expansion, resolved executable, or the child's effective directory. A `cd`, wrapper, alias, pipeline or background command cannot qualify from this envelope alone. |

The current Claude Code normalizer maps `Bash` to `Other`, takes `cwd`
from the envelope and leaves command output out of read/search observations.
An eligible live capture must separately establish a direct invocation
and its effective scope, process termination, complete capture and target
roster. Until then the parser fixtures establish grammar and limits only.
[Hook input](https://code.claude.com/docs/en/hooks#posttooluse-input) · [Bash result shape](https://code.claude.com/docs/en/hooks#posttooluse-decision-control) · [Failure input](https://code.claude.com/docs/en/hooks#posttoolusefailure-input) · [Bash output limits](https://code.claude.com/docs/en/tools-reference#output-limits) · [AIRK normalizer](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/hook.rs) · [Observation extractor](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/hook/observations.rs)

Fixtures pin Cargo 1.98.0 (`797e8a9bc`) and libtest's uncolored `pretty`
format from rustc 1.98.0 (`88d9e12ae`), matching the repository toolchain.
The synthetic captures keep Cargo's executable announcements separate from
libtest's per-case and summary lines. Nextest's recognized `libtest-json-plus`
tag remains unsupported until its own 0E qualification.
[Repository pin](../../../../rust-toolchain.toml) · [Cargo test](https://doc.rust-lang.org/cargo/commands/cargo-test.html) · [Libtest output](https://doc.rust-lang.org/rustc/tests/index.html)

## Completion worktree witness

Compute the candidate digest in the service while accepting a completed
event. Resolve the A6 authorized source root and the actual working
copy, including the worktree and its physical identity. Require an
unambiguous package/target plan, witnessed Cargo build and test for
that plan, and evidence tying each relevant executable actually
launched to the build. A generic Cargo completion line cannot provide
this binding. The host's build/run interval must be attributable to the
same invocation.
Candidate binding also requires trusted coverage of the relevant inputs
from build start through the completion snapshot, including the delay
before the hook arrives. A start inventory plus continuous complete
change observation qualifies if it covers newly created files, reports
gaps and detects changes later reverted. A post-tool-only client with no
equivalent witness has invocation-level evidence only.
[Scope resolution](../../../../crates/airk-core/src/agent_assist/CONTRACT.md#decision-a6-from-a-working-folder-to-an-index) · [A15 freshness](../../../../crates/airk-core/src/agent_assist/CONTRACT.md#decision-a15-no-change-history-freshness-from-the-file-itself)

The first plan covers a resolved Cargo workspace and its participating
members and in-root path dependencies. The input inventory includes:

- Workspace, member and dependency `Cargo.toml` files, the effective
  `Cargo.lock`, relevant `rust-toolchain` files, and effective in-root
  `.cargo/config` or `.cargo/config.toml` files.
- All regular files in the admitted package source and test trees,
  including relevant fixtures and included assets, plus each build script
  and its verified input files. Include tracked, dirty, ignored or
  untracked files whenever they can affect the plan. Enumerate live
  directory entries to detect additions, deletions and renames rather
  than relying on the Git index or a cached file list.
- The effective Cargo and Rust toolchain identities, target triple,
  package, executable kind and name, profile, features, relevant build
  flags, and identities of independently verified external toolchain or
  dependency inputs. A lockfile binds dependency resolution. Eligibility
  still requires attributable external inputs actually used by the build.

Use one closed plan for the whole relevant target closure. Refuse candidate
binding on an escaped or linked path, ambiguous resolution, unverifiable
configuration, environment, generated file or build-script input, input
changes during execution, or an observation gap. Generated or cached
outputs need a verified binding to the witnessed inputs. Omit ordinary
output directories and Git metadata from the source inventory. If such a
directory can supply a build input, that input needs explicit scope and
identity. An incomplete inventory cannot produce a candidate digest.

Reuse A15's per-file checks and cache only an authorized source's SHA-256
and verified stat. Reuse the hash when physical identity, size and
nanosecond modification time match and the cached stamp was verified more
than two seconds after its recorded modification time. Otherwise
hash bounded live bytes with before/after identity and stat checks.
Recent or changed metadata forces a live hash. An unreadable, unstable,
oversized or unexpectedly
absent required file prevents a digest. Unchanged subtree results can be
reused only with a trustworthy no-change observation for the descendants
and membership. A directory timestamp by itself cannot prove either.
Start with a ceiling of 256 files, 4,096 visited entries, 4 MiB per file,
16 MiB of live bytes and 250 ms per snapshot within the original hook
budget. Apply the same limits to the later recheck.
[Live verification owner](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-kernel/src/agent_assist/live.rs)

Domain-separate the new SHA-256 as `airk.cargo.completion-worktree/1`.
Hash the typed effective build selection first, then the entry count and
relative paths in ascending canonical UTF-8 bytes. Encode the selection
in declared field order with length-prefixed UTF-8 values and sorted
set-valued fields. Encode counts and lengths as unsigned 32-bit
big-endian numbers. Relative paths use forward slashes, preserve spelling
and reject aliases or case collisions. Follow each length-prefixed path
with its entry kind and 32-byte content hash. An expected optional file
that is absent has an explicit absent kind and no hash. The entry list
changes on additions, removals and renames.
Bind the digest to the authorized root, working-copy identity, target
plan, invocation ID and completion observation in the witness. Completion
time and invocation belong to that binding, so the same source digest
can be recomputed at a later prompt.

Recheck the same plan, authorization and live scope before delivery.
A matching digest and intact change coverage support the statement
that the currently observed worktree matches the observed completion
worktree. They do not prove that an arbitrary prebuilt binary came
from it. A sealed executable identity tied to the observed test can
support a claim about that executable. A stale or unverifiable witness
leaves reporting at historical invocation scope, and an artifact-specific
or release-wide claim remains unknown without its independent receipts.

## Receipt lifetime and delivery

Keep only typed receipts and comparison keys in the service's working
memory. Key entries by A5's client, session and sub-agent actor identity,
authorized root and invocation ID. Ambiguous actor attribution supplies
no receipt. Start with 16 receipts per actor, 256 globally and a
30-minute hard age measured from the earlier of admission and verified
completion on the same clock. Evict the oldest by admission time.
Duplicate delivery neither grows the cache nor refreshes the age.
Conflicting observations for one invocation make it unusable. Clear on
session end, an explicit A5 clear, logical session reset, service restart
or loss of scope authority. A prompt resets intent clues, so purpose is
classified again on the follow-up. Receipts survive that prompt reset
within their original actor only. Parents and siblings have no access
through inheritance.
[A5 session lifetime](../../../../crates/airk-core/src/agent_assist/CONTRACT.md#decision-a5-the-session-record-and-its-state-file-airkagentsessions1)

Delivery requires an explicit relevant task and an unambiguous run
reference. Key a supplied proposition by invocation, tested candidate,
target, claim and relationship. Distinguish a new aggregate derived from
several executables from a new implication of an exposed count. Suppress
an implication already exposed. Track host-visible result exposure,
delivered additions and later actor action independently. This receipt
cannot establish N2 assertion strength or N28 release readiness. Use the
existing A14 deadline and byte budgets and retain the settings stamp.
[Novelty and delivery](product-roadmap.md#phase-1--one-receipt-three-decisions) · [A14 settings](../../../../crates/airk-core/src/agent_assist/CONTRACT.md#decision-a14-agent-settings-airkagentsettings1)

## Contract boundaries

Keep `agent-sessions.json`, its schema and the existing saved fact
identifiers unchanged. Receipt deduplication keys stay in memory. The
completion worktree witness introduces its own digest and does not alter
the settings digest, source or publication hashes, or existing wire-digest
inputs. No receipt object, process stream, command line or environment is
persisted or added to the trace. A14's configured full trace can still
record rendered hook additions. A durable receipt ID, a settings catalog
key that changes the A14 digest, or changes to saved records require a
separate decision.

## Decisions recorded

On 29 November 2026 the user accepted all four recommendations below, saying "Do what you would recommend". 0E and 1A proceed on these terms:

- **Compatibility:** the additive A4 field and the I1 capability read are approved, both with the instance fence.
- **First live surface:** Windows Claude Code's completed shell event with direct `cargo test` and libtest text. Nextest follows as a separate qualification.
- **Candidate proof:** invocation-only evidence may support scoped execution facts for C1 and N2. N28's named-candidate grade stays open until a completion-worktree witness or a sealed executable is demonstrated.
- **Bounds and trace:** the proposed hard limits and A14's opt-in full trace are adopted for 0E.

## Decisions for the user (as proposed)

1. **Compatibility.** Approve the additive A4 field and the isolated I1
   capability read? Recommend both with the instance fence. This preserves
   strict decoding and ordinary hook behavior across a mixed pair.
2. **First live surface.** Which client and Cargo dialect should 0E
   qualify? Recommend Windows Claude Code's completed shell event and
   direct `cargo test` with libtest first, conditional on verified exit,
   target roster and capture. Keep Nextest's pinned JSON dialect in the
   parser contract and qualify its live surface separately.
3. **Candidate proof.** Should invocation-only evidence be eligible when
   the host cannot prove the complete build interval? Recommend allowing
   scoped execution facts for C1 and N2 with no candidate claim. Keep
   N28's named-candidate grade open until the completion worktree witness
   or a relevant sealed executable is demonstrable.
4. **Bounds and trace.** Adopt the proposed hard limits and retain A14's
   opt-in full trace for rendered additions? Recommend both for 0E.
   Measure how often limits force unknown before widening them. Review
   any further trace redaction or durable receipt independently.
