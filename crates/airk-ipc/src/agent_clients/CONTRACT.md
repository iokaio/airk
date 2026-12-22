# Settings files of agent clients

Owner: `airk_ipc::agent_clients`. This module reads and writes AIRK's own entry
in the settings of an agent client, and nothing else there.

Boundaries (owner, 21 December 2026):

- A file is read or written only when the user installs, removes or tests a
  connection, or asks for its status. AIRK does not watch these files and does
  not repair them by itself.
- AIRK starts no agent program and talks to none. A command of a vendor is text
  that the user copies.
- Nothing about a client is stored: no list, no session, no last contact.
- Nothing that is not AIRK's entry appears in a report, a log or an error. A
  parser names a position, never the text there.

An entry carries only the loopback endpoint URL and, when one is configured,
the `X-AIRK-Scope` header. The scope says where the client starts to search. It
gives no access. HTTP entries are recognized by the URL plus an AIRK server key
or a legacy AIRK credential marker. Entries still carrying `Authorization`,
`headersHelper`, `http_headers_helper` or `bearer_token_env_var` are reported as
`https_unknown_connection`; a repair or connect strips those fields (and an
unreferenced VS Code token input) and keeps every other field. The header
`X-AIRK-Response-Mode` of an older AIRK has no reader left. An entry with it is
still AIRK's, and a repair or connect removes it. The hand-reviewed
`fixtures/split/agents/config_cases.json` pins these rules for this module and
for the extension's removal-only recognizer
(`packages/vscode/src/airkctl/agents/recognizer.ts`).

The types are in `airk_core::agent_clients`; this module has the behavior.

Connect writes no hook. `airk agents hooks remove-all` removes the entries of an
older AIRK through the same file writer.

## Clients and files

| Client | User file | Moved by | Entry |
|---|---|---|---|
| Codex | `~/.codex/config.toml` | `CODEX_HOME` | `mcp_servers.<key>`: `url`, `tool_timeout_sec`, `http_headers` |
| Claude Code | `~/.claude.json` | `CLAUDE_CONFIG_DIR` | `mcpServers.<key>`: `type`, `url`, `headers` |
| VS Code | `<user data>/User/mcp.json` | `VSCODE_PORTABLE` | `servers.<key>`: `type`, `url`, `headers` |
| Copilot CLI | `~/.copilot/mcp-config.json` | `COPILOT_HOME` | `mcpServers.<key>`: `type`, `url`, `tools`, `headers` |
| Grok CLI | `~/.grok/config.toml` | | `mcp_servers.<key>`: `url`, `headers` |
| Antigravity | `~/.gemini/config/mcp_config.json` | | `mcpServers.<key>`: `serverUrl`, `headers` |

A variable that moves the client's folder decides alone, because the client
then reads only that file. Codex (`.codex/config.toml`), Claude Code
(`.mcp.json`) and VS Code (`.vscode/mcp.json`) also have a project file.
No version of a client is marked as tested. Every answer says that AIRK did not
see the client use the entry.

## Reviewed change (`setup`)

`preview` reads the file and shows the place, AIRK's entry before and after, the
default search location with how many of its folders agents may read, and
AIRK's entries elsewhere. `apply` takes the request ID of that review.

- A value is shown only when AIRK would write it in that field: the transport,
  the loopback address, `tools` with `*`, the tool timeout, the switch for the
  entry, a command that is an AIRK program and the scope header. Every other
  value is `(not shown)`, also in a field that AIRK knows.
- A command entry is AIRK's only when its command is an AIRK program (`airk`,
  `airkctl`, `airk-mcp`, `airk-launcher`). The name of the entry proves nothing.
  Connect refuses such a file (`client_entry_foreign`), and the user gets the
  text to paste. The extension's removal-only recognizer still goes by the name.
- The request ID holds an expiry of one hour and a digest over the account and
  everything shown, plus the complete entries before and after. It does not
  cover the rest of the file, because some clients rewrite their file all the
  time. `apply` makes the change in the text that is there at that moment.
- One entry of AIRK is updated and keeps its key. Several are never guessed
  among: connect refuses, and disconnect shows and removes every one.
