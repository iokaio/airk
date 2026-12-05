#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# Build the diagnostic on Neo using the existing CPU build's pinned toolchain.
set -eu

[ "$#" -ge 3 ] || { echo "Usage: $0 prepare|dependencies|configure|build CPU_ORT_ROOT RUN_ROOT [webgpu|coreml]" >&2; exit 1; }
stage=$1
provider=${4:-webgpu}
case "$provider" in webgpu|coreml) ;; *) exit 1 ;; esac
base=$(cd -P "$2" && pwd)
run=$(cd -P "$3" && pwd)
code=$(cd -P "$(dirname "$0")" && pwd)
uid=$(id -u)
console=$(stat -f '%Su' /dev/console)
[ "$uid" -ge 500 ] && [ "$uid" = "$(id -u "$console")" ] || exit 2
umask 077

owned_dir() {
    [ -d "$1" ] && [ ! -L "$1" ] && [ -w "$1" ] && [ "$(stat -f '%u' "$1")" = "$uid" ] ||
        { printf 'Unusable output parent: %s\n' "$1" >&2; exit 3; }
}

for dir in "$HOME" "$(dirname "$run")" "$run" "$run/evidence" "$run/tmp"; do
    owned_dir "$dir"
done
case "$run/" in "$HOME/airk-builds/"*) ;; *) exit 4 ;; esac
free_kib=$(df -Pk "$run" | awk 'NR == 2 {print $4}')
[ "$free_kib" -ge 29360128 ] || { echo "WebGPU reservation needs 28 GiB free" >&2; exit 5; }
export TMPDIR="$run/tmp" PYTHONDONTWRITEBYTECODE=1 PYTHONNOUSERSITE=1

receipt="$base/build-receipt.json"
tool() {
    /usr/bin/python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["toolchain"][sys.argv[2]][sys.argv[3]])' "$receipt" "$1" "$2"
}
check_sha() {
    printf '%s  %s\n' "$1" "$2" | shasum -a 256 -c
}
cmake=$(tool cmake path)
ninja=$(tool ninja path)
python=$(tool python path)
for name in cmake ninja python; do
    check_sha "$(tool "$name" sha256)" "$(tool "$name" path)"
done
source="$base/source"
lock="$code/windows-provider-lock.json"
dawn="$run/dawn-20260818.211311"
if [ "$provider" = coreml ]; then
    out="$run/coreml-ort"
else
    out="$run/dawn-ort"
fi

