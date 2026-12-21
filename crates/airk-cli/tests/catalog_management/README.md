# Catalog management in the editor and the command line

These cases belong to the `admin_plane` test target. Each one creates private source, data, control and installation folders and starts its own service. They compare the private Admin session of the editor with the operator CLI and the native reply. The browser has its own test: `browser_journey.rs` drives the pages against a real private service.

- `catalog_pages_and_project_settings_match_across_transports` registers a ready index and a second index, pages the catalog one item at a time and compares the five settings views. It creates a group, checks the reviewed setup and its receipt, adds and removes a source, and confirms that the first catalog revision is then stale.
- `authenticated_admin_reads_new_index_status_without_reopening_the_session` adds an index while an Admin session is open.
- `a_review_of_an_older_catalog_says_that_the_catalog_changed` compares `fixtures/split/i3/stale_review_answers.json` with a running service.
- `projected_catalog_receipt_settles_only_its_original_review` checks the receipt helper that the other cases use.

`actions.rs` holds the reviewed changes. `snapshot.rs` compares two reads of the same instant: health, worker, progress and free space change by themselves, so such a read is taken once and projected through the other transport.

Run them with the feature `airk-cli/test-i4-fixture`, for example:

```powershell
cargo nextest run -p airk-cli --no-default-features --features airk-cli/test-i4-fixture --test admin_plane --locked -E 'test(catalog_management::)'
```

`TEMP`, `TMP`, `CARGO_HOME` and `CARGO_TARGET_DIR` name private folders of the checkout, as [the combined read tests](../combined_reads/README.md) describe.