- In TOML, connect puts one blank line before its table when there is none.
  Disconnect leaves that line, because it may be the user's own.
- A default location that agents may not read at all is refused. Partial
  coverage is a warning. Neither changes what agents may read.
- After the user agreed in a terminal, the address, the default search location
  and what agents may read are looked up again. A difference from the review
  refuses the change. The version of the service is not part of a review, because
  an identical entry is identical. The expiry is not looked at a second time.
- `outside` compares the text around AIRK's entry before and after the edit, byte
  by byte. Only spaces, blank lines and the comma directly beside the entry may
  differ. A comment beside the entry or behind one of its TOML fields stays. A
  comment inside a value of a TOML field refuses the change. Of the VS Code
  inputs, only the one that AIRK's own entry names is AIRK's.
- Both parsers limit the depth and the number of values (100 000). A larger file
  is `client_file_unreadable`.
- An entry that the user turned off in the client stays off, with a warning.
- User folders are never created. Folders of a project file are.

| Code | Meaning |
|---|---|
| `client_settings_unavailable` | the account's folder or the moving variable is unusable |
| `client_project_unsupported`, `invalid_request_id` | the request can never mean anything |
| `client_file_unreadable`, `client_folder_missing` | the file cannot be read or judged, or the client has no folder yet |
| `client_entry_ambiguous`, `client_entry_foreign`, `client_entry_unsupported` | several entries, a server `airk` of someone else, a form AIRK does not edit |
| `default_unusable` | agents may read no folder of the default |
| `review_changed`, `review_expired` | review again |
| `client_change_unfinished` | a file of another change stands beside the settings |
| `client_edit_refused` | the file cannot be exchanged safely; `airk mcp config` prints the text to paste |
| `client_file_changed` (retryable) | another program saved at the same moment; its version stands |
| `client_edit_outcome_unknown` | compare the files that the message names |

## Connection test (`check`)

`ClientSettings::check` tests a connection the way the client uses it. The
report is `airk_core::agent_clients::check::ConnectionReport`: always the five
stages, in their order. The first stage that does not pass ends the test, and
the later ones are `skipped` with `not_reached`.

| Stage | Passed | Failed | Not testable |
|---|---|---|---|
| `service` | `service_running` | what the caller found: `service_stopped`, `service_start_failed`, `setup_unfinished`, `service_not_running`, `service_unanswered`, `service_incompatible` | |
| `endpoint` | `endpoint_matched` | `client_file_unreadable`, `client_entry_missing`, `client_entry_ambiguous`, `client_entry_disabled`, `client_entry_outdated`, `endpoint_mismatch`, `endpoint_foreign`, `endpoint_unanswered`, `endpoint_tools_missing` | |
| `access` | `default_available`, `default_partial` | `default_unavailable` | `client_hides_tools`, `default_not_set`, `read_failed` |
| `index` | `index_ready`, `index_partial`, `index_outdated`, `index_unverified` | `index_missing`, `index_pending`, `index_unreadable` | |
| `retrieval` | `citation_read`, `citation_located` | `read_failed`, `citation_failed` | `no_citation` |

- **It asks as the client.** The address and the scope come from AIRK's entry in
  the client's file. The address is compared with the one of the running
  service, and the listener's account is checked, before the first byte. The
  test uses `/mcp` and no other route, and never the owner's rights to get a
  better answer. The caller's `cause` may ask as the owner, but only about a
  folder that `/mcp` itself named as one without evidence, and it only chooses
  between `index_missing`, `index_pending` and `index_unreadable`.
- **It changes nothing.** It starts no service, writes no file, changes no
  access and tries no other scope. A folder that is off for agents and a default
  that no longer exists have one answer, because `/mcp` has one. The answer
  names neither.
- **Tools.** The address must offer `project_overview` and `read_source`, the two
  tools that the test calls. A documented setting of the client that keeps one of
  them from it ends the test as `client_hides_tools` and is named: `enabled_tools`
  and `disabled_tools` of Codex, `enabledTools` and `disabledTools` of
  Antigravity, `tools` of the Copilot CLI, which offers no tool without that
  list. AIRK knows of no such setting in the entries of the other clients. An
  unknown field is no reason, because the report never speaks for the client.
