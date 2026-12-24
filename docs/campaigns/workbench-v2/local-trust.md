# Local browser trust

**Updated under decision 25.** AIRK admits browser Admin and Workbench requests with a user-private credential, exact loopback Host and Origin checks, and proof of the same OS account. Project bookmarks carry only the project and screen path. A browser profile opens them while its cookie is valid. The user starts the separate Workbench helper when they want agent chat. The resident service relays traffic and the helper owns its agent tree. [Workbench decisions](decisions.md)

## HTTP admission

The published browser origin is `http://127.0.0.1:<port>`, using the retained installation endpoint. Also accept `localhost` on that listener when the connection and its peer can be proved. A request on either name must use its own origin. A request to `localhost` with a `127.0.0.1` Origin, or the reverse, is foreign. Check the underlying connection is loopback and require one Host matching `127.0.0.1:<port>` or `localhost:<port>` for the actual listener port. At HTTP port 80 only, allow the same names without a port and compare Origin to the default-port serialization without `:80`. Refuse other aliases, suffixes, trailing dots, wrong ports, duplicate or comma-joined Host values, absolute-form targets, and forwarded header substitutions. The listener stays loopback. Port exposure or forwarding by the user grants no waiver of these checks.

| Route | Method and Origin | Native peer |
| --- | --- | --- |
| `/admin` and `/admin/` | GET redirects to the project picker. Origin may be absent. If present, require one exact service origin. | Same OS account |
| Project-screen shell and `/admin/assets/<name>` | GET, with the same Origin rule. Shell and assets contain only the application. They neither read project data into the HTML nor apply an operation. | Same OS account. The Workbench shell also requires a retained process observation. |
| `/admin/api/v1/call/<operation>` and `/admin/api/v1/events` | POST with one exact service Origin, JSON and `X-AIRK-Request: 1`. These paths name the explicit service space. Events keep the closed management request body. | Same OS account |
| `/admin/api/v1/spaces/<space>/call/<operation>` and `/admin/api/v1/spaces/<space>/events` | POST with one exact service Origin, JSON and `X-AIRK-Request: 1`. This also applies to opens and reconnects of the NDJSON event stream. Only the project-scoped events path accepts Workbench subscriptions. | Same OS account. Workbench operations and subscriptions also require a retained process observation. |
| `/admin/api/v1/session/logout` | POST with the same exact Origin, JSON content-type and `X-AIRK-Request: 1`. Requires a valid browser cookie and an empty request with no parameters. | Same OS account |
| Removed and unknown Admin paths | 404 after Host validation. Surviving routes use the existing method and request bounds. Upgrades and OPTIONS are refused. | No operation dispatch |

Origin-less GET is required for address-bar navigation, bookmarks and ordinary asset loading. A present `null`, foreign, duplicated or comma-joined Origin always fails. An API POST with an absent Origin fails even from a terminal. A non-browser client using HTTP may supply that exact Origin and still has to pass the native peer check. Native I1/I2 clients use their existing authenticated local transport. When `Sec-Fetch-Site` is present, require one `same-origin` value on Admin API POSTs. Admin GETs and MCP accept one `same-origin` or `none` value. Neither HTTP plane sends CORS headers. Keep the existing browser isolation, framing and content policies.

