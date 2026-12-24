# Search execution and helper availability

AIRK 1.10 searches indexed text and extracted facts with deterministic ranking. Use `terms`, `phrase` or `exact` matching, plus category and file filters. Check coverage and freshness along with the hit list. `--strict` in the CLI requires the read's coverage, freshness and verification checks to pass. [Search command](../../cli-reference.md#airk-search)

## Earlier lexical fallback and helper availability

**AIRK 1.8.8 and 1.9.** This section describes the earlier vector and hybrid search, not the 1.10 search procedure above.

The rest of this page documents the earlier vector and hybrid search implementations.

The 1.8.8 P6c working implementation distinguishes the search that ran from
indexed readiness and live-source verification. Qualification is recorded in the
[implementation ledger](../../research/implementation-v190.md).

Search replies retain an `execution` observation with `version: 1`, the original
`requested_mode`, actual `served_mode`, `incomplete` and an optional
`incomplete_reason`. Reasons include `helper_unavailable`,
`semantic_coverage_incomplete` and `semantic_upgrade_pending`. An empty result can
still be incomplete. Byte/count truncation, indexed semantic/discovery readiness
and source-verification receipts remain separate observations.

Default searches can retain their already-collected lexical results after a
typed embedding-helper availability failure when the saved PartialHybrid or
LexicalWhilePending policy permits it. RequireComplete and explicit vector or
hybrid requests fail strictly for that outage. An index with vectors from a previous engine returns `vector_engine_reindex_required`. Open Management and reindex it to resume searching.
Saved semantic opt-out preserves the original Default request and does not imply
an outage. Invalid protocol, permissions and model errors do not become lexical
successes merely because they happened during embedding.

Strict helper failures retain one bounded native receipt with
`error.code: helper_unavailable`, `retryable: false` and
`action: retry_later_without_replay`, plus the requested mode and known selected
publication/readiness. This receipt does not authorize automatic replay. Search
projection adds no health probe, model load, helper start or source scan.

CLI commands/tool calls/shell, MCP and Workbench retain these observations.
Terse MCP still compacts ordinary search replies. Workbench details and full
exports preserve the native metadata; explicitly selected exports disclose their
subset. Plans report semantic incompleteness independently of clipping, including
evidence-only output that intentionally omits raw step results.

[Source verification](../../archives/product/interfaces/source-verification.md) defaults to Report and supports
explicit Off and Require. A verified citation establishes the bounded source
check recorded in its receipt; it does not establish complete semantic retrieval.
Require can refuse stale evidence even when lexical fallback itself is allowed.
