# Extension packaging and deployment

AIRK ships one VSIX for each of Windows x64, Linux x64, macOS Apple silicon and macOS Intel. Each one contains the standalone AIRK installer for its platform, so setup works offline after the extension is installed. An existing AIRK installation is found and reused. Refer to the current [release workflow](release-workflow.md) for native and extension artifact selection and publication.

The extension build uses the pinned Node, TypeScript and VSCE versions and the checked-in npm lockfile. It stages the compiled host, reviewed webview bundles, parser dependencies, media and legal notices. The producer seals the exact loader inventory and emits an `airk-extension-candidate/2` receipt. Release verification checks that inventory, the version and channel, the source tree and lock, and every archived file. It refuses platform metadata and native or executable content. This tested base extension is a build input and is not published.

[package-vsix.py](../../scripts/package-vsix.py) then adds a target's verified installer, `setup.json` and `guide.md` under `extension/installer/` and sets the platform. Its `airk-extension-candidate/3` receipt binds the base extension, the installer, the pair and the measured size. Every other file must equal the base extension byte for byte. [Package contract](../../installers/CONTRACT.md#three-packages-for-each-target-1100)

The dated construction record for the older platform packages is in the [1.5.0 release notes](../releases/release-1.5.0.md).

## Qualification and publication

Qualify each exact VSIX on its platform in an isolated editor profile. Exercise setup from the bundled installer, reuse of an existing installation, new installation, same-build replacement, first indexing and connection checks. Verify that the extension reports a stopped or incompatible service and that workspace collections remain isolated. Record which installed journeys ran and which remain open.

The [manual release workflow](release-workflow.md#build-manually) selects the exact signed GitHub release assembly through `signed_run_id` and copies its four VSIXs byte for byte. Final Marketplace publication requires the matching published GitHub tag/channel/commit and complete asset digests first. VSCE uses Microsoft Entra authentication after GitHub OIDC login. Publication is disabled by default. Promotion requires an explicit dispatch on protected main; publishing also requires Entra federation and Marketplace publisher Contributor membership. A separate identity-verification mode reports the Marketplace profile ID without building or publishing. Neither candidate construction nor ordinary PR builds receive publishing credentials.

Signing, notarization and publication prerequisites are listed separately in [CI configuration](ci-and-builds.md#optional-distribution-credentials). Ordinary native/VSIX builds need none of those credentials. Ordinary CI does not publish; only the explicitly dispatched extension-release publishing job can publish to Marketplace. GitHub Release and container-registry publication remain separate actions.