Use `admin_host_refused`, `admin_origin_refused` and `admin_peer_refused` for the respective admission failures. Treat missing, ambiguous, inaccessible or foreign-account peer observations as refusal. For Workbench, repeat the native peer observation before consulting the helper registry or any private provider. Windows uses a process handle, Linux repeats the concrete `/proc` socket inode and UID, and macOS repeats the libproc socket descriptor observation. Refuse when a retained observation is unavailable. The normal same-account check can still serve ordinary Admin routes on a platform with a qualified Admin observer. An event subscription is read-only and its reconnect runs admission again. [I3 contract](../../../crates/airk-endpoint/src/admin_contract/CONTRACT.md#local-trust-under-decision-20)

## Opening a browser profile

The service creates a 256-bit secret in `<control>/http-1/access-token.json`.
The file persists across restarts. The owner-private record binds the secret to
the installation, OS user and catalog namespace. `airk rotate` atomically
replaces it and invalidates existing cookies and outstanding entry proofs.

`airk open` or the VS Code **Open in browser** action asks the service for a
one-use launch proof over Bearer-authenticated loopback HTTP. The opener checks
the listener's account before sending the Bearer header. The service keeps the
requested path with the proof's SHA-256 digest for 60 seconds. The default browser visits
`/admin/enter?l=<proof>`, receives an HTTP-only, Strict SameSite cookie for
`/admin`, and follows a 303 to the clean bookmark. The cookie's 400-day age
starts again whenever the opener issues a new cookie.

The persistent token stays out of URLs, process arguments and receipts. The
temporary proof is visible to the OS browser launcher and can appear in browser
history. It may be used once during its 60-second lifetime. The service sends
`Cache-Control: no-store` and `Referrer-Policy: no-referrer` on the exchange and
omits its URL from logs. If the cookie is missing or invalid, navigation returns
a static 401 page with the exact `airk open` command and a copy button.

**Updated for 1.10.** **Sign out all browsers** ends the cookies of every
browser of the account, and each needs `airk open` again. The service keeps its
secret, and Bearer clients, MCP and running work continue normally. The HTTP
contract (`crates/airk-https/src/admin_plane/CONTRACT.md`) states the replies.
In 1.9 a sign-out expired the cookie of one browser profile only (decision
142).

The MCP and tool listener routes keep their tokenless agent session. They
require the same-account socket peer and apply `Sec-Fetch-Site`,
`X-Frame-Options: DENY` and `Cross-Origin-Resource-Policy: same-origin`.

## Project bookmarks and scope

Use one canonical path per screen. A catalog project space is the existing `QueryProjectId`, serialized as `prj_` and 32 lowercase hex digits. The fixed `service` space represents installation-wide Admin functions and the project picker. It never substitutes for an unknown project or grants project scope.

| Screen | Path |
| --- | --- |
| Project picker and global Admin | `/admin/spaces/service/manage/index-library`, `/admin/spaces/service/manage/overview` |
| A project in Admin | `/admin/spaces/<project>/manage/<view>`, for example `/admin/spaces/prj_01010101010101010101010101010101/manage/activity` |
| Workbench in that project | `/admin/spaces/<project>/workbench/<view>`, with `search`, `compose` and `records` as initial screen names |

Allowlist screen paths in the Rust router. The UI uses path navigation and browser back and forward. Explicit deep links may use typed durable record or conversation IDs in allowlisted path segments. They carry no path to the filesystem, secret, packet, private body or authority. Use the protected installation endpoint descriptor to keep the existing port reuse across restarts. If the installation has to move port, `airk admin url` or `open` resolves the current endpoint with the same project path. [Catalog project model](../../../crates/airk-core/src/index_catalog.rs)

An allowed shell path loads the app even when its project ID no longer resolves. The app then calls the scoped `project.describe` operation over admitted POST. This reports catalogued, not found, unindexed, or partial catalog state. Confirm publication and retrieval readiness from the canonical scoped read.

| Project state | Screen behavior |
| --- | --- |
| Known and indexed | Open the named screen against the current catalog. Restore the selected durable view or record through the existing privacy and retention policy. |
| Unknown or deleted ID | Show “Project space not found” and a link to the picker. Leave the URL as requested. No all-projects fallback or automatic creation. |
| Renamed or moved with the same catalog identity | Keep the bookmark and show the current label and location from the catalog. A root missing at its recorded location shows the missing state and an explicit locate or repair action. The service never guesses a replacement or binds the old URL to a different ID. |
| Known but unindexed, partly indexed or not ready | Keep the project visible with the relevant missing or partial coverage. Offer the existing explicit indexing action. Return available results only within admitted roots and report unavailable members. |

A bookmark has no expiry. It restores the project and screen when the browser profile's cookie is valid. Restore saved view preferences by project and revalidate any saved index selection against the live catalog. User drafts and private content follow the existing native persistence and disclosure rules. An expired or removed record shows its unavailable state within the project. Navigating to a bookmark has no indexing, mutation, agent-start or Send effect.

Build A2 scope from the URL's resolved project and the request's explicit native selection against current catalog membership and revision. Reuse the native admission and canonical read path for both single and combined indexes. The browser receives the observation and coverage, while the native scope reference remains with its owner for the read or claim. Replace the cookie-held ambient selection with explicit, validated selection on scoped calls. Tabs may select different members without changing one another's coverage. Neither a service-wide operation nor a browser-supplied project label can broaden a scoped call. Catalog or containment changes still invalidate affected reads and draft evidence. [Admin transport](../../../crates/airk-https/src/admin_plane/CONTRACT.md#local-trust-under-decision-20)

## Browser record disclosure

Decision 21 limits ordinary Admin and Workbench lists, search results and
record views to existence, class, title, status, owner, citations and
locators. Omit prose, excerpts and text-derived previews before encoding the
response. A citation or locator may retain its exact revision. Opening a
bookmark, loading a list, following a citation, receiving a stream notice or
running a search does not fetch saved record text.

Set the record caller at the verified transport boundary. Pass an explicit
`Caller` through `SelectedRead` and `tools_call::selection_read` into both
the single-index and combined paths. HTTP admission sets the Admin web
caller for `search.call` and other selected reads.
`service_runtime::admin_selection_reader` forwards the supplied caller.
Remove the implicit `Caller::Owner` path flagged in `tools_call.rs`.
Reserve that caller for verified native owner requests, including private
I1/I2 Admin. Client-family
labels, JSON fields, and a shared A2 selection grant cannot choose a caller.
The browser summary projection is independent of the MCP full-text setting.

Each record title has a checkbox-style expander. An explicit click to open
it submits exactly one same-origin JSON request.

```http
POST /admin/api/v1/spaces/<project>/call/workbench.record.details
Content-Type: application/json
Origin: http://127.0.0.1:<port>

{"index_id":"idx_<32 lowercase hex>","ref":{"class":"decision","id":"<record ID>"}}
```

Use the same Host, Origin and same-account checks as other scoped Workbench
POSTs, including retained process proof. Reuse the Rust `WorkReadRef`
class/ID pair and require its exact member index. A request has one reference
and no list, view, cursor, trace, batch, or caller/disclosure override. Check
the current catalog, exact project membership, admitted roots, record
visibility and retention before reading or releasing its text. Use the
canonical record reader's Detail projection and its byte bound, with
one-record disclosure pinned by this operation for the Admin web caller.
Return full text or saved excerpts for that record alone. Return citations
as metadata, with no followed record bodies, continuation or conversation
prompt, reply or attachment. Missing, expired or unadmitted records disclose
no body.

No details are prefetched on hover, mount, navigation, retry, reconnect or
refresh. A collapsed row discards its view state and any late reply.
Responses use `no-store`. Keep text in the expanded view's memory, out of
URLs, stores and diagnostics. A local program under the same OS account can
make the same admitted single-record request. The click is a UI fetch rule,
with no claimed server proof of a physical click.

CLI and VS Code retain full text over the private owner channel. MCP keeps
decision 8 and its independent off-by-default full-text policy. Every
policy mutation is owner-channel-only, including MCP disclosure, child
limit and its caution acceptance. The HTTP operation table excludes those
effects across both service and project routes, including preparation,
confirmation, submission, recovery wrappers and generic setters.
The service rechecks owner-channel authority at the native mutation
boundary. A browser may display policy state and point to the owner control.
It has no editing action for these settings.
[Canonical record reads](https://github.com/iokaio/airk/blob/a100a4efbe39455f8963de665699ecf48e27ddf6/crates/airk-core/src/workbench_records/READ_CONTRACT.md)

## Agent host and two tabs

The user runs `airk workbench open` (later `airk workbench open`). The helper resolves the selected project through the native catalog, authenticates to the service over the private same-user transport, and registers the exact retained connection, service instance and `hello.owner_id` for that project. Insist on one live registration per project. Refuse a competing registration until the first connection and owner settle. The helper can open that project's ordinary Workbench URL directly. A page with no helper still supports search and records and shows the command when the user opens agent chat.

Both tabs of an admitted project can observe the same helper and live turns. They have no separate page identity, lease or exclusive privilege. Closing or refreshing a tab ends only its HTTP subscription. A live helper continues until the user stops the turn or ends the helper. The host serializes conflicting active turns per conversation and duplicate confirmations use the original click identity. Stop targets the exact conversation, click and helper generation. A stale tab receives current status or an owner-ended refusal and cannot target a replacement turn on the old identity. Project A cannot act on Project B's helper by naming its IDs.

The registered helper owns preview and Send. The page submits its draft
to the service for the named project. The service checks the project and
relays the draft on the retained private connection using the generated
`WorkbenchPrepareTurn` owner frame. The service supplies the verified A2
observation and checks the bound conversation and helper generation.
The helper's `Host::preview` invokes Core `freeze_turn`, retains the exact
preview in host memory and returns `TurnPrepared`. The service relays the
preview receipt and binding display to the page. For the current ready draft,
decision 56 also exposes the post-redaction attachment text whose UTF-8 bytes
the receipt binds. Decision 21 still governs saved records. The returned click ID
addresses that exact prepared preview. The complete packet stays on
the private hop.

The browser obtains its draft scope with `workbench.scope` using the
explicit native selection. The `workbench.prepare_turn` body carries that
selection, the draft, viewed revision, conversation ID and requested
client binding. The service rechecks project membership, source-relative
evidence locators and the working directory before relaying it.
`workbench.turn.read` and `workbench.turn.stop` require the helper
generation, conversation and click. Use the same address on both tabs.

Confirmation remains the project-scoped `workbench.admission.claim` with
only the conversation and click IDs. Under the current A2 fence, the
service resolves the helper's prepared preview and uses the private
`WorkbenchAdmissionControl::Prepared` frame with its packet ID and current
scope. It then relays Send in order on the matching connection, using the
helper-prepared packet. The host consumes that preview claim once. No
claim, scope nonce, W1 or W4 lease enters the browser request or response.
The web confirmation returns status. Scope change, preview replacement,
private transfer deadline and helper loss invalidate unused admission.
Status recovery or reconnect never starts or resends work.

The helper owns each agent job and drains the tree on explicit close, loss of its private service connection or exit. The service drops the exact registration on EOF and sends an owner-ended observation to subscribers it can still reach. The OS containment handles abrupt helper death. No tab timer or browser-process exit controls the job under decision 20. A service replacement ends the private connection. A replacement helper has a new generation and receives no old claim or automatic Send. If the old outcome was unconfirmed, report unknown. [Native lifecycle](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airkctl/src/workbench/CONTRACT.md)

Decision 26 records confirmed browser turns through the user-started helper.
The service retains the helper's installed-image and OS process proof from
the native registration. A second attested pipe must match that exact live
helper generation. After Prepare is held, the service binds recording to
the original packet and current Admin project selection. Recording requires
one index with enabled whole-root membership in that project. A replaced
helper, revoked selection or service restart ends authority. Browser
sub-agents remain disabled. The browser receives the existing turn outcome
and never handles recording grants or challenges. A local program that can
already confirm a turn under decisions 24 and 25 can initiate a recorded
turn with an active helper. The resulting trail still requires the verified
helper, scope and hook process membership. [Private recording contract](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-service/src/workbench_records/BINDING_CONTRACT.md#private-host-to-service-handoff)

## Migration and deletion evidence

Use contract and fixture review first. Bring up the surviving browser path and check its real callers before deleting predecessor code. The inventory below names live owners and the evidence needed for each removal.

| Retire | Current callers and replacement | Evidence required before deletion |
| --- | --- | --- |
| A1 issue, exchange, logout and code expiry | `ControlMethod::AdminLaunchCode` and `ControlResponse::AdminLaunchCode` in Core, service runtime dispatch, HTTPS `AdminPlane::launch_code` and `exchange`, `secrets::Codes`, endpoint exchange contract, browser startup and CLI opener. Under decision 25, use existing native `HttpEndpoint` discovery and the new Bearer-authenticated entry exchange. Retired under decision 25: `/admin/launch`, `/admin/api/v1/session` and the old logout handler. Decision 142 restores the logout path for cookie expiry only. | New unauthenticated-state route cases, archived A1 fixture disposition, live direct open and reload, and no caller of the retired I1 variants after scoped Clippy. The other retired browser paths return 404 and issue no code or cookie. |
| Browser cookie, anti-forgery token and idle or absolute expiry | `airk-endpoint::admin_contract`, HTTPS session admission, grant/stream/review state in `secrets.rs`, events, native Admin adapter and mutation paths. Remove browser session ownership after replacing it with service-instance and project scope. Preserve the private I1 Admin slot, its existing wire and deadlines, and separate it from browser admission. Keep mutation and recovery identities bounded by operation, project and service incarnation. A lost response remains observational recovery only. | No-cookie/no-CSRF live HTTP and legacy wrong-origin refusals. Project and service isolation for A2 reads, cursors, confirmations, prepared mutations and recovery. Exercise real private I2 Admin operations and prove their public shapes and outcomes match. |
| Workbench bootstrap, credential, renewal and page lease | `airk-endpoint::admin_contract::workbench_events` types and constants, HTTPS `workbench.rs` page and lease state, launcher callback, route dispatch, Workbench stream watcher and cases. Use retained same-user observations and the private helper registration. Remove both route paths, `x-airk-workbench-page` as authority, and `airk.workbench.page-renew/1`. The uncommitted launch proposal and its vectors are superseded. | Real socket peer refusals, registered-host and no-host journeys, two tabs, stale generation, closed helper, service replacement and reconnect without resend. Retain queue, cursor and child-scope checks. |
| Admin opener redirect file, URL warning and launcher-only assets | `airkctl/src/admin.rs` and `cli.rs`, installer shortcuts/scripts, VS Code Admin opener and documentation, Admin `session.ts`/startup/settings UI, pinned assets and self-spawn roster. Keep the CLI commands and editor action, with a clean project bookmark and the OS browser receiving a one-time entry URL. Retain a narrowly owned predecessor cleanup only if verified installed files need it. | On a matched pair confirm URL stdout, direct open, installed shortcut and browser back/reload without a redirect file. Verify generated assets, installer inventory and exact cleanup paths before removing any predecessor cleanup. |
| Browser-only schema, fixtures and UI state | Endpoint and HTTPS test fixtures, I1 A1 vectors, I3 generated bindings, `packages/admin` session storage/UI, and embedded manifests. Regenerate Rust-owned contracts and types through the existing pipeline. Document any retained historical fixture as such. | Drift checks and negative replay of old paths/headers. Audit live references with `rg`, compile and run scoped Clippy, and independently review each deletion against its surviving owner. |

Keep generic credential redaction for incoming unexpected headers. Keep native safety checks for scoped delivery, operation confirmation, audited process starts and request or stream bounds. Browser stream cursors bind the service incarnation, project, audience and helper generation where applicable. Keep the 16-stream service cap, use two streams per space, and keep queue and stream-duration bounds as resource limits. Stream end is reconnectable observation, not expiry of the bookmark or an agent job. Existing MCP and public evidence policy are separate. Any now-dead cross-plane cookie rule requires its own negative parity evidence before deletion.

VS Code stays on I2 for Workbench and native Admin, with W1/W4 and the existing private I1 control and deadlines. Its ordinary Admin opener points to the new bookmark route. CLI/session and MCP keep their canonical native operations. The browser-facing `admin open` and `admin url` commands keep their entry points. `--show-set` names a project bookmark. Existing `--for-folder` and `--show-index` callers open the service index library without copying their values into the URL. The new Workbench behavior on the CLI is the helper registration and optional direct navigation.

The former A1 and I3 exchange transcripts in `fixtures/split/i1/admin_launch_code.json`
and `fixtures/split/i3/launch_exchange.json` remain historical. They document the
retired wire and are outside the current gate. HTTP retired-route regressions
exercise their replacements. The private Admin I1 slot keeps its own proof,
deadlines and close semantics.

## Browser implementation handoff

The wb-browser owner updates `packages/admin` and the shared components in
`packages/ui`. Use the scoped router and generated I3 contract.

- Replace fragment and sign-in-gate navigation with canonical project paths,
  including back, forward and direct reload. Keep unknown and missing roots
  in the named project's view. Show current moved roots and coverage from
  the scoped description. Use `members_truncated` to disclose a truncated
  member list. Catalog presence alone gives no publication readiness.
  Offer indexing only as an explicit action.
- Render browser search, record lists, and ordinary record views from the
  titles-only projection. Retain citation and locator navigation. Exclude
  saved-text previews from render state, initial HTML and record streams.
- Use a labeled checkbox-style expander for each record. An explicit open
  sends one `workbench.record.details` POST using its exact index and
  reference. Show the loaded text only for that row. On collapse or project
  change, cancel the request where possible and ignore its late response.
  Return to a collapsed state on reload. Request counts must be zero before
  the click and one for the opened record.
- Remove browser controls that write disclosure, child-limit or caution
  policy. Place the CLI or VS Code instruction next to any read-only policy
  state. Do not keep a hidden HTTP write path behind those controls.
- Keep agent chat unavailable when the project has no registered helper.
  Show `airk workbench open` beside that state. Bound every displayed
  turn and Stop action to the live helper generation. A reconnect only
  reads status. Search and records remain usable without the helper.

## Review and validation

Review the route aliases, missing-Origin GET behavior, same-account proof and helper ownership before handlers. Retain independent Rust cases for Host/Origin, retired routes, catalog-space resolution and event cursor partitioning. Run real loopback cases with a browser and a non-browser HTTP client for valid Origin, cross-origin form/fetch, foreign Host, missing peer proof and redirects. Then exercise one fake-agent turn through the registered helper, covering two tabs, helper teardown, service replacement and reconnect. Verify the installed browser and editor openers and the live I2/CLI parity paths before removing compatibility callers.

When landing the disclosure change, revise the canonical record-read
contract and its access projection to distinguish browser titles and the
one-record detail operation from native owner and MCP policy. Keep the
Core record shapes and native CLI/I2 wire as the owners of their fields.
[Canonical record reads](https://github.com/iokaio/airk/blob/a100a4efbe39455f8963de665699ecf48e27ddf6/crates/airk-core/src/workbench_records/READ_CONTRACT.md)

Use distinct text sentinels in two records, including one outside the
project. Verify that ordinary and selected HTTP reads, lists and record stream
payloads contain neither body, with the MCP disclosure setting in both
states. Browser interaction tests count no detail calls before an explicit
expander click and one call for the selected record. Admission and scope
tests cover missing and wrong Origin, unavailable peer proof, forged caller,
arrays, wrong project or index, expiry and out-of-scope roots. Confirm the
detail reply contains just the clicked record's admitted text. Exercise
full owner CLI/I2 results and MCP's two decision 8 modes. Refuse every
HTTP policy mutation route and wrapper before any prepare or write and
confirm the equivalent authenticated owner calls still work.

The browser helper relay exposes scope, preview, confirmation, read and
Stop over the new path. The browser owner can bind those calls to the
generated I3 types. Connect scoped event delivery to the same helper
registration before qualifying the complete journey. Move the UI beyond
the session and logout callers before deleting their server owners.
