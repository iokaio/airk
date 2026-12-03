# Protected PRs, GitHub downloads and extension release

The current implementation version is **1.8.14**, unpublished and still under
qualification; see [the working record](releases/release-1.8.14.md). To check a
published package, follow [release verification](release-verification.md).
Earlier version-specific build and qualification records retain their original scope.

For current behavior and upgrade guidance, see the [1.8.14 working record](releases/release-1.8.14.md) and [versioning process](versioning.md). The [1.8.12 working-build record](releases/release-1.8.12.md), [1.3.2 release notes](releases/release-1.3.2.md) and [1.3.0 release notes](releases/release-1.3.0.md) retain historical behavior. The [1.2.2 semantic indexing fix](releases/release-1.2.2.md) updated both the bundled helper and extension. The [October 17 release summary](releases/releases-2026-10-17.md) records earlier 1.1 releases. Documentation changes alone do not dispatch these workflows.

## Standalone installers and artifact provenance (in progress)

Standalone installer support is implemented in source for the authenticated
GitHub release asset set, for native CLI/MCP use without VS Code. Installers
contain no VSIX or extension.
Windows retains Azure Artifact Signing; macOS retains Developer ID Application
signing and accepted notarization. Linux has no native OS installer signature;
its planned GitHub artifact attestation authenticates workflow provenance.
GitHub-hosted VSIX files will also receive attestations. Marketplace continues
using Microsoft's automatic extension signing, separate from native OS signing.

