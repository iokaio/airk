# dotnet test console-output fixtures

Real `dotnet test` stdout/stderr, captured so a receipt reader can be written
from observed output. No reader or product code lives here.

- `xunit/` and `nunit/`: small private test projects (xUnit 2.9.3, NUnit 4.3.2).
  Classes: `BasicTests` (2 pass, 2 fail, 1 skipped), `SlowTests` (90 s sleep),
  `HugeTests` (one failure with a ~1 MB message).
- `capture.py <work-dir>`: copies the projects to `<work-dir>`, builds, runs each
  case through Git Bash (`bash -c`), and rewrites `captures/`.
- `captures/<framework>/environment.txt`: SDK version (10.0.204, Windows).
- `captures/<framework>/<case>/`: `command.txt`, `exit_code.txt`, `stdout.bin`,
  `stderr.bin` (raw bytes; `.gitattributes` disables line-ending conversion).

| Case | Command shape | Exit code (both frameworks) |
| --- | --- | --- |
| `fail` | `--filter FullyQualifiedName~BasicTests` | 1 |
| `filter-partial` | filter on two passing tests, `--logger "console;verbosity=normal"` | 0 |
| `huge-output` | `--filter ...~HugeTests` (about 1 MB stdout) | 1 |
| `killed-midrun` | SlowTests, process tree killed at 25 s (`taskkill /F /T`) | 1 (taskkill) |
| `ctrl-break` | SlowTests, `CTRL_BREAK_EVENT` to the process group at 25 s | 3221225786 (0xC000013A) |
| `timeout` | `timeout 15 dotnet test ...` (GNU timeout) | 124 |

Notes: true Ctrl+C cannot be delivered to a non-interactive child, so Ctrl+Break
stands in. The only change to the raw bytes is path normalization: the capture
work directory becomes `<ROOT>` and the user-profile directory becomes `<HOME>`
(`capture.py` applies it before writing; `--normalize-only <work-dir>` re-applies
it to existing captures). Do not edit captured files by hand; rerun `capture.py` instead.
