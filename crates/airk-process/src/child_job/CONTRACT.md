# Windows child job

`ChildJob` owns a live Windows Job Object with kill-on-close and a finite
process ceiling. `spawn_guarded` preserves the fixed-role helper entry point.
`spawn_guarded_command` takes an already verified absolute executable, argv,
absolute working directory and caller-selected environment. The process
foundation owns native argument quoting, the Unicode environment and atomic
job assignment. Explicit environment names use Windows ordinal
case-insensitive order. The launcher rejects case-insensitive duplicate names
before creating a process. The caller owns executable, owner, directory and
data policy.
The child receives exactly its redirected standard handles. It receives
neither the job handle nor ambient handles. No path asks for breakaway.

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
