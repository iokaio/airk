# Workbench changed-file review

This module parses bounded inputs to the service's `review_changes` read.
It accepts exact relative paths, Git unified diff sections and an editor's
staged and unstaged observations. It returns a sorted page of changed paths
and preserves rename and dirty-buffer metadata from the supplied input.
It never opens a path or applies the patch.

Use `airkctl tools call review_changes --index INDEX --args-file REQUEST.json`.
The request object has a `view` of `changes`, `impact` or `tests`, an optional
page `offset`, and an `input` object. For manual paths use
`{"format":"paths","text":"src/api.ts\nsrc/api_spec.ts"}`. For a Git diff use
`{"format":"diff","text":"…"}` with the original unified diff. The service
attaches full native observation envelopes and labels static test and impact
candidates. Each native read carries its own indexed revision and coverage.
Repeat the input with the returned `next_offset` to continue.

The revision-checked owner settings operation validates
`workbench.review.testPathPattern`. Each review result carries the effective
pattern. Complete and selected exports use the existing evidence export.
