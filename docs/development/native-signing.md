# Native signing and macOS handoff

Signing is opt-in and operates on a fresh copy under ignored `artifacts/`. It does not import certificates, export keys, change the original build or publish a package. `scripts/sign-native.py` only writes a success receipt after OS signature verification succeeds. The native packager accepts `--signed-dir` and re-verifies the signature, source binary digest, target, commit and dependency lock before including the signed copy.

Local Windows pair packaging uses the existing Artifact Signing adapter with
`sign-native.py --target x86_64-pc-windows-msvc --runtime-dir <tested-pair>
--local-artifact-signing --output <fresh-signed-directory>`. It retains the
existing `airk-native-signing-local/1` component receipts and
`airk-service-pair-signing-local/1` pair receipt with `provenance: local`.
`package-native.py` requires its own explicit `--local-artifact-signing` flag
with `--signed-dir` to consume that pair. Both owners verify the unchanged tested
source, complete roster, commit, lockfile and actual OS signatures, including
the pinned publisher, identity EKU and timestamp. The default hosted reader
continues refusing local receipts; local and hosted components cannot mix.
This produces an unpublished local candidate. Hosted release qualification,
installation journeys and publication retain their separate gates.

For a local installer from an already tested pair, the local driver also accepts:

```powershell
python scripts/build-local-service-installer.py --runtime-dir <tested-pair> --admin-inventory <sealed-admin-inventory.json> --iscc <verified-ISCC.exe>
```

The equivalent PowerShell flags are `-RuntimeDir`, `-AdminInventory` and `-Iscc`.
This mode consumes the exact tested model-free pair and sealed Admin inventory without rebuilding. It checks canonical build and install metadata, native imports and the complete staged inventory before assembling the installer. The receipt binds the input pair and the signed installer contents. The original pair remains unchanged.
`--force-build` retains the existing full local build path. Local receipts remain
local; the hosted standalone packager continues refusing them.

Local and hosted packaging use the exact Inno Setup 6.7.1 compiler from the
[data-only provisioner](../../scripts/inno-setup/README.md). The release receipt
binds the authenticated asset, detached signature, Authenticode signer, ISCC
and all 118 component files. The producer also verifies the 17 signed
components. It records the authentic `0.0.0.0` version resources as diagnostics.
Installer signing and installed qualification remain separate checks.

The public signing identities live in one reviewed file, `scripts/signing-identity.json` (schema `airk-signing-identity/1`): the Windows publisher, identity EKU and Azure Artifact Signing account and profile; the pinned local Artifact Signing client; and the Apple team, Developer ID name, leaf-certificate SHA-256 and the Neo keychain and notary profile names. It holds no secrets. `sign-native.py` loads it, refuses unknown or missing fields, and derives the hosted `AZURE_SIGNING` policy from it unchanged. Tests check that the hosted workflow inputs and the macOS script constants still equal the file.

## Current split runtime signing contract

The build receipt (schema 4) binds the `airksvc` service, the `airk` CLI and the sealed Admin assets. On Mac both images stay under `AIRK.app/Contents/MacOS/`. Sign the tested runtime through `--runtime-dir`. Release signing verifies both images and their enclosing app, including the Developer ID, team, hardened runtime and timestamp. It then notarizes and staples the app and reseals the complete external inventories. The payload includes the reviewed dependency notices. [Mac build guide](macos-build.md)

### Historical schema-1 layouts

Versions 1.8.8–1.8.13 carried an independently signed
`AIRK.app/Contents/MacOS/airk-launcher-image` alongside the main/helper and dynamic
inference library. Only that inventoried standalone image could be copied out;
the app-bound main depended on its resource envelope. Their signing and
verification checked the exact copied bytes, Developer ID/team/runtime/timestamp
and `--version` before recording `copied_launcher`. Earlier ad-hoc helper/library
load fixtures cover their own library-validation boundary, not modern static
inference. Historical universal-launcher publication/retirement uses its private
lock and exact image/pointer ownership; unknown bytes remain preserved during
migration. Those records and older inventories stay valid only for their
original inputs. See the [dated build guide](../history/reviews/macos-build-before-static-main-2026-11-07.md)
and [implementation ledger](../research/implementation-v190.md).

On Windows, provision a trusted code-signing identity in the current user's certificate store, then run:

```powershell
python scripts/sign-native.py --target x86_64-pc-windows-msvc --runtime-dir artifacts/runtime/x86_64-pc-windows-msvc --identity CERTIFICATE_THUMBPRINT --timestamp-url https://YOUR_RFC3161_SERVER --output artifacts/signed/windows-candidate
python scripts/package-native.py --target x86_64-pc-windows-msvc --signed-dir artifacts/signed/windows-candidate --output artifacts/native/windows-signed-candidate
```

