# Native service events

`service_events.rs` owns the native observation types. The service registry
retains management events and pages them through `ControlMethod::Events`.
That content-free registry and its existing cursor stay available to the
current Admin and I2 management observers.

## Workbench scoped observations (draft for WB-1E)

Extend the native event read owner with a Workbench observation for one
explicit scope. Only the authorized transport invokes this read. The native
owner checks the original authority and exact source generation on every
page. A scope or position is an address and cannot authorize a read or a
mutation.

| Scope | Canonical source | Order and authority |
| --- | --- | --- |
| `turn {conversation_id,click_id}` | The original 1C host's bounded turn observation | Native host owner generation and increasing per-turn sequence. Resolve only under the verified page or panel bound to that host. Preserve the owner event and its original cursor and the full current turn snapshot. |
| `trail {index_id,session_id}` | Committed 1D trail rows | Durable 1D sequence within the exact index and session. Revalidate the selected index and its current scoped grant. Check a locator against admitted roots before publishing even the row's notice. |

`WorkbenchEventPage::validate` checks the native source generation,
positions and event scope before either transport projects the result.
The native read pins a high-water position per page sequence and drains it
before following the live tail. A position binds the source generation,
exact scope and offset. The host owner identity is the generation for a
turn. The resident service view owns the generation for trail delivery.
Limit pages to 32 rows and stop at the retained prefix or interrupted range.
Use canonical host/store observations for bounds. A lost prefix, policy
change or missing row cannot make an incomplete replay look complete.
Numerical holes in the 1D sequence are possible after expiry, deletion or
scope filtering. Deliver each authorized row as a notice at its original
sequence. A numeric hole alone does not signal a delivery gap. An
authorized 1D row whose observation kind is `gap` also remains a notice.
Its row gap details remain in the record owner. Report a delivery gap
only when the native read cannot verify completeness of the requested
retained range. An out-of-root row contributes no notice or exposed
position. Do not infer how many rows existed or identify hidden rows.

The native Workbench observation union carries an owner event or a trail
notice. `service_events::workbench_lifecycle` owns the shared wire shapes
for the 1C projections. Owner events are the closed 1C `turn`, `output`,
`permission_request`, `permission_resolved` and `child` frames, including
the original native cursor. A child snapshot must also name the original
parent click. Validate the complete message at the protected host boundary.
Deliver owner events only to the bound page or panel. A permission
resolution carries the disposition and can include an optional presentation
choice ID from the closed set `allow` and `deny`.
Pending actions still require the separate 1C permission call. Neither a
replayed permission nor reconnect can answer it.

`WorkbenchTrailNotice::from_admitted_row` projects a committed 1D row
after the record owner's retention and privacy checks. It suppresses a
located row outside the admitted canonical roots. A notice carries
`event_id`, `index_id`, `session_id`, nullable `turn_id`, durable
`sequence`, `status` and `observation_kind`. Read detailed trail rows
through the 1D owner's existing privacy and retention rules. The transport
does not copy command or statement text, prompts, frozen packets, vendor
transcripts, permission requests or answers, private receipt bodies, source
locators or paths into trail notices. Publish only after commit, and suppress
a notice when current privacy or scope no longer permits it.

Transport reads leave the host and record owners unchanged. Turn state,
terminal kind, uncertain reason and stop status stay distinct host
observations. A reader disconnect, queue overflow, lease loss or host/service
replacement cannot manufacture a terminal outcome or trigger a Send, Stop,
permission relay, vendor resume or child start. Page-owner loss invokes the
existing 1C authority revocation and containment drain independently of
delivery. A replacement can observe authorized durable 1D evidence under a
new grant, without reading the old owner's private event buffer.

[Admin delivery and I2 projection](../../../airk-https/src/admin_plane/CONTRACT.md#workbench-events-draft-for-wb-1e) ·
[1D trail contract](../workbench_records/CONTRACT.md)