Contract checks passed with mocked platform tools; actual installer builds,
signing, attestation generation and installed acceptance remain pending.
Published assets, website links and the version asset catalog must
remain pending until the release pipeline publishes and verifies the exact
artifacts. No signed or attested installer is claimed by these documentation
changes. See [standalone onboarding](agent-integration.md#standalone-onboarding-without-vs-code)
and [artifact verification](release-verification.md#artifact-attestations).

Marketplace and GitHub publication are separately authorized manual actions; Marketplace now requires matching published GitHub assets first. A merge starts CI and eligible validation/site jobs; it does not publish either destination. To release GitHub downloads without Marketplace publication, dispatch only **GitHub release**. Its `publish` input controls GitHub downloads, not Marketplace.

Normal release promotion authenticates the producer at preflight and immediately before publication. Read-only GitHub API calls and downloads retry recognized transient HTTP/network failures up to four attempts within 90 seconds, truncating partial downloads before retry. Digest/provenance failures, malformed JSON, authorization errors and permanent failures are not retried. Create/upload/publish mutations are not automatically replayed.

## Versioned GitHub Releases

The [GitHub release workflow](../.github/workflows/github-release.yml) promotes tested main CI binaries, signs and prepares downloads on GitHub-hosted machines. Run **Actions → GitHub release → Run workflow** on **main**, choose **stable** (the default), and enable **publish** to publish the verified downloads. Leave publish disabled for a promotion/signing rehearsal with downloadable Actions artifacts.

Changes to the release workflow or its release/signing contracts on `main` also run a short validation job without signing credentials. This explicit push event registers and validates the workflow independently of manual dispatch. Push runs skip release preflight and all dependent build, signing, publication and deployment jobs; those remain available only through manual dispatch.

New release tags match the checked-in package version, with no workflow build suffix. This branch keeps 1.8.12 unpublished for manual testing; its planned release tag is **`v1.9.0`** after source promotion and fresh qualification. Cargo, the extension and both lockfiles must agree. Workflow run IDs/attempts stay in provenance records, not public version names. Existing `-build.N` releases remain supported by tag validation and the downloads page; they are never renamed or overwritten.

Both manual release workflows check Marketplace and GitHub before promotion when **publish** is enabled:

| Checked-in version state | Result |
|---|---|
| Unused, including a manual increment | Publish that exact version; no automatic bump |
| Published only in the other destination | Finish this version in the requested destination |
| Already published in the requested destination only | Skip duplicate publication; finish the other workflow |
| All four Marketplace platforms and a complete GitHub release exist | Prepare the next unused patch in a draft version PR; do not publish |
| Retry of a completed release run | Skip; never allocate another version on a rerun |
| API failure, conflicting channel or incomplete GitHub asset set | Fail for inspection; never interpret an unavailable catalog as an unused version |

The fallback selects a patch unused in either catalog or existing tags, including draft reservations. Ordinary CI, identity checks and rehearsals never bump versions or create PRs. Both release workflows share a publication concurrency group. A newer main commit stops PR creation so a maintainer's manual increment takes precedence.

The version PR updates Cargo/extension manifests and lockfiles on `release/version-<version>`, reuses an existing open PR, and never pushes directly to protected main. Enable **Settings → Actions → General → Allow GitHub Actions to create and approve pull requests** for this fallback. Only its dedicated job receives `contents: write` and `pull-requests: write`; it does not approve or merge the PR. A maintainer must review the generated patch and replace the automation commit with their own authorized signed-off commit before merging. No human DCO certification is fabricated. GitHub can require approval before running workflows for a PR created using `GITHUB_TOKEN`; see [GitHub token behavior](https://docs.github.com/en/actions/concepts/security/github_token). After merge and successful main CI, dispatch the release workflows using the new version. The job summary links the PR and explicitly says publication is waiting.

For a partial Marketplace upload, the publisher downloads the already-published platforms and compares their extension payloads with the verified candidate. Only absent platforms are uploaded; mismatched content fails rather than mixing builds. After upload, a separate readback verifies all four served platform packages for the selected version/channel against the authenticated signed-package receipts. It uses the same complete `extension/*` digest comparison, allowing Marketplace signature metadata outside that payload. Only missing catalog entries or package HTTP 404 responses wait for propagation: at most seven observations with ten-second waits, a 180-second request-admission and streaming deadline, and requests capped at twenty seconds (an in-flight read can finish after the deadline). Payload, channel, authorization and other download failures stop immediately. A successful publisher upload alone therefore does not make this workflow pass. Keep the original rehearsal for retries. A matching retained GitHub draft must be resumed through its original run's failed publish job.

Use **Re-run failed jobs** after a signing, assembly or publication failure. Successful signing outputs remain scoped to the same release run, while all original binaries remain bound to one authenticated producer run/attempt. A publishing retry selects the newest successfully assembled bundle from that same release run, including an earlier attempt. It checks existing draft identity and every present digest before uploading only missing files. An already published, complete matching release is an idempotent success. A conflicting or unexpected asset fails closed for inspection.

Before dispatching, wait for successful **CI** on the exact main commit. Leave `candidate_run_id` empty to select successful main push CI. If the candidate has expired or is missing, dispatch **CI** on that commit (optionally `fresh_build` for cold qualification), then supply its successful manual run ID. A failed CI attempt must be rerun completely to produce a complete single-attempt candidate set. PR artifacts are eligible only through a promotion record that the main push CI run on the exact commit uploaded; different commits and unpromoted PR runs are never eligible, and no automatic rebuild occurs in a release job.

The workflow:

1. Authenticates the exact main CI workflow, repository, event, commit, successful jobs and run attempt. A complete main build supplies all eight artifacts itself (`airk-ci-producer/1`). A promoted main run supplies the two macOS Intel artifacts and a promotion record (`airk-ci-producer/2`). The workflow then re-authenticates the recorded same-repository PR run: its final head, successful PR jobs, attempt, and the immutable IDs and digests of its six Linux/Windows/Apple Silicon artifacts. It records every artifact ID and server digest in a producer record. Receipts from the PR's merge ref pass verification only when their recorded Git tree equals the main commit's tree; signing receipts, VSIX packaging, the tag and the release notes stay bound to the main commit.
2. Downloads pinned native and VSIX candidates by artifact ID, verifies their server digests and checks the producer record locally. Platform jobs verify source/tree, locks, complete payloads and checksums before signing. They emit small source receipts bound to the pinned producer and original native manifest. Assembly authenticates the IDs, same-run origin and server digests of its complete twelve-artifact input set (signed/native packages, VSIXs and source receipts), instead of downloading all original native ZIPs again. Intermediate jobs do not repeat live CI-job enumeration.
3. Signs Windows through Ioka's Azure Artifact Signing account/profile and signs/notarizes both Mac architectures through the existing Apple environment. Native packaging retains CI compiler/build metadata, rechecks the OS signature and runs the packaged runtime self-test. VSIX promotion retains CI's compiled extension files and replaces only the native subtree. Linux ZIP/VSIX packages remain byte-identical when the requested channel matches; another channel changes only VSIX channel metadata and the corresponding receipt. Normal release jobs do not install Node, compile TypeScript or fetch Rust dependencies. The pinned 1.4.4 repair retains its historical packaging path.
4. Verifies all four native/VSIX pairs, including accepted Apple notarization, Azure identity, clean checkout and binding to the verified source receipts/original tested binaries. It stages only the eight packages, eight uniquely named manifests, release record, notes and combined SHA256SUMS. Source receipts are Actions artifacts and are not public release assets.
5. With publish enabled, fully reauthenticates the exact producer once more to reject changed attempts/artifact identities, then creates a draft at the exact source commit, uploads those files, finds the draft through the paginated release list, and compares GitHub's asset digests against the local bundle. It verifies and publishes by the same release ID because GitHub's release-by-tag endpoint only returns published releases. Preview releases are marked prerelease; stable releases are marked latest. An upload/verification failure leaves the draft unpublished, and a retry resumes only an identical draft or a verified subset of its expected assets.
6. After successful publication, invokes the downloads page workflow to refresh the public website. A build/signing rehearsal does not deploy the site.

Split versions (`1.8.24` and later, `scripts/split_receipts.py`) change the catalog, not the order. The producer supplies four native pair candidates (`airksvc` and `airk`) and one universal VSIX (`airk-vsix-universal-<source>-<run>-<attempt>`); a promoted main run adds only its macOS Intel pair. Platform jobs write source receipts over the pair alone, sign and package only the pair, and Linux packaging promotes the one universal VSIX (`promote-vsix.py channel`). Assembly authenticates nine same-run inputs, compares the release VSIX with the producer's tested one, and stages the pair ZIPs, native manifests, installers and one `airk-<version>.vsix` with its manifest. Marketplace publication copies only that VSIX. Pair signing, the service installer, `verify-published-release.py` and the downloads page do not implement the split catalog yet, so a hosted split release has not been run.

Published assets live on [AIRK's GitHub Releases page](https://github.com/iokaio/airk/releases). They are release downloads, independent of the seven-day Actions artifact retention. The [downloads website](#downloads-website) provides an overview and direct links to those same files. This workflow does not publish to Visual Studio Marketplace. The Marketplace workflow below remains separate and reuses these exact verified signed VSIX packages in the same channel.

The **native-signing** and **github-releases** environments must allow only the `main` branch, not tags. Windows uses the same Azure signing service as VCP: account `ioka-llc-signing`, profile `WritingForgePro`, endpoint `https://wus2.codesigning.azure.net`. Its Azure application needs AIRK-specific GitHub federation, with `AZURE_SIGNING_CLIENT_ID`, `AZURE_SIGNING_TENANT_ID` and `AZURE_SIGNING_SUBSCRIPTION_ID` set as **native-signing environment variables**. No client secret is used. The existing **macos-signing** environment supplies the Apple secrets; see [native signing](native-signing.md).

Only signing and Pages deployment jobs receive OIDC permission, and only the release publishing job receives repository content write permission. The website deployment receives Pages write permission. Neither ordinary PR CI nor the build jobs receive signing credentials. Release assembly and contract tests require Python 3.11+, matching the pinned hosted Python.

GitHub documents [release creation and draft uploads](https://cli.github.com/manual/gh_release_create). Review the installed editor, supported host matrix and dependency notices for this candidate alongside the [1.2 qualification record](history/indexingenhancements.md#final-12-qualification). A successful workflow establishes its recorded checks, not completion of every manual review.

## Pinned 1.4.4 release-tool repair

The `repair_1_4_4` input on **GitHub release** is an explicit one-release exception. It accepts only stable version 1.4.4, source commit `3c64111b445821cf8db36e2545042c1ee1cb6fcc` and successful main CI `40369075574`, attempt 1. The native runtime source identity is pinned to `2c12276e161cf04ee52765086159cbc21e595c7386c705507392ec30db901000` (664 files). This repairs the Mac release verifier after the original full native/container/contract CI succeeded; it does not qualify another build or version.

The [repair adapter](../scripts/release-1.4.4-repair.py) verifies that the reviewed tooling commit descends from that source, has a clean checkout, and changes only its exact release-tool/test/document allowlist. It rejects runtime, extension, dependency, compiler, signing-script, packaging-script and unrelated changes. It reauthenticates all eight original artifacts and their immutable IDs/digests. Signing/VSIX packaging run from a separate clean original-source checkout under ignored `artifacts/repair-source`; corrected release verification runs from the tooling checkout. `GITHUB_SHA` retains the real tooling revision. Native/VSIX receipts and the `v1.4.4` tag retain the tested source revision, while `release.json` records both identities and the repair evidence. Publication rechecks that evidence; retries retain the same source, tooling run and original producer.

After the corrective PR and quick/four-host contract gates pass, dispatch the existing workflow on protected **main**, with `channel=stable`, `repair_1_4_4=true` and the authorized `publish` choice. Leave `candidate_run_id` empty or supply only the pinned run. This runs signing, notarization and packaging without native compilation. For a failure, inspect it and rerun the failed jobs of that same release run. Do not relabel artifacts, override environment identity or select another source. The existing Marketplace rehearsal/promotion for the original commit remains separate.

The ordinary workflow defaults to `repair_1_4_4=false` and still requires exact-main CI. Version 1.4.5 or any non-allowlisted change disables the repair's contracts-only CI shortcut and is refused by repair publication. Remove the one-release adapter and CI exception after 1.4.4.

## Downloads website

The [Downloads page workflow](../.github/workflows/downloads.yml) publishes AIRK's own GitHub Pages site at **https://airk.ioka.io/**. It uses [the page template](../site/index.html), local CSS/SVG assets and [the static builder](../scripts/build-downloads.py). No visitor-side API calls, third-party scripts, external fonts or website runtime are needed.

The page describes AIRK, explains VSIX installation, and offers the most recently published numbered release in each channel: stable first, then preview. It links directly to each platform's extension and native CLI package, release notes, checksums and build record. Downloads remain in `iokaio/airk` GitHub Releases. The generator ignores drafts and unrelated tag formats, checks the complete expected asset set and direct AIRK download URLs, and refuses malformed/incomplete numbered releases. API failures stop deployment and retain the previous page. Before the first published release, the page shows an explicit pending-download state with source/build instructions.

After these changes are merged to `main`, website changes deploy automatically. For an independent refresh use **Actions → Downloads page → Run workflow → main**. Each successful **GitHub release** publication calls the same workflow explicitly; it does not depend on a `release` event from `GITHUB_TOKEN` starting another workflow. If only website deployment fails after a release is public, rerun **Downloads page**, not the full signed release. Retracted/deleted releases require a manual page refresh.

Only the three generated page files are uploaded from `artifacts/downloads-site`. The checkout, native packages, private indexes and local review artifacts are never the Pages artifact. The `github-pages` environment allows only the `main` branch. Its deployment job receives `pages: write` and `id-token: write`.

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

The live [AIRK main ruleset](https://github.com/iokaio/airk/rules/25054101) was enabled on 13 October 2026. Its desired configuration is [.github/main-ruleset.json](../.github/main-ruleset.json). Protection is a GitHub setting; committing JSON alone does not enable it.

The comparison found Munarium using classic branch protection and VCP using a ruleset. Both require PRs without a mandatory approving-review count. AIRK adopts Munarium's stricter settings and VCP's explicit empty bypass list:

- Every main change goes through a PR, including administrator changes; no bypass actor is configured.
- No force pushes or branch deletion; merge history must be linear (squash/rebase).
- Resolve review conversations; stale reviews are dismissed after new pushes. The minimum approval count remains **zero**, matching both repositories.
- The branch must be current and pass GitHub Actions **Required checks** and **signed-off**. AIRK's stable required gate verifies the exact jobs selected by the complete-diff classifier; these names deliberately replace the other repositories' product-specific check names.

The [DCO workflow](../.github/workflows/dco.yml) checks every PR commit author for a matching final `Signed-off-by` trailer and rejects any `Co-authored-by` trailer, including agent attributions. The real contributor supplies the sign-off. CI does not create signatures, mutate identity or waive them. Large PRs beyond GitHub's complete commit response are rejected for manual restructuring.

The new required check names become available when a PR runs these workflow changes. Until then, a PR without them will remain blocked rather than weakening protection. Changing/removing a gate requires updating both the workflow and live rule through an authorized repository-settings change.

## Build manually

The working source is 1.8.8 for manual testing toward 1.9.0. The procedure below
is for a separately authorized release after promotion and qualification; it
does not authorize dispatching or publishing the working build.

First run **GitHub release** on protected `main` for the exact tested source and
chosen channel. That workflow authenticates the CI producer, signs the native
payloads and assembles the complete native/VSIX bundle. A non-publishing run can
rehearse signing and packaging. Keep its run ID and exact assembly artifact.

Then run **Extension release** on that same `main` commit, supplying the canonical
GitHub release's numeric run ID as **signed_run_id**, the exact checked-in version
and the same channel. Leave `publish` false for rehearsal. Marketplace no longer
rebuilds TypeScript, regenerates VSIXs or selects unsigned CI native packages.
It authenticates the signed assembly's workflow, commit, successful job, attempt,
artifact ID and server digest; validates the complete native/VSIX provenance; and
copies the exact signed producer's VSIX and manifest bytes.

For final publication, **publish GitHub first**, then select that successful
published producer in Extension release and enable `publish`. The Marketplace
job requires the matching GitHub tag/channel/commit and exact complete asset
digests, including `release.json`, before granting packages to VSCE. An unpublished
signing rehearsal can qualify a Marketplace rehearsal but cannot be published
directly to Marketplace. A new signing run produces new bytes and must not be
substituted for an existing published release.

After separate release authorization, substitute the reviewed producer's real
run ID and the promoted version, for example:

~~~console
gh workflow run extension-release.yml --ref main -f version=1.9.0 -f channel=stable -f publish=true -f signed_run_id=123456789
~~~

`signed_run_id` replaces Marketplace's previous `candidate_run_id` and
`rehearsal_run_id` inputs; there is no unsigned build-and-publish fallback.
Missing/expired artifacts, changed assembly identity, another commit or mismatched
version/channel stop staging. Producer identity is rechecked before and after
download and again by the publishing job. Marketplace preflight records are
scoped to the current run attempt: if a failed-job-only rerun has no current
preflight record, rerun all of these inexpensive jobs with the same signed
producer instead of starting another native build or accepting a foreign record.
Identity-only verification remains separate and needs no signed producer.

Ordinary CI, local packaging and release dispatchers default to stable packages. Preview packaging remains an explicit option for a distinct future preview version; do not publish the same version in both channels. The source version/display name are never silently edited by a publishing job; review them before selecting a channel. See the [1.5.5 release notes](releases/release-1.5.5.md); the [1.2 qualification record](history/indexingenhancements.md#final-12-qualification) remains historical.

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

After the checklist and candidate review, an authorized maintainer dispatches the workflow on `main` with `publish` true. The workflow promotes all targets from one authenticated main CI run/attempt/commit, and independently verifies the complete platform set, version/channel, archive and payload hashes, lock identity, embedded native provenance and clean checkout. VSCE receives those exact VSIX paths; it does not rebuild from the source tree in the publishing job.

Selecting a publication channel and dispatching with publish enabled is the publication action. Adding this workflow does not publish an extension, create a GitHub Release, tag a version or push repository code. Entra federation and publisher membership, signing and notarization are independent prerequisites where required by the release policy.

Do not cancel a publishing run or automatically skip duplicates to conceal a partial failure. Marketplace uploads of four platform files are not one transaction. Inspect which platform/version/channel entries succeeded, retain the receipts, and decide how to complete or supersede that version using the publisher's documented controls. Ordinary builds can be retried safely into fresh run artifacts.
