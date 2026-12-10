# AIRK split: implementation and release plan

Prepared and reconciled with `feat/split` on 13 November 2026 through `860dc4e6`. This plan incorporates the complete [Codex review](codex-review.md), the [Admin UX review and per-screen designs](codex-admin-review.md), the [combined Admin/extension proposal](codex-admin-extension-combined.md), the implemented U103–U109 baseline and the additional product requirements below. §1.1 distinguishes committed implementation and retained Windows build/check evidence from remaining repairs, UI migration, model/platform qualification and release publication.

## 1. Outcome, boundary and planning ledger

Release a matched AIRK Service/`airkctl` pair and the separate universal VS Code extension with:

1. Every review defect repaired and its regression retained; the review's unresolved observations and accepted omissions explicitly closed or brought back for a release-scope decision.
2. Preserve the implemented U105/U106 service, CLI, MCP and Explorer open-agent paths plus U107–U109 behavior, close their remaining recovery/parity and client-surface gaps, and qualify actual clients (§6).
3. **One shared AIRK presentation in VS Code and a standalone browser**, replacing independently maintained Explorer/Admin screens as their surviving workflows qualify. Retain a small VS Code host for editor integration, scope, trust and startup guidance; preserve Explorer's richer evidence/review/strategy workflows and the separate Workbench unless explicitly migrated. Support a remembered host choice, task-based Help and compact layouts with less scrolling. This expands the earlier “Admin inside Explorer” requirement; it does not reduce the extension to a passive iframe.
4. Extension download actions, description and README pointing to `https://airk.ioka.io/index.html`, backed by the verified GitHub release catalog.
5. Working Windows, macOS and Linux installers, including an exact `--silent` entry point that installs with documented defaults without terminal interactions.
6. A verified ZIP for each supported platform/architecture containing the runnable service pair, required assets/notices and platform-specific manual setup instructions; no installer or VS Code is required to use it.
7. Static online help at `https://airk.ioka.io/help/html.index`, generated from the help shipped in the product and covering extension users and CLI-only users.
8. The [Arbiter concept](../history/campaigns/arbiter/concept.md), with the purpose clarified in §9: local AI gathers relevant evidence from the index and provides fuller contextual answers for agents and Workbench users, reducing the follow-up turns needed to satisfy a user's prompt or instructions. Deliver improved bundled MiniLM INT8 retrieval plus independent, default-off, per-index Arbiter Focus and Arbiter Context Compact/Large, using the three selected Qwen profiles inside the existing service.
9. When a user splits an index, both resulting indexes automatically become members of an index set named after the original index. Include this set and both memberships in the split's reviewed outcome and completion checks (§7.3.1).
10. Qualify the existing independent index-set deletion path against the full preservation/recovery matrix, implementing only missing behavior or coverage (§7.3.2). Member indexes remain intact; a separate retirement operation has not been established.
11. During extension setup/first use, when the service is confirmed not installed and the host supports installation, offer **Download and install automatically**, **Install manually**, and **Not now**. The automated option discovers the official compatible service installer from `iokaio/airk` GitHub releases, verifies it and runs its headless `--silent` entry point. It requires the user's choice; extension installation/activation alone is not consent (§8.5).

The release is complete only when the approved release workflow and publication verification succeed. Packaging alone is a candidate milestone. If a requested capability cannot qualify, report the specific blocker; do not silently remove it from the acceptance criteria or label a partial candidate the completed release.

| Planning ledger field | Record |
| --- | --- |
| Implementation authorization, 13 November | User requests implementation on a new `feat/advanced-split` branch from `feat/split`, with milestone commits/pushes and minimal targeted tests; extensive qualification follows implementation. This supersedes the document-only authorization of earlier planning rows. P0 also owns diagnosis and correction of AIRK MCP availability so implementation can use indexed navigation. Record actual recovery and remaining host/session limitations in the existing execution ledger; configuration alone is not proof of access. Existing contract/decision gates remain. |
| End-to-end authorization, 13 November | User directs completion of this entire plan on `feat/advanced-split`, with no PRs, and authorizes what must be done to complete it. This supersedes earlier planning-only restrictions and additional user-approval gates for in-scope decisions/actions. Record concrete contract, state, trust, consent and qualification decisions before dependent consumers; required reviews, preservation invariants and proof gates remain. Implementation, models, platform qualification, documentation, branch milestone commits/pushes and release/publication verification remain part of the authorized outcome. Do not open a PR or move implementation work to another branch. |
| Current-version compatibility decision, 14 November | User explicitly removes the requirement for compatibility with previous versions and accepts index replacement when data cannot be upgraded. This supersedes earlier backward-compatibility, retained-format and upgrade-preservation requirements where they exist solely to support earlier versions. Qualify the current matched version against its own complete contracts and real transports; retain historical failures/receipts without treating them as current compatibility gates. Index replacement/regeneration must preserve original source files and unrelated user work. Current authority, isolation, budgets, quality floors and release verification remain required. |
| Earlier document-only boundary / superseded | The initial planning task edited only `docs/split/codex-plan.md` and ran document checks. Its exclusions of production/tests/fixtures/configuration/other docs/versions/ledger, commits/pushes, installation, model acquisition and publication were planning-task restrictions; they do not restrict the subsequently authorized implementation campaign. |
| Review baseline | Review of `feat/split` through `6fc3d3566217ae0af8a55f5c056cb3dc426b63d4`; its 1.8.34 artifacts were built from `71d5ca12234e8732c695bfaa373727469dc2568f`. Keep that evidence under those identities. |
| Earlier planning observation / superseded | Planning began at `40298c6adaabdc9e14e769b30ae43cf00c8b8fa3`, with store/description and container changes still in progress. That is historical context, not the current implementation boundary. |
| Current source and inherited evidence | HEAD `860dc4e620b65380d15f2373cb39e46a62c39df7`; candidate version 1.8.35. U105 Steps 1–7 and U106–U109 are committed (§1.1). Step 1's deliberate unserved paths were subsequently implemented. Retain original tests/build identities and results from the existing ledger; no product checks were rerun for this alignment. |
| Execution prerequisite | Accept and preserve the committed U103–U109 baseline, compare its exact source/receipt identities with the next implementation inputs, and close only remaining acceptance gaps. Do not implement U105 Steps 1–7 again or require already-landed prerequisite commits. Existing parity/recovery findings and §6.1 still block their affected outcomes. |
| Review evidence classes | R02, R14 and R20 have the review's in-memory defect observations. Other numbered findings are source-confirmed. Default Workbench routing now has the user's supplied installed 1.8.35 reproduction and fresh source confirmation (§6.1); it is a required repair, not an unconfirmed hypothesis. Installer placement exclusion, backpressure/concurrent edits and hosted Inno handling still require their named observations. Inherited reproductions are not fresh qualification by this planning task. |
| Repair boundary | Existing owning crates, admin/extension presentation and transports, platform wrappers, packaging/release scripts and product help. No new crate, sidecar, cloud inference, external database, agent orchestration or source-workspace writes. |
| Investigation control | Initial checkpoint: at most 15 minutes per implementation package. Extend only for a named acceptance blocker, with the unresolved question and smallest next observation recorded. Stop general exploration after the complete correction is understood. |
| Execution ledger | Use the existing [one-process ledger](../history/campaigns/simplify/one-process-ledger.md) when implementation is authorized. Record acceptance, owner/files, root-cause hypothesis, invariants, uncertainty, exact checks, consumed-input identities and receipts before sustained work. Do not create a parallel execution ledger. This table records the document-only task because other writes are excluded now. |
| Planning validation | Source and contract inspection, independent recommendation/installer/Arbiter investigations, then complete-plan coverage review, local links and whitespace, and the read-only repository check where available. Native builds/tests are not evidence needed to validate a prose-only plan. |
| Planning results | Independent full recommendation-coverage review and focused installer/release review completed; identified wording/path corrections incorporated. Local links, whitespace, code fences and the R01–R27 map passed. `scripts/check-repo.ps1` passed, including AGENTS/CLAUDE equality, process-start roster and generated I2/I3 checks; Git whitespace check passed. Python bytecode writes were disabled. These document checks do not qualify implementation, models, installers or a release; the unrelated working tree continued to change during planning. |
| Arbiter purpose clarification | User clarification, 13 November: training primarily supports fuller contextual answers through local AI gathering additional indexed evidence, for downstream agents and direct Workbench questions; success includes fewer agent turns to achieve the stated goal. Code generation is outside scope. Repair boundary: this plan's Arbiter objectives, training/data, bounded retrieval workflow, evaluation and related acceptance wording. Source review found the prior wording emphasized model mechanics/routing without making this outcome mandatory. Revised purpose/training/flow/acceptance passed independent focused review; local link/whitespace/fence checks and `scripts/check-repo.ps1` passed. No model training, code changes or product qualification. |
| Combined UX integration | User requested adding the Admin/Explorer review and plan to this completion plan. Update P5/P6/P9, §7, Help and release acceptance only as needed; preserve the other packages and existing decision gates. The Admin review records installed 1.8.34 observations and 107 capture/design pairs; the combined proposal uses 1.8.35 working-tree Explorer evidence and ten `combo-` concepts. None proves an implemented combined UI. |
| Combined UX checkpoint and precedence | The expanded §7 covers retirement of duplicate presentation, unique Explorer workflows and measurable low-scrolling Help acceptance; implementation/deletion still follow their gates. U109 supersedes the earlier U105 blanket selector refusal: choice-off reads defaults when selectors are omitted and permits narrowing within the assigned indexes, never outside them. Preserve the current rules in §3.1 when migrating either UI. |
| Combined UX planning validation | Independent scoped review approved the integration. All 36 local links, ten combo-image references, R01–R27/UX01–UX10 coverage, whitespace and code fences passed; `scripts/check-repo.ps1` passed for 2,763 public files with Python bytecode writes disabled. U105 invariants, installer/portable, Arbiter and download/publication sections match the pre-edit plan; both UX review documents retain their hashes. Only this plan was edited. No builds, implementation tests or product qualification were run. |
| Split-set feature amendment | User requested a document-only addition: both indexes produced by a split belong to a set bearing the original index's name. P5 includes the canonical split/set behavior and shared UI outcome in §7.3.1; existing contract, lifecycle, scope and recovery rules remain. This is a planned requirement, not an implemented feature. |
| Independent set lifecycle amendment | User requested research and implementation-if-missing for deleting/retiring a set while preserving member indexes. The eight-hour alignment identifies existing canonical/Admin deletion and preservation tests (§7.3.2); P5 owns remaining matrix/transport qualification and any uncovered defects. No runtime qualification or separate retirement operation is claimed by this document edit. |
| Optional automated service installation | User explicitly replaces the blanket “extension does not install the service” rule with a choice between automated download/headless installation, manual installation and deferral. P7/§8.5 owns the extension bootstrap and native installer handoff; P9/§10.2 owns official release discovery. Local source identifies `iokaio/airk` and release-record/digest verification; its public releases page was reachable, but `airk.ioka.io/index.html` could not be fetched in this session. No current compatible installer or installation journey is qualified by this plan edit. |
| Workbench routing amendment, 13 November | User requests recording remediation for the newly installed 1.8.35 failure. Acceptance for this edit: make the default-project route a required P4 blocker, specify the smallest extension correction, retain no-scope/explicit-selection behavior, and require real native regression evidence (§6.1). Live source at HEAD `860dc4e620b65380d15f2373cb39e46a62c39df7` confirms the selection branch and caller; installed failures/log times below are Claude's report supplied by the user, not rerun here. Boundary: this plan only; no implementation or installed campaign. Checkpoint: at most 15 minutes; validation: focused independent source/plan review, local links/fences, repository and whitespace checks. |
| Workbench amendment validation | Focused independent source/plan review completed; no-scope expectations and scope-lifetime coverage incorporated. All 43 local links, code fences, the review anchor, R01–R27 map and required-blocker classification passed. `scripts/check-repo.ps1` passed for 2,763 public files with bytecode writes disabled; Git whitespace checks passed. Only this plan changed. Native/extension builds, implementation tests and installed qualification were not run for this document amendment. |
| Eight-hour alignment task | User requests reconciling this plan with all 20 commits reachable on `feat/split` in the fixed committer-time window 13 November 2026, 05:15:40–13:15:40 MST (12:15:40–20:15:40 UTC), through `860dc4e620b65380d15f2373cb39e46a62c39df7`. Preserve the Workbench amendment above. Acceptance: distinguish completed source work, retained qualification evidence and remaining repairs; remove superseded implementation tasks and authority rules without losing requested future features. Boundary: this file only. Parallel read-only review owns native access, extension, Admin and delivery; the primary agent owns integration and checks. Initial checkpoint: 15 minutes. Intended validation: complete-diff review, local links/fences, repository and whitespace checks; no product builds/tests or installed campaigns. |
| Eight-hour alignment results | Component source/diff reviews and the primary combined review completed; independent final native-authority and delivery-evidence reviews found no required corrections. All 20 window commits are covered; all 46 local links, code fences, R01–R27/UX01–UX10 coverage and the retained Workbench blocker passed document checks. Arbiter and optional automated-installation sections match the prior committed plan; HEAD stayed fixed. `scripts/check-repo.ps1` passed for 2,763 public files with bytecode writes disabled, and Git whitespace checks passed. Only this plan changed. No product builds/tests, installations or artifact-signature/hash revalidation were performed. |

Earlier planning sessions exposed no AIRK MCP tools and used scoped local searches and live reads. For the 13 November Workbench amendment, deferred AIRK discovery and `status` succeeded for collection `airk`, version `1.8.35`, project binding `e2d64c74e7e0cfd74cc288a554db34f505c4d94ec72efbbc3b896eea928cb856`, publication `airk-r1:4b9af3a7b2d5a72432e93246a61e03e2:640:a7912532910609b009b88caaeffb41dfdcd44aa638fc250e71e9bd4813c0c82e`. Scoped file/symbol navigation and the review excerpt were checked against saved/live contents before editing; collection freshness remained unavailable. Discover MCP again when implementation begins. Git inspection used a process-local `safe.directory` override without changing global configuration. Preserve unrelated work.

### Current implementation checkpoint (15 November 2026)

Execution is resumed through the user's extended deadline, 15 November 15:05
UTC, with a local installer set requested for morning testing. The selected path
is independent Arbiter Focus (Qwen3-Reranker-0.6B) and Arbiter Context Compact or
Large (Qwen3-1.7B/4B). Implement and test that path directly; the old four-model
catalog and broad bakeoff are superseded. Source integration, actual model
artifacts, native calibration/goal gates, current runtime/client/platform checks
and installers remain required. Full 1.7B synthetic reference and Focus FP32
numerical export have passed; these are not task-quality or release passes.
The execution ledger owns exact receipts and current blockers.

The cancelled old205 FINAL run is partially consumed and cannot be reused.
Fresh selected-Context data now has an independently reserved CAL/confirmation
split, with opaque source alignment completed for100 questions in each half.
Human terminal-semantic gold remains0; unsupported outcomes remain unsupported.
Local packaging produces test candidates; public publication still requires
explicit authorization and the complete release gates.

The following is retained historical checkpoint evidence, not current execution
state. At the earlier pause, the user requested the expanded architecture
guide and landscape Word edition. Reviewed source milestones after `b5f9a946`
are recorded in the execution ledger; the R2 binary pair retains its original
`b5f9a946` identity. Source commits do not replace or requalify that artifact. All four
TRAIN/CAL raw captures completed 126/126 finite complete-readout rows with natural
exit. The native CAL-only fit returned `unsupported_no_positive_safe_margin` for
all four models; no calibration asset or profile activation followed. Unknown
Read outcomes remain UNKNOWN, not semantic negatives. A1's original205 quality
failure, unsupported Arbiter calibrations and unproved final turn reduction
still blocked release/model promotion. At that checkpoint fresh FINAL and
100-goal fixtures were sealed and unconsumed; the later cancelled205 run and new
selected-path reservations above supersede that freshness statement.

The fresh matched debug pair R2 completed170.194s from `b5f9a946`, builder source
`41b6e453...397c` over1,739files, under
`artifacts/advanced-split/runtime-current-context-r2`. Earlier R37 actual
single/many/Open CLI/pipe/HTTPS MCP and R41 Admin sign-in/read/cross-plane passes
retain their own frozen identities. Fresh full-client preflight R2 exposed a
stale ORT 1.22.1 harness expectation against approved native 1.30.0. Workbench R2
exposed an old-shape check and R3 a whole-packet verification projection defect;
those failures remain failures. Source-projection controls now pass 68 tests.
The later39.65s Workbench R4 diagnostic proved actual `file_info` refusal
`QUERY_SCOPE_CONFIGURATION_REQUIRED`; the service selector-route correction is
mounted and passes the R54 W4/Catalog/Open explicit-selector regression (1/1).
R54 also passes combined scoped Clippy and three query/route controls. No fresh full-client or
Workbench transport pass is inferred from source tests.

R46 lightweight/workspace all-feature Clippy passed1.407s/28.482s. R47 full-workspace Nextest selected 4,373 tests but was interrupted after two failures:
remaining allocation-clock comparison and ambient-install-dependent CLI refusal.
It is not a full-workspace pass. R49 scoped CLI Clippy passed 36.568s; the isolated
discovery control passed 1/1, and all five affected clock/refusal/parity controls
passed 13.010s test time (43.741s command). Their actual receipts are in
`artifacts/advanced-split/receipts/cli-fixture-repairs-r49/`. The original R47
failure and unrun remainder remain in `receipts/workspace-tests-r47/`.

