# Alternative AIRK deployment plan

## Goal and recommendation

Add verified, per-user alternatives to the signed Windows EXE, macOS DMG and Linux installer. They must not replace those installers. The recommended product paths are:

1. a portable end-user archive for Windows x64, Linux x64 and macOS arm64 and Intel;
2. optional package-manager manifests and version-pinned bootstrap commands that unpack an archive and call the same native setup owner; and
3. the existing signed installers as the default recommended route where policy permits them.

The portable builder wraps the verified native pair and matching universal
VSIX. Every archive includes `README.txt`, `manual.html`,
`payload-inventory.json` and `portable-manifest.json`. Native I4 admits setup
and performs the installation transaction.

This plan builds on the [Workbench clean break](../../campaigns/workbench-v2/install-clean-break.md), the [I4 setup contract](../../../crates/airk-service/src/setup_role/CONTRACT.md), the [installer wrapper contract](../../../installers/CONTRACT.md), `installers/windows/airk-service.iss`, `installers/linux/install.sh.in` and `installers/macos/Install AIRK.command.in`. The current package owners are `scripts/package-standalone-windows.py`, `package-standalone-linux.py`, `package-standalone-macos.py`, `package-native.py`, `package-extension.py` and `package-portable.py`; `.github/workflows/github-release.yml` assembles and attests final release bytes.

## Non-negotiable boundaries

- No administrator, MSI, installer EXE, PKG or system service is required.
- The service and client remain the only native executables: `airksvc` and `airk`. Shell, PowerShell and command launchers do not become native binaries.
- The existing I4 ownership, transaction, receipt, drain, recovery and clean-break rules remain authoritative. An archive never writes files directly over a running installation.
- The VSIX remains UI-only and contains no native runtime, as enforced by `scripts/package-extension.py`.
- No vendor runtime libraries are distributed; this is decision 35 in [Workbench decisions](../../campaigns/workbench-v2/decisions.md).
- Decision 74, as amended by [decision 86](../../campaigns/workbench-v2/decisions.md), includes the publisher INT8 gte graph, tokenizer, config, license
  and attribution in every portable runtime and service installer. The build
  verifies the pinned catalog before staging. AIRK can score offline as soon
  as the service is installed. Platform and scoring qualification remain
  separate checks.
- The portable route must never unblock files, relax AppLocker/WDAC, disable Gatekeeper, clear quarantine, weaken script policy or otherwise bypass a host control. It can detect a refusal, explain it, and direct the user to an organization-approved trust path or the signed installer.

## 1. Portable archive per OS

### Format and names

Use the existing Rust target names in filenames. They remove ambiguity and match `package-native.py` and the release catalog.

| Platform | Archive | Reason and trade-off |
|---|---|---|
| Windows x64 | `airk-<version>-x86_64-pc-windows-msvc-portable.zip` | Native Explorer and PowerShell support, good for portable files, and no third-party extraction dependency. A downloaded ZIP and its extracted files can carry Mark-of-the-Web; that is reported, not removed. |
| Linux x64 | `airk-<version>-x86_64-unknown-linux-gnu-portable.tar.gz` | Native permission preservation, one ubiquitous command, and the format already used by the Linux installer. `tar.xz` is smaller but has less universal decoder/tooling availability. |
| macOS arm64 | `airk-<version>-aarch64-apple-darwin-portable.zip` | Archive Utility supports it, the signed `AIRK.app` bundle is retained, and ZIP works with current release and Homebrew tooling. |
| macOS Intel | `airk-<version>-x86_64-apple-darwin-portable.zip` | Same trust and tooling model as arm64. Ship separate verified architectures first; add a universal artifact only if lipo, signing, notarization and qualification prove a benefit. |

A ZIP cannot confer Gatekeeper trust. macOS trust must come from the unchanged Developer ID-signed and notarized app contents, with a checked stapled ticket. Quarantine remains an OS policy. Linux unsigned status remains explicit: its trust basis is the release checksum, signed provenance/attestation, and the native manifest, not an OS code signature.

