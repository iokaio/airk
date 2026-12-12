# Final UI source audit for AIRK 1.9

At `a1ac311d0581191fd29eda2791a77b74f4846fd3`, **564 of the 604 original findings are corrected and 40 are outside their released route**. Zero are partially addressed, still present or awaiting a reachability determination. All three additional audit findings are corrected. The source audit has no open blocker or major finding.

At the first seal, `60cfe5db399a5c03bcd06d1ceee4aba00734e303`, 562 were corrected, 40 were outside their released route and two console majors were partially addressed. Both involved the selected detail of a screen attachment. A third, separately numbered console finding affected its label in the sent-turn receipt. The final integration contains the reviewed corrections for all three.

## Findings corrected after the first seal

| ID | Owner and status at the first seal | Released path and evidence at the first seal | Required behavior, verified in final integration |
| --- | --- | --- | --- |
| 552 | Console · partially addressed · original major | In line mode, attaching a screen result and running `/context list` selects the Draft evidence presenter at `crates/airkctl/src/cli/workbench/chat/live/views.rs:350`. The list prints each item's detail at `crates/airkctl/src/cli/workbench/chat/live/views.rs:1079`. | Show the screen name, observed result and attachment size in the list. Keep the original bytes available through explicit inspection or export. |
| 553 | Console · partially addressed · original major | The interactive Draft evidence pane displays the selected item's detail at `crates/airkctl/src/cli/workbench/chat/live/views.rs:1064`. The presenter copies `original_text` at `crates/airkctl/src/cli/workbench/chat/live/views.rs:1325`. For a screen that text contains the serialized request arguments and native result constructed at `crates/airkctl/src/cli/workbench/chat/live.rs:2303`. | Render the same readable screen summary in the selected pane. Preserve passage excerpts, attachment identity and the exact outgoing packet. |
| A03 | Console · present · additional | With a screen included in a sent turn, `crates/airkctl/src/cli/workbench/chat/live/activity.rs:389` displays the tool identifier, such as `session_map`, in the ordinary receipt. | Use the screen label already defined at `crates/airkctl/src/cli/workbench/chat/live/views.rs:92`. Keep the exact operation available in the retained packet. |

## Counts by original surface and severity

| Original surface | Corrected | Outside released route | Partial | Total |
| --- | ---: | ---: | ---: | ---: |
| Browser Admin | 181 | 29 | 0 | 210 |
| Browser Workbench | 36 | 0 | 0 | 36 |
| Shared UI | 15 | 9 | 0 | 24 |
| VS Code Workbench | 18 | 1 | 0 | 19 |
| VS Code Management | 197 | 0 | 0 | 197 |
| VS Code Help | 7 | 0 | 0 | 7 |
| VS Code host UI | 70 | 1 | 0 | 71 |
| Console | 40 | 0 | 0 | 40 |
| **All original findings** | **564** | **40** | **0** | **604** |

| Original severity | Corrected | Outside released route | Partial | Total |
| --- | ---: | ---: | ---: | ---: |
| major | 399 | 23 | 0 | 422 |
| blocker | 68 | 4 | 0 | 72 |
| minor | 97 | 13 | 0 | 110 |

## Additional findings

Two separately numbered Workbench findings are corrected. **A01** covered Briefs with no current pins, including the removal of the last pin. Both hosts use a shared empty state that offers Search at `packages/ui/src/workbench/roleReview.ts:134`. **A02** covered Conflicts claiming a disagreement before two sources had been selected. The shared comparison now describes the selected evidence at `packages/ui/src/workbench/roleReview.ts:139`. The browser and compiled editor reviews covered initial, partial, populated and cleared selections. At the first seal, these two findings were corrected and A03 remained present. The integrated receipt now uses the human-readable screen name, which closes **all three additional audit findings**.

The coordinator's separate fix inventory records 26 post-approval entries and 15 control-check entries. Some track the same underlying defect in several hosts, some group many original rows, and some concern tests. The cross-check after the original inventory below identifies their source or prior verification record. Two capabilities have explicit owner deferrals for after 1.9. The console can reopen witnessed runs reachable through its current session, open case or saved decisions. Discovery of other earlier-session runs needs a scoped service list contract. A legitimate project name resembling a hexadecimal identifier can also be hidden by the display filter. The coordinator owns both follow-ups. Neither deferral disposes of 552, 553 or A03.

## How to read the audit

The original identifiers refer to the ordered occurrences in the [redesign proposal](ui-redesign-proposal.md). Their original surface, route, element and file citation match the inventory at `aeb68aa1f`. Original source locations refer to `6d7714e02`. Screen numbers in the implementation gallery identify screenshots and use a different sequence.

The audit compared the original files and lines against the sealed tree and traced the routes through their component, host or terminal renderer. It reused the earlier 604-row integration review and the more recent 457-row owning-branch review, then checked the intervening replacements. In the line comparison, 509 lines changed, 32 were deleted, 54 matched literally and 9 belonged to a removed file. A retained technical renderer can be reachable through an explicit disclosure while its original defect is corrected. Conversely, finding a friendly screen name in a menu does not establish what its selected detail renders.

**Corrected** means that the released flow now replaces the original presentation or removes the reported defect. **Outside released route** identifies an original control whose implementation or fixture cannot be reached from the released entry named in the proposal. The 40 comprise six editable browser settings occurrences, 21 generic Search or Review occurrences behind the browser's named project handoff, 10 shared or browser pilot-preview occurrences, the experimental VS Code delivery panel and one compatibility export error. Browser Admin gallery rows 22–80 and 86 are separately identified as 60 fixture-only states. They do not increase the 40 original source findings. **Partial** means the ordinary path works for some supported inputs and still exhibits the defect for others.

The sealed entry HTML references `app.ba65e97c.js` and `app.f13b4ace.css`. The Git blob bytes match the Admin manifest's SHA-256 digests.

| Sealed asset | Bytes | SHA-256 |
| --- | ---: | --- |
| `app.ba65e97c.js` | 1,783,401 | `ba65e97c73e98ab5fb302f8d13dcbade3c43f02949da479036b5db9a92d6713b` |
| `app.f13b4ace.css` | 74,405 | `f13b4acec0d85e98351b7a771a7ab533f0728798d31a43d34c33a66d22d3b51a` |
| `index.html` | 1,228 | `817081c3734ca5c55f7908972f7d0e1045084bf33ec18cfbdee58524d92e6105` |

This is a source and sealed-asset audit. Runtime and visual evidence retains the revisions, fixtures and host limitations recorded in the Workbench ledger. The coordinator reported a passing repository check and zero Help coverage errors at the seal. The final source review did not repeat the installed or cross-platform journeys.

## Original inventory

The disposition is current at the final integrated revision. Code references identify the first seal for all rows except 552 and 553, whose final references are in the console correction. A shared anchor applies to several original controls when a single page or presenter replaced them.

### Browser Admin

