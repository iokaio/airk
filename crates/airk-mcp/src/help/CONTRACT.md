# Native Help and shared content

Owner: `airk-mcp::help`. Help is read-only documentation. It neither opens a
collection nor executes examples. The live native owner validates selectors,
line continuations and the complete serialized response budget. A continuation
retains the selector and version; it does not silently concatenate a different
topic. Tool descriptions and input schemas come from the actual native catalog;
command descriptions come from the CLI parser's generated catalog. The
project-free owner gives exact public tool names the schema returned by MCP
discovery. Explicit native tool names still can select native definitions.
Loopback MCP Help prefers the same advertised public schemas and retains its
existing local catalog for additional guidance. Other explicit catalogs
remain authoritative for their callers.

The top-level `airk help` command reads the same generated content from its own
binary. It needs no service, no network and no scope, and takes no scope
option. Its words name a guide, a command or a generated topic, in that order;
other words are a question. `airk_core::help_search` owns the ranking of a
question for this command and for the native Help tool, and the browser receives
its word lists with the generated content. Browser Admin, Workbench Management and
loopback MCP can read the same release guides with no project. Loopback MCP
ignores connection scope and MCP roots for Help. Explicit index, index-set and
workspace selectors use the same catalog admission and typed scope refusals
as any other open read. A selected index never adds project content to a
release guide.

## Shared content contract

The approved generation path is the native owner followed by the existing
Workbench Help manifest builder. `content.json` has schema
`airk.help.native-content/1` and these required fields:

- `version`: the native package version.
- `topics`: native source order, complete `{id,title,text}` objects.
- `cliCommands`: the complete generated CLI command-path/help map.
- `helpRequestSchema`: the complete native `HelpArgs` JSON Schema.
- `tools`: the complete actual unified tool catalog, including input schemas,
  descriptions, annotations and supported extra fields.
- `nativeTools`: the complete native catalog (`airk_*` names, every
  operation), added 27 November 2026 by the user's direction. Admin and
  Workbench read operation schemas here, because the public catalog is what MCP
  advertises and no longer holds every operation under its operation name. The
  shared manifest carries it as `nativeTools`.

The Rust emitter compares generated values with retained JSON. It emits no
filesystem paths, credentials, observed live state, clock or inferred release
qualification. Source-relative provenance paths in the downstream manifest are
public authored-content identities. Updating Help content is a content change;
changing this generated test/build contract requires an explicit reviewed
decision before consumers.

`packages/vscode/scripts/build-explorer.cjs` derives the UI topics from the native IDs, titles and complete bodies. Its `--write-help-manifest` mode writes `packages/ui/generated/help-manifest.json` with schema `airk.help.manifest/1`.
Native and extension versions derive from existing version owners and must
agree. Content is channel-neutral (`channel: null`); shipped artifact identity
supplies its actual channel. UI bundles and the static website consume the
same manifest; they do not maintain another manual or parse Rust literals.

The manifest, native input and authored/generator inputs participate in the
applicable runtime, extension and container source identities. Static rendering
must retain full topic content and use safe HTML handling; a successful content
generation is not a hosted-site, listener or installed-product qualification.

## Preservation and validation

Preserve stable topic IDs, complete content, source isolation, generated command
catalog bytes, full tool schemas and the live Help line/budget/error behavior.
Date historical descriptions and keep them separate from current workflows.
Document actual service/CLI-only usage so the corpus works without VS Code.
No stale setup, launcher, process or agent-scope instructions may be presented as
current behavior. Optional Arbiter guidance must distinguish implemented controls
from available models and qualified capabilities.

The native generation test, existing CLI catalog drift test, full topic and
task-findability checks, continuation/error/schema cases and affected UI/static
generation checks qualify their own boundaries. The Usage/Help transport
[semantic cases](../../../../fixtures/split/ui_pilot/README.md) retain complete
native and formatted outcomes separately. Do not weaken or replace those
assertions when updating prose.

Generate native content with `AIRK_WRITE_HELP_CONTENT=1` and
`cargo test -p airk-mcp --lib help_content_manifest_matches_native_owners --locked --timings`.
Run that test without the variable for drift, and include
`current_help_tasks_have_complete_native_guides_and_continuations` plus the
existing Help selector/continuation/schema regressions. Regenerate the parser
catalog first when public command paths change. After Help text changes,
regenerate its native pilot payload and the I2/I3 projections before frontend
qualification; unchanged Usage input keeps its original identity.

## Help documents and `airk_help` (28 November 2026)

`docs/history/campaigns/arbiter/back-to-rust.md` step 5.3 and question 29, both decided by the
user on 28 November 2026.

- **The documents.** `docs.md` holds small documents, one question each:
  `## <id>`, then `title:` (the question), `words:` (the words people use
  for it), then the body. `docs.rs` parses it once; a malformed document is
  skipped and the `docs_are_well_formed_unique_and_small` test fails, so the
  file stays clean. Ids are unique; bodies stay under 2,000 bytes. `topics.rs`
  keeps only the structural topics the selectors need (`overview`, `topics`,
  `cli`, `commands`, `mcp`, `tools`). Every document is a topic: `topic=<id>`
  reads it, and the topic catalog lists it, so the shared content
  (`content.json`) and the Workbench Help manifest carry the documents too.
- **`question`.** `HelpArgs.question` (at most 500 bytes, no control
  characters, exclusive with `topic`, `command`, `tool` and a continuation)
  returns `{schema, version, source, question, documents[{id,title,text}],
  more[{id,title}], truncated, note?}`. Documents are ranked by their terms:
  common words are dropped and endings stripped. Title and `words:` matches
  weigh most, body matches less, each scaled by how rare the term is, and a
  whole `words:` phrase in the question adds to the score. At most
  `help.documents` documents are returned (agent settings, default 3), whole
  and within `max_bytes` (default `help.maxBytes`, 8192). The next five
  candidates are named in `more`. Nothing matching is a `note`, not an error.
- **MCP.** The native `airk_help` is the third MCP tool, advertised under its
  native name (`airk-core::tool_names`: the rename row `help → airk_help`, and
  `MCP_TOOLS`). The bare spelling `help` selects nothing. It reads no
  collection, so it answers without an index.

## Help on each surface (1.10)

- **One corpus.** The Help page of the browser, the Help panel of the editor,
  `airk help` and the `airk_help` tool show the topics of `docs.md` with the
  generated command and tool reference. No surface holds text of its own. A
  topic ends with the terminal command that prints it.
- **No service call.** The browser and the editor read
  `packages/ui/generated/help-manifest.json`, which is part of their bundle, and
  search it with the word lists that the native owner emits. The browser has no
  route for `airk_help`. Reading Help needs no folder, no group and no agent.
- **Sections.** `packages/ui/src/manual.ts` puts each authored topic into one
  section and names the common questions. A topic in no section, or in two, is an
  error of its test.
- **Coverage.** `fixtures/split/workbench_help/coverage.json` names the topic for
  each public command, MCP tool, page and message. The checker compares it with
  the generated catalogs and the page roster in both directions, so a new item
  without a topic fails, and so does a topic for an item that is gone.
- **Skills.** The topic `skills` is the one place where the released guides
  appear. Help holds no skill text, name or count of its own.
- **Privacy.** Help holds release text only. A question is a query against that
  text. It is not sent to the service, saved or logged.
