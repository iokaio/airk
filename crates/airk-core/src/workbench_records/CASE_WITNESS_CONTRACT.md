# Workbench case witness contract

[Decision 60](../../../../docs/Workbench-v2/decisions.md) defines the witness.
Under [decision 59](../../../../docs/Workbench-v2/decisions.md), a QA reviewer
can accept one build, fixture, format and assertion set after AIRK witnesses a
foreground run and checks that run's output. The saved Decision retains the
exact receipt. Acceptance records the person's judgment about that case.

## Producer and trust

The **Workbench case witness** is a native producer in the installed
foreground `airk case run` process and the resident Workbench record owner.
Each invocation supplies a reviewed case declaration. The declaration names the live project and owning index,
the exact executable path and expected SHA-256, the indexed fixture locator
and expected SHA-256, the target format and the required assertions. The
producer uses a dedicated role on the private recording endpoint. The service
retains the operating-system peer and checks the installed image, installation,
service instance, owner generation and current WindowScope. It issues one
fresh random nonzero run ID on that connection and binds it to the frozen case.
Scope replacement, cancellation, peer loss or restart closes an unfinished
run. A late completion cannot attach to a new execution or scope.

Version 1 supports only a direct native executable with a fixed interface.
It receives the format as its single argument, the fixture bytes on stdin,
and returns the document bytes on stdout. The native producer opens and
hashes the executable, pins its file identity against replacement, and
verifies that the contained child starts from that image before releasing
the input. It hashes the indexed fixture from a pinned root-relative file
and sends those same bytes. The service requires the submitted identities
to match the sealed selection and independently verifies the build and
fixture bytes under the same path predicates. The executable path and digest
identify the tested build input. An optional source revision label is
displayed as **Declared revision** until an independently qualified
revision-to-artifact binding exists. Case eligibility uses the artifact
digest. The receipt covers the observed executable image and declared inputs.
It describes no other binaries, exporters, or runtime dependencies.

The producer drains stdout into a fresh, exclusively created, private
output for that run. It keeps the read end and the output handle and accepts
no path or content from prior activity. A complete bounded stream, observed
exit 0 and settled containment are required. For this version, each attempt
has a 60-second monotonic deadline, a 256 MiB executable limit, a 1 MiB
fixture limit and an 8 MiB output limit. Each input is opened as a pinned
regular file. Link, reparse, path escape, replacement, excess bytes,
parser uncertainty and incomplete stream or process custody leave the case
unavailable. Windows, Linux and macOS release builds refuse before launch
when process or file custody is unverified. The native result and all three
Workbench surfaces use `custody_unavailable`. The Windows disposable I4
journey establishes the initial platform qualification. Platform results are
recorded separately.

The foreground producer computes SHA-256 of the streamed output. The
resident owner opens the run's private output using the native descriptor
and owner checks, hashes those bytes, compares the witnessed hash and
evaluates the assertions on the same bounded bytes. Asserting an expected
presence or absence requires a successful parse of the target part. The only
version 1 target is `manuscript_docx`. AIRK checks the main-document
paragraph and table text in `word/document.xml` with the bounded native
DOCX parser. Match a case-sensitive literal within one extracted text
paragraph or table cell, in document order, allowing adjacent text runs in
that unit to form one literal. Check one required presence and one required
absence, in that order. Each literal is a distinct nonempty UTF-8 string of
at most 128 bytes, with control characters refused. A successfully parsed
document with a failed required assertion creates a witnessed result with
the failed outcome. Archive and other formats need their own producer
contract and case.

Only the installed producer and resident owner can complete this private
run. A hook, agent report, renderer, import, arbitrary native control
caller or same-user peer outside the admitted producer cannot submit its
own completed receipt to AIRK. Anyone can compute the case and check
digests. They identify the evidence, while the installed process proof,
one-use run and private native append establish who witnessed it.
An agent running under your account with shell access can start
`airk case run`. AIRK cannot tell whether a person or an agent started it.
The receipt identifies the executable that received the fixture and the bytes
it returned. Acceptance stays with the person who chooses **Accept this case**.
A local program with your account's ability to modify the installation,
private files or witness process can affect the record.
A program that deliberately emits a prebuilt document can return those bytes
on a fresh run. The receipt cannot establish the program's internal behavior.
Hooks remain silent recorders. Reading, accepting or reopening a case starts
no agent or test.

## Persisted receipt and digests

`airk.workbench.trail-event/2` has the common trail envelope, with that
literal schema, and permits only the `case_witness` event below. Existing
observations continue to use `airk.workbench.trail-event/1` and retain its
exact bytes and digest. Digest each accepted version with the exact compact
payload bytes in that version's framed domain. The v2 event ID is the run
ID, the session ID is allocated for this foreground run, and turn ID is
null. The witness is `workbench_host` with null client and observation ID
equal to the run ID. Status is `observed`, publication equals the fixture
publication, and gaps is empty. The service stamps sequence, save time,
retention and capture under the ordinary Activity policy. Both capture
levels retain the same structured event. They store no fixture or document
text, command line, streams or assertion literals.

