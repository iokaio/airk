# Browser Workbench search

Open **Workbench** in the signed-in Admin shell and search across the readable index sets. To check for missing indexes, choose a workspace folder before searching. **Index this folder** opens the Index Library with that folder filled in. Return to Workbench and run the retained query after indexing completes.

**Open citation** reads the indexed revision in the browser viewer. The Context and Brief activities keep selected citations in the signed-in page.

This directory projects scoped I3 code and document evidence into citations, coverage, and role prompts. The browser adapter in [Admin](../../../admin/src/workbenchSearch.ts) obtains the catalog and scope grant, runs the canonical reads, and retains their complete responses for inspection. The citation tests use the [Workbench role fixtures](../../../../fixtures/workbench-v2/README.md).
