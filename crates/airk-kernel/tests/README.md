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

## Automatic source-check measurement

`current_fts file_check_measurement::native_automatic_file_read_measurement`
is a Windows-only ignored test. Run it alone with `airk-core/stage-timing`.
Use a dedicated NTFS fixture directory containing `h5-owned` with
`private H5 fixture\n` and an empty `source` child. Set `AIRK_H5_FIXTURE` to
the absolute fixture directory and use private process homes. The test
rewrites its four named source inputs and creates a disposable state
directory per run. Use the same fixture directory for each revision.

Run the candidate with `airk-kernel/test-support` so a deterministic clock
brackets the scheduled full read without replacing native file identities or
timestamps. For the instrumented `6ffd012b1` baseline, copy this maintained
test module into the matching generated source tree, register it in the
existing `current_fts` target, leave `test-support` disabled and set
`AIRK_H5_BASELINE=6ffd012b1`. The baseline does not schedule daily or startup
reads. Every scan reports content and control counters, stage totals, process
CPU and elapsed time. The separate OS trace uses a process-scoped collector.

## Native watcher freshness

The Windows `current_runtime` cases use `airk-kernel/test-support`, disposable
source folders and a real fixed-volume directory watcher. They check freshness
before another worker sample and witness loss of the native event buffer,
followed by a new reconciliation.

## Fixed NTFS notification ordering

`trim_ntfs_posts_a_buffered_directory_completion_before_the_second_mark`
uses the Windows adapter's real directory handle, read request and
completion port in the adapter's test-only module. Run with a private
temporary root on fixed NTFS. The test posts and observes both marks and
verifies where the notification for the buffered directory creation queues.
