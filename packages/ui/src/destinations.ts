// SPDX-License-Identifier: Apache-2.0
// Every page a user can open in AIRK Management, with its one name. A host that
// has the page says where it opens; a host that does not has no entry for it.
// `airk open --page` names the browser pages, and a test compares the two lists.

import workbenchPageTitles from './workbench-page-titles.json';

export type DestinationGroup = 'Manage' | 'Open';
type DestinationEntry = {
  readonly id: string;
  readonly label: string;
  /** Its place in the browser's menu. A page without one is opened from another page. */
  readonly group?: DestinationGroup;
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
  { id: 'projects', label: 'Projects', group: 'Manage', browser: 'projects',
    icon: 'M3 5h6l2 3h10v11H3z' },
  { id: 'indexes', label: 'Indexes and sources', group: 'Manage', browser: 'index-library', vscode: 'indexes',
    icon: 'M3 5h18v5H3zM3 14h18v5H3zM6 7.5h.01M6 16.5h.01' },
  { id: 'activity', label: 'Jobs and logs', group: 'Manage', browser: 'activity', vscode: 'jobs',
    icon: 'M3 12h4l3-8 4 16 3-8h4' },
  { id: 'service', label: 'Service and recovery', group: 'Manage', browser: 'service', vscode: 'service',
    icon: 'M4 7h16M4 17h16M8 4v6M16 14v6' },
  { id: 'agents', label: 'Agents', group: 'Manage', browser: 'agents', vscode: 'agents',
    icon: 'M5 8h14v12H5zM12 3v5M9 12h.01M15 12h.01M9 16h6M2 12h3M19 12h3' },
  { id: 'settings', label: 'Settings', group: 'Manage', browser: 'workspace-switching',
    icon: 'M12 8.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7M12 2.5v3M12 18.5v3M2.5 12h3M18.5 12h3M5.3 5.3l2.1 2.1M16.6 16.6l2.1 2.1M5.3 18.7l2.1-2.1M16.6 7.4l2.1-2.1' },
  { id: 'folder-defaults', label: 'Folder defaults', browser: 'workspace-switching',
    icon: 'M3 5h18v5H3zM3 14h18v5H3zM6 7.5h.01M6 16.5h.01' },
  { id: 'records', label: 'Record settings', browser: 'records', vscode: 'records',
    icon: 'M9 5h12M9 12h12M9 19h12M2 5l1 1 2-2M2 12l1 1 2-2M2 19l1 1 2-2' },
  { id: 'scoring', label: 'Local scoring status', browser: 'scoring', vscode: 'scoring',
    icon: 'M4 7h16M4 17h16M8 4v6M16 14v6' },
  { id: 'search', label: 'Search and evidence', browser: 'search',
    icon: 'M10.5 3a7.5 7.5 0 1 0 0 15 7.5 7.5 0 0 0 0-15M16 16l5 5' },
  { id: 'review', label: 'Review', browser: 'search',
    icon: 'M9 5h12M9 12h12M9 19h12M2 5l1 1 2-2M2 12l1 1 2-2M2 19l1 1 2-2' },
  { id: 'workbench', label: 'Open Workbench', group: 'Open', browser: 'projects',
    icon: 'M3 4h18v16H3zM3 9h18M14 9v11' },
  { id: 'help', label: 'Help', group: 'Open', browser: 'help',
    icon: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M9 9a3 3 0 1 1 4 3c-1 .5-1 1-1 2M12 17h.01' },
] as const satisfies readonly DestinationEntry[];
export type DestinationId = (typeof DESTINATIONS)[number]['id'];

/** The name of a page, for a menu, a title or a message that sends someone there. */
export function pageName(id: DestinationId): string {
  return DESTINATIONS.find(entry => entry.id === id)!.label;
}

type WorkbenchDestinationEntry = {
  readonly id: string;
  readonly label: string;
  /** An SVG path drawn on a 20 by 20 grid. */
  readonly icon: string;
};

/** The seven entries in the Workbench side menu. */
export const WORKBENCH_DESTINATIONS = [
  { id: 'search', label: workbenchPageTitles.search, icon: 'M14 14l4 4 M15 8a6 6 0 1 1-12 0 6 6 0 0 1 12 0' },
  { id: 'evidence', label: workbenchPageTitles.evidence, icon: 'M6 2h11v13H6z M3 6v12h10' },
  { id: 'context', label: workbenchPageTitles.context, icon: 'M4 2h9l3 4v12H4z M7 9h6m-6 4h6' },
  { id: 'activity', label: workbenchPageTitles.activity, icon: 'M1 10h4l3-7 4 14 3-9 3 2' },
  { id: 'records', label: workbenchPageTitles.records, icon: 'M4 2h12v16H4z M7 6h6m-6 4h6m-6 4h6' },
  { id: 'management', label: workbenchPageTitles.management, icon: 'M3 5h14M3 10h14M3 15h14M7 3v4m6 1v4m-6 1v4' },
  { id: 'help', label: workbenchPageTitles.help, icon: 'M10 1a9 9 0 1 1 0 18 9 9 0 0 1 0-18 M7 7q0-4 4-3 5 2 0 6l-1 2m0 2v1' },
] as const satisfies readonly WorkbenchDestinationEntry[];
export type WorkbenchDestinationId = (typeof WORKBENCH_DESTINATIONS)[number]['id'];
