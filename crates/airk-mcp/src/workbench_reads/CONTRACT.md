# Workbench read tools · Decision 8

The public loopback catalog advertises six operations:
find_code, related_code, airk_help, trail_query, read_work and read_document.
The exact document reader follows the [agent document contract](../../../airk-core/src/agent_assist/CONTRACT.md).
The two new catalog names map to airk_trail_query and airk_read_work
at the existing native tool owner. Alternate spellings route to the
same operations. Human-facing native operations retain their own
CLI and management discovery.

| Name | Description and schema owner |
| --- | --- |
| trail_query | Read a bounded structural slice of the admitted Workbench trail. Includes capture, gaps, witnesses and exact source revision. Core TrailQuery owns the arguments. |
| read_work | Reopen an admitted saved record or list retained records within one admitted index and Project. Core ReadWorkRequest owns both shapes. The list uses class and retention filters and authenticated continuation. |

Both entries have readOnlyHint and idempotentHint true, destructiveHint
and openWorldHint false. Discovery and Help use the actual native
catalog entries. Use the existing agent allowlist and scope projection,
which leaves list_scopes outside public agent discovery. Help remains
the bundled-content reader. MCP arguments carry no install path,
private disclosure selector or authority field. Existing open scope
and roots are resolved by native admission.

Any local process can ask the tokenless loopback endpoint for the
admitted structural trail. Under the 2 December 2026 user decision,
read_work defaults to titles-only on tokenless loopback. It returns
record existence, class, title, status, decision owner, citations and
locators with revisions. Bodies and excerpts require the user's
full-text setting, which defaults off and warns that local programs
running as the user can read saved records. The setting applies only to
admitted indexes and roots. Disabling it revokes full text immediately
and invalidates prior loopback cursors. Verified private CLI and I2
sessions use owner disclosure. Browser discovery and detail use the
separate Decision 21 I3 admission and disclosure boundary. Browser lists
remain titles-only independently of this setting. All modes
enforce retention and exclude conversations. Wire advertisement
follows reviewed callable native handlers. Compare the six names,
alias refusals, request and result schemas, and complete results over
real MCP, CLI/session, Workbench and Admin for equivalent admission. [Core read contract](../../../airk-core/src/workbench_records/READ_CONTRACT.md)

The resident open catalog exposes the two Workbench definitions with Core's
input and result schemas. The existing public aliases are retained. The
scope comes from the configured connection or the admitted working-folder
selection, and each public Workbench read requires one index. The native owner
catalog for CLI and window sessions retains those schemas and also advertises
`read_work` with `view: "project_list"` and `airk.workbench.read-work-list/2`.
The public list stays at `airk.workbench.read-work-list/1`. Both catalogs
use the same canonical service read owner, applying each caller's admission.
[Cross-index project browsing](../../../airk-core/src/workbench_records/READ_CONTRACT.md#cross-index-project-browsing)
