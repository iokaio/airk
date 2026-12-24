# Implementation sequence for AIRK 1.10.0

[Plan and decisions](../drastically-simplify.md) · [Design gallery](README.md) · [Acceptance criteria](acceptance-criteria.md)

## Internal installer sequence

[Decision 187](../campaigns/workbench-v2/decisions.md#decision-187--one-heavy-test-round-after-all-the-code) replaces the separate T11, T14 and T16 installers with one installer after T16. The checks listed for 1.9.202 to 1.9.204 all apply to it. T17 qualifies that same frozen candidate. The numbers below assume no repairs or earlier targeted builds. A corrective installer takes the next number and shifts later targets. Keep native, extension and package versions synchronized for each candidate. A private installer is a test artifact. Release, publication and deployment require separate authorization.

**Release requirement.** Complete the [distribution matrix](installation-and-migration.md#required-packages) on every supported target. A self-contained VSIX, a standalone installer and a zero-install portable ZIP are all mandatory. Keep the three packages on the same version for each candidate. The milestones below stage the work. Only the complete, verified matrix qualifies for release.

| Target | Deliverable and owner check |
| --- | --- |
| **1.9.201** | **Reduced foundation.** Install the verified service and CLI offline, select `rk`, approve one folder and search deterministic text without models, PDF, OCR or an agent host. Run `doctor`. Design the shared setup lock and prove direct startup from an extracted portable runtime without registration. Withhold agent routes until the shared policy is enforceable. Exercise [installer replacement](installation-and-migration.md#upgrade-a-19-installation), fresh indexing and interrupted setup recovery. |
| **1.9.202** | **Freshness and locations.** Reconcile saved changes incrementally with watching on and off. Detect a new test with unchanged HEAD. Distinguish verified hits from incomplete discovery. Detect nested Git boundaries, list ordinary folders, and restrict reads to one or several locations. **Search and scripting.** Save and edit the mixed Payouts group. Sort, filter, continue and reproduce citations with both launchers. Exercise structured output, typed failures, strict mode, PowerShell pagination and read-only batches for the available reads. **Project profile.** Check a mixed stack, a document collection and the nested Work tree. Verify supported recognizers, source pointers, reproducibility, gaps and the 4 KiB briefing target. Compare text, JSON and Markdown. **Map change and Office.** Trace both sides of the Payments exchange. Distinguish an inferred consumer from an observed assignment. Find a requirement by ID, open an exact worksheet range without leaking neighbors and inspect DOCX and PPTX. Exercise all five everyday CLI reads and batch combinations. |
| **1.9.203** | **Standalone browser and Help.** Use `rk open` without VS Code. Approve a first folder, inspect Diagnostics and use all three Workbench tabs, Where, refresh and citation preview. Copy an equivalent CLI command. Test browser Help without an index and offline terminal Help with the service stopped. Include instructions for [existing VSIX users](installation-and-migration.md#if-you-already-installed-the-vsix) and [upgrading each package](installation-and-migration.md#upgrade-to-a-new-version). **VS Code and installation.** Open Admin from the Activity Bar and Workbench in the Secondary Side Bar. Exercise selection, keyboard focus, compact layouts, high contrast, light and dark themes. Compare complete reads with the browser. Install offline from just the VSIX, then from just the standalone installer on a clean system without VS Code. Exercise both orders, concurrent setup, shortcuts, updates and removal. Extract and run the ZIP with neither installer. Test it alongside a stopped managed installation. |
| **1.9.204** | **Agent clients.** Exercise real MCP transport and CLI parity for the six reads, active-file lookup, briefing, citation reopening, narrowed groups and rejected access outside the shared limit. Change one client's default, revoke a subfolder for both clients and replay a saved citation through the HTTP API. Test start-at-sign-in and manual startup, incorrect endpoint, refusal, missing index and a successful read. Retrieve a guide without installing, qualify the [recommended five, then the additional six](skills.md#catalog) with one agent, and exercise [Install all](skills.md#install-all-in-one-review), updates, removal and handoff without MCP. |
| **Frozen candidate** | **Qualification.** Correct owner findings and confirm size, latency, memory, coverage, upgrade, interrupted cleanup, installed journeys and cross-platform behavior. Run the [package and upgrade checks](acceptance-criteria.md#distribution-and-upgrade-checks) for each release artifact, then repeat the [evaluation](acceptance-criteria.md) on frozen candidates. |
| **1.10.0** | Release only a qualified candidate under separate release authorization. |

### When to run broader checks

Use the [Trim test and repair checkpoints](../trim-plan.md#test-and-repair-checkpoints). Check each build's own installed outcome. Combine wider regression work at the foundation, CLI and evidence, applications and distribution, and agent checkpoints. A source edit alone does not trigger an installer or a full suite. Keep complete qualification for the final candidate.

### Before the first candidate

- Use the reviewed Payments source evidence for the [smaller deterministic read](removal-inventory.md#safe-cutover). Measure the reduced product on representative data. Do not postpone performance measurement until qualification.
- Retire legacy-only commands and tool routes under [decision 176](../campaigns/workbench-v2/decisions.md#decision-176--rebuild-every-index-for-110). Record the state, recovery and generated contract decisions for the first build. Trace every removal to tested surviving behavior or evidence of disuse.
- Keep prototype work and installer numbering distinct. A new installer consumes the next internal version. A failed test on an unchanged installer does not.

### Decisions before dependent work

| Before | Resolve |
| --- | --- |
| Location selection and saved groups | How positive subtree grants restrict exclusions and repository boundaries. A removed boundary cannot silently widen access. Review persisted identities before saving them. |
| Scripting and profile | Typed errors, continuation, refresh outcomes, verification semantics, rule versions, briefing size and supported inputs. Generate client types from the Rust owner. |
| Agent reads | Keep [one shared limit](mcp-and-skills.md#shared-mcp-availability) and a default search location per client. Review policy storage, upgrade behavior, cache invalidation and all exposed routes before enabling any access. |
| Skill distribution | Agree the release catalog, Help guide contract, supported personal destinations, verified package identity, local management boundary, ownership records and recovery. Keep skill activation optional. |
| Agent transition | Capability negotiation, tool names and versions, citation selectors, client-specific limits and package ownership. |
| Distribution | Confirm target coverage, signing, offline payload verification, ZIP permissions, portable state isolation, disk budgets, installer replacement, rebuild and recovery. Resolve packaging failures before release. |

Keep [saved searches and path-list review](search-and-locations.md#later-pilots), plugins and broader architectural inference off this sequence unless the owner promotes them after evaluation.
