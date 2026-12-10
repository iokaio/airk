# Static ONNX Runtime provisioning contract

The [provisioner](../provision-static-onnx-runtime.py) authenticates the pinned
ORT source archive and dependency roster from
[the lock](../static-onnx-runtime-lock.json). `source-files.json` records the
original expanded inventory. Its SHA-256 remains bound to the upstream lock.

The `cpu-device-discovery/1` projection verifies the upstream
`cmake/onnxruntime_common.cmake` and the upstream CPU fallback implementation
against their pinned sizes and SHA-256 digests. It replaces the platform
selection with `device_discovery_default.cc` and verifies the resulting bytes
before installing them into the owned source tree. The projected tree differs
from the authenticated upstream inventory at exactly that CMake file.
The choice applies to Windows, Linux and both supported macOS architectures.

The fallback reports one CPU device through ORT's CPU identification code.
The ordinary CPU execution provider and ONNX-format loading remain enabled.
Provisioning validates the alternate provider controls in the actual CMake
cache before compilation and on receipt verification. A completed
`build-receipt.json` binds the original inventory and the exact projection.
The aggregate receipt binds that build receipt and the common component and
aggregate archive digests. The current verified consumer handoff requires a
fresh build with the projection. Reviewed historical adoption records retain
their original provenance.

Native evidence includes the linked Windows PE import table and the Linux
archive member and linked-symbol checks, plus the MiniLM and gte CPU probes.
The Windows probe must have no DXGI, D3D12, DXCore or SetupAPI imports. On Linux,
the common archive must use the fallback object and omit the platform
discovery implementation. Retain actual commands, archive and probe digests,
and observed output with the build records.

## Provider entry points in AIRK 1.9

The owner kept ORT's provider-bridge C API entry points and explicit plugin
execution-provider registration in 1.9. The pinned ORT source retains
library-loading paths behind these APIs. AIRK 1.9 never calls those entry
points, ships no provider libraries and registers only `CPUExecutionProvider`.

The shipped `airksvc --verify-model-smoke` diagnostic calls ORT's
`GetAvailableProviders` before opening the embedded model. Its schema-1 JSON
report includes the complete ordered list in `execution_providers`. Success
requires exactly `["CPUExecutionProvider"]`. On a roster mismatch the process exits nonzero
and writes a JSON error report to stdout with `code` set to
`unexpected_execution_providers`, `retryable` set to false and the full rejected
list in `execution_providers`. An empty list is reported as `[]`. The diagnostic
also goes to stderr in the selected error format.

On 10 December 2026 the owner approved the 1.9.1 follow-up to make the
provider bridge refuse before attempting to load a provider library while
preserving the C API ABI.

## Windows toolchain process settlement

A successful pinned MSVC build command may leave one owned process alive at
the five-second settlement deadline. Its resolved image must be the exact
`vctip.exe` from the selected Visual Studio installation's MSVC `14.44.35207`
`bin/Hostx64/x64` directory. Require valid Authenticode from Microsoft
Corporation and record the PID, resolved image path, SHA-256 and signer. The
hosted MSVC probe also verifies any pre-existing VCTIP it sees. The Visual
Studio diagnostics opt-out was applied in a hosted run where VCTIP survived.

The build runner retains the job's kill-on-close protection through the
toolchain command and its ordinary cleanup window. At the deadline, it
requires one authenticated survivor, applies a one-active-process cap,
confirms membership again and clears kill-on-close. The survivor stays
associated with the capped job after the last AIRK handle closes. An outer
runner job can still clean up processes when the VM job ends. AIRK does not
terminate the accepted helper. A mixed or unverified job takes the ordinary
failure cleanup path, which can terminate all of its members. Forced
cleanup cannot qualify a build.
This exception applies to the pinned toolchain build launcher only.
[Windows Job Objects](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects) · [Authenticode signature checks](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.security/get-authenticodesignature)
