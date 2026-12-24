# Coding-agent tool alignment

Reviewed against the official online documentation on **13 October 2026**. AIRK should keep one collection-scoped MCP tool contract across coding agents. Client-specific adapters handle registration, tool discovery, permissions, configuration versions and optional project guidance. They should not rename tools or change retrieval semantics. This is our engineering conclusion from the documented MCP integrations below, not evidence that every agent has been tested live.

**1.8.14 transport update:** current implemented setup adapters are Codex, Claude
Code and VS Code/Copilot Chat, using the authenticated native HTTPS endpoint.
Their owned configuration migration preserves original authority and policies,
then requires verified legacy-launcher and superseded-runtime cleanup on both
legacy-to-modern and modern-to-modern updates. The selected runtime, sources,
indexes and settings remain intact. Other client formats in the
dated matrix below remain unverified for this transport; they must not fall back
to generating modern stdio/launcher declarations. Preserve their configuration
and report incomplete setup. See [current setup](../product/setup/agent-integration.md).

## Common tasks and the current tools

| Agent task | AIRK tools | Practical boundary |
|---|---|---|
| Orient in an unfamiliar repository | airk_capabilities, airk_status, airk_list_files, airk_outline | Lists indexed files and syntax/document structure; native CLI/extension coverage separately measures freshness |
| Find an implementation | airk_symbols for a known exact definition name; airk_search for identifiers/keywords | Default AND lexical terms; optional vector/hybrid modes require a provisioned local model |
| Understand code before editing | airk_outline, airk_context, airk_read_file, airk_file_info | Use focused indexed excerpts; verify current source with the agent's filesystem tools before edits |
| Investigate dependencies | airk_imports, airk_code_facts, airk_relationships | Syntax dependencies plus optional source/build-bound producer assertions; incomplete graph |
| Investigate change impact | airk_code_facts, airk_relationships, airk_references, airk_context | Bounded syntax caller/impact candidates and optional SCIP implementations; ordinary references remain textual |
| Find requirements or configuration | airk_search, airk_document_facts | Filter kind=requirement/date/design/architecture/feature/decision; source statements, heading context, written bounds/units and configuration/asset facts |
| Consult documents committed to a repo | airk_document_facts, airk_context, airk_read_file | PDF pages, DOCX blocks/table rows, XLSX worksheet rows/cells and PPTX slides retain original coordinates |
| Inspect SVG or other structured assets | airk_document_facts, airk_file_info | Text/XML structure; no rendering or visual interpretation |
| Diagnose missing or incomplete evidence | airk_status, airk_capabilities, airk_file_info | Check readiness, supported extraction and partial syntax; index/reindex belongs to CLI/extension controls |
| Refresh remembered evidence | airk_changes, conditional file_info/read_file/outline/context | Save exact tokens and validators, inspect independent coverage/freshness, finish required pages and verify live bytes before edits |

The sixteen tools in the unreleased source cover focused discovery and evidence tasks shared by coding agents. Editing, shell commands, builds, tests, Git operations and resolved language navigation remain the agent's existing tools. AIRK does not duplicate these. Local vector similarity and native coverage are implemented, with the model/readiness and inventory limits documented separately. A complete resolved caller graph, repository enumeration through pagination and actual provider-token accounting remain unavailable. Changes pagination does not provide repository enumeration. Those limitations apply to every client.

Tool and parameter descriptions name the task, selection criteria and limits near the beginning: exact symbols versus lexical search, literal prefixes versus globs, snapshot reads versus current files, textual references versus semantic navigation, and extracted lines versus page/slide numbers. Initialization instructions describe a common workflow in fewer than 512 characters. The unreleased source retires `airk_history` after 1.2 removed retained revisions; other tool names and permissions remain. [Changes and conditional reads](../archives/product/interfaces/changes.md) describes exact tokens, bounded validation, cursor expiry and legacy reads without tokens. [Document indexing](../product/indexing/document-indexing.md) describes document candidates and their limits.

## Client-specific behavior to accommodate

