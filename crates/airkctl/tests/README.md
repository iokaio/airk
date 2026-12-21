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
