# Bearing parallel execution guide

> **Superseded in part, 1 December 2026.** The user accepted the [revised implementation and testing plan](revised-impl-plan.md). Where it conflicts with this document (see its section 8), the revised plan governs for this round. The text below is kept as the record.

Start here when the user asks a fresh **Claude Code Opus 5.5** session in Orca to start or resume Bearing. Opus coordinates, reviews the other vendors’ code and integrates. It dispatches bounded packets through Orca to four producers: **Codex GPT 6.2 Sol**, **GitHub Copilot**, **Grok** and a separate **Claude Code Opus 5.5** worker. This is an operating plan. The [roadmap](product-roadmap.md) owns release requirements, the [register](coverage.md) owns case evidence and the [Bearing ledger](ledger.md) owns actual progress.

## Start or resume

> Start or resume the Bearing parallel plan as Claude Code Opus 5.5 in Orca. Read docs/history/campaigns/bearing/parallel-execution.md, reconcile the last checkpoint, then execute the next authorized packets using the four subscriptions.

1. Use the repository’s same-human Windows identity check before filesystem or shell work. Read the [current assignment](../../../campaigns/agent-current-work.md) and the latest Bearing ledger entry. Confirm that both name the four-seat split below. If they name a different split, report the mismatch to the user and dispatch nothing until it is resolved. Check the active chat’s model, branch, HEAD, staged and unstaged paths, Orca’s live workers and their worktrees, and each native target owner. Discover AIRK and check its binding once per session. Use the live checkout for unindexed changes.
2. Determine which work is authorized now. Read the Phase 7 disposition and the `feat/bearing` cut from the current assignment and verify the branch against it, following the [branch handoff](charter.md#execution-and-branch-handoff). Product code and executable recovery work belong on `feat/bearing`. Never infer a gate disposition from a date or the mere existence of a branch.
3. Reconcile the latest packet IDs, base commits, file owners, elapsed work and incomplete outputs before dispatching. If no Bearing packets exist, start the **four-seat calibration** below. Pin one revision and find usable evidence in **munarium, askthefiles or ServiceWire only**. Record the actual read path, independent control and missing inputs. Historical Bookbuilder results keep their original scope.
4. Apply the [subscription and CLI guide](subscription-dispatch.md) to every seat before its first packet. A seat with an unmet check stays idle; hold or move its unopened packets and keep the other seats working. Initialize a ledger checkpoint with what was verified and which seats are ready. One active producer per seat is the starting configuration. Since 29 November 2026, Codex may run up to three workers, by user approval. Each worker has its own native target or runs no build. See [Changes since approval](#changes-since-approval).
5. Opus may assign, split, correct, review, validate and locally commit coherent in-scope milestones. The future start instruction activates this plan within the existing gates. Bring only a genuine user-owned decision back to the user, such as a reserved Windows review, a necessary account action, new data-transfer or spending authority, or a wire/persistence decision that requires consent. An internal review, a quota wait on one provider or a failed fixture is handled by Opus.

## Seats and ownership

| Seat | Harness and model | Capacity weight | Responsibility and handoff |
| --- | --- | ---: | --- |
| Coordinator, code reviewer and integrator | Claude Code, `claude-opus-5-5`, primary Orca session | 2, shared with the Claude worker | Own the Bearing branch, ledger and register, the integration native target, installed checks and the release panel. Freeze source inputs, write packets, review every change from Codex, Copilot and Grok, resolve conflicts, run checks, integrate and commit. Authors no cases in this session. |
| Claude worker | Claude Code, `claude-opus-5-5`, separate Orca worker in its own worktree | From Claude’s 2 | Author the four Claude groups below without the coordinator’s conversation. Return new positive and control cases, validation selectors and unresolved assumptions. Codex reviews its changes. |
| Native implementation | Codex, `gpt-6.2-sol` | 3 | Build the four Codex groups below and the shared replay runner, evidence interface, receipt reader and router. Read owning contracts and sibling callers. Return a focused repro, a scoped change and test selectors. Review the Claude worker’s changes in a fresh context. |
| Claims | GitHub Copilot CLI, `claude-sonnet-5.5` | 1 | Author the Copilot group below from the pinned contract and the scoped source its packet names. Return new positive and control cases, validation selectors and unresolved assumptions. |
| Events | Grok CLI, `grok-4.7` | 1 | Author the Grok group below on the same terms. |
| Independent fixture author | A producer seat that will not implement that case, in a fresh context | — | Seal a case’s controls before its implementer sees them. Return the rubric and receipt identity. Keep private held-out labels out of implementation contexts. |

The user set the capacity weights. About one of Claude’s two units pays for coordination, review and integration, and the other authors cases through the Claude worker. Codex starts with 27 IDs, Copilot with 11, Grok with 7 and Claude with 7. The split between Claude’s two duties is an estimate. If review proves heavier, pause the Claude worker and move its unopened cases to Copilot or Grok. Cases vary in effort and providers meter different units. Calibrate against observed headroom and finished work. Opus can move an unopened packet if one seat drains faster, recording its new owner, files, reviewer and independent fixture author. Keep the 52-ID register intact.

These are assignments to four subscriptions. A different name in a prompt is insufficient for blindness. Give a grader only the authorized task, rubric and anonymized outcomes. For an oracle-only call, have the checked shell seal the answer key directly to the independent evaluator’s approved private receipt and return only its ID and hash to production. The public packet contains the applicable criteria. Keep expected labels and correction feedback that would reveal them out of producer prompts and out of every producer’s worktree. A seat that sealed a case’s key does not implement that case. Document any loss of independence and use a fresh held-out case before claiming confirmation.

### Primary owner of every capability

| Owner | Evidence implementation | Case IDs | First shared result |
| --- | --- | --- | --- |
| Codex | Runs and verification | C1, N2, N23, N28 | One attributable receipt, scoped by actor, invocation and candidate. Assertion strength and release readiness each need an additional witness. |
| Codex | Source ownership and reachable relationships | C2, C9, N1, N15, N18 | Current source edges with case-specific generation, reachability, transaction or link checks. |
| Codex | Version, profile and runnable behavior | C3, C4, C5, C6, N4, N10, N11, N13, N16, N20, N41, N42 | One pinned profile/version lookup with independent runnable or compatibility checks where applicable. |
| Codex | History, changes and release identity | C10, N7, N12, N27, N32, N33 | Verified base/head, ancestry and release identity plus current applicability. |
| Copilot | Requirements, claims and independent sources | C8, N3, N6, N8, N17, N19, N29, N30, N31, N34, N35 | Applicable claim and source spans, with independent evidence, exclusions and counterevidence. |
| Grok | Diagnostics and event evidence | C7, N9, N14, N21, N22, N24, N36 | Attributable events and branch-discriminating observations. Preserve unknown causes. |
| Claude | Measurements and denominators | N25, N38, N40 | A comparable metric and denominator. N38 also consumes audience and visible-caption evidence. |
| Claude | Audience and disclosure | N5, N26 | Permitted audience, actual sink or public support statement and version. |
| Claude | Speaker attribution | N37 | Accepted wording, speaker identity and later corrections from authorized material. |
| Claude | Rendered and runtime observations | N39 | Rendered or native runtime witness for accessibility and layout claims. |

Codex owns 27 IDs, Copilot 11, Grok 7 and Claude 7. Claude holds audience and disclosure because a wrong hint there exposes internal-only material, measurements because N38 needs both kinds of evidence under one owner, and N39 because its witness needs a seat that can build and run.

**Copilot seats exhausted (30 November 2026).** Both Copilot seats reached their monthly quota and were stopped. Their remaining cases moved to seats that did not seal those cases' keys: N8, N19 and N6 rebases, then N35, to the second Claude worker; N30 to the third Claude worker; N18 to the fourth Codex seat; N31 to the second Codex seat. Copilot commits already made stay in the integration train. **User decisions, 30 November 2026.** Copilot was first retired from the campaign. The user then upgraded to Copilot Max, and **Copilot is back in use.** It never implements or reviews a case whose key it sealed (C2, C3, C5, C6, C7, C9, N1, N5, N9, N10, N14, N21, N22, N24, N26, N36, N37, N38, N39), and its commits are checked for agent trailers and reworded replay rows.

## Parallel work and integration order

| Stage | Codex works on | Copilot works on | Grok works on | Claude worker works on | Opus: review, join or fallback |
| --- | --- | --- | --- | --- | --- |
| Four-seat calibration, one bounded block per seat | Identify the actual C2 generator and client read. Prepare the smallest shared replay interface. Produce the C2 change when the branch permits code. | First freeze C2 field-owner, generator-owner and handwritten controls in an oracle-only packet. Then use a separate producer packet for N8 fact checking against a versioned claim and source. | First seal the N8 false-default and true-historical controls in an oracle-only packet. Then use a separate producer packet for one C7 fixture with its identical-text control. | Not started. It begins after the calibration shows review headroom. | Freeze each case’s controls before disclosing its patch. Review all three returns. Verify the regenerated consumer and N8 claim polarity, or record exactly what is still missing. Record allowance deltas, elapsed work and review time for every seat before expanding any queue. If the interface is not frozen, Copilot and Grok can prepare fixtures and request only the missing interface. |
| Profile, receipt and routing foundations | Produce C3 next. Prepare 0R/0E’s reviewed receipt interface, then the C1/N2/N28 reader and same-session consumers. Land shared routing and replay changes in their owning components, then N10 tutorial evidence and N1 reachability in roadmap order. | Build N8/N3 claim-evidence cases against the agreed interface. Seal C3’s unobserved-override control and C7’s held-out controls in distinct oracle packets. | Build C7 diagnostic observations against the agreed interface. | Prepare measurement and audience fixtures (N25, N38, N40, N5, N26) against the agreed interface. | Stub fixtures can be written before contract approval. Live wire changes wait for the recorded decision. Integrate one reviewed shared change at a time, C3 after C2. |
| Remaining groups | Extend source, version, history and receipt implementations in small coherent increments. Supply an observation or interface when another seat depends on it. Review each Claude worker return. | Extend the requirements group. | Extend the diagnostic group. | Extend measurement, audience, speaker and rendered-observation groups. Identify cases needing an audience-approved source or a real UI event early. N38 joins measurement and audience evidence inside this seat. | Name one owner for the C7/N3 model trial (M1–M4) before M1 freezes inputs, because C7 is Grok’s and N3 is Copilot’s. Reuse an attributable observation across roles and keep each control independent. Move a blocked group behind the next ready one. |
| Candidate and review | Repair Codex-owned failures Opus identifies. | Repair Copilot-owned failures. Grade anonymized sampled outputs when independence and the study’s model rules allow it. | Repair Grok-owned failures. Grade anonymized sampled outputs on the same condition. | Repair Claude-owned failures Codex identifies. | Freeze reviewed inputs, run all 52 inexpensive replays and affected native integrations. Own the installed Windows journey, rollback and authorized integrated study. One integrated panel at a release milestone. Both arms of a pair keep the same acting model, settings, host and inputs. The producer subscriptions alone do not fund extra paid comparisons or expand authorized platforms. |

Opus is the only writer to the register, the integration ledger, the Bearing branch and the integration native target. Codex is the only writer to shared contracts and generic dispatch; record a handover in the ledger before another seat edits them. Each producer works in its own Orca child worktree cut from the base its packet names, writes only the exact files or symbols the packet assigns, and does not commit, push or open a pull request. For overlapping work, give one producer the shared change and the other a fixture, a caller or a future patch against a named interface.

Each building Codex worker holds its own isolated native target. They are currently `artifacts/bearing/target-codex` and `artifacts/bearing/target-codex2`, with up to 150 GB reserved on D: for each. Copilot and Grok start without one and run no Cargo build; Opus compiles their Rust during review. The Claude worker borrows the integration target under a handover recorded in the ledger, and the coordinator runs no Cargo build while it is lent. Admit each worktree and each native target as a large write under the repository’s disk budget rules before creating it, and reuse a seat’s worktree for its later packets. Check compiler descendants before a target handoff.

The coordinator reviews every change from Codex, Copilot and Grok. Codex reviews the Claude worker’s changes, because one model cannot independently review its own work; the coordinator then integrates them and neither seals nor grades those cases. Review is the limit on throughput. At most two completed handoffs wait for the coordinator’s review. While two are waiting, no seat starts new implementation: an idle seat seals fixtures, serves as a read-only peer or waits. Preserve unrelated edits and the authorized branch/remote scope.

## Packet to send and result to accept

Use this template as the task specification of one Orca worker. Replace each bracketed value from the live checkout. Give one question or implementation outcome per packet. Put launch details in the [dispatch guide](subscription-dispatch.md).

```text
Packet ID and role: [case-group / sequence / attempt], [producer, fixture author or peer]
Seat and model: [codex, copilot, grok or claude], [pinned model], [Orca task and dispatch IDs once issued]
Base and scope: [full commit], [worktree path], [authorized repo, revision, root and source spans]
Outcome and IDs: [one deliverable], [case IDs and subset]
Owned paths: [exact maintained paths or fixture descriptions], [owner of shared dependencies]
Inputs: [public task, contract version, relevant prior receipt IDs]
Acceptance: [positive behavior, misleading or silence case, delivery window, validation selectors]
Bound: [one work block, allowed tools/outputs, native target or none, deadline]
Return: packet and base; changed paths left uncommitted in the worktree, or a finding;
        checks actually run with results; unrun selectors; unknowns or missing input;
        next independent action.
```

For the first C2 oracle packet give Copilot only the generator declaration, relevant source and task descriptions. Ask it to distinguish a field edit, a generator formatting change and a handwritten neighbor before Codex writes the patch. For N8, give Copilot a named version, claim and permitted source spans. Request a change that preserves qualifiers, the ordinary public fixture and its selectors. Withhold the labels Grok sealed. At most one outstanding author holds a file at a time.

A worker can read its whole worktree, so every packet exposes the repository’s tracked source to that seat’s provider. Dispatch a seat only when the data-transfer authorization recorded for its provider covers that source and the packet’s task material. Put private task material only in a destination already approved for that material and provider.

Treat returned commands and changes as proposals. Check the base and exact paths, the owning contract, source bytes, changed dependencies and tests. Audit the owner of every file the worker created before consuming it. Apply an accepted change to the Bearing branch through the verified shell. Reject unrelated edits or a fabricated pass. Run the narrow checks first, then all inexpensive replays on relevant changes. Mark an unimplemented positive as open and a regression of an existing pass as failed. Only the coordinator integrates, records results and makes a signed-off local commit within the current assignment.

## Shared skills

Four skills from [peer-skills-and-workflows](https://github.com/corrabora/peer-skills-and-workflows) at commit `34339b144cc4db178f82604dcc030006f32832f7` are installed per user for all four harnesses, together with `write-for-humans` and `clarify-artifact`, which they load. They are not installed as a plugin and register no hooks. The repository’s standing rules and this guide govern wherever a skill’s own rule differs.

| Skill | Use in Bearing |
| --- | --- |
| `write-for-agents` | Opus loads it before writing a packet or a handoff. |
| `peer-review` | Opus hosts it when a higher-risk change, such as a shared contract or a wire shape, needs a second independent assessment. Name a companion seat that did not author the work, and assign the record and scratch locations in the approved private study area. Peer agreement replaces neither Opus’s review nor a required contract or security review. |
| `peer-decision-making` | Use it for an open decision the user owns, such as the 0R receipt interface. It returns a joint recommendation or both positions. The user decides. |
| `successor` | Opus asks for a handoff when its own context degrades. Without hooks nothing counts turns or compactions automatically, so check at each checkpoint. Its helper supports Claude Code and Codex sessions only. Its records keep original messages; store them in the approved private study area. |

## Checkpoint, recovery and stop conditions

Use the [Bearing ledger](ledger.md) for the durable queue. Keep raw receipts and sensitive prompts in the approved private study area. Each checkpoint records the branch/base, packet ID and attempt, case IDs, seat and file reservation, status, input digest, launch time, the Orca run, task and dispatch IDs, the requested and observed model, the relevant allowance/reset observation, the reviewed result or error, evidence/commit identities, and the exact next action. Mark a packet **ready → dispatched → returned → verified → integrated** as those events happen. A quota-limited, blocked, failed or uncertain packet retains its original attempt and reason. Record dispatch intent before the launch and capture the returned IDs immediately.

On restart, compare the ledger with Git, Orca’s worker list, each worker’s worktree and any return already received. Reattach to a verified live worker. If it finished, audit its outputs and review the return once. If a worker is lost or its liveness cannot be verified, inspect it through Orca and reconcile its process, file hashes and partial result before issuing a successor attempt; silence or a timeout is not proof that it exited. Send a correction to the same worker while its attempt is open. Pass verified work and unresolved items to a new numbered attempt only after the earlier one is settled. Never retry an unchanged failure or launch a duplicate to learn whether the first one succeeded.

At a subscription limit on a producer seat, bank the result, record the observed reset and continue on the other seats. The Claude worker draws on the coordinator’s allowance: pause it before that allowance reaches the coordinator’s reserve. If the Claude allowance is exhausted, checkpoint and stop at a readable resume action, because no other seat integrates. At the Windows results review or any reserved decision, present the evidence and the decision needed. Otherwise Opus continues through the next ready packet within the activated scope.

## Changes since approval

The user approved this plan on 29 November 2026. The working configuration has changed as recorded below. The [ledger](ledger.md) holds the evidence for each change.

| Change | Current rule | Reason |
| --- | --- | --- |
| Spending | Codex and Claude seats may use purchased credits and auto-reload. Copilot and Grok stay on included usage. Paid studies draw on the separate $300 budget. | User direction. Details in the [dispatch guide](subscription-dispatch.md). |
| Codex workers | Up to five concurrent Codex workers: `bearing-codex` to `bearing-codex5`. `bearing-codex5` is the integration-train worker. Each has its own target or runs no build. | User approved more Codex throughput; the fourth seat on 29 Nov 2026. |
| C2 implementer | The Claude worker implemented C2, and Codex reviewed it. | Codex was held for purchased credits when C2 was ready. |
| C2 status | Complete with exceptions: no field-owner hint, recognized Python generators only, no regeneration or consumer proof, switch off by default. | User decision after two failed reviews. Details in the [register](coverage.md#source-ownership-and-reachable-relationships). |
| 0A selection | Copilot selected the C2 generator alongside the sealed controls. Copilot then did not implement C2. | Codex was held. |
| Contract decisions | New fact switches enter the settings digest normally and default to off. `change_configuration` intent is accepted. 0R is accepted. | User accepted the coordinator's recommendations. |
| Native targets | Every implementer seat has its own Cargo target: `target-codex`, `target-codex2`, `target-codex3`, `target-codex4`, `target-copilot`, `target-grok` and `target-claude` under `artifacts/bearing/`. The coordinator keeps `target/`. Each target has one owner. | Producers moved from fixtures to implementation by evidence group. |
| Second Copilot and Grok seats | `bearing-copilot2` (Copilot, own target `target-copilot2`) and `bearing-grok2` (Grok, keys first, then implementation in `target-grok2`; it never implements a case whose key it sealed) run beside the first seats. Both stay on included usage. A quota stop pauses that seat. | User authorized on 29 Nov 2026 ("If it will help, open a second Copilot and a second Grok worker"). |
| Second Claude worker | `bearing-claude2` (Claude Code `claude-opus-5-5`, own target `target-claude2`) runs beside the first Claude worker on the Claude groups. Codex reviews its code. | User authorized on 29 Nov 2026 ("You could open another Claude worker"). |
| Integration train | `bearing-codex5` rebases reviewed producer commits in order onto `feat/bearing`, resolves shared-list unions, re-pins digests, regenerates help, and runs the full check set (native included) in `target-codex5`. The coordinator reviews its merged commits, then cherry-picks and commits them. Integration ownership and the decision to commit stay with the coordinator. | Coordinator merge throughput was the bottleneck. User authorized a fifth Codex seat on 29 Nov 2026. |
| Third Claude worker | `bearing-claude3` (target `target-claude3`) runs on the Claude groups. Codex reviews its code. | User authorized on 29 Nov 2026 ("Open a third Claude worker"). |
| Review standard | Every case gets an **independent deep review** by a different vendor from its author, using one checklist (`artifacts/bearing/packets/_deep-review-v1.md`). The checklist covers false positives, rooted reads, bounds, cancellation, leaks, admission and test independence. The coordinator's own review is a **screen** (literals, generic design, additive hunks), not acceptance. A case counts as reviewed only after the deep review, and as done only after grading against its sealed key. Claude workers review Codex-built cases, and Codex reviews Claude-, Copilot- and Grok-built cases. | The coordinator's screens passed cases that Codex's deep reviews of Claude-built cases would have failed. The user questioned whether the coordinator's reviews were adequate (29 Nov 2026). |
| Worktree base | Orca's `new-child` worktrees start from `origin/main`. Each packet first runs `git reset --keep <feat/bearing commit>`. | Observed at the first dispatch. |
| Sealed material | Keys are kept in `artifacts/bearing/sealed/` and must be copied outside the checkout for grading, because the runner refuses expectation files inside it. Session logs that contain keys are kept there too. | The runner design forbids in-checkout expectation files. |
| Post-completion study | The Haiku benchmark runs after the Sonnet release study. The coordinator runs it, using SN, HN and HB arms with screening for gap tasks. | User addition. Design in the [roadmap](product-roadmap.md#post-completion-benchmark-can-airk-let-a-smaller-model-do-the-work). |
| Authorizations | The coordinator may install Bearing builds on this machine for 0D, 0E and the installed journey; push `feat/bearing` and open a PR (no merge); and run the paid studies within the $300, each frozen and recorded first. | User, 29 November 2026. |


**Grok2 seat stopped (30 November 2026).** It repeatedly did not act on follow-up instructions sent to its dispatch, and twice took reassigned cases. Its open 6C work moved to Codex4. Grok (seat 1) remains in use.

**Seat mix, 30 November 2026 (user):** prefer Codex seats over Claude workers. Claude workers finish their in-flight final rounds and then stop. New implementation, diagnosis and review work goes to Codex seats, with Antigravity as an extra reviewer. Codex still reviews any Claude code.
