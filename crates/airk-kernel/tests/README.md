# Trim native lexical reads

`plain_writer.rs` rebuilds a fresh model-free index from the tracked synthetic
Payments writer and workbook. It checks their independent original citations,
lexical tie order, limits, skipped legacy input and a saved writer update.
`node_search_compatibility.rs` checks search after selection revocation.
`current_foundation.rs` already covers an updater process exiting at the
prepared, applying and committed boundaries and checks the surviving reads.

# Unfiltered project search compatibility

`node_search_compatibility.rs` compares complete JSON response bytes from two
Windows builds against the same native publication. It covers an explicit
lexical search, the saved default policy and an omitted result limit. The
probe requires a private, initially empty directory on the test volume.
Set `AIRK_NODE_SEARCH_COMPAT_DIR` to its absolute path.

1. Build the unchanged probe against the pre-change sources with
   `AIRK_NODE_SEARCH_COMPAT_MODE=record-base`. It writes two source files,
   a publication and three reference JSON files using create-new semantics.
2. Run the same probe from the candidate with
   `AIRK_NODE_SEARCH_COMPAT_MODE=verify-candidate` and the same directory.
   It reopens the publication, issues all three requests and compares every
   returned byte with the base. Keep the directory, the two source revisions,
   the probe digest and both run receipts together.

Both steps use `cargo test --locked --offline --timings -p airk-kernel
--no-default-features --test node_search_compatibility -- --ignored --exact
unfiltered_search_matches_base_wire_bytes`. Keep the directory private since
the publication and reference responses can include absolute test paths.
