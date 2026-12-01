# Bearing deferrals and exceptions

On 30 November 2026 the user closed Phase 6C so that the paid study could start: "defer on failed cases and wrap this up". This page lists what was deferred, and why, so Phase 6D can return to each item. The [product roadmap](product-roadmap.md) Phase 6D owns the per-case decision (rebuild, keep default-off with exceptions, or retire). The [capability register](coverage.md) holds each case's current state. The [ledger](ledger.md) holds the dated history.

The review reports named below are private working files under `artifacts/bearing/` in the coordinator's checkout. They are not published.

## How a case reached this list

A Phase 6C migration moved a case onto the shared primitives (live text, typed search, proof-gated wording, charged scans). Each migration got up to three review rounds. A release blocker is a reachable input that makes the hook state something false, or claim absence, protection or equivalence without proof. A refusal is not a blocker unless it stops the case's positive control. After the final round:

- **A case that was already on feat/bearing** keeps its pre-6C code, which shipped default-off with its recorded exceptions. Its migration did not land.
- **A case that had never landed** is left out of this release.

## Cases whose 6C migration did not land

Each keeps its pre-6C code on feat/bearing.

| Case | Last author | Final blocker | Final report | Likely fix |
|---|---|---|---|---|
| N6 | Claude3 | An escaped closing bracket can still produce an Accepted decision citation from literal text. | `target-codex4/reviews/6c-N6-r3.md` | Link recognition from the shared Markdown reader, with escape handling, instead of a local scan. |
| N8 | Claude2 | Implicit Cargo workspace members are omitted, and negated prose can produce a false correction. | `target-codex4/reviews/6c-N8-r3.md` | Refuse when workspace membership is not explicit; take negation from the shared cue. |
| N11 | Copilot | A local `alloc` module is still treated as a standard import root, giving false empty-sequence decoding claims. | `target-codex4/reviews/6c-N11-r3.md` | Treat `std`, `core` and `alloc` as standard only when no local item of that name exists. |
| N12 | Copilot | Global tag masking can erase a directive's negation. | `target-codex4/reviews/6c-N12-copilot-r3.md` | Mask only parsed operands at the exact parser's boundaries. N32's later mask is a starting point. |
| N13 | Copilot | A hidden gap beside an inline version can manufacture a prerequisite. | `target-codex4/reviews/6c-N13-copilot-r3.md` | Use `text::strict_markdown_statements` and refuse on a hidden gap. |
| N16 | Claude | Escaped prose can become an invented command. | `target-codex4/reviews/6c-N16-r4.md` | Take commands only from typed fence or inline-code operands. |
| N18 | Claude | A literal comment opener inside a fence makes the fallback scanner skip a real anchor before a later comment closer. | `target-codex4/reviews/6c-N18-r3.md` | Drop the fallback scanner; take anchors only from the shared reader. |
| N27 | Codex2 | A Setext rejection heading can still admit a rejected child rationale. | `target-codex4/reviews/6c-N27-r3.md` | Read sections from the shared reader's heading structure, Setext included. |
| N31 | Codex3 | A named column with unresolved metadata is dropped and can still produce a false "unmeasured" claim. | `target-codex4/reviews/6c-N31-r3.md` | Refuse the table when any named column is unresolved. |
| N32 | Copilot | The shared `verified::live_view` helper accepts the inner text of balanced HTML blocks as live evidence. Found after N32's final round, in its pending-step and receipt output. | `target-antigravity/reviews/6c-N32-liveview.md` | Build `live_view` on the fixed shared reader (below), then re-review. The remaining "opaque branch named `at`" item is refusal only. |
| N33 | Copilot | The same `verified::live_view` HTML-block bypass. The line and byte envelopes were fixed. | `target-antigravity/reviews/6c-N33-r3.md` | As for N32. |
| N40 | Copilot | A hidden nested SVG element can supply the root label, and an uncharged prepass remains. | `target-codex4/reviews/6c-N40-copilot-r3.md` | Read attributes only from the verified owning tag through `markup_spans`. |
| C7 | Claude3 | Missed writes in control headers; reachable claims from constant-false code; partial Debug arguments treated as distinct observations. | `target-codex2/reviews/6c-C7-r3.md` | Shared code-liveness handling (see the sweep below), then a narrower gate claim. |

