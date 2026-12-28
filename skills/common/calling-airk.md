# Calling AIRK

| Task | Tool |
| --- | --- |
| Start | `project_overview` with `brief=true` |
| Check access | `project_overview` with the `locations` focus |
| Find a name, phrase or ID | `search` |
| Trace a change | `map_change` with a target or description |
| Follow a link | `related_code` with the link kind |
| Read lines, a section, slide or cells | `read_source` with the indexed path and location |
| Reopen a citation | `read_source` with its `ref` |
| Verify a citation | Repeat the original read with verification required |

For arguments, see `airk_help`. Report mismatches and follow the live tool description.

- **CLI.** `airk mcp call <tool> --in <location> --input <file>` keeps the same limits. Use the user's chosen location. See `airk mcp describe <tool>`.
- **Direct commands.** `airk search`, `airk read`, `airk map` and `airk verify` can reveal more. Use these only if the user granted you that access. Otherwise suggest `airk read --ref <citation>`, `airk verify <citation>` or `airk map --change <description>`.
- **Search.** Use typed fields or `expr` (Preview) for the user's expression. Page only as needed.
- **Old or unknown index.** Report the date or gap. Only the user decides on `airk index refresh` for the whole folder.
- **Changed source.** Reread before citing.
- **Missing tool.** If you see “AIRK is not currently available”, call the tool once to connect. Otherwise report the gap and use other tools. Without `search` or `read_source`, list open questions.
- **Partial group results.** State what's missing and report all returned limits.
- **Saves.** Follow AIRK's retry hint. If a save cuts off an HTTP reply, discard it and start a fresh read in the same session.
- **No response.** Ask the user to run `airk service status`.
- **No AIRK.** Use only material the user supplied or told you to read for this task. Name it and flag the rest as unchecked.
