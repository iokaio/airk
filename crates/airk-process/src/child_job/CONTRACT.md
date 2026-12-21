# Native child jobs

## Windows

`ChildJob` owns a live Windows Job Object with kill-on-close and a finite
process ceiling. `terminate_and_wait` ends every process of the job and waits for the drain.

`atomic.rs` starts an already verified absolute executable inside its job.
`spawn_guarded_command` takes the executable, argv, absolute working directory
and caller-selected environment. The process foundation shares native argument
quoting with detached launch. Explicit environment names use Windows ordinal
case-insensitive order, and a case-insensitive duplicate name is refused before a
process exists. The caller owns executable, owner, directory and data policy. The
child receives exactly its redirected standard handles. It receives neither the
job handle nor ambient handles. No path asks for breakaway. The disposable
installed fixture of the `airk-cli` tests is its only caller.

`member_pids` reads the native membership. The PID list may still name an exited
process, so a drained job requires proof from the membership and waitable process
handles. Do not signal a PID from an outside caller or release ownership and
capacity after an unconfirmed drain.

The tests cover atomic assignment, argument quoting and the behavior of a job on
failure and on abrupt controller exit.

## Linux and macOS

There is no kernel job object. A command runs in its own process group, and its
owner drains that group. The reaper, cgroup and child-domain code that owned a
vendor process for a whole agent turn is deleted (Trim T03c).

## Explicit Admin login PATH observation

On Linux and macOS, an explicit admitted inventory call may start the user's
trusted login shell through the bounded command owner. The shell receives
closed input and has no controlling terminal. Its budget is five seconds.
The owner drains the private process group on success, failure and timeout.
A startup daemon that calls setsid can leave the group. Startup files can
check AIRK_RESOLVING_PATH=1 to avoid side effects.
[Agent discovery contract](../../../airk-core/src/workbench_owner/CONTRACT.md)