## Cases left out of this release

None of these had landed on feat/bearing, so the release contains no code and no switch for them.

| Case | Last author | Final blocker | Final report |
|---|---|---|---|
| N14 | Claude3 | Inherits C7's gate blockers; quoted prompt topics; false prerequisites from examples or questions; inverted contracted negation; unread section protections; false status endpoints. | `target-codex2/reviews/6c-N14-r3.md` |
| N15 | Claude | A `cfg`-disabled later launch can prove a process boundary; a nearer process-module alias bypasses the imported type proof. | `target-codex4/reviews/6c-N15-r3.md` |
| N21 | Claude3 | Unchecked argument suffixes and borrowed format markers; missed inactive Rust items; active competitors discarded under `cfg`. | `target-codex2/reviews/6c-N21-r3.md` |
| N22 | Codex | Dated local records without an offset can be reversed across a clock rollback. The midnight case was fixed. | `target-codex4/reviews/6c-N22-r3.md` |
| N36 | Claude | None. Review-passed (Grok adopt-ok), but it conflicted with the frozen head and was deferred at wrap-up. | `target-grok/reviews/6c-N36.md` |
| N9 | Codex | None. Review-passed (Codex4 adopt-ok), but it conflicted with the frozen head and was deferred at wrap-up. | `target-codex4/reviews/6c-N9-consolidated.md` |
| C1, N28, N2 | Claude2 | None. Review-passed (Grok adopt-ok), but the unit conflicted with the frozen head and was deferred at wrap-up. | `target-grok/reviews/6c-C1.md`, `6c-N28.md`, `6c-N2.md` |
| N41 | Claude | Not decided. The final review was cancelled at wrap-up. The raw-identifier follow-up `14c042c64` is unreviewed. | `target-codex4/reviews/6c-N41-r2.md` (last completed) |

Their branches are kept for 6D:

| Case | Branch |
|---|---|
| N14, N21 | `tylerje/bearing-claude3-6c-c7-n14-n21` (also C7) |
| N15, N41 | `tylerje/bearing-claude-6c2` |
| N41 restacked without N15 | `tylerje/bearing-claude-6c3` |
| N22 | Codex's restack on `89e94a5a2`, ending `110e0a542` |

## Accepted exceptions in landed migrations

These landed with a recorded exception. Each causes refusal only, never a false claim.

| Case | Exception |
|---|---|
| C3 | `.csproj` files are matched as closed XML text, not structurally. |
| N20 | Punctuation or whitespace before a valid modifier can make the request decline. |
| N4, N36 | The shared prompt cue is not used, because it would reject a reviewed verbatim public request. |
| N25 | The 6C migration (proof adoption open, accepted as partial) did not land, because it sat on Copilot's N40 stack. N25's earlier code remains. |

## Flaw-class sweeps

When a review finds a flaw in a shared helper or a repeated pattern, every other caller is swept before the finding closes.

- **HTML-block content in Markdown.** The sweep is `target-antigravity/reviews/html-block-sweep.md`. It found 15 landed release blockers. They are fixed in the release by `d2738cc08`: the content of `<pre>`, `<code>`, `<script>`, `<style>`, `<textarea>`, `<del>`, `<s>`, `<strike>` and `<blockquote>` is inert, `<details>` and `<summary>` stay live, and HTML and SVG modes are unchanged.
- **Code liveness in Rust and C#.** This covers compile-time-inactive code, raw identifiers, shadowing and rebinding, and destructuring. The sweep is `target-antigravity2/code-liveness-sweep.md` and was running at wrap-up. A landed case it shows can make a false claim is switched off in the frozen study profile, and is listed here when the sweep reports.