`--signtool` may select the installed Windows SDK tool explicitly. Signing uses SHA-256 file and timestamp digests. Verification requires a valid Authenticode trust result, the exact requested signer and a timestamp. The [Microsoft SignTool reference](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool) describes the OS trust and timestamp checks.

The supplied Apple public certificate identifies `Developer ID Application: Ioka LLC (5PX7D99PXA)` and expires February 1, 2027. The certificate file contains no private key. The original Mac holds the matching private key; no certificate or key is copied into this repository. Inspect that Mac's signing identities with `security find-identity -v -p codesigning` and use AIRK’s separate `airk-notary` profile in its own signing keychain. Do not put credentials in command-line arguments or repository files.

After native tests/build on the Mac, choose its architecture and run:

```sh
python3 scripts/sign-native.py --target aarch64-apple-darwin \
  --runtime-dir artifacts/local/macos-1.8.14/runtime \
  --identity 'Developer ID Application: Ioka LLC (5PX7D99PXA)' \
  --team-id 5PX7D99PXA --notarize --keychain-profile airk-notary \
  --keychain "$HOME/Library/Keychains/airk-signing.keychain-db" \
  --output artifacts/signed/mac-arm64-candidate
python3 scripts/package-native.py --target aarch64-apple-darwin \
  --signed-dir artifacts/signed/mac-arm64-candidate \
  --output artifacts/native/mac-arm64-signed-candidate
```

For a standalone Mac candidate, use the tested lane from the Mac build guide. Once signing is released, run this from the clean, frozen checkout in Terminal on the target Mac or over SSH with a terminal allocated.

```sh
caffeinate -i /bin/sh scripts/sign-macos-installer-candidate.sh 1.10.4 "$lane"
```

Pass the reviewed release version and the lane holding its tested pair. The script verifies the pair's source, copies `$lane/runtime` into a fresh directory under `artifacts/`, and checks the app before unlocking the signing keychain. It displays the keychain's lock settings and requires at least one hour before auto-lock, or no timeout. It leaves the lock settings in place. `caffeinate -i` keeps the Mac awake during the waits for Apple, because sleep can lock the keychain. The completed candidate and SHA-256 checksums go under `artifacts/airk-<version>-signed-candidate-<target>/dmg/publish`. Use a native Intel host for the Intel candidate and its start check. [Mac build guide](macos-build.md#build-and-check-the-airk-110-runtime-on-mac-neo) · [Apple keychain command](https://github.com/apple-oss-distributions/Security/blob/main/SecurityTool/macOS/security.1)

Use `x86_64-apple-darwin` on the Intel native runner. The signer enables hardened runtime and a trusted timestamp, verifies the Developer ID certificate/team, and uploads only when `--notarize` is supplied. It waits for Apple's explicit `Accepted` result and records the submission ID. Modern runtime signing staples and validates the app ticket; a historical standalone CLI cannot carry a stapled app ticket. Neither outcome alone establishes offline extracted Gatekeeper acceptance. See [Apple's notarization workflow](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow).

Signing replaces any linker-generated ad-hoc signature on the fresh artifact copy, then verifies the Developer ID signature, team, hardened runtime and timestamp. The tested source executable remains unchanged; the receipt records both source and signed hashes.

For the November 2026 schema-1 build, the packaging step was to feed the resulting native `publish/` directory to `package-extension.py --native-dir ...`. Candidate payload hashes then cover the signed executable. Continue with [the macOS build guide](macos-build.md) and [1.8.14 release record](../releases/release-1.8.14.md), retaining actual logs for the final commit. Signing/notarization does not qualify installed services, remote editors or the oldest supported macOS version.

