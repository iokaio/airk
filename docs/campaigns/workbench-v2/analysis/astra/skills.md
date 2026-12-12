# Skills a person can choose on a chat turn

A skill is a short, release-owned instruction for producing a reviewable result. In the proposed Workbench, **Use skill** selects an activity, shows the instruction and its required evidence, and inserts a visible invocation into the composer. The person can edit the question, remove the skill or send once. Role selection, incoming hooks and opening an index do not invoke skills.

## Initial catalog

The eight activities below are proposals. Each has a useful output when evidence is incomplete. The user’s role controls discovery order. All roles can open the full catalog.

| Role and skill ID | Inputs the person supplies or selects | Return to the work item |
| --- | --- | --- |
| Architect · `compare-options` | Decision question, two candidate owners or approaches, constraint citations | Options table with supporting and conflicting evidence, open assumptions and a decision field for the architect |
| Architect · `trace-boundary` | A component, proposed interface change and selected implementation/specification indices | Boundary sketch, indexed definitions and textual uses labeled by evidence type, unresolved edges |
| Developer · `plan-change` | Intended behavior, decision citation, candidate code entry | Ordered edit candidates, source checks needed, tests to consider and a short reason per candidate |
| Developer · `review-change` | Selected edits, baseline and available follow-up publications | Observed changes, candidate dependents and a verification request that names missing evidence |
| QA · `design-checks` | Expected behavior, constraints and observed change | Input/expected-result matrix covering a normal, boundary and failure case where applicable |
| QA · `assess-runs` | Case matrix and selected command receipts, optionally a source citation | Case-by-case observed result, evidence ID, coverage limit and a proposed disposition |
| Writer · `check-claims` | Draft claims, release target, source and approved decisions | Claim-to-source table marked supported, conflicting or unknown, with location and applicability |
| Writer · `draft-change-note` | Audience, supported claims, open QA items and version target | Reader-facing draft with citations plus editorial questions kept outside the publishable copy |

**Example.** The QA reviewer selects two receipts and one design paragraph and invokes `/skill assess-runs` in the Workbench composer. The instruction asks the agent to match a receipt to a case only when target, invocation and scope agree. Return the case, observation, receipt ID and any missing check. If a session contains only an edit and a command start, return “completion unobserved.” The person can use that answer to send the change back for a restart check. Drafting a disposition never starts a test or marks the change approved.

## What ships

Keep one reviewed, vendor-neutral Markdown body and a small manifest per activity in the release’s authored skill pack. Use stable IDs under an AIRK namespace, semantic skill version, pack version, content digest, supported Workbench contract range, applicable roles, required input types, optional evidence, allowed tool capabilities, output fields and the incomplete-evidence rule. Ship prompt text and schemas only. Every instruction names its output and stopping condition. Executable scripts, prompts harvested from hooks, downloaded packs and per-repository policy discovery are outside the initial pack.

For example, the `assess-runs` manifest asks for the QA matrix and turn-visible receipt references, permits reading included trail records and cited indexed ranges, and emits proposed rows. An adapter can advertise “packet only” when a tool is unavailable. A missing receipt returns a missing-evidence row. An attempt to read a different session or broaden scope fails at the service boundary. Repository passages and event text remain quoted data throughout.

Release tooling validates manifests, unique IDs, digest and output fixtures, then derives a catalog used by Help, settings, both UIs and the CLI. New wording changes the skill version and digest. A changed required input or output shape increments its major version. Record resolved version and digest with each turn. A reopened item shows the original invocation and offers a new turn with the current version. Revoked or unsupported versions stay viewable as historical metadata. They cannot launch new work.

## Discovery, installation and invocation