## Deferred engineering follow-ups

| Item | State | Owner |
|---|---|---|
| Registry saved-reader deadline after the open: `status_scope`, HTTP catalog-state and pending-fence queries, the checkpoint transaction, and `scope_grant::check`'s fixed 2 s wait. The release fix covers only the open. | Closed in the release: Codex's `7b39034d`, reviewed adopt-ok by Antigravity and added to the final landing set. | Codex |
| A second statement reader: `definitions::statement_lines` (N19) duplicates `text::strict_markdown_statements`. The switch was dropped because the shared adapter adds a 4,096-line cutoff. | Deferred consolidation. | Codex3 |
| 156 `airk-store` test failures from legacy current-index fixtures left by the plain-store rewrite (`target-codex4/reviews/store-installer-triage.md`). | Pre-Bearing; not a Bearing regression. | Needs a user decision |
| Three UI tests: generated Admin Help expects installation help, the compact Plus menu omits Agent facts, and Explorer Help needs its bundle built. | Pre-Bearing; fail on the Bearing base too. | Needs an owner |
| The adversarial fixture window-selection failure, seen once under 13 parallel binaries. A diagnostic seam is in the landing set. | Not reproduced in six runs. Most likely the registry busy wait under load. | Watch |
| The cold-start probe: the first prompt on a freshly started service gets no Bearing intent (fail-open). | 6D or 6E decision; the installed journey carries a caveat. | User decision |
| N6's leading-newline cue item. | Dropped with N6's migration. | With N6 |
| An old registry layout (schema 13) makes the service exit 1 before logging, with no message (`first_start::ensure_catalog`). The user chose a reset and index rebuild instead of a migration. The product should at least name the reset path. | Deferred | Needs an owner |

## Switched off in the study profile after the liveness fixes

These cases landed, and their liveness fixes landed too, but a fresh probe still fired after the last fix round. Their switches are off in the frozen study profile.

| Case | Switch | Remaining probe | Report |
|---|---|---|---|
| N5 | `hooks.facts.dataSinks` | A closure-parameter rebind of a carried local (`reader_of` checks shadowing only on receivers). | `target-antigravity2/verify-codex-final-d3c193a15.md` |
| C6 | `hooks.facts.unitBoundaries` | A match-guard rebind (`match other { limits if true => ... }`) bypasses `units.rs:700-709,753`. | `target-antigravity2/verify-codex-final-d3c193a15.md` |
| C5 | `hooks.facts.persistedFormats` | A non-test C# helper file declaring a global class named like the codec (`persisted.rs:418-430` filters helpers out before the duplicate check). | `target-antigravity2/verify-codex2-final-e52bd9444.md` |
| C3 | `hooks.facts.configurationOverrides` | A sibling C# extension method `Run` shadowing the host call (`BINDINGS` omits `Run`). | `target-antigravity2/verify-codex4-final-b250a7084.md` |
| N23 | `hooks.facts.reproSteps` | A C# local class `Assert` shadowing `Xunit.Assert`; also a local `macro_rules!` shadowing a standard macro. | `target-antigravity2/verify-codex4-final-b250a7084.md` |
| N20 | `hooks.facts.profileConditionals` | A `#[macro_use] mod` importing a no-op `panic` macro. | `target-antigravity2/verify-codex3-144dbca40.md` |
| C8 | `hooks.facts.expectationSources` | A qualified `my_noop::assert_eq!` call (`expectations.rs:417`). | `target-antigravity2/verify-codex3-144dbca40.md` |
| C9 | `hooks.facts.contentionSiblings` | A destructured JoinSet witness receiver; a local `macro_rules!` replacing `assert_eq`. | `target-codex4/reviews/liveness-C9.md` |

Shared gap to sweep in 6D: the shared declaration test in `behavior/syntax/liveness.rs:110-129` misses `macro_rules! name`, so a local macro can shadow a standard one.
