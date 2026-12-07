# CUDA lib-test image preservation

Not used by AIRK 1.9 (decision 86, CPU-only scoring); kept as a record.

This maintained successor retains the reviewed c6a6e22a first-FP32 preserver's
copy and custody checks. It never builds, lists or executes native tests, loads a
DLL/model, signs, installs, activates or qualifies a model. It changes no ACL or
owner and never overwrites an existing output. Historical images and receipts
remain immutable.

The caller supplies exact reviewed script/guard, actual receipt/log, native-group,
source-commit and complete runtime-census hashes. The actual receipt must be
completed, successful and unchanged, with the exact two-crate all-feature lib
no-run CargoJSON command, now including `--offline`. The current incremental
setting is recorded exactly as `profile default; environment unset`; this is a
build-context observation, not a weaker source or artifact check. Static ORT
archive042c9701, environmenta348c538 and native manifestaf6d1ec5 remain pinned.
Cargo must emit one successful finish, one exact static ORT rc10 link row and
one GPU-featured lib-test artifact per Inference/Retrieval. The complete native
source roster is reopened before and after copying.

Root's additive destination decision retains the native-emitted manifest locator:
create exactly one NEW Inference `.exe` leaf in the existing protected runtime
directory under the approved human USER_ROOT. Do not recopy or edit its DLLs,
manifest, producer, notices or two historical executables. Authenticate the whole
original directory census before copying, then require exactly the same objects
plus the new independently copied image. A new census is a new observation;
historical census identities are not rewritten. Retrieval and inventory use one
fresh direct child of the human-only ARTIFACT_ROOT. No source hard links, aliases,
reparse points or destination clobber are allowed.

Both original and destination images require PE64 x64 executable headers. Every
source is single-link and human-owned; full byte hash, size, file ID, mtime, owner
and SDDL are retained and rechecked. Destination IDs must be independent. Runtime
payloads permit only the existing human/System/Administrators/TrustedInstaller
write policy; inventory outputs retain the stricter human-only write policy.
The maintained Windows guard checks effective/default owner, current interactive
identity, output parents and inherited access before every creation, and audits
each new output before it is consumed. Caller must first enter the verified
same-human execution path; the helper does not switch accounts or elevate.

`airk.preserved-native-test-images/1` remains the consumed image packet shape.
Separate bindings retain actual Cargo rows, static inputs, complete original
runtime census, the sole new runtime entry, original/destination custody and
optional bounded opaque caller compile-context. The compile-context proves only
its file bytes; actual runtime admission must validate compiled manifest/static
identity separately. Failure leaves partial outputs and an explicit nonpass;
there is no overwrite, cleanup or unchanged retry.

CLI: `python -S -B scripts/preserve-cuda-test-images.py --receipt PATH
--receipt-sha256 SHA --log PATH --log-sha256 SHA --native-group SHA
--source-commit COMMIT --approved-script-sha256 SHA --guard-sha256 SHA
--runtime EXISTING_RUNTIME --runtime-census-sha256 SHA --inference-name NEW.exe
--output FRESH_INVENTORY_DIRECTORY`. Optional compile context requires both
`--compile-input-context PATH` and `--compile-input-context-sha256 SHA`.

The runtime-census hash is SHA256 of this owner's `runtime_census` result encoded
by `census_digest` (canonical sorted-key JSON with compact separators). Preparing
that read-only census dispatches no native work. Tests use literal/in-memory
fixtures; they do not qualify live CUDA artifacts.
Each runtime census retains a fresh full-byte hash and stat/file-ID observation
for every file. Its read-only ACL observations use one PowerShell process and the
maintained guard's bounded batch, with an original ten-second process deadline
and current-token checks for every metadata path. Owner SID, SDDL and every ACE
remain exact. Partial, duplicate, reordered or changed paths, metadata errors,
audit refusals and expiry fail closed without retry. Every file's canonical path,
stat and file ID, and the directory membership, are reobserved after the batch.
There is no policy cache across phases: the initial census and both complete
reopen censuses remain, as do both full native-source passes. Creation audits,
copy-only semantics and all non-runtime policy observations are unchanged.
The read-only census API is now `runtime_census(runtime, reviewed_guard_sha256)`.

## Explicit incremental final-graph preservation

The additive --incremental-finalgraph mode authenticates a fresh /5 environment
through its dedicated verifier and canonical /3 producer proof, not through
caller hashes alone. It binds the actual new aggregate, actual CargoJSON static
link row, fresh native manifest/static_core_build and producer bytes, and the
collector exported from each actual preserved image. A bounded reviewed source
roster authenticates verifier code before import; it supplements rather than
replaces revalidation of the producer chain. The legacy mode retains its exact
fixed environment/archive/manifest and validation behavior.

