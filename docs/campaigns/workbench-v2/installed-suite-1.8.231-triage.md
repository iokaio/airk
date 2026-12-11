# Installed AIRK 1.8.231 suite triage

The signed Windows run reported 43 passes, 41 failures and 38 cases that did not run. Two of the failures came from the same already-fixed uninstaller operation. The classification below covers the other 39 failures and all 38 unreached cases. The baseline is `onnx/integrate` at `78e24f384`. This is offline suite work for the 1.8.232 rerun. Installed verdicts remain those of the original run.

| Class | Meaning |
| --- | --- |
| a | Suite expectation predates the approved UI or current contract |
| b | Product behavior blocks the required journey |
| c | Editor Search projection delay addressed by `79cade130` and `e698464d0` |
| d | Uninstaller custody failure corrected by `a419c9775`, merged in `0c218774c` |
| e | Environment, input availability or suite harness |
| f | An earlier failed case blocked this case |

For cases with multiple findings, the class identifies the primary reason the recorded case failed. Release qualification still requires the signed rerun and the owner checklist. [Qualification map](../../development/testing/integrated-suite.md) · [Approved screen inventory](../../design/screens/screens.md)

## Failed cases

| Case | Class | Evidence and disposition |
| --- | --- | --- |
| 3.4 | a | Retained Files, Markdown and binary replies put their evidence under a member. The binary reply has two references to the same published member and reports the requested path absent. The suite now reads the member and checks both references. A separate source call returned `combined_scope_expired` during fixture registration, while the later stable read returned 11,600 bytes and syntax metadata. Keep catalog writers idle for this stable read. |
| 4.3 | a | Read and Outline each returned one member carrying the cited lines or symbols and their published revision. The earlier script expected top-level fields. The independent Markdown comparison still detects three catalog revision or scope identity differences seen during other fixture registration. Run the exact comparison with catalog writers idle. |
| 4.4 | a | The outer `airk-cq1` cursor embeds owner identity, observed times, the publication vector and an `airk-d1` position. The corrected comparator matches the retained pair while preserving the tool, arguments, vector members and child positions. |
| 4.6 | a | Scoring asks for 12 hits and the default source budget is eight. The retained partial receipt accounted for eight matched and three unchecked sources. The scoring case explicitly requests a source budget matching its hit limit and still requires an exact matched receipt for every cited hit. |
| 4.7 | e | The case-insensitive PowerShell callback parameter `$Id` shadowed the owned set ID. Search had passed. Cleanup now uses the distinct owned-set identity for membership and absence checks. |
| 4.8 | a | The admitted tab returned 404 on the legacy service-wide `search.select_scope` call. The harness now sends the project-scoped `search.call` with explicit catalog selection and the matching named set in CLI and MCP. |
| 5.1 | a | Local service version was present inside closed Technical details. The suite opens the exact health disclosure and checks version, then uses the redesigned storage and logs controls. |
| 5.2 | a | Index library now renders an automatic readiness and file-count table and puts Check status in each index detail. The suite verifies each exact row, opens the associated index and compares readiness, counts and publication with CLI and I3. |
| 5.3 | a | Add a folder replaces Create an index. The form derives the collection from Folder to index, so the suite checks the resulting collection, named catalog entry and exact input and storage paths. It still exercises duplicate and occupied-storage refusals and reviewed retirement. |
| 5.4 | a | The service Search page presents a project chooser with a named Search link. The suite follows the link for the CLI-resolved project and checks its Workbench route before Search and citation. |
| 5.5 | a | The model, revision and verification are in Technical details. The case reads the complete scoring object there and observes the renamed Sort passage search results checkbox after a fresh check. |
| 5.7 | a | Agents exposes Check installed agents and a Detected agents table. The case dispatches the check, opens the exact inventory disclosure and matches installed adapter IDs and displayed names. |
| 5.8 | a | The Service page exposes Review stop and Review restart separately. The case drives both confirmation forms and retains the outage, external Start, replacement, sign-in and recovery checks. |
| 5.10 | e | The private entry reached the navigation deadline before comparison. Its retained failed-request list is empty, so the receipt does not establish an authentication defect. The harness now distinguishes the private navigation deadline from a received HTTP status without recording the entry proof. |
| 5.11 | a | The failure capture shows Recent jobs with named rows. The suite binds the first row to the native event window and exact job reply, follows View job logs, and verifies policy revision, digest and key order in Technical details. |
| 5.12 | a | The retained captures show the project rail on Overview, Agents and Logs. Help has its own rail. The case checks the project shell on its three pages and follows Help's Workbench link back to the same project's Indexes action. |
| 5.13 | a | The clean run got as far as Logs, where Check recent service logs replaced Load recent logs. The forced capture already showed the redesigned exit sentence and time. Exact instance and PID are checked in Service and Logs disclosures against the native replacement and prior-process receipts. |
| 6.3 | a | The Indexed source viewer replaced Indexed publication with Technical details. The case opens the disclosure and matches the exact revision token to the ranked origin. |
| 6.5 | a | It stopped at the same viewer before preview. The revised shared citation check still verifies exact publication and indexed lines before the process and attachment controls. |
| 6.6 | e | The old comparator compared encoded header references and their owner-specific values. Decoding and validating the headers before neutralizing owner and timing fields makes the retained browser and CLI whole-set replies match. Cleanup also used the wrong catalog-page shape and required an auto-created set after it had already disappeared. It now proves absence and still refuses unowned sets and member links. The member-only follow-up requires a live run. |
| 6.8 | a | The retained browser capture shows the redesigned Search refusal, and its matching request records `net::ERR_CONNECTION_REFUSED`. The case now checks the visible refusal and the exact interrupted request's typed or transport failure before explicit recovery and a new Search. |
| 6.9 | a | Search appeared in both palettes. The renamed Review decisions region is the Records capture target. The conversation capture remains required. |
| 7.4 | c | The rollup failed at 13.3 before citation because no search completed. The retained ready-index editor trace took 65.672 seconds and contained 25 supplemental outline reads. |
| 7.5 | c | Uninstall and service preservation passed. The rollup stopped at 13.7 before reload or reopening because no search completed. |
| 9.1, 15.2 | d | Both rollups observed one failed default-keep seed release. Native removal settled, then the signed Inno wrapper rejected its `unins000.msg` sidecar and exited 1. The local installer fix recognizes that sidecar in custody checks. |
| 12.5 | a | The extension still emits the unverified-install recovery state, but the approved notification uses readable wording. The suite checks the current notification and unverified status, and runs the installed verifier against the same corrupt private pointer for `install_record_digest_mismatch`. The no-install and no-process assertions remain. |
| 12.6 | e | The verified 1.8.230 predecessor includes the retired evidence renderer, which the current VSIX allowlist rejects. An explicit predecessor mode checks the independently retained 1.8.230 roster, all package and payload digests, and the same native-content refusals. Both retained VSIX inventories passed offline. |
| 12.8 | e | The foreign empty command survived, but the purported owned wrapper did not disappear inside the observation window. The suite now gets the Windows known-folder path used by the verifier when forming the exact old bytes. It requires wrapper absence, unchanged foreign sibling bytes and installed CLI resolution. The cause of the original timeout still needs the installed rerun. |
| 13.2 | c | All three searches stalled before first rendered results, matching the serial outline projection in the owner trace. |
| 13.3 | c | No rendered result was available for the open-file and line assertion. |
| 13.5 | c | The first search stalled before note capture. The downstream save and reopen controls now follow Review decisions and the exact saved decision option. |
| 13.7 | c | The search prerequisite stalled before reload. The same revised reopening path applies after the original Search and reload checks. |
| 13.8 | a | The redesigned Local scoring panel has Review setting and a scoped Turn on or Turn off confirmation for Sort passage search results. The suite drives both steps and still checks native settings and changed display order. |
| 13.9 | c | Baseline Search timed out before any service interruption. |
| 13.10 | c | The covering-index search timed out before the native member and displayed-name checks. |
| 13.11 | a | Workspaces uses named checkboxes under This window and a separate reviewed Apply. Export Records now asks for classes before exporting. The suite selects the exact fixture set, exports Review notes, and compares the complete page with the same native limit. |
| 13.12 | b | The VS Code command that formerly dispatched the exact portable Records request now only opens Record settings. The retained editor timed out waiting for the former reviewed mutation. The browser and native transfer journeys provide separate coverage. The editor requirement needs an owner decision and product work. |
| 13.13 | e | The manifest assertions passed, and 13.1 opened the Workbench via the contributed activity-bar command. The rendered driver searched only for one ARIA role, and no click dispatched. It now checks the AIRK-labeled tab or button in the actual activity bar and still requires Workbench to open. |
| 13.15 | a | Management uses the shared Service controls with two separate Review buttons and typed confirmation. The case opens authenticated Service status details to bind the starting instance, then checks stop, Start and the same panel's reconnection. |
| 13.17 | a | Current Service has Check again and current Jobs and logs has the Logs tab and Check recent service logs. The case checks exact native exit identity in the disclosures and warning visibility in the corresponding Service notice or Logs row. |

