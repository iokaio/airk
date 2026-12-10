# Workbench turn and attachment contract

The airk-core Workbench packet module owns the immutable turn request and
its preparation result. The host
owns click admission, native scope, destination binding, delivery and
settlement. This contract covers the outgoing evidence behavior in decisions
3 and 5. [Workbench decisions](../../../../docs/campaigns/workbench-v2/decisions.md)

## Capture and confirmation

The composer keeps a revision of its prompt, optional visible skill,
curated history, candidate evidence and context setting. Refresh, edits,
Keep, Exclude and Undo each replace the active revision. The native owner
captures one immutable snapshot for the click. If it differs from the
revision the person approved, preparation refuses with stale_preview.
After capture a refresh may update the next composer view. It cannot
change the captured request, its preview or its attachment bytes. The
native host shows the frozen result and verified configured destination
before dispatch. Under decision 56 the browser's current ready preview may
display the exact post-redaction UTF-8 attachment covered by its receipt.
The native caller obtains it directly from the frozen request. On first use it also shows the resolved executable,
working folder and billing mode, using unknown when billing is unavailable.
If the display differs from what the person approved,
the owner needs a fresh confirmation. A prepared result alone grants no
process or delivery authority.

Curated history stays in chronological order. Keep adds the exact role
and text to the history section. Exclude omits the entry. Undo restores
the prior Keep or Exclude state in the next draft revision. Previously
captured previews and turns retain their decisions. The host separately
adjudicates fresh or resumed vendor history under 1C. Prompt, visible
skill, and included history are separate from evidence. Removing or
redacting an evidence item does not search, edit, or delete an independent
occurrence in user text, skill text or kept history. Those visible sections
can contain private material the person chose to include.

## Turn request · airk.workbench.turn-request/1

The private 1C Send packet contains these exact fields. Nullable fields
are present even when null. IDs and digest use canonical Core primitives.
Unknown versions, unknown fields and duplicate fields are refused.

| Field | Meaning |
| --- | --- |
| schema | airk.workbench.turn-request/1 |
| packet_id | Nonzero Incarnation assigned once to the frozen request by the native owner. |
| read_scope_id | Canonical ScopeSelectionObservation.scope_identity from the admitted 1A selection. This identifies only the admitted read selection. |
| destination | The verified configured route shown before Send. The host revalidates it against its own adapter binding. |
| prompt | Exact visible user prompt. |
| history | Kept entries in order. Each has role (user or assistant) and text. Excluded content and draft IDs are absent. |
| skill | Nullable object with name and text. A present skill is displayed separately. |
| context_enabled, attachment_budget_bytes | Captured checkbox and byte cap. |
| attachment_utf8 | Exact frozen attachment as one UTF-8 string. The adapter forwards its bytes unchanged when used, with an outer vendor encoding only as required by the adapter. |
| packet_sha256 | Raw SHA-256 of the UTF-8 attachment bytes, as 64 lowercase hex digits. The empty attachment uses SHA-256 of zero bytes. |

The host pins the packet ID and packet_sha256 verbatim in the 1C receipt.
It validates the received request and compares the whole frozen request and
native binding when reconciling an identical click. The receiver parses the
attachment, reserializes it with the canonical compact encoder and requires
byte equality with attachment_utf8. After validation, delivery uses the
original frozen bytes. The attachment digest
alone does not identify a prompt, history, skill, adapter or authority.
The scope and destination in the request must match current host admission.
The host supplies vendor input from the confirmed immutable request. The
adapter may extract separate sections and escape the bytes for its protocol.
It cannot add, reorder, refresh, rerender or normalize attachment content.
Public tool and trail projections exclude private request and ledger bodies.

## Evidence, filtering and bytes

Source candidates keep the canonical [1A qualified origin](../combined_reads/CONTRACT.md).
Its index, root, project memberships, relative path and exact publication
come from the admitted native evidence result. An optional line range
is one-based, inclusive and records the original excerpt bounds.
An Edit changes the outgoing text and marks it edited. A Trim selects a
nonempty half-open UTF-8 byte range of the original text. Neither endpoint
can split a code point or a CRLF pair. The native owner certifies the
origin against the admitted scope. Core checks shape and binding metadata.
The terminal's local edit check uses those same Core rules for the edited
item before replacing the draft revision.

Decision 41 also admits the closed origin object
{"screen_context":{"operation":"session_map","read_scope_id":"<sha256>"}}.
The other operation values are review_changes, covering_tests and
related_code. Its line range is null. The scope digest must be nonzero and
match the draft and frozen request read_scope_id. The host checks that
request scope against live admission at Send. Source-origin objects retain
their exact existing shape and must still pass the qualified-origin check.
The screen origin labels a local retained read; it provides no source
locator, authority, agent launch or independent Send capability.

Screen results use the same candidate selection, omission, trim, edit and
digest as source excerpts. The same text redaction applies. The closed
screen origin has no path or collection metadata. The exact origin appears
in the frozen outgoing preview. The default cap remains 4,096 bytes.
The setting may raise it to 32,768 bytes inclusive. Count the exact bytes
after filtering and JSON escaping. The default and all explicit settings
fit whole items only. An unchecked checkbox produces the empty string,
zero attachment bytes and no item metadata. It performs no item inspection.

