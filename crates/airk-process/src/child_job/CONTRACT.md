# Native child jobs

## Windows

`ChildJob` owns a live Windows Job Object with kill-on-close and a finite
process ceiling. `spawn_guarded` preserves the fixed-role helper entry point.
`spawn_guarded_command` takes an already verified absolute executable, argv,
absolute working directory and caller-selected environment. The process
foundation shares native argument quoting with detached launch through its Windows launch helpers. The job owner supplies the Unicode environment and atomic
job assignment. Explicit environment names use Windows ordinal
case-insensitive order. The launcher rejects case-insensitive duplicate names
before creating a process. The caller owns executable, owner, directory and
data policy.
The child receives exactly its redirected standard handles. It receives
neither the job handle nor ambient handles. No path asks for breakaway.

The native case runner uses a one-process Job and
`spawn_admitted_command`. That entry keeps the primary thread suspended
while the caller checks the mapped image and exact Job membership through
retained handles. A failed admission terminates and reaps the suspended
process. A successful admission resumes it once. The caller can wait on
the retained process under a monotonic deadline, then verify the Job's
kernel active-process count is zero. The assigned PID list may still name
an exited process. When Windows signals exit before updating this count, the
caller waits on the Job's private completion queue under the original deadline. [Case witness](../../../airk-core/src/workbench_records/CASE_WITNESS_CONTRACT.md)

A drained job requires proof from the retained native membership and waitable
process handles. Do not signal a PID from an outside caller or release
ownership and capacity after an unconfirmed drain. The Workbench owner
uses this primitive without giving the service process custody.
See [Workbench lifecycle](../../../airkctl/src/workbench/CONTRACT.md).

The Windows tests cover atomic assignment and the original helper's
failure and abrupt-controller-exit behavior. Workbench's fake-client checks
cover the argv launch and descendant drain through the new entry point.

A guarded nested launch assigns the outer job first and the exclusive
coordinator or child job second in the creation-time job list. Both
jobs capture the process before user code runs. Stopping a leaf drains
only that leaf. Draining the outer job covers all live leaves. Native
launch holds the outer and leaf admission locks in that order through
creation. Starting drain permanently closes launch admission even when
observing or terminating the job needs another attempt.
[Windows nested jobs](https://learn.microsoft.com/windows/win32/procthread/nested-jobs)

## Linux and macOS Workbench jobs

The POSIX Workbench job owns one vendor group or holds the coordinator
and child domains for an entire turn. The launcher starts a reaper in
a private session and creates the vendor process group before vendor
code executes. The private socket reports an expired startup read as a
timeout. Outer drain closes admission and signals every reaper.
A leaf stops independently. Owner loss closes the private launch socket.
The reaper survives until it observes native drain. A leader exit is a
separate observation.

Linux attempts to place the vendor in a delegated cgroup v2 before exec.
When supported, it applies the per-leaf process ceiling and uses cgroup.kill
and cgroup.events for settlement. The reaper signals the group and uses
subreaper adoption, pidfd signals and ECHILD to drain escaped and double-forked
descendants. The fallback has no kernel process ceiling. Work started by an
unrelated external launcher is outside this ownership guarantee.
Workbench checks group membership while the authenticated process pidfd
is live. The recording host receives the service's retained hook pidfd
on its private recording stream. Linux never reopens a requested hook PID
to decide membership.

On macOS the reaper keeps the vendor leader unreaped to reserve its group
identity while checking members. The group includes descendants that
double-fork and keep membership. Drain cannot cover a descendant that
changes group or session or uses an external launcher. macOS has no
unprivileged orphan adoption or supported fork-tracking event.
[Apple process event definitions](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/sys/event.h)

## Explicit Admin login PATH observation

On Linux and macOS, an explicit admitted inventory call may start the user's
trusted login shell through the bounded command owner. The shell receives
closed input and has no controlling terminal. Its budget is five seconds.
The owner drains the private process group on success, failure and timeout.
A startup daemon that calls setsid can leave the group. Startup files can
check AIRK_RESOLVING_PATH=1 to avoid side effects.
[Agent discovery contract](../../../airk-core/src/workbench_owner/CONTRACT.md)
