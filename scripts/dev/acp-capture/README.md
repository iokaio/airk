# Copilot ACP permission capture

This Windows diagnostic runs one owner-authorized turn against an installed native `copilot.exe`. Use a new empty same-user scratch directory outside every Git checkout and a new private JSONL path under the worktree's ignored `artifacts/`.

```powershell
python -B scripts/dev/acp-capture/capture.py <copilot.exe> <installed-1.0.128-package> <empty-scratch> <private-capture.jsonl>
```

The probe copies the installed versioned package from `%LOCALAPPDATA%/copilot/pkg/win32-x64/1.0.128` into its scratch cache, excluding live-process lock files. It pins that version through the existing native launcher and uses `mai-code-2` for one prompt. It sets a private `COPILOT_HOME` and uses the account available to the installed CLI through its ordinary OS authentication. A sign-in or startup error stops the capture. The tool does not sign in, edit the user's settings or load repository instructions. The only available tools read files and apply patches. The external directory contains two inert text files. The client rejects the first edit of `existing.txt` and approves only the next request to create `new.txt`. Other requests to write are cancelled. The program records the correlated prompt reply, process exit and fixture verification. Use `--separate` to request two parallel calls when the CLI stops a combined patch after one denial. The vendor can still end the turn after the first denial; the capture reports how many permissions arrived.

The JSONL records each JSON-RPC line sent and received in order. The adjacent .stderr file holds vendor startup and process diagnostics. Both are sensitive diagnostic output. Keep it private and out of Git. Reduce the relevant messages to handwritten fixture text while preserving message order, field names and ID relationships. Verify the work is complete and remove the disposable scratch directory. Run `python -B scripts/dev/acp-capture/test_capture.py` for the inert reply and target checks. The capture is bounded to 120 seconds, 256 KiB per read frame and 4 MiB of agent traffic. A Windows Job Object contains the process tree and drains it when the capture ends.

[Copilot CLI command reference](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference)
