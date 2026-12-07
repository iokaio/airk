# AIRK 1.9 announcement (draft)

> Draft for the user's review. Not published. The figures and open items below must be rechecked against the final 1.9.0 candidate and its ledger entry before publication.

AIRK 1.9 is the first release of AIRK Workbench v2. It is ready for daily use. We are publishing it as 1.9 rather than 2.0 because we are still fixing bugs and improving performance, and that work continues toward a production 2.0.

## What's new

- **Workbench v2.** Search, chat and verification are now organized around four roles: architect, developer, QA and writer. The Workbench is available in the browser, in VS Code and in the terminal console. When you start a turn, AIRK launches the agent CLI you chose. AIRK never starts an agent on its own.
- **Built-in reranking.** AIRK includes the gte reranker (`Alibaba-NLP/gte-reranker-modernbert-base`) in the installers and portable archives. Search reranking and Screen context selection work offline and are on by default. Each can be turned off independently. If scoring can't finish, AIRK explains why and returns ordinary search order or unscored context.
- **GPU scoring.** On Windows and Linux x64, AIRK includes its own ONNX Runtime CUDA providers. You need a compatible NVIDIA GPU and driver, CUDA 12.8 Update 1 and cuDNN 9.10.2 for CUDA 12 (9.10.2.21 on Linux). The exact installation steps are in `airk help gpu-scoring-windows` and `airk help gpu-scoring-linux`. On Apple silicon with macOS 15 or later, AIRK uses Core ML, which comes with macOS. GPU scoring defaults to on. Turn it off with `workbench.scoring.gpu`. AIRK uses INT8 CPU scoring on every platform while the GPU warms up or when the GPU route is unavailable. `airk scoring status` shows `CPU fallback: <code> (<text>)`, with `gpu_warming` while the GPU route loads.
- **Index management.** Version 1.9 removes the option to split an existing index into a new one. Use query filters or create a separate index for sources you manage independently. AIRK also caps the number of projects it keeps resident based on detected RAM and the memory preset. For example, the default Balanced preset keeps at most one resident project on an 8 GiB machine.
- **Startup status.** If an index status read reaches its deadline during service startup, AIRK reports **Service starting**. It shows index readiness and counts after it receives an observation.
- **Upgrades keep your indexes.** Installing a newer AIRK over a 1.9-format installation upgrades it in place. If an upgrade is interrupted, it recovers.
- **Portable deployment.** On Windows, macOS and Linux, you can unpack AIRK and run it without an installer.

The ledger records about 44 ms for a warm batch of four pairs on a Windows RTX A6000, compared with 909 ms on CPU, and about 44 ms for a warm four-pair batch under WSL2. On the Mac Neo, a pass over the 30-pair panel took about 430 ms with Core ML and about 840 ms on CPU. Final 1.9.0 gate timings are **TBD**. [Workbench ledger](../Workbench-v2/ledger.md#6-december-2026--release-windows-cuda-route-on-the-a6000)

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
