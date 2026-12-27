# Protected PRs, GitHub downloads and extension release

The maintainer nominates one exact source commit for a release.
Qualify the source locally, merge it through the protected
checks, rehearse on the exact main commit and publish the approved signed
assembly. Keep main at the nominated SHA for both dispatches. A newer main
commit needs its own qualification and rehearsal. [Before a release PR](../../CONTRIBUTING.md#before-a-release-pr) · [CI and builds](ci-and-builds.md) · [1.10.3 release notes](../releases/release-1.10.3.md)

## Versioned GitHub Releases

1. Complete local Windows, WSL, Mac Neo, installed and manual qualification.
   Check the synchronized source version with
   `python scripts/release-version.py check --expected 1.10.3`. The source must include the reviewed product
   screenshots required by release preflight. Record the full 40-character
   SHA on protected main after its free checks pass.
2. Dispatch **GitHub release** from **main** with that `candidate_sha` and
   the intended channel. Leave `publish` **off** and `signed_run_id` empty.
   This is the signing rehearsal. It enters the existing restricted signing
   environments and produces a downloadable assembly. GitHub publication,
   Marketplace publication and site deployment require later steps.
3. Inspect all four native results and the assembled
   installer, portable, native and VSIX manifests. Keep the successful
   rehearsal run ID, assembly attempt, tag, channel and digests. The
   preflight refuses a stale SHA or a tag already in use for a new candidate.
4. Once the maintainer accepts that assembly, dispatch **GitHub release**
   from the same main SHA with `publish` **on**, the same channel and the
   rehearsal's numeric `signed_run_id`. The publisher verifies the original
   workflow, commit, successful assembly, GitHub artifact ID/digest, source
   receipts and release asset roster. It uploads the original bytes and reads
   back the asset digests before publishing. The published GitHub tag points
   at the nominated SHA. The downloads job verifies the tag and deploys Pages.
5. If Marketplace publication is authorized, use **Extension release** on
   the same source, with the same channel, version and **original rehearsal
   run ID**. It requires matching published GitHub assets before handing the
   exact target VSIXs to VSCE. The publication-only run has no assembled artifact.
   [Marketplace procedure](#build-manually)

For example, assign `SHA` and `REHEARSAL_ID` from the maintainer's recorded
inputs in a POSIX shell. Issue the second command only after reviewing the first
run and authorizing publication.

```sh
gh workflow run github-release.yml --ref main -f candidate_sha="$SHA" -f channel=stable -f publish=false
gh workflow run github-release.yml --ref main -f candidate_sha="$SHA" -f channel=stable -f publish=true -f signed_run_id="$REHEARSAL_ID"
```

The rehearsal runs four independent build/test jobs on standard Linux x64,
Windows x64, Apple Silicon and Intel macOS. Each builds the split pair once,
runs the local indexing and retrieval canary, then packages and uploads the tested payload. Install
lifecycle and abrupt-kill recovery run in local qualification only
([Before a release PR](../../CONTRIBUTING.md#before-a-release-pr)). The extension
job builds one platform-independent base extension, which is a build input and
is never published. Signing starts after all five jobs succeed. Each platform's
packaging job then builds the standalone installer from the verified pair, the
target VSIX around that installer, and the portable ZIP with the same pair and a
copy of that VSIX.
The release builds no container image (owner decision, 13 December 2026). [Workflow source](../../.github/workflows/github-release.yml)

## Standalone installers and artifact provenance

The Windows `native-signing` job authenticates via Azure OIDC. The
`macos-signing` jobs sign the nested images and app and notarize through
Apple. Each signer starts with the archived pair verified by GitHub ID and
digest and by the native source receipt. Linux packaging preserves its
unsigned native archive. From 1.9.201, stable and preview assembly verify the same
twelve packages: a VSIX, a standalone installer and a portable ZIP for each of the
four targets. Assembly also verifies the native ZIPs, screenshots, release notes,
manifests and checksums, and it refuses the whole set when one package is missing
or fails a check. It proves that the installer inside each VSIX is the published
installer and that the VSIX inside each ZIP is the published VSIX. It attests the
four VSIXs, the four installer packages and the portable assets. The
[package order and contents](../../installers/CONTRACT.md#three-packages-for-each-target-1100)
have one contract. The GitHub release publisher has its own `github-releases` environment.
[Native signing](native-signing.md) · [Artifact verification](../product/setup/release-verification.md#artifact-attestations)

On Windows, build each runtime in its final directory, run the probes there
and write the verified install inventory last. The release path never moves,
renames or deletes a newly written `airksvc.exe`, `airk.exe` or a directory
containing one as a publication step. Packagers read the final payload.
Signing restores an authenticated original and signs a separate copy. The
signed receipt binds both source and signed hashes. The runner retains the
working copies through teardown. On failure, the job logs the images' file
users and parent processes. In PR #85 run 49030501556 the hosted agent's
`provjobd.exe` held `airksvc.exe` during the former staging rename. Only a
hosted Windows rehearsal can prove the build, signing and upload path against
that observer. [Windows runtime publisher](../../scripts/build-service-runtime.py)

Start diagnosis with the failed step and its receipts. A signing or assembly
retry may reuse the complete build from the same run. The producer refuses
partial native or base extension sets from different attempts. After a native build failure,
correct the cause and start a fresh complete rehearsal when required. Limit
operator retries to one diagnosed retry within the release budget. A
publication retry revalidates the same signed rehearsal and resumes only a
matching draft or already-complete release. Conflicting assets, expired
artifacts, or changed source, channel or digest stop publication. The signed
assembly is retained for seven days. The download checks the exact versioned file set and the server digest. A full signed assembly gets one bounded bulk transfer. [Spending and capacity policy](ci-and-builds.md#repository-owner-spending-setup)

### Retry an incomplete publication

If a publication job failed before both destinations were complete, revalidate the original signed rehearsal and use the same assembly. Artifact names include the run attempt. A failed-job-only rerun may look for artifacts that only exist under the earlier attempt. If replay of the original run is needed, rerun the whole run with `gh run rerun <run-id>`. The 1.10.0 [publication record](../campaigns/trim/ledger.md#airk-1100-is-published-24-december-generations-30-and-31) records that recovery.

Once the version is public on GitHub and Marketplace, a new `publish=true` dispatch can open a PR for the next patch. If the only incomplete job is website deployment, rerun **Downloads page**.

## Downloads website

The [Downloads page workflow](../../.github/workflows/downloads.yml) publishes AIRK's own GitHub Pages site at **https://airk.ioka.io/**. It uses [the page template](../../site/index.html), local CSS and SVG assets, [a local platform hint](../../site/download-platform.js) and [the static builder](../../scripts/build-downloads.py). No visitor-side API calls, third-party scripts, external fonts or website runtime are needed.

The page shows the latest published release with the twelve-package set (1.9.201 or later) in each channel, with stable first. Until such a release is public, a deployment from `main` stops and the earlier page stays online. For each platform it links to the VSIX, the installer and the portable ZIP, plus the developer payloads, records, release notes, checksums and the installation guide. The package links name the system and architecture. The local script can highlight the Windows or Linux card, or both Mac cards, based on the browser's platform. Every card and the Mac processor instructions are available without scripts. Pages requires all three public release PNGs and checks their URLs, sizes and GitHub SHA-256 digests. A publication-triggered refresh uses the PNGs from the exact published tag, including when a stable release is already featured. An independent refresh uses the latest stable release if available. The page builds Product Help from the verified Windows VSIX. All four hold the same Help, because assembly compares each with the one tested base extension. Source previews can show placeholders while captures are pending. A missing verified release, malformed asset or failed download stops deployment and keeps the previous page.

Once that release is public, website changes on `main` deploy automatically. For an independent refresh use **Actions → Downloads page → Run workflow → main**. Each successful **GitHub release** publication calls the same workflow explicitly; it does not depend on a `release` event from `GITHUB_TOKEN` starting another workflow. If only website deployment fails after a release is public, rerun **Downloads page**, not the full signed release. Retracted/deleted releases require a manual page refresh.

Only the generated page, its stylesheet, icon and platform script, the screenshots and the published Help are uploaded from `artifacts/downloads-site`. The checkout, native packages, private indexes and local review artifacts are never the Pages artifact. The `github-pages` environment allows only the `main` branch. Its deployment job receives `pages: write` and `id-token: write`.

### Domain configuration

On 14 October 2026, AIRK's GitHub Pages configuration was created with **GitHub Actions** as the source and **airk.ioka.io** as its custom domain. The owner added the following DNS record, verified at the authoritative nameserver:

| DNS type | Host | Value | TTL |
|---|---|---|---|
| CNAME | `airk` | `iokaio.github.io` | 1 hour |

VCP's `downloads.ioka.io` record and Pages configuration stay separate. Both subdomains point to GitHub's shared host; each repository's custom-domain setting selects its site. A `CNAME` file in the uploaded artifact does not configure a domain for an Actions-based deployment. GitHub documents the [subdomain setup](https://docs.github.com/en/pages/configuring-a-custom-domain-for-your-github-pages-site/managing-a-custom-domain-for-your-github-pages-site#configuring-a-subdomain).

GitHub must issue the certificate before **Enforce HTTPS** can be enabled in [AIRK's Pages settings](https://github.com/iokaio/airk/settings/pages). Domain setup alone does not deploy the page: the workflow must be merged and run. This page and GitHub Releases are separate from Visual Studio Marketplace publication.

### Local preview

With GitHub CLI authenticated, Python 3.11+ can build from the public release catalog:

~~~console
python scripts/build-downloads.py
python -m http.server 8765 --bind 127.0.0.1 --directory artifacts/downloads-site
~~~

Open `http://127.0.0.1:8765/`. The output directory must be new; use `--output artifacts/downloads-preview-2` for a subsequent build. For an offline preview, `--catalog <path>` accepts a saved GitHub releases array; an empty array renders the pending-download state.

## Main branch protection

The live [AIRK main ruleset](https://github.com/iokaio/airk/rules/25054101) was enabled on 13 October 2026. Its desired configuration is [.github/main-ruleset.json](../../.github/main-ruleset.json). Protection is a GitHub setting; committing JSON alone does not enable it.

The comparison found Munarium using classic branch protection and VCP using a ruleset. Both require PRs without a mandatory approving-review count. AIRK adopts Munarium's stricter settings and VCP's explicit empty bypass list:

- Every main change goes through a PR, including administrator changes; no bypass actor is configured.
- No force pushes or branch deletion; merge history must be linear (squash/rebase).
- Resolve review conversations; stale reviews are dismissed after new pushes. The minimum approval count remains **zero**, matching both repositories.
- The branch must be current and pass GitHub Actions **Required checks** and **signed-off**. AIRK's stable required gate verifies the exact jobs selected by the complete-diff classifier; these names deliberately replace the other repositories' product-specific check names.

The [DCO workflow](../../.github/workflows/dco.yml) checks every PR commit author for a matching final `Signed-off-by` trailer and rejects any `Co-authored-by` trailer, including agent attributions. The real contributor supplies the sign-off. CI does not create signatures, mutate identity or waive them. Large PRs beyond GitHub's complete commit response are rejected for manual restructuring.

Keep the two required check names stable. An authorized repository-settings change is required to change the live rule.

## Build manually

The GitHub rehearsal and publication commands above own the distributable
build. For Marketplace, use the original rehearsal run ID and the version
and channel recorded by that assembly. An authorized maintainer can first
stage and verify the four target VSIXs without publishing.

```sh
gh workflow run extension-release.yml --ref main -f version=1.10.3 -f channel=stable -f signed_run_id="$REHEARSAL_ID" -f publish=false
```

After GitHub publication, use the same inputs with `-f publish=true` when
Marketplace publication is authorized. The Marketplace job verifies the
signed assembly's workflow, commit, attempt, server digest and version. It
compares every published GitHub asset and the release README's screenshot
URLs before publishing the assembled VSIXs. A missing or expired rehearsal,
or conflicting catalog, stops publication. [Extension workflow](../../.github/workflows/extension-release.yml)

## Configure publication once

The repository's `vscode-marketplace` environment is restricted to the `main` branch. Only the publishing and explicit identity-verification jobs receive `id-token: write`; build jobs have read-only repository access. No Marketplace credentials or signing secrets are consumed during ordinary CI.

Publication uses GitHub OIDC to authenticate a dedicated Microsoft Entra application, then VSCE's `azureCredential` mode to obtain a short-lived Azure DevOps access token. It does not use a client secret or PAT fallback. Direct Marketplace `--oidc` is not used: a [VSCE maintainer confirmed on 5 October 2026](https://github.com/microsoft/vscode-vsce/issues/1275#issuecomment-5990771209) that Marketplace backend support was incomplete despite its README. The pinned VSCE version remains unchanged; its Entra authentication is independent of that exchange endpoint.

An authorized owner provisions the following identity and membership before publication:

1. In Microsoft Entra **App registrations**, register a single-tenant application named `airk-marketplace-publisher`. No redirect URI or client secret is needed. Record its Application (client) ID and Directory (tenant) ID.
2. Under **Certificates & secrets → Federated credentials → Add credential → Other issuer**, set **Issuer** to `https://token.actions.githubusercontent.com`. Select **Explicit subject identifier** and set **Value** to `repo:iokaio@152147161/airk@1418150478:environment:vscode-marketplace`. Set **Name** to `airk-marketplace-main` and leave **Audience** as `api://AzureADTokenExchange`. This is AIRK's immutable GitHub subject, verified through the repository OIDC customization API; do not replace it with the older name-only format. [Entra federation documentation](https://learn.microsoft.com/en-us/entra/workload-id/workload-identity-federation-create-trust#other-identity-providers) describes the fields.
3. In GitHub's **vscode-marketplace** environment, set variables `AZURE_MARKETPLACE_CLIENT_ID` and `AZURE_MARKETPLACE_TENANT_ID` to those IDs. The login uses `allow-no-subscriptions: true`; this identity needs Marketplace membership, not an Azure resource role.
4. Dispatch **Extension release** on **main**, enter the checked-in version, enable **verify_identity**, and leave **publish** disabled. This mode skips builds and publication. It authenticates through Entra and reports only the Marketplace profile ID in the job log and summary. It does not prove publisher membership.
5. Add that profile ID as a member of Marketplace publisher **iokaio** with the **Contributor** role. Use the returned profile ID, not the application's client or object ID. Microsoft's [service-principal publishing instructions](https://learn.microsoft.com/en-us/azure/devops/extend/publish/command-line?view=azure-devops#publish-with-a-microsoft-entra-token) document the profile lookup and publisher membership.

Identity verification and publication cannot be enabled together. GitHub's environment restriction and workflow preflight enforce main-only identity access. Azure login cleans up its session after each job. Do not put credentials in workflow inputs, logs or source. These distribution identities are separate from AIRK's runtime, which does not require an account.

## Publish deliberately

After the checklist and candidate review, an authorized maintainer dispatches the workflow on `main` with `publish` true. The workflow verifies the exact signed release and stages its four target VSIXs. VSCE publishes those verified bytes, one package for each platform.

Selecting a publication channel and dispatching with publish enabled is the publication action. Adding this workflow does not publish an extension, create a GitHub Release, tag a version or push repository code. Entra federation and publisher membership, signing and notarization are independent prerequisites where required by the release policy.

If an upload is interrupted, retain the signed receipt and check which packages Marketplace serves before resuming the original run.

After the upload job succeeds, **Verify Marketplace downloads** fetches and
authenticates the signed assembly again using read permissions. It checks every
30 seconds for up to 30 minutes and logs the platforms it still needs to verify.
Missing listings and package downloads may appear during the wait. The check
also retries temporary network errors, non-JSON lookup responses and cut
downloads. At the deadline it names the unverified packages and the last read
error, if any. A wrong channel, mismatched payload, certificate error or
HTTP 403 fails immediately.

When only **Verify Marketplace downloads** fails, re-run that job in the
original run with **Re-run failed jobs**. GitHub keeps the successful
preflight's artifact name, so the check can fetch the same signed producer
record from the earlier attempt. The upload keeps its successful result.
The signed producer record and its referenced artifacts must still be available.
Use **Re-run failed jobs** each time. **Re-run all jobs** can finish green
without comparing any packages if preflight finds all four already listed.
In that case preflight warns that the run compared no Marketplace packages.
[Re-running workflows and jobs](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs)
