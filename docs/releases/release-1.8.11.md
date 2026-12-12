# AIRK 1.8.11 local working build

**7 November 2026 — unpublished manual-test candidate.** The maintainer requested
**1.8.11** for the simplified local-user Indexing workflow, clear index deletion
and the VSIX update-detection fix. Native packages, extension and lockfiles must
agree before packaging. This authorizes a local VSIX build; publication and later
1.9.0 promotion remain separate. The [1.8.10 record](release-1.8.10.md) retains its
original source, package hashes, test results and failures.

## Simplified Indexing

| Tab | Task |
| --- | --- |
| **Search scope** | Check local indexes and index sets, then choose **Apply selection**. **Refresh choices** reloads current choices. |
| **Index library** | Create and manage indexes, inspect sources and settings, split when useful, and **Delete index**. |
| **Index sets** | Create and manage named reusable search groups using existing indexes or selected source scopes. |

The local developer no longer manages grants or saved window associations in the
normal UI. Native scope and access records remain internal to the existing host
and catalog owners. Checkbox edits are drafts until explicitly applied. Evidence
MCP remains read-only, and a window's choice does not silently rewrite an external
coding agent's configured scope. Native `Project`/grant API names remain for
compatibility; the UI calls these reusable groupings **index sets**.

**Delete index** opens **Delete this index?**. The explicit **Delete index and stop
maintenance** confirmation uses the existing native retirement request, stops
maintenance and removes current set/default references. Owned derived data is
cleaned up separately. The result confirms logical removal and explicitly says
physical cleanup completion has not been observed in that view. Source files, shared models and independent indexes remain
untouched. A differently shaped new index can cover some of the same source files
without splitting: use a distinct storage leaf, collection and backing identity.
The exact retired backing cannot be reactivated or used to clear its permanent
exclusion policy. See [setup](../product/setup/service-project-setup.md) and
[deletion details](../product/setup/service-project-retirement.md).

## VSIX updates

The installed extension observes its flat host/UI JavaScript and CSS payload,
including same-version UI-only rebuilds. An already open Explorer receives the
pending-update state and offers **Reload to finish update**. Choosing it loads
the updated host and UI together. Local installation scripts verify every
shipped flat JavaScript/CSS file against the VSIX. Metadata detection still uses
filenames, size and modification time; equal-size replacements retaining the
same timestamp can evade same-version detection. Installer verification checks
SHA-256 independently.

## Validation and package evidence

Earlier 1.8.10 package and test results do not qualify this candidate. The
current qualification record follows. Native and extension source checks are
complete. The optimized runtime, model/client smokes, native archive and Windows
VSIX verification passed. Exact artifact identities are recorded below. Installed-editor acceptance,
macOS/Linux qualification and publication remain separate unless explicitly
recorded below.


## Development record

The maintainer rejected the former **This window / Projects** presentation as
confusing for a developer's own local indexes, selected **Search scope / Index
sets**, requested direct deletion and a fresh 1.8.11 package, then authorized
committing and pushing the journey without creating a PR. The source commit also
retains the earlier uncommitted MCP QA and 1.8.10 Indexing work. Their dated
release/review records preserve the original observations instead of treating
older packages as qualification of this source.

The host preserves the native ownership model behind the simpler controls.
Whole-index selections use exact-owned immutable supporting sets, with a
fingerprint cache for repeated choices; A → B → A reuses its supporting set.
An independent window's different choice cannot rewrite those memberships.
Named-set edits preserve existing partial-folder scopes. Exact saved selections
revalidate current memberships and source policy on reconnect. Stale choices
stay visible but inactive. Failed or uncertain mutations do not replay or silently reactivate a stale
selection; any restored grant must pass current native metadata validation. A restoration epoch
prevents late responses from replacing a newer selection. Deselecting everything
persists an explicit empty scope. Distinct choices and native grant history
remain subject to existing catalog capacity; this change adds no new garbage
collector.

Separate source reviews covered the scope/UI changes and the retained native,
MCP, storage and packaging journey. The primary reviewed the combined changes
and validation evidence. Reviews found and corrected pagination retention,
partial-membership preservation, cross-window scope interference, stale restore
races and failed-save status before packaging.

## Selected current validation

- `npm test --prefix packages/vscode`: host, webview and Assistance compilation,
  bundle/catalog drift check and **881 passed / 0 failed / 21 optional cases
  skipped**. The separately exercised native scope case is one of those optional
  default-suite skips.
- Actual matched-debug native scope preflight: **1 passed / 0 failed** in
  **41.718 seconds**, including four actual CLI scope reads for direct indexes,
  named sets, mixed selections and a renamed set. It also checks full-source
  memberships, native setup/publication and explicit empty scope without catalog
  writes. This is an actual native transport test, separate from renderer mocks.
