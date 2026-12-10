# AIRK 1.9 announcement (draft)

> Draft for the user's review. Not published. The figures and open items below must be rechecked against the final 1.9.0 candidate and its ledger entry before publication.

AIRK 1.9 introduces Workbench v2, where you can review an agent's work against evidence indexed on your own machine. Work on performance and reliability continues toward 2.0.

## What's new

- **Workbench v2.** Search, chat and verification are now organized around four roles: architect, developer, QA and writer. The Workbench is available in the browser, in VS Code and in the terminal console. When you start a turn, AIRK launches the agent CLI you chose. AIRK never starts an agent on its own.
- **Built-in reranking.** AIRK includes the gte reranker (`Alibaba-NLP/gte-reranker-modernbert-base`) in the installers and portable archives. Search reranking and Screen context selection work offline and are on by default. Each can be turned off independently. If scoring produces zero scores, AIRK gives the reason and returns ordinary search order or unscored context.
- **Offline scoring and indexing.** Workbench scoring and indexing run on the CPU on every platform. Both models are built into the service as FP16 weights and run at FP32 with candle. The gte scorer considers up to eight leading candidates and identifies passages it shortened. At the deadline, it keeps the scores for the consecutive leading candidates that finished and reports how many scored. AIRK sizes the shared inference pool from the service CPU budget at startup.
- **Saved records.** Browse a project's records across its indexes in the browser, the console or `airk records`. Portable v3 bundles carry records with citations to several indexes. Records Help explains how to find and reopen them.
- **Changes during a turn.** The trail lists files added, changed or removed in the turn's write folder and says when its view is incomplete. It reports changes by anyone working in that folder during the turn.
- **Reads across indexes.** AIRK uses the approved selection for the whole request. Ready indexes get the execution time, and each index's coverage and source locations travel with the results.
- **Index management.** Version 1.9 removes the option to split an existing index into a new one. Use query filters or create a separate index for sources you manage independently. AIRK also caps the number of projects it keeps resident based on detected RAM and the memory preset. For example, the default Balanced preset keeps at most one resident project on an 8 GiB machine.
- **Startup status.** If an index status read reaches its deadline during service startup, AIRK reports **Service starting**. It shows index readiness and counts after it receives an observation.
- **Upgrades keep your indexes.** Installing a newer AIRK over a 1.9-format installation upgrades it in place. If an upgrade is interrupted, it recovers.
- **Portable deployment.** On Windows, macOS and Linux, you can unpack AIRK and run it without an installer.

On the development workstation, a warm request of eight long pairs took about 1.2 s, and about 1.9 s when limited to 4 cores. Final 1.9.0 gate timings are **TBD**. [Workbench ledger](../campaigns/workbench-v2/ledger.md)

Index-set reads honor the selected sources, and failed set creation cleans up after itself. VS Code Search recovers from stale selections. Claude Stop preserves the first terminal outcome, and scoring resumes warming after resource or settings changes. Setup can retire an owned index root after a quota writer stops partway through a reservation. Registry clients report uncertain outcomes and can recover the result with the original request key where supported.

The release checks cover Admin bookmark and Evidence watch timing, VS Code covering-index selection, the Workbench browser and Trail, the selected agent process and Copilot's read-only refusal, registry fixture outcomes, and hook evidence rechecks. `AGENTS.md` is now the repository's sole agent rules file. [Detailed changes and gate status](release-1.9.0.md)

## Before you install

- **Earlier releases.** If AIRK 1.8.213 or older is installed, uninstall it first. 1.9 does not carry over indexes or records from earlier releases. After installing, create your indexes again.
- **macOS.** The macOS packages are for Apple silicon. Final Developer ID signing and notarization status is **TBD**.

## Known limitations

- **Intel Macs.** Intel Macs have not been qualified.
- **Agent scope.** Agents connected through MCP need a configured scope or folder default. Commands you run yourself use the index that covers your current folder.
- **Uninstalling.** The Windows uninstaller keeps indexes and settings by default. Choose **Remove everything** to remove AIRK's data. Your source folders are never touched.

The full list is in the [known issues](../campaigns/workbench-v2/known-issues.md).

## What's next

Toward 2.0 we plan:

- human-readable default output for search, find and status, with JSON on request;
- signed and notarized macOS packages;
- performance work on indexing and reads;
- the fixes tracked in the known issues.