dawn_pin() {
    "$python" -c 'import json,sys; print(json.load(open(sys.argv[1]))["dawn"][sys.argv[2]])' "$lock" "$1"
}
verify_patches() {
    "$python" -c '
import json, sys
for name, digest in json.load(open(sys.argv[1]))["webgpu_ort_sha256"].items():
    print(f"{digest}  {name}")
' "$lock" | (cd "$source" && shasum -a 256 -c)
}
prepare_dependencies() {
    owned_dir "$dawn"
    check_sha "$(dawn_pin deps_file_sha256)" "$dawn/DEPS"
    for dependency in jinja2 markupsafe spirv-headers/src; do
        pin=$("$python" -c '
import json, sys
row = next(row for row in json.load(open(sys.argv[1]))["dawn"]["dependencies"]
           if row["path"] == f"third_party/{sys.argv[2]}")
print(row["url"], row["commit"])
' "$lock" "$dependency")
        url=${pin% *}
        revision=${pin##* }
        dir="$dawn/third_party/$dependency"
        owned_dir "$(dirname "$dir")"
        owned_dir "$dir"
        if [ -z "$(ls -A "$dir")" ]; then
            GIT_CONFIG_NOSYSTEM=1 git -c init.templateDir= init -q "$dir"
            GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0 git -C "$dir" fetch --no-tags --depth=1 "$url" "$revision"
            GIT_CONFIG_NOSYSTEM=1 git -C "$dir" -c core.hooksPath=/dev/null checkout --quiet --detach FETCH_HEAD
        fi
        [ "$(git -C "$dir" rev-parse HEAD)" = "$revision" ] || exit 8
        [ -z "$(git -C "$dir" --no-optional-locks status --porcelain)" ] || exit 8
        printf '%s %s %s\n' "$dependency" "$revision" "$url"
    done
    [ -z "$(find "$dawn" ! -uid "$uid" -print -quit)" ] || exit 9
}

prepare() {
    [ ! -e "$dawn" ] && [ ! -L "$dawn" ] || exit 6
    [ ! -e "$out" ] && [ ! -L "$out" ] || exit 6
    verify_patches
    check_sha "$(dawn_pin archive_sha256)" "$run/inputs/dawn.zip"
    /usr/bin/unzip -q "$run/inputs/dawn.zip" -x 'dawn-20260818.211311/test/*' -d "$run"
    owned_dir "$dawn"
    check_sha "$(dawn_pin deps_file_sha256)" "$dawn/DEPS"
    (
        cd "$dawn"
        for name in dawn_destroy_buffer_on_destructor dawn_binskim safari_polyfill dawn_device_lost_keepalive dawn_dxc_output_dir dawn_parallel_build_fix; do
            /usr/bin/patch --binary --ignore-whitespace -p1 < "$source/cmake/patches/dawn/$name.patch"
        done
    )
    prepare_dependencies
    mkdir "$out"
    owned_dir "$out"
    [ -z "$(find "$dawn" "$out" ! -uid "$uid" -print -quit)" ] || exit 9
}

configure() {
    owned_dir "$out"
    if [ "$provider" = webgpu ]; then
        verify_patches
    else
        check_sha 880edacbd7954c32b8bff34959e6fc5bbae0dc402f8f99861c1c3f057b976c0d "$source/cmake/deps.txt"
        check_sha f286b9edb15de99f3c2ba5340d157137809bd04a3359cb4bf2e054eab11743b7 "$source/cmake/patches/coremltools/crossplatformbuild.patch"
        check_sha 79c8f2d349c45a420da797f5df03745f49bca574b52f4b09249398c69da5d643 "$source/cmake/onnxruntime_providers_coreml.cmake"
    fi
    sdk=$(xcrun --sdk macosx --show-sdk-path)
    set -- "$cmake" -S "$source/cmake" -B "$out" -G Ninja
    set -- "$@" "-DCMAKE_MAKE_PROGRAM=$ninja" -DCMAKE_BUILD_TYPE=Release
    set -- "$@" "-DCMAKE_PROJECT_onnxruntime_INCLUDE=$code/probe.cmake" "-DGTE_MAC_PROBE_SOURCE=$code/probe.mm" "-DGTE_MAC_PROBE_EP=$provider"
    set -- "$@" -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_OSX_DEPLOYMENT_TARGET=13.3 "-DCMAKE_OSX_SYSROOT=$sdk"
    set -- "$@" -DCMAKE_C_COMPILER=/usr/bin/cc -DCMAKE_CXX_COMPILER=/usr/bin/c++ -DPatch_EXECUTABLE=/usr/bin/patch
    set -- "$@" "-DPython_EXECUTABLE=$python" "-DPython3_EXECUTABLE=$python" "-DPYTHON_EXECUTABLE=$python"
    set -- "$@" -DFETCHCONTENT_TRY_FIND_PACKAGE_MODE=NEVER -DFETCHCONTENT_UPDATES_DISCONNECTED=ON
    set -- "$@" -Donnxruntime_BUILD_SHARED_LIB=OFF -Donnxruntime_BUILD_UNIT_TESTS=OFF -Donnxruntime_BUILD_BENCHMARKS=OFF
    set -- "$@" -Donnxruntime_BUILD_FOR_NATIVE_MACHINE=OFF -Donnxruntime_MINIMAL_BUILD=OFF -Donnxruntime_ENABLE_PYTHON=OFF
    set -- "$@" -Donnxruntime_DISABLE_CONTRIB_OPS=OFF -Donnxruntime_DISABLE_ML_OPS=OFF -Donnxruntime_USE_TELEMETRY=OFF
    set -- "$@" -Donnxruntime_USE_CUDA=OFF -Donnxruntime_USE_DML=OFF
    set -- "$@" -Donnxruntime_USE_VCPKG=OFF -Donnxruntime_ENABLE_LTO=OFF -Donnxruntime_USE_KLEIDIAI=OFF
    if [ "$provider" = coreml ]; then
        set -- "$@" -Donnxruntime_USE_COREML=ON -Donnxruntime_USE_WEBGPU=OFF
    else
        owned_dir "$dawn"
        set -- "$@" -Donnxruntime_USE_COREML=OFF -Donnxruntime_USE_WEBGPU=ON -Donnxruntime_USE_EP_API_ADAPTERS=OFF
        set -- "$@" -Donnxruntime_USE_EXTERNAL_DAWN=OFF -Donnxruntime_BUILD_DAWN_SHARED_LIBRARY=OFF
        set -- "$@" "-Donnxruntime_CUSTOM_DAWN_SRC_PATH=$dawn"
        set -- "$@" -DDAWN_ENABLE_METAL=ON -DDAWN_ENABLE_NULL=OFF -DDAWN_ENABLE_WEBGPU_ON_WEBGPU=OFF
        set -- "$@" -DDAWN_ENABLE_D3D11=OFF -DDAWN_ENABLE_D3D12=OFF -DDAWN_ENABLE_VULKAN=OFF
        set -- "$@" -DDAWN_ENABLE_DESKTOP_GL=OFF -DDAWN_ENABLE_OPENGLES=OFF -DDAWN_USE_AGILITY_SDK=OFF
    fi
    printf '%s\n' "$@"
    /usr/bin/time -l "$@"
    shasum -a 256 "$out/CMakeCache.txt" "$out/build.ninja"
}

case "$stage" in
    prepare)
        if [ "$provider" = coreml ]; then
            [ ! -e "$out" ] && [ ! -L "$out" ] || exit 6
            mkdir "$out"
            owned_dir "$out"
        else
            prepare
        fi
        ;;
    dependencies)
        [ "$provider" = webgpu ] || exit 1
        prepare_dependencies
        ;;
    configure) configure ;;
    build)
        owned_dir "$out"
        [ -f "$out/build.ninja" ] || exit 10
        set -- "$cmake" --build "$out" --target gte-mac-probe --parallel 2
        printf '%s\n' "$@"
        /usr/bin/time -l "$@"
        [ -z "$(find "$out" ! -uid "$uid" -print -quit)" ] || exit 11
        /usr/bin/lipo -info "$out/gte-mac-probe"
        shasum -a 256 "$out/gte-mac-probe"
        stat -f '%z %N' "$out/gte-mac-probe"
        ;;
    *) exit 1 ;;
esac
df -Pk "$run"
