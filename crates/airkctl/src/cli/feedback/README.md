# Native feedback

Run `airkctl feedback` from an interactive console or enter `/feedback`
in Workbench chat. Both show the public-visibility notice, tracker, exact
title and Markdown, and any secret redactions. Final confirmation uses a
fresh code. The native runner sends the reviewed Markdown on stdin to
GitHub CLI, with the release tracker pinned in the argument list.

### Duplicate-post protection

Before starting delivery, native feedback saves the review digest and
dispatch time in an owner-private record under the user's home. The same
record covers the terminal and VS Code paths across processes. An identical
review dispatched in the past seven days requires a fresh duplicate-risk
confirmation after the warning and exact review. The VS Code owner binds
that confirmation to both the current review ID and digest. A browser helper
needs an approved interactive binding before exposing the shared path.

### Offline fixture

`crates/airkctl/tests/fixtures/feedback_fake_gh.rs` records fixture arguments
and exact stdin and returns synthetic GitHub CLI results. Tests cover terminal
chat with an active turn, a new owner process using the same private state,
feedback after Close, and the retention deadline. Select these tests with
`cargo nextest run --profile ci -p airkctl -E 'test(feedback_)'`.