### Layout

The extracted archive root is the I4 program root. The portable packager preserves each canonical native candidate file's bytes. On Windows and Linux it puts the gte model files beside `runtime/`, and macOS retains them inside the app bundle.

```text
airk-<version>-<target>-portable/
  README.txt
  manual.html
  LICENSE
  NOTICE
  THIRD_PARTY_NOTICES.md
  runtime/
    airk[.exe]                  # Windows/Linux native layout
    airksvc[.exe]
    AIRK.app/...                # macOS signed bundle instead
    airk-install.json
    airk-runtime.json
    airk-build.json
    notices/...                 # complete unchanged native legal roster
    ...                         # remaining canonical runtime files
  models/workbench-scoring/...  # Windows and Linux built-in model files
  extension/
    airk-<version>.vsix
  payload-inventory.json        # native I4 inventory
  portable-manifest.json        # binds the archive files consumed by I4
  rk.cmd | rk                   # package-local forwarding launcher
```

The Windows `rk.cmd` or Unix `rk` invokes the canonical client by a relative
path and forwards its arguments and exit status. Later bootstrap scripts
will verify inputs and then call the same native setup command.

Include:

- the matching `airk` and `airksvc` pair, all AIRK-owned static/runtime files and Admin assets required by the verified native manifest;
- the universal VSIX and its release identity;
- AIRK, dependency, model-attribution and other required license notices;
- concise text and HTML instructions; and
- exact per-file payload and outer portable manifests.

Exclude:

- the Inno EXE, DMG installer, PKG, MSI or their uninstall engines;
- VS Code;
- vendor runtime libraries, per decision 35;
- tokens, indexes, state, caches, recovery requests, user source and unrelated private data;
- debug symbols, build tools, source, test fixtures and alternate or stale native images.

The existing C7/native ZIP remains a developer release artifact. The new portable bundle is the supported user bundle. Keep their manifests and roles distinct, but verify the canonical C7 file bytes under their mapped archive paths.

## 2. Setup without an installer

### Manual path

The supported manual route is:

```powershell
# Windows, from the expanded bundle
.\rk.cmd service setup --portable --program "C:\absolute\path\to\extracted-airk"
.\rk.cmd service start
.\rk.cmd service status
code --install-extension ".\extension\airk-<version>.vsix"
```

```sh
# macOS or Linux, from the expanded bundle
./rk service setup --portable --program "$PWD"
./rk service start
./rk service status
code --install-extension "$PWD/extension/airk-<version>.vsix"
```

`service setup --portable` is the preferred entry. A wrapper script may copy the complete archive to its final user-owned version folder, verify it, then run that same command. Do not add a separate shell implementation of I4 or a private `airksvc` role to end-user scripts.

