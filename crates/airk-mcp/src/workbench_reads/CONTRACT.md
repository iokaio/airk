# Workbench read tools · Decision 8

Agents no longer reach these tools: since T15 the agent catalog is
`airk_core::agent_tools`. The text below describes the native reader that the
host retirement removes.
The exact document reader follows the [agent document contract](../../../airk-core/src/agent_assist/CONTRACT.md).
The two new catalog names map to airk_trail_query and airk_read_work
at the existing native tool owner. Alternate spellings route to the
same operations. Human-facing native operations retain their own
CLI and management discovery.

| Name | Description and schema owner |
| --- | --- |
| trail_query | Read a bounded structural slice of the admitted Workbench trail. Includes capture, gaps, witnesses and exact source revision. Core TrailQuery owns the arguments. |
| read_work | Reopen an admitted saved record or list retained records within one admitted index and Project. Core ReadWorkRequest owns both shapes. The list uses class and retention filters and authenticated continuation. |

These retained native entries are read-only and idempotent. Internal and
owner surfaces retain their reviewed admission, including the separate
Decision 21 I3 boundary for Browser lists and detail. T15 retired loopback
saved-work disclosure, its full-text setting and its cursor policy.
[Core read contract](../../../airk-core/src/workbench_records/READ_CONTRACT.md)

The native CLI and window-session catalog retains those schemas and also
advertises `read_work` with `view: "project_list"` and `airk.workbench.read-work-list/2`.
