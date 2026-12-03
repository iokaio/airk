# VS Code management screens

`src/management` owns the IDE-native AIRK management view. It calls the verified `airkctl` window session and the private native Admin owner directly; it does not fetch or render service-owned UI.

The preserved browser/Explorer implementations remain in place. This view deliberately retains complete request and output envelopes, with explicit readiness, coverage, continuation, truncation, error and retry observations. Native mutations keep their original preparation and never gain a renderer retry authority.

Run the extension compile and test suite from the repository root:

```text
npm test --prefix packages/vscode
```
