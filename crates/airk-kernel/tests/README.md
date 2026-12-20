# Trim native lexical reads

`plain_writer.rs` rebuilds a fresh model-free index from the tracked synthetic
Payments writer and workbook. It checks their independent original citations,
lexical tie order, limits, skipped legacy input and a saved writer update.
`node_search_compatibility.rs` checks search after selection revocation.
`current_foundation.rs` already covers an updater process exiting at the
prepared, applying and committed boundaries and checks the surviving reads.

## Unfiltered project search

`unfiltered_search_matches_lexical_wire_contract` rebuilds a fresh index and
checks the native execution receipt, source hash and line location for
explicit lexical search and default requests. The earlier cross-build
byte-comparison probe exercised the 1.9 index and reply formats.