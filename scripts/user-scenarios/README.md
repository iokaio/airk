# Protect a user-scenario test project

Use this tool before and after an edit scenario in a local Git worktree. Read [Protect the test project](../../docs/development/testing/user-scenario-testing.md#protect-the-test-project) before running a scenario. Use Python 3.13 or newer and Git on PATH. Run the commands from the AIRK checkout and set `$project` to the separate test checkout's root.

```powershell
python scripts/user-scenarios/project_guard.py record --project "$project" --run setup-01 --human-sid $verifiedHumanSid start.json
python scripts/user-scenarios/project_guard.py save --project "$project" --run setup-01 --human-sid $verifiedHumanSid saved.json start.json --file 'docs/Example café.md' --file 'docs/New example.md'
# Run the edit scenario and stop its writers.
python scripts/user-scenarios/project_guard.py record --project "$project" --run setup-01 --human-sid $verifiedHumanSid --baseline start.json end.json
python scripts/user-scenarios/project_guard.py compare --run setup-01 start.json end.json --allow 'docs/Example café.md' --allow 'docs/New example.md'
python scripts/user-scenarios/project_guard.py restore --project "$project" --run setup-01 start.json end.json saved.json
python scripts/user-scenarios/project_guard.py record --project "$project" --run setup-01 --human-sid $verifiedHumanSid --baseline start.json restored.json
python scripts/user-scenarios/project_guard.py compare --run setup-01 start.json restored.json
```

On Windows, `--human-sid` is the SID that the [checked Windows procedure](../../CONTRIBUTING.md#checked-windows-execution) verified. `record` and `save` need it when they create an evidence folder. They check the folder before and after they create it, and the folder inherits the access of its parent. On Linux and macOS omit `--human-sid`. New folders there get mode `0700`.

The tool never changes the access of a folder that exists. Versions before this check created `artifacts/user-scenarios` on Windows with access that the checked procedure refuses. If `record` reports that the output policy could not be verified, use a checkout without that folder.

Use a fresh run name for each scenario and a new record name for each observation. Names passed to `--file` and `--allow` are exact project-relative files with `/` separators. Name the files a scenario may create before it runs. `--allow` permits only worktree changes. Staging a named file still fails the comparison. With no `--allow`, any recorded difference fails it. Exit status `0` means the command completed and there were no unexpected differences. Status `1` means a comparison found unexpected differences and `2` means the tool could not establish or safely act on the evidence.

Stop all agent scenarios if `record`, `compare` or `restore` fails. Keep the evidence and tell the owner. Run `restore` only after comparing the result and confirming that the changes were within the scenario. It preflights every named file, checks the project against the result, then restores changed regular files and removes named files created by the scenario. Save the backup until the final comparison passes.

## Files and privacy

Evidence stays under `artifacts/user-scenarios/<run>/` in the AIRK checkout. It contains file names and Git metadata fingerprints. A backup contains the exact bytes of named files that existed when saved. Keep the directory private. The terminal reports changed categories and counts, with paths for tracked and explicitly allowed files. Ignored items show only counts and the location of the private records.

`record` reads local HEAD, branch, tag and remote-tracking refs, stash, Git configuration, hooks, worktree membership, reflogs, the raw index and its staged entries. It records raw content hashes for tracked and untracked files and compares tracked bytes with the index to identify unstaged paths. A change to the raw index alone is allowed when every entry has the same path, mode, object, stage, and assume-unchanged, skip-worktree and intent-to-add flags. The comparison reports the refresh. Version 3 records include nested worktree evidence and require a fresh baseline. It uses no worktree diff, filters, index refresh or Git write command. Every Git invocation specifies `--no-optional-locks`, disables fsmonitor and disables on-demand object fetching. Ignored files are recorded using only their relative names, sizes and modification times. A result taken with `--baseline` continues to protect names that were ignored in the starting record, even if the ignore rules change.

The tool walks folders without following links, junctions or other reparse points. It records a visible symbolic link by hashing its link text. Save and restore require regular, single-linked files and existing real parent directories. Git reads tracked `.gitignore` files in visible folders as policy. The tool refuses an untracked `.gitignore` in a visible folder because reading it could disclose an ignored file. It also refuses submodules, repository configuration includes, an excludes file configured inside the project and a worktree directory used as the Git hooks directory. Use a separate test checkout if those limits apply.

A folder with its own .git file or directory is a nested boundary, including when it sits inside an ignored folder. The tool records "nested worktree files" by relative name, size and modification time. It keeps their paths in the private record, shows only counts, and refuses to save or restore scenario files there. Git never classifies the contents of a nested boundary, so an untracked .gitignore inside one is allowed. Continue to use the starting record as the baseline so a deleted .git marker cannot expose the old boundary's contents.

For a visible linked worktree of the same repository, the tool checks its logical index and reflog using its registration in the common Git directory. A stat-cache refresh of that index is allowed when its entries and protected flags are unchanged. A separate nested repository is observed by file metadata alone, including its own .git folder. A linked worktree under an ignored folder gets the metadata-only scan and the existing shared refs and worktree-list checks.

## Limits and checks

- Use a quiet worktree. The tool rechecks Git state, path identities and file metadata during a record. It cannot detect changes that leave no evidence at either observation. A commit followed by a reset is detected through Git history metadata when Git retains it. Remote-tracking refs are local snapshots and the tool never queries remotes.
- Ignored and nested bytes, link targets and access times are never collected. A file edit that leaves the same name, size and modification time in either category is undetectable through that category. The operating system may update access times during ordinary reads.
- Standalone index extension changes can go undetected when logical entries stay equal. For example, the resolve-undo extension (`REUC`) can lose the conflict stages that Git would restore with `git checkout -m`. The untracked cache, fsmonitor and cached tree data are also outside the logical comparison. Fetch metadata and object pack changes remain protected.
- Git's clean filters and line-ending conversions can make the raw-byte unstaged list differ from `git status`. Comparisons use independent live file hashes, so unchanged checkout bytes compare equal. Empty folders and filesystem ACLs are outside the comparison.
- On Windows, a file's path and open handle can report different execute bits. The handle check ignores those bits and still checks the file type and read-only state. The saved mode comes from the path. Live names that differ from their index entry only in case keep their on-disk spelling in the record.
- Restoration works across volumes. It checks each named path again before changing it. It restores files one at a time. Keep writers stopped and retain backups if an I/O failure interrupts it.

Run the disposable repository tests with:

```powershell
python -B -m unittest discover -s scripts/tests -p test_user_scenario_project_guard.py -v
```

Set `AIRK_SCENARIO_BENCHMARK=1` to include the synthetic timing test. It generates and removes its own repository with 20,000 tracked corpus files and 5,000 ignored corpus files.

## Protect agent settings for A-11 to A-13

Use [Protect the owner's settings](../../docs/development/testing/user-scenario-testing.md#protect-the-owners-settings) before Connect. Review which files AIRK announces for the actual Claude Code, Codex and Copilot configurations. Record exactly those paths, including paths that are absent. Use a checked common root such as the verified user's profile for user settings. Run a separate named guard when project settings live under another root. The sample paths below are for a generated fixture. Substitute only the reviewed relative settings paths.

```powershell
$scope = @('--root', $verifiedSettingsRoot, '--run', 'connect-01', '--human-sid', $verifiedHumanSid)
python -B scripts/user-scenarios/settings_guard.py record @scope --file claude/settings.json --file codex/config.toml --file copilot/settings.json
# Connect. Stop the settings writers before taking each observation.
python -B scripts/user-scenarios/settings_guard.py compare @scope --observation connected
# Compare the actual change with the announced change privately. Disconnect, then stop the writers.
python -B scripts/user-scenarios/settings_guard.py compare @scope --observation disconnected
# After reviewing an unexpected difference, restore from that exact observation.
python -B scripts/user-scenarios/settings_guard.py restore @scope --observation disconnected
python -B scripts/user-scenarios/settings_guard.py compare @scope --observation restored
```

On Linux and macOS omit `--human-sid` and run under the verified human. Use a fresh `--run` name and a fresh `--observation` name for each capture. Compare returns 0 for a match, 1 for a difference, and 2 for an unsafe or unverified observation. Output rows contain only the designated root-relative path, byte count and SHA-256. A pair of dashes represents an absent file. The list is explicit so the tool never discovers account or credential files on its own.

`artifacts/agent-settings/<run>/baseline.json` contains the original bytes and private path evidence. Observation files contain hashes and metadata. Keep that folder private, and exclude it from reports, commits and shared captures. On Windows run from a private checkout, such as one under the verified user's profile, whose access policy permits only that person, SYSTEM and Administrators to read the saved copies. These files can contain tokens. The guard refuses a shared checkout's artifacts folder, including the observed shared `D:\code\Github\airk\artifacts`. After the final comparison passes and the owner confirms the settings, delete only that private run folder. Inspect the semantic Connect change in a private view, and log only a redacted issue when the comparison fails. Restore reports the final byte comparison. It restores a deleted original, rewrites an altered original and removes a named file that was absent at the start and matches the reviewed observation. It preserves other paths and refuses links and hard links. Restore preserves original bytes and file mode. File timestamps and filesystem identities are outside the restoration contract.

Close the agents, editors and any other settings writers before recording, comparing or restoring. Windows uses an exclusive open and refuses a conflicting handle. Unix honors advisory file locks. An ordinary Unix open without a lock is invisible to this guard. Recheck after an interrupted restore. The starting copy remains available even when a filesystem error interrupts restoration across several files.

Run `python -B -m unittest discover -s scripts/tests -p test_user_scenario_settings_guard.py -v`. The tests use generated files, including an actual competing process with an exclusive handle or lock.

## Drive a terminal or a browser page by hand

These two tools hold one session open, so a checker can act, read the result and then decide the next step. They send keys about 100 ms apart and wait for a visible result or a deadline. Keep their output folder private, under `artifacts/user-scenarios/<run>/`.

- `pty_session.py` runs a console program in a Windows pseudo-terminal and prints the drawn screen. It needs `pywinpty` and `pyte` in a private Python environment. `serve SESSION_FILE --cwd FOLDER PROGRAM ...` starts it, and `send SESSION_FILE ACTION [VALUE]` performs one action: `type`, `line`, `key`, `wait`, `screen` or `close`.
- `browser_session.mjs` runs a private headless Chromium with its own profile. Set `AIRK_BROWSER` to that browser. `start FOLDER` opens it, `enter FOLDER AIRK` signs in with a debug `airk` built with `test-support`, `run FOLDER [TAB]` runs the step from standard input, and `stop FOLDER` closes it. Files that a page saves go into `downloads` in that folder. It never prints or saves the sign-in link. The steps run as code, so use only steps you wrote.
