# Explicit service bootstrap

An absence notification offers automatic installation, manual instructions and defer. Activation and absence detection do not download or execute payloads. Manual/defer make no network request. Unknown, stopped, damaged, incompatible or unverified installations are recovery states and refuse fresh installation. Only verified absence at the canonical discovery boundary can offer fresh setup. A contradictory CLI handshake and a pending setup attempt require recovery even if either reports absence. Workspace trust, user native-execution permission, supported local OS/architecture and no active setup are checked together before discovery and immediately before execution; every unmet prerequisite is reported without starting another operation.

Automatic choice discovers the official iokaio/airk release, checks compatible version/channel/target and its bounded installer metadata, and reviews version, target, default locations, skipped trust and predecessor-reset refusal before downloading executable bytes. Only a private verified installer can execute. The host checks its hash and platform signature again immediately before exact --silent, with closed stdin and no shell. Failure/cancellation reports recovery paths; process exit zero still requires fresh verified I4 discovery and native readiness. No PATH executable discovery, elevated prompt, hidden reset acknowledgement or automatic trust is added.

Controller tests prove decision ordering and refusal/cancellation handling. Actual host download/signature/process and installed journeys remain separate qualification requirements.

The controller exposes one typed prerequisite list for both admission and the
installer shell. An invocation presents every blocked row with its existing
recovery handler and a disabled automatic action; it does not discover, stage or
execute a release. Check again reads the current admission once and refreshes in
place. Once every row admits, Automatic remains a separate deliberate action.

Explicit Not now defers the offer for this extension window only; a reload may offer again, and old persisted deferral values are ignored. Setup remains discoverable. The window claims the Install command before the first await, and downloading never writes a pending mark. Immediately before launch, the installer checks trust, native execution and verified absence again. It refuses an existing mark, writes its own user-scoped mark and launches only if reading back the mark confirms ownership. Installer results can update only the mark for that attempt. VS Code's Memento reads and writes are not an atomic compare-and-set across windows. Another window may race a write or start after the final readback. The native per-user setup lock prevents both installers from changing the installation. A failed attempt may be cleared only after the exact structured marker proves a numeric process exit, a fresh discovery has read the current installation state, and that same marker is still present after the awaited read; older or changed marks remain. Clearing reports no success and starts no installation. A fresh check that verifies the service is ready may also end a recorded attempt, including the legacy `true` mark or an unproved attempt after manual installation. This requires that this window is not installing and that the same mark is present before and after the check. Other observations leave unproved attempts recorded. A verified ready outcome for the automatic installer requires installer exit zero, the fresh verified I4 candidate identity, the generated native setup-receipt summary with matching installation/operation IDs and closed successful status, and readiness. The failed outcome carries `installerExited` only from a numeric process exit returned by the existing installer adapter; an unknown, timed-out or output-limited process leaves it false. Later receipt or health failures cannot erase a proven exit. The full Core receipt remains opaque to TypeScript. These editor preferences are not native installation authority. Cancellation after admission never kills the native installer; bounded observation may report unknown while the native operation continues. Manual recovery remains available.

The editor shows the current prerequisite rows together. Only an action on a current row can dispatch its preassigned command. Checking again keeps automatic installation disabled until a fresh read succeeds and never launches setup by itself. Manual instructions stay available while the check is pending. The editor uses the same rows when an admission check refuses after consent; the typed admission is local to the extension and does not change native requests or receipts.

Network requests follow at most four redirects, with HTTPS only, no URL credentials and exact official GitHub repository paths or approved GitHub release-asset CDN path prefixes. Three pages of at most twenty releases bound discovery. Metadata, manifests, executable bytes and process output have separate bounds. Failed partial downloads are removed only if their originally created file identity is still present; recovery folders and process evidence remain.

## Installation-bound editor state

The window child and one-shots are bound to the full verified I4 identity,
including the canonical record digest. A record change retires the binding and
fences in-flight replies even if the install ID, image, and version match.
Before binding, the version and status observations must each confirm the
canonical install ID. A typed loss of service contact may establish stopped
only when the verified status probe is fenced to that same installation. The
harness discards old project rows and active scopes when the identity changes.
Saved selections also check the catalog namespace. Workbench editor-local
history and the VS Code MCP provider opt-in use the verified install ID.
Reopens and compatible harness updates still use that installation's history.
Unscoped legacy Workbench editor storage remains on disk outside the new store.
Native Workbench records use their own service store.

## Window reconnection

For a verified installation reporting stopped or a retryable status refusal, the window rechecks local readiness at most once every five seconds. The status check never starts AIRK Service. A retryable evidence-transport interruption also requests a status check. The window reconnects after external Start without reloading. Replacement notices, workspace trust and the native-execution gate still apply.

The Workbench window treats a typed restart and a service-missing response from an older CLI as retryable read interruptions. It retains the original CLI response and retry flag as diagnostic evidence. The completed Search result is bound to the verified installation, project, read scope and observed publication or member publication vector. Results without either publication identity are shown only for their completed request. A retry or interruption marks that result as previous until a fresh search succeeds. Installation and read scope changes clear results from the former owner. The window re-establishes its scope before the next read, and interruption alone never replays a search.

