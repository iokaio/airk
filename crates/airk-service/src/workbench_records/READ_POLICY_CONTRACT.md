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
