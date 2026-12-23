# Third-party dependencies and design inspiration

AIRK includes no vendored source from Munarium, VCP or `temp/`. The [inspiration record](docs/inspiration.md) describes the design inputs.

Rusqlite and libsqlite3-sys use upstream commit [`2a71e35d94b2a02f7dd4a0c4cfd59c339370e747`](https://github.com/rusqlite/rusqlite/commit/2a71e35d94b2a02f7dd4a0c4cfd59c339370e747), whose package versions are 0.40.1 and 0.38.1, with SQLite 3.53.3. The registry 0.40.2/0.38.2 pair bundles SQLite 3.53.2 and lacks the [extended-local-path Windows WAL locking fix](https://github.com/sqlite/sqlite/commit/2429af2e0ce2e4c643786f8d2533f79d974e3270). This exact source pin retains upstream MIT license texts and SQLite's public-domain notice; no upstream source is copied into AIRK. Replace the pin only with a bundle containing that fix and rerun the canonical long-path concurrency regression.

**Registry review, 2026-10-21 ([issue #32](https://github.com/iokaio/airk/issues/32)):** crates.io still lists 0.40.2 and 0.38.2 as the latest stable releases. The published `libsqlite3-sys` archive's SHA-256 is `f1d20bef17f513b9b3004532233187769cd072d790971f4e4da0e346eb6401e8`; its bundled source identifies SQLite 3.53.2. A registry-only replacement containing the required fix is therefore unavailable at this review date. The Git source remains pinned in both the manifest and lockfile pending a suitable published release; this finding is not recorded as fixed in 1.2.5.

The 1.9.0 advisory repair updates the locked Serde, URL and MCP SDK dependencies. The SDK now uses Jiff 1.1.1 for timestamp formatting. Its archives provide MIT terms, and the SDK and its Unicode category dependency provide Apache-2.0 terms. The release inventory takes those texts from the locked archives. [Dependency source and notice review](supply-chain/reviews/dependency-audit-1.9.0-2026-12-09.md)

[scripts/license-notices.py](scripts/license-notices.py) produces a locked dependency inventory with package/version/license/source and copies dependency license/notice files into a release bundle. The Docker build includes that bundle alongside AIRK's LICENSE and NOTICE. Native release packages must do the same. This Markdown page is an overview, not a substitute for third-party license text.

Repository-format extraction adds pinned Tree-sitter HCL 1.1.0 (Apache-2.0), Dockerfile-Updated 0.2.0, Proto 0.4.0, GraphQL 0.1.0, CMake 0.7.1 and Make 1.1.1 (MIT). These share the existing Tree-sitter 0.25.10 runtime. Dockerfile and Make omit license texts from their registry archives; their exact upstream revision texts and SHA-256 digests are pinned in `third_party/licenses/sources.json` and included in generated notices.

Composite extraction adds Cortexkit-Tree-Sitter-SCSS 1.0.1 and Tree-Sitter-Razor 0.1.0 (MIT), using the same Tree-sitter runtime. SCSS's omitted license text is pinned to its upstream revision under `third_party/licenses`; Razor includes its license in the crate archive. Neither dependency supplies a framework compiler or runtime.

The bundle also includes `bom.cdx.json`, a CycloneDX 1.6 SBOM of Cargo's resolved graph, including workspace, development, build and conditional-platform packages. It records package URLs, declared license expressions and dependency edges. It is not an inventory derived from a linked executable, an attestation, a vulnerability scan or a complete container/base-OS inventory.

Some registry packages omit standalone license texts. Pinned upstream texts and their exact URLs/digests are recorded under [third_party/licenses](third_party/licenses). The refresh script retrieves only legal records, not implementation source. The r-efi records include its pinned AUTHORS files, which contain MIT permission and copyright notices. The rsqlite-vfs text comes from its VCS-pinned parent workspace.

Where upstream supplies no separate text, the bundle preserves the publisher's package license/author declaration. Each such package also needs a dated maintainer release disposition for its exact version and pinned revision. Sealed runtime payloads run `license-notices.py --release`, which fails for any package without a matching disposition, so a changed dependency is reviewed again rather than inheriting an older approval.

Extension build tools are locked separately in [packages/vscode/package-lock.json](packages/vscode/package-lock.json). They include TypeScript, VS Code/Node API types, Microsoft's VSCE, and the MIT-licensed [esbuild](https://github.com/evanw/esbuild) 0.28.2 bundler with its platform binaries. These are development tools and are excluded from the VSIX.

The pages of the extension in `out/views/assets.js` include [Preact](https://github.com/preactjs/preact) 10.29.8 (MIT, Copyright (c) 2015-present Jason Miller). The build places Preact's complete license text at the start of each page's script, and packaging refuses a page whose notice does not name the pinned version. The extension has no other third-party code and no npm dependency at run time.

AIRK contains no AI model, inference engine, vector index, PDF reader or text recognition, and downloads none.

Review the generated inventory for missing/custom licenses and distribution obligations before publishing. Regenerate it when dependencies change. Compiler/system libraries and base-image packages are separate distribution inputs requiring an SBOM/license review at release qualification.