- **Index.** `index_ready` says that AIRK knows of no change since the index was
  made, not that the index holds every saved file. A gap that names files left
  out gives `index_partial`, also when the files have a format that AIRK does not
  read. When agents may not know the number of such files, the text says only
  that the index may leave out some.
- **Retrieval.** `project_overview` cites places, and `read_source` opens one by
  its path and place. Places with lines are tried first. At most three citations
  of different source roots are tried, and the revision must be the publication
  that the overview named. What the result proves depends on the reply:
  - `citation_read`: the location, the content hash of the file and the revision
    are those of the citation. The report names the lines that came back, which
    can be fewer than the cited ones.
  - `citation_located`: a document reply has the path, the revision and the place
    in the document, and neither its source root nor a hash. The report says only
    that AIRK opened a place with this path in that index. An outline does not
    establish that the cited passage was read.
- **Limits.** One deadline of 45 seconds for the whole test, from the start of the
  command. It covers the search for the service, every question to it and the
  child that reads the state of a stopped one, which is ended and reaped. The
  owner's `cause` is left out when its time does not fit. The stage that the
  deadline ended says so. A listener that accepts and says nothing for ten seconds is
  `endpoint_unanswered`. A reply is at most 1 MiB with a head of 16 KiB. A declared content length and the sum of declared chunk lengths have the same 1 MiB bound. No
  redirect is followed, and no text of an unknown listener is shown.

`airk mcp test` shows the report. Nothing of it is stored.

## Writer (`writer`, `native`)

Decision 190 of 21 December 2026 replaces the retained records of edits
(Decision 172, the copies of Decision 171 and the D8 protocol). `io::edit_file`
is the only way to change a settings file. Reading uses the same way to open it.

1. An explicit project folder is resolved once per operation. The review names
   the resolved folder in text and as `project_folder` in JSON. Applying a
   review resolves the requested folder again and checks the resolved target
   against the review. Every component below the resolved project and every
   component of a user settings path is opened without following links. Missing
   project settings folders are made relative to the held parent, inside the
   resolved project.
2. The file must be a regular file of this account without a second name. This is
   known before the first byte is read, and opening never waits, also not for a
   FIFO. An edit also refuses a named stream, an access control list (Unix), the
   read-only mark, more than 1 MiB and text that is not UTF-8.
3. AIRK makes `<settings file>.airk-new` beside it, which must not exist, and
   keeps the identity of that file. On Windows it is private until the exchange,
   which gives it the access of the old file. On Unix it must have exactly the
   mode, the group and no more access list than the old file before any text goes
   into it. The complete text is written and flushed, and the folder is flushed.
4. Everything is looked at again. The live file must have the identity, text and
   access of step 2, and AIRK's file the identity and text of step 3.
5. One native exchange puts the new file in place: `ReplaceFileW` on Windows,
   `renameat2(RENAME_EXCHANGE)` on Linux, `renameatx_np(RENAME_SWAP)` on macOS.
   On Windows the old file gets the name `<settings file>.airk-old`. A new
   settings file gets its name only while no other file has it. The settings file
   is never written in place and never started empty.
6. Both files are looked at again. Only a live file with the identity and text of
   AIRK's own file proves the change. Any other live file proves nothing about the
   old one, also when it has the same bytes: the old file stays, and the answer is
   `OutcomeUnknown`.
7. When the file that came out is not the one of step 2, another program saved in
   that moment. A second exchange puts its version back, and the answer is
   `Changed`.
8. The new file must have the access of the old one. Otherwise someone changed it
   at that moment: the old file goes back, and the change is refused. On Windows
   the changed access stays, because the exchange carries it over.
9. The folder is flushed. When that fails, the old file stays, and the answer is
   `OutcomeUnknown`. A file system without this flush is no failure. Then the old
   file is removed, when its identity and its bytes are still those of step 2.

