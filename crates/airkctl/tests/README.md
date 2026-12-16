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

On Linux without `SO_PEERPIDFD`, build the source client with
`cargo build -p airkctl --bin airk --locked --timings`. Set a short, absolute
`XDG_RUNTIME_DIR` (at most 20 bytes) owned by the test user with mode `0700`, then run:

```sh
python3 -B crates/airkctl/tests/workbench_console_posix.py target/debug/airk --expect-peer-refusal
```

That case uses a private local I1 endpoint and proves the console refuses at
preview, keeps the draft and launches no agent. `--owner-only` runs the
greeting case against the same simulated endpoint.

For the full Send case on macOS or on Linux with `SO_PEERPIDFD`, use the
**verified installed client and its running matched service**. On macOS the
pair must carry the installation's signing identity. Set `AIRK_BIN` to the
installed client path and select a disposable project and its published index,
so the test's activity records belong to fixtures:

```sh
python3 -B crates/airkctl/tests/workbench_console_posix.py "$AIRK_BIN" --project "$AIRK_TEST_PROJECT" --index "$AIRK_TEST_INDEX"
```

The test uses a real PTY and a fake Claude in Plan mode. It checks the scoped
MCP tool list, completes a read-only Send, cancels a separate active Send with
Ctrl+C, and exits with F10. It uses the normal installed recording/evidence
connection for both turns.
