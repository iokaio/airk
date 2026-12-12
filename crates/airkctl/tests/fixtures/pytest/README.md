# pytest console captures

The fixture project contains a passing test, two failing parameterizations,
a large failure and a slow test. The captures were recorded on Windows with
pytest 8.4.1 and Python 3.13.7 through Git Bash. Run the capture script with the
same tools available on `PATH` and use a private working directory.

```powershell
python -B capture.py <work-dir> <capture-dir>
```

The script copies `project/` into `<work-dir>`, disables plugin autoload and
the pytest cache, and records the command, exit status, stdout and stderr for
each case. It replaces local working and home directory prefixes with `<ROOT>`
and `<HOME>`. The `.bin` files retain the captured bytes and line endings.

| Case | Observed status | Output evidence |
| --- | ---: | --- |
| `fail` | 1 | Two failed node IDs, including a parameter containing ` - ` |
| `fail-quiet` | 1 | The same failure list via `python -m pytest -q`, with no root banner |
| `filter-partial` | 0 | One selected passing test, four deselected |
| `huge-output` | 1 | A failure with over 64 KiB of output |
| `killed-midrun` | 1 | `taskkill /F /T` after the fixture starts its slow test |
| `ctrl-break` | 3221225786 | A Windows `CTRL_BREAK_EVENT` to the process group |
| `timeout` | 124 | Git Bash's `timeout` interrupts the slow test |
| `review-ambiguous-id` | 1 | A failed parameter ID contains the shorter passing ID and the reporter's message separator |
| `review-early-exit` | 1 | Pytest reports one failure from three selected tests before printing an exit diagnostic |

The Rust tests map the timeout harness capture to the Bash hook's host timeout
field. They map the successful exit to its success envelope, which carries no
exit code. The early-exit test also replays the prefix ending at the statistics,
where the exit diagnostic is absent. See the [receipt contract](../../../../airk-core/src/agent_assist/CONTRACT.md#pytest-reader).
