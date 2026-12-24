# Shared AIRK presentation

The browser Admin and VS Code views use these modules to render typed results and
use AIRK’s Light and Dark palettes. Each host supplies its own preference adapter
and the operations available in that view.

- `evidence/` is [the Workbench](evidence/README.md) that the browser and VS Code
  both show.
- `appearance.ts` keeps the choice of the browser between System, Light and Dark.
  `evidence/evidence.css` supplies the colors and dimensions.
- `errorCatalog.ts` supplies the user message and next step for native errors and
  unconfirmed changes.
- `manual.ts`, `helpSearch.ts` and `helpMarkdown.ts` read the published Help.

Run the [foundation tests](../../admin/test/README.md) to check outcomes,
disclosure, and appearance in the private headless fixture.
