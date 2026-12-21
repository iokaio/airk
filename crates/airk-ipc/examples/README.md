<!-- SPDX-License-Identifier: Apache-2.0 -->
# Personal Skills descriptor probe

Build `cargo build -p airk-ipc --example skills_fd --features test-support --locked`.
On Linux run `python3 crates/airk-ipc/examples/skills_fd.py target/debug/examples/skills_fd /path/to/private/scratch`.
The runner uses a fresh private profile for each client and both folder choices where
they differ. It installs every skill, prepares synthetic earlier copies with their
matching receipts, updates them, then removes them. Temporary profiles are deleted at
the end of each case. The probe uses the production apply implementation. The feature
enables the private-profile constructor, and no interruption hooks are compiled.

The process limit defaults to 256 descriptors and applies to the probe alone.
Output includes each verified change, configured limit, sampled descriptor high-water
mark and sample count. Sampling can miss short-lived opens. Success under the configured
limit is an independent bound for the executed workload. Use `--depth` to test
additional enclosing directories and `--cap` for a different soft limit.
