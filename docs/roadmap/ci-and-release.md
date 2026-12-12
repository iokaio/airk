# CI and release builds after 1.9

**Proposal for the owner, 12 December 2026.** Use free hosted runners for PR
feedback. Keep release qualification on Windows, WSL and the Mac Neo. Once
the owner selects a protected `main` commit, build each of the four shipping
targets once, exercise the resulting binaries, sign them and publish the
verified packages. Keep Intel in the release. This is option A below.

A successful three-platform canary on 12 December took 34 minutes and used
about $4.14 in larger-runner compute. With A, budget 8–20 minutes and $0 in
hosted compute for an ordinary code PR. Allow 65–140 minutes of hosted time
and $0 at standard public-repository rates for a release after local
qualification. The first rehearsal must establish that AIRK and its models
fit the standard machines. The cost table includes a bounded Intel fallback.

PR #85 is already in CI. The owner can publish 1.9 under the existing
decisions and consider this proposal afterwards. It adds no gate to #85.
The figures and workflow paths below describe source at `4957fa401`.

## What the current pipeline pays for

| Event | What runs at this revision |
| --- | --- |
| PR or ordinary manual CI | Free quick and contract jobs. A code PR normally builds the release service and CLI on paid Linux, Windows and Apple Silicon. Each row runs install lifecycle, real-model search and abrupt termination. Another paid Linux machine builds and smokes the container. Docs-only PRs can finish with quick checks. |
| Full CI | Qualification dispatches, main pushes and callers of CI select full steps. The first native job builds and runs the selected source suites. A second job downloads the pair, verifies it, runs the broader clients and lifecycle checks and packages it. Individual suites and repeats depend on platform and inputs. |
| Main promotion | For an eligible, identical merged tree the planner looks for the three tested PR packages and the universal VSIX. Success leaves Intel to build and validate. Uncertain provenance, changed build inputs or missing packages select the four-target main build. |
| GitHub release | A protected manual dispatch downloads the authenticated producer. Windows signs the runtime, uninstaller and installer. Both Mac rows sign and notarize. Linux packages on standard Ubuntu. Assembly verifies the complete set. A non-publishing signing rehearsal already exists. |
| Distribution | A separately authorized publish creates or resumes the GitHub release. The site consumes published assets. Marketplace has its own manual authorization and consumes the signed assembly after verifying the GitHub release. A tag push verifies provenance. |
| Other workflows | DCO checks commit sign-offs. Dependency audit has path, schedule and manual triggers. Extended qualification can build Linux and Windows for scale/fault/model studies. The standalone macOS signing workflow can rebuild both Mac targets. Neither auxiliary build is necessary for every PR. |

Two details change the savings calculation. First, `github-release.yml`
already restores the tested pair. It builds installers and signs changed
bytes, with no second Cargo release compilation in that workflow. The
standalone Mac signing workflow *does* compile again if someone invokes it.
[GitHub release](../../.github/workflows/github-release.yml) ·
[Mac signing](../../.github/workflows/macos-signing.yml) ·
[Release and publication guide](../development/release-workflow.md)

Second, the usual PR canary skips both the full-only runtime upload and
the second job that uploads `airk-native-*`. Promotion requires successful
`Native / <target>` jobs and exactly those packages. A green canary alone
therefore cannot supply the current promotion path. For a release merged
from an ordinary #85-style canary, plan for three PR builds, four main
builds and image compilation on each run. The release signer can then use
the main producer. The complete 1.9 release path still awaits execution.
[CI jobs](../../.github/workflows/ci.yml) · [Planner](../../scripts/ci-plan.py) ·
[Producer selection](../../scripts/ci-candidates.py) · [Planner tests](../../scripts/tests/test_ci_plan.py)

## Why fixes took so many runs

The owner reports that CI had been red since 3 November and took more than
20 runs to repair. The December ledger shows what repeatedly consumed those
runs. Buying faster compilation addressed only part of the delay.

