# Same-user executable candidate observation

Owner: `airk-installer::legacy_processes`. This boundary supplies candidate
PIDs only; it never authorizes a signal. Runtime upgrade/replacement owners
retain their exact-process/image/lease authority and require a complete empty
observation before destructive retirement. Unexplained observation failures
remain a refusal. `Audit` retains its existing serialized fields and shapes.

A stop's approved image roster shares one census. Each image has its own
candidate matches and match limit. Census completeness applies to the whole
roster. Before capturing or signalling any candidate, Setup requires a
complete census with no failure. A refusal reports the unobserved process
count and any census failure. The stop budget includes the census,
exact-process capture, signals and exit waits. A later absence check takes a
fresh census of the roster.

On Linux, `ENOENT` or `ESRCH` from process metadata, the executable link,
or a follow-up status or stat read indicates an exited process. Hold the proc
task directory across the executable, status and stat reads so PID reuse
cannot mix observations. For `EACCES` on the executable link of a same-UID
task, read its `status` credentials and compare them with the caller's. The
target's real, effective or saved UID or GID must differ from the caller's
corresponding filesystem ID, or the target's `CapPrm` must contain a bit
absent from the caller's `CapPrm`. A caller with `CAP_SYS_PTRACE` retains
the credential refusal. AIRK's normal images run without setuid bits or
file capabilities. A target filesystem-ID difference alone and matching
credentials supply no credential evidence. For a same-UID executable-link
`EACCES` with valid target status but without credential evidence, use the
pinned task's `stat` name. A name that differs from every expected exec-time
executable basename truncated to 15 bytes is outside the candidate set.
A matching name, unreadable or malformed status or stat, and other lookup
failures remain unobserved. AIRK does not rename its main thread. If an LSM
or namespace policy denies the executable-link read, the audit can miss an
AIRK image launched through a differently named symlink or hardlink.

On Windows, a process opened with limited query rights can still have an
unavailable Win32 image path. For a failed image query, read the primary-token
user SID from the retained process handle. A different SID or an observed exit
rules out a same-user candidate. A same-user SID or an unavailable SID remains
unobserved while the process could still be running, regardless of elevation
or session. Preserve the first unexplained PID, query stage and Win32 error
in the existing failure field. Reads use the retained handle to avoid mixing
observations after PID reuse.

On macOS, same-effective-user enumeration is followed by bounded native path
queries. Clear/capture errno at the actual query boundary. A failed path query
is not process exit proof: Darwin may report ESRCH for a still-live process's
unavailable executable vnode. A zero-byte path result with exact ESRCH is
excused only by a separate fresh `proc_pidinfo(PROC_PIDTBSDINFO, arg=1)`
observation: either zero bytes with exact ESRCH (kernel process absence), or
an exact native `libc::proc_bsdinfo` byte count for the requested PID and verified effective UID whose
state is SZOMB. The latter includes unreaped zombies and cannot be inherited
by a different/reused active PID or a terminal process of another/unknown UID. Use the pinned libc structure and constants;
never a handwritten ABI. Permissions, unknown errno/state, short/oversized
replies, wrong PID, negative/oversized/unterminated path data stay incomplete.

Every unobserved candidate remains in `scanned`/`unobserved`; the first bounded
PID/path count/errno and BSD query count/errno/PID/UID/state facts occupy the
existing `Audit.failure` string. Diagnostics neither grant signal authority
nor erase the original failed-run evidence. Successful path interpretation
retains the original bounded-count/first-NUL behavior; no count/NUL equality
or terminator convention is added.

Cheap qualification selects the existing `legacy_processes::tests` group plus
new Mac classification/refusal/ABI controls, then the native Mac current-self
query. The original CLI same-build replacement identity and all preservation,
cleanup and reactivation assertions must run unchanged on Mac after source
review and scoped Clippy. Its historical unobserved PID/errno was not captured,
so that failure's exact cause remains unknown even if the new controls pass.

- On Windows the audit skips only the System Idle Process (PID 0) and the kernel System process (PID 4). Both have fixed IDs and never run a user image. An elevated token can open PID 4, but its image query fails with Win32 error 31, which would otherwise count as an unobserved candidate (hosted CI run 48960041219, 12 December 2026).
