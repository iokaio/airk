# Usage and Help semantic cases

Rust owns these payloads. `help_native.json` and `usage_native.json` use
`airk.split.ui-pilot.native-payloads/1` and retain complete native replies.

Help cases call the canonical native Help owner with landing, topic, continuation,
invalid topic and invalid line inputs. The no-project case proves the I2 resolver
keeps Help unselected. Usage cases use native summary types with fixed content-free
observations and the bounded page collector. They substitute for the persisted store
and wall clock. The 31-day case invokes the early owner refusal. The native-failure
and future-field controls are injected packets.

Run the owning tests sequentially with the pinned toolchain and campaign target.
To regenerate, set the corresponding environment variable to `1` for each command
and then remove it.

1. `AIRK_WRITE_UI_PILOT_HELP` — `cargo test -p airk-mcp --lib ui_pilot_help_native_cases --locked --timings`
2. `AIRK_WRITE_UI_PILOT_USAGE` — `cargo test -p airk-frontend --lib --features airk-store/test-support ui_pilot_usage_native_cases --locked --timings`
