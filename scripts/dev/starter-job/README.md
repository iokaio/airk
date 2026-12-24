# Inspect a Windows starter job

Run the probe in the PowerShell 7 terminal or through the command launcher whose job you want to inspect. Give it the logged-in human's stable SID.

```powershell
& ./scripts/dev/starter-job/inspect.ps1 -ExpectedSid '<human SID>'
```

The probe verifies the current user and token default owner, then writes one JSON line with the process ID and the immediate job's limit flags. The native query can see the calling process's immediate job. A restrictive ancestor may still control the lifetime of a child after a successful breakaway from that job. The probe queries process metadata and uses an in-memory binding. It starts no AIRK process and writes no files.
