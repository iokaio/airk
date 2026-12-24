# Coding-agent MCP setup

Open **Agent setup** in Admin or VS Code. Connect an installed client, then reload it in its own app or terminal.

## Select scope and provision the actual client

1. In **Folders**, enable **Available to AI agents** for the folders you want to share. Use **Manage exceptions** to keep particular paths private. Sharing applies to all admitted clients under your account.
2. Select a client and default folder or group in **Agent setup**. From a terminal, use [`airk mcp connect`](../../cli-reference.md#airk-mcp-connect), for example `airk mcp connect codex --in folder:Payments`. The CLI client names are `codex`, `claude`, `vscode`, `copilot`, `grok` and `antigravity`. Use `--project-folder <path>` for Codex, Claude Code or VS Code project settings.
3. Check the before and after entry and the target file. To review in a script, use `--preview` and then `--apply <request-id>`. For a manual edit, `airk mcp config codex --in folder:Payments` prints the entry and its destination. To disconnect, review `airk mcp disconnect codex` with the same project selector. This removes all AIRK entries from that settings file.
4. [Verify the connection](#actual-verification). AIRK preserves unrelated settings and refuses a change if the reviewed entry or file has changed. If the client already has an AIRK entry, saving updates it. If the file holds several AIRK entries, Connect makes no change. Save private copies before you disconnect, or remove just one in the client's settings editor. Keep your own private copy if you need to restore a prior entry.

The selection is the client's starting location. Sharing still applies. If the entry has no scope, AIRK can use a default set with `airk group default --workspace <path> --in folder:Payments`. See [MCP scope and evidence](../interfaces/mcp.md#scope-and-evidence).

## Actual verification

1. Choose **Test connection** or run `airk mcp test codex` with the same project selector. This checks the service, address, accessibility, index and a sample read through AIRK. A small text-only fixture can show **Read a citation: Could not test**.
2. Reload the actual client and confirm it sees the [six AIRK tools](../interfaces/mcp.md). If you can safely test with shared sample files, use a new session in an empty workspace. Ask the client to use only AIRK, search for a known word and reopen the result with `read_source` and the issued citation. For the volunteer example, use `{"query":"orchard"}` with `search` and `{"ref":"<issued citation>"}` with `read_source`. Compare the returned path, place and text with the original.
3. For a withheld-read check, turn off sharing for the test folder only and ask again in a fresh session. Expect no evidence from that folder. Restore its original setting. Skip the turn if a test could expose other shared data. See the [volunteer procedure](../../testing/guide.md#try-an-agent-on-either-route) for a before-and-after check.

## Reconnecting after a replacement

If AIRK is stopped, run `airk service start`. Run `airk mcp status` to see the current loopback address and defaults. See [MCP scope and evidence](../interfaces/mcp.md#scope-and-evidence) for same-account admission and the tokenless endpoint. If the port or default changed, review and save a new MCP entry, then reload the client. Review **Start AIRK when I sign in** and **Keep running for agents** under **Service startup**. On Linux, only a new installation can turn on starting at sign-in. An explicit Stop stays in effect until you start AIRK again.

## Optional skills

Review AIRK's optional skills in **Agent setup**, or use `airk skills list`, `airk skills show <name> --guide` and `airk skills install codex --recommended`. An agent can read the guides through `airk_help` without installing skills.

## Standalone onboarding without VS Code

Use the [standalone installer](../../../installers/guide/installation.md), then run `airk open admin`. Add and share a folder before connecting a client. A [portable ZIP](../../../installers/guide/installation.md#use-the-portable-zip) has its own Admin page and settings. Command-line client setup needs an installed AIRK.

<a id="connect-from-a-terminal"></a>

Use the [current terminal commands](#select-scope-and-provision-the-actual-client). For the AIRK 1.8 and 1.9 procedures, see [earlier terminal setup](../../archives/product/setup/agent-integration.md#connect-from-a-terminal).

<a id="native-setup-output"></a>
<a id="client-classification-for-1814-8-november-2026"></a>
<a id="standalone-onboarding-without-vs-code-1"></a>

[Earlier installations and client classification](../../archives/product/setup/agent-integration.md#client-classification-for-1814-8-november-2026) and [the earlier standalone setup](../../archives/product/setup/agent-integration.md#standalone-onboarding-without-vs-code) cover AIRK 1.8 and 1.9.
