# Shared AIRK presentation

The browser Admin and VS Code views use these modules to render typed results and
use AIRK’s Light and Dark palettes. Each host supplies its own preference adapter
and the operations available in that view.

- `evidence/` is [the Workbench](evidence/README.md) that the browser and VS Code
  both show.
- `appearance.ts` renders the title bar and connects the radio control to the
  host’s preference. `workbench/palette.css` and `density.css` supply the colors
  and dimensions.
- `resultPresenter.ts` takes a typed observation and an operation’s wording to
  produce a result notice. `errorCatalog.ts` supplies the user message and next
  step for native errors and unconfirmed changes.
- `workbench-page-titles.json` supplies Workbench page titles to the terminal,
  browser and VS Code. The graphical destination catalog owns menu icons and
  each host keeps its own navigation actions.
- `nameResolver.ts` takes display data from the caller’s current scope. Keep the
  underlying identifiers in request state and use the resolved label in the UI.
- `presentation.ts` renders notices, lists and controls through the caller’s
  element factory. Pass complete public data to Details only on views
  that permit it. Supply host callbacks for any actions the view offers.

Run the [foundation tests](../../admin/test/README.md) to check outcomes,
disclosure, and appearance in the private headless fixture.
