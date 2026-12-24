# SCR-05 · Records and Activity

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../../../roadmap/README.md).

## Approved corrections for the build

1. Use mockup 03's Records table with Title, Type, Folder and Saved columns. Open the selected record below the list with its own **Open saved decision**, **Open receipt** and **Export** controls. Activity uses a sessions table with Run, Agent, Folder and Started columns.
2. With no project selected, show that in the project selector and omit **Preview** from the conversation (drawings 4 and 62).
3. Reuse the stopped-service notice and start step from SCR-02, SCR-03 and SCR-08.
4. Remove “Choose inputs in the form to make the next action available.” List exactly the inputs the current action requires and is missing, including citations when the decision requires one.
5. In VS Code, say the export was saved and name the saved file.
6. Keep **Copy shown results** and **Details** on the page after copying (drawing 72).
7. Say “This saves the decision and its sources.” Link to **Record settings** only when recording is off.
8. Size the filter fields to their content.


Open [the gallery](index.html) and choose Browser or VS Code, Dark or Light, and Normal or Narrow. The drawings use a fictional project. A control may jump to an illustrative result or to a note about its destination. The gallery sends no AIRK requests.

## What the two hosts share

| Control | Operation and visible result | Finding or owner |
| --- | --- | --- |
| Dark appearance switch | Uses the host's appearance setting. The gallery reproduces the SCR-02 switch and rail, with the current destination selected. | WP-21, SCR-02/03 |
| Project selector | Uses the project catalog and existing scope switch. Keeps current state on cancellation. If changing project would leave a draft, evidence or a run behind, use the approved Open in a new tab, Switch and discard, and Stay here choices. | OPUS-009, fable-BWB-06, OPUS-014. SCR-02/03 own the switch |
| Search, Evidence, Context, Activity, Records, Management, Help | One shared destination catalog. Changing destination keeps the conversation and returns to the current project. Help opens as a separate editor in VS Code. | AGY-VS-09, ASTRA-023, OPUS-019, fable-BWB-05, grok-020 |
| Browse files, source card title, Open file | Existing indexed tree and source readers. A browser source opens in Workbench. VS Code opens the file in the editor at the cited line. Check the source and revision before disclosing it. A failed read keeps the citation, gives the reason and lets the user retry or search again. | SCR-02/03 tree, SCR-04 source actions |
| Find a source, Show in context, Restore to context | Open Search for the current project, show the existing Context item, or restore the named removed item through the shared draft. Keep other actions on the card; use the SCR-04 limit and refusal states. | WP-09, SCR-04 |
| Agent, Working folder, Permission, Conversation, Context, Tool activity | The shared composer and active turn timeline keep their draft, source choices and selected tab. A pending permission reopens the conversation on these pages. Use Allow once, Deny and Stop through the current turn's reviewed controls. | SCR-02/03, S-106, S-107 |
| Preview outgoing turn, Send | Use the current composer. Preview before sending, hold Send while it is unreviewed or awaiting permission, and return to the originating view on cancel. Preview is primary when the composer is the page task. On a page with a primary record action it remains a secondary action. | Decisions 116 and 117, SCR-02/03, SCR-04 |
| Back, Cancel, Close list, Details | Return to the parent without repeating a write or clearing the selected filters and draft. Details uses only the current retained reply to show revision, origin, coverage, read state and continuations. Raw output belongs inside Details. | WP-02, WP-09, WP-16 |

## Records and transfer · drawings 1–29

