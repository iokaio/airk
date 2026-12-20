---
name: airk-tools
description: Use AIRK retrieval tools to locate and cite indexed code or documents in the granted scope.
---

# AIRK tools

If the task gives you the exact file and lines you need, read them directly. Otherwise select a read according to the kind of evidence you need.

- Use `find_code` with `query` for a name or phrase. Set `kind` to `definition`, `uses`, or `text` to search one kind of match. Narrow to a folder with `path`.
- Use `related_code` with `target` for a path, line, or symbol, or use `change` to describe the intended change. Inspect each result's role and basis before treating it as a caller, a configuration reference, or a test.
- Use `read_document` for text at an exact indexed path. Supply a section, slide, table row, sheet, or phrase when known. To read a spreadsheet requirement, give its ID as `phrase` and the column as `header`. If the reply lists candidates, choose one and read its range. Follow the returned continuation when the missing text matters to the task.
- In the terminal, use `airk search` for passages, `airk symbol` for declarations, `airk refs` for written references, `airk files` to locate files, `airk outline` for structure, and `airk read` for cited ranges. Use `airk_help` or the command's help for current arguments.

Keep the originating index, path, location, and publication with each citation. Follow the original publication token for a cited read. If the service refuses that token because the source changed, find a fresh citation.

Work inside the granted scope. If the service reports `scope_required`, relay the remedy to the user. If a reply reports omissions, narrow the request or follow its continuation. Retry only when the service returns a typed retry and the original outcome is known.
