// SPDX-License-Identifier: Apache-2.0
// The name of an agent as every Workbench screen shows it.
import { AGENT_CATALOG } from '../../../contracts-gen/i3.agent-catalog';

export function agentDisplayName(id: string): string {
  return AGENT_CATALOG.windows.find(agent => agent.id === id)?.display_name ?? id;
}
