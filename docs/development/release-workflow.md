# Protected PRs, GitHub downloads and extension release

AIRK 1.9.0 uses GitHub-hosted runners for native builds, signing, notarization,
assembly, publication and the downloads site. The current source version and
the steps for promotion are in the [versioning process](versioning.md). See
[the 1.9.0 release notes](../releases/release-1.9.0.md) for product and upgrade
guidance, and [release verification](../product/setup/release-verification.md)
to check a published package.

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
changes. See [standalone onboarding](../product/setup/agent-integration.md#standalone-onboarding-without-vs-code)
and [artifact verification](../product/setup/release-verification.md#artifact-attestations).

Marketplace and GitHub publication are separately authorized manual actions; Marketplace now requires matching published GitHub assets first. A merge starts CI and eligible validation/site jobs; it does not publish either destination. To release GitHub downloads without Marketplace publication, dispatch only **GitHub release**. Its `publish` input controls GitHub downloads, not Marketplace.

Normal release promotion authenticates the producer at preflight and immediately before publication. Read-only GitHub API calls and downloads retry recognized transient HTTP/network failures up to four attempts within 90 seconds, truncating partial downloads before retry. Digest/provenance failures, malformed JSON, authorization errors and permanent failures are not retried. Create/upload/publish mutations are not automatically replayed.

## Versioned GitHub Releases

The [GitHub release workflow](../../.github/workflows/github-release.yml) promotes tested main CI binaries, signs and prepares downloads on GitHub-hosted machines. Run **Actions → GitHub release → Run workflow** on **main**, choose **stable** (the default), and enable **publish** to publish the verified downloads. Leave publish disabled for a promotion/signing rehearsal with downloadable Actions artifacts.

Changes to the release workflow or its release/signing contracts on `main` also run a short validation job without signing credentials. This explicit push event registers and validates the workflow independently of manual dispatch. Push runs skip release preflight and all dependent build, signing, publication and deployment jobs; those remain available only through manual dispatch.

New release tags match the checked-in package version. For **`v1.9.0`**, promote the qualified source to 1.9.0 and verify that Cargo, the extension and both lockfiles agree. Provenance records contain the workflow run IDs and attempts. Tag validation and the downloads page also recognize historical `-build.N` tags.

Both manual release workflows check Marketplace and GitHub before promotion when **publish** is enabled:

| Checked-in version state | Result |
|---|---|
| Unused, including a manual increment | Publish that exact version; no automatic bump |
| Published only in the other destination | Finish this version in the requested destination |
| Already published in the requested destination only | Skip duplicate publication; finish the other workflow |
| The universal Marketplace package and a complete GitHub release exist | Prepare the next unused patch in a draft version PR; do not publish |
| Retry of a completed release run | Skip; never allocate another version on a rerun |
| API failure, conflicting channel or incomplete GitHub asset set | Fail for inspection; never interpret an unavailable catalog as an unused version |

The fallback selects a patch unused in either catalog or existing tags, including draft reservations. Ordinary CI, identity checks and rehearsals never bump versions or create PRs. Both release workflows share a publication concurrency group. A newer main commit stops PR creation so a maintainer's manual increment takes precedence.

The version PR updates Cargo/extension manifests and lockfiles on `release/version-<version>`, reuses an existing open PR, and never pushes directly to protected main. Enable **Settings → Actions → General → Allow GitHub Actions to create and approve pull requests** for this fallback. Only its dedicated job receives `contents: write` and `pull-requests: write`; it does not approve or merge the PR. A maintainer must review the generated patch and replace the automation commit with their own authorized signed-off commit before merging. No human DCO certification is fabricated. GitHub can require approval before running workflows for a PR created using `GITHUB_TOKEN`; see [GitHub token behavior](https://docs.github.com/en/actions/concepts/security/github_token). After merge and successful main CI, dispatch the release workflows using the new version. The job summary links the PR and explicitly says publication is waiting.

The publisher reads back an existing universal package and compares its complete extension payload with the signed candidate. After upload, it performs the same check and allows Store signature metadata outside the extension payload. Missing entries and HTTP 404 responses can retry within seven observations and a 180-second deadline. Payload, channel, authorization and other download errors stop verification.

Use **Re-run failed jobs** after a signing, assembly or publication failure. Successful signing outputs remain scoped to the same release run, while all original binaries remain bound to one authenticated producer run/attempt. A publishing retry selects the newest successfully assembled bundle from that same release run, including an earlier attempt. It checks existing draft identity and every present digest before uploading only missing files. An already published, complete matching release is an idempotent success. A conflicting or unexpected asset fails closed for inspection.

Before dispatching for 1.9.0, commit the four reviewed PNGs to the release source under
`site/screenshots/`. The required files are `airk-admin-web.png`,
`airk-workbench-web.png`, `airk-workbench-vscode.png` and
`airk-workbench-console.png`. The capture uses an installed Windows candidate
and a fictional fixture. The release preflight lists missing or invalid PNGs
before signing starts. Once committed, these files are the input to the hosted
release and need no further capture during that run. [Capture procedure](../../scripts/release-screenshots/README.md)

Before dispatching, wait for successful **CI** on the exact main commit. Leave `candidate_run_id` empty to select successful main push CI. If the candidate has expired or is missing, dispatch **CI** on that commit (optionally `fresh_build` for cold qualification), then supply its successful manual run ID. A failed CI attempt must be rerun completely to produce a complete single-attempt candidate set. PR artifacts are eligible only through a promotion record that the main push CI run on the exact commit uploaded; different commits and unpromoted PR runs are never eligible, and no automatic rebuild occurs in a release job.

The workflow:

1. Authenticates the exact main CI workflow, commit, jobs and run attempt. A full build supplies the four native service pairs and one universal VSIX. A promoted main run adds the macOS Intel pair to three native pairs and one universal VSIX from the authenticated PR run. A PR receipt must match the main commit's Git tree before it can be reused.
2. Downloads the tested native pairs by pinned artifact ID and server digest. Each platform job binds its tested archive, lockfiles and payload to a source receipt. Assembly verifies that the output artifacts and source receipts come from the same release run.
3. Signs the Windows pair through Azure Artifact Signing and signs and notarizes both Mac pairs through Apple. Packaging retains the compiler metadata and reruns the archived native self-test. Linux packaging preserves the tested pair and promotes the universal VSIX. A channel change rewrites only the VSIX channel metadata and the corresponding receipt.
4. Binds the signed packages and installers to the tested native receipts and checks the release VSIX against its tested source. Stable 1.9.0 contains the Windows EXE, two macOS DMGs, Linux installer tar.gz, portable Windows and Mac ZIPs and Linux portable tar.gz with their manuals, native payload ZIPs for all four targets, one universal VSIX, and their manifests. It also contains the four PNGs, `release-notes.md`, `release.json` and `SHA256SUMS`. Source receipts and verification bundles stay in Actions.
5. With publish enabled, fully reauthenticates the exact producer once more to reject changed attempts/artifact identities, then creates a draft at the exact source commit, uploads those files, finds the draft through the paginated release list, and compares GitHub's asset digests against the local bundle. It verifies and publishes by the same release ID because GitHub's release-by-tag endpoint only returns published releases. Preview releases are marked prerelease; stable releases are marked latest. An upload/verification failure leaves the draft unpublished, and a retry resumes only an identical draft or a verified subset of its expected assets.
6. After successful publication, calls the downloads workflow with the published tag. That workflow verifies the tag and producer directly, then requires the nominated release in the verified catalog before deploying Pages. The tag-push workflow also verifies tags pushed independently.

The current package formats are `airk-native-candidate/4` and `airk-extension-candidate/2`. Compatibility begins with 1.9 after its release.

Published assets live on [AIRK's GitHub Releases page](https://github.com/iokaio/airk/releases). They are release downloads, independent of the seven-day Actions artifact retention. The [downloads website](#downloads-website) provides an overview and direct links to those same files. This workflow does not publish to Visual Studio Marketplace. The Marketplace workflow below remains separate and reuses these exact verified signed VSIX packages in the same channel.

The **GitHub release** workflow uses the **native-signing** and **github-releases** environments from `main`. The Windows signing environment also admits the separate `staging` lane. Windows uses the same Azure signing service as VCP: account `ioka-llc-signing`, profile `WritingForgePro`, endpoint `https://wus2.codesigning.azure.net`. Its Azure application needs AIRK-specific GitHub federation, with `AZURE_SIGNING_CLIENT_ID`, `AZURE_SIGNING_TENANT_ID` and `AZURE_SIGNING_SUBSCRIPTION_ID` set as **native-signing environment variables**. No client secret is used. The existing **macos-signing** environment supplies the Apple secrets; see [native signing](native-signing.md).

Signing, release attestation and Pages deployment use OIDC. The protected publisher receives repository content write permission, and the version PR job receives its own content and pull-request permissions. The website deployment receives Pages write permission. Ordinary PR CI and compilation jobs use read-only access. Release assembly and contract tests require Python 3.11+, matching the pinned hosted Python.

GitHub documents [release creation and draft uploads](https://cli.github.com/manual/gh_release_create). Review the installed editor, supported host matrix and dependency notices for this candidate alongside the [1.2 qualification record](../history/indexingenhancements.md#final-12-qualification). A successful workflow establishes its recorded checks, not completion of every manual review.

The [1.4.4 release record](../releases/release-1.4.4.md) documents the retired release-tool repair.

## Downloads website

The [Downloads page workflow](../../.github/workflows/downloads.yml) publishes AIRK's own GitHub Pages site at **https://airk.ioka.io/**. It uses [the page template](../../site/index.html), local CSS/SVG assets and [the static builder](../../scripts/build-downloads.py). No visitor-side API calls, third-party scripts, external fonts or website runtime are needed.

The page shows the latest published release from 1.9.0 in each channel, with stable first. It links to each installer, portable archive, developer payload and the universal VSIX, plus their records, release notes and checksums. It explains how to install the VSIX by hand. Pages requires all four public release PNGs and checks their URLs, sizes and GitHub SHA-256 digests. A publication-triggered refresh uses the PNGs from the exact published tag, including when a stable release is already featured. An independent refresh uses the latest stable release if available. The page builds Product Help from the verified universal VSIX. Source previews can show placeholders while captures are pending. A missing verified release, malformed asset or failed download stops deployment and keeps the previous page.

Once a 1.9 release is public, website changes on `main` deploy automatically. For an independent refresh use **Actions → Downloads page → Run workflow → main**. Each successful **GitHub release** publication calls the same workflow explicitly; it does not depend on a `release` event from `GITHUB_TOKEN` starting another workflow. If only website deployment fails after a release is public, rerun **Downloads page**, not the full signed release. Retracted/deleted releases require a manual page refresh.

Only the generated page, its stylesheet and icon, the screenshots and the published Help are uploaded from `artifacts/downloads-site`. The checkout, native packages, private indexes and local review artifacts are never the Pages artifact. The `github-pages` environment allows only the `main` branch. Its deployment job receives `pages: write` and `id-token: write`.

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
job requires the matching GitHub tag, channel, commit and complete asset
digests before granting the tested VSIX to VSCE. For 1.9.0 and later it reads
the packaged README and fetches each literal public screenshot URL without
credentials. Each image must match the signed assembly's digest. When the
release version changes, update the README's versioned URLs to match. Stage
a Marketplace rehearsal from a signed rehearsal, then use the exact published
GitHub assembly for Marketplace publication.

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

Ordinary CI, local packaging and release dispatchers default to stable packages. Preview packaging remains an explicit option for a distinct future preview version; do not publish the same version in both channels. The source version/display name are never silently edited by a publishing job; review them before selecting a channel. See the [1.5.5 release notes](../releases/release-1.5.5.md); the [1.2 qualification record](../history/indexingenhancements.md#final-12-qualification) remains historical.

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

After the checklist and candidate review, an authorized maintainer dispatches the workflow on `main` with `publish` true. The workflow verifies the exact signed release and stages its one universal VSIX. VSCE publishes those verified bytes.

Selecting a publication channel and dispatching with publish enabled is the publication action. Adding this workflow does not publish an extension, create a GitHub Release, tag a version or push repository code. Entra federation and publisher membership, signing and notarization are independent prerequisites where required by the release policy.

If publication is interrupted, retain the signed receipt and check whether Marketplace serves the verified package before resuming the original run.
