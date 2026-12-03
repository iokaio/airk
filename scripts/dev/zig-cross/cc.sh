#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
set -eu

exec "$AIRK_CROSS_ZIG" cc "$@" -target "$AIRK_CROSS_TARGET"