For 1.9 the signed native service/CLI pairs and universal UI-only VSIX are separate packages from the same signed rehearsal. [1.9.0 signing and publication](../releases/release-1.9.0.md#publication-2026-12-13)

The local AIRK keychain is `~/Library/Keychains/airk-signing.keychain-db`; its notary profile is `airk-notary`. It reuses the company’s Developer ID Application identity, with a separate keychain and profile from WritingForgePro. Unlock it in Keychain Access before signing. Its generated unlock password is kept in the login keychain as the generic-password item `airk-signing-keychain-password`, never in the repository.

## Manual GitHub-hosted signing

Both hosted Mac signing workflows use the same [ticket-network action](../../.github/actions/macos-ticket-network/action.yml) before signing on Apple Silicon and Intel. It applies the runner provider's temporary [UDP/443 workaround](https://github.com/actions/runner-images/issues/14924) so Apple ticket requests use HTTPS over TCP. The job-level rule also covers later ticket validation during signed native packaging. All Developer ID, timestamp, accepted-notarization, staple and package checks remain required. This hosted-runner workaround does not change a developer's local firewall or the signed payload.

The [GitHub release rehearsal](release-workflow.md#versioned-github-releases) also uses this Apple environment, signing the exact native pairs tested by its four-target candidate matrix. It requires accepted notarization for both architectures before any release is published.

[Signed macOS candidates](../../.github/workflows/macos-signing.yml) is a separate manual diagnostic for both architectures. Its output cannot stand in for the protected release rehearsal. Ordinary PR CI runs free feedback checks. Marketplace consumes the original release rehearsal's signed assembly after verifying the matching published GitHub assets. [Release handoff](release-workflow.md#build-manually)

Before dispatching, configure the repository environment **macos-signing** with a deployment branch policy allowing only the `main` branch (not tags), and these environment secrets:

| Secret | Value |
|---|---|
| `MACOS_CERTIFICATE_P12` | Single-line base64 of a password-encrypted PKCS#12 containing only the matching Developer ID Application certificate and private key |
| `MACOS_CERTIFICATE_PASSWORD` | Password protecting that PKCS#12 export |
| `APPLE_ID` | Apple account authorized to notarize for team `5PX7D99PXA` |
| `APPLE_APP_SPECIFIC_PASSWORD` | That account's app-specific password, validated against Apple's notary service |

The public `.cer` file cannot replace the PKCS#12 private key. Export the exact Developer ID Application identity through Keychain Access or the Security framework, rather than exporting every identity in the login keychain. Transfer values through GitHub's secret UI or `gh secret set --env macos-signing` using standard input; never paste secrets into commands, logs or repository files. Remove temporary exports after transfer. Rotate the certificate before its February 1, 2027 expiry. GitHub documents [certificate secrets and temporary runner keychains](https://docs.github.com/en/actions/how-tos/deploy/deploy-to-third-party-platforms/sign-xcode-applications).

The workflow exposes secrets only to [the CI signing helper](../../scripts/ci-macos-sign.py), after build/test steps finish. It uses a private directory under `RUNNER_TEMP`, a fresh random keychain password, and explicit `--keychain` selection. It also adds the temporary keychain to the user's search list for certificate-chain resolution, preserving the existing entries and restoring the original list when signing exits. Passwords reach `security` through standard input and `notarytool` through its password prompt. Credential-tool diagnostics are suppressed to prevent accidental disclosure. The helper clears secrets from child-process environments, validates the imported identity and notary credentials, requires notarization `Accepted`, and deletes the temporary keychain on success or failure. An additional always-run cleanup step handles an interrupted signer. No compiler cache or artifact contains the credentials.

### Verify the exact Mac signing certificate

Both hosted Mac signing callers use the post-sign gate in `ci-macos-sign.py`. For the current split pair it runs the signed service runtime self-test and the nested CLI's `--version` within the sealed app. The earlier standalone runtime uses the private `check-service-install.py` lifecycle check. The helper restores the keychain search list, deletes the temporary keychain and removes signing credentials before the probe. Failure blocks promotion.

The structured `post-sign-validation.json` sits beside `signing.json` and records the observed runtime gate. For AIRK 1.10.4 and later, standalone Mac release images include **Install AIRK**. It gets its own hardened Developer ID signature and stapled Apple ticket before packaging. The finished disk image has a separate signature and ticket. The job remounts the final image read-only after keychain cleanup and checks that the exact signed installer refuses the snapshot option. The installer manifest records both accepted tickets and the mounted checks.

After signing an AIRK 1.10.4 or later candidate, open its disk image in Finder and double-click **Install AIRK**. If macOS cannot verify the app, close the alert and obtain a fresh signed candidate. If the alert returns, stop and record the message. The Finder test and the installed service checks have their own evidence. [Signed Mac installer checklist](../testing/macos-installer.md)

CI intentionally creates a different temporary keychain file on each runner.
The reproducible check is the certificate and matching private-key identity,
not equality with Neo's keychain path. The working source pins this public leaf
certificate SHA-256 in `ci-macos-sign.py`:

```text
4260bd90b8623e45da6d67144a2bff4fd8fa0a8186c7281c0125e39877c3f5c1
```

That exact leaf, SHA-1 identity selector
`4d8496dcab73794378194d040d9177fb28a0f982`, and public key were observed on
Neo's signed 1.8.12 app/launcher and on the authenticated published 1.8.7 ARM
artifact from GitHub release run 41405017894. Historical artifact equality and
the environment secret's update timestamp support continuity; they do not
reveal or independently prove the present GitHub secret value.

The guard reads only public certificates from the imported temporary keychain,
requires one pinned leaf and its unambiguous valid private-key identity, then
passes the derived exact SHA-1 selector to `codesign`. Apple documents
[exact hash selection when identities share a name](https://developer.apple.com/documentation/xcode/creating-distribution-signed-code-for-the-mac).
The SHA-256 pin is the policy check; SHA-1 is Apple's identity selector. A same-name
certificate alone cannot satisfy the guard. Verification retains Developer ID,
team, hardened-runtime and timestamp requirements and adds the exact leaf
requirement for hash-selected identities.

After signing, the helper independently checks the public leaf SHA-256 on the
actual app and every signed component. It writes a public
`certificate-identity.json` beside `signing.json`, outside the signed runtime,
and prints the public fingerprints to the job log. A mismatch fails the step,
restores the original search list and removes the temporary keychain. This check
exports no private key and changes no signed payload or installer inventory.

The source guard does not prove a current hosted signing run has executed it.
The next authorized signing run must execute them to prove that its effective
`macos-signing/MACOS_CERTIFICATE_P12` import uses the pinned certificate and key
pair. Renewal or rotation requires a separately reviewed public fingerprint
change and the corresponding protected P12 update; a new certificate with the
same name or team must fail until reviewed. Do not bypass the pin during rotation.

Once the workflow change is merged to `main` and environment secrets are configured, use **Actions → Signed macOS candidates → Run workflow** on `main`. A failed signing or notarization step prevents candidate upload. Download `airk-signed-native-…` and `airk-signed-vsix-…` from that run; the native manifest includes the verified signature and Apple's submission ID. A local signing result does not establish that the hosted workflow has passed.

The environment, main-only deployment policy and four secrets were configured on 14 October 2026. See the [validation record](../history/validation.md) for the accepted local Apple Silicon notarization and hosted-run limitations.

## Hosted Windows signing through Azure

The GitHub release workflow uses Microsoft's pinned [Artifact Signing action](https://github.com/Azure/artifact-signing-action) with Azure CLI OIDC login. It reuses VCP's existing service configuration: endpoint `https://wus2.codesigning.azure.net`, account `ioka-llc-signing`, and certificate profile `WritingForgePro`. AIRK has its own environment/federation boundary; it does not copy VCP implementation or private key material.

Configure environment **native-signing** with exact deployment branch rules for `main` and `staging`, and with `AZURE_SIGNING_CLIENT_ID`, `AZURE_SIGNING_TENANT_ID` and `AZURE_SIGNING_SUBSCRIPTION_ID` as variables. The existing Azure application already has **Artifact Signing Certificate Profile Signer** on this exact profile. Add a separate federated credential for AIRK; no broader Azure role is needed. AIRK currently uses GitHub's immutable OIDC subject:

~~~text
issuer: https://token.actions.githubusercontent.com
subject: repo:iokaio@152147161/airk@1418150478:environment:native-signing
audience: api://AzureADTokenExchange
~~~

Read `repos/iokaio/airk/actions/oidc/customization/sub` before provisioning rather than assuming the older repository-name-only subject format. See [GitHub's OIDC reference](https://docs.github.com/en/actions/reference/security/oidc).

The Windows job creates a fresh executable copy, signs only that file with SHA-256 and an RFC3161 timestamp, then checks Authenticode trust, the exact `Ioka LLC` publisher subject, the profile's stable identity EKU and timestamp. The receipt binds the original tested digest, signed digest, commit, lock and observed certificate thumbprint. Repackaging repeats OS verification. Certificate rotation may change the thumbprint between builds; the publisher and identity EKU remain required. Failed authentication, signing or verification prevents publication. Azure login is cleared after signing; no Azure client secret or local certificate export is needed.

On 14 October 2026, AIRK's `native-signing` and `github-releases` environments were created with branch policies allowing `main`, the three Azure variables were configured, and `github-airk-native-signing` was added to the existing Azure application's federated credentials. Readback confirmed AIRK's immutable subject and VCP's existing entry. No Azure role was changed.

**AIRK 1.9 staging record.** The 2 December 2026 staging authorization adds only the exact `staging` branch rule to `native-signing`. The environment subject above identifies the same environment for both branches. The hosted Windows helper requires `workflow_dispatch` from the matching AIRK release workflow ref. The staging job signs the Windows service and client for qualification and retains the signed pair for that run. Decision 35 limits the Actions transfer to those AIRK executables, AIRK's own LICENSE and NOTICE, and compact receipts. The receipts identify the executable hashes and the embedded-model smoke result. Each upload has an exact file allowlist. The hosted signer verifies the same-attempt transfer digest, signs the two images, and renews the build and install receipts with the signed executable hashes.

For AIRK 1.10, the native build and install receipts bind the model-free pair, signed executables and packaged notices. Authenticode covers the service, CLI, Inno installer and uninstaller. The earlier release build and its [embedded CPU models](../archives/product/indexing/embedded-models.md) are part of the 1.9 record.