The ANN defect is now reproduced and corrected at its native owner. R48's
independent 64-orthogonal-vector regression failed at the 49th insert: reserved
seed backedge pruning stranded committed live nodes. R50 scoped Clippy and all
11 mutable-graph regressions pass. R51 scoped Clippy passed 31.423s and five
cache/readiness controls passed 1.441s test time (48.948s command), retaining
Kernel image `8b63b64b...cfc632b3`; receipts are in
`receipts/ann-connectivity-repro-r48/`, `receipts/ann-seed-fix-r50/` and
`receipts/native-regeneration-r51/`. Actual zero-forward regeneration completed
naturally 67.966s with one owned PID and 291MB peak: all 378 vector bit patterns and
366 original sources stayed exact. The regenerated full 378-query self-vector
probe completed 24.78s with exact recall and self recall 1.0 at both k10 and k64,
versus old k10 recall.6603/k64 recall.6155/self recall.611. Its complete result is
`models/ann-self-vector-probe-r1/execution-r5-full/`. This proves that graph
sample and preservation boundary, not question retrieval quality. Neural DEV
question evaluation on the corrected graph has not run; the original205 result
is not reclassified.

The earlier visible-prefix candidate remains failed DEV:49.2% mean recall,
6/20complete,44alignment refusals retained. Native TRAIN preparation now emits
1,262units and all1,789parents, including20explicit empty originals, with zero
forwards. A separate weak-parent-bag preparation retains all 315fixed rows but
admits only 99 (96QASPER/3Requests) under conservative masks; its population and
objective confounds are explicit. No second encoder training is authorized or
running while the ANN result and candidate prerequisites are reviewed.

All 13 planned shared UI routes have source implementations. Scope/root binding,
final-view confirmations, remaining reviews/tests, actual I3 scope-packet/DOM
adoption and fresh asset seals are still pending integration. Browser binding
uses the actual Admin grant source at combined `selection.selection`, with
full effective index/project rosters; aggregate publication authority has a
separate native digest domain. Current source controls pass 24 and Admin
typechecking passes. Actual I3 lexical capture R4 passed with complete native
catalog/grant/read packets, distinct grant/aggregate identities and managed
Stop/fixture cleanup. The unchanged pinned packets pass the current controller
and asynchronous Web Crypto owner. The separate DOM attempt failed before
Search mounted (browser exit during navigation); browser exit/profile cleanup
were observed, but no current DOM pass is claimed. Earlier 87 host/three Chromium Answer presentation
passes and asset seals retain their older source identities. No current UI,
installed/platform/package, final-workspace or release-publication completion
is claimed. The following older checkpoints remain historical evidence.

Source checkpoint `6e73dd25` is an unpublished 1.9.0 candidate. A1's frozen
absolute retrieval-quality gates failed and still block model promotion. The
planning rows and §1.1 below retain the earlier alignment and artifact identities;
they are not current-source qualification.

On 14 November, A6 fixture R8 completed five development conditions: ordinary
follow-up 1/9, deterministic packets 3/9, small Intern 2/9, small Strands 2/9
and large Intern 3/9. Large Kev completed eight turns before its ninth call
exceeded the original I2 deadline with unknown inner work. Its poisoned session
and fixture closed; that incomplete condition remains separate. The five
completed conditions do not demonstrate the required turn reduction. At that R8 checkpoint, the original-deadline consumer repair, joint
context-action runtime and mixed-index Answer execution were outstanding; their
later source/transport checks retain separate identities. Final-100 acceptance
remains outstanding.

The checkpoint preserves the mandatory initial Search receipt. Core's current
/2 joint-action and whole-selection allocation contracts precede consumers;
all 281 Core tests pass, plus 51 focused native consumer tests and two current
CLI comparisons. Workspace Clippy passes on those frozen inputs. These are
scoped implementation checks, not complete transport qualification. Mac R11's
eight-crate Clippy passed in 86.51 seconds; after repairing the receipt runner,
R13's test-only batch passed 47 tests. That Mac evidence predates the new Core
and deadline consumer changes and remains tied to its original source seals.
Workbench source navigation passes 79 focused units and one actual Chromium DOM
test in the verified checkout-owner context; installed-editor evidence is pending.
The [execution ledger](../history/campaigns/simplify/one-process-ledger.md) retains the evidence;
installed, platform and publication acceptance remain separate.

### 1.1 Committed baseline and retained qualification at the eight-hour cutoff

The alignment covers these 20 commits, selected by committer time in the ledger's fixed window. Read commit diffs together with current source/tests: an earlier intermediate refusal or design note is not the final behavior. The previous uncommitted Workbench amendment remains part of this plan; no production changes accompany this alignment.

| Commits | Implemented change or evidence disposition |
| --- | --- |
| `b72b3dcf`, `71d5ca12` | U103 contract and 1.8.34 implementation: new-index setup atomically creates a readable same-name set; Admin has Make readable/progress; Explorer has automatic scope, live work/status, job/watch actions, Usage and Activity; session control relay follows the applicability table. These do not repair default Workbench routing. |
| `6fc3d356` | Records the 1.8.34 installer/VSIX build from `71d5ca12`. Historical artifact evidence used by the original review, not the current candidate. |
| `951c1191` | U104 union of checked indexes/sets, visible readable sets for otherwise unreadable indexes on Apply, Save as index set and the initial Explorer Agents workflow. U105 subsequently replaces its grant/reconnect-based agent setup with open connections and defaults updates. |
| `40298c6a`, `03c5bc8b` | U105/U106 contracts and description storage, retained credential/state fixtures and lazy description layer. Untouched catalogs/records retain their prior representations; this is not permission for unrelated state-format changes. |
| `c6f121ba` | Single-index open authority, admission, worker installation and separate agent selection leases; whole enabled sources without inventing project memberships. |
| `63c9620f`, `c4a35362` | Combined-open contract and implementation: agent-owned project-free members with their own authority/cursor domain, publication checks and shared budgets. |
| `8bb0bc70`, `235433cc` | U105 Steps 5–6 contracts and service/CLI/HTTPS/MCP implementation: open enrollment, connection/defaults information and CAS, `agents connect --open`, `agents default`, `tools call --index/--set/--connection`, `library describe`, paginated `list_indexes` and injected `OpenReader`. |
| `2f0c56da` | U105 Step 7: Explorer connects Claude Code/Codex/Copilot, follows applied window scope through service-owned defaults, exposes agent choice and index/set descriptions. Follow failure is distinct from successful scope Apply; healthy connections need no reenrollment/config rewrite for defaults changes. |
| `6575c594` | U108 informational scope/set-size notes in Explorer and Admin, based on observed concurrency, deduplicated membership and explicit lower bounds. Adds a small pure Admin test suite; no new hard scope limit or complete DOM/journey suite. |
| `49da095c`, `e55bbe14` | U107/U108 contract and behavior for `limit_per_index`, bounded concurrent member reads, `index_name` and `elapsed_ms`; U109 choice-off narrowing and unique case-insensitive name fallback; U106(f) open HTTPS connections survive catalog-revision moves subject to current admission. |
| `13c8f371` | Workbench explicitly named index/set entries, complete result/selection copies and exports, and schema-declared Max results per index; Explorer Search exposes the per-index control. Named selection support does not fix §6.1's ordinary project entry and is not persisted across reloads. |
| `c6ab099c` | Removes the U105-added Core/MCP module cycles without broadening the boundary baseline; contract types move to the Core leaf owner with compatible re-exports/serialization. Further restructuring remains separately gated. |
| `44b97e6e` | Native/extension/lockfile version 1.8.35 and current release, agent integration, CLI/MCP and extension documentation. Older introductory guidance still needs P9 reconciliation. |
| `adfbf855` | Records the local signed Windows installer and universal VSIX built from `44b97e6e`, with the validation and limitations below. |
| `860dc4e6` | Commits reviews, plans, capture/design artifacts and planning records. It does not implement the shared UI, remaining installer features or Arbiter. |

**Retained checks and artifacts.** The [existing execution ledger](../history/campaigns/simplify/one-process-ledger.md) records Windows formatting, workspace Clippy in default and `local-inference` configurations, selected native library checks, three actual open/per-index `combined_reads` integrations (46 others filtered out), eight `admin_plane` cases, 936 extension cases, and 1,111 Python tests with 20 skipped, plus Admin asset/repository/version checks. Logs are under `artifacts/rc1835/`. Initial checks used `13c8f371` plus the version bump; the cycle correction `c6ab099c` received follow-up Core/MCP, Clippy and boundary checks. The retained `boundary.log` is the initial failure; the ledger records the subsequent pass against the unchanged baseline. Do not label every retained log successful or relabel these runs as fresh HEAD qualification.

Both build receipts identify source `44b97e6e` and `dirty: true`: `artifacts/local-service-installer/20261113-123817/receipt.json` and `artifacts/local-vsix/20261113-124856/receipt.json`. The VSIX receipt lists only ledger/Codex planning documents as dirty; the ledger attributes the native receipt's dirty status to that documentation work, but its receipt does not enumerate those files. Signing receipts record local Authenticode validation for service, CLI, uninstaller and installer. The universal VSIX has no Marketplace signature before publication. These are inspected retained receipts, not new artifact-hash/signature checks; R13/R25's sealing gaps remain open.

Full workspace tests, installed-editor/real-client open-connection qualification, macOS/Linux, hosted CI and publication are still unqualified by these records. The user's subsequent installation report and §6.1 failure are additional installed observations, not a passing qualification campaign. U103–U109 source work and successful Windows packaging do not close R01–R27. Preserve the existing tests and improve only the named missing regressions/acceptance boundaries.

Container input coverage also improved: the Dockerfile and checked-in input roster now explicitly include the credential/open-access fixtures, both description-layer schema fixtures and combined-budget wire fixture. Builder/checker Python import closure, split metadata/entrypoint and container smoke migration remain R12 work. The unchanged old platform selectors remain R26 work.

## 2. Rules that govern every package

Follow [CONTRIBUTING](../../CONTRIBUTING.md), [architecture](../architecture/architecture.md), [simplification](../history/campaigns/simplify/simplify-plan.md), [split contracts](contracts.md) and the affected component's `CONTRACT.md`. Some current prose and selectors are stale; correct their ownership claims in the package that owns them rather than blindly running an old `airk-cli --lib` selector.

- Keep release stabilization and structural work in separate changes. Do not use this plan to start later simplification milestones or extract crates. Any necessary presentation/transport untangling is an explicit behavior-preserving step with goldens, a reproducible move script when appropriate and its own review gate. Observe the S1 stop/review rule and existing approved exceptions.
- Contract changes land first, separately from consumers. U105/U106's D8 exception applies to their recorded scope; it does not authorize Arbiter state, an embedded-admin protocol, portable installation identity or arbitrary I4 changes. Preserve `airk-state/1` with retained-fixture identity proof, or obtain the applicable new-contract decision before implementation.
- Preserve exact bytes for persisted/digested formats and parsed equality for other structural goldens, normalizing only reviewed transport identities/timing. Do not change structural-step assertions. Expected operation sets and compatibility cases are independent checked-in expectations.
- Keep one resident service and the existing two executable products, `airk` and `airkctl`. **The extension may download, verify and invoke the official service installer when the user chooses automated installation**, with equally available manual installation and deferral. This supersedes the blanket prohibition on extension-assisted installation. Native installers retain placement, registration, compatibility, recovery and installation authority; the extension does not reimplement them or become an indexing/inference authority. Ordinary native functionality continues through verified `airkctl`; §8.5 defines the narrow bootstrap while it is absent. Installing/updating/activating the extension never silently installs, updates or removes the service.
- CLI, Workbench/Explorer, Admin and MCP use canonical handlers. Audit complete input catalogs, status/configuration, provenance, readiness, coverage, continuations, errors/retry evidence, structured views, JSON/Markdown copies and exports whenever a read contract changes. Preserve intentional authorization differences between planes; parity never exposes management to public MCP.
- Collection/root/source isolation, indexed revisions, original locations, budgets, ownership, cancellation and read-only source behavior remain authoritative. U105 choice-on has its explicitly accepted broader agent access, described below; do not falsely promise workspace-token isolation there.
- DiskANN remains the selected final disk-backed vector engine. Neither these repairs nor Arbiter change that decision or turn a bootstrap adapter into a qualified final engine.
- Serialize Cargo/build/platform batches through one owner. Independent investigation, source work and review can run in parallel only on assigned files. Freeze all consumed inputs before validation; implementers stop editing them while the batch runs.
- For each delegated assignment record one component and its contract, allowed and excluded files, the exact T0 command, goldens, consumed inputs and done condition. Keep behavior steps around 25 files/1,500 changed lines excluding generated output; subdivide the packages below when necessary.
- Do not restart the stopped installed-editor repair campaign named in `docs/research/installer-stop-2026-11-09.md`. New release acceptance journeys need their own frozen commands and scope; resuming that historical campaign still needs explicit authorization.

## 3. Entry gate and decisions

### 3.1 Preserve the implemented U105–U109 authority and read contracts

All seven U105 steps now have committed implementations (§1.1). Use their existing source, tests and retained evidence as the starting point; remaining work is the specific repair/qualification backlog, not another implementation of those steps. The [open-access specification](open-agent-access.md) has a U109-amended goal but retains older paragraphs; use the current native decision code and recorded amendments when reconciling stale wording.

Retain these U105/U106 invariants from [open-agent-access.md](open-agent-access.md):

- Old grant-bound connections continue to work. A predecessor refuses a ledger containing an open record. Ledgers without open records and catalog objects without descriptions retain their prior serialized bytes/digests.
- New/migrated open connections start with `agent_choice: off`. Omitted selectors read the stored default scope; explicit selectors may narrow to a nonempty subset of its resolved indexes, after set expansion. Outside indexes refuse `agent_scope_choice_disabled` with the outside members named. Off still hides `list_indexes` from `tools/list` and refuses direct invocation; an unset default refuses `agent_default_scope_unset`. Preserve these U109 rules in both schemas and execution.
- Names resolve by ID, then exact name, then unique case-insensitive name; ambiguity/unknown names refuse. Inputs allow at most 32 index selectors and 32 set selectors, subject to the existing resolved-selection limit. A named index reads all enabled sources; a set expands its members as whole indexes. Choice-on permits every index owned by that OS user; workspace defaults are not an access-control boundary in this mode. Direct local-owner selectors are separate from a connection's choice-off authority.
- Defaults are service-owned, revision checked and effective on the next call without credential-generation changes, reconnects or agent-file rewrites. Nonces remain bounded, leased by connection/resolved scope/catalog revision, expire after the specified 300-second idle interval, and are revoked on the relevant defaults/revision/revocation changes.
- Descriptions remain optional, limited to 1 KiB with the specified control-character rules; absent descriptions are generated for display, never eagerly persisted. Description edits can invalidate catalog selections and must exercise the repaired reselection paths.
- `list_indexes` returns bounded revision-bound index/set pages with names, descriptions, source roots and catalog-only readiness; that field is not proof of indexing/semantic readiness. `limit_per_index` allocates the requested result count per member; the product must fit the explicit overall `limit` or its derived default and the existing 100-result maximum. Bytes, deadlines and verification budgets stay shared. Member reads run under bounded query concurrency and return in canonical order; names are display metadata and elapsed times are timing, not provenance identities. Omitting the new field preserves prior budget/cursor encodings.
- Open HTTPS connections follow current catalog issuance without requiring reenrollment on a catalog revision move. Revocation, pending fences, shutdown and current per-call authority still apply; grant-bound connections retain their captured fence. Tool visibility is refreshed by a fresh `tools/list` or reconnect; no `notifications/tools/list_changed` is currently emitted. Defaults changes take effect on the next call independently of that cached visibility.

Preserve existing mixed-index/set, source-expansion, deduplication, empty/invalid-scope, revision, publication/continuation, partial-failure, budget and isolation coverage. Three actual CLI/pipe/HTTPS combined-read regressions have retained passing evidence (§1.1); they do not establish complete W4/A2/native/installed-client parity. Add only missing cases needed by a consumer or a review finding.

### 3.2 Decisions to land before dependent implementation

These are concrete resolutions or evidence gates. The later end-to-end authorization permits completing the in-scope decisions without another user-approval checkpoint. Record each concrete choice and its reviewed contract before dependent implementation; do not treat authorization as completed review or qualification. Existing recorded approvals remain valid.

| Decision | Proposed resolution and prerequisite |
| --- | --- |
| Shared UI and embedded authority | Prefer one presentation source packaged into service browser assets and the VSIX, with browser I3 and a narrow editor adapter through verified `airkctl`. Reuse canonical native session/operation owners; review any missing I1/I2 bridge contract, applicability and identity custody before consumers. Browser I3 retains its HTTPS/origin/anti-framing protections. No service-delivered mutable script gets a privileged editor bridge; no browser launch code, cookie or native request key reaches the webview. |
| Explorer replacement boundary | Inventory every existing route, command, persisted recipe/plan and editor action before migration. Remove duplicate screen implementations only after a reviewed surviving owner passes. Workbench remains unless separately migrated; browser absence of editor capabilities is explicit. Any intentional workflow loss needs a release-scope decision, not a hidden consequence of replacing navigation. The optional compact view reuses shared components. |
| Portable setup contract | Provide a public, verified manual setup/start path over the same native ownership machinery. “No-install” means no installer executable, elevation, VS Code, Python or required OS startup/PATH/trust integration. Explicit manual setup may create private service state and an authenticated discovery record; document those effects. Approve its I2/I4 representation, collision rules and cleanup before writing code. Do not hand-author install JSON or teach users private roles. |
| Silent defaults and consent | `--silent` suppresses interaction and selects documented defaults; it does not imply destructive predecessor/reset approval or certificate trust. Existing explicit acknowledgment flags remain required where the frozen install policy requires them. Missing acknowledgment is an actionable nonzero refusal without effects. Any different destructive-consent policy needs a recorded decision. |
| User-selected installation and bootstrap | The user has authorized this product option: Download and install automatically, Install manually, or Not now. Define the bounded extension bootstrap for verified release discovery/download/installer invocation without an installed `airkctl`. Reuse native installer authority, preserve trust/native-execution gates and qualify the actual target machine's headless entry point. Review any needed release-manifest/adapter contract before consumers; this is not permission for unattended activation-time installation. |
| Installation policy precedence | Use split-plan §9.2 for same-build repair and compatible split upgrades, with explicit reset for downgrade/incompatible state and the reviewed predecessor rules. Remove contradictory current guidance that still claims every same-build split install resets. Confirm the exact approved matrix in the execution ledger before changing admission. |
| Retained data and publication recovery | Prefer receipt-bound proof within existing formats. If R06/R08 need new authenticated tombstone/receipt fields, review that contract separately; no arbitrary adoption of nonempty folders or weakened pointer verification. |
| Arbiter contract/state/trust | Decide the versioned advice/configuration/status/provisioning shapes, authenticated asset-catalog mechanism and state identity/regeneration boundary before consumers. No blanket D8 exception follows from U105. |
| Arbiter qualification | Freeze task-specific numeric quality/coverage/critical-evidence-recall/overhead floors, native backend choice and measured resource profiles before final evaluation. No invented hardware minimum or model-card benchmark counts as AIRK evidence. |
| Website URLs | Use the requested download URL exactly. Serve `help/html.index` as HTML, including correct content type; also provide conventional `help/index.html` as an alias. Do not silently correct away the requested path. |

