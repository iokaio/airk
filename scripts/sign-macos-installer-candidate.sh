#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# Run from the frozen checkout on the candidate's native Mac after signing release.
set -eu
umask 077

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

own() {
    [ -e "$1" ] && [ ! -L "$1" ] &&
        [ "$(/usr/bin/stat -f %u "$1")" = "$uid" ] || fail "Refused: $1"
}

owned_runtime() {
    own "$1"
    [ -d "$1" ] || fail "Expected a runtime directory: $1"
    unsafe=$(/usr/bin/find "$1" \( ! -user "$uid" -o -type l \) -print -quit)
    [ -z "$unsafe" ] || fail "Runtime contains a linked or foreign-owned item: $unsafe"
}

check_keychain_timeout() {
    if ! info=$(/usr/bin/security show-keychain-info "$keychain" 2>&1); then
        printf '%s\n' "$info" >&2
        fail "Could not read the signing keychain settings."
    fi
    printf '%s\n' "$info"
    prefix="Keychain \"$keychain\" "
    details=${info#"$prefix"}
    [ "$details" != "$info" ] || fail "Unrecognized signing keychain settings."
    details=${details#lock-on-sleep }
    details=${details#use-lock-interval }
    case "$details" in
        no-timeout) return ;;
        timeout=*s)
            seconds=${details#timeout=}
            seconds=${seconds%s}
            case "$seconds" in
                ''|*[!0-9]*) fail "Unrecognized signing keychain timeout." ;;
            esac
            [ "$seconds" -ge 3600 ] ||
                fail "The signing keychain timeout must be at least 3600 seconds."
            ;;
        *) fail "Unrecognized signing keychain timeout." ;;
    esac
}

[ "$#" -eq 2 ] || fail "Usage: /bin/sh scripts/sign-macos-installer-candidate.sh VERSION LANE"
version=$1
case "$version" in
    ''|*[!0-9.]*) fail "Expected an AIRK release version." ;;
esac
[ "$(/usr/bin/uname -s)" = Darwin ] || fail "Run on a Mac."
uid=$(/usr/bin/id -u)
[ "$uid" -ge 500 ] && [ "$uid" = "$(/usr/bin/stat -f %u /dev/console)" ] ||
    fail "Run as the logged-in Mac user."
[ -t 0 ] || fail "Run in Terminal or through SSH with a terminal for the keychain prompt."
checkout=$(git rev-parse --show-toplevel)
[ "$(pwd -P)" = "$(cd "$checkout" && pwd -P)" ] || fail "Run from the source root."
changes=$(git status --porcelain)
[ -z "$changes" ] || fail "Use a clean, frozen checkout."
case "$(/usr/bin/uname -m)" in
    arm64) target=aarch64-apple-darwin ;;
    x86_64) target=x86_64-apple-darwin ;;
    *) fail "Unrecognized Mac architecture." ;;
esac

own "$2"
[ -d "$2" ] || fail "Expected the tested build lane."
lane=$(cd "$2" && pwd -P)
tested="$lane/runtime"
runtime="artifacts/tested-runtime-$version-$target"
out="artifacts/airk-$version-signed-candidate-$target"
keychain="$HOME/Library/Keychains/airk-signing.keychain-db"
identity=4d8496dcab73794378194d040d9177fb28a0f982
python=python3.13
neo_python="$HOME/code/airk/artifacts/tools/neo-python-3.13.18/bin/python3.13"
if [ -x "$neo_python" ]; then
    own "$neo_python"
    python="$neo_python"
fi
command -v "$python" >/dev/null || fail "CPython 3.13 is required."

owned_runtime "$tested"
own artifacts
[ -d artifacts ] || fail "Expected the artifacts directory."
own "$keychain"
[ -f "$keychain" ] || fail "Expected the AIRK signing keychain file."
[ ! -e "$runtime" ] && [ ! -L "$runtime" ] || fail "Runtime staging is already occupied: $runtime"
[ ! -e "$out" ] && [ ! -L "$out" ] || fail "Candidate output is already occupied: $out"

# Keep signing paths relative to the source root. The tested pair may live on
# another volume, and a spelling such as ~/code need not match disk casing.
"$python" -B - "$version" "$target" "$tested" "$runtime" <<'PY'
import os
from pathlib import Path
import runpy
import stat
import subprocess
import sys
import tomllib

version, target = sys.argv[1:3]
tested, staged = map(Path, sys.argv[3:])
with Path("Cargo.toml").open("rb") as manifest:
    if tomllib.load(manifest)["workspace"]["package"]["version"] != version:
        raise SystemExit(f"Expected the reviewed AIRK {version} checkout")
builder = runpy.run_path("scripts/build-service-runtime.py")
native = runpy.run_path("scripts/package-native.py")
files, _ = native["validate_runtime"](tested, version, target, builder["source_identity"]())
staged.mkdir(mode=0o700)
subprocess.run(["/usr/bin/ditto", tested, staged], check=True)
for path in (staged, *staged.rglob("*")):
    info = path.lstat()
    if info.st_uid != os.getuid() or stat.S_ISLNK(info.st_mode):
        raise SystemExit(f"Staged runtime contains a linked or foreign-owned item: {path}")
if native["inventory"](staged) != files:
    raise SystemExit("The staged runtime differs from the tested pair")
PY

mkdir "$out"
own "$out"
"$python" -B scripts/check-macos-installer-app.py --target "$target" --temp-parent "$out"

trap '/usr/bin/security lock-keychain "$keychain"' 0
trap 'exit 130' HUP INT TERM
/usr/bin/security unlock-keychain "$keychain"
check_keychain_timeout

"$python" -B scripts/sign-native.py --target "$target" --runtime-dir "$runtime" \
    --identity "$identity" --team-id 5PX7D99PXA --notarize \
    --keychain-profile airk-notary --keychain "$keychain" --output "$out/signed"
"$python" -B scripts/package-standalone-macos.py --target "$target" --runtime-dir "$runtime" \
    --signed-dir "$out/signed" --identity "$identity" --team-id 5PX7D99PXA \
    --notary-profile airk-notary --keychain "$keychain" --output "$out/dmg"
/usr/bin/security lock-keychain "$keychain"
trap - 0 HUP INT TERM

"$python" -B scripts/check-macos-installer-app.py --target "$target" --temp-parent "$out" \
    --candidate "$out/dmg/publish"
(cd "$out/dmg/publish" && /usr/bin/shasum -a 256 -c SHA256SUMS)
