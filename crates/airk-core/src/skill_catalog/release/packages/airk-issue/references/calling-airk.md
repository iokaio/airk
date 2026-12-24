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

`airk_help` gives arguments. Report any mismatch and follow the live tool description.

- **Commands only.** `airk mcp call <tool> --in <location> --input <file>` has the same limit. Use the location supplied by the user. `airk mcp describe <tool>` lists arguments.
- **Direct commands see more.** `airk search`, `airk read`, `airk map` and `airk verify` use the user's wider access. Only use them with explicit permission. Otherwise offer them: `airk read --ref <citation>`, `airk verify <citation>`, `airk map --change <description>`.
- **Search.** Use typed fields. For a person's expression, use `expr` (Preview).
- **More results.** Continue only if more results matter.
- **Old or unknown index.** Report the date or gap. Only the user decides on a whole-folder `airk index refresh`.
- **Changed source.** Reread the source before relying on a citation.
- **A missing tool.** If a route or connect tool says AIRK is not currently available, call it once to connect, then use AIRK’s tools. Report gaps and use the rest. Without `search` or `read_source`, list open questions.
- **No answer from AIRK.** Ask the user to run `airk service status`.
- **No AIRK at all.** If no tool connects, use only what the user supplied or told you to read for this task. Name it and flag unchecked gaps.