## 4. Ordered implementation packages

This is a dependency order, not one large patch. Each substep finishes source review, a batched reproduction, one coherent correction, complete-diff review and its scoped checks before handoff. Shared-contract steps precede their listed consumers.

| Package | Scope and dependency | Exit evidence |
| --- | --- | --- |
| P0 — Baseline and test ownership | Preserve the committed U103–U109 and 1.8.35 evidence in §1.1; pin affected tests/artifact boundaries and restore cheap test ownership from R26 early enough to validate repairs. Diagnose unavailable AIRK MCP tools and restore verified initialization, catalog and status access for this workspace; distinguish live service recovery from a cached host startup failure. | Baseline/receipt identities recorded; no repeat of completed U105 implementation; each R item has an evidence-backed disposition and no zero-test success. MCP recovery retains actual status/project/publication evidence and names any required host reconnect; do not claim root-cause repair from a successful restart alone. |
| P1 — Targets and read authority | R01–R04, R11, R19; native outcome/recovery contract substep first where needed. | Composed removal, delayed scope switch/reselect, delayed lease acknowledgment and stale UI cases prove intended targets/authority survive. |
| P2 — Lifecycle and install transaction | R05–R10, R24; placement exclusion observation; Unicode operations; retained-data/replacement ownership. | Durable transitions and failure reporting proven at cheap seams, then the required wrapper/package boundaries. |
| P3 — Packaging and gate integrity | R12–R13, R25–R26; hosted Inno risk, notice inventories and cold-client selection. | Fixture-driven scripts/import closure and identity tests pass before any native/container rebuild. |
| P4 — Read/recovery parity and open-access qualification | R14–R18, R20, R27, required default Workbench route repair (§6.1), and the residual client/scope/parity gaps in §6. Preserve already-served U105 Steps 5–7 and U107–U109 inputs/results. | Default Workbench project reads pass the real-native regression; full canonical/native/actual transport results and input catalogs agree; defaults, narrowing and client refresh behavior qualify without reimplementing the baseline. |
| P5 — Admin reliability, compact UX and Help | R22/R23 plus the full Admin UX review and §7.3 UX01–UX10. Include §7.3.1's new native split/set behavior and §7.3.2's qualification of existing independent set deletion; implement only uncovered gaps in separate steps before shared UI consumers, with any needed contract change reviewed first. P9 owns shared Help content/generation; correct misleading instructions before polishing their display. Extend the existing pure Admin tests with deterministic frontend behavior coverage before bundling; depend on outcome/target fixes where consumed. | Named setup/search/management and Help tasks work with full evidence; a completed split confirms both result indexes in the original-named set, and set deletion preserves its member indexes across the required matrix. Keyboard/race cases and §7.6 viewport/scroll targets pass. Every reviewed screen/topic/tool has a disposition. |
| P6 — Shared Admin/Explorer presentation | R21 plus expanded requirement 0 and the combined proposal. Inventory surviving workflows, review host contracts, pilot shared presentation, then migrate and retire duplicate implementations in gated steps (§7.5). | Actual packaged VS Code and browser use shared screens; retained Explorer workflows, host capabilities, separate scope authority, offline startup guidance and compatibility pass. Browser protections remain; no renderer-only or command-dispatch proof. |
| P7 — Platform installers, silent mode and optional extension setup | User requirements 2–3 plus §8.5's user-selected download/headless install and manual/defer alternatives. P2/P3 and P9's verified release metadata precede qualification. Separate native installer ownership from the narrow extension bootstrap. | Interactive and exact `--silent` entry points work on supported hosts; a clean machine without `airkctl` can complete the opted-in extension flow. Manual/Not now choices cause no installer download or execution; failure/recovery and no-TTY cases are explicit. |
| P8 — Portable service ZIPs | User requirement 4; approved public setup contract, P2/P3 and platform verification. | Clean non-admin host with no installer/VS Code follows included instructions to healthy service, CLI indexing/search and browser Admin. |
| P9 — Product help, download site and release wiring | User requirements 1 and 5 plus the Admin Help review and §8.5's official installer discovery/compatibility metadata. Correct shared content first, add host-aware guides with P5/P6/P7, and draft from implemented behavior as packages land; finalize against the frozen candidate. | Same applicable help content in product/static site; task-findability/continuation/schema checks, exact URLs, verified release assets, extension installer selection and real command examples pass. |
| P10 — Arbiter | User requirement 6; staged work in §9. Preparation can run alongside unrelated source work; final integration follows canonical read/lifecycle fixes. | The bundled encoder, independent Arbiter Focus and Arbiter Context Compact/Large meet their separate quality, lifetime, platform and package gates. |
| P11 — Final qualification and publication | All requested feature gates plus unresolved-review dispositions closed; versions/docs/assets frozen. | Ordered host/package validation, authorized release workflows and verification of downloaded published bytes/site/VSIX. |

Parallelize by component, not by starting every package. For example, native authority investigation, installer investigation and Admin behavior tests can proceed independently; P1/P4 cannot concurrently edit the same selection/session files. Model preparation uses a separate bounded resource schedule and never competes with a native validation batch.

## 5. Review repair map and required regressions

At the eight-hour cutoff, none of R01–R27 has a complete evidence-backed closure. The affected source review confirms that the U105–U109 additions do not repair the named causes; unrelated touched lines and new open-agent tests are not closure. R12 has the narrow fixture-input improvement recorded in §1.1. Retain all rows below, their original reproduction identities and the native/transport regressions still required.

The IDs below correspond to the numbered headings in [the review](codex-review.md). Its cited locations describe the reviewed revision; follow the live owning module before editing.

| ID / package | Owner and complete correction | Required regression / done condition |
| --- | --- | --- |
| R01 / P1 | `packages/vscode/src/serviceExtension.ts`, `airkctl/agents`, `crates/airkctl/src/agents/manage.rs`: carry reviewed file/server-key identities through removal, including retired stdio entries; report each repair/removal error. | Composed Reconnect with healthy, repaired, orphaned and retired entries across clients removes only selected failures; unaffected entry bytes remain identical. |
| R02 / P1 | Extension `windowScope.ts`, read adapter and `explorerController.ts`: suspend prior automatic read admission during a backing-binding switch; distinguish explicit multi-index selection. | Defer and fail every B-resolution stage after A; checking/failed B contexts never read A. Include successful switch and explicit-scope preservation. |
| R03 / P1 | `crates/airkctl/src/cli/session.rs` and native selection mutation: serialize select/release/reselect or enforce selection generation at the mutation, before any grant. | Barrier-paused A read resumes after B selection or clear; native authority stays B/cleared. A post-grant UI check cannot satisfy the test. |
| R04 / P1 | `airk-https/admin_plane`, `airk-endpoint/admin_contract`, Admin envelope consumers: exhaustive typed outcome classification rather than suffix heuristics. | Real `CatalogOutcomeUnknown`, `SourceChangeResolutionOutcomeUnknown`, `SourceChangeBusy`, accepted and completed shapes traverse handler/UI; setup/Make readable do not advance until reconciled. |
| R05 / P2 | `airk-service/src/service_runtime.rs` lifecycle owner: accepted shutdown notification is independent of reply delivery; preserve request idempotency and original receipt. | Fail response writer immediately after durable acceptance; observe drain and settlement without a second request or manufactured restart. |
| R06 / P2 | `airk-service/src/setup_role/{mod,files}.rs`, Core I4 contract if needed: receipt-bound recovery across prior/new record and pointer states. | Real filesystem interruptions immediately before/after both publication writes resume correctly; ordinary mismatches and unrelated records remain refused. |
| R07 / P2 | `airk-installer/src/manual_start.rs`, verified install readers: resolve the I4 executable pair; handle development and future portable layouts explicitly. | Literal Windows `service/` + `bin/`, Linux equivalent and macOS bundle fixtures; actual installed no-argument service executable starts/observes the matching pair. |
| R08 / P2 | Setup uninstall/location admission: retain authenticated ownership evidence for supported keep-data reinstall. | Uninstall-keep → reinstall with real retained state/data/cache/log contents; foreign nonempty locations and forged evidence still refuse. |
| R09 / P2 | Setup preflight: compare candidate/existing build and state contract before draining or placement. | Same-build repair and compatible upgrade retain allowed state; downgrade/incompatible state refuse unless explicit approved reset; refusal causes no destructive effect. |
| R10 / P2 | `airkctl/src/uninstall.rs` and Windows wrapper: delegate to verified Inno uninstaller or an equally complete owned handoff, carrying keep/purge and operation outcome. | Launcher selection plus actual owned removal of binaries, user PATH entry and uninstall registration; failures preserve receipts and do not claim success. |
| R11 / P1 | `airk-catalog-control/src/catalog_admission.rs`, supervisor catalog acknowledgment: settle all current/previous lease obligations before pruning, or prove whole-family revocation. | Expire private exchange, reserve renewal without acknowledgment, close Index fence, process both actual revocations; commit readiness settles without weakening the fence or restarting. |
| R12 / P3 | Container builder/checker, Dockerfile and input roster: Python import closure, matched pair, admin seal, schema-3 metadata, supported role entrypoint and current `airkctl` smokes. | Execute current-version driver with fixture binaries and audit imports/COPY inputs before Docker; preserve fixed approval pin and narrow input roster; final image smoke proves the full boundary. |
| R13 / P3 | `build-local-service-installer.py` and canonical runtime builder: share staged-runtime checks/sealing with one Cargo invocation, including CLI imports and embedded-model verification. | Inject native/admin/static drift between compile/sign/stage; refuse successful receipt. Separate frozen identities and exact signed output hashes describe the artifact actually produced. No claim that reviewed 1.8.34 bytes were mismatched. |
| R14 / P4 | Extension session and `WindowAssistance`: notify on every session generation retirement/replacement; clear subscription and sequence state. | Real session with fake framed children subscribes on child 2 and receives its events; detached child 1 cannot deliver stale observations. |
| R15 / P4 | `airk-frontend/src/project_client.rs`, `airk-mcp/src/unified.rs`: represent both catalog-session and selection-session single-index authority without inventing persisted grants. | Complete one-index native/CLI/W4/A2 help, status, diagnostics and parse results agree, including timeout/refusal paths; separately cover combined and U105 open paths. |
| R16 / P4 | Core read-retry decisions and extension `readRetry.ts`/`explorerEvidence.ts`: extend semantic validation from shared Rust-emitted cases for both authority kinds, including selection single-required-member decisions. | Exact active authority, original deadline and one authorized retry preserved; stale receipts, uncertain execution and mutation replay refuse. Hand-written semantics remain tested against the shared cases. |
| R17 / P4 | Admin mutations/session secrets and I3 envelope: preserve an opaque recovery handle before dispatch for non-journaled keyed operations. Contract step first. | Native acceptance, two lost replies and receipt lookup through actual handler recover the same operation without a new key. Expired/foreign handles refuse honestly. |
| R18 / P4 | Admin response projection: redact server-held caller/request keys consistently on generate/apply/receipt and all outcome paths, retaining allowed native evidence. | Actual catalog/setup response fixtures prove no key leaks; opaque recovery handle and all non-secret provenance survive. `RequestEpoch` stand-ins are insufficient. |
| R19 / P1 | Admin `activity.tsx`/`indexLibrary.tsx`: bind records/pages/actions to accepted object identity, namespace/revision and request generation; invalidate/key detail state on selection. | Reverse-order A/B reads, pending action then selection change, filter/reload/continuation overlap never pair A details with B actions or overwrite a newer list. |
| R20 / P4 | Admin API/bootstrap/session adapter: catch body failures, preserve observed status and terminate auth on observed 401 even if body parsing fails. | Read/mutation/bootstrap body rejection always settles UI state; final bootstrap error is visible; unknown mutation outcome retains recovery and is not replayed. |
| R21 / P6 | Admin/Explorer host and contract owners: replace the nonfunctional Simple Browser route with §7's shared presentation and controlled editor host, preserving the workflow inventory. | Actual rendered, packaged VS Code experience and real browser/header tests; successful command dispatch is not proof of display. Keep `frame-ancestors 'none'` and XFO DENY for browser Admin; preserve editor actions and startup/trust guidance. |
| R22 / P5 | Admin folder picker/modal owner: attach input ref, make background inaccessible and restore focus only to a connected opener. | DOM tests cover initial focus, Tab/Shift-Tab confinement, Escape and removed opener; keyboard journey passes. |
| R23 / P5 | Admin certificate command formatter: shell-specific literal quoting for PowerShell/POSIX paths. | Spaces, Unicode, apostrophes, dollars and backticks round-trip as literal data; tests never evaluate substitution payloads. |
| R24 / P2 | Windows Inno finalization: setup/verification/PATH errors propagate to failing installer exit; retain failed artifacts/receipts. | Inject failure through compiled Inno wrapper, including silent mode. A message box or source-string assertion does not establish a failing result. |
| R25 / P3 | `build-service-runtime.py` source seal: include compiled `scripts/signing-identity.json` and audit external production `include_str!`/`include_bytes!` dependencies. | Independently specified fixture changes signer policy and changes source identity; mutation during build is detected. Include future help/model/embed inputs in the same closure. |
| R26 / P0/P3 | CI selectors, moved component contracts and environment harness: restore actual extracted-crate test ownership; retain real subprocess tests for environment/exit semantics. | Compare selected test identities/outcomes before/after, require nonzero selections, update owner/visibility claims, preserve Admin integration target. Windows/macOS branches actually run there; backtrace/environment setters affect real child processes. |
| R27 / P4 | `airkctl` online-command admission: one canonical startup policy for tools/library/storage/folder/project families. | Running/exited/explicitly-stopped cases across families; automatic startup honors saved Stop, while version/status/offline diagnostics remain nonstarting. |

Relevant contracts: [setup role](../../crates/airk-service/src/setup_role/CONTRACT.md), [install layout](../../crates/airk-host/src/install_layout/CONTRACT.md), [install files](../../crates/airk-host/src/install_files/CONTRACT.md), [native command](../../crates/airk-host/src/native_command/CONTRACT.md), [install record](../../crates/airk-core/src/install_record/CONTRACT.md), [Admin handler](../../crates/airk-https/src/admin_plane/CONTRACT.md), [Admin contract](../../crates/airk-endpoint/src/admin_contract/CONTRACT.md), [airkctl](../../crates/airkctl/src/contract/CONTRACT.md), [IPC](../../crates/airk-ipc/CONTRACT.md), [service records](../../crates/airk-core/src/service_records/CONTRACT.md) and [read limits](../../crates/airk-core/src/read_limits/CONTRACT.md). Update a contract with any interface/state/invariant/lock-order/test-command change.

### 5.1 Other review recommendations: disposition and owner

All items below remain visible until closed. “Hypothesis” requires an observation, not speculative production code. “Follow-up” is a bounded decision package within this comprehensive plan, not permission to hide a release gap.

