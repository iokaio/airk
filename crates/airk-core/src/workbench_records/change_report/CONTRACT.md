# Change report and provenance

Core owns the six-question change report and the typed provenance used by
local Workbench records. This amendment uses the existing
`airk.workbench.record/1` envelope and the `change_report` class. Its digest is
Core's framed digest with domain `airk.workbench.record/1` and one field
containing the complete compact UTF-8 record bytes, including save time and
retention. [Record envelope and encoding](../CONTRACT.md#record-envelope--airkworkbenchrecord1)

## Six questions

The report body contains the six required arrays shown below, in that wire
order. Each statement contains exactly `text`, `basis` and `references`, in
that order. Keep author order within each question and reference order
within each statement. An empty array means the author supplied no answer.
The reader shows the gap.

| Field | Question |
| --- | --- |
| `requested` | What was requested? |
| `decided_by` | Who decided? |
| `rationale` | Why this approach? |
| `changes` | What was done? |
| `evidence` | What does the evidence establish? |
| `remaining` | What remains? |

| Basis | Meaning and link |
| --- | --- |
| `observed_result` | The author names the evidence for a result. At least one typed record link is required. Show exactly what the linked source or witness establishes beside the statement. |
| `stated_rationale` | Attribute the reasoning or decision to the person or saved material that stated it. A linked decision supplies its recorded name, scope and authority. |
| `inferred_risk` | Retain the inference and the records that informed it, where available. Show that the conclusion is inferred. |
| `open_question` | Retain the unanswered question and links to related records, where available. |

Newly saved prose carries the references available to its author. The
save path admits each supplied reference in the report's scope. A
positive observed statement needs a retained link the service can admit
as evidence at save. A later lookup keeps the stored basis and reports
expiry, removal, missing evidence or unresolved source separately. The
reader derives support from what it can reopen and verify. For a local
admitted witness, an observed exit establishes the process status and
an observed output check establishes its actual comparison. An agent
statement remains attributed to the agent. Show **Authority unverified**
when the linked decision's authority is unverified.

Keep the stored statement basis, the linked witness kind and observed or
asserted status, and the reported outcome. Present witness verification
separately from those fields. The read owner derives local_admitted for
an admitted local witness and imported_unverified for an archived
witness. A missing or expired witness has no reopened verification value.
Follow an imported link using its portable origin and ID through the
archive, including any witness linked through Activity. An observed
sender assertion remains visible with **Imported witness · Unverified**.
Its reported comparison alone cannot support a locally verified result.
Matching archived bytes or resolving the same source hash leaves that
status in place. To verify the comparison locally, cite a new separately
admitted local check.
[Trail evidence distinctions](../CONTRACT.md#trail-event--airkworkbenchtrail-event1) · [Portable witness trust](../transfer/CONTRACT.md#portable-payloads-and-witness-trust)

## Preserving links

| Record | Provenance to retain |
| --- | --- |
| Selected evidence | Keep its qualified source locator and witness links. Keep an excerpt separate from the locator. Preserve the distinction between location only, source excerpt and edited excerpt. The source hash identifies source bytes. The record's digest also covers the saved excerpt. |
| Decision | Keep the recorded decision-maker, authority, stated scope, corrected decision reference when present, and the typed evidence links. A correction is a new snapshot. |
| Review note | Keep author, the disposition when present, and links to the relevant retained records. A disposition carries a selected-evidence identity and locator when admitted. |
| Brief and saved handoff | A saved handoff can use a Brief with its purpose and intended recipient. Cite the exact source revision, decision, note or activity by saved reference. Cite the issued brief version when carrying it forward. |
| Change report | Keep links on individual statements so a reader can tell which part of a record supports which claim. Follow references under the current scope and retention checks. |

Use the existing record, locator and witness references. The short-lived
Assistance handoff carries references from the admitted Brief where
available. Its publication alone creates no durable record or approval.
[Assistance handoff owner](../../../../../docs/split/contracts.md#25-window-plane-session-identity-scope-grant-assistance-handoffs-c3)

Approve saving independently of Send. Assign an immutable record identity
and the accepted class retention at save. Default retention is 90 days.
**Keep until I remove it** has no scheduled expiry. A disabled class
refuses a new write before payload serialization. Expiry and removal suppress
the affected payload. A citation can retain its admitted locator after the
linked excerpt disappears. The locator cannot recreate text or extend the
target's lifetime. Removal preview names affected links before removal.
Record lookup rechecks scope and retention for every followed reference.
[Local store and retention](../../../../airk-store/src/service/workbench_records/CONTRACT.md)

## Retained cases

The retained JSONL fixture has a decision, excerpt, Activity and one
six-question report. The report cites the prior 1D review note and a
retained excerpt, and
follows Activity to the recorded output assertion. It preserves
unverified decision authority and leaves the follow-up question open.
The transfer fixture carries the report and its evidence with sender
provenance. The cases distinguish the local admission of the output
check from a digest-valid imported assertion. Implement the native
read with Rust-emitted assertions for these cases, target expiry,
missing links, class-off and out-of-scope reads.
[Change report rows](../../../tests/fixtures/workbench_records/change-report-v1.jsonl) · [Existing linked rows](../../../tests/fixtures/workbench_records/record-v1.jsonl) · [Expected cases](../../../tests/fixtures/workbench_records/transfer-cases-v1.json)
