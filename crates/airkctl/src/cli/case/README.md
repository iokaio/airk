# Native case witness

`airk case run` reads a reviewed JSON case declaration on stdin and opens a
private recording session under a fresh window scope. On Windows the native
runner verifies the installed service, pins both files, checks the exact
executable in a suspended Job and sends the frozen fixture bytes to stdin.
Output is captured in private staging. The resident owner receives the run
ID and observed digests over the verified recording connection. Version 1
supports a single executable that takes `manuscript_docx` as its only
argument and writes its document on stdout. Platforms without that custody
return a typed refusal.

The [case witness contract](../../../../airk-core/src/workbench_records/CASE_WITNESS_CONTRACT.md)
owns the request semantics, limits, receipt and qualification.
