# Workbench POSIX native checks

`workbench_posix.rs` launches the real `airk` reaper role with sleeping
shell fixtures. It checks leaf isolation, owner loss, ordinary double
forks, Linux session escape cleanup and refusal of an unowned native
channel. It accepts no vendor credentials and contacts no vendor.

Run with `cargo nextest run --profile ci -p airkctl --no-default-features
--locked --timings --test workbench_posix -E 'test(posix_workbench_)'`.
The ignored owner fixture runs as a child of the abrupt-owner-loss test.
The Linux escape case requires `/usr/bin/setsid`. Linux kernels without
`SO_PEERPIDFD` exercise refusal of socket attestation.

On Linux the Rust suite also runs the Python 3 foreground fixture in
`--owner-only` mode. The real CLI launches its owner through a private
socket in a foreground PTY. The test waits for the project screen after
the owner greeting, then quits and checks that the window closed. It
does not send a prompt. Only the service responses are simulated.

Run the foreground fixture on Linux or macOS with
`python3 -B crates/airkctl/tests/workbench_console_posix.py <path-to-airk>`.
Use a short, absolute `XDG_RUNTIME_DIR` owned by the test user with mode
`0700` so the control socket stays inside that directory. Use `--expect-gap`
on Linux kernels without `SO_PEERPIDFD`.

The fixture drives a real PTY, a private local I1 control endpoint and a fake
Claude executable through a completed Send, Ctrl+C on a separate active Send,
and F10 restoration.
