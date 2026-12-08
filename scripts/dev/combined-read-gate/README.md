# Combined-read gate disk sampling on Windows

The native suite includes a test that temporarily denies directory listing on an owned source tree. Sampling physical volume free space lets that test complete its permission checks and restore its own fixture. The sampler reads C: and D: through `DriveInfo`. It makes no filesystem writes.

From the verified human shell, dot-source `monitor.ps1`. Pass the actual C: free bytes recorded when the coordinator admitted the slot, its additional reserved bytes, and the two physical-volume floors. Reuse the same admission values when continuing a partial gate.

```powershell
$sample = Get-AirkNativeGateDiskSample -AdmissionFreeC $admission.free_c `
    -ReservedC $admission.reserve_additional_bytes `
    -FloorC $admission.floor_c -FloorD $admission.floor_d
```

Record each sample. A populated `stop_reason` identifies the breached threshold. The C: volume delta includes other activity on that drive. Compare it with the slot and the physical floor. For ownership, preflight the target, receipt paths and fresh fixture parent before the run. After the test processes exit, audit the outputs of that invocation. Preserve earlier interrupted fixtures under their separately recorded ownership and disposition.
