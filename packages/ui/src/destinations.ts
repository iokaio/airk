// SPDX-License-Identifier: Apache-2.0
// Every page a user can open in AIRK Management, with its one name. A host that
// has the page says where it opens; a host that does not has no entry for it.
// `airk open --page` names the browser pages, and a test compares the two lists.

export type DestinationGroup = 'Manage' | 'Investigate' | 'Open';
type DestinationEntry = {
  readonly id: string;
  readonly label: string;
  readonly group: DestinationGroup;
  /** An SVG path drawn on a 24 by 24 grid. */
  readonly icon: string;
  /** The page in the browser's Management address. */
  readonly browser: string;
  /** The VS Code Management screen. */
  readonly vscode?: string;
};

export const DESTINATIONS = [
  { id: 'overview', label: 'Overview', group: 'Manage', browser: 'overview',
    icon: 'M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z' },
  { id: 'indexes', label: 'Indexes and sources', group: 'Manage', browser: 'index-library', vscode: 'indexes',
    icon: 'M3 5h18v5H3zM3 14h18v5H3zM6 7.5h.01M6 16.5h.01' },
  { id: 'activity', label: 'Jobs and logs', group: 'Manage', browser: 'activity', vscode: 'jobs',
    icon: 'M3 12h4l3-8 4 16 3-8h4' },
  { id: 'service', label: 'Service and recovery', group: 'Manage', browser: 'service', vscode: 'service',
    icon: 'M4 7h16M4 17h16M8 4v6M16 14v6' },
  { id: 'agents', label: 'Agents', group: 'Manage', browser: 'agents', vscode: 'agents',
    icon: 'M5 8h14v12H5zM12 3v5M9 12h.01M15 12h.01M9 16h6M2 12h3M19 12h3' },
  { id: 'workspace-switching', label: 'Workspace switching', group: 'Manage', browser: 'workspace-switching',
    icon: 'M3 5h18v5H3zM3 14h18v5H3zM6 7.5h.01M6 16.5h.01' },
  { id: 'records', label: 'Record settings', group: 'Manage', browser: 'records', vscode: 'records',
    icon: 'M9 5h12M9 12h12M9 19h12M2 5l1 1 2-2M2 12l1 1 2-2M2 19l1 1 2-2' },
  { id: 'scoring', label: 'Local scoring status', group: 'Manage', browser: 'scoring', vscode: 'scoring',
    icon: 'M4 7h16M4 17h16M8 4v6M16 14v6' },
  { id: 'search', label: 'Search and evidence', group: 'Investigate', browser: 'search',
    icon: 'M10.5 3a7.5 7.5 0 1 0 0 15 7.5 7.5 0 0 0 0-15M16 16l5 5' },
  { id: 'review', label: 'Review', group: 'Investigate', browser: 'search',
    icon: 'M9 5h12M9 12h12M9 19h12M2 5l1 1 2-2M2 12l1 1 2-2M2 19l1 1 2-2' },
  { id: 'help', label: 'Help', group: 'Open', browser: 'help',
    icon: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M9 9a3 3 0 1 1 4 3c-1 .5-1 1-1 2M12 17h.01' },
] as const satisfies readonly DestinationEntry[];
export type DestinationId = (typeof DESTINATIONS)[number]['id'];

/** The name of a page, for a menu, a title or a message that sends someone there. */
export function pageName(id: DestinationId): string {
  return DESTINATIONS.find(entry => entry.id === id)!.label;
}