The manual archive setup defaults to no elevation, no PATH edit, no login startup, no certificate/trust change and no automatic service start. This matches the current [portable boundary](../../architecture/airk-architecture.md#7-installation-updates-and-offline-operation). A person can invoke `rk` in place and run AIRK on demand. Package-manager and bootstrap routes may opt into PATH/shim integration after native setup succeeds.

### PATH

- **Manual archive:** do not edit shell profiles or the Windows registry. Show the package-local `rk` command and the full canonical `airk` path.
- **Windows one-line/Scoop:** create an exact, owned link or package-manager shim to the canonical client. If an AIRK-owned native setup is adding a user PATH entry, reuse the completed `user-path-owner.txt` receipt rules from the Inno route: preserve the registry value type, unrelated entries and later edits; remove only a proved AIRK entry.
- **macOS/Linux one-line:** add a link in an existing approved user bin directory such as `~/.local/bin` and keep the existing `airk-airkctl-link/1`-style owner receipt. Do not create or edit a shell profile automatically. Print the current shell export and direct `PATH` instructions.
- **Homebrew:** Homebrew owns its Cellar/formula links. AIRK setup must not claim or remove those links as native installer-owned PATH state.

### Service startup

The default remains run-on-demand:

```text
airk service start|stop|status|restart
```

Where policy permits and the user explicitly requests login startup, reuse the native service manager:

- Windows: per-user Task Scheduler action;
- Linux: systemd user unit;
- macOS: the existing SMAppService/user login design, with the required System Settings approval.

Headless macOS setup must not imply or register consent. If a policy blocks user startup registration, setup remains complete and the service runs on demand. Never install or request a system service, launch daemon or administrator task.

### VS Code extension

The universal VSIX is a client, not an installer dependency. Run `code --install-extension <bundle>/extension/airk-<version>.vsix` if `code` is available and the user wants the extension. Report a clear, nonfatal result when VS Code or its CLI is absent. The service and `airk` CLI still work. The package and extension versions must match the release.

### State

Use the same per-user locations as I4; portable `--data`, `--state`, `--cache` and `--logs` remain the explicit override mechanism.

| Platform | Default roots |
|---|---|
| Windows | program below `%LOCALAPPDATA%\AIRK Service`; index, state, cache and logs below the reviewed AIRK per-user roots |
| Linux | XDG data/state/cache roots: `~/.local/share/airk`, `~/.local/state/airk`, `~/.cache/airk` unless XDG variables are set |
| macOS | `~/Library/Application Support/AIRK`, `~/Library/Caches/AIRK` and `~/Library/Logs/AIRK` |

The install pointer, install record, setup receipts and root ownership are kept separate from the extracted archive. Removing only the archive must not be represented as uninstalling AIRK. Original indexed source folders stay read-only.

### Update, uninstall and recovery

- Do not copy a new archive over a live `airk` or `airksvc` image.
- Stop/drain the owned predecessor, finish or inspect its recovery, and route the replacement through I4's plan/prepare/place/complete transaction.
- Through the clean-break boundary (currently 1.9.0 inclusive), reinstall and update start with a different install ID and an empty catalog after the owned predecessor settles. Do not replay old indexes, jobs, grants, watching or Workbench records.
- Use `airk service uninstall --yes` to remove a portable installation and retain its local data. Add `--purge-indexes` to also delete its owned local data with explicit consent. Both preserve the source files. For a portable installation with login startup enabled, remove the registration with `airk service login uninstall` while the on-demand service is running. Reinstallation requires empty data, cache and log roots and a state root with no contents beyond eligible setup receipts. To keep the earlier data and use a new installation, choose fresh roots.
- On interruption, preserve and resume the original operation request and exact payload: `airk service setup --resume <absolute operation-request.json> --portable`. Do not manufacture a new operation from a PID, receipt status alone or edited JSON.
- Package managers uninstall only the bytes they own. The flow must run native uninstall first, then remove the archive/Cellar/package files; purge remains a separate explicit user choice.
- Extension removal is separate from service removal. Do not clear the VS Code profile or all extension storage as a reset mechanism.

## Restrictions and supported responses

| Restriction | Portable behavior | Supported workaround |
|---|---|---|
| Windows AppLocker or WDAC | Blocks execution and is never bypassed. Report the exact blocked file and signature identity. | Have the administrator approve the AIRK publisher/path/hash through policy, distribute the approved signed installer, or use an organization-managed package route. |
| PowerShell execution policy | A script may be refused even when the signed binaries are valid. Do not add `-ExecutionPolicy Bypass`. | Use an Authenticode-signed bootstrap under an approved `RemoteSigned`/`AllSigned` policy, run the reviewed commands manually, or use the signed installer/package-manager route approved by policy. |
| SmartScreen, Mark-of-the-Web or reputation | The ZIP and extracted binaries may be warned about or blocked. AIRK does not silently remove the Zone.Identifier stream. | Verify checksum/signature/attestation, then follow the organization's documented approval process. If personal policy permits, use the normal Windows Properties approval flow; otherwise request the signed installer. |
| macOS quarantine and Gatekeeper | Download quarantine and Gatekeeper checks remain intact. A signature or notarization problem is a failure. | Verify the exact app signature and `spctl` assessment, re-download if changed, or use the signed/notarized DMG/MDM route. Do not recommend deleting `com.apple.quarantine` or running `xattr -d`. |
| Linux `noexec` home or XDG location | Setup refuses or a binary cannot run. It does not copy into an executable mount without consent. | Select an approved user-writable executable mount, ask the administrator for an approved package, or use the traditional installer managed by the organization. |
| Missing `code`, PowerShell, POSIX shell tools or Homebrew | Native portable setup and service lifecycle remain available; only the optional helper step is missing. | Use full binary paths, manually install the VSIX in VS Code, or choose the signed installer. |

The bootstrap preflights the target OS/architecture before native execution, but it is not an escape hatch around OS execution policy.

## 3. One-line and package-manager installs

All examples use an exact release tag. `latest`, mutable branch files and third-party mirrors are not acceptable in automation. Replace `<tag>` with a reviewed release version.

### Windows

| Route | Proposed command and behavior |
|---|---|
| Winget | `winget install --id Ioka.AIRK.Portable --exact --source winget` downloads the portable ZIP, verifies its manifest hash, extracts to WinGet's user package root and exposes the approved portable command. Use a distinct `Portable` package ID so it cannot silently replace the signed-installer package. WinGet's standard `zip`/nested `portable` support stages files and shims; a generated bootstrap/script is still responsible for calling native portable setup when a working service is requested. The signed installer remains the default `Ioka.AIRK` package. |
| Scoop | `scoop install airk-portable` uses a generated bucket manifest with release URL and SHA-256, creates its normal AIRK shim, then runs a reviewed post-install bootstrap that calls native portable setup. Scoop owns and removes the shim; AIRK owns service state and its uninstall receipt. |
| PowerShell convenience | A release-asset script can be invoked as `irm https://github.com/iokaio/airk/releases/download/<tag>/install-airk.ps1 | iex`. It downloads the exact OS archive from that release, checks its SHA-256, verifies embedded identities and signatures, installs the VSIX when requested, and runs native portable setup. This is convenience, not the highest-trust path. |
| PowerShell safer two-step | `iwr .../install-airk.ps1 -OutFile install-airk.ps1`; verify the published SHA-256 and `Get-AuthenticodeSignature`; then run `& .\install-airk.ps1`. Verify the downloaded archive/manifest before executing AIRK. |

For WinGet and Scoop, the package-manager manifest is generated from final release URLs and digests. A package-manager update stops the service through native lifecycle, applies its own file ownership, and requests native replacement; it never deletes state merely because the package directory changed.

### Linux and macOS

| Route | Proposed command and behavior |
|---|---|
| Shell convenience | `curl -fsSL https://github.com/iokaio/airk/releases/download/<tag>/install-airk.sh | sh` selects the OS/architecture, downloads that release's archive, verifies checksum/manifest/signature/attestation data as available, extracts to a user-owned version root, and calls native portable setup. |
| Shell safer two-step | `curl -fLO .../install-airk.sh`; separately download `SHA256SUMS`; verify the script (`shasum -a 256 -c` or `sha256sum -c`), review it, then run `sh ./install-airk.sh`. The script repeats verification for the archive and refuses unexpected files. |
| Homebrew | `brew install iokaio/tap/airk` (formula on macOS and Linux). The formula downloads the release archive, verifies SHA-256, installs the native bytes in Homebrew-owned prefixes, and provides optional `brew services start airk` after native portable registration. It must not run a system service or imply that formula files are AIRK-owned. A macOS cask is optional if UI/DMG expectations justify it. |

One-line pipeline execution has an inherent source-before-verification risk: the interpreter receives the script before an independent consumer can review it. It is convenience only. Documentation places the download-review-run form first for higher assurance.

### What the commands change

Every automated route must print and record:

- the exact tag, archive, checksum, native target and public manifest;
- destination and existing installation found;
- whether it only staged files or completed native setup;
- whether PATH/shims, login startup, immediate start and VSIX installation changed;
- the state/data/cache/log roots; and
- the native setup and recovery receipt paths.

Every route carries the same offline Workbench model in the verified runtime.
Windows and Linux keep it under `models/workbench-scoring/`. macOS keeps it
inside `AIRK.app/Contents/Resources/` so app signing covers the resources.

## 4. Integrity and trust

### Build and package trust

Preserve the current signing order and add the portable bytes as a final subject:

1. Build and smoke-test one matched `airk`/`airksvc` pair for the exact tree, target, version, lockfile and native dependency closure.
2. Sign Windows binaries with the existing Ioka/Azure Authenticode identity. Sign and notarize the macOS binaries/app with the existing Developer ID and hardened-runtime policy. Linux remains explicitly unsigned at the platform level.
3. Build the universal VSIX separately and keep native code out of it.
4. Revalidate the signed native candidate and build the portable staging tree.
5. Write the native inventory, portable manifest and release SHA-256 files.
6. Create the OS-specific archive without changing executable bytes or modes.
7. Verify the final archive, including extraction, manifest, modes, signatures and self-test. Generate package-manager manifests and bootstrap assets from final bytes only.
8. Attest final archives, manifests and bootstrap scripts with GitHub artifact attestations, then publish the exact attested set in one release transaction.

Do not claim that a portable archive is signed merely because a signed binary is inside it. Claim separately that Windows/Mac files carry code signatures, that the release assembly carries GitHub attestation/provenance, and that every member is bound to `SHA256SUMS` and the portable manifest.

### Manual verification

The README shows these checks:

```powershell
Get-FileHash .\airk-<version>-x86_64-pc-windows-msvc-portable.zip -Algorithm SHA256
Get-AuthenticodeSignature .\expanded\runtime\airk.exe
Get-AuthenticodeSignature .\expanded\runtime\airksvc.exe
gh attestation verify .\airk-<version>-x86_64-pc-windows-msvc-portable.zip --repo iokaio/airk
```

```sh
sha256sum -c SHA256SUMS             # Linux
shasum -a 256 -c SHA256SUMS         # macOS
codesign --verify --strict --verbose=2 <expanded>/runtime/AIRK.app
spctl --assess --type execute <expanded>/runtime/AIRK.app
gh attestation verify airk-<version>-<target>-portable.<ext> --repo iokaio/airk
```

Then verify the embedded portable manifest and native inventory with a future `airk package verify` read-only mode before setup. The native command compares file count, names, sizes, hashes, executable modes, payload signing identity and version; it must not start the service or execute unverified archive content.

### Automatic verification

The bootstrap scripts:

- select exactly one architecture and refuse an unknown OS/arch;
- download only the pinned GitHub Release asset;
- verify `SHA256SUMS`, archive bounds, regular-file roster, symlink/special-file absence, embedded manifest and native candidate binding;
- verify Authenticode or macOS code-signature/notarization evidence on the host;
- on Linux, explicitly state that checksum/attestation is the trust basis;
- verify an attestation when `gh` is available and the user selected the attestation-required mode; and
- run no AIRK executable until all pre-execution checks pass.

A checksum and script hosted in the same mutable page are not independent. Pin a release tag, retain immutable final GitHub Release assets, prefer signed/tagged provenance and package-manager checks, and document that `curl | sh` and `irm ... | iex` trade away independent pre-review. Do not add a second download host or a mutable `raw.githubusercontent.com` command for production.

## 5. Relationship to the signed installers

The two routes share:

- the exact tested and signed native pair;
- `payload-inventory.json` and the C7/native candidate identity;
- I4 `airk service setup --portable` and the install/replace/uninstall contracts;
- install records, pointers, recovery receipts, locations, ownership and clean-break policy;
- the universal VSIX, notices and build/attestation source; and
- service start/stop/status, extension discovery and the same CLI behavior.

They differ in outer packaging and integration:

| Signed installer | Alternative route |
|---|---|
| EXE, DMG or tar installer owns placement and invokes I4 | User/package manager expands bytes; native portable setup invokes I4 |
| Adds supported PATH/link and startup integration by default where offered | Manual route changes none by default; bootstrap or manager integration is explicit and separately receipted |
| Outer installer has Authenticode, notarized DMG, or the Linux checksum contract | Outer archive is checksum/attestation bound; platform trust still comes from signed members where supported |
| VS Code is separate | End-user archive includes the matching VSIX for optional install, but does not force extension installation |
| Recommended managed installation | Recommended for restricted environments that prohibit installer programs, and for run-on-demand use |

### Conflict prevention

Before setup, detect and classify the fixed install pointer, native install record, package-manager owner, owned PATH/shims and login registrations. The native owner must refuse:

- an archive executable replacing a signed-installer-owned or package-manager-owned program root;
- a portable program path colliding with a live installation, foreign command or unrelated directory;
- a signed installer overlaying a portable route while portable I4 state is live;
- a package manager removing or adopting state it does not own; and
- any update that does not use the exact native request/payload and recovery flow.

Replacement is explicit: complete the current route's owned uninstall, resolve all leftovers, retain or purge data by consent, clear only proved integration, then install the new route. A route change is not a file-overlay update. If one route cannot prove ownership, preserve everything and show the supported manual cleanup/review result rather than guessing.

## 6. Release workflow changes

Add one owner to the existing workflow rather than another parallel release:

1. Extend `scripts/package-portable.py` to select the OS archive format, preserve exact modes, and include the universal VSIX and bootstrap inputs while keeping the canonical `runtime/` bytes unchanged.
2. Extend `scripts/standalone-installer-contract.py` and the release publication contract with exact archive/manifest names, the allowed format per target and catalog membership.
3. Update `scripts/github-release.py` to assemble and re-verify final portable archives, manifests and exact release `SHA256SUMS`. Update `verify-published-release.py`, release-tag verification and download generation to read from one catalog.
4. In `.github/workflows/github-release.yml`, package portables after each final signed native candidate and the one universal VSIX are admitted. Extend the existing `actions/attest` steps to all portable archives, manifests and reviewed bootstrap scripts. Current Linux installer/VSIX attestation scope is not sufficient.
5. Add generated, uncommitted release-stage outputs for WinGet YAML (`zip` plus nested portable paths and a separate signed-installer package identity), Scoop JSON, a Homebrew formula, and bootstrap URLs/hashes. Actual third-party submissions remain separately authorized publication work.
6. Add artifact-matrix, extraction, mode, roster, signature/notarization, bootstrap, manifest and upgrade/uninstall tests. A package or script unit test does not qualify installed behavior.

Qualification requires each target's real extraction and native journey: setup, start/status, explicit stop, same-request interrupted recovery, clean replacement, uninstall-retain and uninstall-purge consent. It also requires VSIX installation and discovery, a no-VS-Code control, PATH/shim collisions, startup opt-in, OS restriction refusals and offline use after model-dependent features report absence.

Windows tests a downloaded-MOTW fixture without clearing it. macOS tests quarantine, codesign, notarization and Gatekeeper without bypass. Linux tests the `noexec` refusal and a permitted executable mount. Package-manager qualification starts with fresh user roots, then an upgrade and owner change.

## 7. Phased plan and effort

Estimates are engineering days and depend on review/host availability; installed qualification is a separate gate.

| Phase | Work | Estimate |
|---|---|---:|
| 0. Contract decisions | Confirm formats, package names, route ownership and decision 72 status; define the end-user bundle and bootstrap contract. | 1-2 days |
| 1. Portable bundle | Extend `package-portable.py` formats, VSIX inclusion, per-file manifest, legal closure and extraction verifier; add focused Python tests. | 3-5 days |
| 2. Native verification/setup UX | Add read-only `airk package verify`, route classification, conflict errors, receipt reporting and needed portable setup/resume UX. | 4-7 days |
| 3. Bootstrap and managers | Implement reviewed PowerShell/POSIX bootstraps, WinGet/Scoop/Homebrew generators and two-step verification guidance. | 4-6 days |
| 4. Release integration | Update release catalog, workflow, attestations, publication verifier, download pages and release notes. | 3-5 days |
| 5. Host qualification | Real extraction/install/service/extension/replacement/removal tests on Windows, Linux, macOS arm64 and Intel; manager and restricted-policy cases. | 6-10 days |

Suggested first milestone: one Windows x64 archive, one Linux x64 archive and both macOS architectures from the same code path, all release-assembled and verified. Package-manager publication can follow without blocking portable GitHub Release qualification.

## Open questions and recommendations

1. **Should Linux use `tar.gz` or `tar.xz`?** Recommend `tar.gz` for ubiquitous tooling and because the existing Linux installer already proves that format.
2. **Should package-manager downloads include the VSIX?** Recommend yes in the portable user bundle; installation remains optional because the extension is separately versioned and only `code` can install it.
3. **Should macOS publish two archives or one universal binary?** Recommend two architecture-specific archives first. A universal build is a later optimization after signing, notarization, size and qualification evidence.
4. **Should WinGet's standard portable package automatically run I4 setup?** No. WinGet's portable/ZIP model can stage and shim files, but native service setup needs explicit lifecycle and consent. Use a separate documented bootstrap or generated package-manager post step; keep the manifest honest about what it changed.
5. **Should Scoop use a normal bucket or a separate AIRK bucket?** Recommend a small official AIRK bucket until the community bucket accepts it, with generated manifests pointing only to immutable GitHub Release assets.
6. **Formula or cask on Homebrew?** Recommend a formula for the two native images on both macOS and Linux. Add a cask only if users need app-bundle semantics that a formula cannot represent.
7. **Should startup registration be on by default for one-line routes?** Recommend no. Run-on-demand is the portable baseline; offer explicit `--login-startup` with platform consent and receipt behavior.
8. **Where should bootstrap routes place versions?** Recommend package-manager-owned locations for managers and otherwise a user-owned versioned AIRK root. Keep state outside the version folder so package replacement cannot look like state deletion.
9. **Should the PowerShell script itself be Authenticode signed?** Recommend yes if release signing supports it. Shell scripts still use exact digest, immutable tag and attestation; do not imply a native code signature.
10. **What is decision 72?** This base has rows through decision 71 only. Confirm the intended later rule before implementation; otherwise this plan relies only on current 35/36/47/48/71 inputs and existing contracts.

## Risks

- **Trust regression:** a permissive pipe-to-shell story could obscure the signed installer chain. Mitigate with version pins, hashes, signatures, attestations, honest documentation and the safer two-step command first.
- **Mixed ownership:** package managers and I4 can both believe they own a file or shim. Mitigate with distinct roots, owner records and refusal rather than adoption.
- **Clean-break surprise:** replacement can discard an old catalog while a user expects an ordinary package update. Show the native plan and require reset acknowledgement; never silently replay or purge.
- **Platform policy:** portable files do not work around AppLocker, WDAC, Gatekeeper, execution policy or `noexec`. Qualification and documentation must treat these as explicit, supported refusals.
- **Archive drift:** adding a VSIX or bootstrap after native verification can invalidate provenance. Build manifests after all members are final and attest the exact final archive.
- **Scoring payload.** The built-in INT8 catalog is the five pinned files in `scripts/workbench-scoring/gte-catalog.json`. Keep vendor libraries out of the service payload ([decision 86](../../campaigns/workbench-v2/decisions.md)).
- **False qualification:** packaging tests do not prove a service works after extraction. Keep host-installed journeys separate and required for each claim.
