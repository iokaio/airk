# Native feedback

Run `airkctl feedback` from an interactive console or enter `/feedback`
in Workbench chat. Both show the public-visibility notice, tracker, exact
title and Markdown, and any secret redactions. Final confirmation uses a
fresh code. The native runner sends the reviewed Markdown on stdin to
GitHub CLI, with the release tracker pinned in the argument list.

### Duplicate-post protection

Before starting delivery, native feedback saves the review digest and
dispatch time in an owner-private record under the user's home. The same
record covers terminal, VS Code, and browser-helper submissions across processes. An identical
review dispatched in the past seven days requires a fresh duplicate-risk
confirmation after the warning and exact review. The VS Code owner binds
that confirmation to both the current review ID and digest.

In browser Workbench, open **Help and feedback** and choose **Open feedback form**. In browser Admin, open **Help**, choose **Report feedback or an issue** and select a project. The project helper returns the native form and filtered preview. Submit requests confirmation in the helper console. Type the displayed challenge there and press F8 to post, or press Esc to cancel. Use **Check status** for the result. A matching prior dispatch requires another explicit confirmation of the duplicate warning and exact review in that console.

### Offline fixture

`crates/airkctl/tests/fixtures/feedback_fake_gh.rs` records fixture arguments
and exact stdin and returns synthetic GitHub CLI results. Tests cover terminal
chat with an active turn, a new owner process using the same private state,
feedback after Close, and the retention deadline. Select these tests with
`cargo nextest run --profile ci -p airkctl -E 'test(feedback_)'`.
