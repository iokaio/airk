<!-- SPDX-License-Identifier: Apache-2.0 -->

# AIRK 1.9.0 dependency audit repair

## Findings and changes

PR #84's audit ran against `e95d6a165` with RustSec commit
`94bf588e60c2b4779286058de56a44d65725d6ec` (1,630 advisories). The local
fresh scan reproduced nine Cargo Deny errors and ten undisposed findings
across Cargo and npm. [Workflow run 48450699369](https://github.com/iokaio/airk/actions/runs/48450699369)

| Finding | Dependency path in the failing lock | Disposition |
| --- | --- | --- |
| [RUSTSEC-2026-0650](https://rustsec.org/advisories/RUSTSEC-2026-0650.html) | Direct workspace `serde_json` 1.0.151, including `airk-mcp` and `airk-core`. | Updated to 1.0.157, which restores the parser depth limit. |
| [RUSTSEC-2026-0649](https://rustsec.org/advisories/RUSTSEC-2026-0649.html) | Same `serde_json` path, with the workspace's `raw_value` feature enabled. | Updated to 1.0.157, which validates JSON when constructing a raw value from a map. |
| [RUSTSEC-2026-0659](https://rustsec.org/advisories/RUSTSEC-2026-0659.html) | Same `serde_json` path. | Updated to 1.0.157, which includes the 1.0.156 fix for Boolean map-key error handling. |
| [RUSTSEC-2026-0592](https://rustsec.org/advisories/RUSTSEC-2026-0592.html) | `airk-ingest` and `airk-kernel` → `url` 2.5.8. | Updated to 2.5.9, which bounds blob-origin recursion. The update requires `form_urlencoded` 1.2.3. |
| [RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543.html) | `airk-mcp` → `rmcp` 3.9.0 → `chrono` 0.4.45, also via `schemars`' `chrono04` feature. | Removed from the lock by updating `rmcp` and `rmcp-macros` to 3.12.1. The SDK now uses `jiff` for clock and timestamp formatting with its default features disabled. [Upstream change](https://github.com/modelcontextprotocol/rust-sdk/pull/1474) |
| Yanked `pin-project-lite` 0.2.17 | For example `airk-mcp` → `tokio` 1.53.3 → `pin-project-lite`. Also reached from `hyper`, `futures-util`, and `tracing`. | Updated to non-yanked 0.2.19. |
| Yanked `serde`, `serde_core`, `serde_derive` 1.0.229 | Workspace `serde` → `serde_core` and `serde_derive`. `serde_json` and other dependencies also use `serde_core`. | Updated all three to non-yanked 1.0.230. |
| [RUSTSEC-2024-0436](https://rustsec.org/advisories/RUSTSEC-2024-0436.html) | `airk-kernel` and `airk-retrieval` → `tokenizers` 0.23.2 → `paste` 1.0.15. | Existing maintainer exception through 2027-01-31. The proc-macro runs at build time. The stable Tokenizers release still depends on it. |
| [RUSTSEC-2026-0192](https://rustsec.org/advisories/RUSTSEC-2026-0192.html) | `airk-ingest` → `pdf-extract` 0.12.1 → `lopdf` 0.42.0 → `ttf-parser` 0.25.1. | Existing maintainer exception through 2027-01-31. Font parsing runs in the bounded PDF worker. The newest `pdf-extract` release still resolves this dependency. |
| [GHSA-c859-jr93-m5j4](https://github.com/advisories/GHSA-c859-jr93-m5j4), [GHSA-g3hv-75wg-m249](https://github.com/advisories/GHSA-g3hv-75wg-m249) | VS Code packaging and publishing → `@vscode/vsce` 4.0.1-3 → `minimatch` 10.2.6. | Pinned `@vscode/vsce` 4.1.2-0, the first prerelease that accepts `minimatch` 11. The lock resolves 11.0.12, covering both findings. Removed the stale October exception. |

The first Windows landing run found that the new SDK returns HTTP 400
with a JSON-RPC error for malformed MCP request bodies. The owner accepted
that response for 1.9.0. The [HTTP contract](../../crates/airk-mcp/src/remote/CONTRACT.md#request-decoding)
and the authenticated HTTP tests cover the status, error code, body limit
and content-free diagnostic.

## Source and notice evidence

The 13 updated or newly resolved Rust archives match the checksums in
`Cargo.lock` and `supply-chain/source-policy.json`. Each archive includes its
license text. The license and SBOM generator uses the current resolved graph
and collects those texts directly. VSCE, its signer and minimatch are
development and release tools. The VSIX packager stages the runtime from
its existing explicit payload inventory.

`cargo vet check --locked` reported missing trusted-import coverage for
all 13 current Rust identities. The targeted source review supports limited
exact-version exemptions in `supply-chain/config.toml`. The coordinator's
independent review covers those exemptions before landing. A new version
requires its own review.

| Source group | Reviewed scope |
| --- | --- |
| `serde`, `serde_core`, `serde_derive`, `serde_json` | Checked the shared Serde version, archive build scripts and parser changes around raw JSON, recursion and Boolean keys. The build scripts generate versioned private modules under Cargo's output directory. |
| `url`, `form_urlencoded` | Checked the origin termination change, direct dependency constraint and URL/Form URL encoding license texts. Neither crate carries a build script. |
| `pin-project-lite` | Checked its macro source and build surface. The archive has no build script. The workspace gate exercises the dependent Tokio and HTTP paths. |
| `rmcp`, `rmcp-macros` | Checked the upstream feature changes, generated tool code, server and HTTP release changes and timestamp compatibility fixtures. The SDK's hook installer checks for an upstream Git checkout and `.githooks`, which are absent at its Cargo registry root. AIRK selects the existing server, macro, client, stdio and HTTP server features. |
| `jiff`, `jiff-core`, `jiff-static` | The SDK selects Jiff's `std` feature for timestamps and UTC formatting. Jiff's locked static macro crate is listed under `cfg(any())` and its static timezone feature is disabled. MIT is an offered license for all three archives. |
| `unicode-general-category` | The SDK uses the category table to validate skill names. Its build script compiles the bundled Unicode 16.0 data into a lookup table in Cargo's output directory. The archive contains Apache-2.0 terms. |
| VSCE, signer and glob packages | Inspected npm's registry provenance and lockfile changes. The VSCE prerelease updates its supported signer and glob dependencies. The lock pins tarball integrity, and installations use `--ignore-scripts`. VSCE still requires Node 22 or newer, compatible with the pinned 24.15.0. |

See the [advisory policy](../../docs/development/dependency-advisories.md)
and the [source review policy](../README.md) for the scope of these
checks.