| ID | Route and element | Severity | Disposition | Original source | Sealed implementation or route |
| ---: | --- | --- | --- | --- | --- |
| 001 | Activity → Events, requests or job detail · Error message | major | Corrected | `packages/admin/src/activity.tsx:151` | `packages/admin/src/activity.tsx:114` |
| 002 | Activity → Events, requests or job detail · Open job | blocker | Corrected | `packages/admin/src/activity.tsx:508` | `packages/admin/src/activity.tsx:497` |
| 003 | Activity → Events, requests or job detail · Job link | major | Corrected | `packages/admin/src/activity.tsx:529` | `packages/admin/src/activity.tsx:497` |
| 004 | Activity → Events, requests or job detail · Event row | major | Corrected | `packages/admin/src/activity.tsx:582` | `packages/admin/src/activity.tsx:503` |
| 005 | Activity → Events, requests or job detail · Job heading | major | Corrected | `packages/admin/src/activity.tsx:731` | `packages/admin/src/activity.tsx:665` |
| 006 | Activity → Events, requests or job detail · Failed job | major | Corrected | `packages/admin/src/activity.tsx:758` | `packages/admin/src/activity.tsx:665` |
| 007 | Activity → Events, requests or job detail · Published revision | major | Corrected | `packages/admin/src/activity.tsx:763` | `packages/admin/src/activity.tsx:665` |
| 008 | Activity → Events, requests or job detail · Request outcome | major | Corrected | `packages/admin/src/activity.tsx:818` | `packages/admin/src/activity.tsx:768` |
| 009 | Activity → Events, requests or job detail · Retry outcome | major | Corrected | `packages/admin/src/activity.tsx:823` | `packages/admin/src/activity.tsx:777` |
| 010 | Activity → Jobs, events and requests · Airk-service-observation.json | minor | Corrected | `packages/admin/src/activity.tsx:168` | `packages/admin/src/activity.tsx:123` |
| 011 | Activity → Jobs, events and requests · Last events page: complete result (JSON) | minor | Corrected | `packages/admin/src/activity.tsx:395` | `packages/admin/src/activity.tsx:123` |
| 012 | Activity → Jobs, events and requests · Requests | minor | Corrected | `packages/admin/src/activity.tsx:434` | `packages/admin/src/activity.tsx:562` |
| 013 | Activity → Jobs, events and requests · Last pause or resume: complete result (JSON) | minor | Corrected | `packages/admin/src/activity.tsx:496` | `packages/admin/src/activity.tsx:123` |
| 014 | Activity → Jobs, events and requests → Job detail · Last retry or cancel: complete result (JSON) | minor | Corrected | `packages/admin/src/activity.tsx:826` | `packages/admin/src/activity.tsx:781` |
| 015 | Activity → Usage · Failed report | major | Corrected | `packages/admin/src/usage.tsx:129` | `packages/admin/src/usage.tsx:664` |
| 016 | Activity → Usage · Failed index list | major | Corrected | `packages/admin/src/usage.tsx:236` | `packages/admin/src/usage.tsx:664` |
| 017 | Activity → Usage · Recording policy | major | Corrected | `packages/admin/src/usage.tsx:313` | `packages/admin/src/usage.tsx:664` |
| 018 | Activity → Usage · Index picker | minor | Corrected | `packages/admin/src/usage.tsx:761` | `packages/admin/src/usage.tsx:664` |
| 019 | Activity → Usage · Manual filter | blocker | Corrected | `packages/admin/src/usage.tsx:801` | `packages/admin/src/usage.tsx:664` |
| 020 | Activity → Usage → Usage report · Complete policy result (JSON) | minor | Corrected | `packages/admin/src/usage.tsx:828` | `packages/admin/src/usage.tsx:664` |
| 021 | Activity → Usage → Usage report · Complete report result (JSON) | minor | Corrected | `packages/admin/src/usage.tsx:842` | `packages/admin/src/usage.tsx:664` |
| 022 | Activity → Usage → Usage report · Report text and complete result | minor | Corrected | `packages/admin/src/usage.tsx:873` | `packages/admin/src/usage.tsx:664` |
| 023 | Activity → Usage → Usage report · Settings | minor | Corrected | `packages/admin/src/usage.tsx:899` | `packages/admin/src/usage.tsx:857` |
| 024 | Agents → Agent settings · Setting label | major | Outside released route | `packages/admin/src/settings.tsx:127` | `packages/admin/src/app.tsx:456` |
| 025 | Agents → Agent settings · Effective values | major | Outside released route | `packages/admin/src/settings.tsx:171` | `packages/admin/src/app.tsx:456` |
| 026 | Agents → Agent settings · Settings identity | major | Outside released route | `packages/admin/src/settings.tsx:172` | `packages/admin/src/app.tsx:456` |
| 027 | Agents → Agent settings · Invalid settings | major | Corrected | `packages/admin/src/settings.tsx:182` | `packages/admin/src/settings.tsx:162` |
| 028 | Agents → Agent settings · Invalid settings | major | Corrected | `packages/admin/src/settings.tsx:184` | `packages/admin/src/settings.tsx:162` |
| 029 | Agents → Agent settings · Plan validation | major | Outside released route | `packages/admin/src/settings.tsx:266` | `packages/admin/src/app.tsx:456` |
| 030 | Agents → Agent settings · Read-only settings | major | Corrected | `packages/admin/src/settings.tsx:301` | `packages/admin/src/settings.tsx:355` |
| 031 | Agents → Agent settings · Read-only revision | major | Corrected | `packages/admin/src/settings.tsx:312` | `packages/admin/src/settings.tsx:355` |
| 032 | Agents → Agent settings · Read-only digest | major | Corrected | `packages/admin/src/settings.tsx:313` | `packages/admin/src/settings.tsx:355` |
| 033 | Agents → Agent settings · Read-only values | major | Corrected | `packages/admin/src/settings.tsx:319` | `packages/admin/src/settings.tsx:355` |
| 034 | Agents → Agent settings → Profiles · Failure alert | major | Corrected | `packages/admin/src/AgentProfiles.tsx:81` | `packages/admin/src/settings.tsx:233` |
| 035 | Agents → Agent settings → Profiles · Offline profiles | major | Corrected | `packages/admin/src/AgentProfiles.tsx:85` | `packages/admin/src/settings.tsx:233` |
| 036 | Agents → Agent settings → Profiles · Permission changes | major | Corrected | `packages/admin/src/AgentProfiles.tsx:87` | `packages/admin/src/settings.tsx:233` |
| 037 | Agents → Agent settings → Profiles · Skill actions | major | Corrected | `packages/admin/src/AgentProfiles.tsx:104` | `packages/admin/src/settings.tsx:233` |
| 038 | Agents → Connection status · Complete endpoint result (JSON) | minor | Corrected | `packages/admin/src/agents.tsx:299` | `packages/admin/src/agents.tsx:152` |
| 039 | Agents → Connection, endpoint or manual configuration · Problem message | major | Corrected | `packages/admin/src/agents.tsx:83` | `packages/admin/src/agents.tsx:638` |
| 040 | Agents → Connection, endpoint or manual configuration · Mode explanation | major | Corrected | `packages/admin/src/agents.tsx:193` | `packages/admin/src/agents.tsx:638` |
| 041 | Agents → Connection, endpoint or manual configuration · Setup instructions | major | Corrected | `packages/admin/src/agents.tsx:204` | `packages/admin/src/agents.tsx:638` |
| 042 | Agents → Connection, endpoint or manual configuration · Scope instructions | blocker | Corrected | `packages/admin/src/agents.tsx:211` | `packages/admin/src/agents.tsx:638` |
| 043 | Agents → Connection, endpoint or manual configuration · Default scope failure | major | Corrected | `packages/admin/src/agents.tsx:215` | `packages/admin/src/agents.tsx:638` |
| 044 | Agents → Connection, endpoint or manual configuration · Default removal | major | Corrected | `packages/admin/src/agents.tsx:224` | `packages/admin/src/agents.tsx:638` |
| 045 | Agents → Connection, endpoint or manual configuration · Endpoint status | major | Corrected | `packages/admin/src/agents.tsx:271` | `packages/admin/src/agents.tsx:152` |
| 046 | Agents → Connection, endpoint or manual configuration · Claude setup | major | Corrected | `packages/admin/src/agents.tsx:328` | `packages/admin/src/agents.tsx:638` |
| 047 | Agents → Connection, endpoint or manual configuration · Codex setup | major | Corrected | `packages/admin/src/agents.tsx:339` | `packages/admin/src/agents.tsx:638` |
| 048 | Agents → Connection, endpoint or manual configuration · VS Code setup | major | Corrected | `packages/admin/src/agents.tsx:349` | `packages/admin/src/agents.tsx:638` |
| 049 | Agents → Connection, endpoint or manual configuration · Custom client setup | major | Corrected | `packages/admin/src/agents.tsx:374` | `packages/admin/src/agents.tsx:638` |
| 050 | Agents → Connection, endpoint or manual configuration · Detected clients | major | Corrected | `packages/admin/src/agents.tsx:447` | `packages/admin/src/agents.tsx:350` |
| 051 | Agents → Installed clients · State | minor | Corrected | `packages/admin/src/agents.tsx:451` | `packages/admin/src/agents.tsx:350` |
| 052 | Agents → Settings · Complete read result (JSON) | minor | Outside released route | `packages/admin/src/settings.tsx:190` | `packages/admin/src/app.tsx:456` |
| 053 | Agents → Settings · Complete apply result (JSON) | minor | Outside released route | `packages/admin/src/settings.tsx:282` | `packages/admin/src/app.tsx:456` |
| 054 | Agents → Settings → Read-only settings · Complete read result (JSON) | minor | Corrected | `packages/admin/src/settings.tsx:315` | `packages/admin/src/settings.tsx:355` |
| 055 | Agents → Workspace defaults · Saved indexes | major | Corrected | `packages/admin/src/workspaceDefaults.tsx:100` | `packages/admin/src/workspaceDefaults.tsx:233` |
| 056 | Agents → Workspace defaults · Saved sets | major | Corrected | `packages/admin/src/workspaceDefaults.tsx:101` | `packages/admin/src/workspaceDefaults.tsx:233` |
| 057 | Agents → Workspace defaults · Workspace-defaults.json | minor | Corrected | `packages/admin/src/workspaceDefaults.tsx:106` | `packages/admin/src/workspaceDefaults.tsx:233` |
| 058 | Agents → Workspace defaults · Folders | major | Corrected | `packages/admin/src/workspaceDefaults.tsx:109` | `packages/admin/src/workspaceDefaults.tsx:257` |
| 059 | Agents → Workspace defaults · Indexes | blocker | Corrected | `packages/admin/src/workspaceDefaults.tsx:112` | `packages/admin/src/workspaceDefaults.tsx:233` |
| 060 | Agents → Workspace defaults · Sets | blocker | Corrected | `packages/admin/src/workspaceDefaults.tsx:115` | `packages/admin/src/workspaceDefaults.tsx:233` |
| 061 | Any Management page → Previous changes · Prepared-action.json | minor | Corrected | `packages/admin/src/preparedActions.tsx:28` | `packages/admin/src/render.tsx:179` |
| 062 | Any Management page → Previous changes · Prepared-action-outcome.json | minor | Corrected | `packages/admin/src/preparedActions.tsx:30` | `packages/admin/src/render.tsx:179` |
| 063 | Any page → Original prepared actions · Recovery heading | major | Corrected | `packages/admin/src/preparedActions.tsx:21` | `packages/admin/src/render.tsx:179` |
| 064 | Any task using the Admin outcome renderer · Pending message | major | Corrected | `packages/admin/src/render.tsx:118` | `packages/admin/src/render.tsx:179` |
| 065 | Any task using the Admin outcome renderer · Failure heading | major | Corrected | `packages/admin/src/render.tsx:148` | `packages/admin/src/render.tsx:179` |
| 066 | Any task using the Admin outcome renderer · Request confirmation | major | Corrected | `packages/admin/src/render.tsx:167` | `packages/admin/src/render.tsx:179` |
| 067 | Help → Live service Help · Tool catalog: complete result (JSON) | major | Corrected | `packages/admin/src/help.tsx:390` | `packages/admin/src/browserServiceHelp.tsx:7` |
| 068 | Help → Live service Help · Tool help | major | Corrected | `packages/admin/src/help.tsx:412` | `packages/admin/src/browserServiceHelp.tsx:7` |
| 069 | Help → Live service Help / tool reference · Problem alert | major | Corrected | `packages/admin/src/help.tsx:84` | `packages/admin/src/browserServiceHelp.tsx:7` |
| 070 | Help → Live service Help / tool reference · Tool documentation | major | Corrected | `packages/admin/src/help.tsx:161` | `packages/admin/src/browserServiceHelp.tsx:7` |
| 071 | Help → Live service Help / tool reference · Tool parameter reference | major | Corrected | `packages/admin/src/help.tsx:195` | `packages/admin/src/browserServiceHelp.tsx:7` |
| 072 | Help → Live service Help / tool reference · Topic tooltip | minor | Corrected | `packages/admin/src/help.tsx:353` | `packages/admin/src/browserServiceHelp.tsx:7` |
| 073 | Help → Live service Help / tool reference · Tool directory | major | Corrected | `packages/admin/src/help.tsx:380` | `packages/admin/src/browserServiceHelp.tsx:7` |
| 074 | Help → Live service Help / tool reference · Topic metadata | major | Corrected | `packages/admin/src/help.tsx:443` | `packages/admin/src/browserServiceHelp.tsx:7` |
| 075 | Help → Live service Help → Open article · Airk-help-sections.json | major | Corrected | `packages/admin/src/help.tsx:461` | `packages/admin/src/browserServiceHelp.tsx:7` |
| 076 | Help → Offline guides · Tool catalog | major | Corrected | `packages/admin/src/bundledHelpView.tsx:57` | `packages/admin/src/browserServiceHelp.tsx:7` |
| 077 | Help → Search Help · Lookup selector | major | Corrected | `packages/admin/src/serviceHelp.tsx:75` | `packages/admin/src/browserServiceHelp.tsx:7` |
| 078 | Help → Search Help · Exact-name field | major | Corrected | `packages/admin/src/serviceHelp.tsx:81` | `packages/admin/src/browserServiceHelp.tsx:7` |
| 079 | Help → Search Help · Limited results | minor | Corrected | `packages/admin/src/serviceHelp.tsx:93` | `packages/admin/src/browserServiceHelp.tsx:7` |
| 080 | Help → Search Help · Article metadata | major | Corrected | `packages/admin/src/serviceHelp.tsx:99` | `packages/admin/src/browserServiceHelp.tsx:7` |
| 081 | Help → Search Help · Related documents | major | Corrected | `packages/admin/src/serviceHelp.tsx:113` | `packages/admin/src/browserServiceHelp.tsx:7` |
| 082 | Help → Search Help · Help history | major | Corrected | `packages/admin/src/serviceHelp.tsx:120` | `packages/admin/src/browserServiceHelp.tsx:7` |
| 083 | Help → Search Help → failed request · Search error | major | Corrected | `packages/admin/src/browserServiceHelp.tsx:14` | `packages/admin/src/browserServiceHelp.tsx:7` |
| 084 | Indexes → Index library · Index row | major | Corrected | `packages/admin/src/indexLibrary.tsx:147` | `packages/admin/src/indexLibrary.tsx:325` |
| 085 | Indexes → Index library · Index set row | major | Corrected | `packages/admin/src/indexLibrary.tsx:164` | `packages/admin/src/indexLibrary.tsx:325` |
| 086 | Indexes → Index library · Membership row | major | Corrected | `packages/admin/src/indexLibrary.tsx:178` | `packages/admin/src/indexLibrary.tsx:325` |
| 087 | Indexes → Index library · Item identity | major | Corrected | `packages/admin/src/indexLibrary.tsx:209` | `packages/admin/src/indexLibrary.tsx:1808` |
| 088 | Indexes → Index library · Catalog heading | major | Corrected | `packages/admin/src/indexLibrary.tsx:424` | `packages/admin/src/indexLibrary.tsx:1808` |
| 089 | Indexes → Index library · Review hint | major | Corrected | `packages/admin/src/indexLibrary.tsx:472` | `packages/admin/src/indexLibrary.tsx:325` |
| 090 | Indexes → Index library · Setup review | major | Corrected | `packages/admin/src/indexLibrary.tsx:830` | `packages/admin/src/indexLibrary.tsx:325` |
| 091 | Indexes → Index library · Setup review digest | major | Corrected | `packages/admin/src/indexLibrary.tsx:834` | `packages/admin/src/indexLibrary.tsx:325` |
| 092 | Indexes → Index library · Setup result | major | Corrected | `packages/admin/src/indexLibrary.tsx:889` | `packages/admin/src/indexLibrary.tsx:273` |
| 093 | Indexes → Index library · Advanced setup field | major | Corrected | `packages/admin/src/indexLibrary.tsx:1030` | `packages/admin/src/indexLibrary.tsx:273` |
| 094 | Indexes → Index library · Advanced setup field | major | Corrected | `packages/admin/src/indexLibrary.tsx:1041` | `packages/admin/src/indexLibrary.tsx:273` |
| 095 | Indexes → Index library · Setup status | minor | Corrected | `packages/admin/src/indexLibrary.tsx:1093` | `packages/admin/src/indexLibrary.tsx:273` |
| 096 | Indexes → Index library · Add member dialog | blocker | Corrected | `packages/admin/src/indexLibrary.tsx:1221` | `packages/admin/src/indexLibrary.tsx:273` |
| 097 | Indexes → Index library · Index set detail title | major | Corrected | `packages/admin/src/indexLibrary.tsx:1290` | `packages/admin/src/indexLibrary.tsx:273` |
| 098 | Indexes → Index library · Make readable failure | major | Corrected | `packages/admin/src/indexLibrary.tsx:1712` | `packages/admin/src/indexLibrary.tsx:273` |
| 099 | Indexes → Index library · Source editor | blocker | Corrected | `packages/admin/src/indexLibrary.tsx:1806` | `packages/admin/src/indexLibrary.tsx:273` |
| 100 | Indexes → Index library · Exclusion editor | blocker | Corrected | `packages/admin/src/indexLibrary.tsx:1834` | `packages/admin/src/indexLibrary.tsx:273` |
| 101 | Indexes → Index library · Pending source change | blocker | Corrected | `packages/admin/src/indexLibrary.tsx:1880` | `packages/admin/src/indexLibrary.tsx:273` |
| 102 | Indexes → Index library · Source policy resume | blocker | Corrected | `packages/admin/src/indexLibrary.tsx:1970` | `packages/admin/src/indexLibrary.tsx:273` |
| 103 | Indexes → Index library · Index detail title | major | Corrected | `packages/admin/src/indexLibrary.tsx:2045` | `packages/admin/src/indexLibrary.tsx:273` |
| 104 | Indexes → Indexing progress · Progress: complete result (JSON) | minor | Corrected | `packages/admin/src/progress.tsx:347` | `packages/admin/src/indexLibrary.tsx:273` |
| 105 | Indexes → Original observation · Retained response | minor | Corrected | `packages/admin/src/CatalogObservation.tsx:41` | `packages/admin/src/indexLibrary.tsx:273` |
| 106 | Indexes → Project settings → Add folder → Model settings · Model catalog response | minor | Corrected | `packages/admin/src/CatalogProjectSettings.tsx:16` | `packages/admin/src/CatalogProjectSettings.tsx:308` |
| 107 | Indexes → Project settings → Add folder → Model settings · Model catalog response | minor | Corrected | `packages/admin/src/CatalogProjectSettings.tsx:17` | `packages/admin/src/CatalogProjectSettings.tsx:308` |
| 108 | Indexes → Project settings → Configuration · Project settings response | major | Corrected | `packages/admin/src/CatalogProjectSettings.tsx:77` | `packages/admin/src/CatalogProjectSettings.tsx:308` |
| 109 | Indexes → Project settings → Configuration · Project settings response | minor | Corrected | `packages/admin/src/CatalogProjectSettings.tsx:78` | `packages/admin/src/CatalogProjectSettings.tsx:308` |
| 110 | Indexes → Project settings → Configuration · Review | major | Corrected | `packages/admin/src/CatalogProjectSettings.tsx:84` | `packages/admin/src/CatalogProjectSettings.tsx:325` |
| 111 | Indexes → Project settings → Configuration · Index-action.json | major | Corrected | `packages/admin/src/CatalogProjectSettings.tsx:98` | `packages/admin/src/CatalogProjectSettings.tsx:199` |
| 112 | Indexes → Project settings → Configuration · Index-action.json | minor | Corrected | `packages/admin/src/CatalogProjectSettings.tsx:100` | `packages/admin/src/CatalogProjectSettings.tsx:241` |
| 113 | Indexes → Project settings → Index detail → Rebuild · Retained response | major | Corrected | `packages/admin/src/CatalogProjectSettings.tsx:46` | `packages/admin/src/CatalogProjectSettings.tsx:199` |
| 114 | Indexes → select index → Project settings · View selector | major | Corrected | `packages/admin/src/CatalogProjectSettings.tsx:73` | `packages/admin/src/CatalogProjectSettings.tsx:308` |
| 115 | Indexes → select index → Project settings · Change configuration | blocker | Corrected | `packages/admin/src/CatalogProjectSettings.tsx:80` | `packages/admin/src/CatalogProjectSettings.tsx:308` |
| 116 | Indexes → select index → Project settings · Watch status | major | Corrected | `packages/admin/src/CatalogProjectSettings.tsx:88` | `packages/admin/src/CatalogProjectSettings.tsx:308` |
| 117 | Indexes and sources → Add a folder → Apply setup · Apply | major | Corrected | `packages/admin/src/indexLibrary.tsx:865` | `packages/admin/src/indexLibrary.tsx:929` |
| 118 | Indexes and sources → Add a folder → Apply setup · Receipt | major | Corrected | `packages/admin/src/indexLibrary.tsx:893` | `packages/admin/src/indexLibrary.tsx:929` |
| 119 | Indexes and sources → Add a folder → Setup draft · Draft | major | Corrected | `packages/admin/src/indexLibrary.tsx:1128` | `packages/admin/src/indexLibrary.tsx:929` |
| 120 | Indexes and sources → Apply catalog change · Apply | major | Corrected | `packages/admin/src/indexLibrary.tsx:645` | `packages/admin/src/indexLibrary.tsx:509` |
| 121 | Indexes and sources → Apply catalog change · Receipt | major | Corrected | `packages/admin/src/indexLibrary.tsx:658` | `packages/admin/src/indexLibrary.tsx:509` |
| 122 | Indexes and sources → Catalog page · Visible state | minor | Corrected | `packages/admin/src/indexLibrary.tsx:440` | `packages/admin/src/indexLibrary.tsx:702` |
| 123 | Indexes and sources → Index detail → Make readable · State | major | Corrected | `packages/admin/src/indexLibrary.tsx:1756` | `packages/admin/src/indexLibrary.tsx:702` |
| 124 | Indexes and sources → Index detail → Pending source change · Begin operation | major | Corrected | `packages/admin/src/indexLibrary.tsx:1878` | `packages/admin/src/indexLibrary.tsx:1984` |
| 125 | Indexes and sources → Index detail → Pending source change · Observation | major | Corrected | `packages/admin/src/indexLibrary.tsx:1897` | `packages/admin/src/indexLibrary.tsx:1984` |
| 126 | Indexes and sources → Index detail → Pending source change · Resolve | major | Corrected | `packages/admin/src/indexLibrary.tsx:1898` | `packages/admin/src/indexLibrary.tsx:1984` |
| 127 | Indexes and sources → Index detail → Resume source processing · Status | major | Corrected | `packages/admin/src/indexLibrary.tsx:1967` | `packages/admin/src/indexLibrary.tsx:2183` |
| 128 | Indexes and sources → Index detail → Resume source processing · Shown resume | major | Corrected | `packages/admin/src/indexLibrary.tsx:1992` | `packages/admin/src/indexLibrary.tsx:2183` |
| 129 | Indexes and sources → Index detail → Resume source processing · Shown receipt | major | Corrected | `packages/admin/src/indexLibrary.tsx:1993` | `packages/admin/src/indexLibrary.tsx:2183` |
| 130 | Indexes and sources → Index detail → Retire · Evidence | major | Corrected | `packages/admin/src/indexLibrary.tsx:1922` | `packages/admin/src/indexLibrary.tsx:2037` |
| 131 | Indexes and sources → Index details · Detail | major | Corrected | `packages/admin/src/indexLibrary.tsx:2066` | `packages/admin/src/indexLibrary.tsx:1266` |
| 132 | Indexes and sources → Index set details · Detail | major | Corrected | `packages/admin/src/indexLibrary.tsx:1302` | `packages/admin/src/indexLibrary.tsx:1266` |
| 133 | Indexes and sources → Index sets → Add member · Sources | major | Corrected | `packages/admin/src/indexLibrary.tsx:1237` | `packages/admin/src/indexLibrary.tsx:1266` |
| 134 | Indexes and sources → Index status · Retained response | minor | Corrected | `packages/admin/src/indexLibrary.tsx:361` | `packages/admin/src/indexLibrary.tsx:444` |
| 135 | Indexes and sources → Review a catalog change · Draft | major | Corrected | `packages/admin/src/indexLibrary.tsx:697` | `packages/admin/src/indexLibrary.tsx:444` |
| 136 | Jobs and logs → Logs · Filter | major | Corrected | `packages/admin/src/pages.tsx:478` | `packages/admin/src/logs.tsx:94` |
| 137 | Jobs and logs → Logs · Job filter | major | Corrected | `packages/admin/src/pages.tsx:490` | `packages/admin/src/logs.tsx:94` |
| 138 | Jobs and logs → Logs · Log row | major | Corrected | `packages/admin/src/pages.tsx:501` | `packages/admin/src/logs.tsx:94` |
| 139 | Management → Jobs and logs → Logs · Logs | major | Corrected | `packages/admin/src/pages.tsx:508` | `packages/admin/src/logs.tsx:94` |
| 140 | Management → Local scoring status · State | major | Corrected | `packages/admin/src/pages.tsx:423` | `packages/admin/src/logs.tsx:94` |
| 141 | Management → Operation result · Retained response | minor | Corrected | `packages/admin/src/render.tsx:130` | `packages/admin/src/render.tsx:179` |
| 142 | Management → Operation result · Retained response | minor | Corrected | `packages/admin/src/render.tsx:157` | `packages/admin/src/render.tsx:179` |
| 143 | Management → Operation result · Retained response | minor | Corrected | `packages/admin/src/render.tsx:178` | `packages/admin/src/render.tsx:179` |
| 144 | Management → Overview · Health | major | Corrected | `packages/admin/src/pages.tsx:84` | `packages/admin/src/app.tsx:445` |
| 145 | Management → Overview · Indexes | major | Corrected | `packages/admin/src/pages.tsx:111` | `packages/admin/src/app.tsx:445` |
| 146 | Management → Overview · Workers | major | Corrected | `packages/admin/src/pages.tsx:138` | `packages/admin/src/app.tsx:445` |
| 147 | Management → Service → Recovery · Items after binding (optional) | major | Corrected | `packages/admin/src/pages.tsx:230` | `packages/admin/src/service.tsx:109` |
| 148 | Management → Service → Recovery · Items | major | Corrected | `packages/admin/src/pages.tsx:244` | `packages/admin/src/service.tsx:109` |
| 149 | Management → Service → Start at sign-in · Login | major | Corrected | `packages/admin/src/pages.tsx:270` | `packages/admin/src/service.tsx:223` |
| 150 | Management → Service → Storage → Review cleanup · Plan | major | Corrected | `packages/admin/src/pages.tsx:169` | `packages/admin/src/service.tsx:186` |
| 151 | Management → Service → Storage → Review cleanup · Purge | major | Corrected | `packages/admin/src/pages.tsx:188` | `packages/admin/src/service.tsx:109` |
| 152 | Management → Service → Storage inventory · Inventory | major | Corrected | `packages/admin/src/pages.tsx:205` | `packages/admin/src/service.tsx:109` |
| 153 | Management → Service and recovery → Lifecycle · Resources | minor | Corrected | `packages/admin/src/pages.tsx:380` | `packages/admin/src/service.tsx:310` |
| 154 | Management → Service and recovery → Lifecycle · Lifecycle state | major | Corrected | `packages/admin/src/pages.tsx:401` | `packages/admin/src/service.tsx:340` |
| 155 | Overview → Indexes and Workers · Pagination | major | Corrected | `packages/admin/src/pages.tsx:90` | `packages/admin/src/app.tsx:445` |
| 156 | Overview → Indexes and Workers · Workers filter | blocker | Corrected | `packages/admin/src/pages.tsx:116` | `packages/admin/src/app.tsx:445` |
| 157 | Project → Agents → Workbench trail sessions · Recorded sessions | blocker | Corrected | `packages/admin/src/AgentTrailSessions.tsx:65` | `packages/admin/src/AgentTrailSessions.tsx:93` |
| 158 | Project → Agents → Workbench trail sessions · Trail read | major | Corrected | `packages/admin/src/AgentTrailSessions.tsx:69` | `packages/admin/src/AgentTrailSessions.tsx:93` |
| 159 | Review → Git changes / Impact / Test candidates · Candidate card | blocker | Outside released route | `packages/admin/src/ReviewScreen.tsx:49` | `packages/admin/src/app.tsx:470` |
| 160 | Review → Git changes / Impact / Test candidates · Combined review | major | Outside released route | `packages/admin/src/ReviewScreen.tsx:51` | `packages/admin/src/app.tsx:470` |
| 161 | Search → Code / Documents / Evidence → guided read · Document fact kind | major | Outside released route | `packages/admin/src/EvidenceToolsScreen.tsx:72` | `packages/admin/src/app.tsx:470` |
| 162 | Search → Code / Documents / Evidence → guided read · Native arguments | blocker | Outside released route | `packages/admin/src/EvidenceToolsScreen.tsx:75` | `packages/admin/src/app.tsx:470` |
| 163 | Search → Code / Documents / Evidence → guided read · Fact and citation | major | Outside released route | `packages/admin/src/EvidenceToolsScreen.tsx:80` | `packages/admin/src/app.tsx:470` |
| 164 | Search → Code / Documents / Evidence → guided read · File facts | major | Outside released route | `packages/admin/src/EvidenceToolsScreen.tsx:84` | `packages/admin/src/app.tsx:470` |
| 165 | Search → Code / Documents / Evidence → guided read · Read result | major | Outside released route | `packages/admin/src/EvidenceToolsScreen.tsx:89` | `packages/admin/src/app.tsx:470` |
| 166 | Search → Evidence desk / Run activity · Partial report | major | Corrected | `packages/admin/src/impact/BrowserImpact.tsx:227` | `packages/admin/src/impact/BrowserImpact.tsx:316` |
| 167 | Search → Evidence desk / Run activity · Inspection history | minor | Corrected | `packages/admin/src/impact/BrowserImpact.tsx:229` | `packages/admin/src/impact/BrowserImpact.tsx:316` |
| 168 | Search → Indexed evidence · State | major | Outside released route | `packages/admin/src/SearchScreen.tsx:218` | `packages/admin/src/app.tsx:470` |
| 169 | Search → Indexed evidence · State | minor | Outside released route | `packages/admin/src/SearchScreen.tsx:219` | `packages/admin/src/app.tsx:470` |
| 170 | Search → Indexed evidence · Result toolbar | major | Outside released route | `packages/admin/src/SearchScreen.tsx:249` | `packages/admin/src/app.tsx:470` |
| 171 | Search → Indexed evidence · Scope label | major | Outside released route | `packages/admin/src/SearchScreen.tsx:252` | `packages/admin/src/app.tsx:470` |
| 172 | Search → Indexed evidence · Top-level facts | major | Outside released route | `packages/admin/src/SearchScreen.tsx:254` | `packages/admin/src/app.tsx:470` |
| 173 | Search → Indexed evidence · Retained response | minor | Outside released route | `packages/admin/src/SearchScreen.tsx:271` | `packages/admin/src/app.tsx:470` |
| 174 | Search → Indexed evidence · Per-member citation | minor | Outside released route | `packages/admin/src/SearchScreen.tsx:288` | `packages/admin/src/app.tsx:470` |
| 175 | Search → Indexed evidence · Per-member status | major | Outside released route | `packages/admin/src/SearchScreen.tsx:296` | `packages/admin/src/app.tsx:470` |
| 176 | Search → Indexed evidence · Airk-search-member.json | minor | Outside released route | `packages/admin/src/SearchScreen.tsx:298` | `packages/admin/src/app.tsx:470` |
| 177 | Search → Indexed evidence · Whole result | minor | Outside released route | `packages/admin/src/SearchScreen.tsx:302` | `packages/admin/src/app.tsx:470` |
| 178 | Search → Indexed evidence · Source list loading | minor | Outside released route | `packages/admin/src/SearchScreen.tsx:329` | `packages/admin/src/app.tsx:470` |
| 179 | Search → Indexed evidence · View.catalog | minor | Outside released route | `packages/admin/src/SearchScreen.tsx:335` | `packages/admin/src/app.tsx:470` |
| 180 | Search → Indexed evidence · Scope details | major | Outside released route | `packages/admin/src/SearchScreen.tsx:335` | `packages/admin/src/app.tsx:470` |
| 181 | Search → Indexed evidence · Advanced search form | blocker | Outside released route | `packages/admin/src/SearchScreen.tsx:341` | `packages/admin/src/app.tsx:470` |
| 182 | Search → Indexed evidence · Latest read receipt | minor | Outside released route | `packages/admin/src/SearchScreen.tsx:346` | `packages/admin/src/app.tsx:470` |
| 183 | Service → Lifecycle outcome → Stop/restart status · Original stop or restart response | minor | Corrected | `packages/admin/src/app.tsx:162` | `packages/admin/src/service.tsx:182` |
| 184 | Service → Lifecycle outcome → Stop/restart status · Prepared request and acknowledgement | minor | Corrected | `packages/admin/src/app.tsx:163` | `packages/admin/src/service.tsx:182` |
| 185 | Service → Recovery · Plan lookup | blocker | Corrected | `packages/admin/src/pages.tsx:225` | `packages/admin/src/service.tsx:182` |
| 186 | Service → Recovery · Plan items pagination | major | Corrected | `packages/admin/src/pages.tsx:232` | `packages/admin/src/service.tsx:182` |
| 187 | Service → Recovery → Create a verification plan · Target | blocker | Corrected | `packages/admin/src/verificationPlan.tsx:31` | `packages/admin/src/service.tsx:182` |
| 188 | Service → Recovery → Create verification plan · Outcome | major | Corrected | `packages/admin/src/verificationPlan.tsx:35` | `packages/admin/src/service.tsx:182` |
| 189 | Service → Startup and previous exit · Remove at login | major | Corrected | `packages/admin/src/pages.tsx:256` | `packages/admin/src/service.tsx:182` |
| 190 | Service → Startup and previous exit · Previous exit | major | Corrected | `packages/admin/src/pages.tsx:320` | `packages/admin/src/service.tsx:182` |
| 191 | Usage or Help → Shared view preview · Preview section | major | Outside released route | `packages/admin/src/pilotPane.tsx:36` | `packages/admin/src/app.tsx:470` |
| 579 | Manage or Investigate → Overview · Page heading | minor | Corrected | `packages/admin/src/browser.css:34` | `packages/admin/src/browser.css:101` |
| 580 | Manage or Investigate → Index library · Page heading | minor | Corrected | `packages/admin/src/browser.css:34` | `packages/admin/src/app.tsx:447` |
| 581 | Manage or Investigate → Activity · Page heading | minor | Corrected | `packages/admin/src/browser.css:34` | `packages/admin/src/app.tsx:447` |
| 582 | Manage or Investigate → Agents · Page heading | minor | Corrected | `packages/admin/src/browser.css:34` | `packages/admin/src/app.tsx:447` |
| 583 | Manage or Investigate → Agent settings · Page heading | minor | Corrected | `packages/admin/src/browser.css:34` | `packages/admin/src/app.tsx:447` |
| 584 | Manage or Investigate → Storage · Page heading | minor | Corrected | `packages/admin/src/browser.css:34` | `packages/admin/src/app.tsx:447` |
| 585 | Manage or Investigate → Recovery · Page heading | minor | Corrected | `packages/admin/src/browser.css:34` | `packages/admin/src/app.tsx:447` |
| 586 | Manage or Investigate → Service · Page heading | minor | Corrected | `packages/admin/src/browser.css:34` | `packages/admin/src/app.tsx:447` |
| 587 | Manage or Investigate → Logs · Page heading | minor | Corrected | `packages/admin/src/browser.css:34` | `packages/admin/src/app.tsx:447` |
| 588 | Manage or Investigate → Usage · Page heading | minor | Corrected | `packages/admin/src/browser.css:34` | `packages/admin/src/app.tsx:447` |
| 589 | Manage or Investigate → Search · Page heading | minor | Corrected | `packages/admin/src/browser.css:34` | `packages/admin/src/browser.css:101` |
| 590 | Manage or Investigate → Help · Page heading | minor | Corrected | `packages/admin/src/browser.css:34` | `packages/admin/src/browser.css:101` |
| 591 | Manage or Investigate → Records · Page heading | minor | Corrected | `packages/admin/src/browser.css:34` | `packages/admin/src/app.tsx:447` |
| 592 | Manage or Investigate → Local scoring · Page heading | minor | Corrected | `packages/admin/src/browser.css:34` | `packages/admin/src/app.tsx:447` |
| 593 | Local Admin entry → expired or missing session · Session gate | major | Corrected | `packages/admin/src/app.css:79` | `packages/admin/src/browser.css:319` |
| 594 | Indexes → Workspaces and projects · Project rows | major | Corrected | `packages/admin/src/browser.css:82` | `packages/admin/src/app.tsx:447` |
| 595 | Management → Local scoring · Status column | major | Corrected | `packages/admin/src/browser.css:87` | `packages/admin/src/app.tsx:447` |
| 596 | Help → Release search · Search form | major | Corrected | `packages/admin/src/browser.css:95` | `packages/admin/src/serviceHelp.tsx:257` |
| 597 | Help → Bundled topics · Topic search field | major | Corrected | `packages/admin/src/browser.css:96` | `packages/admin/src/serviceHelp.tsx:257` |

