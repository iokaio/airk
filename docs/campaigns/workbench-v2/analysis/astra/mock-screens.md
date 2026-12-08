# Walking a change through Workbench

> **The mocks this document refers to were removed on 1 December 2026.** The Workbench v2 mocks are now the single set in [`design/ui-mocks.md`](../../design/ui-mocks.md). The removed files remain in Git history at commit `77af87a80`. Links below to mock files no longer resolve.


Open [Home](../../design/ui-mocks.md) in a browser. These eight self-contained HTML files use fictional projects, indices, publications and receipts. Local links, expandable details and text fields are usable. Send, search and installation are illustrations. No page makes a network request, runs an agent or retains an edit.

## The walkthrough

| Screen | In the example | Where to go next | Hosts |
| --- | --- | --- | --- |
| [Home](../../design/ui-mocks.md) | Choose a role or resume the retry-limit review with two indices selected. A person can resume QA directly. | Any role, chat, settings or Help | Web + VS Code |
| [Architect · Frame a decision](../../design/ui-mocks.md) | Compare the queue and sender as candidate owners against a cited requirement. Keep restart behavior as an explicit assumption. | Open developer handoff | Web + VS Code |
| [Developer · Plan the change](../../design/ui-mocks.md) | Read the architect’s choice, inspect an indexed definition and candidate test, then see the later edit that makes the old publication insufficient. | Pass ordinary and restart checks to QA, or review with a CLI | Web + VS Code |
| [QA · Verify behavior](../../design/ui-mocks.md) | Inspect a completed foreground check and an incomplete restart observation. Draft a disposition with a missing check. | Return to development, prepare a chat turn or open writer review | Web + VS Code |
| [Writer · Check a claim](../../design/ui-mocks.md) | Separate the supported limit from the held restart claim. Preview the audience-facing copy and its selected citations. | Reopen the QA disposition | Web + VS Code |
| [Project chat](../../design/ui-mocks.md) | Read the previous turn, preview a skill and inspect the cited passage plus two trail rows for the next turn. See an omitted event and the CLI destination. | Return to QA or inspect agent settings | Web + VS Code, integrated sending capability-gated |
| [Help chat](../../design/ui-mocks.md) | Ask how to compare indices. A release-bound answer opens its topic. This screen starts with a fresh context. | Read the original topic or open the named setting | Web + VS Code, local lookup also works without a CLI |
| [Settings](../../design/ui-mocks.md) | Inspect two installed clients with different capabilities, skill origin/version, included roots/publications and session capture/retention. | Review mode, edit selection through the host, or return to the work item | Web + VS Code, actions filtered by actual authority |

The four views are shortcuts into the same item. In the example the requirement comes from the guide at P07, the initial code location from the engine at P18, and the two run observations from session B. The writer can tell which claim has support without assuming that an observed edit is already indexed. The chat page shows a separate optional turn. A person can complete the review without opening it.

## What the shared screens need from each host

| Interaction | Localhost web UI | VS Code |
| --- | --- | --- |
| Enter or resume | Enter via the authenticated Admin session. Expiry returns to sign-in and reconciles any in-flight outcome before offering an action again. | Open the Workbench view from the activity bar or redirected Explorer/Workbench command. Bind to the trusted window and its native helper. |
| Inspect a citation | Open a bounded read-only source or document excerpt at its original location, with revision and live-check state. Offer an explicit download/export. | Use the same detail view. Offer opening the editor at a verified source range. If the file has moved, show the recorded location and verification result. |
| Review actions | The service verifies A2, reviewed mutations and original request identity. Browser code cannot spawn an executable or read arbitrary local files. | The W4/window lease and I2 adapter carry evidence and reviewed intent. The webview uses typed host messages for editor actions. |
| Choose a CLI | A separately approved native user-session launch operation would attach a qualified, finite conversation. Show its permissions, destination and cost mode before first send. | Use the same admitted operation and capability information. A terminal handoff is explicit and labeled. Closing a window cannot leave an unowned child. |
| Inspect detailed data | Shared components expose the original full receipt, selected subset and download/copy controls. Source opening and clipboard use browser capabilities. | Same receipt and copy choices. Use native clipboard/editor adapters where available. |

The navigation, layouts, focus order, forms, filters and selected/complete receipt renderer belong in `packages/ui`. Ship this same versioned route tree in Admin and the extension bundle. Separate host ports translate intents into I3 or I2/I1, preserve native readiness and check leases. Components take typed results and capabilities. Keep permission checks in the native owners. Current Explorer management, Workbench plan editing and automatic migration of old entry points need their own parity inventory before old views close. [Shared port](../../../../../packages/ui/src/apiPort.ts) · [Admin admission](../../../../product/setup/admin-pages.md) · [UI unification plan](../../../../history/superseded/ui-review-unification-plan.md)

## States to qualify in working clients

- **Narrow panel.** The two-column layouts reflow with the inspector beneath the main content. A keyboard user can skip navigation, open a citation, check why a row was omitted and return to the draft. Keep the source labels visible in high contrast, at 200% zoom and without relying on color.
- **Connection changes.** No selection opens the picker. Service offline preserves permitted local drafts. A replaced index or expired grant preserves the original reference, disables the pending send and offers a fresh selection. Partial coverage displays each unavailable member.
- **A CLI that cannot integrate.** Keep evidence, role checklists and local Help available. A manual-only mode offers the visible text for copy. Permission prompts, cancellation, disconnect, timeout and an unacknowledged send each need a distinct mode in a real adapter.
- **Capture and Help.** An empty trail distinguishes capture off, unsupported hooks, expired data and zero observed events. Help with a stale package identifies its release mismatch and opens exact bundled topics. These mocks show selected example states. Functional and platform qualification require production transports. [Acceptance plan](summary.md#delivery-and-stop-conditions)

## Review of this proposal

At baseline `048358b60`, all eight HTML pages loaded in Orca’s browser at 375 px and 1100 px. Each switched between one and two content columns without horizontal overflow. Local links, document fragments, page structure and absence of external resources passed the scoped checks. These observations cover static prototypes. Native transport, installed CLI and VS Code behavior await implementation and qualification.

Two broad checks found baseline issues outside this folder. The repository check stopped at a missing historical artifact linked by `docs/history/campaigns/arbiter/back-to-rust.md`, and `cargo fmt --all -- --check` reported existing Rust formatting differences. Clippy and workspace tests were not run for this design-only change. The source manifests and public descriptions identify candidate 1.8.213. The top-level and extension README gate summaries predate the ledger’s later 35/35 Cargo fixture result. The [ledger](../../../../history/campaigns/bearing/ledger.md) supplies the evidence used here.
