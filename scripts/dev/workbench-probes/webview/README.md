# Phase 0 Workbench webview probes

These scripts are test-only and do not alter extension activation or package
contributions.

- `test-loader.cjs` exercises valid caching, corrupted bytes, interrupted staging,
  stale cache repair and service absence.
- `run.cjs` launches one private VS Code process with fresh user-data and extension
  directories, one isolated debug AIRK pair, and a loopback bundle fixture. The
  real AIRK Management static endpoints are also inspected to test whether a service
  manifest is actually available.

The loopback bundle fixture is synthetic deliberately: if the native service
cannot serve a versioned manifest, the loader cannot claim service-supplied-UI
compatibility. The real service remains the authority for the I2 ApiPort call and
window-helper event observed by the rendered webview.