### Browser Workbench

| ID | Route and element | Severity | Disposition | Original source | Sealed implementation or route |
| ---: | --- | --- | --- | --- | --- |
| 192 | Help / Workbench → Report feedback · Submission outcome | major | Corrected | `packages/admin/src/BrowserFeedback.tsx:154` | `packages/admin/src/BrowserFeedback.tsx:159` |
| 193 | Help / Workbench → Report feedback · Problem text | major | Corrected | `packages/admin/src/BrowserFeedback.tsx:157` | `packages/admin/src/BrowserFeedback.tsx:159` |
| 194 | Help / Workbench → Report feedback · Absent helper | major | Corrected | `packages/admin/src/BrowserFeedback.tsx:158` | `packages/admin/src/BrowserFeedback.tsx:159` |
| 195 | Project picker → Project space · Workspace label | major | Corrected | `packages/admin/src/projectSpace.ts:51` | `packages/admin/src/projectSpace.ts:49` |
| 196 | Workbench → Agent conversation → Outgoing preview · Attachment fingerprint | minor | Corrected | `packages/admin/src/BrowserComposer.tsx:78` | `packages/admin/src/BrowserComposer.tsx:551` |
| 197 | Workbench → Agent conversation → Outgoing preview · Screen context origin | major | Corrected | `packages/admin/src/BrowserComposer.tsx:97` | `packages/admin/src/BrowserComposer.tsx:551` |
| 198 | Workbench → Agent conversation → Outgoing preview · Read scope | major | Corrected | `packages/admin/src/BrowserComposer.tsx:98` | `packages/admin/src/BrowserComposer.tsx:551` |
| 199 | Workbench → Agent conversation → Outgoing preview · Source publication | major | Corrected | `packages/admin/src/BrowserComposer.tsx:101` | `packages/admin/src/BrowserComposer.tsx:551` |
| 200 | Workbench → Agent conversation → Outgoing preview · Missing helper | major | Corrected | `packages/admin/src/BrowserComposer.tsx:541` | `packages/admin/src/BrowserComposer.tsx:551` |
| 201 | Workbench → Edit context · Source stamp | major | Corrected | `packages/admin/src/ComposerContext.tsx:37` | `packages/admin/src/ComposerContext.tsx:60` |
| 202 | Workbench → Evidence · Citation checks | major | Corrected | `packages/admin/src/WorkbenchEvidenceScreen.tsx:158` | `packages/admin/src/WorkbenchEvidenceScreen.tsx:139` |
| 203 | Workbench → Evidence · Read packet | major | Corrected | `packages/admin/src/WorkbenchEvidenceScreen.tsx:161` | `packages/admin/src/WorkbenchEvidenceScreen.tsx:139` |
| 204 | Workbench → Evidence → Check citations · Citation input | major | Corrected | `packages/admin/src/WorkbenchEvidenceScreen.tsx:149` | `packages/admin/src/WorkbenchEvidenceScreen.tsx:139` |
| 205 | Workbench → Evidence → Read evidence · Bad request validation | major | Corrected | `packages/admin/src/WorkbenchEvidenceScreen.tsx:106` | `packages/admin/src/WorkbenchEvidenceScreen.tsx:139` |
| 206 | Workbench → Evidence → Read evidence · Native arguments editor | blocker | Corrected | `packages/admin/src/WorkbenchEvidenceScreen.tsx:143` | `packages/admin/src/WorkbenchEvidenceScreen.tsx:139` |
| 207 | Workbench → Help → Service Help · Lookup mode | major | Corrected | `packages/admin/src/serviceHelp.tsx:75` | `packages/admin/src/serviceHelp.tsx:247` |
| 208 | Workbench → Help → Service Help · Article metadata | major | Corrected | `packages/admin/src/serviceHelp.tsx:99` | `packages/admin/src/serviceHelp.tsx:247` |
| 209 | Workbench → Help → Service Help · Related documents | major | Corrected | `packages/admin/src/serviceHelp.tsx:113` | `packages/admin/src/serviceHelp.tsx:247` |
| 210 | Workbench → Help → Service Help · Complete Help requests and responses | major | Corrected | `packages/admin/src/serviceHelp.tsx:120` | `packages/admin/src/serviceHelp.tsx:247` |
| 211 | Workbench → Local records · Known record lookup | major | Corrected | `packages/admin/src/ProjectRecords.tsx:234` | `packages/admin/src/ProjectRecords.tsx:254` |
| 212 | Workbench → Local records · Record field | major | Corrected | `packages/admin/src/ProjectRecords.tsx:242` | `packages/admin/src/ProjectRecords.tsx:254` |
| 213 | Workbench → Local records → Transfer · Bulk transfer | blocker | Corrected | `packages/admin/src/WorkbenchRecordTransfer.tsx:86` | `packages/admin/src/WorkbenchRecordTransfer.tsx:93` |
| 214 | Workbench → Local records → Transfer · Transfer source | major | Corrected | `packages/admin/src/WorkbenchRecordTransfer.tsx:95` | `packages/admin/src/WorkbenchRecordTransfer.tsx:93` |
| 215 | Workbench → Project tree → Open file · Partial listing | major | Corrected | `packages/admin/src/BrowserWorkbench.tsx:232` | `packages/admin/src/BrowserWorkbench.tsx:265` |
| 216 | Workbench → Project tree → Open file · Indexed file details | blocker | Corrected | `packages/admin/src/BrowserWorkbench.tsx:250` | `packages/admin/src/BrowserWorkbench.tsx:265` |
| 217 | Workbench → Recipes → Save search · Search arguments | blocker | Corrected | `packages/admin/src/WorkbenchRecipes.tsx:251` | `packages/admin/src/WorkbenchRecipes.tsx:293` |
| 218 | Workbench → Records → Run activity · Session field | blocker | Corrected | `packages/admin/src/ProjectRunActivity.tsx:67` | `packages/admin/src/ProjectRunActivity.tsx:119` |
| 219 | Workbench → Records → Run activity · Native receipt | major | Corrected | `packages/admin/src/ProjectRunActivity.tsx:87` | `packages/admin/src/ProjectRunActivity.tsx:119` |
| 220 | Workbench → Saved searches and workflow guides · Plan preview | blocker | Corrected | `packages/admin/src/WorkbenchRecipes.tsx:237` | `packages/admin/src/WorkbenchRecipes.tsx:293` |
| 221 | Workbench → Saved searches and workflow guides · Recipe result | minor | Corrected | `packages/admin/src/WorkbenchRecipes.tsx:314` | `packages/admin/src/WorkbenchGuideOutcome.tsx:43` |
| 222 | Workbench → Search → Inspect results · Indexed publication disclosure | major | Corrected | `packages/admin/src/WorkbenchSearchScreen.tsx:384` | `packages/admin/src/WorkbenchSearchScreen.tsx:496` |
| 223 | Workbench → Search → Inspect results · Coverage disclosure | minor | Corrected | `packages/admin/src/WorkbenchSearchScreen.tsx:413` | `packages/admin/src/WorkbenchSearchScreen.tsx:496` |
| 224 | Workbench → Search → Inspect results · Local scoring | major | Corrected | `packages/admin/src/WorkbenchSearchScreen.tsx:422` | `packages/admin/src/WorkbenchSearchScreen.tsx:496` |
| 225 | Workbench → Search → Inspect results · Indexed source outlines | major | Corrected | `packages/admin/src/WorkbenchSearchScreen.tsx:467` | `packages/admin/src/WorkbenchSearchScreen.tsx:496` |
| 226 | Workbench → Search → Inspect results · Search payload | major | Corrected | `packages/admin/src/WorkbenchSearchScreen.tsx:468` | `packages/admin/src/WorkbenchSearchScreen.tsx:496` |
| 598 | Workbench → Search · Search and result workspace | major | Corrected | `packages/admin/src/workbenchSearch.css:41` | `packages/ui/src/workbench/shell.css:192` |