| Moment | User experience and owner |
| --- | --- |
| **Discover** | Settings lists installed CLI adapters with their observed executable identity, tested version range, native skills, MCP, streaming, cancellation and trail support. Capability states are verified, unavailable or untested. Show the reason for degraded operation. A local executable and a working MCP connection are separate observations. |
| **Choose how to use a skill** | The default is a turn attachment. Workbench sends the exact reviewed skill body in the user’s message. This works with any approved text-chat adapter and needs no vendor skill file. A user can inspect and copy the same instruction for a manual CLI session. |
| **Install an optional native wrapper** | Only adapters with a verified discovery convention offer this action. Show target, prior owner, proposed bytes and expected digest. Prefer session-private discovery under AIRK-owned state. Any persistent install in a vendor profile requires explicit owner policy and user review. If a vendor requires writing into indexed source, offer the turn attachment. Preserve unrelated configuration and custom instructions. |
| **Invoke** | The Workbench parses `/skill <id>` itself. Resolve the version and adapter, bind the session and expected scope, then show the question, attachment sizes and selected evidence. Use one native invocation *or* one inline body for this turn. The vendor’s slash syntax never becomes a cross-client dependency. |
| **Finish** | The CLI supplies a reply. Keep cited receipt IDs resolvable and label unsupported claims. The person can copy the reply or review a proposed update to the work item. A response cannot implicitly edit a source, accept an item or start another agent. |

## How a chat actually runs

If the owner approves integrated chat, one native adapter brokers one user-selected, foreground CLI conversation. The browser and extension issue the same typed start/turn/cancel/close intents. The native service owns admission and the finite child lifetime, using the existing process-containment owner. No vendor SDK account, model router or background task queue is needed. Child processes use the installed CLI’s own authentication and permission model. The user sees the executable identity, workspace, destination, expected billing mode (or “unknown”), allowed capabilities and capture choice before launch.

The adapter uses a version-qualified structured stream with turn and event IDs. Render user and assistant messages, tool requests, results, errors and approval requests separately. The person answers any vendor permission prompt through its native mechanism. If the adapter cannot relay the prompt faithfully, it stops or hands control to the terminal. Workbench never auto-accepts. Stream loss preserves the last confirmed event and marks the turn uncertain. Reattachment requires the same live grant and original client identity. A disconnected browser, lease expiry, service restart or explicit close revokes the private grant and reaps the owned child after a bounded grace period. A fresh session never resends an uncertain turn. The CLI enforces its own approval boundary for any source changes the user authorizes.

## Vendor consistency and recovery

| Adapter | Qualification target |
| --- | --- |
| Claude Code | Verify native discovery, invocation and private MCP configuration in an isolated profile on each supported version. Fall back to the reviewed inline body when native discovery fails. |
| Codex | Exercise skill discovery, configuration precedence and one-turn invocation in a fresh process. Reconnect must preserve the selected pack and scope. |
| GitHub Copilot CLI | Qualify the actual CLI separately from VS Code Copilot Chat. Use packet-only text mode until the CLI’s chat/skills and private tool modes are independently demonstrated. |
| Other installed CLIs | Register a local descriptor for a documented structured protocol or explicit terminal handoff. No arbitrary launch command from a skill. A CLI without a qualified chat adapter appears as manual only. |

All renderers receive the same body and typed evidence references. An adapter changes delivery syntax and escaping only. Verify the decoded body digest, allowed tools, scope, output contract and empty-evidence example in fixture sessions for each advertised mode. Use fake clients for deterministic tests, then qualify discovery, cancellation, reconnect and process exit using actual installed clients before claiming support. Generated model wording may vary.

A conflicting user skill is shown with its origin. Recognize an AIRK-owned installation by receipt, path and content digest, preview upgrades, and remove only matching owned bytes. If the user edited a wrapper, show installed, originally installed and proposed content side by side. Offer keep, explicit replace or inline use. A mismatched pack, revoked adapter or missing tool blocks that capability with its reason. The work item and ordinary evidence reads remain usable. [Guidance proposal and ownership rules](../../../../history/campaigns/explorer/guidance-plan.md) · [Client configuration ownership](../../../../product/setup/agent-integration.md)
