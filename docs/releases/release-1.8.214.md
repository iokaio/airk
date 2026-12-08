# AIRK 1.8.214 Workbench source candidate

AIRK Service includes the pinned gte scorer for Search reranking and Screen
context selection. Both settings default on and can be switched independently.
If scoring cannot finish, the service reports the reason and returns the
ordinary Search order or the unscored selection. Relevance can vary with the
query, indexed content and scoring model.

Installers and portable archives include both model graphs, the tokenizer,
configuration, licence and notice. This candidate uses INT8 inference on CPU.
Windows, Linux and macOS portable packages use the same native setup as the
installers. The separate universal VSIX provides the editor interface.

Build and installed qualification are tracked in the [Workbench ledger](../campaigns/workbench-v2/ledger.md).
See [Workbench installation notes](workbench-v2-installer.md) for setup and
record transfer guidance.
