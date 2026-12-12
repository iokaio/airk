# Cleanup after 1.9

This file proposes cleanup work for after the 1.9 release. The owner added it to the roadmap on 11 December 2026. None of it will be done for 1.9, and each item still needs the owner's approval before work starts.

## Remove the unreachable Management bridge pages

### Problem

In the 1.9 redesign, browser Admin rows 22–80 and 86 drew Search, Code, Documents, Evidence and Review pages inside Management. These are the "Management bridge" pages. No navigation entry in the product reaches them, in the browser or in VS Code. Management's Investigate entries open the matching scoped Workbench pages instead, as the redesign proposal allows. Users reach and use those Workbench pages, which the owner approved.

The 1.9 control check (`docs/campaigns/workbench-v2/ui-fix-inventory.md`, Control check) counted 321 controls on 60 screens that only test fixtures can reach. The final source audit (`docs/campaigns/workbench-v2/ui-redesign-final-audit.md`) records the same 40 original findings as outside any released route.

### Why remove them

- **Cost:** they cost almost nothing at runtime. Their code is about 80 KB of TypeScript source, about 3% of the 1.74 MB sealed Admin bundle once minified, and it never renders. The real cost is upkeep.
  - 321 controls that still need tests, reviews and screenshots.
  - Every change to shared search or evidence code has to keep pages working that nobody can open.
  - They invite approval of screens that users never see, which happened once in 1.9.
- **Simpler shared code:** removing them leaves the Workbench pages as the one implementation of Search, Evidence and Review, which is the repository's rule for reads.

### They are not cleanly separate

A plain deletion would break live code:

| File | Live importers | Role |
| --- | ---: | --- |
| `packages/admin/src/SearchScreen.tsx` | 13 | It holds the unreachable Management Search page and helpers that live screens use. `searchBody` is imported 7 times (Workbench search, Run activity, Impact, the record browser, guide transfer, turn activity, workflow lifetime). The others are `ReturnedScopeBinding`, `returnedSearchScopeMatches` and `sameIds`. |
| `packages/admin/src/EvidenceToolsScreen.tsx` | 2 | Unreachable page. `app.tsx` imports `guidedEvidenceAction` from it. |
| `packages/admin/src/ReviewScreen.tsx` | 3 | Unreachable page. `app.tsx` imports `browserReviewAction` and `isBrowserReviewRoute`, and `browserEvidenceRoutes.ts` imports it too. |
| `packages/admin/src/guidedEvidence.ts` | 4 | `isGuidedEvidenceRoute` is used by `app.tsx` and `browserEvidenceRoutes.ts`. |
| `packages/admin/src/reviewRead.ts` | 1 | Used only by `ReviewScreen.tsx`. |
| `packages/admin/src/reviewHost.ts`, `evidenceExports.ts` | 9 and 5 | Shared helpers used by live Workbench and VS Code reviews, the catalog and rendering. **Keep.** |

`app.tsx` (around lines 84–86) still renders the bridge actions for entries that are guided-evidence or review routes. The first step must establish whether any live list, such as prepared actions or Overview, ever produces such an entry. If one does, that entry must point at the Workbench route instead.

Tests that import the bridge code: `actualI3Scope.test.mjs`, `browserReview.dom.test.mjs`, `guidedEvidence.dom.test.mjs`, `guidedEvidence.test.mjs`, `guidedSearch.dom.test.mjs`, `guidedSearch.test.mjs`, `reviewRead.test.mjs`, `workbenchScoring.dom.test.mjs` and `workflowLifetime.dom.test.mjs`. The control and gallery drivers under `scripts/ui-review` that render bridge states also use it.

### Proposed approach

Do the work in this order. Each step is its own small signed commit, and the suites pass after every step.

1. **Prove nothing reaches the pages.** Add a test that walks every navigation entry, bookmark and prepared action in browser Management and VS Code Management, and asserts that none resolves to a bridge route. Record which live paths, if any, call `browserReviewAction` or `guidedEvidenceAction` today. If any does, repoint it to the matching scoped Workbench route (Search, Evidence desk or Review) and add a test that the scope is kept.
2. **Move the shared helpers out (mechanical; no behaviour change).**
   - Move `searchBody`, `ReturnedScopeBinding`, `returnedSearchScopeMatches` and `sameIds` from `SearchScreen.tsx` to a shared module, for example `packages/ui/src/workbench/searchRequest.ts`. The 1.9 per-folder Search line already lives in `packages/ui/src/workbench/search.ts`.
   - Update the 13 importers.
   - Run Admin, VS Code and the packaging closure scan, so the VSIX module list stays correct.

   This step goes in a separate commit from any deletion, per the rule that mechanical restructuring and behaviour changes don't mix.
3. **Remove the bridge routes.** Delete the bridge route entries and actions from `app.tsx` and `browserEvidenceRoutes.ts`. An old bridge bookmark should open the equivalent Workbench page for the same project, or the project page with a plain notice. It must never open a blank or broken page. Add a test for the old bookmark.
4. **Delete the page components.**
   - Delete `EvidenceToolsScreen.tsx`, `ReviewScreen.tsx`, `reviewRead.ts`, `guidedEvidence.ts` (once its route check is no longer needed) and the page part of `SearchScreen.tsx`.
   - Delete them only after a clean compile, Admin typecheck and Clippy show no remaining caller. That is the repository's evidence rule for deletion.
   - Keep `reviewHost.ts` and `evidenceExports.ts`.
5. **Retire the bridge-only tests and scripts, each with a recorded reason.**
   - Remove only the cases that render bridge pages.
   - Keep or move any case that checks a shared helper or a live behaviour, pointing it at the shared module or the Workbench page.
   - Record the reason and removing commit for every deleted test in the ledger, per the test-removal rule.
   - Remove the bridge scenes from the `scripts/ui-review` drivers, and the 60 fixture-only rows from the screen lists.
6. **Regenerate and check.**
   - Regenerate the sealed Admin assets once, and confirm the bundle shrinks.
   - Run check-repo, including the Help coverage list: remove any Help mapping that points only at a bridge action.
   - Run the full Admin and VS Code suites and the packaging checks.

### Acceptance

- No navigation entry, bookmark or prepared action in either host reaches a removed page. Old bookmarks land on a working page.
- Workbench Search, Evidence and Review behave exactly as before: the same tests pass, with none loosened.
- The shared search helpers have one owner module, with no copies.
- Every removed test has a recorded reason.
- The sealed Admin bundle is regenerated and verified. The control check and the screen list no longer contain fixture-only rows.

### Effort and risk

About half a day for one implementer, plus independent review.

The risk is in step 2. The helpers feed live Workbench search, so that step is purely mechanical, and Copilot reviews it before step 3 starts. Steps 3 and 4 are low risk once step 1's test proves the pages are unreachable.

### Owner decision needed

Remove the bridge pages as described, or turn them into real Management pages? Making them real would mean adding navigation entries, then repeating the design review, owner approval and the control check for the 60 screens. That would also create a second implementation of Search, Evidence and Review alongside Workbench. This proposal recommends removing them.