A sharing violation is tried again for two seconds. After that the change is
refused.

**After an incomplete exchange** one function, `Staged::settle`, looks at the live
name and at both names of the edit. It serves the first and the second exchange.
Windows documents error 1177, after which the settings have the name of the
displaced file. The version that the edit must not lose gets its name back only
when no file has that name. When only AIRK's own file is left beside the settings,
it is removed. In every other case all files stay, and the message names each.

**Two fixed names.** A file `.airk-new` or `.airk-old` beside the settings belongs
to a change that is running or was interrupted. A preview and a change look at
these two names only. While one exists, AIRK changes nothing, removes nothing and
does not say which file is older. The user compares the files, keeps one, deletes
the other and tries again. An edit that ends normally leaves neither.

No rule about who else may write in the folder is needed. Whoever can exchange
AIRK's private file can already exchange the settings file itself, and steps 4, 6,
7 and 8 notice a version that is not the expected one. So Connect works in a
shared Windows project folder with ordinary inherited Modify grants, for every
client with a project file and without naming a group (from Decision 171).

Limits:

- Unix has no removal that is bound to an open file. Another process of this
  account could exchange the file between the last comparison and the removal.
- Windows replaces a file with the name `.airk-old` that another program makes
  between AIRK's look at that name and the exchange.
- A folder whose access list gives other accounts access to every new file (a
  POSIX default ACL) refuses an edit of a file without such a list.
- Links in user settings paths and below a resolved project are refused for reading too.
- Extended attributes of macOS are not copied. A move of the folder during a
  change is refused only on Windows.

In a test build the locations of the clients come only from the test
(`UserEnv::of_process`): one private home, and every other folder inside it. A
`CODEX_HOME` or a similar variable of the person who runs the tests makes the
whole environment empty.

The archives `.airk/agent-edits` that AIRK 1.9 made stay on disk. AIRK does not
read, move or delete them. They stay out of every index: see the
[source policy contract](../../../airk-core/src/source_policy/CONTRACT.md).

| Guarantee | Test in `agent_clients` |
|---|---|
| Access stays in a shared Windows folder, for each project client | `writer::a_shared_folder_keeps_every_grant`, `setup::a_shared_project_folder_works_for_every_client_that_has_project_settings` |
| No one else gets access on Unix | `writer::the_new_file_has_the_access_of_the_old_one`, `a_default_access_list_of_the_folder_lets_no_one_else_in` |
| Other entries, comments, unknown keys and line endings stay | `setup::only_the_entry_of_airk_changes`, `outside::tests` |
| The path cannot be substituted, and opening never waits | `writer::a_link_is_never_followed`, `a_linked_project_folder_never_gets_a_folder_or_a_file`, `a_fifo_is_refused_at_once`, `setup::a_project_folder_gets_the_entry_and_a_linked_folder_is_refused` |
| Only AIRK's own file proves a change | `writer::another_file_in_the_place_of_airk_s_own_keeps_the_original`, `a_missing_file_after_the_swap_keeps_the_original`, `a_late_second_name_is_never_separated_silently` |
| A save of another program is kept | `writer::a_save_before_the_swap_is_kept`, `a_save_at_the_moment_of_the_swap_is_put_back`, `two_saves_during_one_change_are_both_kept` |
| Errors 1176 and 1177, also with a save in the same moment | `writer::a_swap_that_stops_halfway_gives_the_settings_their_name_back`, `a_save_during_a_swap_that_stops_halfway_loses_nothing` |
| An interrupted write and a failed flush | `writer::an_interrupted_write_of_the_new_text_leaves_nothing`, `a_failed_flush_of_the_folder_keeps_the_original` |
| A file of another change stops everything | `writer::a_file_of_another_change_stops_every_change`, `a_second_change_never_uses_the_file_of_the_first`, `setup::a_file_of_another_change_stops_the_review_and_the_change` |
| Test builds never reach the account | `locations::a_test_build_takes_locations_only_from_the_test` |

## Codex tool timeout (final plan 12.4, step L2, 22 November 2026)

