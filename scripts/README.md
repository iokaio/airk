# Repository tooling

The [source rescue catalogue](../docs/arbiter/source-rescue.md) links every receiving README and records coverage and reproduction limits.

Build, verification and model-reproduction implementation belongs in tracked
source folders. Generated artifacts, datasets, weights, caches and execution
receipts remain separate inputs/outputs; they are not a substitute for source.

- Arbiter research and reproduction (`git show 609d3ae1e:scripts/arbiter/README.md`): training, export,
  evaluation, analysis, versioned recipes and source provenance.
- [CUDA static runtime](cuda-static-runtime/README.md): native build verification
  and the final optimized graph collector.
- [Incremental CUDA producer](cuda-static-incremental/README.md): authenticated
  single-translation-unit rebuilds and input-freeze generation.
- [Native process helpers](cuda-native-execution/README.md): maintained owned
  execution primitives used by CUDA and model checks.
- [Local build workflow](local-build-README.md): application build and packaging.
  The Windows standalone packager extracts the compiled installer and checks
  its placed model, images and C7 receipts. The extracted service image reports
  build health through `observe-runtime-build` without running Setup.
- `python -B scripts/package-workbench-model.py` provisions or verifies build
  inputs for the built-in gte reranker. It keeps the publisher INT8 and FP16
  graphs, tokenizer and config in `temp/gte-embedded/` by default. Set
  `AIRK_GTE_MODEL_CACHE` to use another verified build cache. The producer
  stages those files and the tracked Apache license and attribution against
  the [scorer catalog](workbench-scoring/gte-catalog.json).
- `python -B scripts/package-portable.py --native-dir <C7 publish dir>
  --vsix-dir <matching VSIX publish dir> --output artifacts/<fresh dir>`
  produces a Windows or macOS ZIP or a Linux tar.gz with the selected
  channel's VSIX. Its manifest binds the same native bytes used by the
  corresponding installer. See the [portable plan](../docs/alt-installers.md).
- [Bearing study tools](bearing-study/README.md): retained actor and replay tools,
  opportunity counting, pilot checks and route fixtures.

Each workflow README states prerequisites, commands, output locations and limits.
A source migration or passing lightweight test is not model or release qualification.

Repository checks run [the Linux peer custody lint](dev/check-native-peer-custody.py).
It checks the Workbench attestation sources for Linux start ticks or direct
numeric process lookups outside the native peer owner.

The Python suite under `scripts/tests/` runs with
`python -m unittest discover -s scripts/tests -v`. The downloads-page and
release-planner tests share `release_listing_fixture.py`. Its synthetic
GitHub listing and serialized build record use an independently specified
AIRK 1.9 asset roster and need no network credentials or installed service.

## Windows checkout permissions

The [checkout permissions helper](dev/protect-airk-checkout.ps1) shows
inheritable write grants that would make a checkout unsuitable for held CUDA
inputs. Run it as the checkout owner from the repository root.

TICKTICKTICKpowershell
pwsh -NoProfile -File ./scripts/dev/protect-airk-checkout.ps1 -Repository .
TICKTICKTICK

Review the proposed changes before supplying TICK-ApplyTICK. Apply saves the
original checkout-root DACL to LocalApplicationData and protects the root
from inheriting new grants from its parent. Children inherit the checkout
policy according to their own inheritance settings. Use TICK-ProbeTICK to inspect
repository-relative files and directories for remaining grants.
