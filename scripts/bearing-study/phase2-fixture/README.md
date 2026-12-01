# Bearing phase 2 Rust fixture

Copy `Cargo.toml` and `src/lib.rs` into a private scratch workspace. The crate has no dependencies. `cargo test --lib tests::route_failure -- --exact` fails intentionally. Replace the filter with `tests::route_background_failure` for a failure delayed by three seconds. Put Cargo's target directory outside the fixture so it cannot enter the fixture index.
