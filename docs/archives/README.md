# Archived documentation

This folder holds documentation for earlier versions of AIRK. Each page opens with the versions it describes and a link to the page that covers the subject in 1.10; follow that link for 1.10 instructions. For current documentation, start at the [documentation index](../README.md).

Archived pages keep their original folder structure below this directory.

## Archives and history

The archives hold what a user or developer of an earlier version read: guides, interface descriptions, design pages and the plans for one release. [History](../history/README.md) holds the record of how the project was built: campaign plans, reviews, ledgers and superseded proposals. Read the archives to learn how an earlier version behaved. Read history to learn why it was built that way.

A few pages for earlier versions remain in the current folders because a contract, a tool or a published link uses their path. Each of those says at the top which versions it describes.

## Pages

<!-- archive index: start -->
| Page | Describes AIRK | AIRK 1.10 page |
| --- | --- | --- |
| [Historical AIRK 1.3 index runtime](architecture/current-index-runtime.md) | 1.2 and 1.3 | [the architecture guide](../architecture/airk-architecture.md) |
| [Local ingestion and setup boundaries](architecture/ingest-hardening.md) | 1.1 | [the source scope contract](../../crates/airk-ingest/src/source_scope/CONTRACT.md) |
| [Native indexing scheduler](architecture/native-scheduler.md) | 1.2 and 1.3 | [source watching](../architecture/service/service-source-watching.md) |
| [Request execution and verification costs](architecture/request-execution.md) | 1.3 and 1.4 | [service resources](../architecture/service/service-resources.md) |
| [Storage and retrieval scale qualification](architecture/scale-qualification.md) | 1.1, measured in October 2026 | [test execution and measurements](../development/ci-and-builds.md#test-execution-and-measurements) |
| [Retained indexed changes](architecture/service/service-change-retention.md) | 1.4 to 1.8, a feature removed in November 2026 | [index freshness](../architecture/service/service-freshness.md) |
| [Service client adapters and request recovery](architecture/service/service-client-adapters.md) | 1.4 to 1.9 | [the architecture guide](../architecture/airk-architecture.md) |
| [Guarded project configuration](architecture/service/service-configuration.md) | 1.4 | [the architecture guide](../architecture/airk-architecture.md) |
| [Trusted service console](architecture/service/service-console.md) | 1.4 to 1.9 | [the Admin pages](../product/setup/admin-pages.md) |
| [Shared embedding runtime](architecture/service/service-embedding.md) | 1.4 to 1.9, whose models 1.10 removed | [search execution](../product/interfaces/search-execution.md) |
| [Retained service events and explicit retry](architecture/service/service-events.md) | 1.4 | [the architecture guide](../architecture/airk-architecture.md) |
| [Cached project inspection for the service console](architecture/service/service-inspection.md) | 1.4 | [the architecture guide](../architecture/airk-architecture.md) |
| [Service worker ownership and durable jobs, protocol 1](architecture/service/service-jobs.md) | 1.4 | [the architecture guide](../architecture/airk-architecture.md) |
| [Reviewed legacy transition](architecture/service/service-legacy-transition.md) | 1.4 | [installation](../product/setup/service-installation.md) |
| [Bounded service diagnostics](architecture/service/service-logging.md) | 1.4 to 1.8 | [operations](../operations.md) |
| [Durable service maintenance plans](architecture/service/service-maintenance.md) | 1.4 | [the architecture guide](../architecture/airk-architecture.md) |
| [Native project management clients](architecture/service/service-native-management.md) | 1.4 | [the VS Code extension](../product/setup/vscode-extension.md) |
| [Native process ownership and cleanup](architecture/service/service-processes.md) | 1.4 | [the process model](../architecture/process-model.md) |
| [Service job progress and stall handling](architecture/service/service-progress.md) | 1.4 to 1.9 | [the process model](../architecture/process-model.md) |
| [Native service and direct query protocol 1](architecture/service/service-protocol.md) | 1.4 to 1.6 | [the architecture guide](../architecture/airk-architecture.md) |
| [Service provider lifetime](architecture/service/service-provider-lifetime.md) | 1.4 | [the process model](../architecture/process-model.md) |
| [Service publication and bounded readers](architecture/service/service-publication.md) | 1.4 and 1.5 | [the architecture guide](../architecture/airk-architecture.md) |
| [Indexed call candidates and temporary read retries](architecture/service/service-retrieval.md) | 1.4 to 1.8 | [the architecture guide](../architecture/airk-architecture.md) |
| [Reviewed runtime upgrades and rollback](architecture/service/service-runtime-transitions.md) | 1.4 and 1.5 | [installation](../product/setup/service-installation.md) |
| [Service storage ownership](architecture/service/service-storage-ownership.md) | 1.4 to 1.8 | [the architecture guide](../architecture/airk-architecture.md) |
| [Service vector regeneration](architecture/service/service-vector-regeneration.md) | 1.4 to 1.9, whose vectors 1.10 removed | [search execution](../product/interfaces/search-execution.md) |
| [Earlier AIRK CLI contracts](cli.md) | 1.8 and 1.9 | [the command-line guide](../cli.md) |
| [Redesign proposal images (folder)](design/proposal/README.md) | 1.9, the images of the interface redesign proposal | [the screen gallery](../design/screens/README.md) |
| [Native journey fixture compatibility — 8 November 2026](development/testing/fixture-compatibility.md) | 1.5 to 1.8, a test fixture record of 8 November 2026 | [the testing guide](../testing/guide.md) |
| [Review of code-indexing recommendations](product/indexing/code-indexing-options.md) | 1.1, a review dated 13 October 2026 | [the formats AIRK indexes](../product/indexing/formats.md) |
| [Embedded CPU models in AIRK 1.9](product/indexing/embedded-models.md) | 1.9, whose models 1.10 removed | [search execution](../product/interfaces/search-execution.md) |
| [Embedding cache packs](product/indexing/embedding-cache-packs.md) | 1.6 to 1.9, whose models 1.10 removed | [search execution](../product/interfaces/search-execution.md) |
| [Automatic indexing recovery in 1.5.7](product/indexing/index-self-healing.md) | 1.5 | [managing indexes](../product/indexing/index-management.md) |
| [Local vector models and retrieval](product/indexing/local-models.md) | 1.2 to 1.9, whose models 1.10 removed | [search execution](../product/interfaces/search-execution.md) |
| [Per-file profile family reporting — P11a](product/indexing/profile-family-reporting.md) | 1.8 and 1.9 | [the formats AIRK indexes](../product/indexing/formats.md) |
| [Current-index cleanup](product/indexing/retention.md) | 1.2 | [managing indexes](../product/indexing/index-management.md) |
| [Semantic indexing and model qualification in AIRK 1.9](product/indexing/semantic-index-optimization.md) | 1.6 to 1.9, whose models 1.10 removed | [search execution](../product/interfaces/search-execution.md) |
| [Explicit vector selection](product/indexing/vector-selection.md) | 1.2 to 1.9, whose vectors 1.10 removed | [search execution](../product/interfaces/search-execution.md) |
| [Changes and conditional reads](product/interfaces/changes.md) | 1.2 to 1.8, a feature removed in November 2026 | [index freshness](../architecture/service/service-freshness.md) |
| [CLI developer guide](product/interfaces/cli-developer-guide.md) | 1.8 and 1.9 | [the command-line guide](../cli.md) |
| [Resumable discovery](product/interfaces/discovery.md) | 1.1 to 1.9 | [the MCP tool guide](../product/interfaces/mcp.md) |
| [Evidence guidance (removed 27 November 2026)](product/interfaces/evidence-guidance.md) | 1.8, a feature removed in November 2026 | [the MCP tool guide](../product/interfaces/mcp.md) |
| [MCP tools](product/interfaces/mcp.md) | 1.5 through 1.9 and pre-release transports | [the MCP tools](../product/interfaces/mcp.md) |
| [Recommendations and agent query scope](product/interfaces/recommendations.md) | 1.8, a feature that later builds removed | [combined reads](../product/interfaces/combined-reads.md) |
| [Lean and Rich replies](product/interfaces/reply-detail.md) | 1.8 and 1.9 | [the MCP tool guide](../product/interfaces/mcp.md) |
| [Saved-source verification](product/interfaces/source-verification.md) | 1.8 and 1.9 | [`airk verify` in the CLI reference](../cli-reference.md#airk-verify) |
| [One AIRK MCP connection](product/interfaces/unified-mcp.md) | 1.5 to 1.9 | [the MCP tool guide](../product/interfaces/mcp.md) |
| [Coding-agent MCP setup](product/setup/agent-integration.md) | 1.8 and 1.9 | [coding-agent setup](../product/setup/agent-integration.md) |
| [Google Antigravity MCP setup](product/setup/antigravity-mcp.md) | 1.1 to 1.9 | [agent setup](../product/setup/agent-integration.md) |
| [Offline service installation and lifecycle](product/setup/service-installation.md) | 1.4 through 1.9, including pre-release installers | [installation and recovery](../product/setup/service-installation.md) |
| [1.9.1 fixes (folder)](roadmap/1.9.1/README.md) | 1.9, the fixes planned for 1.9.1 | [the roadmap](../roadmap/README.md) |
<!-- archive index: end -->

The table comes from `scripts/dev/docs-reorg/archive-pages.tsv`. The [tool notes](../../scripts/dev/docs-reorg/README.md) explain how to add a page.
