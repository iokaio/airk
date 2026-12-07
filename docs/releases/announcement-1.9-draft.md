# AIRK 1.9 announcement (draft)

> Draft for the user's review. Not published. The figures and open items below must be rechecked against the final 1.9.0 candidate and its ledger entry before publication.

AIRK 1.9 is the first release of AIRK Workbench v2. It is ready for daily use. We are publishing it as 1.9 rather than 2.0 because we are still fixing bugs and improving performance, and that work continues toward a production 2.0.

## What's new

- **Workbench v2.** Search, chat and verification are now organized around four roles: architect, developer, QA and writer. The Workbench is available in the browser, in VS Code and in the terminal console. When you start a turn, AIRK launches the agent CLI you chose. AIRK never starts an agent on its own.
- **Built-in reranking.** AIRK includes the gte reranker (`Alibaba-NLP/gte-reranker-modernbert-base`) in the installers and portable archives. Search reranking and Screen context selection work offline and are on by default. Each can be turned off independently. If scoring can't finish, AIRK explains why and returns ordinary search order or unscored context.
- **Scoring runs on CPU.** The reranker runs on the CPU on every platform, with nothing extra to install, and there is no GPU option. A long passage is scored on its first tokens and the result says so. If the 2-second limit arrives part-way, AIRK keeps what was scored and says how many results that was.
- **Index management.** Version 1.9 removes the option to split an existing index into a new one. Use query filters or create a separate index for sources you manage independently. AIRK also caps the number of projects it keeps resident based on detected RAM and the memory preset. For example, the default Balanced preset keeps at most one resident project on an 8 GiB machine.
- **Startup status.** If an index status read reaches its deadline during service startup, AIRK reports **Service starting**. It shows index readiness and counts after it receives an observation.
- **Upgrades keep your indexes.** Installing a newer AIRK over a 1.9-format installation upgrades it in place. If an upgrade is interrupted, it recovers.
- **Portable deployment.** On Windows, macOS and Linux, you can unpack AIRK and run it without an installer.

On the development workstation, a warm request of eight long pairs took about 1.2 s, and about 1.9 s when limited to 4 cores. Final 1.9.0 gate timings are **TBD**. [Workbench ledger](../Workbench-v2/ledger.md)

## Before you install

- **Earlier releases.** If AIRK 1.8.213 or older is installed, uninstall it first. 1.9 does not carry over indexes or records from earlier releases. After installing, create your indexes again.
- **macOS.** The macOS packages are for Apple silicon. Final Developer ID signing and notarization status is **TBD**.

## Known limitations

- **Intel Macs.** Intel Macs have not been qualified.
- **Agent scope.** Agents connected through MCP need a configured scope or folder default. Commands you run yourself use the index that covers your current folder.
- **Uninstalling.** The Windows uninstaller keeps indexes and settings by default. Choose **Remove everything** to remove AIRK's data. Your source folders are never touched.

The full list is in the [known issues](../Workbench-v2/known-issues.md).

## What's next

Toward 2.0 we plan:

- human-readable default output for search, find and status, with JSON on request;
- signed and notarized macOS packages;
- performance work on indexing and reads;
- the fixes tracked in the known issues.