| Observation | Consequence for the design |
| --- | --- |
| On run 48935009874 the Windows row failed 69 of 157 selected cases. Sixty-four used the wrong temp layout. Some cases required a fixture build the host did not have. Apple Silicon failed 370 component tests. | A small, real fixture on each relevant OS can expose a shared setup error before a release build or thousands of cases. The runner label alone does not describe its filesystem or token. |
| Darwin exposes temp folders through `/var`. The service checks physical paths. Hosted Windows uses an elevated account. The sweep found callers that each had to resolve the fixture root themselves. | Canonicalize the fixture once, at its owner. Exercise the hosted token case and retain the product's foreign-owner refusal. Keep the owner's ordinary Windows install in local qualification. |
| Windows failed a staging rename with WinError 5. A child with a current directory under staging reproduced that symptom locally. Five local release builds succeeded. The hosted lock holder remained unidentified. | Record the holder, path and process state on failure. A wider retry or a faster machine cannot identify who kept the handle. |
| The Linux scripts still used old Index calls and treated cached health state as the published revision. The full client later expected the default-off `related_code` tool to succeed. | Run a retained script against a real pair whenever its command, default, receipt or fixture changes. A green unit test for its parser leaves these errors undiscovered. |
| On PR run 49019684589 macOS refused an upgrade because accepted work was pending. Linux passed. The check had passed earlier on both hosted Apple Silicon and the Neo. | Observe the operation to terminal state before upgrade, Stop or rollback. Keep abrupt-kill injection while work is pending, which is precisely the behavior that test exercises. |
| Run 48935009874 was cancelled with Linux at 5,580 of 5,885 tests and Intel at 111 of 178. Later Intel runs hit different timing-sensitive failures. The owner reports watchers also cancelled good runs. | Finish independent rows already admitted within budget and retain each conclusion. Let GitHub supersede obsolete PR commits. Give watchers read-only access. |
| In the same Linux run, 421 tests took over 18 minutes in a one-slot Nextest group. Only a fraction of the eight cores could help that stage. | Keep the qualified concurrency and move the broad source suite to the workstation. Buy capacity for a measured build bottleneck only. |

