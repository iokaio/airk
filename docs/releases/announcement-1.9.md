# AIRK 1.9 announcement (draft)

> Draft for the user's review. Not published. The figures and open items below must be rechecked against the final 1.9.0 candidate and its ledger entry before publication. 1.9.0 is built only after the release gate passes on the installed 1.8.220 candidate.

AIRK 1.9 is the first release of AIRK Workbench v2. It is ready for daily use. We are publishing it as 1.9 rather than 2.0 because we are still fixing bugs and improving performance, and that work continues toward a production 2.0.

## What's new

- **Workbench v2.** Search, chat and verification are now organized around four roles: architect, developer, QA and writer. The Workbench is available in the browser, in VS Code and in the terminal console. When you start a turn, AIRK launches the agent CLI you chose. AIRK never starts an agent on its own.
- **Built-in reranking.** AIRK now ships the gte reranker (`Alibaba-NLP/gte-reranker-modernbert-base`) inside the installer and the portable archives. Nothing is downloaded when it runs. Search reranking and screen-context selection are on by default, and each can be turned off on its own. Scoring runs on your CPU, with nothing extra to install. A long passage is scored on its first tokens and the result says so. AIRK re-ranks up to the top 10 results within 6 seconds, or 12 seconds when any result is long. If the limit arrives part-way, AIRK keeps the scored prefix and says how many results were scored. If scoring can't finish, AIRK returns ordinary search order and tells you why.
- **Upgrades keep your indexes.** On Windows, installing a newer AIRK over a 1.9-format installation upgrades it in place. If an upgrade is interrupted, it recovers.
- **Portable deployment.** On Windows, macOS and Linux, you can unpack AIRK and run it without an installer.
- **Uninstalling keeps your data.** The Windows uninstaller asks whether to keep your indexes and settings, and keeping them is the recommended choice. A silent uninstall keeps them too. A later installer or portable setup under the same account picks up the kept indexes without reindexing. Your source folders are never touched.

## Before you install

- **Earlier releases.** If AIRK 1.8.213 or older is installed, uninstall it first. 1.9 does not carry over indexes or records from earlier releases. After installing, create your indexes again.
- **macOS.** The macOS packages are for Apple silicon. In this release they are not yet signed with a Developer ID or notarized, so macOS asks you to allow them the first time.

## Known limitations

- **Scoring speed.** Scoring is CPU-only. On a slower machine a request can reach its time limit before all 10 results have been scored. The result says how many were scored.
- **Intel Macs.** Intel Macs have not been qualified.
- **Agent scope.** Agents connected through MCP need a configured scope or folder default. Commands you run yourself use the index that covers your current folder.
- **Removing your data.** To delete AIRK's data when uninstalling, choose **Remove everything**, or pass both `/PURGE=1` and `/ACKNOWLEDGE-RESET=1` to a silent uninstall.

The full list is in the [known issues](../campaigns/workbench-v2/known-issues.md).

## What's next

Toward 2.0 we plan:

- human-readable default output for search, find and status, with JSON on request;
- signed and notarized macOS packages;
- performance work on indexing and reads;
- the fixes tracked in the known issues.