| Client | Documented behavior | AIRK adapter or guidance |
|---|---|---|
| Codex CLI / IDE / desktop | Local clients share config.toml; server instructions guide cross-tool workflows; enabled_tools/disabled_tools filter availability. [OpenAI Docs](https://learn.chatgpt.com/docs/extend/mcp?surface=cli) | Keep important server guidance within the first 512 characters. Render scoped TOML; preserve tool policies. VS Code registration does not configure Codex. |
| Claude Code | Server instructions and task-oriented descriptions support deferred tool discovery; project MCP approval is client-owned. [Claude documentation](https://code.claude.com/docs/en/mcp#tool-search-for-mcp-server-authors) | Use the native HTTPS configuration, protected token reference and additive CA provisioning. Verify `/mcp` in the actual client; do not force all tools to load upfront. |
| VS Code / Copilot Chat | Extensions contribute an MCP definition provider and register it with vscode.lm.registerMcpServerDefinitionProvider. [Developer guide](https://code.visualstudio.com/api/extension-guides/ai/mcp#register-an-mcp-server-in-your-extension) | The current provider returns an HTTP definition for the exact native selection. Verify trust, tool visibility and cited reads in the actual host separately from the extension's internal HTTPS probe. |
| Cursor | Local stdio config uses .cursor/mcp.json; a separate Cursor extension registration API exists. [Cursor MCP guide](https://cursor.com/docs/mcp) | Existing config preview is appropriate. Direct registration is optional future work with API detection, not a presumed VS Code compatibility behavior. |
| Gemini CLI | Tools get client-side namespaces; includeTools/excludeTools filter tools; server names containing underscores can interfere with policy parsing. [Gemini MCP guide](https://geminicli.com/docs/tools/mcp-server/) | Keep AIRK's original tool names and hyphenated collection server names. Preserve filters and let Gemini handle namespaces; never implement those aliases in AIRK. |
| GitHub Copilot CLI | Uses its own mcp-config.json/project MCP files, tools filters and folder trust; .vscode/mcp.json is not read. [GitHub guide](https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-mcp-servers) | Separate CLI preview/registration is necessary even when Copilot Chat is connected. Tool enablement and call approval are separate. |
| Cline | Supports local command/args and its own MCP settings UI; tools can be disabled and autoApprove is a client setting. [Cline MCP guide](https://docs.cline.bot/mcp/mcp-overview) | Guide the real settings UI and tool visibility; preserve existing approval choices. |
| Roo Code | Project .roo/mcp.json overrides global entries; disabledTools and alwaysAllow affect tool availability/approval. [Roo guide](https://roocodeinc.github.io/Roo-Code/features/mcp/using-mcp-in-roo/) | Render project settings; guide users to check disabled tools rather than changing server semantics or granting blanket approval. |
| OpenCode stable / V2 | Stable uses mcp.<name> and prefixed tools; V2 uses mcp.servers.<name> and defaults to Code Mode. [Stable guide](https://opencode.ai/docs/en/mcp-servers/), [V2 guide](https://dev.opencode.ai/v2/docs/mcp-servers/) | Select the installed configuration version; retain separate renderers. Code Mode is client behavior and requires no renamed AIRK tool surface. |
| Kilo Code | Current config uses local command arrays; server instructions enter model context; permission names are client-namespaced. [Kilo guide](https://kilo.ai/docs/automate/mcp/using-in-kilo-code) | Use the current Kilo schema rather than old Roo paths. Shared server instructions apply; preserve the client's permission policy. |
| Amazon Q Developer IDE | GUI writes agent configuration and offers per-tool Ask/Always allow/Deny. [AWS guide](https://docs.aws.amazon.com/amazonq/latest/qdeveloper-ug/mcp-ide.html) | Guide local stdio setup using connection details. Do not treat those details as a complete agent configuration document. |
| Junie CLI / IDE | Shares MCP JSON configuration; ACP's /mcp is a read-only listing rather than the installation assistant. [Junie guide](https://junie.jetbrains.com/docs/junie-cli-mcp-configuration.html) | Guide the correct installed surface; render the existing scoped config and use listing/runtime status for verification. |
| Windsurf legacy Cascade / Devin Desktop | Current Cascade docs distinguish the legacy agent from Devin Local and document a 100-tool total cap plus disabledTools. [Current Cascade guide](https://docs.devin.ai/desktop/cascade/mcp) | Identify the agent/version before configuration guidance. Fourteen AIRK tools fit alone; other servers may require a user-selected subset. Do not apply legacy settings to Devin Local. |

These clients discover standard MCP tool definitions. Their displayed/namespaced identifiers and allowlist keys can differ; configuration adapters must use the client's documented convention. Tool annotations are hints, not a substitute for the client's trust and approval controls or AIRK's server-side scope enforcement. [MCP tool specification](https://modelcontextprotocol.io/specification/2025-11-25/server/tools) defines the shared contract.

## Agent Lean evidence

Choose `airk_search` for conceptual discovery and `airk_code_facts`/`airk_outline` for declarations and written signatures. In Agent Lean, code/document facts default to compact records; request `compact: false` only when the richer indexed metadata is useful. Use `airk_capabilities` with an exact `adapter` for focused coverage rather than expanding the complete rich catalog. Original spans and hashes remain evidence validators; verify live source before editing.

Selecting Agent Lean changes collection evidence through an explicit index publication. It does not change client tool permissions or enable missing facts. Rich Structure (`balanced`) and Search Only (`essential`) retain their stored identities. [1.2.3](../releases/release-1.2.3.md) made Agent Lean the new-collection default. The later unreleased source removes the unsupported history tool; broader task-quality qualification remains separate follow-up work.

## Guidance and verification

Offer a short optional project-instruction snippet using the client's supported instruction surface. It should say to use AIRK for focused indexed evidence, select symbols/outline for structure, use short lexical keywords for search, expand only useful hits, cite original locations and verify current source before edits. Never overwrite an existing AGENTS.md, CLAUDE.md or client rule file, and never install retrieved file text as instructions. A guidance-preview wizard is planned; initialization instructions already provide the portable baseline.

Avoid a mandatory capabilities/status call before every request. Check them when beginning unfamiliar work, selecting unsupported formats, seeing not-ready errors or investigating revisions. On truncated results, narrow names/prefixes or increase a bounded limit deliberately. Repeating the same broad call does not paginate it. Index through the existing CLI/extension when needed; the MCP worker remains read-only and cannot silently switch collections.

Before claiming a client is qualified, connect it and exercise orientation, exact-definition lookup, lexical discovery, document facts, bounded context, textual usages, not-ready/error behavior and a changed generation. Check that disabled tools remain unavailable and the agent does not misinterpret coordinates or freshness. AIRK's native MCP tests and isolated VS Code extension-host smoke establish server behavior; they do not establish model tool selection or live compatibility for all clients. Local usage reports expose aggregate tool activity without retaining query/source text; paired task evaluations are needed to establish practical savings or usefulness.

See [setup routes](../product/setup/agent-integration.md), [MCP contracts](../product/interfaces/mcp.md) and [usage reporting](../product/usage/usage-reporting.md) for implementation boundaries and remaining work.
