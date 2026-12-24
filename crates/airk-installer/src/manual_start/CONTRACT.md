# Installed service manual start

Owner: `airk-installer::manual_start`. The thin `airk` executable delegates
start/status to its verified I4 CLI; it implements no second startup policy.

- Native fixed user-folder discovery selects the install pointer. The shared
  IPC I4 reader validates its complete record, both image digests and the
  injected C10 platform signature policy before the CLI is selected.
- The current service image must be that record's canonical service path and
  this build's version. No arbitrary neighboring executable, workspace setting
  or PATH entry substitutes for an unverifiable/mismatched installation.
- The record's executable paths determine the pair. Windows/Linux
  `service/airk` plus `bin/airk`, the macOS bundle and a public portable
  I4-registered layout use the same owner. Portable setup is a separate
  transaction, not permission to hand-author installation JSON.
- Only an uninstalled debug build in a directory named `debug` has the explicit
  raw-development sibling fallback. Release images and unverified installation
  records do not. Packaged/debug-pair directories use verified I4 setup.
- No arguments: observe `airk service status --json` then request
  `airk service start --json` if needed. The launcher reads the native
  document from the public reply's `data` and reports a failed start using its
  error message or the process diagnostics. On success it forwards the
  service job advisory from stderr when Windows can still end the service
  with its starter. `airk open`, `airk workbench open` and `airk rotate`
  pass through to the verified client with its original arguments and exit
  status. Other arguments report the service state and name the CLI. A
  resolver failure starts no process.

```console
cargo nextest run --profile ci -p airk-installer --no-default-features --lib --locked --timings -E 'test(manual_start::)'
```

The selection is nine tests, including six pair cases. The
`manual_start_commands_reach_the_public_service_handlers` test in
`airk-cli` sends both argument vectors through the real parser. Literal platform
layouts use the real I4 filesystem reader with an injected signature
observation and inert image bytes. They do not execute a packaged image or
qualify an installed no-argument start; that remains an artifact boundary.
