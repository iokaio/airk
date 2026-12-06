#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# The owned Linux build prefix provides development files without system installs.
set -eu

sysroot=${AIRK_LINUX_SYSROOT:?set AIRK_LINUX_SYSROOT to the verified Ubuntu sysroot}
case "${0##*/}" in
    cc) driver=gcc ;;
    c++) driver=g++ ;;
    *) printf '%s\n' 'Install this driver as cc or c++ inside the private toolchain.' >&2; exit 2 ;;
esac
exec "$sysroot/usr/bin/x86_64-linux-gnu-$driver-13" \
    --sysroot="$sysroot" -B"$sysroot/usr/lib/x86_64-linux-gnu/" "$@"
