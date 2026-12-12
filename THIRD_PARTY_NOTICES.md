# Third-party dependencies and design inspiration

AIRK includes no vendored source from Munarium, VCP or `temp/`. The [inspiration record](docs/inspiration.md) describes the design inputs.

AIRK uses three Candle 0.11.1 crates from Hugging Face, `candle-core`, `candle-nn` and `candle-transformers`. Each offers MIT or Apache License 2.0. AIRK distributes them under Apache License 2.0. The same upstream Apache license text covers all three crates. The `safetensors` 0.8.0 crate uses Apache License 2.0. [Dependency and license review](supply-chain/reviews/candle-cpu-2026-12-10.md)

Both embedded checkpoints use Apache License 2.0.

- Sentence Transformers published `all-MiniLM-L6-v2` at revision `10dbd2f06a8baf40ad285b037edda610c1b9a57c`. [Publisher checkpoint](https://huggingface.co/sentence-transformers/all-MiniLM-L6-v2/tree/10dbd2f06a8baf40ad285b037edda610c1b9a57c) · [MiniLM catalog](crates/airk-retrieval/src/model_catalog.json)
- Alibaba-NLP published `gte-reranker-modernbert-base` at revision `f7481e6055501a30fb19d090657df9ec1f79ab2c`. [Publisher checkpoint](https://huggingface.co/Alibaba-NLP/gte-reranker-modernbert-base/tree/f7481e6055501a30fb19d090657df9ec1f79ab2c) · [gte catalog](scripts/workbench-scoring/gte-catalog.json)

AIRK verifies the publisher files and reproducibly converts their FP32 learned weights to FP16 safetensors. The service verifies the converted weights against the catalog digests and widens them to FP32 when loading each model on CPU.

Native packages and the extension carry the model licenses and catalog records under `notices/all-MiniLM-L6-v2/` and `notices/gte-reranker-modernbert-base/`. The gte notice credits the publisher and the ModernBERT authors.

Rusqlite and libsqlite3-sys use upstream commit [`2a71e35d94b2a02f7dd4a0c4cfd59c339370e747`](https://github.com/rusqlite/rusqlite/commit/2a71e35d94b2a02f7dd4a0c4cfd59c339370e747), whose package versions are 0.40.1 and 0.38.1, with SQLite 3.53.3. The registry 0.40.2/0.38.2 pair bundles SQLite 3.53.2 and lacks the [extended-local-path Windows WAL locking fix](https://github.com/sqlite/sqlite/commit/2429af2e0ce2e4c643786f8d2533f79d974e3270). This exact source pin retains upstream MIT license texts and SQLite's public-domain notice; no upstream source is copied into AIRK. Replace the pin only with a bundle containing that fix and rerun the canonical long-path concurrency regression.

**Registry review, 2026-10-21 ([issue #32](https://github.com/iokaio/airk/issues/32)):** crates.io still lists 0.40.2 and 0.38.2 as the latest stable releases. The published `libsqlite3-sys` archive's SHA-256 is `f1d20bef17f513b9b3004532233187769cd072d790971f4e4da0e346eb6401e8`; its bundled source identifies SQLite 3.53.2. A registry-only replacement containing the required fix is therefore unavailable at this review date. The Git source remains pinned in both the manifest and lockfile pending a suitable published release; this finding is not recorded as fixed in 1.2.5.

Native filesystem events use Notify 8.2.0 (`CC0-1.0`) with Notify-Types 2.1.0 (`MIT OR Apache-2.0`), Linux Inotify 0.11.5 (`ISC`) and macOS FSEvent-Sys 4.1.0 (`MIT`) where applicable. AIRK uses Candle under Apache License 2.0 and Hugging Face Tokenizers 0.23.2 under Apache License 2.0. The release inventory includes the notices for the resolved dependencies.

The 1.9.0 advisory repair updates the locked Serde, URL and MCP SDK dependencies. The SDK now uses Jiff 1.1.1 for timestamp formatting. Its archives provide MIT terms, and the SDK and its Unicode category dependency provide Apache-2.0 terms. The release inventory takes those texts from the locked archives. [Dependency source and notice review](supply-chain/reviews/dependency-audit-1.9.0-2026-12-09.md)

[scripts/license-notices.py](scripts/license-notices.py) produces a locked dependency inventory with package/version/license/source and copies dependency license/notice files into a release bundle. The Docker build includes that bundle alongside AIRK's LICENSE and NOTICE. Native release packages must do the same. This Markdown page is an overview, not a substitute for third-party license text.

Repository-format extraction adds pinned Tree-sitter HCL 1.1.0 (Apache-2.0), Dockerfile-Updated 0.2.0, Proto 0.4.0, GraphQL 0.1.0, CMake 0.7.1 and Make 1.1.1 (MIT). These share the existing Tree-sitter 0.25.10 runtime. Dockerfile and Make omit license texts from their registry archives; their exact upstream revision texts and SHA-256 digests are pinned in `third_party/licenses/sources.json` and included in generated notices.

Composite extraction adds Cortexkit-Tree-Sitter-SCSS 1.0.1 and Tree-Sitter-Razor 0.1.0 (MIT), using the same Tree-sitter runtime. SCSS's omitted license text is pinned to its upstream revision under `third_party/licenses`; Razor includes its license in the crate archive. Neither dependency supplies a framework compiler or runtime.

The bundle also includes `bom.cdx.json`, a CycloneDX 1.6 SBOM of Cargo's resolved graph, including workspace, development, build and conditional-platform packages. It records package URLs, declared license expressions and dependency edges. It is not an inventory derived from a linked executable, an attestation, a vulnerability scan or a complete container/base-OS inventory.

Some registry packages omit standalone license texts. Pinned upstream texts and their exact URLs/digests are recorded under [third_party/licenses](third_party/licenses). The refresh script retrieves only legal records, not implementation source. The r-efi records include its pinned AUTHORS files, which contain MIT permission and copyright notices. The rsqlite-vfs text comes from its VCS-pinned parent workspace. WinAPI 0.4.0 target texts come from publication commit `9497609ef44cc9bcd16cd2411c0ee6ccaf5483aa`; all 1,389 i686 and 1,418 x86_64 distributed payload files match that commit's Git blob hashes, with package/version manifests matching too.

The Rust Sigstore verifier dependencies at 0.17.0 carry the pinned upstream workspace Apache-2.0 text. RustCrypto CMS 0.2.3 is offered under Apache-2.0 or MIT. AIRK includes the Apache-2.0 text linked by its pinned publisher README. The published archive checksums, revisions, declarations and notice hashes are recorded in [sources.json](third_party/licenses/sources.json).

Where upstream supplies no separate text, the bundle preserves the publisher's package license/author declaration. Each such package also needs a dated maintainer release disposition for its exact version and pinned revision. Sealed runtime payloads run `license-notices.py --release`, which fails for any package without a matching disposition, so a changed dependency is reviewed again rather than inheriting an older approval.

**Release disposition, 2026-10-30:** the maintainer accepted the pinned publisher declarations of PDF-Extract 0.12.1, Adobe-CMap-Parser 0.4.1 and Type1-Encoding-Parser 0.1.1 for redistribution. The decision, revision and evidence are recorded under `release_disposition` in [sources.json](third_party/licenses/sources.json), and generated declaration records state `release_review: accepted`. This is a maintainer release decision, not legal advice or a replacement license grant. htmlescape left the resolved graph with the Tantivy removal first implemented in the unreleased 1.2.5 candidate; its dated provenance record below remains historical. Their inspected upstream trees contain no standalone legal file; substituting another project's copyright grant would be incorrect. Do not call this a completed legal release audit or fabricate copyright notices to fill gaps.

Historical record: the October 18, 2026 review rechecked complete upstream Git trees at the four package revisions then locked, including htmlescape. All four still lacked standalone texts. Their original publisher manifests match the downloaded crate archives byte-for-byte; exact URLs, SHA-256 values and the unresolved disposition are retained in [sources.json](third_party/licenses/sources.json) and included in generated declaration records. htmlescape 0.3.1 is now pinned to `1699b539179798e705ad8464128492a0a0092876`: all 12 distributed payload files match that revision's Git blob hashes, excluding Cargo's generated `.cargo-ok` marker. This is provenance verification, not legal approval or a replacement license grant.

Extension build tools are locked separately in [packages/vscode/package-lock.json](packages/vscode/package-lock.json). They include TypeScript, VS Code/Node API types, Microsoft's VSCE, and the MIT-licensed [esbuild](https://github.com/evanw/esbuild) 0.28.2 bundler with its platform binaries. These are development tools and are excluded from the VSIX.

The extension ships Microsoft’s MIT-licensed [jsonc-parser 3.3.1](https://github.com/microsoft/node-jsonc-parser) for targeted configuration edits that preserve JSON comments and unrelated settings. Its pinned runtime files and original `LICENSE.md` are explicitly staged under `node_modules/jsonc-parser`; parser development files are excluded.

The AIRK Explorer webview bundle `out/explorerWebview.js` includes [Preact](https://github.com/preactjs/preact) 10.29.8 (MIT, Copyright (c) 2015-present Jason Miller). The build places Preact's complete license text in that bundle's leading comment, and packaging refuses a bundle whose notice does not name the pinned version.

The explicit service bootstrap bundles Apache-2.0 [Sigstore JavaScript](https://github.com/sigstore/sigstore-js) verification packages `@sigstore/verify` 3.1.1, `@sigstore/bundle` 4.0.0, `@sigstore/core` 3.2.1 and `@sigstore/protobuf-specs` 0.5.0, plus MIT-licensed [SnappyJS](https://github.com/zhipeng-jia/snappyjs) 0.7.0 (Copyright (c) 2016 Zhipeng Jia). Their complete license texts and original source notices are retained in the sealed `out/airkctl/bootstrap/provenance.js` bundle. It includes public Sigstore certificate/key material exported with TUF verification; it downloads no runtime trust root and includes no native addon or end-user developer tool.

The universal VSIX includes AIRK's license, publisher notices for both models and their provenance. The native service contains the weights.

Review the generated inventory for missing/custom licenses and distribution obligations before publishing. Regenerate it when dependencies change. Compiler/system libraries and base-image packages are separate distribution inputs requiring an SBOM/license review at release qualification.


## Workbench intent training and evaluation inputs

The 1.7.0 Workbench classifier training protocol uses vocabulary extracted from pinned public repositories, without incorporating their implementations into AIRK code. Root license identities, hashes, exact revisions, corpus splits and attribution links are recorded in [the training record](tools/parser-train/TRAINING.md) and [the pin manifest](tools/parser-train/repositories.lock.json). Generated corpora, checkouts and indexes stay in ignored local storage; model qualification is recorded separately. The initial smoke asset used original fictional templates. The measured local review asset and its additional attribution are described below; learned requests require explicit plan confirmation.

The broader offline candidate additionally uses the [CodeSearchNet query resource](https://github.com/github/CodeSearchNet/blob/106e827405c968597da938f6b373d30183918869/resources/queries.csv), with its MIT repository notice (Copyright 2019 GitHub), and selected [CLINC150 utterances](https://github.com/clinc/oos-eval/tree/828f8093932c8fe6ca7936c3d2e52903b1c523de) under Creative Commons Attribution 3.0 Unported. Attribution: Husain, Wu, Gazit, Allamanis and Brockschmidt, *CodeSearchNet Challenge* (2019); Larson et al., *An Evaluation Dataset for Intent Classification and Out-of-Scope Prediction* (EMNLP-IJCNLP 2019). AIRK wraps CodeSearchNet topics in original explicit retrieval requests and relabels selected non-repository CLINC assistant tasks as unsupported by AIRK; these are AIRK transformations, not upstream AIRK intent labels. Exact pins, hashes and download URLs are recorded in [online.lock.json](tools/parser-train/online.lock.json), with complete upstream licenses retained alongside the ignored local inputs and their durable copies. The local 1.7.0 review build embeds this candidate for explicitly confirmed proposals; automatic learned execution remains disabled. Raw upstream data is excluded from Git and packaging. The CLINC license is [CC BY 3.0 Unported](https://creativecommons.org/licenses/by/3.0/). The CodeSearchNet MIT license notice follows.

MIT License

Copyright (c) 2019 GitHub

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

The explicit native Arbiter asset downloader uses Rustls' Mozilla root bundle through webpki-roots 1.0.9 (CDLA-Permissive-2.0). Its exact Cargo.lock identity and dependency license text are included in native dependency notices; model downloads do not invoke a browser, Python, curl or another executable.
