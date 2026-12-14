// SPDX-License-Identifier: Apache-2.0
import type { WorkbenchDestinationId } from '../../ui/src/destinations';
import { browserPath, type BrowserRoute } from './browserRoutes';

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
