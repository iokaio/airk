#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# Inert wrapper for the AppKit bridge checks. The test mounts its disk with
# the check name as the mountpoint. No host files or service state are changed.
set -eu
case "${PWD##*/}" in
    temporary-folder)
        [[ $1 == --review && $2 == --result ]]
        printf 'TEMP %s\nRESULT %s\n' "$TMPDIR" "$3"
        ;;
    output-open)
        (cd / && exec /bin/sleep 12) &
        printf 'PIPE CHILD %s\n' "$!"
        printf 'Short output before a child kept the pipe open.\n'
        ;;
    output-clipped)
        /usr/bin/yes 'Output beyond the capture bound.' | /usr/bin/head -c 600000
        ;;
    cancel-before-start)
        printf 'Unexpected start\n' >&2
        /bin/kill -USR1 "$PPID"
        exit 1
        ;;
    cancel-running)
        /bin/kill -USR1 "$PPID"
        cd /
        exec /bin/sleep 6
        ;;
    timeout)
        exec /bin/sleep 16
        ;;
    sleep-assertion)
        [[ $1 == --silent && $2 == --approve && $3 == install ]]
        /usr/bin/pmset -g assertions |
            /usr/bin/grep -E "pid $PPID\\(.+\\):.*PreventUserIdleSystemSleep.*Finishing AIRK setup"
        ;;
    *)
        exit 64
        ;;
esac