### Shared UI

| ID | Route and element | Severity | Disposition | Original source | Sealed implementation or route |
| ---: | --- | --- | --- | --- | --- |
| 227 | Help → Bundled public tool reference · Schema description | major | Outside released route | `packages/ui/src/helpToolPresentation.ts:12` | `packages/admin/src/app.tsx:470` |
| 228 | Help → Bundled public tool reference · Tool definition | major | Outside released route | `packages/ui/src/helpToolPresentation.ts:17` | `packages/admin/src/app.tsx:470` |
| 229 | Jobs and logs → Usage → Report · Complete usage disclosures | minor | Outside released route | `packages/ui/src/usagePresentation.ts:20` | `packages/admin/src/app.tsx:470` |
| 230 | Jobs and logs → Usage → Report · Estimator fields | minor | Outside released route | `packages/ui/src/usagePresentation.ts:35` | `packages/admin/src/app.tsx:470` |
| 231 | Local scoring and Workbench → Search options · Model version | major | Corrected | `packages/vscode/src/scoringPresentation.ts:34` | `packages/vscode/src/scoringPresentation.ts:34` |
| 232 | Local scoring and Workbench → Search options · Context selection | major | Corrected | `packages/vscode/src/scoringPresentation.ts:76` | `packages/vscode/src/scoringPresentation.ts:34` |
| 233 | Local scoring and Workbench → Search options · Ranked result | minor | Corrected | `packages/vscode/src/scoringPresentation.ts:117` | `packages/vscode/src/scoringPresentation.ts:34` |
| 234 | Records → Review decisions → Save or reopen · Save confirmation | major | Corrected | `packages/ui/src/workbench/dispositionScreen.ts:131` | `packages/ui/src/workbench/dispositionScreen.ts:197` |
| 235 | Records → Review decisions → Save or reopen · Reopen field | blocker | Corrected | `packages/ui/src/workbench/dispositionScreen.ts:175` | `packages/ui/src/workbench/dispositionScreen.ts:197` |
| 236 | Usage / Help → Shared view preview · Complete read outcome | major | Outside released route | `packages/ui/src/pilotPresentation.ts:13` | `packages/admin/src/app.tsx:470` |
| 237 | Usage / Help → Shared view preview · Transport outcome | major | Outside released route | `packages/ui/src/pilotPresentation.ts:32` | `packages/admin/src/app.tsx:470` |
| 238 | Usage / Help → Shared view preview · Unsupported result | major | Outside released route | `packages/ui/src/pilotPresentation.ts:38` | `packages/admin/src/app.tsx:470` |
| 239 | Usage / Help → Shared view preview · Usage preview | blocker | Outside released route | `packages/ui/src/pilotPresentation.ts:40` | `packages/admin/src/app.tsx:470` |
| 240 | Usage / Help → Shared view preview · Article preview | major | Outside released route | `packages/ui/src/pilotPresentation.ts:43` | `packages/admin/src/app.tsx:470` |
| 241 | Workbench → Active project → Index row · Readiness badge | major | Corrected | `packages/ui/src/workbench/projectTree.ts:45` | `packages/ui/src/workbench/projectTree.ts:45` |
| 242 | Workbench → Active project → Index row · Search badge | major | Corrected | `packages/ui/src/workbench/projectTree.ts:47` | `packages/ui/src/workbench/projectTree.ts:45` |
| 243 | Workbench → Active project → Index row · Watch badge | major | Corrected | `packages/ui/src/workbench/projectTree.ts:48` | `packages/ui/src/workbench/projectTree.ts:45` |
| 244 | Workbench → Agent conversation → Activity · Event revision | minor | Corrected | `packages/ui/src/workbench/turnActivity.ts:200` | `packages/ui/src/workbench/roleReview.ts:163` |
| 245 | Workbench → Preview outgoing evidence · Revision label | minor | Corrected | `packages/ui/src/workbench/roleReview.ts:97` | `packages/ui/src/workbench/roleReview.ts:163` |
| 246 | Workbench → Preview outgoing evidence · Packet digest | minor | Corrected | `packages/ui/src/workbench/roleReview.ts:107` | `packages/ui/src/workbench/roleReview.ts:163` |
| 600 | Workbench → Task and source panes · Fixed minimums | major | Corrected | `packages/ui/src/workbench/shell.css:51` | `packages/ui/src/workbench/shell.css:192` |
| 601 | Workbench → Role tasks · Task and evidence panels | major | Corrected | `packages/ui/src/workbench/shell.css:49` | `packages/ui/src/workbench/shell.css:192` |
| 602 | Workbench → Agent conversation · Conversation and context tabs | major | Corrected | `packages/ui/src/workbench/shell.css:56` | `packages/ui/src/workbench/shell.css:192` |
| 603 | Workbench → Claim comparison · Claim rows | major | Corrected | `packages/ui/src/workbench/shell.css:76` | `packages/ui/src/workbench/shell.css:192` |

### VS Code Workbench