| Finding / classification | Package and required observation/correction |
| --- | --- |
| Current docs contradict split / required | P9: README/docs index, architecture, CONTRIBUTING/build guidance, Marketplace text and current release record describe actual extracted owners, `airkctl session`, separate public-read/Admin planes, real local signing and actual qualification. Preserve dated history and old receipts. |
| Admin behavior coverage incomplete / required | U108 added `npm test --prefix packages/admin` and pure scope-concurrency cases. P1/P4/P5 still need deterministic async-adapter/DOM tests for races, focus, outcomes, response bodies and journeys before another native rebuild. Preserve the existing helper tests; keep actual native/transport parity in addition. |
| Admin UX and combined UI reviews / required planning input | P5/P6/P9: use §7's UX and preservation maps plus both linked reviews. Track all main/detail/responsive screens, Help topics and tool references against their design/evidence. Concepts are proposed behavior; classify actual observations separately from source findings, usability hypotheses and qualified journeys. |
| Placement exclusion / unconfirmed hypothesis | P2: pause after prepare releases its process lock and before placement/completion; attempt Start and second setup. Test durable exclusion, expiry, recovery and CLI notice handling. If it fails, implement the smallest transaction-wide exclusion with ownership proof; do not widen timeouts. |
| Default Workbench route / required blocker | P4/§6.1: repair the source-confirmed route behind the user's installed 1.8.35 reproduction. A plain project entry must use the automatic or explicitly applied window scope when available, preserving explicit named selections and the no-scope fallback. Require new-index/default-entry reads through the actual Workbench adapter/session and canonical native handlers; Explorer success or mocked argv alone is insufficient. |
| Session queues / focused follow-up | P4: block reader/writer under a deadline and observe input/reply backlog, cancellation and exit. If unbounded admission violates budgets, design bounded backpressure with deterministic tests before changing queues; no arbitrary larger queue. |
| Agent-file concurrent edits / focused follow-up | P1, against the implemented U105 Step 7 caller: barrier between old-content check, temporary write and replacement; a concurrent user edit must survive or cause explicit conflict. Choose a platform-correct owned update/CAS protocol only after this observation; preserve unrelated entries byte-for-byte. |
| First-eight monitoring / required | P4: prioritize selected binding, expose observed subset/omissions and stale/not-monitored status. Ninth selected index gets progress or an explicit limitation; do not merely increase a hidden limit. |
| Broad hash normalization / reviewed follow-up | P4 parity harness: replace U95's blanket hex-token renaming with field-specific dynamic normalization. Negative cases change stable content/model/publication/revision hashes and must fail comparison. Preserve the record that U95 was approved, not a retrospectively failed fixture. |
| Unicode wrapper paths / required | P2/P7: correct UTF-8 JSON emission/reading; test non-ASCII default account folders, spaces and shell punctuation across wrappers without weakening canonical path/private-owner validation. |
| Hosted Inno `/NI` / unconfirmed host risk | P3: inspect/invoke the pinned 6.7.1 compiler's argument handling cheaply. Reconcile local/hosted flags before package build; retain the local rejection evidence without claiming hosted reproduction. |
| macOS login/first launch / completion gap | P7: finish qualified SMAppService and notarized first-launch/DMG setup paths; report actual consent and registration outcomes separately. |
| Interrupted Unix uninstall / completion gap | P2/P7: preserve an executable recovery path until native completion and wrapper-owned final removal; test interruption at deletion boundaries. |
| Admin events/rate limiting/operation coverage / completion gap | P4/P5: audit the checked-in operation applicability table, implement promised rows through canonical owners, and qualify events/session expiry/reconnect/sequence gaps plus bounded stream/rate budgets. Inject clocks/observations. No public-read endpoint management expansion. |
| Full transport parity / completion gap | P4/P11: native + actual CLI/session/W4/A2/HTTP-MCP comparisons, including one/many/open/grant-bound scopes, all supported inputs and failures; renderer mocks cannot close it. |
| Moved-program cleanup / completion gap | P2/P7: after verified new publication remove only receipt-owned old program files; preserve recovery executable and record locked/unproven leftovers. No installer relocation of index data. |
| Remaining predecessor roster / completion gap | P2/P7: complete split-plan §9.3 discovery/ownership proof for custom roots, registrations, launcher/standalone roots, editor caches, PATH/shell receipts, old custom data and trust. Preserve U72's narrow macOS unregister exception. Never delete by name alone. |
| Local/hosted notice inventories / completion gap | P3/P9: one reviewed inventory includes all shipping native, UI, model and embedded-runtime notices; compare exact packaged outputs for each route. |
| Removed cold-client regressions / completion gap | P0/P3: restore intended selected test identities and routine cold-client coverage; record why/where each campaign runs without multiplying full suites. |

## 6. Preserve open access and finish read parity

U105 Steps 1–7 are implemented. The remaining P4 work is the specific review repairs, default Workbench routing, client refresh/coverage gaps and full result/input parity. Preserve the existing native owners and fixtures instead of creating another open-access implementation.

| Implemented owner/surface | Preserve and qualify |
| --- | --- |
| Service and CLI (`235433cc`, U109 amendments) | Open dispatch, revision-checked defaults, complete `AgentConnectionInfo`, paginated `list_indexes`, `agents default`, `agents connect --open`, `tools call --index/--set/--connection` and `library describe` are served. Retain actual parser/session paths, complete page/omission evidence and ID/exact/unique-case-insensitive resolution. Expand only missing empty-default, narrowing/outside-refusal, union, defaults-change and continuation cases. |
| HTTPS/MCP (`235433cc`, `e55bbe14`) | Injected `OpenReader`, enrollment, `OpenBackend`, current per-call defaults/choice, open catalog admission and continuity across catalog moves exist. Preserve no `airk-https` → `airk-service` dependency and grant-bound authority. Existing actual-transport tests are retained; complete real-client and equivalent-result/input qualification remains. |
| Explorer (`2f0c56da`) | Connect/default-scope-follow, explicit agent-choice controls and description editing exist. Follow updates are serialized with newest pending scope winning; Apply success and following-connection failure remain separate. Preserve unrelated agent entries, trust/native-execution gates and healthy credentials; audit the still-open Reconnect/file-write and scope-switch findings. |
| Combined reads and search controls (`e55bbe14`, `13c8f371`) | Preserve per-index count/cursor identity, shared bytes/deadline/verification budgets, bounded parallel members, canonical order, names/timing, complete forms/results/exports and explicit named Workbench selection. The ordinary Workbench project route still needs §6.1. |

Retained actual-native regressions in `crates/airk-cli/tests/combined_reads.rs` are `open_reads_keep_cli_and_pipe_results_and_follow_connection_defaults`, `open_https_connection_follows_choice_and_defaults_on_the_same_session` and `per_index_counts_apply_to_catalog_and_open_reads_and_bind_cursors`. Their recorded three-test pass is useful CLI/pipe/HTTPS evidence; it is not a default Workbench test, complete operation-catalog parity or installed Claude/Codex/VS Code qualification.

Keep the current limitations explicit and owned:

- **Tool visibility (P4/P9):** no `notifications/tools/list_changed` is emitted. Fresh `tools/list` or reconnect refreshes client caches, while defaults/choice apply on each request. Reconcile older notification promises and qualify supported clients; if promised live notifications remain a release requirement, implement/test them as a bounded follow-up rather than claiming them delivered.
- **Browser Agents (P5/P6):** Admin remains grant-bound only. Migrate the relevant open-agent controls through supported browser/native authority and explicit host capabilities; Explorer success does not qualify the browser workflow.
- **Workbench persistence (P4/P6):** named selections are currently session-local and not restored after reload. Specify and test the intended restoration/expiry behavior before claiming saved-selection parity; preserve stored-session compatibility and never restore remembered authority as a grant.
- **Response headroom (P4):** combined capabilities is recorded near its 64 KiB bound. Retain that limitation, use a bounded observation to establish truncation/failure behavior, and repair only an acceptance failure; do not widen limits speculatively.
- **Current guidance (P9):** native Workbench Help still contains dated 1.7.0 text; some older U105 specification/contract paragraphs and comments still reject all choice-off selectors or promise notifications. Reconcile them to §3.1/U109 and current implementation without rewriting historical receipts.

P6 migrates these implemented controls into shared components while preserving behavior/receipts; it does not reimplement U105 or mix presentation moves with authority changes. Browser selection never silently follows an editor window or changes an agent's defaults. U103's readable-setup set and U104's union/save-set features remain distinct from the new split-grouping requirement in §7.3.1.

Freeze and compare a reviewed authority/input matrix: legacy grant-bound, W4 automatic, W4 explicit single/multiple, A2 single/multiple, open off/default, open off/narrowed, open off/outside-refused, open on/explicit, direct local-owner selection and no-selection help. Include success, not-ready, stale publication/catalog/defaults, revoked scope, refusal, safe pre-submission retry, uncertain execution, cancellation, continuation and budget truncation. Preserve U106(f)'s open-catalog continuity and current admission; it must not bypass pending fences. Use field-specific normalization and full result equality; browser key-custody redaction is a documented transport difference, not permission to omit other evidence.

### 6.1 Required P4 repair: default Workbench project reads use the window scope