Codex cuts a tool call off after 60 s by default (`tool_timeout_sec`). A
connected Codex table carries `tool_timeout_sec = 125` after its `url`
(Answer's 600 s plus 5 s for delivery, `CODEX_TOOL_TIMEOUT_SEC`). Repair sets
it when the entry has none or a smaller value, and keeps a larger one the user
chose. `agents repair` also selects an otherwise healthy (`Class::Ok`) Codex
entry whose timeout is missing or below 125 (`codex_timeout_short`), edits only
that field, and reports `"toolTimeoutSec": 125` on its action; entries that are
healthy and already at 125 or more see no edit attempt. The shared
`fixtures/split/agents/config_cases.json` connect and repair expectations
include it; recognition and removal are unchanged.

## Compatibility rows kept by local trust plan B (23 November 2026, change-log entry 68)

| Duty | Surviving owner | Test |
|---|---|---|
| Recognise a pre-U110 entry carrying `Authorization: Bearer …`, `headersHelper`, `http_headers_helper` or `bearer_token_env_var` (including the retired `airk agents credential` and `airk runtime http-credential` helper forms) as `https_unknown_connection`, and let `repair` strip those fields | this module (`recognize`, `classify`, `edit`) | `agent_clients::tests` (the config cases fixture) |
| The same recognition in the extension's removal-only sweep | `packages/vscode/src/airkctl/agents/recognizer.ts` | `packages/vscode` `airkctlAgents` tests |
| A pre-U110 VS Code entry whose `Bearer ${input:airkToken_<id>}` runs `airk.httpCredential` | `packages/vscode/src/airkctl/agents/index.ts` `inputCredential`: validates the old input and answers the fixed placeholder `airk-local-session`; nothing is read or issued and the endpoint strips the header | `airkctlAgents.test.ts` "credential input and the endpoint URL are strict" |

`airk agents credential`, `info`, `verify`, `revoke`, `launch` and
`default`, and `agents list --connection-id`, are removed; an old helper
command that still names them fails, and `agents repair` (or the extension's
Reconnect) rewrites the entry to the URL-only form.

## Plain-HTTP endpoints (23 November 2026, local trust plan C, change-log entry 71)

- `connect` and `repair` write only `http://127.0.0.1:<port>/mcp`
  (`recognize::current_url`); `admin url` prints an `http://` launch URL.
- `recognize::http_url` accepts that form and the `https://127.0.0.1:<port>/mcp`
  form an HTTPS build wrote (`recognize::legacy_url`). A legacy entry is still
  AIRK's by the same key/marker rules and is always `https_endpoint_mismatch`
  (after stale credential fields, which still come first), whatever the live
  endpoint is; `repair` rewrites it to the live endpoint. The class and
  transport wire names (`https_*`, `"https"`) are unchanged identifiers.
- `HttpsTrustMissing` (`https_trust_missing`) and the `trust_installed`
  observation are removed; there is no trust to observe. The I2 schema and
  TypeScript are regenerated.

| Compatibility row | Owner | Test |
|---|---|---|
| Recognise an `https://127.0.0.1:<port>/mcp` entry as a legacy AIRK entry, classify it `https_endpoint_mismatch` and let `repair` rewrite it to the current `http://` endpoint | `recognize`, `classify`, `edit` | `agent_clients::tests` (config cases "an https entry from an HTTPS build …"), `airk-cli` `tools` `airkctl_agents_connect_list_repair_remove_on_a_live_service` |

## Signed-in browser reviews

Admin uses the same client-file editor and connection check as `airk mcp`.
Its preview binds the entire current file, verified address, requested
client, action and default, and exact resulting AIRK entry. An unrelated
change between review and apply therefore requires another browser review.
The browser response contains only AIRK`s entry. Session checks also run
after staging and before each publication attempt. The connection check
has one deadline and is cancellable by the owning browser session.

## Personal skills

This module does not edit skills. The `airk skills` commands and the signed-in
Admin page install, update and remove them through `airk_ipc::personal_skills`.
See "Personal skills" in the [`airk-ipc` contract](../../CONTRACT.md).
Connecting, repairing and removing a client change no skill.