| ID | Route and element | Severity | Disposition | Original source | Sealed implementation or route |
| ---: | --- | --- | --- | --- | --- |
| 247 | Workbench → Evidence desk · Read operation picker | major | Corrected | `packages/vscode/src/workbench/evidenceWebview.ts:7` | `packages/vscode/src/editorWebview/editorShell.tsx:95` |
| 248 | Workbench → Evidence desk · Arguments field | blocker | Corrected | `packages/vscode/src/workbench/evidenceWebview.ts:8` | `packages/vscode/src/editorWebview/editorShell.tsx:95` |
| 249 | Workbench → Evidence desk · Citation check input | major | Corrected | `packages/vscode/src/workbench/evidenceWebview.ts:10` | `packages/vscode/src/editorWebview/editorShell.tsx:95` |
| 250 | Workbench → Evidence desk · Pagination | minor | Corrected | `packages/vscode/src/workbench/evidenceWebview.ts:13` | `packages/vscode/src/editorWebview/editorShell.tsx:95` |
| 251 | Workbench → Evidence desk · Search receipt | major | Corrected | `packages/vscode/src/workbench/evidenceWebview.ts:15` | `packages/vscode/src/editorWebview/editorShell.tsx:95` |
| 252 | Workbench → Evidence desk · Source verification | major | Corrected | `packages/vscode/src/workbench/evidenceWebview.ts:17` | `packages/vscode/src/editorWebview/editorShell.tsx:95` |
| 253 | Workbench → Evidence desk · Originating index picker | major | Corrected | `packages/vscode/src/workbench/evidenceWebview.ts:63` | `packages/vscode/src/editorWebview/editorShell.tsx:95` |
| 254 | Workbench → Evidence desk · Citation check outcome | blocker | Corrected | `packages/vscode/src/workbench/evidenceWebview.ts:84` | `packages/vscode/src/editorWebview/editorShell.tsx:95` |
| 255 | Workbench → Evidence desk · Evidence read | major | Corrected | `packages/vscode/src/workbench/evidenceWebview.ts:90` | `packages/vscode/src/editorWebview/editorShell.tsx:95` |
| 256 | Workbench → Search · Indexed source outlines | major | Corrected | `packages/vscode/src/editorWebview/editorShell.tsx:214` | `packages/vscode/src/editorWebview/editorShell.tsx:418` |
| 257 | Workbench → Search · Empty result | major | Corrected | `packages/vscode/src/editorWebview/editorShell.tsx:215` | `packages/ui/src/workbench/search.ts:204` |
| 258 | Workbench → Search / Conversation / Feedback · Attachment size | major | Corrected | `packages/vscode/src/workbench/webview.ts:33` | `packages/vscode/src/workbench/webview.ts:32` |
| 259 | Workbench → Search / Conversation / Feedback · Search coverage chips | major | Corrected | `packages/vscode/src/workbench/webview.ts:35` | `packages/vscode/src/workbench/webview.ts:32` |
| 260 | Workbench → Search / Conversation / Feedback · Feedback failure | major | Corrected | `packages/vscode/src/workbench/webview.ts:36` | `packages/vscode/src/workbench/webview.ts:32` |
| 261 | Workbench → Search / Conversation / Feedback · Permission origin | major | Corrected | `packages/vscode/src/workbench/webview.ts:42` | `packages/vscode/src/workbench/webview.ts:32` |
| 262 | Workbench → Search / Conversation / Feedback · Included context | major | Corrected | `packages/vscode/src/workbench/webview.ts:66` | `packages/vscode/src/workbench/webview.ts:32` |
| 263 | Workbench → Search / Conversation / Feedback · Trim fields | major | Corrected | `packages/vscode/src/workbench/webview.ts:66` | `packages/vscode/src/workbench/webview.ts:32` |
| 264 | Workbench → Search / Conversation / Feedback · Client details | major | Corrected | `packages/vscode/src/workbench/webview.ts:66` | `packages/vscode/src/workbench/webview.ts:32` |
| 265 | Workbench delivery spike · reachability unknown · Experimental panel | minor | Outside released route | `packages/vscode/src/workbenchSpike/view.ts:70` | `packages/vscode/src/workbenchSpike/README.md:7` |

### VS Code Management

