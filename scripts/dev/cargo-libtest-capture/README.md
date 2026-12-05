# Cargo and libtest receipt captures

`capture.py` exercises the Windows Cargo/libtest pretty output used by the
Core receipt parser. It writes an isolated dependency-free fixture under an
ignored local directory and emits the command, exit status and output for each
case. The merged failure exercises the hook framing. The split captures cover
zero selection, two executables, substring and ignored tests, fail-fast
execution and a compiler error.

Prepare a fresh ignored fixture directory with empty `src` and `tests`
subdirectories. Set `CARGO_TARGET_DIR` to the approved existing target, then
run `python -B scripts/dev/cargo-libtest-capture/capture.py --toolchain 1.100.1
--fixture <fixture-directory>`. Save the output as a text receipt. The script
replaces the local fixture and target roots with placeholders and preserves the
output records, diagnostic text, selected counts and exit codes.

[Windows Rust 1.100.1 capture](../../../crates/airk-core/src/agent_assist/receipt/fixtures/windows-1.100.1.txt)
