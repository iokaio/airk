// SPDX-License-Identifier: Apache-2.0
// Browser bookmarks use only catalog and durable record identities.
export const MANAGE_VIEWS = [
  'overview', 'index-library', 'activity', 'agents', 'agent-settings',
  'storage', 'recovery', 'service', 'logs', 'usage', 'search', 'help',
] as const;
export type ManageView = typeof MANAGE_VIEWS[number];
export type BrowserRoute =
  | { space: string; area: 'manage'; view: ManageView }
  | { space: string; area: 'workbench'; view: 'search' }
  | { space: string; area: 'workbench'; view: 'compose' | 'records'; record?: string };

export const PICKER = '/admin/spaces/service/manage/index-library';
export const projectId = (value: unknown): value is string =>
  typeof value === 'string' && /^prj_[0-9a-f]{32}$/.test(value);
export const recordId = (value: unknown): value is string =>
  typeof value === 'string' && /^[0-9a-f]{32}$/.test(value) && value !== '0'.repeat(32);

export function parseBrowserPath(path: string): BrowserRoute | undefined {
  const match = /^\/admin\/spaces\/(service|prj_[0-9a-f]{32})\/(manage|workbench)\/([a-z-]+)(?:\/([0-9a-f]{32}))?$/.exec(path);
  if (!match) return undefined;
  const [, space, area, view, record] = match;
  if (area === 'manage' && !record && MANAGE_VIEWS.some(entry => entry === view)) {
    return { space, area, view: view as ManageView };
  }
  if (!projectId(space) || area !== 'workbench') return undefined;
  if (view === 'search' && !record) return { space, area, view };
  if ((view === 'compose' || view === 'records') && (record === undefined || recordId(record))) {
    return { space, area, view, ...(record ? { record } : {}) };
  }
  return undefined;
}

export function browserPath(route: BrowserRoute): string {
  const path = '/admin/spaces/' + route.space + '/' + route.area + '/' + route.view;
  return 'record' in route && route.record ? path + '/' + route.record : path;
}