- Actual native delete/recreate preflight:
  `cargo test -p airk-cli --no-default-features --test combined_reads --locked
  --timings explicit_retirement_allows_fresh_subset_index_without_split --
  --nocapture` passed. Test execution took **30.13 seconds**, wrapper including
  compilation **71.390 seconds**. It proves worker removal, physical cleanup,
  independent new subtree-index setup, unchanged original sources and unchanged
  healthy-index publication.
- Actual browser component review passed for all three screens, checkbox Apply,
  visible library deletion and removal of grants from the normal flow. Screenshots
  use fictional metadata and do not claim installed-editor acceptance.
- `python -m unittest discover -s scripts/tests -v`: **484 tests, 0 failures,
  9 expected/environment skips**, **31.779 seconds**. This includes installer
  hash verification against Explorer/Workbench assets.
- Repository checks, version synchronization at **1.8.11** and whitespace checks
  passed.
- Offline dependency gate passed in **19.714 seconds** with existing pinned tools:
  source policy, cached Rust advisories, Cargo deny and frozen Cargo vet. The
  advisory snapshot is dated 6 November 2026. Fresh Rust/yanked-package checks and
  npm advisory queries were not run; this is not a fresh release advisory audit.

Every Cargo step reused `artifacts/v190/p10-target`; Windows development steps
used `CARGO_INCREMENTAL=1` and retained Cargo `--timings` HTML:

| Command/scope | Elapsed | Result |
| --- | ---: | --- |
| `cargo fmt --all --check` | 5.728 s | Passed; new external regression formatted again before compilation. |
| `python scripts/dev-check.py --workspace --all-features --target-dir artifacts/v190/p10-target --skip-fmt` | 66.951 s | Strict workspace Clippy passed. |
| `cargo check -p airk-cli --no-default-features --all-targets --locked --timings` | 57.638 s | Lightweight main passed. |
| `python scripts/build-service-runtime.py --profile debug --destination artifacts/local/1.8.11-indexing-20261107/runtime-debug` | 134.908 s | Fresh matched debug pair and release notices passed. |

The debug native compiled-source seal is
`17a2a8b144653cb536561baa8f54d4f75b90810d141f058f3a49e982bb2e16be`
across **978 inputs**. Final catalog regeneration preserved that identity.
Timing reports, original outputs, native fixture receipts and browser screenshots
are retained under ignored `artifacts/local/1.8.11-indexing-20261107/`; Cargo
HTML remains in the persistent target's `cargo-timings/` directory.

Initial local failures remain recorded: the first Python run encountered an
in-progress UI encoding write and a newly allowlisted module not yet compiled;
the encoding was recovered against the exact original source hash before edits
were reapplied. Initial extension runs exposed a missing required `next` input
and outdated display-label/test assumptions. Three scope preflight failures
omitted required `query_scope.view` and/or inherited an unsupported
`response_mode` from the fixture helper. Those test inputs were corrected; the
native orchestration then passed. The successful final runs above are distinct
from those original failures.


## Complete Windows native workspace run

`cargo nextest run --workspace --all-features --locked --offline --timings
--profile ci --ignore-default-filter --no-fail-fast --retries 0 --test-threads 4`
passed **2,721 / 2,721 tests**, with **51 skipped** and **zero retries**. Execution
took **1,653.644 seconds**; the command including compilation took
**1,749.956 seconds**. JUnit, the exact command, source seals and Cargo timing
report were retained. The source seal above was unchanged before and after the
run. All four routine excluded campaigns were explicitly restored and passed:

| Campaign | Execution |
| --- | ---: |
| Large-catalog compact reads | 256.110 s |
| 200-edit retention plateau | 155.017 s |
| Sparse catalog edits | 31.333 s |
| Manual backlog | 118.775 s |

The run used a new child of the existing verified sandbox-owned fixture base,
with its inherited owner-only permissions, plus a process-local
`XDG_CONFIG_HOME` under this run directory. Existing identities, ACLs and global
configuration were unchanged. This satisfies the documented private-boundary
fixture requirement; the earlier 1.8.10 failures remain in their original record.
A post-run wrapper failed to print a Unicode summary through its CP1252 console
after persisting the native exit code **0**. The complete native log, JUnit and
receipt independently show the pass; the wrapper note is retained, and no tests
were rerun to replace that observation. The final formatting check passed again
in **5.766 seconds** before final lint/build checks.


Final post-regression checks passed using the same warm target, development
incremental setting and retained Cargo timings: scoped CLI strict Clippy with all
features/targets in **40.065 seconds**, and the required default workspace build
in **41.792 seconds**. JUnit independently reports **2,721 executed cases across
68 suites, zero failures and zero errors**; Nextest's 51 skips are recorded in
its command summary rather than emitted as JUnit cases.

Serial workspace doctests passed in **35.607 seconds** across **8 crate targets**.
There were **zero eligible examples**, not eight executed examples.


## Preserved defaults and unindexed-window verification

A final compatibility review found that saving an existing index set could
replace its independent default-index preference with every membership, even
for a name-only rename. The extension now initializes defaults only for new
sets. Existing edits preserve native defaults; native membership removal already
prunes references to removed indexes. Unit and actual native catalog/CLI
regressions verify that an independently saved empty default selection and its
revision survive a rename. The final native scope preflight passed in
**41.718 seconds**. The earlier successful **41.360-second** run remains its
own observation.

