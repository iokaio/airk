# Workbench retained export contract

`airk.workbench.export-request/1` takes a kind (`evidence`, `records` or
`catalog`), format (`json` or `markdown`), selection and ordered retained
pages. Each page carries the exact request and original native response.
A response may be an admitted native tool envelope, the scoped browser
result, or a retained native refusal. The caller captures the page through
its existing read authority. Export grants no access and performs no read,
retry, continuation, record mutation or process launch.

The shared Rust projector produces an `airk.workbench.export-document/1`
document. The browser calls it through authenticated local Admin
`workbench.result.export`. VS Code uses the verified one-shot client.
The terminal uses `workbench result export retained` with the request on
stdin. All three receive the same UTF-8 document for the same ordered
capture and selection. Markdown includes the same complete JSON document
in a fence long enough to contain the retained text.

A complete export preserves each original native response as a JSON value,
including compact native dictionaries and delivery observations. Row
discovery is an additional display view. For combined evidence the projector
materializes the known native representation and binds the row to its
qualified origin, exact publication and original result pointer. It never
substitutes the materialized data for the original delivered response.

A subset explicitly names its filter and optional row IDs. Row IDs use a
one-based page number followed by an original native pointer. Apply the
case-insensitive filter to loaded labels, paths and IDs, then keep the
requested loaded rows in native order. Null `rows` means all filter matches.
An empty list selects none. A foreign or duplicate row ID refuses. Count
filter omissions and selection omissions separately. Preserve admitted
scope, original request bounds, member outcomes, cursors and typed refusals.
Omit unselected row bodies and display that the original native payload
was omitted. A subset carries no fresh verification claim. Full saved-source
verification receipts are available in the complete original response.

Review exports use the evidence kind. A review row is a changed-file entry
with its original native read requests and results. The complete capture
retains the submitted paths or diff, the supplied Git and dirty-buffer
observations, the effective test-path pattern, candidate labels, refusals and
the next page offset. Selected exports retain the same observations for the
selected changed files and disclose omitted rows.

Catalog exports normalize the I3 `CallResult` wrapper to the native page
payload before rendering. They validate the original scope, namespace,
revision and cursor chain and require the first request's `after` to be null.
`complete` describes the accepted catalog page chain, including on a
filtered subset. A null last accepted cursor makes it true. A failed load
keeps the accepted page and its original continuation.

The request and response limits are 8 MiB and 12 MiB respectively. At most
128 pages and 4,096 loaded rows are accepted. The route-specific limit does
not modify admission for reads or mutations. Browser requests use the
existing same-user, Host, Origin and credential gates. Editor saves and
clipboard writes remain explicit UI actions.

[Native read contract](combined_reads/CONTRACT.md) · [Workbench CLI](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airkctl/src/cli/workbench/README.md)
