# Running process build observations

Owner: Supervisor runtime_metadata; Core owns the unchanged RuntimeBuild wire.
Host RuntimePair and Core SplitRuntimeMetadata own native pair identity.
C7 build receipts remain owned by scripts/split_receipts.py and split/contracts.

RuntimeBuild is a bounded path-free observation of the actual process source,
not executable, installation, signing, publication or qualification authority.
Missing or invalid evidence stays build=None with the existing metadata error.

The inventory reader accepts schema 1 and the current C7 split install
manifest. It reads the original C7 inventory, pair declaration and build receipt
from `runtime/` under a portable archive root or from the standalone program
root. Standalone packagers place the three original documents beside the
platform layout and include them in `payload-inventory.json`. Host resolves the
running service and CLI using the same standalone image paths as the install
record. The C7 inventory keeps its original native-relative keys when Windows
and Linux relocate the images into `service/` and `bin/`. The actual service
image hash and complete build receipt bytes must match that inventory. The legacy
observation bounds the inventory at 512 KiB, receipt at 16 KiB, profile at 32
bytes, and rustc at 2,048 bytes. The reader refuses unknown inventory and
receipt schemas.

The schema 3 build observation requires the recognized existing C7 top-level
shape, exact Source keys/files1..1_000_000 and original profile/rustc, full Core SplitRuntimeMetadata, exact
current version/OS/architecture and a declared debug/release/release-local
profile. Current C7 rustc must be nonempty and at most4096 Unicode characters,
with C0 controls refused except CR/LF/TAB, matching the existing writer.
All four report blocks are required JSON objects; their contents are opaque
sealed reports, never model/build/release qualification. The original receipt's full pair declaration must equal the actual
native Host-validated split pair metadata. Both pair metadata and CLI digest
must be inventory-bound; actual CLI must be an ordinary unlinked file and its
hash must equal that declaration. The actual running main hash is already
observed by the trusted process caller/cache and must equal the same pair;
this function does not independently rehash main or every other payload file.
Whole-inventory binding means the SHA of the complete original manifest bytes,
not installer-style full-payload qualification. Duplicate or unknown/missing C7 top-level, Source or pair metadata fields, legacy2
wrappers, foreign target/version, receipt/metadata/hash tampering and missing
CLI/source authority all refuse. Full C7 build/provenance/release validation
remains with its existing owner; opaque build reports are never qualification.
No receipt rewriting, projected schema1 or invented source authority is allowed.
Original-byte typed deserialization is mandatory: no Value-map roundtrip that
collapses duplicate source/runtime keys. The schema 3 checkpoint preflight uses
this SAME typed reader plus its existing complete payload hash pass; its old
schema1 path and refusal of previous split receipts stay unchanged.

Private fixtures gain only explicit preserve_pair_metadata=False by default.
The existing historical U93schema2 adapter remains byte-for-byte. It serves a
pair only while that pair's legacy single-image name is not its CLI image. In
every current pair that name is the CLI (`airk.exe`, `airk`,
`AIRK.app/Contents/MacOS/airk`), so the fixture stages the original pair on
Windows, Linux and macOS without the opt-in (12 December 2026). The
opt-in first bounds raw pair metadata4096/manifest512KiB/build16384 bytes before
its initial classifier, parsing or hashing. The schema3 fixture verifies the complete original pair and genuine C7build
receipt through the C7 owner and stages that ORIGINAL source directory. Its
inventory/runtime/build bytes are unchanged. Native U93 stage admits split metadata through `RuntimePair::validate_target`,
the final image digests and `read_installed_pair`. This fixture does not become modern I4 setup.

Strict native public control Health.source admission remains unchanged.
Null Health.build is retained and refused explicitly, never dereferenced or
accepted as a source match. A failed run retains StopComplete separately from
original process-handle exit observation; empty Job proof cannot invent a
missing handle wait. Failed historical records remain failed and immutable.

Regression scope includes the portable and standalone service/CLI placements
and the original C7 receipt hashes. Tampering with the service, CLI, inventory,
pair metadata or build receipt fails the observation.

Windows packaging extracts the placed model, images and receipts from the
compiled installer. It checks the extracted image and receipt hashes against
staging before calling the argument-free `observe-runtime-build` private role.
The role returns the same cached observation used by Health. Packaging compares
the full build projection and both the service and inventory identities. This
check uses the compiled standalone layout and requires no install operation,
existing control root or running service.
