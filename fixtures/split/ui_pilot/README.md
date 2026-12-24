# Help semantic cases

Rust owns the complete native replies in help_native.json. The cases call the
canonical native Help owner with landing, topic, continuation, invalid topic and
invalid line inputs. The no-project case proves the I2 resolver keeps Help
unselected.

To regenerate, set AIRK_WRITE_UI_PILOT_HELP to 1 and run the owning test with
the pinned toolchain and campaign target.

    cargo test -p airk-mcp --lib ui_pilot_help_native_cases --locked --timings