| ID | Route and element | Severity | Disposition | Original source | Sealed implementation or route |
| ---: | --- | --- | --- | --- | --- |
| 266 | Management → Agent connect and repair · Connection card | major | Corrected | `packages/vscode/src/airkctl/agents/managementWebview.ts:19` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 267 | Management → Agent connect and repair · Disconnect control | major | Corrected | `packages/vscode/src/airkctl/agents/managementWebview.ts:23` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 268 | Management → Agent connect and repair · Client checks | major | Corrected | `packages/vscode/src/airkctl/agents/managementWebview.ts:29` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 269 | Management → Agent connect and repair · Detected client | major | Corrected | `packages/vscode/src/airkctl/agents/managementWebview.ts:32` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 270 | Management → Agent connect and repair · Profile selector | major | Corrected | `packages/vscode/src/airkctl/agents/managementWebview.ts:40` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 271 | Management → Agent connect and repair · Skills list | major | Corrected | `packages/vscode/src/airkctl/agents/managementWebview.ts:47` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 272 | Management → Agent connect and repair · Effective permission | major | Corrected | `packages/vscode/src/airkctl/agents/managementWebview.ts:60` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 273 | Management → Agent connect and repair · Silent hooks section | major | Corrected | `packages/vscode/src/airkctl/agents/managementWebview.ts:74` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 274 | Management → Agent connect and repair · Trail index input | blocker | Corrected | `packages/vscode/src/airkctl/agents/managementWebview.ts:81` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 275 | Management → Agent connect and repair · Session selector | blocker | Corrected | `packages/vscode/src/airkctl/agents/managementWebview.ts:91` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 276 | Management → Agent connect and repair · Removal review | major | Corrected | `packages/vscode/src/airkctl/agents/managementWebview.ts:113` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 277 | Management → Agent connect and repair · Policy identity | major | Corrected | `packages/vscode/src/airkctl/agents/managementWebview.ts:145` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 278 | Management → Agent connect and repair · Policy value | blocker | Corrected | `packages/vscode/src/airkctl/agents/managementWebview.ts:146` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 279 | Management → Agent connect and repair · Status strip | minor | Corrected | `packages/vscode/src/management/webview.ts:93` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 280 | Management → Agent connect and repair · Exact-operation form | blocker | Corrected | `packages/vscode/src/management/webview.ts:105` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 281 | Management → Agent connect and repair · Request body editor | blocker | Corrected | `packages/vscode/src/management/webview.ts:125` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 282 | Management → Agent connect and repair · Result selector | major | Corrected | `packages/vscode/src/management/webview.ts:293` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 283 | Management → Agent connect and repair · Readiness | major | Corrected | `packages/vscode/src/management/webview.ts:295` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 284 | Management → Agent connect and repair · Coverage | major | Corrected | `packages/vscode/src/management/webview.ts:295` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 285 | Management → Agent connect and repair · Continuation | major | Corrected | `packages/vscode/src/management/webview.ts:296` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 286 | Management → Agent connect and repair · Truncation | major | Corrected | `packages/vscode/src/management/webview.ts:297` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 287 | Management → Agent connect and repair · Error field | major | Corrected | `packages/vscode/src/management/webview.ts:298` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 288 | Management → Agent connect and repair · Retry | major | Corrected | `packages/vscode/src/management/webview.ts:299` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 289 | Management → Agent connect and repair · Retry after | major | Corrected | `packages/vscode/src/management/webview.ts:301` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 290 | Management → Agent connect and repair · Capture metadata | minor | Corrected | `packages/vscode/src/management/webview.ts:302` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 291 | Management → Agent connect and repair · Complete input | major | Corrected | `packages/vscode/src/management/webview.ts:303` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 292 | Management → Agent connect and repair · Complete output | major | Corrected | `packages/vscode/src/management/webview.ts:303` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 293 | Management → Agent connect and repair · Loading message | minor | Corrected | `packages/vscode/src/management/webview.ts:309` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 294 | Management → Agent connect and repair · Error message | major | Corrected | `packages/vscode/src/management/webview.ts:310` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 295 | Management → Agent connect and repair · Results section | major | Corrected | `packages/vscode/src/management/webview.ts:311` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 296 | Management → Agent connect and repair · Initial result | major | Corrected | `packages/vscode/src/management/webview.ts:312` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 297 | Management → Agents → No workspace folder · Empty workspace picker | major | Corrected | `packages/vscode/src/airkctl/agents/managementWebview.ts:13` | `packages/vscode/src/editorWebview/management.tsx:224` |
| 298 | Management → Indexes and sources · Model catalog action | major | Corrected | `packages/vscode/src/management/catalog.ts:55` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 299 | Management → Indexes and sources · Settings selection | major | Corrected | `packages/vscode/src/management/catalog.ts:58` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 300 | Management → Indexes and sources · Source checks | minor | Corrected | `packages/vscode/src/management/catalog.ts:59` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 301 | Management → Indexes and sources · Reindex action | major | Corrected | `packages/vscode/src/management/catalog.ts:66` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 302 | Management → Indexes and sources · Configuration editor | blocker | Corrected | `packages/vscode/src/management/catalog.ts:69` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 303 | Management → Indexes and sources · Configuration review | major | Corrected | `packages/vscode/src/management/catalog.ts:89` | `packages/admin/src/CatalogProjectSettings.tsx:325` |
| 304 | Management → Indexes and sources · Status strip | minor | Corrected | `packages/vscode/src/management/webview.ts:93` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 305 | Management → Indexes and sources · Exact-operation form | blocker | Corrected | `packages/vscode/src/management/webview.ts:105` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 306 | Management → Indexes and sources · Request body editor | blocker | Corrected | `packages/vscode/src/management/webview.ts:125` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 307 | Management → Indexes and sources · Result selector | major | Corrected | `packages/vscode/src/management/webview.ts:293` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 308 | Management → Indexes and sources · Readiness | major | Corrected | `packages/vscode/src/management/webview.ts:295` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 309 | Management → Indexes and sources · Coverage | major | Corrected | `packages/vscode/src/management/webview.ts:295` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 310 | Management → Indexes and sources · Continuation | major | Corrected | `packages/vscode/src/management/webview.ts:296` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 311 | Management → Indexes and sources · Truncation | major | Corrected | `packages/vscode/src/management/webview.ts:297` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 312 | Management → Indexes and sources · Error field | major | Corrected | `packages/vscode/src/management/webview.ts:298` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 313 | Management → Indexes and sources · Retry | major | Corrected | `packages/vscode/src/management/webview.ts:299` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 314 | Management → Indexes and sources · Retry after | major | Corrected | `packages/vscode/src/management/webview.ts:301` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 315 | Management → Indexes and sources · Capture metadata | minor | Corrected | `packages/vscode/src/management/webview.ts:302` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 316 | Management → Indexes and sources · Complete input | major | Corrected | `packages/vscode/src/management/webview.ts:303` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 317 | Management → Indexes and sources · Complete output | major | Corrected | `packages/vscode/src/management/webview.ts:303` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 318 | Management → Indexes and sources · Loading message | minor | Corrected | `packages/vscode/src/management/webview.ts:309` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 319 | Management → Indexes and sources · Error message | major | Corrected | `packages/vscode/src/management/webview.ts:310` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 320 | Management → Indexes and sources · Results section | major | Corrected | `packages/vscode/src/management/webview.ts:311` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 321 | Management → Indexes and sources · Initial result | major | Corrected | `packages/vscode/src/management/webview.ts:312` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 322 | Management → Indexes and sources → New installation · No registered folders | major | Corrected | `packages/vscode/src/management/catalog.ts:56` | `packages/vscode/src/editorWebview/management.tsx:275` |
| 323 | Management → Jobs and logs · Job receipt lookup | blocker | Corrected | `packages/vscode/src/management/serviceWebview.ts:56` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 324 | Management → Jobs and logs · Retry review | major | Corrected | `packages/vscode/src/management/serviceWebview.ts:59` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 325 | Management → Jobs and logs · Cancel control | major | Corrected | `packages/vscode/src/management/serviceWebview.ts:62` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 326 | Management → Jobs and logs · Event filter | blocker | Corrected | `packages/vscode/src/management/serviceWebview.ts:69` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 327 | Management → Jobs and logs · Saved client requests | major | Corrected | `packages/vscode/src/management/serviceWebview.ts:95` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 328 | Management → Jobs and logs · Log job filter | major | Corrected | `packages/vscode/src/management/serviceWebview.ts:105` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 329 | Management → Jobs and logs · Log index filter | major | Corrected | `packages/vscode/src/management/serviceWebview.ts:106` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 330 | Management → Jobs and logs · Global logs action | major | Corrected | `packages/vscode/src/management/serviceWebview.ts:110` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 331 | Management → Jobs and logs · Filtered logs | blocker | Corrected | `packages/vscode/src/management/serviceWebview.ts:123` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 332 | Management → Jobs and logs · Usage report filter | blocker | Corrected | `packages/vscode/src/management/serviceWebview.ts:130` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 333 | Management → Jobs and logs · Status strip | minor | Corrected | `packages/vscode/src/management/webview.ts:93` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 334 | Management → Jobs and logs · Exact-operation form | blocker | Corrected | `packages/vscode/src/management/webview.ts:105` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 335 | Management → Jobs and logs · Request body editor | blocker | Corrected | `packages/vscode/src/management/webview.ts:125` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 336 | Management → Jobs and logs · Result selector | major | Corrected | `packages/vscode/src/management/webview.ts:293` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 337 | Management → Jobs and logs · Readiness | major | Corrected | `packages/vscode/src/management/webview.ts:295` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 338 | Management → Jobs and logs · Coverage | major | Corrected | `packages/vscode/src/management/webview.ts:295` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 339 | Management → Jobs and logs · Continuation | major | Corrected | `packages/vscode/src/management/webview.ts:296` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 340 | Management → Jobs and logs · Truncation | major | Corrected | `packages/vscode/src/management/webview.ts:297` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 341 | Management → Jobs and logs · Error field | major | Corrected | `packages/vscode/src/management/webview.ts:298` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 342 | Management → Jobs and logs · Retry | major | Corrected | `packages/vscode/src/management/webview.ts:299` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 343 | Management → Jobs and logs · Retry after | major | Corrected | `packages/vscode/src/management/webview.ts:301` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 344 | Management → Jobs and logs · Capture metadata | minor | Corrected | `packages/vscode/src/management/webview.ts:302` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 345 | Management → Jobs and logs · Complete input | major | Corrected | `packages/vscode/src/management/webview.ts:303` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 346 | Management → Jobs and logs · Complete output | major | Corrected | `packages/vscode/src/management/webview.ts:303` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 347 | Management → Jobs and logs · Loading message | minor | Corrected | `packages/vscode/src/management/webview.ts:309` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 348 | Management → Jobs and logs · Error message | major | Corrected | `packages/vscode/src/management/webview.ts:310` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 349 | Management → Jobs and logs · Results section | major | Corrected | `packages/vscode/src/management/webview.ts:311` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 350 | Management → Jobs and logs · Initial result | major | Corrected | `packages/vscode/src/management/webview.ts:312` | `packages/vscode/src/editorWebview/management.tsx:285` |
| 351 | Management → Local scoring status · Status strip | minor | Corrected | `packages/vscode/src/management/webview.ts:93` | `packages/vscode/src/editorWebview/management.tsx:42` |
| 352 | Management → Local scoring status · Missing status card | major | Corrected | `packages/vscode/src/management/webview.ts:131` | `packages/vscode/src/editorWebview/management.tsx:42` |
| 353 | Management → Local scoring status · Settings toggles | minor | Corrected | `packages/vscode/src/management/webview.ts:136` | `packages/vscode/src/editorWebview/management.tsx:42` |
| 354 | Management → Local scoring status · Result selector | major | Corrected | `packages/vscode/src/management/webview.ts:293` | `packages/vscode/src/editorWebview/management.tsx:42` |
| 355 | Management → Local scoring status · Readiness | major | Corrected | `packages/vscode/src/management/webview.ts:295` | `packages/vscode/src/editorWebview/management.tsx:42` |
| 356 | Management → Local scoring status · Coverage | major | Corrected | `packages/vscode/src/management/webview.ts:295` | `packages/vscode/src/editorWebview/management.tsx:42` |
| 357 | Management → Local scoring status · Continuation | major | Corrected | `packages/vscode/src/management/webview.ts:296` | `packages/vscode/src/editorWebview/management.tsx:42` |
| 358 | Management → Local scoring status · Truncation | major | Corrected | `packages/vscode/src/management/webview.ts:297` | `packages/vscode/src/editorWebview/management.tsx:42` |
| 359 | Management → Local scoring status · Error field | major | Corrected | `packages/vscode/src/management/webview.ts:298` | `packages/vscode/src/editorWebview/management.tsx:42` |
| 360 | Management → Local scoring status · Retry | major | Corrected | `packages/vscode/src/management/webview.ts:299` | `packages/vscode/src/editorWebview/management.tsx:42` |
| 361 | Management → Local scoring status · Retry after | major | Corrected | `packages/vscode/src/management/webview.ts:301` | `packages/vscode/src/editorWebview/management.tsx:42` |
| 362 | Management → Local scoring status · Capture metadata | minor | Corrected | `packages/vscode/src/management/webview.ts:302` | `packages/vscode/src/editorWebview/management.tsx:42` |
| 363 | Management → Local scoring status · Complete input | major | Corrected | `packages/vscode/src/management/webview.ts:303` | `packages/vscode/src/editorWebview/management.tsx:42` |
| 364 | Management → Local scoring status · Complete output | major | Corrected | `packages/vscode/src/management/webview.ts:303` | `packages/vscode/src/editorWebview/management.tsx:42` |
| 365 | Management → Local scoring status · Loading message | minor | Corrected | `packages/vscode/src/management/webview.ts:309` | `packages/vscode/src/editorWebview/management.tsx:42` |
| 366 | Management → Local scoring status · Error message | major | Corrected | `packages/vscode/src/management/webview.ts:310` | `packages/vscode/src/editorWebview/management.tsx:42` |
| 367 | Management → Local scoring status · Results section | major | Corrected | `packages/vscode/src/management/webview.ts:311` | `packages/vscode/src/editorWebview/management.tsx:42` |
| 368 | Management → Local scoring status · Initial result | major | Corrected | `packages/vscode/src/management/webview.ts:312` | `packages/vscode/src/editorWebview/management.tsx:42` |
| 369 | Management → Record settings · Status strip | minor | Corrected | `packages/vscode/src/management/webview.ts:93` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 370 | Management → Record settings · Record class picker | major | Corrected | `packages/vscode/src/management/webview.ts:228` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 371 | Management → Record settings · Settings revision | blocker | Corrected | `packages/vscode/src/management/webview.ts:232` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 372 | Management → Record settings · Capture and retention | major | Corrected | `packages/vscode/src/management/webview.ts:233` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 373 | Management → Record settings · Run activity lookup | blocker | Corrected | `packages/vscode/src/management/webview.ts:262` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 374 | Management → Record settings · Run activity summary | major | Corrected | `packages/vscode/src/management/webview.ts:265` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 375 | Management → Record settings · Event line | major | Corrected | `packages/vscode/src/management/webview.ts:275` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 376 | Management → Record settings · Result selector | major | Corrected | `packages/vscode/src/management/webview.ts:293` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 377 | Management → Record settings · Readiness | major | Corrected | `packages/vscode/src/management/webview.ts:295` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 378 | Management → Record settings · Coverage | major | Corrected | `packages/vscode/src/management/webview.ts:295` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 379 | Management → Record settings · Continuation | major | Corrected | `packages/vscode/src/management/webview.ts:296` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 380 | Management → Record settings · Truncation | major | Corrected | `packages/vscode/src/management/webview.ts:297` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 381 | Management → Record settings · Error field | major | Corrected | `packages/vscode/src/management/webview.ts:298` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 382 | Management → Record settings · Retry | major | Corrected | `packages/vscode/src/management/webview.ts:299` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 383 | Management → Record settings · Retry after | major | Corrected | `packages/vscode/src/management/webview.ts:301` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 384 | Management → Record settings · Capture metadata | minor | Corrected | `packages/vscode/src/management/webview.ts:302` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 385 | Management → Record settings · Complete input | major | Corrected | `packages/vscode/src/management/webview.ts:303` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 386 | Management → Record settings · Complete output | major | Corrected | `packages/vscode/src/management/webview.ts:303` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 387 | Management → Record settings · Loading message | minor | Corrected | `packages/vscode/src/management/webview.ts:309` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 388 | Management → Record settings · Error message | major | Corrected | `packages/vscode/src/management/webview.ts:310` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 389 | Management → Record settings · Results section | major | Corrected | `packages/vscode/src/management/webview.ts:311` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 390 | Management → Record settings · Initial result | major | Corrected | `packages/vscode/src/management/webview.ts:312` | `packages/vscode/src/editorWebview/management.tsx:69` |
| 391 | Management → Service and recovery · Prepared action | major | Corrected | `packages/vscode/src/management/serviceWebview.ts:33` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 392 | Management → Service and recovery · Previous exit notice | major | Corrected | `packages/vscode/src/management/serviceWebview.ts:146` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 393 | Management → Service and recovery · Reconnect notice | major | Corrected | `packages/vscode/src/management/serviceWebview.ts:166` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 394 | Management → Service and recovery · Stop/restart review | blocker | Corrected | `packages/vscode/src/management/serviceWebview.ts:190` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 395 | Management → Service and recovery · Recovery lookup | blocker | Corrected | `packages/vscode/src/management/serviceWebview.ts:206` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 396 | Management → Service and recovery · Verification target | blocker | Corrected | `packages/vscode/src/management/serviceWebview.ts:207` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 397 | Management → Service and recovery · Storage purge review | major | Corrected | `packages/vscode/src/management/serviceWebview.ts:231` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 398 | Management → Service and recovery · Status strip | minor | Corrected | `packages/vscode/src/management/webview.ts:93` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 399 | Management → Service and recovery · Exact-operation form | blocker | Corrected | `packages/vscode/src/management/webview.ts:105` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 400 | Management → Service and recovery · Request body editor | blocker | Corrected | `packages/vscode/src/management/webview.ts:125` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 401 | Management → Service and recovery · Result selector | major | Corrected | `packages/vscode/src/management/webview.ts:293` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 402 | Management → Service and recovery · Readiness | major | Corrected | `packages/vscode/src/management/webview.ts:295` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 403 | Management → Service and recovery · Coverage | major | Corrected | `packages/vscode/src/management/webview.ts:295` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 404 | Management → Service and recovery · Continuation | major | Corrected | `packages/vscode/src/management/webview.ts:296` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 405 | Management → Service and recovery · Truncation | major | Corrected | `packages/vscode/src/management/webview.ts:297` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 406 | Management → Service and recovery · Error field | major | Corrected | `packages/vscode/src/management/webview.ts:298` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 407 | Management → Service and recovery · Retry | major | Corrected | `packages/vscode/src/management/webview.ts:299` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 408 | Management → Service and recovery · Retry after | major | Corrected | `packages/vscode/src/management/webview.ts:301` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 409 | Management → Service and recovery · Capture metadata | minor | Corrected | `packages/vscode/src/management/webview.ts:302` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 410 | Management → Service and recovery · Complete input | major | Corrected | `packages/vscode/src/management/webview.ts:303` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 411 | Management → Service and recovery · Complete output | major | Corrected | `packages/vscode/src/management/webview.ts:303` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 412 | Management → Service and recovery · Loading message | minor | Corrected | `packages/vscode/src/management/webview.ts:309` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 413 | Management → Service and recovery · Error message | major | Corrected | `packages/vscode/src/management/webview.ts:310` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 414 | Management → Service and recovery · Results section | major | Corrected | `packages/vscode/src/management/webview.ts:311` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 415 | Management → Service and recovery · Initial result | major | Corrected | `packages/vscode/src/management/webview.ts:312` | `packages/vscode/src/editorWebview/management.tsx:259` |
| 416 | Management → Workbench Help · Status strip | minor | Corrected | `packages/vscode/src/management/webview.ts:93` | `packages/vscode/src/management/webview.ts:193` |
| 417 | Management → Workbench Help · Exact-operation form | blocker | Corrected | `packages/vscode/src/management/webview.ts:105` | `packages/vscode/src/management/webview.ts:193` |
| 418 | Management → Workbench Help · Request body editor | blocker | Corrected | `packages/vscode/src/management/webview.ts:125` | `packages/vscode/src/management/webview.ts:193` |
| 419 | Management → Workbench Help · Topic input | blocker | Corrected | `packages/vscode/src/management/webview.ts:243` | `packages/vscode/src/management/webview.ts:193` |
| 420 | Management → Workbench Help · Native Help card | major | Corrected | `packages/vscode/src/management/webview.ts:244` | `packages/vscode/src/management/webview.ts:193` |
| 421 | Management → Workbench Help · Result selector | major | Corrected | `packages/vscode/src/management/webview.ts:293` | `packages/vscode/src/management/webview.ts:193` |
| 422 | Management → Workbench Help · Readiness | major | Corrected | `packages/vscode/src/management/webview.ts:295` | `packages/vscode/src/management/webview.ts:193` |
| 423 | Management → Workbench Help · Coverage | major | Corrected | `packages/vscode/src/management/webview.ts:295` | `packages/vscode/src/management/webview.ts:193` |
| 424 | Management → Workbench Help · Continuation | major | Corrected | `packages/vscode/src/management/webview.ts:296` | `packages/vscode/src/management/webview.ts:193` |
| 425 | Management → Workbench Help · Truncation | major | Corrected | `packages/vscode/src/management/webview.ts:297` | `packages/vscode/src/management/webview.ts:193` |
| 426 | Management → Workbench Help · Error field | major | Corrected | `packages/vscode/src/management/webview.ts:298` | `packages/vscode/src/management/webview.ts:193` |
| 427 | Management → Workbench Help · Retry | major | Corrected | `packages/vscode/src/management/webview.ts:299` | `packages/vscode/src/management/webview.ts:193` |
| 428 | Management → Workbench Help · Retry after | major | Corrected | `packages/vscode/src/management/webview.ts:301` | `packages/vscode/src/management/webview.ts:193` |
| 429 | Management → Workbench Help · Capture metadata | minor | Corrected | `packages/vscode/src/management/webview.ts:302` | `packages/vscode/src/management/webview.ts:193` |
| 430 | Management → Workbench Help · Complete input | major | Corrected | `packages/vscode/src/management/webview.ts:303` | `packages/vscode/src/management/webview.ts:193` |
| 431 | Management → Workbench Help · Complete output | blocker | Corrected | `packages/vscode/src/management/webview.ts:303` | `packages/vscode/src/management/webview.ts:193` |
| 432 | Management → Workbench Help · Loading message | minor | Corrected | `packages/vscode/src/management/webview.ts:309` | `packages/vscode/src/management/webview.ts:193` |
| 433 | Management → Workbench Help · Error message | major | Corrected | `packages/vscode/src/management/webview.ts:310` | `packages/vscode/src/management/webview.ts:193` |
| 434 | Management → Workbench Help · Results section | blocker | Corrected | `packages/vscode/src/management/webview.ts:311` | `packages/vscode/src/management/webview.ts:193` |
| 435 | Management → Workbench Help · Initial result | major | Corrected | `packages/vscode/src/management/webview.ts:312` | `packages/vscode/src/management/webview.ts:193` |
| 436 | Management → Workspace switching · Status strip | minor | Corrected | `packages/vscode/src/management/webview.ts:93` | `packages/vscode/src/editorWebview/management.tsx:270` |
| 437 | Management → Workspace switching · Result selector | major | Corrected | `packages/vscode/src/management/webview.ts:293` | `packages/vscode/src/editorWebview/management.tsx:270` |
| 438 | Management → Workspace switching · Readiness | major | Corrected | `packages/vscode/src/management/webview.ts:295` | `packages/vscode/src/editorWebview/management.tsx:270` |
| 439 | Management → Workspace switching · Coverage | major | Corrected | `packages/vscode/src/management/webview.ts:295` | `packages/vscode/src/editorWebview/management.tsx:270` |
| 440 | Management → Workspace switching · Continuation | major | Corrected | `packages/vscode/src/management/webview.ts:296` | `packages/vscode/src/editorWebview/management.tsx:270` |
| 441 | Management → Workspace switching · Truncation | major | Corrected | `packages/vscode/src/management/webview.ts:297` | `packages/vscode/src/editorWebview/management.tsx:270` |
| 442 | Management → Workspace switching · Error field | major | Corrected | `packages/vscode/src/management/webview.ts:298` | `packages/vscode/src/editorWebview/management.tsx:270` |
| 443 | Management → Workspace switching · Retry | major | Corrected | `packages/vscode/src/management/webview.ts:299` | `packages/vscode/src/editorWebview/management.tsx:270` |
| 444 | Management → Workspace switching · Retry after | major | Corrected | `packages/vscode/src/management/webview.ts:301` | `packages/vscode/src/editorWebview/management.tsx:270` |
| 445 | Management → Workspace switching · Capture metadata | minor | Corrected | `packages/vscode/src/management/webview.ts:302` | `packages/vscode/src/editorWebview/management.tsx:270` |
| 446 | Management → Workspace switching · Complete input | major | Corrected | `packages/vscode/src/management/webview.ts:303` | `packages/vscode/src/editorWebview/management.tsx:270` |
| 447 | Management → Workspace switching · Complete output | major | Corrected | `packages/vscode/src/management/webview.ts:303` | `packages/vscode/src/editorWebview/management.tsx:270` |
| 448 | Management → Workspace switching · Loading message | minor | Corrected | `packages/vscode/src/management/webview.ts:309` | `packages/vscode/src/editorWebview/management.tsx:270` |
| 449 | Management → Workspace switching · Error message | major | Corrected | `packages/vscode/src/management/webview.ts:310` | `packages/vscode/src/editorWebview/management.tsx:270` |
| 450 | Management → Workspace switching · Results section | major | Corrected | `packages/vscode/src/management/webview.ts:311` | `packages/vscode/src/editorWebview/management.tsx:270` |
| 451 | Management → Workspace switching · Initial result | major | Corrected | `packages/vscode/src/management/webview.ts:312` | `packages/vscode/src/editorWebview/management.tsx:270` |
| 452 | Management → Workspace switching → Empty catalog · Empty workspace choices | major | Corrected | `packages/vscode/src/management/webview.ts:216` | `packages/vscode/src/editorWebview/management.tsx:270` |
| 453 | Workbench → index tree → Manage or Jobs · Scoped actions | major | Corrected | `packages/vscode/src/management/webview.ts:187` | `packages/vscode/src/editorWebview/management.tsx:270` |
| 571 | Management → Indexes and sources · Page heading and status band | major | Corrected | `packages/ui/src/workbench/shell.css:36` | `packages/vscode/src/management/webview.ts:21` |
| 572 | Management → Jobs and logs · Page heading and status band | major | Corrected | `packages/ui/src/workbench/shell.css:36` | `packages/vscode/src/management/webview.ts:21` |
| 573 | Management → Service and recovery · Page heading and status band | major | Corrected | `packages/ui/src/workbench/shell.css:36` | `packages/vscode/src/management/webview.ts:21` |
| 574 | Management → Agent connect and repair · Page heading and status band | major | Corrected | `packages/ui/src/workbench/shell.css:36` | `packages/vscode/src/management/webview.ts:21` |
| 575 | Management → Workspace switching · Page heading and status band | major | Corrected | `packages/ui/src/workbench/shell.css:36` | `packages/vscode/src/management/webview.ts:21` |
| 576 | Management → Record settings · Page heading and status band | major | Corrected | `packages/ui/src/workbench/shell.css:36` | `packages/vscode/src/management/webview.ts:21` |
| 577 | Management → Local scoring status · Page heading and status band | major | Corrected | `packages/ui/src/workbench/shell.css:36` | `packages/vscode/src/management/webview.ts:21` |
| 578 | Management → Workbench Help · Page heading and status band | major | Corrected | `packages/ui/src/workbench/shell.css:36` | `packages/vscode/src/management/webview.ts:21` |
| 604 | Management → Indexes and sources → Registered indexes · Configuration editor | major | Corrected | `packages/vscode/src/management/webview.ts:28` | `packages/vscode/src/management/webview.ts:21` |