**Status: caller correction implemented; native qualification remains a blocker.** The extension correction uses active W4 for ordinary Workbench entries and invalidates client/status/late results on implicit authority changes; the named four-file regression batch passes 81 selected tests. Actual adapter/session/canonical parity is still required below, and no installed-editor qualification is claimed. Current receipts and limitations are in the [execution ledger](../history/campaigns/simplify/one-process-ledger.md). The baseline investigation in [the review's Workbench recommendation](codex-review.md#other-recommendations-and-unresolved-questions) used source confirmation and the user's supplied Claude reproduction from installed 1.8.35. The failure affected evidence reads generally, including Workbench `/status`, which executes `airk_parse` with `schema: airk.parse.request/1`, `mode: execute` and `text: /status`; it is not a direct `status` call.

Reported installed evidence (13 November; retain the original report separately from future qualification receipts):

| Route/call | Reported result |
| --- | --- |
| Plain `airk` Workbench entry, binding `e2d64c74…`; `parse /status` with `--service-project` | Refused with `scoped_read_unavailable`. |
| `search`, `symbols` and `parse /search` with the same `--service-project` | Refused with `scoped_read_unavailable`. |
| Direct `status` with the same `--service-project` | Returns, but contains `index_error: index_read_unavailable` because the selection includes no index set. This is not successful evidence access. |
| `parse /status` with `--index airk` | Succeeds through the explicit index route. |
| `status` and `search` through a real `airkctl session` holding the window scope | Succeed. |

The report also records membership in the `airk` index set with whole-root scope and matching service-log refusals at 13:01:37 and 13:01:43. Those observations were not independently rerun for this plan. Temporary workaround: choose **Search scope: airk** or an explicit named selection of `airk` in Workbench; neither closes this blocker.

**Baseline root cause and repair boundary.** At the reviewed baseline, [evidenceSelection](../../packages/vscode/src/airkctl/tools.ts) let `openSelection` win first, but honored an active window scope otherwise only for `spec.windowScope` or the `airk-explorer` client. A plain `airk-workbench` project therefore emitted `--service-project <binding>`. [ServiceExtension's transport factory](../../packages/vscode/src/serviceExtension.ts) already supplied current `windowScope.active` per call for both clients; [Workbench execution](https://github.com/iokaio/airk/blob/618cb98e1a6b61efb7c0bdc03a74281e397523c0/packages/vscode/src/workbenchView.ts) sends the slash input to the native parser. The project route named no index set, so the reported catalog refusal was expected. The correction changes extension selection/caller handling; native membership/read-authority checks and wire/persisted contracts remain authoritative.

Required correction and invariants:

1. For a plain Workbench project entry, use the same successfully resolved automatic scope for the window's current index, or the user's applied scope, as Explorer. Send the read through the existing `airkctl session` without `--service-project` so it uses the W4 window grant. Check default/new/restored Workbench entry and project-switch call paths; reusing the registry project entry must not bypass the active scope.
2. Preserve explicit `openSelection` precedence (`--index`/`--set`) and the dedicated Search scope entry. When no window scope can be resolved, retain the existing project/reviewed-session fallback and its truthful native refusal where no authority exists. A refused, revoked or stale scoped request must not silently retry under a broader selection. Preserve R02's fail-closed automatic-switch behavior and existing revision/reselection, cancellation, budget and per-call scope checks.
3. Update [workbenchOpenSelection.test.ts](https://github.com/iokaio/airk/blob/618cb98e1a6b61efb7c0bdc03a74281e397523c0/packages/vscode/src/test/workbenchOpenSelection.test.ts)'s default-route matrix and return-to-project scenario. The two cited expectations currently pass `windowActive=false`: keep that no-scope coverage and add the missing `true` cases rather than merely replacing valid fallback expectations. Cover automatic and applied single/multi-index scopes, explicit named selections with an active window scope, and scope changes/clear/reconnect/refusals while a transport lives. Include a held-read/scope-change case: Workbench currently keys client invalidation to `JSON.stringify(selectedSpec())`, which can stay unchanged for a plain project while its implicit window authority changes. This is a source-review concern, not an additional installed reproduction; prove that late results and retained status cannot be presented as current authority. Review any affected selection label, structured result, saved turn and JSON/Markdown copy/export so the complete result and effective scope remain truthful; preserve stored-session compatibility.
4. Add a regression that creates a new index in the split service with its readable set/membership, obtains the real automatic window grant, opens the ordinary Workbench project entry and executes `/status` and an evidence read through the actual adapter and native `airkctl session`/canonical handlers. Include explicit `search`/`symbols` and slash `/search` siblings, plus the reported legacy-route refusal as a negative control. Exercise an applied scope and the explicit named-selection control. Compare complete canonical results with equivalent CLI/Explorer/MCP reads under the same authority, normalizing only documented transport identities/timing and preserving stable provenance, scope, errors, readiness and continuation/budget evidence. A fake transport, correct argv or a successful Explorer read alone cannot close the blocker.

**Validation and done condition.** First finish the caller/scope/test review, batch the missing T0 cases and reproduce the active-window misroute before the coherent correction. Pin one extension compilation and this named Node selection, extending it only for affected owners/new regressions:

```powershell
npm run compile --prefix packages/vscode
node --test packages/vscode/out/test/workbenchOpenSelection.test.js packages/vscode/out/test/windowScope.test.js packages/vscode/out/test/workbenchClientLifetime.test.js packages/vscode/out/test/airkctlSession.test.js
```

Record selected identities/counts and failure evidence. These existing tests mock native transport; they do not satisfy the native-handler gate. After correction, complete the affected T0/T1 batch, independent complete-diff review and input freeze before the scoped native integration/packaged Workbench check (§11.3). Record exact native commands and native, extension, harness and fixture identities in the existing execution ledger. Reuse unchanged native artifacts under their verified seals; this extension repair does not by itself require rebuilding or reinstalling the service. Done means the ordinary Workbench entry succeeds for the granted index/scope, complete results agree, fallback/explicit/refusal cases pass, and the native regression receipt is retained. Updating this plan or using the workaround is not completion.

## 7. Shared Admin/Explorer experience in VS Code and browser

### 7.1 Review inputs and intended product

Use the [Admin UX review](codex-admin-review.md) as the per-screen backlog, including its complete capture/design inventory, topic/tool map and acceptance criteria. Use the [combined proposal](codex-admin-extension-combined.md) for capability preservation, host differences, gains/losses and migration constraints. Its live Admin 1.8.34 and Explorer 1.8.35 source evidence must keep their original identities. Reconcile findings against the implementation baseline before assigning repairs; do not treat a concept image as existing behavior or source presence as installed qualification.

The intended result is one owner for shared pages, forms, validation, evidence rendering, navigation, accessibility and Help, packaged for two hosts. Replace the independent Explorer presentation progressively; do not merely embed management within another permanently maintained application shell. Preserve a small extension host and the richer Explorer workflows below. Explorer already uses an editor-tab webview, so full-tab placement is preserved rather than claimed as a new capability.

The expected gains are fewer duplicate fixes and explanations, coherent navigation and richer browser workflows. The costs remain two distributions, host adapters, compatibility/lifecycle tests and migration of stored state. A passive frame would lose editor context and service-unavailable guidance; a browser-only launcher would also introduce context switching. Those losses are not accepted by this plan. Workbench remains separate, including §9's contextual-answer requirement, unless its migration is explicitly reviewed. No maintenance-saving percentage, bundle improvement or remote support is established by the concepts.

Review the combined layouts before implementing their respective workflows:

| Scenario | VS Code concept | Browser concept |
| --- | --- | --- |
| Overview | [Editor tab](images/admin/combo-vscode-overview.png) | [Standalone](images/admin/combo-browser-overview.png) |
| Search | [Source beside AIRK](images/admin/combo-vscode-search.png) | [Copy/inspect evidence](images/admin/combo-browser-search.png) |
| Help | [Editor task guides](images/admin/combo-vscode-help.png) | [Browser task guides](images/admin/combo-browser-help.png) |
| Agents | [Local host action](images/admin/combo-vscode-agents.png) | [Terminal guidance](images/admin/combo-browser-agents.png) |

Additional VS Code host concepts: [optional compact view](images/admin/combo-vscode-compact.png) and [bundled unavailable-service guidance](images/admin/combo-vscode-unavailable.png). A fresh browser load cannot show a page from an unavailable service.

The images guide layout and review; actual native capabilities, §3.1 U105 semantics and the approved contracts govern behavior. All earlier Admin designs remain relevant; this sample set does not cover every unique evidence/strategy interaction.

**Current foundations, not completed shared UI:** Explorer already has named union scope, set creation, open-agent controls/descriptions, live work/actions/Usage/Activity, explicit Workbench selections and per-index Search controls. Admin already has live progress, Make readable, reviewed independent set deletion and U108 scope-size notes. Browser Search still uses raw namespace/revision/index/set inputs and browser Agents is grant-bound only. Preserve the implemented workflows; named browser Search, shared presentation, compact navigation and Help redesign remain P5/P6/P9 work. Scope-size notes are estimates from observed concurrency, not measured latency guarantees or new limits.

### 7.2 Shared presentation and retained host responsibilities

The current `AdminOpener` calls `simpleBrowser.show`, while native headers forbid framing. Replace that path through the reviewed shared-host design. Do not weaken CSP/XFO, origin or same-user controls to make a generic iframe work. The browser API is not an unrestricted cross-origin endpoint for a `vscode-webview` page.

1. Build the shared presentation source into both sealed service assets and the VSIX. Introduce the narrow transport/capability interface in the existing owning component, with structural preparation separate from behavior changes. Browser uses I3; the editor posts validated typed messages to the extension host, which invokes verified `airkctl`. No direct loopback fetch, browser cookie/launch-code transfer or second handwritten reduced response model. Do not execute changing service-delivered JavaScript with editor privileges.
2. Map required operations to existing canonical owners and review any missing I1/I2 capability/session contract first. A needed local Admin session invokes the same admitted executor, native review/confirmation, typed outcomes, opaque recovery handles and canonical reads. Bind authority to service instance and native window/session generation, with explicit lifetime and release on disposal, replacement, logout and expiry. Preserve native key/journal/unknown-outcome semantics; uncertain mutations are not automatically replayed by UI code.
3. Validate operation, bounded payload, target and session generation in the host. Keep native identities server-owned and secrets out of UI state/logs. No arbitrary shell, `executeCommand`, filesystem or HTTP-proxy bridge. Native-execution and workspace-trust gates remain effective, including editor-initiated external-browser fallback.
4. Retain checked source opening at supported locations, explicit selection handoff, dirty-buffer warnings, original PDF/Office locations, workspace persistence/file dialogs and source-boundary disclosure. Browser actions are copy location/citation, supported indexed reads and explicitly supported import/export. Browser Git/unsaved-editor access or an “Open in VS Code” handoff needs its own supported design; shared rendering alone provides none of these capabilities.
5. Keep W4 window selection, A2 browser-session selection and agent connection defaults distinct. Label them **This VS Code window**, **This browser session** and **Agent connection defaults**; tab-oriented copy must not imply independent credentials for tabs sharing a session. A remembered selection is not a grant. Preserve clear/reselect, stale catalog refusal, defaults revision checks and following-agent partial outcomes. Disclose index-set creation or following-connection updates before a scope action that causes them. Choice-off uses defaults when selectors are omitted and permits only narrowing within them; choice-on has §3.1's broader OS-user-owned catalog access. Browser selections never silently alter a window or agent default.
6. Use the same application shell with host theme tokens, light/dark/high-contrast support and local/offline assets. Keep source evidence text-only. Preserve one intended panel owner per window, state restoration, request cancellation/disposal and suppression of late replies; do not retain hidden webviews without assessing the need. The optional compact Search/status layout uses shared components and opens complex workflows in the full tab.
7. Preserve `airk.admin.openIn` through documented migration of `vscode`/`external`; use clear **In VS Code** and **In my browser** choices. Preserve commands, folder/index/set deep links and validated non-secret navigation state. External open obtains a fresh sign-in through `airkctl admin open`; neither host persists or transfers launch URLs, cookies, CSRF, review tokens or grants as navigation state.
8. Bundle startup/trust/compatibility guidance with the extension. Distinguish stopped, missing, unverified, incompatible, disabled, untrusted, checking and unreachable; offer Start only when observations support it. When installation is confirmed missing and supported, offer §8.5's automated, manual and Not now choices. Download/installation follows explicit selection, never activation alone; no implicit repair, reset or trust changes. A fresh browser load cannot get HTML from an unavailable server; document its local launch path instead of promising an equivalent offline application.
9. Preserve browser same-user proof, Host/Origin/Fetch-Metadata, cookie/CSRF isolation, anti-framing and never-over-HTTP rules. Keep explicit applicability for the local bridge. Remote SSH/WSL/container/Codespaces and another machine's browser require verified service placement, URI/source mapping and authority before qualification; do not port-forward or silently connect to a different machine to bypass this work.
10. Seal shared source, adapter and generated asset inputs in both distributions. Define supported service/VSIX capability combinations and visible mismatch behavior. Shared source does not make their update lifecycles identical or eliminate native/actual-transport parity checks.

### 7.3 Admin UX backlog and Help priorities

These UX IDs supplement R01–R27; they do not renumber or replace defects. P5 owns presentation, P9 owns shared Help content/generation, and P6 reuses their results across hosts. Record the relevant review screen/topic/tool row, surviving owner and validation receipt in the existing execution ledger. Every reviewed row needs an implemented outcome, evidence-backed already-satisfied disposition or explicit release-scope decision.

| ID / priority | Deliverable and acceptance |
| --- | --- |
| UX01 / P0 — Correct Help first | Correct obsolete automatic setup/indexing, stdio/stable-launcher, CLI and process claims in the shared native Help owner before reorganizing display. Match commands to the shipped parser/catalog and UI labels to their applicable version; date historical guidance. Keep the 1.8.34 observations distinct from newer U105 behavior. |
| UX02 / P1 — Shared shell and Overview | Main destinations: **Overview, Search, Indexes, Activity, Agents, Service, Help**. Group Usage/Logs under Activity and Storage/Recovery/lifecycle under Service; retain deep links and contextual Help. Overview shows service/version/observation age, scoped readiness, current work and a useful action. Service available, published readable, source fresh and semantic ready remain different claims. |
| UX03 / P1 — Indexes and setup | Bounded searchable library; dedicated create, index detail and set/member views rather than stacked forms. Folder → name/options → readable native review → create; confirmed acceptance selects the exact index/job, then readiness enables Search. Separate sources, settings, policy, split and retirement tasks. A split groups both resulting indexes into a set named after the original (§7.3.1); a set can be deleted/retired independently of its member indexes (§7.3.2). Changes invalidate stale records/actions; unknown outcomes recover the original identity. |
| UX04 / P1 — Scope and cited Search | Named indexes/sets with readiness and an applied-scope banner; query/mode/path/limit plus all advanced supported inputs. Preserve per-index limits/budgets and continuation. Show original location, excerpt, revision/publication, freshness/source-check qualification, coverage and truncation. Full JSON/Markdown copy/export remains available, with selected subsets explicit. |
| UX05 / P1 — Task-based Help | Landing tasks: Create an index, Connect an agent, Find missing results. Articles lead with outcome, prerequisites, steps, observable result, recovery and reference. Stable secret-free topic/tool routes support reload and Back/Forward. Search bundled article content/aliases/error codes if labeled Search Help; otherwise retain the accurate metadata-filter label. Preserve query/selected article on no results. Required-first tool reference keeps the full schema; optional/null is not arbitrary “any.” Preserve loaded text and accurate section continuations on failure. §10.1 owns content/generation. |
| UX06 / P1/P2 — Agents and access | Put client setup and explicit scope/access choices before protocol details. Preserve U105 defaults, follow-window and choice semantics, client inspection and local credential/trust ownership. Browser provides supported local terminal instructions where HTTP cannot perform enrollment. Do not invent client inventory or represent endpoint verification as completed client configuration. |
| UX07 / P1 — Storage, Recovery and Service | Short storage category/eligibility table, readable cleanup review and truthful empty plans; no deletion confirmation for no work. Recovery explains its supported read/diagnostic role until an execution capability is separately implemented. Service uses focused Status/Certificates/Startup/Lifecycle views, exact errors and R23-safe shell commands. Preserve full destructive review and unknown outcomes. |
| UX08 / P2 — Activity, Logs and Usage | Bounded events/logs with focused details, filters and preserved return position; failed logs differ from empty logs. Usage keeps index/date/UTC/completeness context with Summary/Breakdown/Recording and toolbar export. Keep window events distinct from service activity and exact counters distinct from unproven percentages. Reconcile the observed log refusal before claiming a working log journey. |
| UX09 / P1 — Entry, outcomes and copying | Explain session entry/expiry and fresh sign-in without persisting secrets. Summaries state target, known state, failure and a supported recovery; copy operations report success/failure. Required warning/partial/refusal/limit information stays visible; verbose complete responses may be disclosed on demand. |
| UX10 / P1 — Dialogs and accessibility | Fix R22 focus first. Folder picker has one bounded list, stable selected-path/actions, keyboard confinement/Escape and connected-opener focus restoration. All views have meaningful labels, visible focus, non-color-only state, concise announcements, readable text and responsive controls. Preserve reflow and full evidence instead of clipping to meet a height target. |

Restart remains host-specific: in browser, explain before confirmation that stop-for-restart ends the session and requires local `airkctl service start` plus a new Admin launch, unless a separately reviewed complete restart owner exists. In VS Code, verified `airkctl` may own stop/wait/start/new-session and must report each stage truthfully.

### 7.3.1 Split results retain the original name as an index set

**Required behavior:** splitting an index automatically places both resulting indexes in one index set whose name equals the original index's reviewed pre-split name. For example, splitting `Project Atlas` into `Atlas Code` and `Atlas Docs` produces the set `Project Atlas` containing both indexes. The user does not need a separate Create set or Add members action.

This remains new behavior. Current split completion applies explicitly reviewed membership choices; U103 creates a readable same-name set during initial index setup, and U104 can save a checked union as a set. Neither implements automatic grouping of both split results.

The canonical native split/catalog owner performs this work for every supported split entry point; it is not a browser-only follow-up mutation. The split review shows the destination set name and both result indexes, and the completed result exposes their exact identities and confirmed memberships. VS Code and browser show a compact completion summary with links to the set and both indexes.

Preserve the approved original-index lifecycle; this requirement does not itself authorize additional retirement/deletion or removal from other sets. If a same-name set exists, resolve the exact destination through reviewed canonical behavior; a matching name alone must not overwrite or adopt an unrelated set or membership. A rename or catalog change after review requires normal stale-review handling. Disclose membership effects and preserve revision/grant invalidation and reselection rules without silently rewriting window/browser selections or agent defaults.

Completion requires both memberships to be confirmed. Partial or unknown outcomes retain the original operation identity and a supported reconciliation path; retry/recovery must not create duplicate indexes, sets or memberships. Acceptance covers the normal two-result split, names with spaces/Unicode, same-name collisions, stale review, interruption/lost reply, idempotent recovery and consistent native/CLI/VS Code/browser outcomes wherever split is supported. Preserve unrelated sets/memberships and full result evidence. P9 updates the split guide to explain the automatic grouping after implementation.

### 7.3.2 Delete or retire a set without affecting its indexes

**Existing deletion baseline; qualify and implement only gaps.** Live review establishes Admin's reviewed `delete_project` flow in [indexLibrary.tsx](../../packages/admin/src/indexLibrary.tsx), with definition/scope/default revision checks, set-name confirmation and explicit text that indexes/data stay. Canonical `CatalogOperation::DeleteProject` in [catalog operations](../../crates/airk-store/src/service/registry/catalog/operations.rs) removes the set, its membership associations and context references without deleting index definitions/sources. Existing tests cover preserved shared/independent context defaults and index/source rows; U105 description tests also cover deleted-set description cleanup. These are existing implementation/tests, not a new runtime qualification here. No separate retirement operation was established. Reuse this owner and complete the requested matrix below; do not schedule a second deletion implementation or infer full active-work/data/transport proof from the existing button/tests.

**Required behavior:** the operation deletes or retires only the selected set and its own membership associations, according to the supported lifecycle. Member indexes retain their identities, stored index data, source files, configuration and published evidence; the operation must not retire/delete them, stop their indexing/watch work or remove their memberships in other sets. This applies equally to sets created automatically by a split. For example, removing the `Project Atlas` set leaves `Atlas Code` and `Atlas Docs` intact and usable through other already-authorized selections.

The review identifies the exact set and revision, shows the affected membership associations, and states clearly: **“Member indexes will be kept.”** Preserve native management authorization and confirmation rules. Resolve stale membership/name revisions and delete/recreate races by identity, never by a matching name. Set-bound selections, grants, defaults and continuations follow their reviewed invalidation/reselection rules; explain affected references without silently substituting direct-member access, another set or all indexes. Invalidating a set-bound read is distinct from cancelling a member index's indexing work.

Acceptance covers empty/populated sets, indexes shared across multiple sets, a split-created set, active indexing/watch work, stale review, same-name replacement, interruption/lost replies and idempotent reconciliation. Confirm both the set outcome and preservation of its member indexes, data, other memberships and independent authorized reads. Partial/unknown outcomes retain the original operation identity and cannot be reported as completed. Compare canonical/native and supported CLI/VS Code/browser results; do not expose management through public MCP. P9 updates the set-lifecycle Help guide to distinguish removing a grouping from deleting an index. Any required contract/schema change follows the existing review gates before consumers.

### 7.4 Preserve Explorer's useful workflows

Use the combined review's detailed inventory and the live route/feature/controller owners to pin every entry point before migration. Some Management routes already hand off to Admin; count those as navigation consolidation, not deletion of a second implementation. A generic tool runner is not a replacement for a guided workflow.

| Capability group | Surviving behavior and host distinction |
| --- | --- |
| Search and Saved Searches | Query modes/filters/limits/budgets, citation handles, saved arguments, recipes, import/export and rerun. Preserve existing workspace data; define browser storage explicitly. |
| Code and Documents | Symbols, textual References, selected-source Outline and Document Facts. Textual occurrences are not resolved references/calls; saved-index evidence is not complete language understanding. Retain extraction limits/original document locations. |
| Evidence | Inspector, citation Checker and Indexed Changes retain source checks, revision/baseline identity, coverage, failure reasons, expiry and bounded continuation. Dirty/changed/missing/unverified are distinct states. |
| Review | Git staged/worktree context through the VS Code host; bounded Impact and Tests candidates. Neither semantic impact completeness nor executed tests is implied. Browser needs supported inputs or a clear limitation and next step. |
| Strategies and Planner | Library, Studio, bounded evidence runs, source checks, prompt compilation, manual handoffs, complete exports, tasks/dependencies/snapshots and plan save/import/overwrite safeguards. Preserve `.airk/plans` data and keep source writes limited to existing explicitly authorized user save actions. No added agent orchestration. |
| Suggestions and handoffs | Window-bound inbox identity, draft review and apply-to-form behavior remain local to the intended window; no global browser adoption of its authority. |
| Indexing and scope | Library/sets, checked scope, watch/index-now/pause/resume/retry/cancel and full native outcomes. Keep §6 authority and following-connection behavior intact. |
| Activity, Usage, Agents and Help | Shared components/content with explicit provenance and host actions; local startup Help stays available when the service is not. |
| Editor integration and Workbench | Preserve checked file opening/selection, unsaved-buffer warnings, file dialogs/persistence, command/deep-link entries and panel lifecycle. Workbench and its default-route repair/Arbiter answers remain separate obligations. |

Place Code, Documents, Evidence, Review and Strategies in a named **Search → Evidence tools** hub with direct command/deep-link access and restored subview state. Test discoverability with existing workflows before removing the former navigation. Host-specific unavailability must not conceal an unapproved feature loss; resolve missing capabilities against §3.2 before retirement.

### 7.5 Bounded migration, with structural gates

| Stage / owner | Reviewable output and stop condition |
| --- | --- |
| P6a — Inventory and decisions | Pin current source/artifacts, complete route/command/state ownership and browser equivalents, decide intentional losses if any, and map shared/preserved/native owners. No deletion at this stage. |
| P6b — Contracts and pilot | Review only needed host/contract changes separately. Pilot a bounded canonical read such as Usage and the shared Help shell in both hosts, retaining full results. Separate structural moves from behavior. Demonstrate actual adapter/transport scope, failure and lifecycle behavior. |
| Milestone review | Present pilot benefit, gaps and evidence at the applicable S1 gate. Stop before later restructuring milestones; the overall completion plan does not waive that review or open decisions. |
| P6c — Approved workflow groups | After the gate, migrate coherent groups using P5/P9 results and §7.4 preservation checks. Keep each package bounded, preserve existing user data and entry points, and qualify both hosts at their artifact boundaries. |
| P6d — Retire duplicates | Delete only with an approved compatibility inventory and passing surviving-owner evidence under the simplification rules. Preserve rollback/recovery, persisted-format identity and original notices. Do not remove Workbench or unique Explorer functions by inference. |

### 7.6 Low-scrolling and cross-host acceptance

The common task's purpose, scope/context, essential state, primary action and immediate warnings must be visible without scrolling in the initial desktop state at **1366 × 768** and **1440 × 1000**. The combined **1440 × 960** images establish design intent only. Use readable body text around 14–16 CSS pixels, related information side by side where it fits, focused task/details views and native bounded continuation. Avoid repeated introductory cards, appended full-screen forms and nested scrolling cards. Use one main scroll region, with a bounded picker/results area only when its keyboard behavior is clear. Preserve query, selection and return position after inspection.

Long results, expanded technical details, narrow windows and zoom may require scrolling; never hide warnings or clip data to satisfy the target. Check populated, empty, partial and error states, narrow editor splits, 390-pixel Help width, 200% zoom, keyboard-only use, focus restoration and high contrast. On narrow Help, selecting an article must expose its heading/next step immediately, ahead of a long catalog. A compact editor view is optional and must reuse the full view's components.

Record task completion, first wrong turn, internal IDs copied, scroll screens before the first useful action, recovery and scope understanding against a baseline. Image height alone is not usability evidence. Require the same management journey in both hosts: create from a folder without entering IDs → distinguish accepted/running/ready → choose named scope → inspect citations/full evidence → pause/resume or recover the exact target. Repeat keyboard-only, and find index setup, agent setup and missing-results guidance using ordinary task wording/error codes.

Add composed journeys for two VS Code windows plus a browser session; stale/cleared scope; a successful Apply with a failed following-agent update; trust/native-execution refusal; changed/missing/non-text source; disconnect/reconnect and panel close/reopen; saved recipes/plans; complete copy/export; and service/VSIX mismatch. Test forged operations, oversized payloads, disposed/replaced sessions, cross-session reviews, stale targets, reverse-order responses and lost replies. None may widen authority, change the target of an action or silently replay an uncertain mutation. Finish with actual packaged VS Code and external-browser operation plus browser header/session checks; renderer mocks and successful command dispatch are insufficient.

## 8. Installers, silent mode and portable distribution

### 8.1 Complete the shared transaction before platform qualification

P2 first traces discovery → compatibility/consent → exclusion → drain → placement → record → pointer → startup/trust → health → receipt, plus uninstall/reinstall and every interruption boundary. Batch the related regressions from R05–R10/R24 and §5.1 before correction. Keep the verified setup executable available throughout recovery and final removal. Prove exact image/process exit; a successful stop request is insufficient.

Readiness, login registration, trust, file placement and cleanup are separate outcomes. A valid pointer cannot hide failed startup; unproven/locked predecessor leftovers remain visible. Same-build repair, compatible upgrade, explicit reset, keep-data reinstall and program-location change each follow their reviewed ownership policy. Installer code never copies/moves index data itself.

### 8.2 Platform delivery matrix

The 1.8.35 Windows signed service/CLI pair, uninstaller/installer and universal VSIX already build locally (§1.1); the user subsequently installed them. The remaining Windows work is transaction/recovery defects, the exact requested silent behavior and acceptance qualification. That packaging evidence does not establish macOS/Linux installers, portable use, successful installed Workbench reads or publication.

| Target | Installer to finish/qualify | Portable ZIP boundary |
| --- | --- | --- |
| `x86_64-pc-windows-msvc` | Existing locally signed per-user Inno EXE/pair/uninstaller; finish/qualify exact `--silent`, transaction/recovery, Task Scheduler, PATH ownership, actual failure exit and complete uninstall handoff. Recheck artifact integrity when consumed inputs change. | Signed matched EXEs, required inventory/notices/help and Windows manual setup; no admin rights or required registry/PATH/trust edits. |
| `aarch64-apple-darwin` | Signed/hardened/notarized/stapled DMG/app, verified nested pair, qualified first launch and SMAppService registration/consent. | Preserve signed bundle/resource structure where required for verification; manual CLI workflow works without installer, editor or mandatory login registration. Test quarantine/Gatekeeper on downloaded bytes. |
| `x86_64-apple-darwin` | Same functional matrix on Intel; Apple Silicon receipts do not qualify Intel. | Same portable contract with native Intel binaries and actual-host proof. |
| `x86_64-unknown-linux-gnu` | Existing tar.gz/`install.sh` completed with UTF-8, default paths, permissions, systemd user lifecycle and resumable uninstall. Report unsupported/missing user-session prerequisites honestly. | Correct executable modes, verified pair/assets, manual foreground/detached startup as supported; no systemd/root requirement for portable use. Label unsigned status and integrity/attestation evidence accurately. |

No additional architecture is claimed without implementation and host receipts. Windows/Linux split directory layouts differ from macOS's sibling pair; test the literal layouts. Mac first-launch fallback remains inside the notarized app if the command wrapper cannot meet Gatekeeper requirements; do not introduce an unreviewed installer package.

### 8.3 Exact `--silent` behavior

Expose the literal `--silent` flag on each advertised installer entry point, including the Windows EXE and macOS/Linux command entry points. Keep existing `/SILENT`/`--yes` aliases only with documented equivalence or documented differences. A build-time flag or Inno's slash flag alone does not satisfy this requirement.

| Concern | Default silent behavior |
| --- | --- |
| Input/output | Never read stdin, open a terminal, display a modal prompt, launch a browser/editor or wait for an interactive consent UI. Provide bounded progress/final receipt paths and deterministic process exit. |
| Locations | Fresh install uses approved per-user defaults; repair/upgrade uses verified existing locations. Explicit supported location flags override after canonical/private-path validation. |
| Service/login | Start the service and request the documented default login integration only where it can complete without interaction. Required consent or unavailable manager is an explicit reported result/refusal, never a hidden wait or fake registration. Finalize the platform policy before coding and document how to opt out. |
| Trust | Skip optional certificate trust by default. Do not silently consent to keychain/root trust; report how the user can complete it later. |
| Existing data | Preserve according to the compatibility matrix. Predecessor removal/reset requires the already specified explicit acknowledgment; otherwise fail before destructive effects with exact next-command guidance. |
| Optional models | Arbiter remains off, no index enrollment and no optional model download. Bundled MiniLM works offline. |
| Failure | Nonzero exit for incomplete required setup/finalization, with original receipt and recoverable state. Do not swallow Inno errors or turn failed registration/health into success. |

Tests: fresh install with closed/null stdin and no TTY; existing compatible installation; missing destructive acknowledgment; non-ASCII default home; unwritable/foreign/linked location; locked image; missing systemd/session; Mac consent required; corrupt pair; startup/trust/registration failures; interruption/retry. Exercise the real platform wrapper after pure/default/parser tests pass. Explicit optional skips are distinct from required-step failures.

### 8.4 A usable portable ZIP

Existing ZIP production is a starting point, not proof of the requested workflow: no-argument `airk` delegates to `airkctl`, and installed startup currently needs the fixed I4 pointer. Complete a public manual setup path before writing user instructions.

Proposed implementation:

1. Add reviewed public `airkctl` portable setup/start/status/stop/removal semantics (exact command names land in the I2 contract step). Validate package provenance, matched version, executable hashes/signatures, admin inventory and private chosen locations before creating state or launching the service.
2. Reuse canonical lifecycle/ownership code; do not bypass private-role admission. Prefer an explicit private discovery/adoption record compatible with the single-installation rule. If another installation is present, report the conflict and supported explicit choice; never replace it, create a second resident service or adopt its data implicitly.
3. Portable defaults make no OS login, PATH, trust or editor integration changes. Offer separately authorized integration only if supported. Specify what persists after stop, how to resume after reboot, what happens if the extracted program folder moves, and how to remove only owned state. An authenticated record must be regenerated through the supported command, never edited manually.
4. Ship `airk`, `airkctl`, both embedded MiniLM profiles, sealed Admin/help assets, runtime metadata, checksum/provenance instructions, notices/licenses, and a platform-specific `README` plus static HTML manual. Keep downloaded Arbiter data optional and absent from the base archive.
5. Generate CLI examples from the actual supported parser and test them on clean hosts without VS Code, installer products, developer toolchains or Python. Document signature/checksum verification, unzip/mode handling, paths with spaces/Unicode, manual setup, start/status, browser Admin, create/index/search, stop, optional integration, update/recovery and uninstall/keep-data.
6. Verify ZIP membership, permissions, signatures after extraction, safe paths/no links, no private state or `temp/`, matching pair/model/admin/help identities, offline semantic indexing and no extra inference executable.

### 8.5 Optional extension-assisted service download and headless installation

**User choice replaces the prior blanket restriction.** During extension setup/first activation, show a concise service-setup view when discovery confirms no installed service. Provide **Download and install automatically**, **Install manually**, and **Not now**. Manual opens the official download page and platform instructions without the extension downloading/running an installer; Not now dismisses without effects and leaves a discoverable setup action. Respect deferral rather than repeatedly interrupting each activation. Neither choice prevents later use of the other path.

Offer the automated action only when the extension host can perform it: supported service-host OS/architecture, trusted workspace/native-execution policy, appropriate per-user permissions and a verified compatible published installer with a qualified headless entry point. Otherwise explain the unavailable capability and retain manual/defer choices. Missing `airkctl` or an unreachable endpoint alone is not proof of absence; distinguish stopped, inaccessible, damaged, incompatible and unknown installations. Recheck before launch, and let the installer perform authoritative collision/ownership admission. Identify the target machine explicitly; unsupported remote/web topology must not cause a local-machine installation by accident.

The automated flow is:

1. **Discover a compatible release.** The official source is [iokaio/airk GitHub releases](https://github.com/iokaio/airk/releases), also used by [the download-page generator](../../scripts/build-downloads.py) and [release publisher](../../scripts/github-release.py). Use a pinned repository identity and the GitHub Releases API (`https://api.github.com/repos/iokaio/airk/releases`), with bounded pagination, to select a published release under the supported stable/channel and extension/service compatibility policy. Resolve the exact platform installer from verified release metadata, including `release.json`, published asset identities/digests and applicable compatibility/installer-capability fields. Reuse the existing catalog rules; add missing machine-readable fields through the release owner. Do not scrape HTML, guess filenames, equate newest with compatible, or select a source ZIP, portable ZIP, VSIX, draft or arbitrary repository. The human download entry remains `https://airk.ioka.io/index.html`.
2. **Review the choice.** Show service version, target machine/platform, download size, official source and the installer's default location/startup effects before the user chooses automated installation. No installer payload is fetched or executed merely because the extension was installed. An installed service with a newer compatible release may use a separately labeled, explicit **Download and update service** choice; preserve the existing upgrade/reset policy and never treat an unreachable service as permission to replace it.
3. **Download and verify.** Use bounded HTTPS download into extension-owned staging with progress, timeout, cancellation and safe cleanup. Verify exact bytes against authenticated release metadata and the existing platform signer/notarization/provenance policy; a checksum alone is not publisher identity. Validate allowed GitHub asset/CDN redirects, reject unexpected origins/paths and do not execute partial, changed or unverified content. Handle offline/proxy/rate-limit/missing-asset cases with an actionable manual alternative. The end user must not need GitHub CLI, Python, a developer checkout or an installed `airkctl` for bootstrap.
4. **Invoke the native headless installer.** Launch the verified platform entry point with the exact `--silent` contract and argument-array handling; use required safe package extraction/mounting only through the supported platform flow. Do not execute command text from a webpage, use a shell pipeline, edit install records, or duplicate native placement/registration/recovery logic. No terminal or hidden interactive prompt is allowed. Required elevation/OS consent, certificate trust or destructive predecessor/reset approval is not implied by the automated choice; report the prerequisite and offer its supported explicit/manual path. Keep optional models off and sources untouched.
5. **Observe and reconnect.** Show Downloading, Verifying, Installing and Checking service as distinct stages. Success requires a successful native outcome/receipt, verified installed `airk`/`airkctl` pair and observed service health, not just installer process creation or exit zero. Resume ordinary verified `airkctl` discovery/session handling afterward. Preserve logs/receipts and partial/unknown outcomes. Cancel a download safely; once native installation is admitted, use only its supported cancellation/recovery path and never kill it blindly or replay an uncertain install. Concurrent VS Code windows converge on native single-installation ownership.

Research existing extension discovery/download helpers and release/installer contracts before adding code, and reuse proven behavior. This flow is a bounded bootstrap adapter, not a second installer or a new resident process. It remains separate from the stopped historical installed-editor repair campaign.

**Acceptance:** exercise a clean host with neither executable installed; all three setup choices; unsupported/untrusted/disabled hosts; stopped versus missing service; correct host/architecture and compatible-version selection; draft/prerelease/older incompatible assets; absent or tampered metadata/assets/signatures; redirects, offline/proxy/rate limits, disk-full and interrupted downloads; actual no-TTY install; concurrent windows and installation appearing between review and launch; restart/reopen after interrupted install; explicit compatible update with existing data preserved; and receipt/health failures without false success. Start with fixture metadata/download/process observations, then qualify the real published-byte/platform-installer boundary once those checks pass. P9 explains automated versus manual installation and publishes the metadata this consumer needs.

## 9. Arbiter implementation and model preparation

**The primary purpose of training is to make AIRK answer questions about indexed files with more complete, useful context.** Local AI should interpret the information needed for a user's prompt or set of instructions, help gather additional relevant evidence from the index, and organize a robust contextual response. A more capable AI agent can use that response to achieve the user's goal with fewer follow-up turns and retrieval calls. Workbench users should receive useful answers about their files through the same capability, without manually assembling a sequence of low-level MCP results. Arbiter has no code-generation objective and does not edit files or perform the user's coding task.

| Consumer | Required product outcome |
| --- | --- |
| A more capable AI assistant or coding agent | A task-specific context response containing the pertinent implementation, definitions, documented constraints, configuration, examples, tests and exceptions that indexed evidence supports. Gather complementary evidence so the agent can reason or act with fewer requests for missing context. The receiving agent remains responsible for its actions and code generation. |
| A person using Workbench | A source-grounded contextual answer to questions such as “Where is this behavior defined and tested?”, “What constraints apply to these files?” or “Which documents explain this configuration?”. Present connected, cited facts and excerpts, qualifications and missing information, with source navigation and access to full evidence. These are information tasks, including non-code documents, rather than a raw tool-response viewer. |

Improved embeddings, routing and relevance scores support these outcomes. Training and qualification must measure the usefulness and completeness of the delivered contextual response and the reduction in follow-up work; better isolated classifier accuracy or smaller packets alone does not complete the feature.

The [concept](../history/campaigns/arbiter/concept.md) supplies the model, isolation and lifetime requirements. This user clarification makes **bounded gathering of additional indexed evidence** part of this release plan; it is not left as a future optional expansion. Land its own reviewed contract in A3 before implementation, preserving the concept's canonical reads, source grounding, budgets and authority boundaries. Its old `airk-cli` service-owner wording must follow the live extracted owners: inference lifetime in `airk-inference`, composition in `airk-service`, runtime/model execution in `airk-retrieval`, contracts in Core, persistence in Store and canonical reads in kernel/frontend/MCP. Do not recreate a monolith or extract a new crate.

### 9.0 Context gathering and response flow

1. Accept the question or information need from the user's prompt/instructions, its authorized index scope and a total work budget. Resolve targets against current indexed evidence and select a supported native retrieval recipe. Instructions describe what information is needed; they do not grant new scope, mutation authority or permission to execute commands.
2. Retrieve an initial bounded evidence set through canonical indexed reads. Use improved MiniLM to find useful passages even when the question's wording differs from the files. Preserve lexical/exact lookup behavior and original source/publication identities.
3. Use the qualified local Arbiter to assess relevance, evidence roles and the information still needed for the question. Choose additional reads from explicit supported operations and verified targets: for example, expand the defining context, retrieve a cited constraint, find related tests/examples, or gather a relevant document section. The service validates and performs those reads. Merely reranking the initial hit list is insufficient for this requirement.
4. Stop when the reviewed recipe's required evidence is covered, no justified next read is available, uncertainty requires clarification, or the fixed read/round/fan-out/byte/token/deadline budget is reached. “Sufficient” is a task-relative assessed state with reasons, not proof that every relevant fact was found. Duplicate/no-progress reads terminate expansion; stale or refused reads remain visible. Model decisions cannot increase the original budget or authorize arbitrary tool execution. This is a finite native retrieval workflow, with no general-purpose agent loop or external agent control.
5. Assemble a contextual answer with organized source-backed facts and intact excerpts, relevant constraints and exceptions, citations, relationships supported by the index, and explicit gaps/ambiguities. Workbench displays this answer directly; agents receive the equivalent context for their own reasoning. The answer's organization and explanations identify the evidence supporting them. Model judgments about relevance/roles remain distinguishable from source facts; unsupported conclusions are not presented as facts.

Use the proposed packet as the evidence-bearing basis of this response. Keep full canonical results available under normal authorization/lifetime rules. Add the composed contextual operation through the reviewed native contract and expose equivalent supported inputs/results in CLI, MCP and Workbench; low-level direct reads remain available with their existing semantics. The user-visible gain comes from gathering and organizing evidence around the question, not from withholding data from the raw interfaces.

### 9.1 Fixed acceptance and model catalog

MiniLM INT8 remains bundled in every installer and service executable and works independently of Arbiter. Improve the encoder's retrieval training first; frozen-embedding decision-head training does not satisfy that objective. A replacement encoder has a new representation/pipeline identity, both INT8 exports qualified and an approved index-regeneration path. Never query old document vectors with new query embeddings.

Retain the initial 256-token WordPiece, 384-dimensional masked-mean/L2 and batch-one execution contract unless a separate change is approved. Keep the strict two-profile embedded MiniLM catalog; create a separate qualified Arbiter catalog instead of relaxing its pinned validation. New weights change `EmbeddingDescriptor` identity even at the same dimension. Invalidate affected caches and regenerate semantic representations through approved mechanisms while preserving lexical availability and honest readiness. Arbiter enable/disable/model switches themselves do not change semantic representations or require re-indexing.

Optional Arbiter weights are excluded from the service installer and the VSIX;
only bundled MiniLM remains in the installer/runtime payload. The primary optional
model delivery path is app-owned, explicit on-demand acquisition from a verified
canonical public/common origin. Use a separately verified backup only where one
actually exists for the exact compatible artifact. Manual offline bundles are
secondary, not a required installer payload. A profile without available verified
native artifacts remains unavailable; do not invent upstream or release URLs.
This delivery change does not authorize publication or a cloud inference provider.

Arbiter Focus and Arbiter Context are independently disabled by default and explicitly enabled for named immutable index identities. Focus may run while Context is off; Context may gather deterministically when Focus is unavailable or off. Each stage has its own explicit consent and resource admission. New/recreated/imported indexes do not inherit consent. Rename preserves enrollment. One selected Context model per service is shared only by its enrolled indexes; the shared Focus component has separate enrollment and full combined resource accounting when both stages run. No sidecar, Python serving, additional installer/executable, model server, cloud fallback, autonomous agent loop or model-supplied executable/custom operator.

Enable/apply without selected indexes is incomplete configuration and does not download a model. A service-wide enable switch permits the capability but never enrolls every current or future index. Global off and excluded indexes preserve ordinary complete results under the exact-byte/parsed-equality rules; model choice never grants access to an index.

The user revised the release target on 15 November 2026 and then selected the
new path directly: replace the original four selections with two Qwen choices
and a shared, independently enabled reranker. Approved product names are
**Arbiter Focus**, **Arbiter Context — Compact** and **Arbiter Context — Large**. The original Intern/Strands/Kev preparation and
failed CAL receipts remain historical evidence, not current qualification.

| Release candidate | Role | Preparation obligation |
| --- | --- | --- |
| Arbiter Context — Compact (Qwen3-1.7B) | Smaller selectable Context model | Pin publisher revision, full assets and rights; qualify constrained evidence/action scoring, native export, calibration and resources. |
| Arbiter Context — Large (Qwen3-4B) | Larger selectable Context model | Independently qualify the same tasks and justify its added resource cost. Smaller-model evidence does not transfer. |
| Arbiter Focus (Qwen3-Reranker-0.6B) | Independently enabled evidence-ranking component | Reproduce publisher query/passage scoring; measure its contribution with each Qwen choice. Ranking alone grants no sufficiency or next-read authority. |

Implement and qualify the selected MiniLM → Focus → Context path. Focus also
works independently after MiniLM with Context off. Test the selected components
and their composed behavior under the existing fixed task/budget and quality
floors. Do not spend the delivery window on a broad replacement-model bakeoff.
Retain ordinary-baseline comparisons only where required to establish the
existing goal-completion, coverage and follow-up-work acceptance criteria. There are two selectable decision-model choices; the
shared reranker is a pipeline component, not a third choice. MiniLM remains the
separate bundled candidate-retrieval encoder. Precision/backend variants are
profiles, not extra choices. A composed optional profile must account for the
selected Qwen and reranker together through the existing native ownership,
admission, lifetime and total resource limits; only one Qwen choice is active.
No sidecar or cloud fallback is introduced.

Current export preparation preserves the original Qwen Context FP32 tensor
bytes after Compact weight8 exceeded its fixed numerical error limit. The
failed compressed artifact is retained; its thresholds are unchanged. External
weight files are consolidated without changing tensor bytes or graph behavior.
The native candidate scopes are Compact CPU4/16 GiB and Large CPU16/40 GiB,
subject to actual resource and combined-service checks under the original
30-second operation deadline. These are experimental reservations, not
established user hardware floors. The Large CPU8 candidate passed numerical
checks but failed its first measured call at 30.585085 seconds; that failed
artifact remains recorded. The CPU16 candidate changes only the declared
hardware requirement, retaining the same model bytes, precision, memory and
30-second deadline. Focus has passed its twelve-case native
numerical comparison and twenty CPU4 measurements under a 4 GiB candidate
reservation; those component observations do not qualify the composed path,
another platform or a release. Final requirements come from the qualified
catalog and its actual admission checks.

The selected path must satisfy all existing task, calibration, native-runtime,
platform, package and release gates. Candidate selection is no longer conditional
on a broad model-comparison tournament. Research or
downloaded weights do not make a profile selectable. Record reviewed contract
and catalog decisions before dependent consumers; reverify primary publisher
terms, exact revisions and complete base/data rights during authorized acquisition.

The completed epoch1 MiniLM experiment did not meet its improvement reference:
both exports and both original unsigned controls tied at17/20 complete evidence
and11/12 mean recall on the fixed DEV population. No epoch1 weights are promoted
and no further encoder search is scheduled. A1's retention rule applies: restore
the exact original publisher U8/S8 graphs under current catalog generation
`minilm-l6-v2-u8-v3` and `minilm-l6-v2-s8-v3`, with current-runtime qualification
still required. The unqualified checkpoint515 candidate is not a qualified
baseline. The existing ORT1.30 provider implementation identity/options remain
unchanged; its historical name does not describe the original weights as trained.
This decision precedes any selected-path CAL outcome. Bind all CAL, composed and
held-out work to the actual native-emitted original-baseline pipeline; transfer
no calibration between different encoder identities. Qwen choices, cohorts,
budgets, floors and original failed/cancelled evidence remain unchanged.

### 9.2 Dependency-ordered work packages

| Step | Owner/boundary and implementation | Done when |
| --- | --- | --- |
| A0 — Baselines and floors | Retrieval/inference test owners: freeze assistant context-preparation tasks and direct Workbench information questions, independent required-evidence sets, current MiniLM/Workbench/raw-MCP baselines, ordinary-result/state goldens, model references and resource-pressure populations. | Numeric floors cover goal completion, contextual answer quality, critical-evidence retention, agent turns/retrieval calls and latency/resources, separately from proxy retrieval/scorer metrics. Approve them before final evaluation. |
| A1 — Train MiniLM first | Developer-only training/export tools and retrieval model catalog: train user-question-to-useful-evidence retrieval across code, tests and documents, including complementary evidence. Export both CPU INT8 profiles; freeze new model/pipeline identity and regeneration design. | Native INT8 improves evidence available for the context/Workbench tasks as well as agreed retrieval metrics; general-document/language and resource gates pass, old/new vector mixing refuses, supported regeneration is ready. Current qualified weights remain until this gate passes. |
| A2 — Prepare the Qwen candidates and shared reranker | Prepare the smaller Qwen, larger Qwen and shared reranker under the recorded comparison protocol. Evaluate unchanged models, then train/adapt for measured gaps in relevance, evidence roles, complementary context, bounded next-read choice and uncertainty/abstention. Export and calibrate each complete supported head/readout. | Each model demonstrates useful contribution to fuller contextual responses under the common task/budget suite; routing accuracy alone cannot qualify it. Immutable bundles, reference fixtures, rights/notices and resource receipts exist; larger choices justify cost. Prepared is not product-selectable. |
| A3 — Core contracts and state | Core configuration/profile/status/advice/packet and composed contextual-response contracts; bounded expansion inputs, permitted read choices, sufficiency/gap reasons, accounting and termination; management/read applicability and retained-state fixtures. Separate reviewed contract landing before consumers. | D8/state decisions and new task applicability resolved; every expansion preserves authorization/publication and original budgets; authenticated catalog trust and independent fixtures/generation reviewed. No new hand-written TS/Python native mirror. |
| A4 — Embedded scorer and lifetime | Retrieval scorer behind an owned facade; inference owner admission/completion/drain; service composition hooks. Prefer existing static ONNX only where it faithfully executes each full scoring path. | Tokenization/masks/positions/raw scores/typed decisions match reference tolerances; native failure/cancellation/pins/charges obey service ownership; no extra executable. Alternative embedded runtime needs its own pinned dependency/package qualification. |
| A5 — Provisioning and enrollment | Service-owned on-demand acquisition from verified canonical public/common sources, Store-approved state, immutable per-index enrollment, resource observer/admission and lifecycle. | Exact available-source/backup-if-present, download/verify/warm/activate/switch/rollback/disable/remove/restart cases pass; optional weights are absent from installers; index opt-out never enters optional scoring; current availability is rechecked/reserved. |
| A6 — Context gathering and canonical responses | Kernel/frontend/MCP: implement §9.0 through canonical reads, deterministic recipes/packets first, then qualified local selection and bounded additional evidence gathering. | Multi-source questions produce fuller cited context than initial raw hits; gap handling and termination work; fewer downstream turns are evaluated without sacrificing goal completion. Explicit direct reads retain semantics; scope/publication/budgets and mixed-index/full-result transport parity pass. |
| A7 — Workbench answers and controls | Existing clients expose the composed question/context flow; Workbench shows organized cited answers, evidence roles, limitations, source navigation, packet preview/copy/export and full/expanded evidence. Add model/index controls through service authority. | Users answer held-out file questions beyond what individual raw-result views supply; agent and Workbench contexts agree for equivalent requests. Two Qwen choices and their shared reranker show task/fit/availability/selected-active state; only eligible profiles activate and MiniLM status stays separate. |
| A8 — Promote and ship | Frozen model/service/package owners across supported targets/backends. | Each promoted optional profile passes app-owned on-demand acquisition, authenticated cache/offline-inference, service/platform/package/coexistence gates; both Qwen choices and their shared reranker qualify. Optional manual offline bundles are secondary and are not required installer payloads. Retained MiniLM independently passes normal release/regeneration packaging. |

A1/A2 and A4–A7 can use a private explicitly scoped development qualification harness. That does not enroll user indexes or make an unqualified bundle selectable. The user's campaign instructions authorize model preparation and implementation; ordinary product enablement does not authorize training.

### 9.3 Data, evaluation and typed advice

Follow the concept's acquisition → baseline → train → export → calibrate/freeze → untouched evaluation → integration sequence. Pin experiment inputs, seeds, hardware, training resources, exported identities and reproducibility limits. Keep training requirements separate from end-user inference requirements.

**What the models are trained for:**

| Training target | Examples and expected behavior |
| --- | --- |
| Question-to-evidence retrieval — MiniLM | Pair real questions/instructions with relevant indexed passages and hard negatives. Include code, prose, configuration, tests and document formats. Retrieve the contract or exception needed to understand a behavior, even if another passage is a closer lexical match. |
| Context relevance and complementary coverage — Arbiter | Score evidence for the user's information need and required roles; select useful complementary records over redundant hits. Evaluate sets of records as well as individual passages. Preserve controlling constraints, counterevidence and exceptions within the budget. |
| Gathering missing context — Arbiter | Label intermediate retrieved sets, remaining information gaps and justified next reads among verified native choices. Examples require gathering a definition plus its context, related tests/examples or documentation across permitted files. Reward reads that close a real gap; stop on adequate coverage, no progress, unsupported requests or exhausted budgets. |
| Organizing a grounded answer — Arbiter plus native presentation | Classify the role and contribution of retrieved evidence so the service can present coherent cited facts/excerpts and supported relationships for Workbench or an agent. Preserve ambiguity and qualify interpretations; every source claim remains traceable. |
| Applicability and uncertainty — Arbiter | Identify unresolved targets, insufficient/stale evidence, unsupported questions and no-valid-next-read cases. Return a specific gap or clarification need instead of inventing context. Routing/recipe selection supports these information goals. |

Training is directed at retrieval and contextual answering, with no code-generation loss, patch prediction or command-execution objective. A user's coding goal determines what context is useful; it does not turn Arbiter into the agent that implements that goal. Optional models may qualify without new weight training if unchanged artifacts meet these AIRK-specific gates after evaluation/calibration; any adaptation is driven by measured contextual-answer gaps. MiniLM still requires the actual encoder-training experiment.

Examples record the original prompt/instructions, intended information need, task/version, repository/revision, authorized scope, candidate/source identities, required evidence roles, independent sufficient-evidence sets, complementary records, distractors, contradictions/exceptions, intermediate read observations, allowed next-read choices, stop/abstention reasons and a cited expected response rubric. Include tasks for both agent preparation and direct Workbench use, with non-code files represented. Judge completeness and usefulness of the evidence set; similarity-only positives can reward redundant context that omits the critical constraint. Gold labels are independently adjudicated, not derived from the implementation or merely from which files a later patch changed.

Record language, annotation authority, licenses and split lineage. Split by repository/fork, issue family, symbol family and paraphrase origin before mining/synthesis. Keep train/development/calibration/policy-selection/final evaluation disjoint; hold out whole families and audit benchmark contamination. Include ambiguous/no-valid choices, stale publications, partial extraction, lexical distractors, negation and instructions inside evidence. Public retrieval datasets do not establish AIRK authorization or context-sufficiency labels. Human adjudication and provenance accompany teacher labels; private workspace collection/training needs separate explicit consent.

Existing candidate tasks are `airk.request_supported.v1`, `airk.retrieval_route.v1`, `airk.recipe_choice.v1`, `airk.evidence_relevance.v1` and `airk.evidence_role.v1`. Review how each training target maps to those contracts. Add separately versioned task/decision contracts and independent cases in A3 where bounded next-read or context-gap judgments exceed them; do not silently overload a fixed head or existing wire shape. Qualify tasks individually and disclose unsupported tasks, but every promoted model must contribute to the primary contextual-response use case. Do not substitute ordinary decoder logits for trained pointer/head scores or call relative softmax a calibrated probability.

Keep advice separate from parse/plan formats. Its reviewed envelope binds task/profile/runtime/compiler/calibration/policy; installation/catalog/index/authorization/configuration/publication; original evidence hashes/locations; recipe/input digest/byte-token-candidate costs; typed outcome/reason; and observed queue/compile/inference/policy timings/error details. Distinguish `accepted`, `abstained`, `unsupported`, `invalid_input` and `unavailable`; accepted false is different from failure or empty evidence. Native validation and existing confirmation apply after any advice.

Proposed `airk.arbiter.packet/1` packets are explicitly selected projections with omitted/candidate counts and reasons, original citations and intact excerpts, source/publication identity, budgets and valid ways to retrieve full canonical evidence within its authorization/lifetime. Implement deterministic grouping/diversity, overlap deduplication and reserved mandatory metadata before learned selection. If required evidence cannot fit, disclose the limit and expand through permitted reads or abstain; expired continuations are not permanent copies. Never learn-filter exhaustive exact results, hide ambiguity/staleness/extraction gaps or fabricate summaries/locations. Measure critical-evidence and contradiction/exception retention, follow-up reads and end-task quality against deterministic selection. If deterministic selection matches end-task quality, omit learned selection; a ranking-policy exception needs evidence-backed review. Freeze numeric floors before final evaluation; retain failed receipts and do not tune on the final set. Evaluate the whole cascade on its actual fallback population, with calibration/precision-versus-coverage and uncertainty reported.

**Primary qualification is measured at the question and goal level:**

1. **Assistant goal completion and turns.** Compare ordinary raw-MCP retrieval, deterministic composed retrieval and Arbiter-assisted contextual responses on the same held-out prompts/instructions, authorized corpus/revision, capable-agent model/version, tool access, total budget and goal rubric. Allow the ordinary baseline its normal follow-up reads; do not handicap it to a single hit list. Count agent turns, retrieval calls, clarification turns and internal Arbiter reads separately. Measure successful goal completion, missing critical evidence, unsupported claims, citation fidelity, total latency and token/byte cost. Fewer turns count as an improvement only with the frozen quality/coverage floors maintained; moving unbounded work inside one call is not a win.
2. **Workbench answers.** For held-out questions, users must find the requested information in the composed response, see how cited evidence supports it, open the originals, inspect qualifications/gaps and request permitted additional evidence. Compare task success and follow-up interactions against current Workbench/raw results. Successful rendering, relevant-looking hits or a correct route label alone do not satisfy this gate.
3. **Native exported-model effect.** Measure both MiniLM INT8 exports and each optional model's actual native artifact. Separate encoder gains from Arbiter's additional gathering/organization gains; keep the semantic baseline fixed when comparing optional models. Retain general-document/language, resource and uncertainty regressions.
4. **Evaluation boundary.** Freeze numeric improvement and non-regression floors before final testing. Hold the downstream agent and rubric fixed, report stochastic variation and task-family results, and limit claims to tested populations. Downstream task execution belongs to an authorized isolated evaluation harness or the user's agent, never the installed Arbiter service. Do not upload workspace content to a hosted evaluator without separate authorization.

### 9.4 Assets, resources and isolation

- Authenticate the release-approved catalog separately from checking downloaded hashes. Pin exact lengths/digests, roles, base/head/tokenizer dependencies, sources, notices, compatibility, fixtures and staging/rollback disk needs. Exclude optional Arbiter weights from installers; acquire only explicitly selected missing assets through the native service from the verified canonical public/common source. Permit a backup only if its availability, source identity and exact compatible bytes have been verified. A source fallback preserves the original operation identity, absolute deadline, byte limits and authentication; it is not a model/precision switch or an unbounded retry. Never execute model-repository code or fetch evidence-supplied URLs.
- Source availability is a separate admission prerequisite. Publisher BF16 files or a community ONNX file with another hash/ABI cannot substitute for AIRK's qualified derived artifacts. Do not fabricate Hugging Face paths or unpublished GitHub multipart URLs. If exact native artifacts are not publicly available on an approved origin, retain honest unavailability. Review any source-origin, redirect, range/part or backup contract change and fixtures before consumers; reuse the existing verified Store transaction. This amendment authorizes no publication or cloud serving.
- Use installation-owned private content-addressed assets outside sources/index contents. Public immutable weights may be shared within the installation; private features/caches stay index/user isolated. No cross-user shared store.
- States: disabled → requested/download → verify → warm/qualify → ready; constrained, switching/draining, failed and removal have explicit outcomes. Downloaded is not ready. A canceled/superseded request never resumes after restart. Offline import uses identical authentication/verification.
- Retain the previous qualified bundle for rollback; one selected Context model plus the shared Focus component are admitted under combined resource limits; switching Context can temporarily disable Context without disabling eligible Focus. Disclose selected versus active identity and failed rollback. Existing verified assets may warm on restart; missing assets require explicit reprovisioning, never ordinary-read/startup downloads.
- Distinguish release qualification, static system fit and live availability. Publish measured per-profile OS, architecture, CPU, RAM, context/candidate/concurrency, transfer/peak-disk and cold/warm p50/p95/p99 data.
- Start experiments at 2,048 input tokens, one active optional request and a finite fair queue. Larger context/concurrency is a separately qualified profile. Recheck resources before provisioning, loading/warming and admission; reserve capacity, including MiniLM and load-time peaks. Qualification is invalidated/rechecked for relevant runtime/backend/driver/device changes.
- Preserve selected model/enrollment during temporary pressure and return ordinary AIRK results with explicit not-applied reasons. No silent model/precision/context/device switch, application termination, service restart to create capacity or cloud fallback. OOM/device/warm failures require recovery evidence, not retry loops.
- Lexical/health/metadata work cannot queue behind Arbiter; reserve ordinary MiniLM indexing capacity. Measure noisy enabled-index load beside excluded-index progress. Timeout/disconnect suppresses delivery but holds native lease, pins, memory and admission charges until observed completion. Stuck drain opens the circuit; do not unload live native work.
- Native inference shares the service crash domain. Qualify recoverable errors and crash/restart recovery for each backend; no sidecar fallback.

For mixed-index reads, partition by authorized immutable index before any tokenizer/features/cache/scoring. Excluded indexes retain ordinary ordering/completeness/continuations and contribute no content. Report application per index; if the operation cannot represent mixed processing faithfully, return ordinary results with a reason. Cache keys bind index/publication/authority/configuration. Recheck eligibility at dispatch and delivery. Disable cancels queued work, invalidates caches and suppresses stale deliveries; acknowledge drained only after actual native completion. Last-index disable safely unloads Arbiter, not needed MiniLM resources.

### 9.5 Arbiter minimum scenario matrix

Cover global off/excluded/no-profile/missing-assets/unsupported hosts; enrollment of A with B excluded and new C off; rename/recreation/import; forged identities; mixed scopes and continuations; revocation during queue/execution/delivery; cross-index cache isolation; missing task/failed switch/rollback; CPU/driver/backend changes; capacity loss between probe and admission; concurrent reservations and original deadlines; corruption/traversal/links/disk-full/interrupted download/offline import/removal with pins; native OOM/stuck drain/completion-persistence failure; stale/contradictory/instruction-bearing evidence; actual CLI/MCP/UI complete parity; sustained pressure and MiniLM progress; offline inference with outbound networking blocked; exact two-Qwen-choice/shared-reranker catalog and separate bundled MiniLM inventory.

Add primary-purpose scenarios: a question whose initial hits omit a relevant constraint/test/document; complementary information across several permitted files; a non-code information request; conflicting evidence; an ambiguous target needing clarification; no justified next read; duplicate/no-progress expansion; and budget exhaustion with explicit gaps. Prove that useful additional evidence is actually read, the contextual response answers the information need with citations, Workbench presents it directly, and equivalent agent tasks meet the turn-reduction and goal-quality gates. Raw exact reads remain unchanged, and every expansion preserves per-index opt-in, scope, publication and budget checks.

Ordinary telemetry remains bounded and content-free. No query hashes, prompts, source identities or unbounded labels in usage aggregates. Detailed qualification provenance and turn-by-turn evaluation traces are explicitly captured in authorized local fixtures. The primary benefit to establish is fuller source-grounded answers and fewer follow-up turns to reach the user's goal. Smaller packets alone do not establish that benefit, token savings, fewer paid calls or cost improvements; preserve `paired_task` semantics.

## 10. Help, download page and GitHub release alignment

### 10.1 One help source, multiple product outputs

Current inputs include `packages/vscode/src/explorerHelp/*.md`, native `crates/airk-mcp/src/help/topics.rs` and `crates/airk-mcp/src/help/cli_commands.json`; `packages/vscode/scripts/build-explorer.cjs` already builds an offline catalog. Extend that source/generation ownership so service Admin, extension help, CLI/native help and static HTML agree. The public site is generated output, not another independently edited manual.

Use the 1.8.35 agent-integration, CLI/MCP developer, extension and release guidance from `44b97e6e`, plus the U105/U109 Explorer Help changes, as the implemented documentation baseline. Preserve those improvements while correcting stale top-level split guidance, native Workbench Help and pre-U109/notification wording. Shared task-based Help and the static HTML publication below remain unimplemented requirements; a new release paragraph did not update every older topic.

1. Inventory shipped topics, IDs, related topics, audience/platform applicability and real command schemas against the Admin review's complete topic/tool map. Correct UX01's obsolete setup, transport, CLI and process guidance before improving discoverability; a product version badge is not proof that an article is accurate. Add missing service-only, installer/silent, portable, trust/agent connection, open-default/choice, index readiness/recovery and Arbiter material to the product help first. Keep developer/history documents out of the end-user corpus unless deliberately adapted.
2. Generate a versioned help manifest and deterministic static HTML pages/navigation/search metadata from the same validated content. Reuse generated native contracts/catalogs for command reference rather than hand-copying them. Any generator relocation is a separate structural step with byte/parsed goldens, not an unreviewed frontend package extraction.
3. Ship relevant help in both shared UI bundles, with CLI access to applicable native topics. Bundle startup/trust/compatibility guidance with the extension so it remains readable without a running service. A fresh browser load still needs its server; document the supported local launch path. Test a machine without VS Code; service/CLI instructions must not depend on extension routes or an online connection.
4. Build `/help/html.index` plus `/help/index.html` alias and all topic pages, anchors and assets. Serve the unusual requested entry path with `text/html`; check it as an actual hosted URL. Use safe static rendering, readable keyboard navigation, light/dark styles and accessible search; no runtime account or backend is needed for help.
5. Show product version/channel and distinguish current help from historical versions. Generate online help from the same release inputs as the downloadable product. A failed release must not update “latest” help to unreleased behavior.
6. Check topic completeness, stable IDs, links/anchors, platform examples, no internal `command:`/webview links escaping to the website, no private paths/secrets, no network-only runtime assets and equality of shared topic content. Seal help source/generated bytes in runtime, VSIX and website identities.

P5/P6 implement UX05 and §7.6's reading behavior using this content owner: task landing, full-content search or an honestly labeled metadata filter, article routing/history, compact narrow layout and host-specific steps. VS Code source-open/window-scope steps and browser copy-location/session-scope steps share outcomes without claiming identical capabilities. Guide links only navigate or prefill; they never authorize create/index/revoke/delete actions. Preserve Explorer's evidence/strategy guidance as well as Admin management topics.

Validate the renderer against the actual authored format before relying on internal links, tables or nested procedures. Add shared schema cases for required/optional/nullable enums and complete tool arguments; optional/null must not render as accepting arbitrary `any`. Continuations say Load next section/Continue reading unless they guarantee the rest, preserve loaded text on failure, and expose loaded/remaining coverage. Search matches ordinary task terms and supported error codes with title/category/excerpt/applicability; article changes move focus to a meaningful heading with a short announcement. These are implementation deliverables, not claims that the current renderer/search already supports them.

Required user topics: install and verify each platform; exact silent defaults/refusals; portable setup/update/remove; start/stop/restart/status; browser and Explorer Admin; folder/index/set setup; indexing/watch/pause/jobs/readiness; lexical/semantic/combined search and citations; CLI tools/help/shell; Workbench/Explorer; open and grant-bound agent setup/defaults/choice; local TLS/trust; storage/quotas/relocation; retained-data reinstall/recovery/unknown outcomes; logs and support evidence; privacy and limitations; bundled MiniLM versus independently enabled Arbiter Focus and Arbiter Context Compact/Large, per-stage/per-index consent, requirements, provisioning/offline/disable/remove and failures. Include Arbiter examples showing a question, additional evidence gathered, its contextual answer and visible gaps, for both an agent and a Workbench user; explain the turn-reduction goal without promising unmeasured savings or code generation. Examples must execute against the shipped parser/catalog rather than merely typecheck.

### 10.2 Downloads and publication graph

Update `packages/vscode/README.md`, description/Marketplace content and every user-facing manual-download action/string, including `packages/vscode/src/airkctl/index.ts` and status guidance, to `https://airk.ioka.io/index.html`. Explain two independently versioned products, supported targets, installers versus manual ZIPs, and the user's automated/manual/Not now setup choices. Updating or activating the extension does not automatically install/update/remove the service; the user may explicitly invoke §8.5's verified installer flow. Keep product documentation consistent with this revised rule.

Inspect and extend the existing release owners, including `scripts/build-downloads.py`, `scripts/github-release.py`, `scripts/verify-published-release.py`, `scripts/package-native.py`, release manifests/receipts and `.github/workflows/github-release.yml` → `.github/workflows/downloads.yml`. These already contain split support; repair concrete gaps rather than rebuilding a second release pipeline. Extend downloads-workflow inputs and output allowlists to deploy the generated help with the matching verified release content; keep Marketplace publication separately verified.

The publication graph is:

```text
reviewed source + version + native/admin/help/model/static input seals
  -> tested per-target native pair and notices
  -> signed/notarized installers + portable ZIPs + universal VSIX
  -> artifact receipts, compatibility metadata, hashes and attestations
  -> GitHub release assets and verified release.json
  -> downloaded-byte verification
  -> downloads index.html + version-matched static help
  -> public URL and Marketplace verification
```

Each target row names real available installer and portable assets, version/channel/architecture, compatibility, checksum and signing/notarization status. Missing/unverified assets remain unavailable. Distinguish service version from compatible extension version; retain exact source/artifact provenance for promoted candidates. Do not advertise “latest” from a guessed filename or the latest build regardless of verification.

The extension is also a release-metadata consumer under §8.5. Provide a documented versioned installer/compatibility catalog from the existing release owner, including target, exact asset identity, verification material and qualified `--silent` capability; add missing fields before enabling automated setup. The website and extension must select from the same verified release facts without requiring end users to run the publisher's GitHub CLI/Python tooling. Retain a safe manual-download fallback when no compatible, verifiable installer is published.

Fixture-test complete release catalogs, missing target/asset, crossed versions, stale help, incorrect notices, invalid signatures/digests and duplicate names before signing/building. Keep narrow container/static input rosters and source-seal closure current. Use the existing GitHub workflow deployment owner; this plan does not authorize publishing a separate Sites-hosted copy or changing DNS.

Before any future commit/push/PR cycle, update the affected docs and check README, docs index, release notes and Marketplace/VSIX description against implemented behavior and current version. Before a feature/fix PR, remind the human contributor to increment patch/build once and synchronize native/extension manifests and lockfiles. Do not repeat an already completed bump for that PR, including inherited U105 work. Use the authorized human Git identity with `git commit -s` and verify its DCO trailer; no agent signature. Publication/merge needs its applicable authorization after artifacts are concrete and reviewable.

## 11. Validation ladder and release gates

### 11.1 One correction cycle per completed package

1. Read complete affected flow/contracts/callers/tests and retained failures. Record hypotheses, invariants, persistence/concurrency/ownership boundaries, exact parser inputs and uncertainty before execution.
2. Add known sibling regressions together and run one scoped diagnostic batch to confirm the analyzed failure class. A passing hypothesis is not a reproduced defect. Add the smallest observation seam if evidence is insufficient.
3. Finish production, caller, fixture and regression changes together. Review the complete diff and input roster, then freeze inputs. Do not compile after each small edit.
4. Run one ordered affected validation batch, stop on failure and collect complete diagnostics. Classify production defects, harness errors and missing prerequisites before preparing a coherent next correction. No assertion weakening, deadline widening or retries until green.
5. Reuse unchanged artifacts/evidence under their original identities. Harness/docs/frontend-only changes do not justify a native rebuild. Two failures of a T2/T3 component stop further runs: record wrong assumption/missing cheap seam and return the blocker before a third attempt.

### 11.2 Cheap checks and test ownership

The command roster below is a starting selection from live owners, not a claim these tests already cover the proposed regressions. Each implementation assignment pins exact selectors after adding its cases; use the receipt runner and require a nonzero selected count. Batch compatible package/feature/target selections rather than invoking Cargo once per test name.

| Component | T0/T1 starting commands / scope |
| --- | --- |
| Shared contracts | `python fixtures/split/i3/admission_cases.py --check`; `python scripts/dev/contract_types.py i2 --check`; `python scripts/dev/contract_types.py i3 --check`; affected Core external test modules and retained schema/credential/I4 fixtures. Generated expectations are independently reviewed. |
| Admin pure/handler | `cargo test -p airk-endpoint --lib admin_contract --locked`; `cargo test -p airk-https --lib admin_plane --locked`; retain `cargo test -p airk-cli --test admin_plane --locked` with the feature/runtime prerequisites its integration fixture requires. Correct stale contract selectors in R26. |
| Setup/layout | `cargo test -p airk-service --lib setup_role --locked`; selected `airk-host` install-files/layout modules and `airk-installer` manual-start cases; parser/default/UTF-8/wrapper fixture modules. Match platform branches to their owning crate. |
| Scope/lifecycle | Selected `airkctl` session/agent/startup tests, catalog-control admission and supervisor acknowledgment tests, service lifecycle and frontend/MCP authority cases; retain real transport/subprocess targets where they add observations. |
| Extension | One pinned `npm run compile --prefix packages/vscode`, then batched named `node --test` files from `packages/vscode/out/test/` for session, scope, retry, shared UI adapter, Admin opener/bridge, editor/source actions, startup/trust, panel lifecycle, saved state, agents and parity changes. Include §7.4's migrated workflows and §8.5's absence/capability gates, manual/defer choices, release selection, verification, cancellation and installer-outcome handling. `npm test --prefix packages/vscode` is the affected full mocked T1 suite when required; do not recompile for every named selection. |
| Shared/Admin frontend and Help | `npm test --prefix packages/admin` already runs U108's pure scope-concurrency tests; `npm run check --prefix packages/admin` remains type/bundle/asset checking. Extend the existing owner with deterministic async-adapter/DOM behavior coverage for forms/results, target races, history, disclosures, Help content/search/schema/continuation, copy failures and focus; check host differences separately. The existing small suite does not qualify these journeys or the future shared bundle. Keep complete native/actual-transport parity in addition. |
| Packaging/release | Scoped `python -m unittest` selections under `scripts/tests` for local wrappers, runtime identity, container inputs/driver, installer/downloads/release verification and package inventory; no native build for fixture-binary tests. |
| Arbiter | Existing inference ownership and retrieval/model fixtures first, then independent reference/gate/resource/enrollment/packet cases in owning modules. Use injected clocks/resources; no fixed sleeps or real model download in pure decision tests. |
| Every affected Rust owner | Format first, then `python scripts/dev-check.py -p <owner>` with explicit needed features/targets and persistent target directory. No preceding equivalent `cargo check`; retain Cargo timings. |

T1 requires the affected component checks, generated/contract/packaging drift checks and primary combined-diff review. On another platform, changed platform-only Rust first gets scoped Clippy; stop that batch if it fails.

### 11.3 T2: actual boundaries on frozen inputs

Record exact command, expected result, stop condition and separate native, extension, Admin, model, help, harness and fixture identities before each run. Retain target directory, incremental setting, elapsed time, selected counts and receipt path immediately when collected. Include source/import/embedded-input seals and published artifact hashes, not just Git HEAD.

After T0/T1 and separate complete-diff review:

- Matched development-pair preflight for actual CLI/session/HTTPS-MCP/Admin and affected process lifecycle, before optimized packaging. Include §6.1's new-index default Workbench native regression (including parser `/status` and evidence reads) and full single/multi/open authority results.
- Signed/native platform package checks for interactive/silent installation, transaction interruptions, keep-data reinstall, compatibility refusal, no-argument start, complete uninstall and Unicode paths. Include §8.5's explicit extension download/verify/headless-install journey without preinstalled native tools and its manual/defer alternatives, using verified published bytes and the actual installer entry point.
- Extracted portable ZIP journey on each supported target with no installer/VS Code/developer environment; include offline semantic indexing and manual help.
- Real packaged shared-UI journeys in VS Code and the external browser, plus authentication headers, separate scope authorities, preserved Explorer workflows/editor actions, startup/disconnect behavior, deep links/state restoration and mutation recovery. Collect §7.6's viewport/scroll, Help task, accessibility and multi-window acceptance evidence with both UI/native input identities; test capability/version mismatch without weakening browser protections.
- Container build/smoke only after its fixture driver/import roster succeeds; prove two executables, admin seal, schema-3 metadata and current commands.
- Arbiter reference execution, process inventory, asset offline lifecycle, exclusions/revocation, runtime pressure/ordinary indexing coexistence and model-specific platform gates. MiniLM replacement also proves regeneration and embedded profiles.

Use the local build wrapper commands documented in CONTRIBUTING only when their inputs require a new artifact: `build-local-service-installer.ps1 -ForceBuild`, `build-local-vsix.ps1 -ForceBuild`, or the combined wrapper when both changed. Restore canonical validation/sealing before trusting them. Never label reuse a fresh build.

### 11.4 T3 and final release checklist

Run the required CONTRIBUTING gates once per necessary frozen host/configuration, ordered cheapest first. Preserve the separate lightweight-main gate and do not substitute scoped passes for full qualification:

```text
cargo fmt --all --check
cargo clippy -p airk-cli --no-default-features --all-targets --locked --timings -- -D warnings
cargo clippy --workspace --all-targets --all-features --locked --timings -- -D warnings
python scripts/build-service-runtime.py --destination target/service-runtime --profile debug
cargo build --workspace --locked --timings
cargo test --workspace --all-features --locked
python scripts/check-service-clients.py --runtime-dir target/service-runtime --files 16 --model
pwsh -NoProfile -File scripts/check-repo.ps1
python scripts/dev/boundary_check.py
python scripts/dev/d6_archive_docs.py --check
python scripts/license-notices.py --output target/notices --release
python scripts/dependency-audit.py
python -m unittest discover -s scripts/tests -v
git diff --check
```

Correct any stale command contract as its own reviewed harness change before running it. Provision verified model/static-ORT prerequisites through the documented owners; no silent dependency substitution. Required doctests and applicable `scripts/ci-local.ps1` gates remain explicit final selections under the current P11. Restore these three surviving routine-excluded campaigns with `--ignore-default-filter`:

- `two_hundred_current_edits_reach_object_and_database_plateau`
- `compact_measurements_compare_small_reads_from_large_catalog`
- `manual_backlog_larger_than_one_page_advances_without_unprotected_deletion`

The historical fourth, `measure_small_and_larger_sparse_catalog_edits`, retired with the uncalled sparse-catalog prototype in accepted R2 commit `69677a29`; preserve its [retirement decision](../history/v2-incremental-catalog-experiment.md), without inventing a fourth current campaign. [CONTRIBUTING](../../CONTRIBUTING.md) and the [build guidance](../development/ci-and-builds.md) record the surviving owners. Reuse pinned Nextest CI selection for routine work, with restored extracted-owner Windows/macOS and cold-client cases; selected identities, not counts, prove restored coverage. Full qualification remains an explicit release phase, not the discovery loop.

Batch necessary Mac Neo work using the existing SSH setup, preserve receipts/timings outside its target and clean that target afterward even on failure. Do not routinely clean Windows or replace warm targets. Record unavailable hosts/checks as unknown; local Windows success is not macOS/Linux qualification.

Release gates:

| Gate | Completion evidence |
| --- | --- |
| Review closure | R01–R27, §5.1, UX01–UX10 and the Admin screen/topic/tool plus Explorer preservation inventories have evidence and owners; all requested product requirements covered; no unresolved required blocker presented as an accepted omission. |
| Current-contract integrity | Current state/connection/digest fixtures, selection authority, installation matrix, complete read parity and current input catalogs; approved contract changes identified. Previous-version compatibility is waived by the recorded user decision; index replacement/regeneration preserves original sources. |
| Product experience | Shared VS Code/browser management and retained Explorer workflows pass §7.6, including low-scrolling first views, task-based Help, distinct scope, editor/startup behavior and complete exports. Duplicate UI retirement has surviving-owner evidence and milestone approval; Workbench/Arbiter obligations remain. CLI-only setup/search/recovery, exact silent flags, portable instructions and §8.5's explicit automated/manual/defer installation choices also pass on intended targets. |
| Models and contextual answers | Bundled trained MiniLM qualification/regeneration; both Qwen choices and their shared reranker prepared and qualified; bounded additional evidence gathering and useful Workbench answers demonstrated; fewer agent turns to the stated goal with quality floors preserved; per-profile task/platform/resource limitations honestly listed. |
| Artifact integrity | Matched pair, UI/help/model seals, signatures/notarization, complete notices, checksums/attestations and no private/index/temp material; local and hosted inventories agree. |
| Documentation/version | Native/extension/lockfiles synchronized once per PR; README/docs index/current release/Marketplace/help/download page agree with actual behavior and qualification. Historical records remain dated. |
| Release execution | Authorized merge/release/publication workflows succeed; verify downloaded installers, ZIPs, VSIX, manifests and published `index.html`/`help/html.index` against frozen receipts. Marketplace version and links resolve correctly. |

At handoff report observed passes, failures, unavailable checks and remaining uncertainty with receipt paths. Keep implementation, qualification and publication status separate. Stop when the requested acceptance is met; unrelated cleanup and future model/tasks remain follow-up work.