When checked, skip user-removed items. Then inspect each candidate's final
curated text and disclosed string metadata before selection or preview.
A match removes the whole item. Its local omission carries only the item
ID and rule, even when explicitly pinned. The omitted text and any
identifying metadata stay out of the attachment. The receiver validates
that the packet follows the same policy before delivery.

The first match in this fixed rule order is recorded locally.

1. sensitive_path checks the final component of the ASCII case-folded
   relative path. It matches .env, .env.*, .netrc, .npmrc, id_rsa,
   id_ed25519, and names ending in .pem or .key.
2. private_key_marker detects the ASCII case-folded substring
   "private key-----".
3. credential_key detects a case-folded key from the closed list password,
   passwd, passphrase, secret, api_key, api-key, apikey, access_key,
   access_token, refresh_token, auth_token, client_secret, private_key,
   authorization and x-api-key, plus identifiers ending in _api_key,
   _token, _secret, _password or _private_key. A key starts at an ASCII identifier
   boundary and, after an optional closing quote and spaces or tabs, has
   an equals sign or colon. Identifier characters are ASCII letters,
   digits, underscore and hyphen.
4. credential_prefix detects the case-folded prefixes github_pat_, ghp_,
   gho_, ghu_, ghs_, ghr_, sk-, sk_live_, sk_test_, rk_live_, rk_test_,
   xoxb-, xoxp-, xoxa-, xapp-, or akia at an ASCII identifier boundary
   followed by at least 16 ASCII identifier characters.

The last three rules scan final text, relative path and collection name.
The native feedback form uses the same text rules on bounded issue fields,
selected diagnostics and final issue text. The text-only entry takes no indexed
origin. The Decision 81 screen masks credential values in agent diagnostics
and prompt labels at disclosure. It keeps the surrounding guidance and ordinary
links, and masks URL userinfo, credential-bearing query values, and recognized
standalone credential values. Full-text decision trail rows use this same screen before checking the text for local paths. A recognized credential assignment masks the
whole value through the line or the next separate field, including comma-bearing
values and schemes with parameter lists. When a parameter could belong to the
credential field, it is masked. Evidence keeps the filename rule, all three
input fields and rule precedence.
This bounded heuristic may remove public examples, sample filenames and
identifiers. It can miss unrecognized, encoded or fragmented secrets.
The local preview names the rule and allows the person to inspect and
revise their draft before trying again. A pin never overrides filtering.
At most 128 candidate items are examined. Each original or replacement
text is at most 65,536 UTF-8 bytes. The existing 1A origin validator bounds
paths and memberships. The verified destination is nonempty and at most 256 UTF-8 bytes. The
prompt is at most 8,192 bytes, skill name at
most 128 bytes and skill text at most 4,096 bytes. History has at most
128 entries and 16,384 total text bytes. The final private request JSON
is limited to 131,072 bytes before transport framing.

Fit the surviving explicit pins as a group first. If their minimum encoded
size exceeds the cap, return oversized_pins with their IDs, the required
size and cap. A blocked result has no sendable request. Then consider other
surviving items in original rank order and skip items that do not fit.
Preserve input order in the final attachment. If no items are included,
the attachment is empty. Otherwise it is compact JSON with field order
schema then items. The schema is airk.workbench.attachment/1. Each item
contains origin, lines (nullable), state (original, trimmed or edited),
and text in that order. JSON uses UTF-8, standard serde_json escaping,
no surrounding whitespace and no terminating newline. The transmitted
body contains no ledger, local item IDs, ranks or pin flags. Included
items do carry canonical provenance for their actual disclosed text.

## Preparation result · airk.workbench.turn-result/1

The result is a version and an outcome. The ready outcome has request and
receipt. The blocked outcome has a reason (stale_preview, invalid_draft,
oversized_pins or request_too_large), explicit pin IDs and required bytes
when known, and the local omissions discovered before refusal. A ready
receipt records packet_id, draft_revision, destination, packet_sha256,
attachment_bytes, attachment_budget_bytes, context_enabled, included item
IDs and omissions. A local omission has item_id, reason (user_removed,
secret_redaction or budget), and the nullable secret rule. Entries preserve
candidate order. The receipt describes the frozen local preparation.
The host separately publishes its admission and delivery observations.

The origin and authoritative preview binding are private 1B metadata.
The host owns vendor dispatch. The 1D owner remains responsible for any
approved local persistence. This draft establishes no new persisted format.

## Schema and semantic cases

The Rust contract emits named request and result schema roots. The existing
schema-to-TypeScript renderer generates the shared declarations from that
document. The literal [byte and refusal cases](../../tests/fixtures/workbench_packet/)
cover Unicode, line boundaries, trimmed and edited text, unchecked context,
retained literal mentions, oversized pins, secret filtering and a refresh
racing a captured Send. The native cases exercise preparation only. A live
adapter journey must compare released vendor input, preview and receipt
under the same click binding.