### VS Code Help

| ID | Route and element | Severity | Disposition | Original source | Sealed implementation or route |
| ---: | --- | --- | --- | --- | --- |
| 454 | Command Palette → Open Management Help · Standalone heading | minor | Corrected | `packages/vscode/src/editorWebview/releaseHelp.tsx:34` | `packages/vscode/src/editorWebview/releaseHelp.tsx:57` |
| 455 | Command Palette → Open Management Help · Missing bundle | major | Corrected | `packages/vscode/src/editorWebview/releaseHelp.tsx:38` | `packages/vscode/src/editorWebview/releaseHelp.tsx:57` |
| 456 | Help → Service Help · Lookup mode | major | Corrected | `packages/admin/src/serviceHelp.tsx:75` | `packages/vscode/src/editorWebview/releaseHelp.tsx:57` |
| 457 | Help → Service Help · Article metadata | major | Corrected | `packages/admin/src/serviceHelp.tsx:99` | `packages/vscode/src/editorWebview/releaseHelp.tsx:57` |
| 458 | Help → Service Help · Related documents | major | Corrected | `packages/admin/src/serviceHelp.tsx:113` | `packages/vscode/src/editorWebview/releaseHelp.tsx:57` |
| 459 | Help → Service Help · Complete Help requests and responses | major | Corrected | `packages/admin/src/serviceHelp.tsx:120` | `packages/vscode/src/editorWebview/releaseHelp.tsx:57` |
| 599 | Open Help → Release guides · Reader shell | major | Corrected | `packages/vscode/src/appearance.css:94` | `packages/ui/src/workbench/shell.css:192` |

### VS Code host UI

| ID | Route and element | Severity | Disposition | Original source | Sealed implementation or route |
| ---: | --- | --- | --- | --- | --- |
| 460 | Agents → Remove activity / Disconnect · Session removal confirmation | major | Corrected | `packages/vscode/src/airkctl/agents/managementHost.ts:95` | `packages/vscode/src/airkctl/agents/managementHost.ts:106` |
| 461 | Agents → Remove activity / Disconnect · Disconnect list | major | Corrected | `packages/vscode/src/airkctl/agents/managementHost.ts:129` | `packages/vscode/src/airkctl/agents/managementHost.ts:155` |
| 462 | Command Palette → AIRK: Connect and Repair Agents (v2) · Command label | minor | Corrected | `packages/vscode/package.json:362` | `packages/vscode/package.json:155` |
| 463 | Command Palette → AIRK: Local Scoring Status (v2) · Command label | minor | Corrected | `packages/vscode/package.json:370` | `packages/vscode/package.json:155` |
| 464 | Command Palette → AIRK: Manage Indexes and Sources (v2) · Command label | minor | Corrected | `packages/vscode/package.json:346` | `packages/vscode/package.json:155` |
| 465 | Command Palette → AIRK: Manage Jobs and Logs (v2) · Command label | minor | Corrected | `packages/vscode/package.json:350` | `packages/vscode/package.json:155` |
| 466 | Command Palette → AIRK: Manage Record Settings (v2) · Command label | minor | Corrected | `packages/vscode/package.json:366` | `packages/vscode/package.json:155` |
| 467 | Command Palette → AIRK: Manage Service and Recovery (v2) · Command label | minor | Corrected | `packages/vscode/package.json:354` | `packages/vscode/package.json:155` |
| 468 | Command Palette → AIRK: Open Management (v2) · Command label | minor | Corrected | `packages/vscode/package.json:338` | `packages/vscode/package.json:155` |
| 469 | Command Palette → AIRK: Open Management Help (v2) · Command label | minor | Corrected | `packages/vscode/package.json:374` | `packages/vscode/package.json:155` |
| 470 | Command Palette → AIRK: Open Workbench (v2) · Command label | minor | Corrected | `packages/vscode/package.json:330` | `packages/vscode/package.json:155` |
| 471 | Command Palette → AIRK: Review Changes and Agent Facts (v2) · Command label | minor | Corrected | `packages/vscode/package.json:342` | `packages/vscode/package.json:155` |
| 472 | Command Palette → AIRK: Search selection in Workbench (v2) · Command label | minor | Corrected | `packages/vscode/package.json:378` | `packages/vscode/package.json:155` |
| 473 | Command Palette → AIRK: Switch Workspace Scope (v2) · Command label | minor | Corrected | `packages/vscode/package.json:358` | `packages/vscode/package.json:155` |
| 474 | Command Palette → Review Changes and Agent Facts · Activity choice | major | Corrected | `packages/vscode/src/management/impact/impact.ts:27` | `packages/vscode/src/management/impact/impact.ts:213` |
| 475 | Command Palette → Review Changes and Agent Facts · Session-map focus picker | major | Corrected | `packages/vscode/src/management/impact/impact.ts:40` | `packages/vscode/src/management/impact/impact.ts:371` |
| 476 | Command Palette → Review Changes and Agent Facts · Related-code purpose picker | major | Corrected | `packages/vscode/src/management/impact/impact.ts:53` | `packages/vscode/src/management/impact/impact.ts:371` |
| 477 | Command Palette → Review Changes and Agent Facts · Related-code read time | major | Corrected | `packages/vscode/src/management/impact/impact.ts:57` | `packages/vscode/src/management/impact/impact.ts:371` |
| 478 | Command Palette → Review Changes and Agent Facts · Session lookup | blocker | Corrected | `packages/vscode/src/management/impact/impact.ts:140` | `packages/vscode/src/management/impact/impact.ts:213` |
| 479 | Command Palette → Review Changes and Agent Facts · Impact result document | blocker | Corrected | `packages/vscode/src/management/impact/impact.ts:222` | `packages/vscode/src/management/impact/impact.ts:298` |
| 480 | Command Palette → Review Changes and Agent Facts · Evidence attachment | major | Corrected | `packages/vscode/src/management/impact/impact.ts:236` | `packages/ui/src/workbench/roleReview.ts:173` |
| 481 | Command Palette → Review Changes and Agent Facts · Quick-pick failure | major | Corrected | `packages/vscode/src/management/impact/impact.ts:240` | `packages/vscode/src/management/impact/impact.ts:371` |
| 482 | Command Palette → Run Workbench Record Request / Export Records · Refusal notification | major | Corrected | `packages/vscode/src/workbench/index.ts:29` | `packages/vscode/src/workbench/index.ts:132` |
| 483 | Command Palette → Run Workbench Record Request / Export Records · Request source | blocker | Corrected | `packages/vscode/src/workbench/index.ts:50` | `packages/vscode/src/workbench/index.ts:132` |
| 484 | Command Palette → Run Workbench Record Request / Export Records · Result editor | blocker | Corrected | `packages/vscode/src/workbench/index.ts:82` | `packages/vscode/src/workbench/index.ts:132` |
| 485 | Command Palette → Run Workbench Record Request / Export Records · Record action notification | major | Corrected | `packages/vscode/src/workbench/index.ts:86` | `packages/vscode/src/workbench/index.ts:132` |
| 486 | Command Palette → Run Workbench Record Request / Export Records · Export notification | major | Corrected | `packages/vscode/src/workbench/index.ts:138` | `packages/vscode/src/workbench/index.ts:132` |
| 487 | Command Palette → Run Workbench Record Request / Export Records · Launcher failure | major | Corrected | `packages/vscode/src/workbench/index.ts:166` | `packages/vscode/src/workbench/index.ts:144` |
| 488 | Extension → Install or connect AIRK / Output → AIRK · Client session diagnostics | minor | Corrected | `packages/vscode/src/serviceExtension.ts:67` | `packages/vscode/src/serviceExtension.ts:181` |
| 489 | Extension → Install or connect AIRK / Output → AIRK · Installer diagnostics | minor | Corrected | `packages/vscode/src/serviceExtension.ts:70` | `packages/vscode/src/serviceExtension.ts:181` |
| 490 | Extension → Install or connect AIRK / Output → AIRK · Installation result | major | Corrected | `packages/vscode/src/serviceExtension.ts:110` | `packages/vscode/src/serviceExtension.ts:300` |
| 491 | Extension → Install or connect AIRK / Output → AIRK · Installer failure | major | Corrected | `packages/vscode/src/serviceExtension.ts:112` | `packages/vscode/src/serviceExtension.ts:158` |
| 492 | Extension → Install or connect AIRK / Output → AIRK · Discovery error | major | Corrected | `packages/vscode/src/serviceExtension.ts:199` | `packages/vscode/src/serviceExtension.ts:259` |
| 493 | Extension → Install or connect AIRK / Output → AIRK · Skipped agent entries | major | Corrected | `packages/vscode/src/serviceExtension.ts:213` | `packages/vscode/src/serviceExtension.ts:300` |
| 494 | Extension → Install or connect AIRK / Output → AIRK · Removed agent entries | major | Corrected | `packages/vscode/src/serviceExtension.ts:217` | `packages/vscode/src/serviceExtension.ts:300` |
| 495 | Extension → Install or connect AIRK / Output → AIRK · Skipped retired configuration | major | Corrected | `packages/vscode/src/serviceExtension.ts:234` | `packages/vscode/src/serviceExtension.ts:300` |
| 496 | Extension → Install or connect AIRK / Output → AIRK · Removed retired configuration | major | Corrected | `packages/vscode/src/serviceExtension.ts:238` | `packages/vscode/src/serviceExtension.ts:300` |
| 497 | Extension → Install or connect AIRK / Output → AIRK · Retirement check failure | major | Corrected | `packages/vscode/src/serviceExtension.ts:243` | `packages/vscode/src/serviceExtension.ts:300` |
| 498 | Extension → Install or connect AIRK / Output → AIRK · Agent inventory | major | Corrected | `packages/vscode/src/serviceExtension.ts:254` | `packages/vscode/src/serviceExtension.ts:300` |
| 499 | Extension → Install or connect AIRK / Output → AIRK · Repair result | major | Corrected | `packages/vscode/src/serviceExtension.ts:268` | `packages/vscode/src/serviceExtension.ts:300` |
| 500 | Extension → Install or connect AIRK / Output → AIRK · After repair | major | Corrected | `packages/vscode/src/serviceExtension.ts:271` | `packages/vscode/src/serviceExtension.ts:300` |
| 501 | Extension → Install or connect AIRK / Output → AIRK · Removal result | major | Corrected | `packages/vscode/src/serviceExtension.ts:284` | `packages/vscode/src/serviceExtension.ts:300` |
| 502 | Extension → Install or connect AIRK / Output → AIRK · Connection result | major | Corrected | `packages/vscode/src/serviceExtension.ts:303` | `packages/vscode/src/serviceExtension.ts:300` |
| 503 | Extension → Install or connect AIRK / Output → AIRK · Endpoint unavailable | major | Corrected | `packages/vscode/src/serviceExtension.ts:315` | `packages/vscode/src/serviceExtension.ts:300` |
| 504 | Extension → Install or connect AIRK / Output → AIRK · VS Code provider picker | major | Corrected | `packages/vscode/src/serviceExtension.ts:328` | `packages/vscode/src/serviceExtension.ts:300` |
| 505 | Extension → Install or connect AIRK / Output → AIRK · Command failure | major | Corrected | `packages/vscode/src/serviceExtension.ts:379` | `packages/vscode/src/serviceExtension.ts:300` |
| 506 | Extension → Install or connect AIRK / Output → AIRK · Startup error | major | Corrected | `packages/vscode/src/serviceExtension.ts:417` | `packages/vscode/src/serviceExtension.ts:300` |
| 507 | Management → Apply or refresh a change · Invalid message toast | major | Corrected | `packages/vscode/src/management/panel.ts:116` | `packages/vscode/src/management/panel.ts:122` |
| 508 | Management → Apply or refresh a change · Focused action confirmation | major | Corrected | `packages/vscode/src/management/panel.ts:143` | `packages/vscode/src/management/panel.ts:102` |
| 509 | Management → Apply or refresh a change · Rejected operation | major | Corrected | `packages/vscode/src/management/panel.ts:185` | `packages/vscode/src/management/panel.ts:102` |
| 510 | Management → Apply or refresh a change · Exact request confirmation | blocker | Corrected | `packages/vscode/src/management/panel.ts:193` | `packages/vscode/src/management/panel.ts:102` |
| 511 | Management → Apply or refresh a change · Record policy confirmation | major | Corrected | `packages/vscode/src/management/panel.ts:227` | `packages/vscode/src/management/panel.ts:102` |
| 512 | Management → Apply or refresh a change · Host exception | major | Corrected | `packages/vscode/src/management/panel.ts:256` | `packages/vscode/src/management/panel.ts:334` |
| 513 | Management → Apply or refresh a change · Scoring failure | major | Corrected | `packages/vscode/src/management/panel.ts:292` | `packages/vscode/src/management/panel.ts:102` |
| 514 | Management → Apply or refresh a change · Lifecycle dialog | blocker | Corrected | `packages/vscode/src/management/panel.ts:362` | `packages/vscode/src/management/panel.ts:102` |
| 515 | Management → Apply or refresh a change · Read failure toast | major | Outside released route | `packages/vscode/src/management/panel.ts:566` | `packages/vscode/src/management/panel.ts:230` |
| 516 | Management → Record settings → Saved searches and workflow guides · Plan confirmation | blocker | Corrected | `packages/vscode/src/workbenchRecipes.ts:119` | `packages/vscode/src/workbenchRecipes.ts:255` |
| 517 | Management → Record settings → Saved searches and workflow guides · Imported recipe picker | major | Corrected | `packages/vscode/src/workbenchRecipes.ts:208` | `packages/vscode/src/workbenchRecipes.ts:67` |
| 518 | Record settings → Saved searches and workflow guides → Export records · Export records document | major | Corrected | `packages/vscode/src/workbenchRecipes.ts:187` | `packages/vscode/src/workbenchRecipes.ts:307` |
| 519 | Record settings → Saved searches and workflow guides → Finish import · Finish import document | major | Corrected | `packages/vscode/src/workbenchRecipes.ts:201` | `packages/vscode/src/workbenchRecipes.ts:376` |
| 520 | Record settings → Saved searches and workflow guides → List saved records · List saved records document | major | Corrected | `packages/vscode/src/workbenchRecipes.ts:223` | `packages/vscode/src/workbenchRecipes.ts:376` |
| 521 | Record settings → Saved searches and workflow guides → Open saved item · Open saved item document | major | Corrected | `packages/vscode/src/workbenchRecipes.ts:246` | `packages/vscode/src/workbenchRecipes.ts:376` |
| 522 | Record settings → Saved searches and workflow guides → Preview import · Preview import document | major | Corrected | `packages/vscode/src/workbenchRecipes.ts:196` | `packages/vscode/src/workbenchRecipes.ts:376` |
| 523 | Record settings → Saved searches and workflow guides → Preview removal · Preview removal document | major | Corrected | `packages/vscode/src/workbenchRecipes.ts:236` | `packages/vscode/src/workbenchRecipes.ts:376` |
| 524 | Record settings → Saved searches and workflow guides → Remove record · Remove record document | major | Corrected | `packages/vscode/src/workbenchRecipes.ts:241` | `packages/vscode/src/workbenchRecipes.ts:376` |
| 525 | Record settings → Saved searches and workflow guides → Reopen imported recipe · Reopen imported recipe document | major | Corrected | `packages/vscode/src/workbenchRecipes.ts:214` | `packages/vscode/src/workbenchRecipes.ts:190` |
| 526 | Record settings → Saved searches and workflow guides → Rerun saved search · Rerun saved search document | major | Corrected | `packages/vscode/src/workbenchRecipes.ts:142` | `packages/vscode/src/workbenchRecipes.ts:190` |
| 527 | Record settings → Saved searches and workflow guides → Review plan · Review plan document | major | Corrected | `packages/vscode/src/workbenchRecipes.ts:115` | `packages/vscode/src/workbenchRecipes.ts:190` |
| 528 | Record settings → Saved searches and workflow guides → Run plan · Run plan document | major | Corrected | `packages/vscode/src/workbenchRecipes.ts:123` | `packages/vscode/src/workbenchRecipes.ts:190` |
| 529 | Record settings → Saved searches and workflow guides → Save query · Save query document | major | Corrected | `packages/vscode/src/workbenchRecipes.ts:178` | `packages/vscode/src/workbenchRecipes.ts:284` |
| 530 | Record settings → Saved searches and workflow guides → Save reusable plan · Save reusable plan document | major | Corrected | `packages/vscode/src/workbenchRecipes.ts:135` | `packages/vscode/src/workbenchRecipes.ts:284` |

