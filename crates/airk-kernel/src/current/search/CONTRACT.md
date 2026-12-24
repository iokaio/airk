# Current search

Kernel owns search in `current/search.rs`. Store owns the pinned lexical reader.

## Project search within a root or file

Under Workbench decision 61, `exact_path` selects one published indexed path.
`source_root_id` selects the catalog identity of one source in the selected
index. A request may supply both. The kernel resolves the source map under
the same reader as the search and intersects the node with the live read
scope and source policy before matching, ranking and result limits. Definition
pointers use the same predicate. A foreign path, unknown root, mismatched
pair or missing indexed file returns the native scoped read refusal. Omitted
selectors retain the original request, ranking, budgets and response bytes.
A present selector must be a string. An empty or whitespace-only path, a
malformed root ID, or a null selector returns `invalid_input` before the
service submits a query.

Ranked lexical ties use indexed path, source chunk order and stable evidence
identity before the candidate limit. The Kernel rechecks the pinned reader
before sending evidence and definition pointers together.

## Deferred nomination from an exact lexical miss

An ordinary external Search can nominate a small exact-file lexical miss
when its existing read context permits the cooperative check. The inquiry
uses the same selected publication. It requires explicit lexical mode,
default filters, an empty complete reply and a bounded singleton file
match for the literal path prefix. The check rejects ambiguous paths and
confirms that one bounded FTS row identity is absent. The caller keeps its
ordinary reply. Only fixed-size publication, policy and artifact
identities reach the in-memory queue. Enqueuing a fault wakes the existing
worker immediately to arm the nomination on its registry connection.
The query performs no registry write. The Verify owner independently authenticates the retained text and controls before
publishing. This path does not replay or extend the original read.

## One verified same-request replay

A standalone singleton Windows M3 Window Search can retain original
admission timing through the in-process worker. If an exact-file lexical
miss has a recent matching observed repair and ordinary cited-lookup
duration, the MCP handler can wait for the existing Verify owner under
the remaining original allowance. It keeps the ordinary reply, cancels
the wait with the read, and holds one replay credit. The repair owner
publishes and verifies the exact expected row before reporting a
completion. The original query and filters run through canonical Search
once on the named successor. A replay counts only if it includes the
verified citation. An unavailable, unqualified or expired attempt
leaves the ordinary reply available and the queued Verify path intact.

## Permanent denies and the scoped path roster (22 November 2026)

Before this fix, `filtered_paths` built a bounded path roster whenever the
read restricted paths. That included every read under a permanent
source-policy deny. The roster holds at most `MAX_SCOPED_PATHS` (4,096)
paths in alphabetical order. Every search of an index with any such deny was
therefore limited to its first 4,096 paths, and this was reported only as
`truncated`. Now only a selected scope that omits sources of the publication
(`selected_scope_restricts_paths`) or an explicit filter builds a roster.

A deny is still enforced by its removal publication, because reads are
admitted only once the deny is applied, and by the per-pointer and
per-artifact path checks of every branch. The search is query-time only and
needs no reindex. The regression test
`permanent_deny_searches_the_whole_retained_corpus_not_a_first_path_page`
(`tests/source_policy.rs`) indexes more than 4,096 paths before the target.
It requires lexical search to find a retained late path
after a deny and never return the denied file.

## Lexical execution

Omitting the mode and explicitly selecting lexical use the same conjunctive
query and stable index order. The search execution receipt uses version 2 and
reports `requested_mode` and `served_mode`. Discovery readiness and truncation
continue to describe source coverage and the limits applied to the response.
The request parser refuses other modes and the retired `semantic` flag before
it runs a query.
