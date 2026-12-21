# Calling AIRK

| To | Tool |
| --- | --- |
| Get oriented | `project_overview` with `brief=true` |
| See what you may read | `project_overview` with the `locations` focus |
| Find a name, phrase or ID | `search` |
| See what a change touches | `map_change` with a target or a description |
| Follow one link | `related_code` with the kind of link |
| Open lines, a section, slide or cells | `read_source` with the indexed path and the place |
| Reopen a citation | `read_source` with the issued `ref` |
| Recheck a citation | The read that issued it, with verification required |

`airk_help` gives the exact arguments. If a tool refuses a form shown here, or Help and the service name different releases, report the mismatch and follow the tool's own description.

- **Commands only.** `airk mcp call <tool> --in <location> --input <file>` has the same limit. Take the location from the user. `airk mcp describe <tool>` shows the arguments.
- **Direct commands see more.** `airk search`, `airk read`, `airk map` and `airk verify` use the user's own access and can show what is closed to you. Use them only if the user clearly gave you that access. Otherwise offer them: `airk read --ref <citation>` reopens, `airk verify <citation>` rechecks, `airk map --change <description>` maps a written change.
- **More results.** Continue a request only if the missing results matter.
- **Old or unknown index.** State the date or gap. `airk index refresh` covers the whole folder, so only the user decides to run it.
- **Changed source.** Read the current text once before you rely on the citation.
- **A missing tool.** Say so and use the others. Without `search` or `read_source`, list the questions that stay open.
- **No answer from AIRK.** Ask the user to run `airk service status`.
- **No AIRK at all.** Use only what the user supplied or told you to read for this task. Name it, and say that the rest is unchecked.
