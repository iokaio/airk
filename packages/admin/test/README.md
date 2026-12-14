# Browser Admin tests

Run `npm test --prefix packages/admin` for the browser and transport-handler suites. The browser tests use the shared isolated Chromium harness. [Browser harness](../../ui/test/README.md)

Run `node --test packages/admin/test/foundation.test.mjs packages/admin/test/foundation.dom.test.mjs` for the shared result and appearance checks. The DOM cases use the browser entry point and a loopback fixture containing the production result renderer with fictional responses. The Index Library journey checks that the same reviewed input reaches Apply, that settled states retain working Overview navigation, and that an uncertain change can read the original receipt. To retain Dark and Light captures of the production pages at both sizes, set `AIRK_FOUNDATION_CAPTURES` to a fresh, checked private directory. The isolated component assertions produce no screenshots.

The `r04Outcomes` retry assertions check both representations. The usual view rounds milliseconds up to whole seconds so the displayed delay never allows an early retry. Details retains the exact native delay and response for copy and export.

For the live bookmark comparison, set `AIRK_TEST_NATIVE_BOOKMARK_BROWSER=1` in the Windows child that runs `paired_browser_bookmark_reads_record_and_reaches_registered_helper` in `airk-cli`'s `admin_plane` tests. Use a current Admin bundle and the reviewed private service fixture. The runner provides a single-use proof and two full request/reply pairs on stdin. Chromium opens the saved bookmark with a fresh profile, follows the CLI proof, reloads the bookmark and compares both authenticated replies. The harness disposes of the profile when the browser exits.

The project shell cases serve the production browser entry point with fictional project data. They check sidebar groups, active routes, picker links, headings, representative controls and bookmark history. The shared shell moves these checks to the Workbench rail and main content. The route, request and content assertions still exercise the browser entry point.

The Overview fixture opens the production browser entry point to exercise service status, index and worker summaries, Usage coverage and exports, and the named Workbench handoffs. Run it with `node --test packages/admin/test/overview.dom.test.mjs`. To save Dark and Light captures at both view sizes, set `AIRK_UI_REVIEW_DIRECTORY` to a fresh, checked private directory. The guided Search, evidence and Review DOM suites also use that directory to save their production components with the shared appearance controls and fictional read replies.

The browser management recovery cases use the production Admin shell and a
disposable loopback fixture. They compare installed client rows and simulate a
dropped Stop reply followed by a replacement service at the same address.

`person.mjs` uses a page as a person does: real pointer and key events at a
human pace, on controls that are visible, enabled and uncovered. `KEY_GAP_MS`
sets the gap between key presses; it paces input and is never a wait. The helper
waits up to 15 seconds for what the page shows. Use it in every test that acts as a user. A
test must not expect a reply by its next line, and a fixed pause does not count
as waiting. `slowReplies.dom.test.mjs` holds back one page read at a time and
checks that the page says what it waits for, stays usable and settles when the
reply comes. Add a case there for each new page read.

The index status cases cover the Indexes page. `indexStatus.test.mjs` checks
what one `indexes.status` reply shows. `indexStatus.dom.test.mjs` runs the
production shell against a loopback fixture with ready, indexing, failed,
service-starting and refused indexes, and checks the rendered fields.

Run `node --test packages/admin/test/agentCatalogConsumers.test.mjs` for the
agent catalog contract and source guard. The test compares the generated rows
with hand-written capability tables for Windows, macOS and Linux. It also
checks production package and crate source for new literal agent rosters.
The reviewed list of existing occurrences can shrink as consumers adopt the
catalog. The test uses local source only and writes no artifacts.
