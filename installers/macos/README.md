# Install AIRK.app

The macOS disk image's installer window uses AppKit. It checks the image's
`Install AIRK.command` against a SHA-256 digest sealed in the app's resources.
The script runs in place with the same payload, options and native Setup as the
Terminal route. Its `airk-installer-result/1` file supplies the review and result.
The app keeps its own result directory private and leaves Setup recovery
files with their original operation.

The bundle uses `InstallerInfo.plist.in` with the package version filled in.
Its executable is `Contents/MacOS/Install AIRK`. The bundle resource
`Contents/Resources/script.sha256` contains the 64 lowercase hexadecimal
digits of the generated wrapper digest, followed by a newline. The app
presents the structured version, action, locations and full native review
before consenting. For new storage it sends the parent folders of the
reviewed allocation. In-place runs keep the recorded storage, and the app
shows any differences between the reviewed and final folders. Management
opens through the verified installation's absolute CLI path.

## Building the disk image

The release packager builds a native `Install AIRK.app` for each Mac target,
signs it with the reviewed Developer ID Application identity and hardened
runtime, and staples its accepted notarization ticket. It then puts the app,
the command and the existing service payload on the disk image. The image
gets its own signature and notarization ticket. The outer `installer.json`
lists the installer bundle files and their SHA-256 digests. The native
service's payload inventory stays separate.

The packager mounts the image read-only and checks the whole file roster,
bootstrap binding, architecture, signatures and tickets. The image itself
and both app bundles are assessed with Gatekeeper. The Mac release job runs
the mounted installer with the snapshot argument after signing credentials
are removed; the release app must exit with status 64.

For a local image check without release credentials, supply a previously
released installer image, its approved SHA-256 and a private build directory.

```sh
python3.11 -B scripts/check-macos-installer-image.py \
  --target aarch64-apple-darwin --fixture "$fixture" --sha256 "$approved_sha256" \
  --temp-parent "$out"
```

On the Neo the same check builds and mounts an Intel app with an
`x86_64-apple-darwin` fixture. The Intel app's executable check runs on Intel.
Tests use disposable images to exercise an incorrect architecture, a changed
script binding, a missing app, a missing ticket, an unsigned executable and a
compiled snapshot-only app.

## Window pictures

On a Mac, compile the picture-only entry point into a private build directory.
Set `out` to that directory and create an empty directory at `$out/pictures`.

```sh
src=installers/macos
xcrun swiftc -target arm64-apple-macosx13.3 -j 2 -D AIRK_INSTALLER_SNAPSHOTS \
  -module-cache-path "$out/swift-cache" -framework AppKit \
  "$src/InstallerBridge.swift" "$src/InstallerDecision.swift" "$src/InstallerView.swift" \
  "$src/InstallerSnapshots.swift" "$src/main.swift" -o "$out/installer-snapshots"
"$out/installer-snapshots" --render-states "$out/pictures"
```

That mode creates light and dark PNGs from the same AppKit views, using
fictitious native results. The settings scenes show a missing database,
a damaged database before and after consent, a completed reset and an
unknown action. The `already-installed` scenes show each confirmed result for
the `airk` name, with the Terminal section closed and open. It renders outside the visible desktop and has no
actions attached to its controls. The ordinary application build omits
`AIRK_INSTALLER_SNAPSHOTS`.

## Installer app checks

From the repository root, run `python3 -B scripts/check-macos-installer-app.py --target aarch64-apple-darwin --temp-parent "$out"`.
On an Intel Mac use target `x86_64-apple-darwin`. The Contracts job in
`.github/workflows/ci.yml` runs this on both Mac runners. The program uses
fixed results to test decisions about consent, changed reviews, and completion.
The same command inspects the actual AppKit text for summaries, blockers, earlier
installations and warnings without opening a visible window. It mounts a small
read-only disk with an inert wrapper to check the account temporary directory,
process output, cancellation, deadline and sleep assertion. The signed-candidate
checklist covers quitting while the check runs. Run the app checks before loading
a signing keychain or submitting any part of the candidate to Apple.

## Installed bridge check

`scripts/tests/mac_installer_bridge.swift` is a separate driver for the real
process and result path. Compile it with the bridge, decision and AppKit view sources. Use a
disposable installation on a test Mac and point it at the installer app on a
read-only mounted test image. The driver requires an expected native action
and a separate invocation flag that says whether to review or also apply.

```sh
xcrun swiftc -target arm64-apple-macosx13.3 -j 2 \
  -module-cache-path "$out/swift-cache" \
  -framework AppKit installers/macos/InstallerBridge.swift installers/macos/InstallerDecision.swift \
  installers/macos/InstallerView.swift scripts/tests/mac_installer_bridge.swift \
  -o "$out/installer-bridge-test"
"$out/installer-bridge-test" "/Volumes/AIRK Test/Install AIRK.app" install --review-only
```

For a placing test, supply `--apply-verified-review` after checking the expected
review, and preserve the stdout and exit status. A repair test can remove an
inventory-listed notice from the disposable installed payload, then verify
that the repair places the file again. The driver reports the text of the actual finish page.
For recovery testing, `upgrade --fail-after-placement` requires a disposable installation
with the program folder named `slice6-failure`. It temporarily occupies the private
start-request folder, confirms the new app was placed despite the start failure,
and runs the exact Copy command result in a new Bash process from the home folder.
Follow the campaign's Mac identity,
fixture and recovery rules. An ad hoc signed test app can drive released,
Developer ID signed payloads without using the signing keychain. Finder
admission and notarization are tested separately with the signed candidate.

## Interrupted settings change

On a Mac, run the app bridge, mounted wrapper and native Setup together with
the checked-in interruption fixture. Use a private Cargo target and the
account's own temporary directory. The driver mounts and detaches two
disposable images. Each run interrupts Setup at a different rename, interrupts
restoration once, then restores the folders, obtains a fresh review, installs,
and registers a source folder. The test isolates the home and installation,
uses test adapters for signing and service startup, and reports the journey
through Cargo's test output.

```sh
xcrun swiftc -target arm64-apple-macosx13.3 -j 2 -Osize -warnings-as-errors \
  -module-cache-path "$out/settings-swift-cache" \
  installers/macos/InstallerBridge.swift installers/macos/InstallerDecision.swift \
  scripts/tests/mac_installer_process_checks.swift -o "$out/settings-journey"
TMPDIR="$(getconf DARWIN_USER_TEMP_DIR)" \
  AIRK_TEST_MAC_SETTINGS_SWIFT="$out/settings-journey" \
  cargo test --locked --offline --timings -p airk-service --lib \
  mac_app_restores_interruptions_through_the_wrapper -- --ignored --nocapture --test-threads=1
```

Use Swift target `x86_64-apple-macosx13.3` on an Intel Mac.