Management matches the verified status instance to the Admin session's I2
greeting. When they differ, it retires the old child and requires a fresh
greeting and authenticated health read before another lifecycle review.
Preparations belong to their original Admin owner. If the current Admin
session ended or its close could not be confirmed, an explicit Reconnect can
retire the fenced child and open a new session through the same verified path.
Reconnection authenticates and reads status. Any mutation requires a fresh
explicit request.

## Publisher provenance

Every automatic installer also requires a cryptographically verified Sigstore v0.3 DSSE SLSA v1 attestation for its exact asset name/hash. The pinned Apache-2.0 verifier 3.1.1 and pure JavaScript SnappyJS 0.7.0 are bundled with complete licenses; no GitHub CLI/Python/native addon is shipped. The static public-good trust root is exported through `gh attestation trusted-root` TUF verification at build preparation, embedded and source sealed. Runtime root downloads are forbidden. Verification requires certificate chain, SCT, Rekor and authenticated timestamp thresholds of one; GitHub private release-attestation roots without those logs are not accepted by this profile.

The signed issuer must be token.actions.githubusercontent.com and the signer workflow iokaio/airk/.github/workflows/github-release.yml at the approved main or feat/advanced-split ref. Certificate OIDs and the signed SLSA body independently bind GitHub-hosted runner, immutable repository ID 1418150478/owner 152147161, source commit and release run/attempt. The selected statement subject binds the installer bytes. Public GitHub attestations are fetched from the exact repository API with five-candidate and 2 MiB bounds; current compressed storage is restricted to tmaproduction.blob.core.windows.net/attestations/1418150478/... and decoded with a 2 MiB maximum. Unexpected storage or policy changes refuse to the manual path.

The separate public GitHub CLI fixture proves the real cryptographic library/roots and wrong-publisher refusal, not AIRK release qualification. A new AIRK published-byte installed journey must supply its actual matching attestation. See [GitHub's attestation identity requirements](https://docs.github.com/en/rest/orgs/attestations), [Sigstore verifier](https://github.com/sigstore/sigstore-js/tree/main/packages/verify) and the patched [3.1.1 advisory](https://github.com/sigstore/sigstore-js/security/advisories/GHSA-xgjw-pm74-86q4).

Mac automatic bootstrap additionally requires built-in `/usr/sbin/spctl --assess --type open --context context:primary-signature` to report a notarized Developer ID image before mounting or launching it. C10 codesign verification still binds AIRK's team. No Xcode tools are required and a local policy override without the notarized-source result does not qualify. See [Apple TN2206](https://developer.apple.com/library/archive/technotes/tn2206/) and [Apple notarization assessment](https://developer.apple.com/videos/play/wwdc2019/703/).

## Release bundle

Automatic installation validates the complete release /2 roster and the headless
installer declarations. Final packaging invokes `--verify-release-stdin` on the
captured bytes. Both release and provenance verification compare exact
deterministic source compilation and reject executable changes and added imports.
Installer signature, publisher, and native completion checks still apply.

The release scripts own every name that this code reads. The Linux portable
package is a tar.gz since 1.8.213 (`portable_artifact` in
`scripts/standalone-installer-contract.py`). Each packager declares where its
package holds the service and the command-line program. Discovery reads both
digests from the installer manifest, so a package without them is refused before
the review and before a download. The completion check compares the same digests
with the install record.

`installerRelease.test.ts` runs the whole path, from the release list to the
launched installer, on the release that `scripts/tests/official_release_fixture.py`
writes with the release scripts. Change a name there and the extension test
fails. Do not write a release for this test by hand.

`packages/vscode/scripts/check-published-install.cjs` runs the same path on a
published release and never starts an installer. Run it after a release is
published, with `--download` on each platform that can be reached.

## Proposed Workbench successor bootstrap

WB-4-SCORING proposes a successor bootstrap projection and release record
for the Workbench service. The VSIX verifies the supported bootstrap and
operation ranges, strict installer inventory, exact installer hash,
platform signatures/notarization, GitHub/Sigstore provenance and its
deterministically built bootstrap and UI bytes. The VSIX retains its single
`extension/out/help-manifest.json` entry for offline IDE Help and authenticated
published Help extraction. It reads optional scoring
capability from the authenticated installed service through the existing native
client paths. Render the service's typed scoring status. 1.9 scoring is CPU-only ([decision 86](../../../../../docs/campaigns/workbench-v2/decisions.md)). Service
capability drives UI availability. The service owns the scoring roster,
qualification, status,
acquisition and execution. Retain the full existing Publication /3 checks
and supported predecessor decode and trust routes. [Proposed service package
and bootstrap contract](../../../../../docs/campaigns/workbench-v2/scoring-contract.md#service-package-and-editor-bootstrap)

On a trusted local Windows activation with native execution enabled and a
verified installation, check this extension's global storage for the old
command wrapper. Use the installer's exact-byte ownership check and retire
a matching terminal PATH prepend after removing the wrapper.
[Shim ownership checks](../../../../../crates/airk-service/src/setup_role/CONTRACT.md#obsolete-vs-code-command-on-windows)
