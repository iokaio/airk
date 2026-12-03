# Native feedback

Run `airkctl feedback` from an interactive console. The native form takes a public title and report fields, prepares the exact Markdown and optional product diagnostics, and prompts for a separate Submit confirmation. GitHub CLI receives the reviewed Markdown through standard input. The release tracker and all issue links come from the native form owner.

## Client integration

- VS Code panel owner (Copilot) renders the native form fields, redaction list, exact Markdown/title, immutable destination and public notice. Add private panel-owner request and result frames generated from their Rust owner. Bind interactive Submit to that live panel and exact reviewed revision. Add panel-owner loss and forged or repeated frame cases.
- Browser owner (wb-browser) adds the project Workbench form and typed relay frames through the registered decision 20 helper. The helper owns the current review and requires its own interactive Submit over the shown exact bytes. Project HTTP can stage or request that review. The helper custody and native confirmation tests must prove zero gh starts for forged same-account HTTP, wrong project, helper replacement and replay.
- Terminal chat owner (wb-cli) adds a /feedback entry to the existing live console composer and invokes its native feedback flow. Preserve the chat draft and agent session. Treat slash commands in paste and agent output as data.

The host owners add their respective private confirmation adapters. The standalone command's confirmation is local to its console. All three use the shared crate-native form model and the one native tracker pin.

## Fixture

The fixture executable in `tests/fixtures/feedback_fake_gh.rs` records synthetic argv and stdin under a disposable working folder and simulates GitHub CLI results without a network client. The live-chat case exercises the slash command and form against that executable with a fixture console and an active turn snapshot. The scoped Nextest filter is `test(feedback_)`.