## Unreached cases

| Case | Class | Evidence and 1.8.232 reachability |
| --- | --- | --- |
| 1.1 | e | The pre-install branch needed an eligible separately registered predecessor. Slot and reserve readings did not satisfy that scenario. Requires the predecessor. |
| 2.3 | e | Bookmark, origin and loopback controls ran. The opened-page observation is operator-owned in this lane. |
| 6.4 | f | The shared index was missing after 5.3 failed before setup. Expected reachable after successful 5.3 setup, with the revised note UI. |
| 6.10, 6.11, 6.12 | f | The browser runner blocked all three after 6.6 could not clean up. Expected reachable when revised 6.6 cleanup settles. |
| 6A.1, 6A.2, 6A.3, 6A.3-edit, 6A.4, 6A.5, 6A.6, 6A.7, 6A.9 | e | The owner reserved real agent turns for the manual checklist. These journeys remain in that lane. |
| 8.3 | e | Task identity, executable, installation and SID checks passed. A real sign-in or Task Scheduler Run remains operator-owned. |
| 9.2 | f | Keep-data adoption requires the seed release blocked by 9.1. Expected reachable with corrected seed removal. |
| 9.3, 9.4 | f | Purge and fresh-index journeys require an empty slot. Expected reachable with corrected seed removal. |
| 10.1, 10.2, 10.3, 10.4, 10.5 | e | There was no verified pre-WAL predecessor. The available signed 1.8.230 was post-WAL. All five still require the pre-WAL input. |
| 11 | f | The incomplete 5.1, 5.12 and 6.9 captures blocked the full comparison. Those input captures should be reachable. The owner still performs the final comparison. |
| 12.4 | f | The exact seed-release callback exited 1 before the empty-slot editor could launch. Expected reachable with corrected seed removal. |
| 13.16 | e | The two-window case needs simultaneous visible windows. The run authorized one window at a time. |
| 15.1, 15.4-gui | e | Both graphical installer journeys were outside the authorized headless/one-window selection. |
| 15.3, 15.4-silent, 15.5, 15.6, 15.7, 15.8, 15.9, 15.10-inno, 15.10-portable | f | All nine were behind the default-keep seed-release gate. Expected reachable with corrected removal, clean fixture registration and the reviewed candidate inputs. |