The packet carries static_graph_binding with the revalidated environment/proof,
aggregate, raw producer, manifest, verifier-source and Cargo link identities.
Graph plan preflight reopens those inputs and reruns dedicated verification.
Historical producer f9fac and old aggregate042c cannot authorize this mode.
All create-only copy, same-user ownership, unchanged-input and complete-runtime
census checks remain. No native image or model is executed by preservation.

New mode CLI adds --incremental-finalgraph --incremental-environment PATH
--incremental-environment-sha256 SHA --provenance-source-roster PATH
--provenance-source-roster-sha256 SHA --manifest-sha256 SHA. The source roster is
an exact path-to-SHA dictionary for PROVENANCE_OWNERS; paths are fixed maintained
owners, not caller-selected executable locations. The manifest is the reviewed
native-emitted airk-cuda-runtime.json in the actual runtime being extended.
verify_graph_binding reopens the same producer environment, actual CargoJSON,
raw producer, manifest, aggregate and image exports before and after preservation
and during graph plan preflight/final observation. No cached provenance result
can replace these reads. PE exports must resolve to executable nonforwarded code;
export presence alone does not qualify a model or prove native diagnostic success.

Graph execution passes its one original monotonic120s cutoff through preflight,
final provenance observation, the preserver, environment/5 and incremental/3
verifier. No graph call may substitute a new300s/600s verifier operation. Input
hashing and PE export-table reads check the same cutoff during streaming reads;
expired deep verification refuses before dispatch or final diagnostic completion.
A full parent recensus that cannot fit this bound is a readiness blocker, not
permission to widen it or claim that the graph operation passed.

The parent mirrors the native metadata bounds: fewer than64 attributes per node,
and exactly one element for readable scalar attribute types1,2,3. The exact
maintained provenance roster also includes verification/checkpoint_sections.py
and verification/materialized.py. Historical raw producer/metadata identities
remain unchanged; source introductions and current verifier pins are explicit.

## Explicit fresh current-toolchain preservation

Fresh preservation selects --fresh-finalgraph with --fresh-environment PATH,
--fresh-environment-sha256 SHA, --provenance-source-roster PATH,
--provenance-source-roster-sha256 SHA, --manifest-sha256 SHA and an explicit
finite positive --verification-seconds of at most 600. The fresh selector is
exclusive with incremental inputs. The existing receipt, log, source,
destination, guard and runtime-census arguments also apply.

A single monotonic deadline governs fresh provenance verification. The reviewed
source roster has exactly the fixed FRESH_PROVENANCE_OWNERS paths. The preserver
loads the fresh verifier's maintained Python sources from the authenticated
bytes. It runs the dedicated environment/6 verifier once before copy admission.
Pre-copy and post-copy checks reopen current source, environment, configure,
compile and aggregate document identities, the actual archive and native image
relationships under the same deadline. The existing complete source and runtime
copy custody checks still apply. Separate graph preparation may independently
use verify_graph_binding with its own supplied original preparation deadline.

The packet's private airk.private.cuda-fresh-finalgraph-image-binding/1 retains
the distinct original compile, configure and aggregate FilePins, both recipe
pins, the actual archive, its exact Cargo static link row, and both executable
collector exports. The native manifest must have fits empty, the original
fresh-compile.json producer leaf and exact provider DLL identities. The
manifest, staged producer and staged provider bytes remain under the existing
complete runtime custody. Existing environment/4 and /5 modes keep their
original paths and interpretation.

The maintained Cargo readiness receipt binds argv and its file inputs. It
does not attest the two compiled AIRK CUDA manifest and static-build environment
values. The optional caller compile-context remains a bounded opaque FilePin.
Actual native admission must establish the compiled values. This preservation
mode emits no graph run, activation or qualification claim.

## Fresh assembly image before the native manifest

Use --fresh-assembly with --fresh-environment PATH, --fresh-environment-sha256
SHA, --provenance-source-roster PATH, --provenance-source-roster-sha256 SHA and
the same --verification-seconds bound. This mode excludes both final-graph modes,
their incremental inputs, and --manifest-sha256. The original runtime census
must have neither airk-cuda-runtime.json nor airk-cuda-runtime.receipt.json. It
must include byte-identical copies of the fresh compiled producer at
fresh-compile.json and both exact same-build provider DLLs. The rest of the
approved runtime census stays intact.

The mode uses the same environment/6 verifier, current configure/compile/aggregate
pins, actual Cargo static link, PE and collector checks, and create-only copy
custody. It adds one Inference image to the staged runtime so the owned native
assembly selector can emit the manifest there later. The standard
airk.preserved-native-test-images/1 packet supplies the metadata dispatcher's
image, original build and source group. Its private static_assembly_binding
authenticates the pre-manifest inputs under
airk.private.cuda-fresh-assembly-image-binding/1. Graph preparation still
requires a later --fresh-finalgraph packet with the actual native manifest and
static_graph_binding. Assembly image preservation alone grants no native
execution, runtime admission or qualification.
