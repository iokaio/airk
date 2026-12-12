# Extension packaging and deployment

AIRK ships one universal VSIX with no native binaries. Install the AIRK Service and its CLI separately, then install the extension. Refer to the current [release workflow](release-workflow.md) for native and extension artifact selection and publication.

The extension build uses the pinned Node, TypeScript and VSCE versions and the checked-in npm lockfile. It stages the compiled host, reviewed webview bundles, parser dependencies, media and legal notices. The producer seals the exact loader inventory and emits an `airk-extension-candidate/2` receipt. Release verification checks that inventory, the version and channel, the source tree and lock, and every archived file. It refuses platform metadata and native or executable content.

The dated construction record for the older platform packages is in the [1.5.0 release notes](../releases/release-1.5.0.md).

## Qualification and publication

Qualify the exact VSIX in an isolated editor profile alongside its matching AIRK Service and CLI. Exercise new installation, same-build replacement, first indexing and connection checks. Verify that the extension reports a stopped or incompatible service and that workspace collections remain isolated. Record which installed journeys ran and which remain open.

The [manual release workflow](release-workflow.md#build-manually) selects the exact signed GitHub release assembly through `signed_run_id` and copies its universal VSIX byte for byte. Final Marketplace publication requires the matching published GitHub tag/channel/commit and complete asset digests first. VSCE uses Microsoft Entra authentication after GitHub OIDC login. Publication is disabled by default. Promotion requires an explicit dispatch on protected main; publishing also requires Entra federation and Marketplace publisher Contributor membership. A separate identity-verification mode reports the Marketplace profile ID without building or publishing. Neither candidate construction nor ordinary PR builds receive publishing credentials.

Signing, notarization and publication prerequisites are listed separately in [CI configuration](ci-and-builds.md#optional-distribution-credentials). Ordinary native/VSIX builds need none of those credentials. Ordinary CI does not publish; only the explicitly dispatched extension-release publishing job can publish to Marketplace. GitHub Release and container-registry publication remain separate actions.
