# Indexing plan measurements

Scripts for the [indexing performance plan](../../docs/indexing/performance-plan.md).
They measure how long indexing takes and where the time goes, before and
after the plan's changes, so the two can be compared on the same inputs.

## `baseline.py`

Runs one indexing operation through the kernel's component harness and writes
a receipt.

- **Input:** the `vector_performance` test binary of `airk-kernel`, built with
  the `airk-core/stage-timing` feature; a private copy of a source tree; an
  empty or existing index state folder for that tree.
- **Output:** one JSON receipt for each operation, with wall time, the
  kernel's index report, stage totals and the size of the index on disk.
  A receipt holds counts and timings only. The report's path-bearing
  diagnostic lists are reduced to their lengths, and search results to a hit
  count.

Each operation is a new process of the harness, so a search sample includes
opening the index and loading the model. It is not the latency of a running
service.

### Build the harness

These commands document the pre-1.10 `vector_performance` harness.

Provision the offline model cache below, then build the harness.

```console
cargo test -p airk-kernel --test vector_performance --features airk-core/stage-timing --locked --offline --timings --no-run
```

Without the feature the harness still runs and the receipts' stage lists are
empty.

### Measure

```console
python scripts/indexing-plan/baseline.py run --harness <vector_performance.exe> --source <tree> --data <state> --temp <scratch> --label munarium-cold --operation index --output <receipt.json>
python scripts/indexing-plan/baseline.py run ... --label munarium-rescan --operation index --output <receipt.json>
python scripts/indexing-plan/baseline.py run ... --label munarium-edit --operation edit --edit-file README.md --marker <unique-token> --output <receipt.json>
python scripts/indexing-plan/baseline.py run ... --operation install-model --model-dir <profile-folder> --output <receipt.json>
python scripts/indexing-plan/baseline.py run ... --operation search --query "<text>" --mode lexical --output <receipt.json>
python scripts/indexing-plan/baseline.py summary <receipt.json> <receipt.json>
```

Operations:

| Operation | What it measures |
|---|---|
| `index` | An index pass. On an empty state folder it is the cold pass; repeated, it is the rescan with nothing changed. With a model installed it also builds every vector before it returns. |
| `reindex` | A full rebuild. |
| `edit` | Appends one marker line to a file, indexes, searches for the marker, and restores the file. |
| `install-model` | Installs one embedding model profile into the state folder. |
| `search` | Repeated lexical or vector searches, each in a new process. |
| `status` | The kernel's status for the state folder. |

The `edit` operation writes to the source tree and restores it afterwards.
Give it a private copy, never a working repository.

`summary` prints one row for each receipt and its largest stages. A parent
stage includes its children: `publish` includes `publish.metadata`, which
includes `publish.metadata.load`.

## `run-baseline.ps1`

Runs the fixed sequence the plan compares before and after (steps P0.3 and
P7.2), one receipt for each operation:

| Step | Operations |
|---|---|
| `small-base` | cold index, rescan, one edited file |
| `large-base` | cold index, rescan |
| `small-vectors` | install the model, index with every vector built, lexical and vector search samples |

- **Input:** the harness, a run folder that already holds `sources\<name>`
  for each source plus the folders `data`, `receipts`, `logs` and `tmp`, the
  repository root, the verified human's SID, and for `small-vectors` one
  model profile folder.
- **Output:** receipts in `receipts\`, one command line for each operation in
  `logs\commands.log`, and an ownership audit of each index it creates.

```powershell
pwsh -NoProfile -File scripts/indexing-plan/run-baseline.ps1 -Harness <vector_performance.exe> -Run <run-folder> -Root <repository> -ExpectedSid <human-SID> -Small <small-source-name> -Large <large-source-name> -ModelDir <profile-folder>
```

It refuses to reuse a state folder or overwrite a receipt, so a repeated run
needs a new run folder. It runs as the verified human and checks each output
folder with the guard in `scripts/dev/assert-human-execution.ps1`.

## `seam_census.py`

Counts the call sites of the old index store's public functions, for step
P1.1 of the plan.

- **Input:** the repository's `crates` folder. It reads source text only.
- **Output:** a Markdown table on standard output and, with `--json`, the
  full census: each public function of the reader, the writer and the file
  store, where it is defined, and how many textual call sites each crate
  has, apart from tests.

```console
python -I -B scripts/indexing-plan/seam_census.py --crates crates --json <census.json>
```

A count is a sizing aid. A common name such as `head` also matches calls on
other types; the table marks those names. The compiler is the authority once
the old functions are removed.

### Where receipts go

Receipts, state folders, source copies and scratch files belong in the
plan's private folder under `artifacts/indexing-plan/`, which Git ignores.
Only this folder's scripts and the figures quoted in the plan are committed.

## Tests

```console
python -I -B -m unittest discover -s scripts/indexing-plan
```

The tests cover the script's own logic and run no harness.

## Offline model cache

Hosted builds fetch the original FP32 checkpoints from the two pinned Hugging Face
revisions. The fetch command uses the Python standard library and public HTTPS.
It checks the size and SHA-256 of each publisher's `model.safetensors`,
`tokenizer.json` and `config.json` before placing them under `<inputs>/minilm/`
and `<inputs>/gte/`. Use a destination whose path contains no symbolic links
or Windows reparse points. A rerun verifies and reuses existing files. The converter
takes both license texts from the repository.

```console
python -I -B scripts/model-build-inputs.py fetch --destination <inputs>
python -I -B scripts/provision-local-model.py --source-directory <inputs> --destination <cache>
python -I -B scripts/provision-local-model.py --destination <cache>
```

Conversion runs offline with CPython 3.13.7 and NumPy 2.3.2. It produces one
`model.fp16.safetensors` per model and verifies both cache directories.
The last command verifies an existing cache. Set `AIRK_BUNDLED_MODEL_DIR` to
`<cache>` for the service build.

For a receipt with the full tensor index, run
`python -I -B scripts/indexing-plan/convert_checkpoints.py <minilm|gte> <publisher-directory> <empty-directory> --receipt <new-json-file>`.
Integer buffers precede floating buffers. Names are sorted within each group.
The compact ASCII JSON header lists dtype, shape and offsets in that order and
ends with spaces to the next eight-byte boundary. An eight-byte little-endian
header length precedes it. The converter preserves I64 values and rounds finite
FP32 values to IEEE binary16, nearest with ties to even.

The 10 December 2026 conversion used converter SHA-256
`7d07d9d59d19f964e986342d379db367651db3cc31cc664c945fc142c1d5610a`.
Two conversions into independent empty directories produced identical files
and identical full tensor receipts for each publisher checkpoint.

| Model | Output bytes | Weight SHA-256 | Tensor receipt SHA-256 |
| --- | ---: | --- | --- |
| MiniLM, 103 F16 tensors and one I64 position buffer | 45,441,912 | `e0d20df3bf952fe167a1d822e435f1d8d7a63f13e1f8c33cc3881ae1d707dfb0` | `b34f2e60e3294c8a31ddf0fe86e2f407b71f7ab1f0f238e857dbd83dc32e5772` |
| gte, 138 F16 tensors | 299,225,378 | `901033a8ca704cbed3c715a6011d8b474380cd110534445d6d51cf11dd85ddd1` | `2cf5c81e9fa3d46487d03585ce42a4f985b9a220c4285334c44b5d7c3966bf97` |

The receipt records every output tensor's name, dimensions, dtype and byte
range, the publisher revision and input SHA-256, and the tokenizer,
configuration and license hashes.