### Console

| ID | Route and element | Severity | Disposition | Original source | Sealed implementation or route |
| ---: | --- | --- | --- | --- | --- |
| 531 | airkctl console → Case action result · Case action result | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live/cases.rs:243` | `crates/airkctl/src/cli/workbench/chat/live/cases.rs:510` |
| 532 | airkctl console → command palette / Help · Read document command | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:77` | `crates/airkctl/src/cli/workbench/chat/live/views.rs:390` |
| 533 | airkctl console → command palette / Help · Impact command | blocker | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:78` | `crates/airkctl/src/cli/workbench/chat/live/views.rs:390` |
| 534 | airkctl console → command palette / Help · Related code command | blocker | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:79` | `crates/airkctl/src/cli/workbench/chat/live/views.rs:390` |
| 535 | airkctl console → command palette / Help · Session map command | blocker | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:80` | `crates/airkctl/src/cli/workbench/chat/live/views.rs:390` |
| 536 | airkctl console → command palette / Help · Covering tests command | blocker | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:81` | `crates/airkctl/src/cli/workbench/chat/live/views.rs:390` |
| 537 | airkctl console → command palette / Help · Trim command | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:85` | `crates/airkctl/src/cli/workbench/chat/live.rs:1362` |
| 538 | airkctl console → command palette / Help · Permission command | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:90` | `crates/airkctl/src/cli/workbench/chat/live/views.rs:1117` |
| 539 | airkctl console → command palette / Help · Record browsing | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:94` | `crates/airkctl/src/cli/workbench/chat/live/views.rs:144` |
| 540 | airkctl console → command palette / Help · Record lookup | blocker | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:95` | `crates/airkctl/src/cli/workbench/chat/live/views.rs:144` |
| 541 | airkctl console → command palette / Help · Access acknowledgement | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:103` | `crates/airkctl/src/cli/workbench/chat/live.rs:2026` |
| 542 | airkctl console → command palette / Help · Help lookup | blocker | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:104` | `crates/airkctl/src/cli/workbench/chat/live.rs:2535` |
| 543 | airkctl console → command palette / Help · Confirm a role decision | blocker | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:111` | `crates/airkctl/src/cli/workbench/chat/live/decisions.rs:338` |
| 544 | airkctl console → command palette / Help · Reopen a role decision | blocker | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:112` | `crates/airkctl/src/cli/workbench/chat/live/decisions.rs:338` |
| 545 | airkctl console → command palette / Help · Open QA case | blocker | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:114` | `crates/airkctl/src/cli/workbench/chat/live/cases.rs:57` |
| 546 | airkctl console → command palette / Help · Check QA case | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:115` | `crates/airkctl/src/cli/workbench/chat/live/cases.rs:57` |
| 547 | airkctl console → command palette / Help · Accept QA case | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:116` | `crates/airkctl/src/cli/workbench/chat/live/cases.rs:166` |
| 548 | airkctl console → command palette / Help · Reopen case | blocker | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:117` | `crates/airkctl/src/cli/workbench/chat/live/cases.rs:166` |
| 549 | airkctl console → command palette / Help · Record action command | blocker | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:119` | `crates/airkctl/src/cli/workbench/chat/live.rs:1602` |
| 550 | airkctl console → Current turn notices · Current turn notices | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live/activity.rs:470` | `crates/airkctl/src/cli/workbench/chat/live.rs:2738` |
| 551 | airkctl console → Decision detail · Decision detail | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live/decisions.rs:397` | `crates/airkctl/src/cli/workbench/chat/live/decisions.rs:338` |
| 552 | airkctl console → Draft command display · Draft command display text output | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:1156` | `crates/airkctl/src/cli/workbench/chat/live/views.rs:350` |
| 553 | airkctl console → Draft evidence · Draft evidence text output | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:1231` | `crates/airkctl/src/cli/workbench/chat/live/views.rs:1313` |
| 554 | airkctl console → List clients · List clients text output | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:1115` | `crates/airkctl/src/cli/workbench/chat/live/views.rs:1469` |
| 555 | airkctl console → List sub-agents · List sub-agents text output | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:1150` | `crates/airkctl/src/cli/workbench/chat/live/views.rs:1159` |
| 556 | airkctl console → Open excerpt · Open excerpt text output | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:1039` | `crates/airkctl/src/cli/workbench/chat/live.rs:1362` |
| 557 | airkctl console → Qualification result · Qualification result | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live/cases.rs:369` | `crates/airkctl/src/cli/workbench/chat/live/cases.rs:350` |
| 558 | airkctl console → Record operation result · Record operation result text output | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:1436` | `crates/airkctl/src/cli/workbench/chat/live/views.rs:144` |
| 559 | airkctl console → Record review · Record review text output | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:1385` | `crates/airkctl/src/cli/workbench/chat/live/views.rs:879` |
| 560 | airkctl console → Reopened decision · Reopened decision | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live/decisions.rs:356` | `crates/airkctl/src/cli/workbench/chat/live/decisions.rs:338` |
| 561 | airkctl console → Review result · Review result | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live/decisions.rs:482` | `crates/airkctl/src/cli/workbench/chat/live/decisions.rs:514` |
| 562 | airkctl console → Review skills · Review skills text output | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:1108` | `crates/airkctl/src/cli/workbench/chat/live/views.rs:102` |
| 563 | airkctl console → Save or confirm result · Save or confirm result | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live/decisions.rs:474` | `crates/airkctl/src/cli/workbench/chat/live/decisions.rs:514` |
| 564 | airkctl console → Scoring status · Scoring status text output | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:1447` | `crates/airkctl/src/cli/workbench/chat/live/views.rs:127` |
| 565 | airkctl console → Screen read result · Screen read result text output | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:2018` | `crates/airkctl/src/cli/workbench/chat/live.rs:2333` |
| 566 | airkctl console → Stop a child · Stop a child text output | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:1748` | `crates/airkctl/src/cli/workbench/chat/live.rs:1339` |
| 567 | airkctl console → Tool result · Tool result text output | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live.rs:2056` | `crates/airkctl/src/cli/workbench/chat/live.rs:2333` |
| 568 | airkctl console → Turn activity page · Turn activity page | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live/activity.rs:496` | `crates/airkctl/src/cli/workbench/chat/live/activity.rs:113` |
| 569 | airkctl console → Witnessed case detail · Witnessed case detail | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live/cases.rs:360` | `crates/airkctl/src/cli/workbench/chat/live/cases.rs:74` |
| 570 | airkctl console → Worksheet result · Worksheet result | major | Corrected | `crates/airkctl/src/cli/workbench/chat/live/decisions.rs:331` | `crates/airkctl/src/cli/workbench/chat/live/decisions.rs:245` |

## Cross-check of earlier findings

The line numbers below refer to `docs/campaigns/workbench-v2/ui-fix-inventory.md` at the seal. The first 26 entries cover issues found after the first approval. The remaining 15 cover later control checks. Where the evidence is a commit, Git ancestry establishes its inclusion. Test timings and host journeys remain results from their recorded runs. The manual control checklist stays with the coordinator. These entries overlap each other, A01–A02 and the original inventory, so they are reported separately from those counts.

| Tracker line | Previously reported issue | Sealed source or prior verification |
| ---: | --- | --- |
| 51 | Shared title and view name | `packages/ui/src/appearance.ts:20` |
| 52 | Public titles and commands | `packages/vscode/package.json:155` |
| 53 | Human-readable results and Help | `packages/admin/src/render.tsx:179` |
| 54 | Results inside the owning navigation | `packages/admin/src/app.tsx:445` |
| 55 | Single appearance switch | `packages/ui/src/appearance.ts:20` |
| 56 | Help section links for articles with and without sections | `packages/admin/src/serviceHelp.tsx:315` |
| 57 | Previous verified Search disclosure | `packages/admin/src/SearchScreen.tsx:460` |
| 58 | Empty rail groups and curated history | `packages/admin/src/BrowserComposer.tsx:579` |
| 59 | Narrow Workbench navigation | `packages/admin/src/app.css:967` |
| 60 | Narrow Management navigation | `packages/vscode/src/management/webview.ts:27` |
| 61 | Removal of bootstrap on the first valid state | `packages/vscode/src/management/webview.ts:21` |
| 62 | Long folder names and paths at narrow width | `packages/vscode/src/editorWebview/management.tsx:270` |
| 63 | Indexed version in console results | `crates/airkctl/src/cli/workbench/chat/live/activity.rs:300` |
| 64 | Page coverage and continuation wording | `crates/airkctl/src/cli/workbench/chat/live/views.rs:1246` |
| 65 | Singular citation and empty-citation state | `crates/airkctl/src/cli/workbench/chat/live/decisions.rs:593` |
| 66 | Active project Evidence and Run activity pages | `packages/admin/src/BrowserProjectPage.tsx:182` |
| 67 | Named fallback breadcrumb | `packages/admin/src/BrowserProjectPage.tsx:185` |
| 68 | Read-only recovery for health checks | `packages/admin/src/app.tsx:445` |
| 69 | Unknown request handling and initial theme | `a52e9884e` |
| 70 | Numeric names retained, with a documented residual display-filter case | `026286175` |
| 71 | Guide prose, shared excerpts and search recovery | `715852999` |
| 72 | Packaging, evidence coverage and edit receipts | `9bc8bd226` |
| 73 | Named Search coverage and verification by folder | `b87bda6aa` |
| 74 | Run activity order, gate states and initial appearance | `8ed4539f5` |
| 75 | Admin DOM test scheduling and recorded suite results | `1b360b3aa` |
| 76 | Console pagination, dialog tests and separate removal consent | `packages/vscode/src/serviceExtension.ts:428` |
| 95 | Public Investigate route and 60 fixture-only gallery states | `packages/admin/src/app.tsx:470` |
| 97 | Direct project Change files handoff | `packages/admin/src/BrowserProjectPage.tsx:180` |
| 99 | Help in the host result rail | `packages/vscode/src/management/panel.ts:189` |
| 100 | Send disabled after an incompatible edit-level change | `packages/vscode/src/editorWebview/editorShell.tsx:47` |
| 101 | Stop after the turn has ended | `packages/vscode/src/editorWebview/editorShell.tsx:64` |
| 102 | Named outcomes for each executed guide step | `packages/admin/src/WorkbenchGuideOutcome.tsx:43` |
| 103 | Verification checks and count-only receipts | `packages/admin/src/service.tsx:186` |
| 104 | Evidence access before Search and reopening original files | `a78723ad5` |
| 105 | Input fields, scope changes and guide titles | `dda3d7222` |
| 106 | Guide continuation, complete outcomes and fixture isolation | `a4a414c00` |
| 107 | Management error wording, individual unavailable values, rail and test corrections | `314c0712f` |
| 108 | Named scoped project folder logs | `packages/admin/src/BrowserProjectPage.tsx:228` |
| 109 | Briefs and Conflicts empty and selected states | `packages/ui/src/workbench/roleReview.ts:134` |
| 110 | 35 provisional findings on the owning branches | All 35 have sealed replacement or route anchors in the original-row table. |
| 111 | Settled requests, current policy and retained historical receipts | `packages/admin/src/indexLibrary.tsx:2183` |

## Verified console correction in final integration

At `061a78abcbc88d68dc95d000e46ca04486987997`, the console uses the screen's readable observations for Draft evidence and the screen name in the sent-turn receipt. A Related code attachment shows its target, file and line, test candidate, remaining location count and exact UTF-8 byte size. An edited attachment gets its reviewed size and export guidance. The retained packet uses the original native content. The implementation is in `crates/airkctl/src/cli/workbench/chat/live/views.rs:1311` and `crates/airkctl/src/cli/workbench/chat/live/activity.rs:390` at the correction commit.

The design lead approved C20 and C21 after inspecting eight images and the matching source change. Both states ran in private conhost windows at 80 and 120 columns, in Dark and Light, against fictional scoped replies. The recorded Nextest selection passed 76 tests, with 414 outside the selector. It covers both display paths, exact export, unchanged packet bytes and the sent label. The integrated tree at `a1ac311d0581191fd29eda2791a77b74f4846fd3` contains the exact six reviewed Rust source and test blobs from `061a78abc`. The only other changes since the first seal are documentation and capture tooling. The sealed browser JavaScript, CSS and entry HTML have the same SHA-256 digests. This verifies closure of 552, 553 and A03 on integration.
