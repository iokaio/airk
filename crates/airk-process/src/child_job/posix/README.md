# Linux Workbench reaper

`linux.rs` is the Linux backend for the temporary POSIX Workbench reaper.
It takes a prepared vendor command, attempts to attach it to a delegated
cgroup before exec, and observes cleanup through the cgroup and adopted
children. It reports the vendor leader exit status after native cleanup.
[Child job contract](../CONTRACT.md)
