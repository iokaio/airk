# Bearing A73 Rust fixture

Copy `Cargo.toml` and the three source files into the checked private Rust
fixture workspace. Cargo runs from that copy, outside the AIRK workspace, with
a separate Cargo target directory. This dependency-free crate keeps its
manifest and module declarations small enough for the A73 source proof.

Change the value on line 3 of `src/calculator.rs` from 1 to a larger integer using
Claude Code's Edit tool. The approved fixture index must publish the edited
file before Cargo starts. Then run
`cargo test --lib route_tests::fails -- --exact` in the crate directory. The
first run after an edit should rebuild the library test target and exit 101.
The test refers directly to the edited function from an out-of-line module.
Reset the body to the checked template to recover the passing state.

Use [bearing_a73_refresh.py](../bearing_a73_refresh.py) as a separate
`PostToolUse:Edit` hook in the private Claude profile. Pass the absolute
installed adapter and fixture paths, the existing pilot fixture's registry
binding, and an owner-checked private receipts folder. The hook accepts only
a successful Edit of this fixture's calculator file. It waits for that
binding's index job to settle, checks the edited file's hash, and records
the job and edit IDs. A successful refresh writes no model context.
