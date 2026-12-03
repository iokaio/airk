# Combined read integration tests

These tests drive an isolated native service over its control pipe, the
framed editor session, and HTTP MCP. The management runtime case uses a
private catalog fixture and exercises the same response-mode header as the
VS Code MCP provider. It compares explicit and default modes with the native
reply for `find_code` and `related_code` in the same named index.

Run the focused case with `cargo nextest run --profile ci -p airk-cli --test combined_reads --locked --timings -E 'test(management_runtime_editor_response_default_yields_to_explicit_mode)'`.
For a live Windows fixture, build with the provisioned static ONNX Runtime
and model inputs and enable `airk-cli/local-inference`.