| Event field | Type and meaning |
| --- | --- |
| `kind` | Literal `case_witness`. |
| `project_id` | Native project ID. Build, fixture, output receipt and Decision are bound to its one owning index. |
| `case_id` | Full lowercase SHA-256 derived below. |
| `build` | Exactly `source_root_id`, `relative_path`, `artifact_sha256`, `declared_revision` (nullable). The path uses canonical root-relative slash form. The label is bounded to 128 bytes without controls. |
| `fixture` | Existing `SourceLocator` with a mandatory content SHA-256, the owning index, applicable pinned publication and null line range. |
| `format` | Literal `manuscript_docx`. |
| `output` | Exactly `locator` and `content_sha256`. Locator is the canonical logical string `case-outputs/<run-id>/output.docx` inside the private Workbench record directory. It is derived by the producer and confers no filesystem access. |
| `exit_code` | Integer 0. |
| `assertions` | Exactly two objects in declared order. Each has `check_id`, `expect` (`present` then `absent`), `literal_sha256` and `outcome` (`passed` or `failed`). |

All fields are present. Common closed-object, identifier and digest rules
apply. The service computes each literal SHA-256 over the exact UTF-8 bytes
before launch. Core derives the case and check IDs with `framed_digest`.
Each item in the following lists is its own UTF-8 field, including canonical
identifier strings, lowercase digest strings and enum tags. The nullable
revision label uses an empty field for null, so an empty non-null label is
invalid.

- Domain `airk.workbench.case/1` takes project ID, owning index ID, build
  root ID, build path, build artifact SHA-256, declared revision or empty
  field, fixture root ID, fixture publication, fixture path, fixture
  SHA-256, format, then the expectation and literal SHA-256 of each of the
  two required assertions in order.
- Domain `airk.workbench.case-check/1` takes case ID, run ID, output
  locator, output SHA-256, expectation, literal SHA-256 and outcome. The
  result commits to that assertion and output for that exact execution.

Core recomputes both IDs during validation. The resident owner generates and
admits the v2 event in one operation. It cannot be assembled by joining a
v1 TestReceipt or OutputAssertion to a case declaration. The retained
[encoding vector](../../tests/fixtures/workbench_records/case-witness-v2.jsonl)
and its expected envelope digest cover the v2 writer and reader independently
of the running producer. The [Store contract](../../../airk-store/src/service/workbench_records/CONTRACT.md#case-witness-receipts)
defines output custody and retention.

## Decision 69 refusal inventory

| Check | Classification and required outcome |
| --- | --- |
| Live fixture content, availability or publication changed since a valid run | Freshness. Qualify the witnessed receipt and report changed or could not verify. |
| Changed selection, grant or custody and outside-scope build or fixture path | Authority. Retain the refusal. |
| Producer input identity or digest mismatch, requested case differs from the witnessed case, output hash mismatch or failed assertion | Integrity. Retain the refusal. |

## Qualification, acceptance and reopen

The resident record owner runs the same qualification for preview and save
against an independently selected case declaration and one exact run ID.
The preview is explanatory. On save, the service repeats scope, publication,
identity and output checks with the Decision write under the same admitted
selection. Compare the requested build, indexed fixture, format and required
assertion specifications to the receipt. Check the original native envelope
and its framed digest, recompute case and check IDs, verify the current
indexed fixture bytes and original private output bytes, and require every
required assertion to have passed. One exact local persisted witness is
required. No lookup falls back to a recent run, matching file name or
assertion from another execution.

| Unavailable reason | Meaning |
| --- | --- |
| `out_of_scope` | The granted window/project/index or path predicates do not cover the receipt and its build and fixture. Refuse before disclosing evidence. |
| `stale` | The grant, request selection, catalog or expected publication is stale, or the receipt's original publication cannot be verified after checking the live fixture for changes. A fresh request is required. |
| `custody_unavailable` | The platform or selected native file/process checks cannot prove custody before launch. |
| `no_witnessed_run` | No exact locally witnessed row is available, including missing, expired, retired, incomplete or recording-off runs. A launch or exit receipt by itself does not count. |
| `build_mismatch` | The reviewed build identity or reopened build bytes disagree with the witnessed executable identity. |
| `fixture_changed` | The selected fixture location disagrees or the admitted file is missing or has different current bytes. A changed fixture with a superseding publication reports this reason once the request itself has a live selection. |
| `format_mismatch` | The requested target format differs from the witnessed format. |
| `assertions_mismatch` | The required assertion specifications differ from the witnessed checks. |
| `output_not_from_run` | The output is missing, its native locator or bytes disagree, or the asserted association fails integrity checks. |
| `assertion_failed` | At least one of the required checks failed on the witnessed output. |

Admit the live scope and request identity first. After resolving the exact
row, check the build, fixture, fixture publication, format, requirements,
output and outcomes in that order. Reopen checks the same frozen association
against a newly admitted live scope. A changed fixture leaves the original
Decision visible with an unavailable evidence reason. It does not extend,
rewrite or silently redirect that Decision.

The [service contract](../../../airk-service/src/workbench_records/CONTRACT.md#project-case-acceptance-decisions-59-and-60)
defines linking and the transport envelope. The person may accept only the
qualified case. Accepting makes no claim about another fixture, build,
format or the release.