## Product handoff

- **13.12 · VS Code Workbench and Records owners.** The command registration and implementation at [workbench/index.ts](../../../packages/vscode/src/workbench/index.ts#L64) and [its command binding](../../../packages/vscode/src/workbench/index.ts#L132) point to Management Record settings. [The shared editor view](../../../packages/vscode/src/editorWebview/management.tsx#L69) shows access, retention and activity. Neither path reaches the case's reviewed v3 mutation and reply. Confirm the approved host for the installed editor acceptance requirement. If the editor owns the journey, give it explicit review, apply, stale/duplicate refusal and result controls bound to the existing v3 Records owner. If the approved route hands off to the browser, expose and qualify that signed-in handoff with the same exact target, operation and receipt checks. The suite retains its failure until that mapping is confirmed.
- **3.4 and 4.3 · combined reads and native qualification owners.** These are known comparability hazards when another fixture writes catalog state. The combined frontend explicitly refuses expired scope, and 4.3's raw replies differ in catalog revision and scope identity. Neither observation proves that a stable scoped read is defective. The 1.8.232 run should retain equivalent-input receipts from the stable lane and use 4.9 for concurrent traffic. [Native refusal](../../../crates/airk-frontend/src/combined_frontend/invocation.rs#L199)

## Offline evidence

The shell account, token default owner and active Explorer owner matched `TYAI\tdotn` and `S-1-5-21-3678370870-3858642417-826968105-1002`. AIRK MCP was unavailable in this worker. Everything executed with the same Windows user. Retained verification used the two signed VSIX archives, the 4.4 code-facts pair and the 6.6 whole-set Search pair. The 4.3 Markdown pair still reports its real revision differences. The installed installer, service, browsers and VS Code journeys were left for the signed rerun.
