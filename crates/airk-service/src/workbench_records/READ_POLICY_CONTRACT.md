# Workbench loopback disclosure in AgentSettings

The resident service reads the owner-only workbench.readWork.loopbackFullText
key from the per-installation agent-settings.json file. The dedicated I1
workbench_record_disclosure operation supplies the current setting and the
local-program warning. A missing or invalid value means titles only.
[Settings owner](../../../airk-core/src/agent_assist/CONTRACT.md#workbench-v2-settings)

The service serializes disclosure admission with owner changes. Its
instance-local policy generation advances on observed mode changes and
fences loopback cursors. Retention and admitted scope apply at every read.
The retained [airk.workbench.read-policy/1 fixture](policy-v1.json) describes
the earlier experimental file. The service uses AgentSettings for live
disclosure and supplies no import from that file.

### Decision 63. Reading a project turn

The optional `recording_index` on `trail_query` selects the session’s storage index within the admitted scope. Without it, an exact session can be resolved from the sequence heads of the admitted whole indexes. A trail read requires an enabled source root on its owning index, including when an owner is named explicitly. Each project reference resolves against its own admitted root and source path. The read pins each evidence index’s live publication once for the whole page, including a failed attempt to open it. An unavailable item returns its position, owning turn and typed reason. Filters never test withheld paths or observation details. Unavailable rows consume the same count and byte budgets as visible rows. The query cursor continues to bind the full scope, selector and session. A retained outside-folder admission gap gives every page the visible condition “Write folder is outside the indexed project”.
