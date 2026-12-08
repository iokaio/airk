# AIRK Workbench v2: Fable's proposal

> **The mocks this document refers to were removed on 1 December 2026.** The Workbench v2 mocks are now the single set in [`design/ui-mocks.md`](../../design/ui-mocks.md). The removed files remain in Git history at commit `77af87a80`. Links below to mock files no longer resolve.


For the project owner, 1 December 2026. A design proposal against `feat/bearing` at `048358b60`. It changes no product code, and nothing in it is approved.

## Headline position

**Stop Bearing: yes. The redirect: yes, in a narrower order than the vision lists it.**

- **Bearing as built should end.** The paid study delivered no Bearing fact in 36 sessions. Both independent estimates put the chance of a measurable benefit at about 1 percent, and the cause is structural: facts that pass the truth standard do not fire on real commands.
- **The evidence shows that Bearing could not deliver. It does not show that a delivered fact is worthless.** No session ever tested a true, timely fact on a real task. That distinction decides what to keep: the hook route, the receipts and the session record all worked and become the trail.
- **Hooks as a trail is the best-supported part of the vision.** Observation through hooks was reliable (35 of 35 on the live service), and Bearing's most useful outputs were counts of what agents actually did.
- **Supplying trail and index context into a chat is the same bet Bearing lost, moved from the hook to the prompt.** Earlier pushed context saved 6 to 9 percent of cost, inside the noise. The design below keeps the pushed part small and visible to the person, lets the agent pull the rest, and checks the value before widening.
- **Embedded agent chat conflicts with four project rules** and is the most expensive part. I place it fourth, after a version in which the agent runs in its own terminal and Workbench follows it through the trail.

## Thesis

**AIRK stops steering the agent and helps the person steer.** Workbench shows what the repository holds (the indexes), what the agent did (the trail) and what the job needs next (a role journey). The agent receives a brief the person has seen, and the person checks the agent's claims against the recorded trail.

## Reading guide

| File | Read it for |
| --- | --- |
| [summary.md](summary.md) | The evaluation, the four journeys, what is kept or removed, phases, risks and the owner's decisions. Start here |
| [hooks.md](hooks.md) | The trail: events for each agent CLI, the record, storage, privacy, how trail and retrieval form the chat context, and what happens to the Bearing code |
| [mcp.md](mcp.md) | The eight MCP tools, the help tool and the help index |
| [skills.md](skills.md) | The skills Workbench ships, and how one source reaches three agent vendors |
| [mock-screens.md](mock-screens.md) | The screen list and flow, with links to the ten HTML mocks in [mocks/](../../design/ui-mocks.md) |

The decisions that need the owner are in [summary.md, section 8](summary.md#8-rule-conflicts-and-open-decisions). Four of them amend project rules, and no phase that depends on one starts before it is taken.