Opening a new unindexed **folder**, saved **single-root .code-workspace**, or
saved **multi-root .code-workspace** creates no index. Three added activation
regressions run with automatic runtime setup enabled and assert zero native
registrations, source/index/watch/planning mutations, invented editor
registrations and automatic MCP scopes through activation, focus and refresh.
The focused onboarding suite passed **46 / 46**; the complete final extension
suite passed **881 tests / 0 failures / 21 optional skips**. These exercise the
actual activation implementation with a native-metadata fixture; they are not
claims of a separate installed-VSIX window test. Runtime installation/connection
may occur independently; new index creation still requires explicit reviewed
setup in **Index library**.

An exploratory workspace test incorrectly expected an Explorer context while
no evidence/control connection had been selected. That unrelated fixture
expectation failed and was removed; the final workspace-file and zero-mutation
assertions passed. Original outputs are retained separately from the final pass.

## Fresh optimized native producer

`python scripts/build-service-runtime.py --profile release --destination
artifacts/local/1.8.11-indexing-20261107/runtime` passed in **831.818 seconds**,
including the **5m07s helper** and **8m32s lightweight main**. The persistent target
remained `artifacts/v190/p10-target`; the development `CARGO_INCREMENTAL` override
was removed, so Cargo release profile defaults applied. Both Cargo timing reports
and release notices for **366 third-party packages** are retained.

The native producer started at implementation commit
`f1ec799af5a56d1db55cb0acfa82f3c82f215fcb`. The subsequent defaults correction and
unindexed-window regressions change extension/test inputs only. All **978 native
build inputs** still match the exact compiled-source seal above; the native
producer identity and original build receipt are retained, rather than relabeled
as a rebuild of the later extension commit.

| Native image | SHA-256 |
| --- | --- |
| Main | `90e8b5b7cbcd01e7bc9c3186cda18fc32930ee127cac34037204576b10d8a73a` |
| Inference helper | `51cf8c1355866ee7233c93a8a5acdb872e02bc5889f74748ba83336d68fbeebd` |

The actual optimized bundled-model/vector campaign passed in **19.438 seconds**:
helper inference, persistent DiskANN, default/vector/hybrid reads,
opt-out/re-enable, invalid-model refusal and source preservation. The optimized
service-client/model campaign passed in **26.414 seconds**, including
inline/reconnect/same-index reads, failure receipts/log details and source
preservation. These are native runtime smokes, separate from installed-editor,
macOS/Linux or publication qualification. Local Node was **24.21.0**; this is not
an assertion of testing under CI's separately pinned Node version.


## Verified local Windows package

Native packaging passed in **15.563 seconds** and VSIX packaging in
**17.724 seconds**, with no package-gate rerun. Both package manifests identify
corrected extension commit **`e03d56e7b7c5d3bf490e7a95fa16bdbf7426ff83`**, tree
**`a5d3b22bd82e84a103b3e00ac2650fb70eed8e22`**, and a clean checkout. The exact
native input seal still matches its original fresh producer; its original
`f1ec799` build origin is retained separately.

- Artifact: `artifacts/local/1.8.11-indexing-20261107/vscode/publish/airk-1.8.11-win32-x64.vsix`
- Platform/version: **win32-x64 / 1.8.11**.
- Size: **77,659,089 bytes**, **777 archive entries**.
- SHA-256: `0e2dc5f4de1143fc73c7b36cffa2c3ad6fdd4686712f394d5398633fc93e4866`.

The primary independently verified the archive hash, native/extension manifest
version and commit/tree agreement, native executable hashes and install
inventory, the packaged host/scope/UI/style/route bytes against the corrected
compiled output, and the four requested labels. The corrected default-preserving
host code is present. Build/test/private-index directories are absent from the
archive. Ad hoc archive inspection initially assumed different native paths or
helper filenames; those lookups were corrected to the actual allowlisted
`native/runtime/airk.exe` and `native/runtime/airk-embed.exe` paths. This required
no archive or product correction, and the canonical package gates passed on their
first run.

The final packaging compile of the exact committed source passed, including host,
webview, Assistance and bundle/catalog checks. The evidence directory retains
**15 native/build/package stage receipts**, JUnit and **11 Cargo timing reports**,
plus `native-validation-summary.json`, `vsix-verification.json` and the separate
`primary-vsix-verification.json`. The final documentation commit records these
outputs; it does not relabel or rebuild the already sealed candidate.

This is an unpublished local Windows manual-test VSIX. Source/activation
regressions verify the no-auto-index behavior, but a separate installed-VSIX
editor run was not performed for this candidate. macOS/Linux acceptance, fresh
online advisory qualification, manual UI acceptance and publication remain
separate. No PR, merge, Marketplace or GitHub release publication is part of this
work.