Decision 101 moved native work and the container to larger machines.
Decision 103 then moved Intel native work from standard to large.
Decision 104 removed the Rust suites from the PR canary and later excluded
quota there. The underlying quota failure still belongs to qualification.
Those reversals bought feedback at the cost of more runner, trigger and
artifact combinations. A corrective push could restart roughly 50 minutes
of work even if the only change was one observer. The release workflow
itself had yet to run for 1.9 at this snapshot.
[Decisions 101–104](../campaigns/workbench-v2/decisions.md) ·
[11–12 December ledger](../campaigns/workbench-v2/ledger.md) ·
[Cancelled run](https://github.com/iokaio/airk/actions/runs/48935009874) ·
[PR #85 checkpoint refusal](https://github.com/iokaio/airk/actions/runs/49019684589)

## Three choices

All three keep the published Windows x64, Linux x64, Apple Silicon and Intel
Mac targets, the standalone installers and portable archives, and one
universal VSIX. All keep a real signature and packaged-runtime check where
the platform supports it. They differ in when a clean machine tests the
shipping runtime and who vouches for the bytes.

| Event or decision | A · Local qualification, hosted release | B · Keep native PR feedback | C · Build mostly on the owner's machines |
| --- | --- | --- | --- |
| Ordinary code PR | Standard Linux quick, contracts, UI and a lightweight CLI compile and launch. Small OS-specific fixture cases on standard Windows and Mac. | The same free checks, plus standard Linux, Windows and Apple Silicon each build a release pair and run the three black-box checks. | Same as A. |
| Release PR locally | Full Windows, WSL and Neo source checks, signed Windows install, guarded installed suite and manual checklist. | Same as A. | Same as A. Also prepare audited release payloads from the final nominated source on the local hosts. |
| Ordinary merge | Free integration checks on main. Zero release pairs. | Free integration checks. No native build until a release is selected. | Same as A. |
| Nominated main commit | Four standard hosted native builds, one for each target, with product smokes. One separate Linux image build. | Authenticate eligible final PR packages. Reuse the three tested pairs and build Intel once. If any eligibility check fails, use A's four-target producer. One separate Linux image build at release. | Produce Linux on WSL, Windows on the workstation and arm64 on the Neo. Build and test Intel on hosted Intel. Exercise the image on local Linux. |
| Signing | Restricted hosted Windows and macOS environments consume tested bytes. Linux packaging and assembly run on standard Ubuntu. | Same as A, after producer verification. | Same hosted signing environments. Authenticate the three local inputs before the signer accepts any of them. |
| Publication and tag | Publish the exact rehearsed assembly from protected main on owner authorization. Tag verification reads that assembly. | Same as A. | Same rule, with local-builder provenance disclosed for the three targets. |
| Release-profile compile count | Zero on a PR, four per selected release. | Three per ordinary native PR revision, then one for an eligible release or four on fallback. | Zero on a PR, three local and one hosted per selected release. |
| Main cost in coverage or complexity | Hosted Windows and macOS runtime defects can merge before a candidate exposes them. | Long PR waits, artifact storage and a PR-to-main trust boundary remain. | Fewer independent clean builds. The workstation and its input transfer become part of the distribution trust boundary. |

The counts describe distributable native pairs. Each pair contains `airk`
and `airksvc`. The Dockerfile builds a distinct filesystem image. The
mandatory local Windows installer may require its own earlier release
compile under every design. Reuse it only when the reviewed source, inputs
and producer policy match. No design treats a debug suite as evidence
about the bytes Microsoft or Apple signed.

### A · One trusted release producer per target

For a routine code PR the Linux job compiles the lightweight `airkctl`
package with the lockfile and executes its `airk --version` path. The free
contract jobs exercise the real temp and ownership helpers on their native
OS. Run the existing affected Admin and extension tests. An allowlist can
limit a prose-only diff to quick/link/DCO checks. Unknown paths, deletions
and moves into docs take the code path. Keep the stable `Required checks`
and `signed-off` names and require the expected rows to finish successfully.

The five pre-release steps remain the maintainer's gate. Keep Windows
Clippy, Nextest, UI, Python and VSIX checks. Keep WSL Clippy, all-feature
Nextest and doctests under 2 CPUs and 7 GB, and the Neo's pinned debug
suite. Retain signed Windows upgrade/uninstall, guarded installation,
teardown, reinstall, and the manual experience checklist. Bind receipts to
the qualified source and inputs. If the merged tree changes those inputs,
repeat affected qualification before nominating it.
[Before a release PR](../../CONTRIBUTING.md#before-a-release-pr)

A release starts from a reviewed `main` SHA. Four read-only native jobs
build and test in parallel. Each job seals the Admin assets, verifies both
model inputs, builds the split pair, tests it, then records the payload
inventory and target. Run install lifecycle, real-model index and retrieval,
and one abrupt kill with coherent recovery on each target, including Intel.
Keep Intel's architecture-specific execution even when the Neo is green.
Build the UI-only VSIX once and keep it with the release inputs.

Each native job owns build, validation and upload of its own payload. This
removes the separate `native` validation matrix and its all-target barrier.
A signing environment still receives a verified artifact in a fresh job.
That boundary keeps PR and native build jobs away from signing credentials.
A routine main push never spends four release builds speculating that the
owner might tag it.

### B · Run the three native PR checks on standard machines

Choose B if the owner needs the Windows, Linux and Apple Silicon release
pair to pass before a native change can merge. Keep the last successful
PR packages for seven days and retain the run, attempt, target, source
tree and server artifact digests. A changed native PR revision spends the
three builds again. Pure prose keeps the quick path.

Promotion would require an actual packaged output on all three PR rows.
Use a reviewed producer definition outside PR control and accept only
eligible same-repository runs with trusted workflow, action and cache
inputs. Verify the merged tree, expected tests, complete inventories and
artifact identities at protected-main preflight. An untrusted fork,
changed build inputs, expired artifact or ambiguous run uses A's protected
build. Release credentials stay off every PR. An inability to establish
producer trust makes the protected rebuild mandatory.

This option catches hosted token and path problems before merge. Intel,
the final installer and Apple ticket still wait for a release. It saves
three release compiles only when the final, verified PR outputs qualify.
It keeps the selection logic that made 1.9 harder to reason about.

### C · Host only Intel compilation and the signing environments

WSL can produce the Linux archive without access to a Linux signing key.
The Windows machine and Neo can build their native binaries, and both
already run local qualification. Use the same pinned inputs in clean
checkouts and verify the Linux build sysroot and supported ABI. An Intel
runner supplies the architecture missing from this local set. A native
Windows signing environment and Mac signing/notarization environments are
still needed under AIRK's release policy. Signing itself does not require
a larger-runner SKU.

C needs an approved way to bind an exported local artifact to its named
builder, source, toolchain and model digests. A hash uploaded alongside an
archive proves only that the two agree. An attestation from a hosted
assembly job would cover assembly only.
Keep private inputs, tests, keys and indexes out of every transferred
payload. Until the owner accepts that provenance change, use A's hosted
producers. C is a poor choice solely to save money while standard hosted
compute for this public repository is free.

## Cost and time

These are gross US dollars for hosted runner compute. Standard runners
are free for this public repository. GitHub rounds each job up to a
minute. At the published rates, a minute costs $0.022 on 8-core Linux,
$0.042 on 8-core Windows, $0.102 on Apple Silicon XL and $0.077 on Intel
Large. Decision 103 budgeted about $0.12/minute for Intel. Use the actual
organization SKU to settle that difference before approving a paid run.
[GitHub runner rates](https://docs.github.com/en/billing/reference/actions-runner-pricing) ·
[Public-repository billing](https://docs.github.com/en/billing/concepts/product-billing/github-actions)

| Source | Billed time or observed duration | What it supports |
| --- | --- | --- |
| Successful ordinary manual canary 49009534207 | Linux native 16 rounded min, container 25, Windows 26, Apple Silicon 21. From first job start to gate, 34 min 13 s. | At the published rates, **$4.14** per comparable code PR revision. This run used the same three native rows as a broad code PR. |
| Failed #85 canary 49019684589 | Latest job results include a 15-minute successful Linux build and a failed 17-minute Mac build. The Windows job finished well after the Mac failure. | The owner's roughly 50-minute feedback cycle is plausible. A failure, queue delay or partial rerun can change elapsed time independently of billed minutes. |
| Cancelled full run 48935009874 | The ledger records 65 paid Linux minutes, 13 Windows and 18 Apple Silicon. Gross $3.81, net zero at the time of the query. | A partial, failed run. Multiplying by 20 would give a fictitious incident total. |
| Separate Intel canary 49013579403 | 50 min 2 s on Intel Large, rounded to 51 min. | About $3.93 at public price or $6.12 at decision 103's estimate, in addition to an ordinary canary if both run. |
| Historical main 41398425043 and release 41104004143 | Main took about 62 min on an earlier version. The older release's signing rows took roughly 4, 4 and 7 minutes, with a 30-minute end-to-end workflow. | Useful bounds on the shape of the work. Neither run used the complete 1.9 installer/model payload or today's whole matrix. |

[Successful three-platform canary](https://github.com/iokaio/airk/actions/runs/49009534207) ·
[Intel-only canary](https://github.com/iokaio/airk/actions/runs/49013579403) ·
[Historical main](https://github.com/iokaio/airk/actions/runs/41398425043) ·
[Historical signing](https://github.com/iokaio/airk/actions/runs/41104004143)

| Design | One broad code PR revision | One release, additional to the PR | One release with one such PR |
| --- | --- | --- | --- |
| Current path with four-target main fallback | About $4.14, 34 min in the successful example. Allow roughly 35–55 min for planning. | $14.74–28.81, about 85–180 min hosted. Modelled full main, one signing pass, assembly and distribution. | About $18.87–32.95. Each extra comparable PR push adds about $4.14. |
| A · Recommended | $0, 8–20 min. No hosted release compile. | $0, 65–140 min on standard machines. | $0 on standard machines. |
| B · Native PRs | $0, 40–95 min for three parallel release builds and smokes on standard machines. | $0, 65–140 min. Intel dominates even when the other three packages are promotable. Four builds may be needed if promotion fails. | $0 on standard machines, with another 40–95 min of feedback per native PR revision. |
| C · Local producers | $0, 8–20 min. | $0, about 70–155 min if local builds and hosted Intel overlap. Includes a 5–15 min allowance for authenticated transfer. | $0 in hosted compute, with extra local disk, build time and producer custody. |

The current release range assumes 60–95 billed Linux native minutes across
the two jobs plus 20–35 for the container, 45–80 Windows native, 45–80
Apple Silicon native and 70–130 Intel native. Add 5–20 minutes on each of
the three signers. Multiply these ranges by their SKUs and sum. For elapsed
time, allow 5–10 minutes startup, 70–130 on the longest native path, 5–20
for signing and 5–20 for assembly and publication. These are planning
inputs. At decision 103's Intel rate the release range rises by $3.23–6.45.
A separate normal-main rehearsal that repeats
signing adds about $1.11–4.42 before storage or service fees.

For A and B, allow 5–10 minutes preparation, 45–95 for the longest of
four parallel native rows or the separate image build, 10–25 for signing
and notarization and 5–10 for assembly and distribution. The PR estimate
for A/C allows for the quick checks, small OS fixtures and a warm CLI build.
For B it allows for three *standard* native builds. Local qualification,
human review time, infrastructure queues and external notary backlogs are
additional. The Neo and WSL release builds in the ledger took 860 and 550
seconds, respectively. No complete comparable wall time for the five local
steps and the owner checklist is established here. Add that same local
gate to each end-to-end release estimate.

A $0 compute estimate requires the image, model inputs, temporary files
and Cargo target to fit standard-runner disk and RAM within the job
limits. A runner's advertised disk is not its free space after checkout.
Measure peak use and end-to-end time with a cold cache, especially on
Windows and Intel. Record artifact GB-days, cache storage, signing-service
fees and local machine time separately. Seven-day retention and four copies
of a model-bearing runtime can matter even when compute is free.
[Standard runner specifications](https://docs.github.com/en/actions/reference/runners/github-hosted-runners)

For every option, cap larger-runner compute at **$10 total per release**,
including retries, and $0 for an ordinary PR. As
an example, an 80-minute Intel Large job costs $6.16 at list price or $9.60
under decision 103's allowance. Use a paid row only if a standard machine
has a measured capacity problem and the owner accepts the estimate. A
failed product assertion never qualifies as a capacity problem. If a
different row or a repeat would exceed the cap, stop and show the shortfall.

## Release custody and dry runs

The strongest reason to choose A over C is that the signer can already
authenticate GitHub's producer. Keep that control and remove the search
across PR, manual, main and auxiliary workflows. The release has one
nominated commit, version, channel, producer run and manifest.

1. Build on the exact protected main SHA in read-only jobs. For each
   payload record the target, source tree, lock/toolchain and model
   identities, both runtime hashes, test receipts and artifact ID, server
   digest, run and attempt. Check the complete expected target/asset set.
2. The signers restore the tested bytes by identity. Windows uses the
   existing Azure profile and verifies publisher, timestamp and both
   installer and uninstaller. Each Mac seals its native bundle, verifies
   Developer ID and checks notarization and stapling. Linux keeps its
   installer, archive and workflow attestations. Signatures change files,
   so retain the verified transition from unsigned to signed hashes.
3. Exercise the packaged payloads after signing, without signing credentials
   in the probe environment. Check the version and embedded scorer, launch
   the installed pair in a disposable slot, and verify the final catalog,
   checksums, universal VSIX, notices, screenshots and attestations.
4. On protected main, `publish=false` should take this exact path to a
   retained signed assembly. Keep its run ID and digest. It must be
   possible to test it before a tag, with no release, Marketplace upload or
   site deployment. Use the existing non-publishing dispatch as the starting
   point. Run credential-free workflow and package contract tests on PRs.
5. On publication approval, consume that same assembly by exact ID. Verify
   source, attempt, signatures, digests and channel again. An expired or
   mismatched artifact requires a new nomination and rehearsal. Resume a
   partial upload only where the existing assets match. Tag verification,
   Marketplace and the downloads site all read the verified published set.

Current main already has a non-publishing path, same-run recovery and
campaign-specific reuse of a qualified signed run. Generalize the last
capability to ordinary protected-main releases after 1.9. A second dispatch
to publish a rehearsed release should not re-sign, repackage or choose
whatever happened to finish most recently. An independent tag verifier
remains useful even when the owner triggers publication from main.

## Where the less frequent checks go

| Check | Proposed home and cadence under A | Coverage the owner should expect |
| --- | --- | --- |
| Paths, Windows token/default owner, startup and typed reads | Small real OS fixtures on every code PR on standard hosts. The build and qualification maintainer owns the harness for physical temp roots, shared readiness and failure diagnostics. | Exercises runner-specific prerequisites early. Full install, inference and startup under production packaging wait for the release. |
| Three release runtime checks | On the matching local release pair when their scripts or product contract change, then on all four release producers. Preserve the accepted job ID and exact fault observation. | The owner sees a native product failure before publication. Routine PRs no longer prove all three runtime journeys on three clean hosts. |
| Source, UI and installed acceptance | Local five-step release gate. Record source, platform, feature set, counts, skips and manual outcome. | Covers real Windows install and retained state. Hosted ephemeral VMs cannot recreate the owner's upgrade history. Neo covers arm64 only. |
| Broader clients, document tables, ranking, quota, imports, calibration and cold-start campaigns | Map each full-mode assertion to a named local qualification command with its fixture and frequency. Run it on affected changes and every candidate where required. Keep timing measurements in the local timing group. | Losing the second native job removes an independent four-OS repetition. A required assertion with no equivalent owner stays in the release job until the replacement passes. |
| Container | Run the offline image build and two-collection/restart smoke in local Linux when its Dockerfile, public input manifest, smoke or runtime inputs change. Repeat on standard hosted Linux at release. Run cheap manifest and cache-ownership checks on PRs. | Ordinary unrelated PRs lose image smoke. The source-built container still has a real consumer even though 1.9 ships no registry image. Its smoke cannot qualify a desktop installer. |
| Auxiliary Mac signing, extended qualification | Use the canonical release inputs for a targeted signing investigation or an explicitly selected scale/corpus/fault campaign. Retire a duplicate build entry point once its last live caller and unique evidence are accounted for. | Losing an auxiliary workflow must not silently discard a unique public-corpus, fault or signing check. DCO, dependency audit and published-asset verification keep their current purposes. |

Give the shared harness owner one physical-temp fixture and one
deadline-aware observation API. Extend the existing
`owned_client_fixture`, `wait_native_work_settled` and test-time helpers.
Keep OS ownership checks and the Windows staging diagnostics in their
native owners. For each rarely used script, identify its caller and run
the real command when its contract changes. Delete it only after another
named check demonstrates the same behavior, or the owner accepts retiring
that coverage. During active native development, run the three black-box
commands weekly on the workbench's current matching release pair if no
change-triggered run exercised them that week. Rotate Windows, WSL and
Neo. Record elapsed time, pair hashes and any failure in the ledger. Keep
a failing quota assertion visible under qualification.
[Client fixtures](../../scripts/check-service-clients.py) ·
[Test timing](../../scripts/test_time.py) · [Known issues](ui-known-issues.md)

Under decision 102, local fixture waits default to 1 and hosted CI sets
`AIRK_TEST_TIME_SCALE=4`. Only fixture observation budgets scale.
Product deadlines remain three seconds for scoped status and six/twelve
seconds for scoring. Wait for the documented revision or terminal state
under one deadline. Retry only documented transient reads. Never resubmit
accepted work or turn a product refusal into success. Keep hard timing
assertions in the controlled local group after the agreed migration.

For reruns, collect logs and timings for every admitted row. Let one failed
row block signing while its independent siblings finish within their
timeouts. For superseded PRs let workflow concurrency cancel the old SHA.
A nominated release is pinned and survives later PR pushes. The watcher
reports the run ID and conclusion and has no cancel rights. Allow at most
one targeted retry per candidate after a diagnosed transient is corrected.
Reuse passing artifacts. After a repeat failure, fix locally or ask the
owner to revise the budget. Do not restart the whole matrix on unchanged
failed inputs.

## Migration

| When | Small change for the owner to consider | Evidence for proceeding |
| --- | --- | --- |
| Before 1.9 publication | Keep #85, decisions 101–104, the required checks and the current release procedure in force. Collect already available job minutes, artifact lifetimes and stage results. | A baseline from real jobs. No dispatch, paid experiment or branch-protection change is needed to decide on this proposal. |
| During the authorized 1.9 release | If already part of the owner's release sequence, record the existing non-publishing rehearsal and distinguish its signed digest from any later assembly. | Actual 1.9 signing, notary, packaging and handoff times when they become available. Making a new rehearsal mandatory for #85 is an owner decision. |
| After 1.9, first change | Give shared fixtures and retained black-box commands a named maintainer. Add the small real-OS checks. Make a disposition table for every assertion in the second native job. | Reproduce one prior temp failure and one premature lifecycle operation cheaply. Each removed check has a passing successor or an explicit owner decision. |
| Next, rehearse A once | On a nominated protected commit exercise all four standard producers, one container, signers and assembly with publication disabled. Measure cold time, disk/RAM peaks, storage and cost. | A fresh runner executes each architecture. The signed catalog is complete. Any paid exception has a measured reason and fits the release cap. |
| Then switch the PR gate | Replace canary, full, promotion and Intel-only flags with ordinary PR feedback and one explicit release-candidate dispatch. Keep a small complete-diff prose exemption and a fail-closed required gate. Expand tests for missing, failed, cancelled and unexpected results. | A code PR and a docs PR select the expected rows. A deliberately failed required row stays red. DCO and the existing protected check names continue to work. |
| After the first accepted assembly | Switch ordinary publication to the exact rehearsed artifact. Retire the old planner branches, duplicate native job and proven duplicate auxiliary steps together with their obsolete tests. | Rehearse resuming a partial publish using fixtures. Reject a wrong SHA, digest, version, missing target and expired artifact. Run one separately authorized real release through the resulting path. |

If a standard machine cannot fit the job, keep the last verified producer
for that architecture during migration. If a test, signer or package
verification fails, fix it on the frozen inputs before publishing. The
rollback point is the existing protected-main release workflow and its
required checks. An older artifact may be reused only for its own source.

## Questions for the owner

1. Is local Windows/WSL/Neo qualification plus four native release smokes
   sufficient, or does the owner want B's clean Windows and Mac release
   checks on every native PR?
2. Should hosted provenance remain a requirement for every distributed
   binary, or would the owner trust a documented local producer as in C?
3. Is Intel still a supported native release target at the same level as
   Apple Silicon? The estimates retain it. Changing that commitment needs
   a support decision and communication to Intel users.
4. Is $0 for ordinary PR compute and a $10 total exception per release
   acceptable, including a single targeted retry? Who can authorize that
   exception once the failed standard-runner measurement is available?
5. Will the owner accept the container cadence above and name the harness
   maintainer? Does any customer-facing check need clean hosted execution
   more often than a release and an affected change?