| Control | Operation and visible result | Finding |
| --- | --- | --- |
| Record type, Saved under, Retention | Use a scoped, bounded \`read_work\` list for the current project. \`Saved under\` filters returned records by their owning folder. Restrict type and retention through the admitted filters. Show an actionable empty view or a notice above any retained rows. | S-097, ASTRA-023, WP-16 |
| Filter titles on this page | Match the displayed records locally. Tell the person it applies to this page and keep next-page navigation. Do not imply there are no matches in later pages. | Mockup 03, WP-16 |
| Load more records, Back to first page, Try again | Follow the returned continuation with the same project and record filters. A late read cannot populate another filter or project. A failed page leaves existing rows visible. | WP-16, ASTRA-019 |
| Recently opened in this browser | Optional browser-only links to admitted records, using the existing local hint. The hint never authorizes access or makes a bookmark resolvable. | ASTRA-007, AGY-BW-11 |
| Record title, Open saved decision, Open original receipt | Read summary, detail and original receipt through the existing record owners. A direct browser load at the admitted project record path checks the current project and resolves from the scoped native lookup, including a clean browser profile. In VS Code reopen from the project list. Unavailable, expired and withheld replies preserve the reason without disclosing hidden titles or sources. | ASTRA-007, AGY-BW-11, AGY-UI-03, ASTRA-032 |
| Open a decision saved under one folder with sources in two | Query all admitted folders of the open project and then filter by the save location. A citation in Operations guide remains readable when the decision was saved under Indexer. The host never broadens permission for a source outside this project. In that case show the omission only if the service returns one, or the scoped refusal. | Coordinator ruling of 14 December, WP-16 |
| Copy shown records or Copy shown results | Export just the visible page using the existing export encoding. Name the number copied, show when there is another page, and keep the list in place. A clipboard refusal offers the same displayed data for manual copy rather than declaring success. | ASTRA-019 |
| Export record…, Download record, Review record again | Review one selected record with \`workbench_records_preview\`, then export the reviewed class, index, ID, snapshot and scope identity with \`workbench_record_export\`. Show the exact omissions before downloading. A stale reply requires a new review, never a silently substituted record. | S-097, WP-16 |
| Import records…, Destination folder, Record type, Choose file… | Open a page-level picker. Read the selected file only, then use existing recipe \`preview_bundle\`. It accepts saved searches and workflow guides up to 60 KiB in the browser. Selecting a file never applies a plan. State the reason if a file cannot be read or reviewed. | S-097 |
| Import reviewed items, Cancel, Check saved records | The existing recipe \`apply_bundle\` takes the reviewed bundle and token. State new, already imported and omitted items from the reply. Cancel discards the preview. If apply is not confirmed, check the recorded result before starting another apply. Keep the list and do not run an imported search from a successful import. | S-097 |
| Start AIRK Service, Find a project | VS Code uses its verified native start/health route and current project chooser. A browser which lost its service explains how to start it on this computer, with no unreachable browser start request. Before any new read, confirm the verified service and project scope. | SCR-07/08 own install, start and project choices |

## Decisions and reviews · drawings 30–58

| Control | Operation and visible result | Finding |
| --- | --- | --- |
| New decision, Save under, Disposition, Reviewer, Review note | Open the existing decision form from Records, including its Decisions filter. The user selects a save location and checks the cited sources before committing. The button names the disposition. List missing author and note. Keep the draft on a refusal or unknown result. | S-145, AGY-UI-01 |
| Accept or the selected disposition | Existing disposition write scoped to reviewed citation identities and the selected folder. A confirmed save returns the decision and receipt. Recording off links to the existing Record settings. | S-145, WP-09 |
| New review, six choices | Open neutral tasks from Records. The same chooser is reachable from a relevant Evidence comparison or a saved record. Opening it does not change a query, start native work or silently select a case. | AGY-BW-04, AGY-UI-01, OPUS-005, grok-042, SOL-033 |
| Review title, Governing source, Candidate file, Separate run log, Build, fixture and review scope, Open follow-up, Recorded by, Save under | Use the visible fields and source predicates from \`runEvidenceScreen.ts\`. Candidate applies to change review. Distinct source and log are checked before a save. Display the exact missing values beside the disabled button and let each message focus its field. | fable-VWB-08, AGY-UI-04, ASTRA-033, SOL-033 |
| Record change review, Record run review | Submit the current draft, selected sources and destination through the existing run review owner. A failed or unconfirmed save keeps the draft. Open saved review only after a confirmed receipt. | AGY-VS-05, fable-BWB-05, OPUS-019, ASTRA-022 |
| Earlier worksheet, Output log, inclusion, exclusion and open check fields, Open output log | Use the shared worksheet and source inspection path. Show expected text beside the indexed output. Opening the log does not save a new record. | AGY-UI-01, ASTRA-033 |
| Option or wording titles and bodies, governing and edited sources, owner, rationale, cited revisions, recorder, follow-up | Use the form and readiness checks from \`editorialScreen.ts\`. Governing source and edited source must remain qualified. Keep evidence card actions available during review and keep the draft when a source needs refreshing. | fable-VWB-08, AGY-UI-04, ASTRA-033 |
| Review draft, Record review, Open saved review, Check Records | Preview uses the current form. Record only under the reviewed folder and current policy. Show the saved receipt or leave the form intact with the exact recording refusal. After an unknown outcome, check the list for the result before writing again. | WP-09 |
| Find witnessed runs, Choose a witnessed run, Try again | Reuse the terminal witness-list read behind \`/case open\`. Show date, fixture and receipt availability, and fill only the selected run identity. A closed or switched view must reject late results. If a witness cannot be read, keep the current form and name the missing receipt. | AGY-UI-03, ASTRA-032, grok-042 |
| Indexed fixture, expected executable and fixture SHA-256, expected inclusion and exclusion, Recorded by, Coverage note | Show recorded values in Details. The reviewer enters both expected hashes independently. Display Word document (DOCX) while keeping \`manuscript_docx\` in the existing contract. Explain which expected input or observation did not match and keep the entered values. | AGY-UI-01, fable-VWB-08, AGY-UI-03, ASTRA-032, ASTRA-033 |
| Check this case, Accept this case | Use the existing case qualification and acceptance request. Acceptance needs both qualified observations, author and coverage note. Confirm with the retained decision and original case receipt. Keep the current case visible on a refusal. | WP-09, AGY-UI-03, ASTRA-032 |
| Find saved decisions, Saved under, a saved decision row | Look up across the open project's folders, then filter where the record was saved. Reopen through the existing case or disposition detail reader using the picked record. Remove the old case entry only once saved record and receipt reopen through this route. | S-098 as shown in mockup 03, ASTRA-032, coordinator ruling |
| Evidence source card actions | Open the cited version or route through SCR-04 for source repair, Context and restore. Keep the source and its applicable actions when feedback appears. | WP-09 and SCR-04 |

## Activity and Help · drawings 59–80

| Control | Operation and visible result | Finding |
| --- | --- | --- |
| Folder, Find recorded sessions, Show more sessions, Try again | Move the existing browser \`workbench_trail_sessions\` read to Activity. The selected folder is the recording index. Keep the filter on retry. Respect the continuation and any scan limit. Show empty, pending and stopped states distinctly. | S-097, ASTRA-008, AGY-VS-05, OPUS-019 |
| Session row, Show more events, Back to Activity | Read \`trail_query\` for the chosen session with current project admission and the returned cursor. Keep title, recording folder and selection. State when the run has coverage gaps or the newer page fails. Nothing in a partial trail proves an unrecorded event happened. | ASTRA-008, fable-BWB-05, ASTRA-021 |
| Saved change reviews, New change review | Open the saved change-review subset and route an explicit new review to its form. An old Change reports link does not open a guessed run or create a new decision. The existing Impact entry stays where it is. | AGY-VS-05, OPUS-019, fable-BWB-05, ASTRA-022 |
| Record settings | Opens the existing settings page. This link neither moves nor replaces the Management entry. | WP-21. S-126 excluded |
| Architect, Developer, QA, Writer, Back to Workbench Help | Open the named bundled article with project-neutral guidance. The browser uses the admitted Help link with \`?guide=\`; VS Code opens the Help editor at the guide. The selected article survives its direct link and reload. | AGY-BW-04, ASTRA-050, fable-VWB-07, OPUS-004, ASTRA-034, AGY-UI-05 |
| Open Search, named review task | Open the existing search page with its current text or open the named form with its guidance. No click on a Help article edits the search box or sends a search. | AGY-BW-04, ASTRA-050, OPUS-004, ASTRA-034 |

## Source checks and implementation dependencies

- \`packages/admin/src/recordBrowser.ts\`, \`ProjectRecords.tsx\` and \`browserRoutes.ts\` own the browser list and exact detail reads, with \`/admin/spaces/<project>/workbench/records/<record>\` already parsed. The bookmarked-record fallback still depends on locally known addresses. Recover an address in an admitted project read before treating a bookmark as open, without widening scope or guessing its record kind. SCR-02/03 own the full rail and shared route-state foundations. The VS Code Workbench still needs both Records and recorded Activity wired to the existing reads.
- \`WorkbenchRecordTransfer.tsx\` has exact scoped export; \`WorkbenchRecipes.tsx\` has recipe preview and apply. Connect those operations to the pictured entry points. The current recipe importer does not accept arbitrary exported decisions, briefs, change reports, evidence or activity. These drawings offer only the supported import classes. The 60 KiB file cap is the current browser limit. VS Code needs the corresponding host transfer controls and must use the same admission, omission and request-review checks.
- \`ProjectRunActivity.tsx\`, \`AgentTrailSessions.tsx\` and the trail contracts already admit bounded session and detail reads. Current VS Code Workbench does not have the pictured saved-run list. SCR-05 adds that view without duplicating the active turn timeline or inventing a capture type.
- \`dispositionScreen.ts\`, \`editorialScreen.ts\`, \`runEvidenceScreen.ts\`, \`caseScreen.ts\`, \`reviewHost.ts\` and \`reviewOperations.ts\` have the existing forms and scoped request owners. The terminal already lists witnesses. The graphical case forms currently take IDs; build the list picker and record reopen path before removing those entry points. The multi-folder ruling applies to the existing scope check.
- The current browser Help owner uses history state for individual guides, and VS Code already has a Help editor callback. Connect each article to the approved host link builder and its owner, with properly admitted deep links. A browser tab cannot request a new article or start a service after its local server stops. On the stopped Help drawing it keeps the article that was already loaded.

## Findings outside these drawings

| Finding | Where the remainder is handled |
| --- | --- |
| AGY-BW-04, ASTRA-050, fable-VWB-07, OPUS-004, ASTRA-034 | SCR-02/03 remove the old Search role controls, launchers and query side effects. SCR-05 covers their replacement articles and entry points. |
| AGY-VS-09, ASTRA-023, OPUS-009, fable-BWB-06, ASTRA-021, SOL-035, COP-M03, grok-006, fable-VWB-10, grok-020, grok-036 | SCR-01/02/03 and SCR-06 own cross-host shell, old aliases, route admission and state kept across navigation. SCR-05 covers Records and Activity's own state and lookups. |
| AGY-BW-09, fable-BWB-07, OPUS-015 | SCR-02/03 remove duplicate activities and local Context in Search; SCR-04 owns the Context list. |
| SOL-015 | SCR-02 owns the Compose bookmark message and draft behavior. A record bookmark does not recreate a live conversation. |
| ASTRA-010, SOL-008, OPUS-048 | SCR-08 owns Jobs and logs and Local scoring routes. Existing tree entry points stay with their SCR-01/02 owners. |
| fable-BWB-10, OPUS-014 | SCR-01/02/03 own the project and folder controls. This set filters by saved-under folder using the current admitted project. |
| SOL-016 | SCR-04 owns Impact's Evidence state and return route. |
| S-085, S-093, S-126 | Excluded by the dispatch. Compare sources stays out of Context, the Impact screen stays in place and the existing Management settings link remains. |
| Remaining After notes on the conversation (S-070, S-099, S-101–S-103, S-106, S-107) | SCR-02/03 own collapsing, permission handling, send preview and the active turn timeline. Drawing 2 shows the existing conversation alongside Records. |
| S-067, S-068 and S-139 | SCR-01/02/03 own the canonical project picker and named project/folder choices. No second project selector is introduced by SCR-05. |

## Acceptance proof for the build

Use both hosts and test selection from visible results. A direct record link in a clean browser must reopen a decision and its receipt with citations from two admitted folders. Cover expiry, an out-of-project citation, late and failed reads, paging, visible-only copies, and export of exactly the selected snapshot. Cover import preview, refusal and apply results without auto-running a search. Assert every review's first unmet input independently, the witness selection and both independently typed hashes, and reopened original receipts. Check stopped service and permission interruption while the selected list and draft remain on screen. No real VS Code window is part of this drawing review.
