# Bearing subscription and CLI dispatch

Use this procedure when Sol is ready to dispatch one Bearing packet to Claude Code. The budget is the existing Codex and Claude plan allowances of one human account holder, with **zero incremental spend**. Sol owns the [work queue and packet templates](parallel-execution.md). A successful login establishes the authentication route. Remaining capacity, model entitlement and paid overage settings are separate checks.

## Check once per launch environment

1. Verify the active Windows human, token SID, default owner and session through the [checked Windows procedure](../../CONTRIBUTING.md#checked-windows-execution). Resolve the actual Codex and Claude launchers. For the Windows npm distribution, inspect the official `@anthropic-ai/claude-code` package manifest and launcher and resolve its native executable. Record absolute binary path, version and hash, working directory and approved state/output roots. Recheck when the binary, account, settings, environment or working scope changes. Use the human’s existing login. Keep alternate profiles, copied tokens and service accounts out of this path.
2. **Codex.** Verify the active coordinator is GPT 6.2 Sol in the intended ChatGPT subscription workspace. For an additional Codex CLI process, check `codex login status` in that same launch context and select ChatGPT authentication. The desktop account/model display establishes the desktop session. A CLI login alone cannot identify a different session. Check included allowance and reset in the actual usage view. Purchased credit balances can be spent automatically after the included limit, even when automatic purchases are off. Leave a reserve for final integration and stop before drawing on a paid balance. Keep API billing, credit purchases, paid resets and automatic reload outside this assignment. [Codex plan access](https://help.openai.com/en/articles/11369540-using-codex-with-your-chatgpt-plan) · [Codex credits and automatic reload](https://help.openai.com/en/articles/12642688-using-credits-for-flexible-usage-in-chatgpt-plus-pro)
3. **Claude.** Use the official CLI as this human. From the exact worker directory and effective environment run `claude auth status` and parse its JSON. Require a successful exit, a logged-in Claude.ai subscription and the first-party provider. Check environment override **names and presence only**, including `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `CLAUDE_CODE_OAUTH_TOKEN`, external base URLs, cloud-provider selectors and federation profiles. Check the effective provider and applicable settings for an API key helper or gateway. A clean account status alone is insufficient if a project setting or a worker launch flag overrides the route in print mode. An ambiguous credential/provider route blocks only Claude dispatch. Use an already verified subscription environment when available. Preserve the user’s credentials and settings. [Authentication precedence](https://code.claude.com/docs/en/authentication#authentication-precedence) · [CLI status fields](https://code.claude.com/docs/en/cli-reference)
4. **Included usage only.** Confirm the Claude account’s paid usage credits/extra usage setting is disabled. Use an authorized account usage/settings observation, or the user’s scoped confirmation if the setting is invisible. Record the account alias, evidence type and time without secrets. Reuse that confirmation until the account/policy changes or a contrary billing signal appears. Bundle any genuinely missing account confirmations into one question. Continue eligible Sol work while a Claude sign-in, allowance or billing issue is resolved. Subscription sign-in also applies to personal noninteractive `claude -p` runs. A Console key selects a different billing route. [Anthropic’s noninteractive billing FAQ](https://support.claude.com/en/articles/17154008-monthly-api-credits-for-max-ultra-and-team-plans) · [Paid usage controls](https://support.claude.com/en/articles/12429409-manage-usage-credits-for-paid-claude-plans)
5. **Worker boundaries.** Check the installed version’s flags before the first packet. Preserve managed policy. Identify CLI state, session/cache/temp, configured hooks and their child outputs. Use approved human-owned roots and the repository’s before/after output checks. Verify the native worker’s launch identity separately, including its actual process owner SID and session on a bounded CLI preflight. Use the same checked native path and inherited human token for packet execution. Reject alternate credentials and unverified tool writers. Nonpersistent sessions can still touch normal CLI state. Review which hooks or integrations would run before sending a packet. If identity, output ownership, material scope or billing cannot be preserved, work the other lane and record the specific dependency. Keep credential contents, raw account output, private paths outside scope and private holdouts out of routine receipts.

## Dispatch one bounded Claude packet

Use the verified native executable directly on Windows so PowerShell passes empty and quoted arguments as intended. Confirm the CLI actually supports the named model for this account. Pin `claude-opus-5-5`. Use normal speed. An unavailable entitlement, silent model fallback, exhausted quota or failed startup is an explicit packet outcome. [Opus 5.5 identifier](https://platform.claude.com/docs/en/models/opus-5-5/overview) · [CLI options](https://code.claude.com/docs/en/cli-reference)

The default producer gets the necessary live source excerpts in a packet and returns a path-specific diff over stdout. Sol applies it to the owned maintained files through the checked human shell. This lets Opus design and implement a complete resolver while Sol edits different files. Charge Sol’s source selection, guarded writes, compilation, tests and feedback to its share of effort. A worker can return `needs-input` with a path, symbol and reason. Sol supplies the smallest permissible excerpt. For large groups, divide the work by a coherent resolver or test seam. The first two packets should fit one bounded block on each subscription.

The following PowerShell 7 example runs in a checked shell **after** the billing, path and hook checks. `$claudeExe` is the verified absolute native executable, `$packetText` the authorized packet held in memory, and `$workerSession` the fresh GUID already recorded against this attempt in the ledger. Keep these variables in the dispatch process. Use the same working directory, account and configuration for the preflight and the actual call. Never interpolate packet text into a command line.

```powershell
$authJson = & $claudeExe auth status
if ($LASTEXITCODE -ne 0) { throw 'Claude subscription login unavailable' }
$auth = $authJson | ConvertFrom-Json -ErrorAction Stop
if (-not $auth.loggedIn -or $auth.authMethod -cne 'claude.ai' -or
    $auth.apiProvider -cne 'firstParty' -or -not $auth.subscriptionType) {
    throw 'Expected the verified Claude.ai subscription login'
}
$workerArgs = @(
    '-p', '--model', 'claude-opus-5-5',
    '--session-id', $workerSession, '--no-session-persistence',
    '--max-turns', '1', '--output-format', 'json',
    '--tools', '', '--disallowedTools', 'mcp__*',
    '--strict-mcp-config', '--mcp-config', '{"mcpServers":{}}'
)
$OutputEncoding = [Text.UTF8Encoding]::new($false)
$replyJson = $packetText | & $claudeExe @workerArgs
$workerExit = $LASTEXITCODE
if ($workerExit -ne 0) { throw "Claude packet exited with code $workerExit" }
$reply = $replyJson | ConvertFrom-Json -ErrorAction Stop
if ($reply.type -ne 'result' -or $reply.subtype -ne 'success' -or $reply.is_error) {
    throw 'Claude packet has no successful final result'
}
if ([string]$reply.session_id -ne [string]$workerSession -or
    [string]::IsNullOrWhiteSpace([string]$reply.result)) {
    throw 'Missing packet result or unexpected session identity'
}
$modelsUsed = @($reply.modelUsage.PSObject.Properties.Name)
if ($modelsUsed.Count -ne 1 -or $modelsUsed[0] -cne 'claude-opus-5-5') {
    throw 'Reconcile the reported model identity before accepting this packet'
}
```

Use a yielding shell execution with a bounded deadline and an owned handle. This allows Sol to proceed with its independent task while the CLI is running. Keep stderr separate from the JSON and retain a small, sanitized failure receipt on every exit. Verify the returned session ID and the actual acting model in native result metadata (for example, the model keys in `modelUsage` when present). Require a matching packet ID/base in the returned text and a complete diff or findings. If metadata is missing or conflicting, mark model identity unverified and reconcile before accepting the packet. Turn count limits conversation length. It does not cap spending. Protect the budget through the authentication, overage and allowance rules. Never interpret a reported dollar-equivalent cost as a bill or remaining subscription credit.

The example disables built-in tools and MCP access for a supplied-source worker. Review any ambient hooks independently. An existing Arbiter actor-study runner has its own tools, prompts, receipts and study authority. Use it only for the evaluation task it qualifies. A hosted matched study requires its own authorized inputs and budget. Team members reviewing the plan can leave all worker commands unexecuted.

## Budget, rebalancing and restart

- Record a small allowance observation before and after each calibration block and at later packet boundaries. For each provider separately record the available session/weekly headroom, reset time and data source when visible, plus completed output, review time, retries and elapsed time. Keep unreported values **unknown**. Other activity on the account can affect a delta.
- Start with **57 units of forecast effort for Codex for every 43 for Claude**. Include Sol’s dispatch, review, tests and integration in the 57. Keep sufficient remaining Codex capacity to finish the next review and commit before assigning new implementation. Use the pilot’s measured draw for the reserve. Until then, use short packets, batch source requests and inspect job handles locally.
- Compare each seat’s observed fraction consumed per accepted packet with its own headroom and reset. Never add the two providers’ tokens or dollar-equivalent counters. If one seat is likely to reach its reserve first, move an unopened packet or review duty that the other can safely own. Preserve independent grading, source approval and the single native target owner. Check active jobs by process/session receipt, without a new model call.
- On a hard quota, rate limit or billing warning, capture the provider’s reason and reset if given. Quarantine an ambiguous launch until its output and process are reconciled. Keep the other seat productive. Resume from the saved checkpoint after capacity returns. If both seats run out, report the exact resume action. No billing fallback, model substitution, automatic paid retries or credit purchases.
- After C2 and N8, replace the earlier unconstrained schedule with a subscription-paced forecast. For each seat, divide the estimated remaining comparable work by its observed accepted work per usable allowance window. Use the slower lane, include reset waits, and add only serial integration/study work that cannot overlap. Report a range and its assumptions. Update it after the first shared resolver and a real authorized actor pair.
