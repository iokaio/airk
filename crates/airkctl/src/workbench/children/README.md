# Workbench child supervision

This module owns the turn-scoped coordinator pipe, the vendor-facing stdio MCP
adapter and the child lifecycle dispatcher. The host supplies the parent job,
the verified child policy and the immutable admission context. The pipe accepts
only members of the coordinator leaf. Child vendors use sibling leaves and
never receive the pipe locator. The MCP adapter provides the same six native
requests as the direct Workbench CLI. See the [Workbench contract](../CONTRACT.md).
