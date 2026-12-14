// SPDX-License-Identifier: Apache-2.0
import type { WorkbenchDestinationId } from '../../ui/src/destinations';
import type { Destination } from '../../ui/src/workbench/shell';
import { browserPath, INDEX_LIBRARY, LOCAL_SCORING_ANCHOR, type BrowserRoute, type ManageView } from './browserRoutes';

// Role activities without their own URL stay in the Workbench search screen.
export const projectPageDestinations = [
  'Search', 'Assignments', 'Query records', 'Indexes', 'Agents', 'Service', 'Jobs and logs',
  'Conversation', 'Local records', 'Workspaces', 'Local model', 'Policy settings', 'Workbench Help',
] as const satisfies readonly Destination[];

export const projectManagementPages: Partial<Record<ManageView, { title: string; destination: Destination }>> = {
  overview: { title: 'Project overview', destination: 'Workspaces' },
  agents: { title: 'Agent sessions', destination: 'Agents' },
  'agent-settings': { title: 'Policy settings', destination: 'Policy settings' },
  logs: { title: 'Logs', destination: 'Jobs and logs' },
  help: { title: 'Help', destination: 'Workbench Help' },
  search: { title: 'Search', destination: 'Search' },
};

export function projectDestinationPath(space: string, item: Destination): string {
  switch (item) {
    case 'Indexes': return INDEX_LIBRARY; // Link fallback for the in-page Index Library action.
    case 'Local model': return browserPath({ space, area: 'workbench', view: 'search' }) + LOCAL_SCORING_ANCHOR;
    case 'Service': return browserPath({ space: 'service', area: 'manage', view: 'service' });
    case 'Jobs and logs': return browserPath({ space, area: 'manage', view: 'logs' });
    case 'Agents': case 'Assignments': return browserPath({ space, area: 'manage', view: 'agents' });
    case 'Policy settings': return browserPath({ space, area: 'manage', view: 'agent-settings' });
    case 'Workbench Help': return browserPath({ space, area: 'manage', view: 'help' });
    case 'Workspaces': return browserPath({ space, area: 'manage', view: 'overview' });
    case 'Local records': case 'Query records': return browserPath({ space, area: 'workbench', view: 'records' });
    case 'Conversation': return browserPath({ space, area: 'workbench', view: 'compose' });
    default: return browserPath({ space, area: 'workbench', view: 'search' });
  }
}

export function workbenchPath(space: string, id: WorkbenchDestinationId): string {
  switch (id) {
    case 'management': return browserPath({ space, area: 'manage', view: 'overview' });
    case 'help': return browserPath({ space, area: 'manage', view: 'help' });
    default: return browserPath({ space, area: 'workbench', view: id });
  }
}

export function workbenchDestination(route: BrowserRoute | undefined): WorkbenchDestinationId {
  if (!route) return 'search';
  if (route.area === 'workbench') return route.view === 'compose' ? 'search' : route.view;
  if (route.view === 'help') return 'help';
  if (route.view === 'agents') return 'activity';
  return 'management';
}
