# Remove the design storyboard's sample content from the Workbench

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

Status: remediation plan written on 13 December 2026 for 1.9.1, from the seven-agent UI audit. No code has changed. The owner approves the fix before work starts.

**Owner decision, 13 December 2026, from the simplification review ([README](README.md#owner-choices-between-this-plan-and-the-simplification-proposal-13-december-2026)):** Choice 1: Role guides and review launchers leave Search. Role guides become Help articles; reviews start from "New review", a comparison or a saved record. #9 drops its neutral-launcher work. Where this overrides the plan below, the decision wins.

## What the user sees

The Workbench ships text written for the design storyboard in `docs/campaigns/workbench-v2/design-recommendations-v2.md`: a manuscript exporter, a "v2 payout export", a "Cut scene" and a compatibility guide. A user who opens the Workbench on their own project meets that story in four places.

- **Role guides.** **Workflow guide** and the **Role** menu in Search options offer "Use Architect search", "Use Developer search", "Use QA search" and "Use Writer search". Each fills the search box with "Manuscript DOCX", "settlement date", "Cut scene" or "omit scenes marked Cut", under questions such as "Which date should the v2 payout export write?". On a real project these return nothing or unrelated passages. In VS Code the guide runs the search at once and the Architect guide then jumps to Conflicts; in the browser it only fills the box. Choosing a Role in VS Code also overwrites whatever the user had typed.
- **Scenario launchers.** After a role is chosen, buttons appear under the search: "Review exporter patch →", "Reopen earlier worksheet", "Review retest activity", "Review a witnessed case →" and "Review guide wording →". Conflicts shows "Compare remedies →" and the browser records page shows "Reopen a QA Decision →". They open forms titled "Decide which part of the change is ready", "Decide whether the patched export was verified", "Decide the export contract", "Revise the compatibility guide" and "Reopen the receipt and sign off the tested case". Nothing says what the user must bring to them.
- **Run activity and Change reports.** The two rail entries open different things on each surface. In VS Code, **Change reports** opens the empty 'patch' decision form and **Run activity** opens the 'hold' form ("Decide whether the patched export was verified"). In the browser both open the same recorded-activity reader ("Run activity · See what happened during this run."). With no project space in the window, VS Code shows only "Choose a project in the current window scope."
- **QA case review.** "Accept this case" stays disabled until the user types a "Witnessed run ID", an "Expected executable SHA-256", an "Expected fixture SHA-256" and, to reopen, a "Saved Decision ID". There is no list to choose from. The card is labelled "Typed receipt · Manuscript DOCX" whatever the case.

Two related rail problems in VS Code: **Query records** opens Management **Record settings** (capture and retention), not saved records; and **Assignments** and **Policy settings** both open the same Agents page as **Agents**.

The editorial and run review forms also start with every field hidden behind a small "Edit review" link, while the main button ("Save decision", "Offer patch", "Hold sign-off") is disabled with no reason.

## Causes

### Fixed sample strings in shared code

| Text | Where |
| --- | --- |
| Role questions and queries | `ROLE_GUIDES`, `packages/ui/src/workbench/search.ts:6-11` |
| Role card titles ("Developer · find the code to change" and three others) | inline maps in `editorShell.tsx:386` and `WorkbenchSearchScreen.tsx:525` |
| Run review titles, rail names and actions for 'patch', 'worksheet' and 'hold' | `runLabels`, `packages/ui/src/workbench/runReview.ts:6-11` |
| Editorial titles ("Decide the export contract", "Revise the compatibility guide") | `reviewLabels`, `packages/ui/src/workbench/editorialReview.ts:27-42` |
| "Typed receipt · Manuscript DOCX", "for Manuscript DOCX" | `packages/ui/src/workbench/caseScreen.ts:210,236,251,290` |
| Case page title "Reopen the receipt and sign off the tested case" | `BrowserWorkbench.tsx:325` |
| Launcher buttons | `BrowserWorkbench.tsx:359-363,384,387`; `editorShell.tsx:362-366,541` |

How the role guide acts differs by host. The browser sets the query and focuses the box (`WorkbenchSearchScreen.tsx:366`). VS Code sends a passages search and, for Architect, navigates to Conflicts (`editorShell.tsx:382`). The VS Code Role menu calls `setTerm(guide.query)` (`editorShell.tsx:393-394`), replacing the typed query.

### "Manuscript DOCX" is partly real

Two auditors (AGY-UI-01, fable-VWB-07) propose removing `manuscript_docx` everywhere. That is wrong for case review. `format: 'manuscript_docx'` in `caseReview.ts:31` is the only target format of the case witness contract (`crates/airk-core/src/workbench_records/CASE_WITNESS_CONTRACT.md`, "The only version 1 target is `manuscript_docx`"): it means "check the main text of a Word (DOCX) document". Removing it would break the saved-decision wire shape. Only the display wording comes from the storyboard. The role-guide queries and the scenario labels have no such tie and can go.

### Rail entries are mapped by hand on each host

- VS Code: `go()` in `editorShell.tsx:321-323` sends Change reports to `openReview({page:'run',flow:'patch'})` and Run activity to `flow:'hold'`. `commandScreens` (`editorShell.tsx:73-76`) sends Query records to the Management `records` screen, and Agents, Assignments and Policy settings all to `agents`.
- Browser: `activityFor` (`BrowserWorkbench.tsx:48-53`) maps both Run activity and Change reports to the 'Run activity' activity, which mounts `BrowserImpact` with `initialScreen="trail"` (`WorkbenchSearchScreen.tsx:492`). `projectDestinationPath` maps Query records and Local records to the same records route, and Agents and Assignments to the same agents route (`browserProjectNavigation.ts:26,30`).
- VS Code shows the bare "Choose a project in the current window scope." when `reviewProjects` is empty (`editorShell.tsx:539`).

### Case review takes raw identifiers

`createCaseReview` (`caseScreen.ts:266-310`) has free-text fields for the run ID, both SHA-256 values and the decision ID, with no picker. The terminal already browses witnessed runs with `/case open [number]` (`crates/airkctl/src/cli/workbench/chat/live.rs:128`), so a list read exists. Disposition review already has a "Find saved decisions" list (`dispositionScreen.ts`).

### Review forms start closed

`editorialScreen.ts:27` and `runEvidenceScreen.ts:25` initialise `editing` to `false`. The main action's `ready` predicate is a compound condition, so the page cannot say which input is missing. Case review starts open (`caseScreen.ts:50`), so the three forms already disagree.

## Proposed fix

1. **Make role guides neutral and never search on their own.** In `ROLE_GUIDES`, drop `query` and rewrite `question` as guidance about the user's own project, for example Developer: "Find the code that implements a behavior, then add it to context." Show an example only as placeholder text, labelled "Example". Selecting a role sets the tips and the card title; it never changes the search box or runs a search. Move the role card titles into the same shared list so both hosts read one source. Keep the storyboard text in test fixtures only.
2. **Rename the review flows by task, in one shared place.** Rewrite `runLabels` and `reviewLabels` with project-neutral wording:

   | Current | Proposed |
   | --- | --- |
   | "Review exporter patch →" / "Decide which part of the change is ready" | "Review a change against its evidence" |
   | "Review retest activity" / "Decide whether the patched export was verified" | "Check a recorded run's result" |
   | "Reopen earlier worksheet" / "Verify the disputed behavior" | "Check expected output" |
   | "Compare remedies →" / "Decide the export contract" | "Compare two options and record a decision" |
   | "Review guide wording →" / "Revise the compatibility guide" | "Review documentation wording" |
   | "Review a witnessed case →" / "Reopen the receipt and sign off the tested case" | "Review a witnessed test case" |

   Give each launcher one line saying what to add first, such as "Add a log excerpt and the governing source to context". Show the launchers whatever role is chosen, disabled with that reason until their inputs exist, rather than hiding them behind a role. Final wording is an owner decision.
3. **Decide what Run activity and Change reports mean, once.** Recommended: **Run activity** lists recorded agent runs (the browser's trail reader, which VS Code lacks); **Change reports** lists saved change reviews and starts a new one. Define the destination-to-screen mapping in `packages/ui/src/workbench/shell.ts` next to `WORKBENCH_NAVIGATION` and use it from `BrowserWorkbench.go` and `editorShell.go`. Until VS Code has a run list, show the entry disabled with "Recorded runs open in the browser Workbench" rather than an empty decision form. Replace the bare "Choose a project…" line with an empty state that links to Workspaces.
4. **Fix the VS Code rail aliases.** Rename **Query records** to "Record settings" or route it to the records list, and either give Assignments and Policy settings their own sections of the Agents page or remove them from the rail. [browser-workbench-navigation-fix.md](browser-workbench-navigation-fix.md) covers the shared destination list.
5. **Let case review pick, not type.** Add a "Find witnessed runs" list to `createCaseReview`, fed by the read the terminal's `/case open` uses, showing date, fixture and availability. Picking a run fills the run ID and shows the recorded build and fixture hashes for comparison. Keep the expected-hash fields as independent inputs: the contract requires the reviewer's own expected values, so they stay typed but get a "Paste from build output" hint. Add "Find saved decisions" for reopening, as disposition review has. Label the format from `witness.format` as "Word document (DOCX)" and keep `manuscript_docx` on the wire.
6. **Open review forms when they are empty and say what is missing.** Start `editing` as `true` while required fields are empty, in all three screens. Derive a list of missing inputs from each `ready` predicate ("Add an author", "Choose a different log from the source", "Enter the expected fixture SHA-256") and show it beside the disabled button, with each item focusing its field.

## Tests

- A shared unit test that no `ROLE_GUIDES` entry has a `query`, and that no production bundle contains "settlement date", "Cut scene", "payout" or "exporter patch". Write the banned strings out in the test.
- DOM tests on both hosts: choosing a role leaves the search box unchanged and sends no search message.
- A test, shared by both hosts, that the destination map sends Run activity and Change reports to the same kind of screen on each.
- A case review DOM test: with a listed run, picking it fills the run ID; with none, the empty state explains how to obtain a witness. The saved request still carries `format: 'manuscript_docx'`.
- DOM tests for editorial, run and case review: a new form opens with its fields visible, and the disabled button lists the missing inputs.
- A screenshot gallery of the renamed launchers and forms, for owner approval before implementation.

## Owner decisions

1. The wording of the six review flows (step 2).
2. What **Run activity** and **Change reports** open (step 3). The recommendation is recorded runs and saved change reviews.
3. Whether **Assignments**, **Policy settings** and **Query records** stay in the VS Code rail (step 4).
4. Whether the review launchers stay tied to roles or are always shown with disabled reasons (step 2 recommends always shown).

## Findings covered

| Finding ID | Auditor | Severity | One-line summary |
| --- | --- | --- | --- |
| AGY-BW-04 | Antigravity | blocker | Browser role buttons search storyboard phrases; review launchers carry demo labels |
| AGY-UI-01 | Antigravity | blocker | Shared review modules embed storyboard copy (its call to remove `manuscript_docx` is wrong; see Causes) |
| AGY-VS-05 | Antigravity | blocker | VS Code Change reports and Run activity open fixed 'patch' and 'hold' forms; empty project gives bare text |
| ASTRA-050 | Astra | major | Role starters search for the sample project in every workspace |
| fable-VWB-07 | Fable | major | Role guides and Role menu put fixture queries into the user's project |
| fable-VWB-08 | Fable | major | Review flows have fixture titles, closed forms and raw-ID case inputs |
| OPUS-004 | Opus | major | Role guides fill sample queries; VS Code Role menu overwrites the typed query |
| OPUS-005 | Opus | major | Scenario launchers name the design mock's story |
| OPUS-019 | Opus | major | Run activity and Change reports open different screens per host |
| fable-BWB-05 | Fable | major | Same rail entry opens different screens in browser and VS Code |
| ASTRA-022 | Astra | major | Browser Change reports opens the activity trail |
| AGY-VS-09 | Antigravity | major | Query records opens Record settings; Assignments and Policy settings duplicate Agents |
| ASTRA-023 | Astra | major | VS Code Query records opens record settings, browser opens records |
| AGY-UI-03 | Antigravity | major | Case review requires typed run ID, decision ID and two SHA-256 values |
| ASTRA-032 | Astra | major | Witnessed-case flow needs an opaque run ID before any work |
| AGY-UI-04 | Antigravity | major | Editorial and run review start collapsed with a disabled main button |
| ASTRA-033 | Astra | major | Required review inputs and their reasons are hidden in Edit review |
| grok-042 | Grok | minor | Role-gated launchers and Compare remedies; case producer limits unexplained |
| SOL-033 | Sol | minor | Generic review introduced as "Review exporter patch" |
| ASTRA-034 | Astra | minor | "Use … search" fills the box in the browser but runs a search in VS Code |
