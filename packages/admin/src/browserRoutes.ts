// SPDX-License-Identifier: Apache-2.0
// Browser bookmarks use only catalog and durable record identities.
import { projectId } from './operations';
import { recordId } from '../../ui/src/workbench/disposition';

export const MANAGE_VIEWS = [
  'overview', 'projects', 'index-library', 'activity', 'agents', 'agent-settings',
  'storage', 'recovery', 'service', 'logs', 'usage', 'search', 'help', 'records', 'scoring',
] as const;
export type ManageView = typeof MANAGE_VIEWS[number];
export type BrowserRoute =
  | { space: string; area: 'manage'; view: ManageView }
  | { space: string; area: 'workbench'; view: 'search' | 'evidence' | 'context' | 'activity' }
  | { space: string; area: 'workbench'; view: 'records'; record?: string };

export const LOCAL_SCORING_ANCHOR = '#local-scoring';
export const WORKBENCH_REVIEW_ANCHOR = '#review/changes';
export const WORKSPACE_SWITCHING_ANCHOR = '#agents?view=workspaces';

export function isWorkspaceSwitchingBookmark(hash: string): boolean {
  return hash === WORKSPACE_SWITCHING_ANCHOR || hash.startsWith(WORKSPACE_SWITCHING_ANCHOR + '&');
}
/** Where the user chooses a project. */
export const PROJECTS = '/admin/spaces/service/manage/projects';
export const INDEX_LIBRARY = '/admin/spaces/service/manage/index-library';
export const RECORD_SETTINGS = '/admin/spaces/service/manage/records';
export { projectId };
export { recordId };

/** Page context belongs in the fragment so native admission receives the canonical path. */
export function managementBookmark(path: string, values: URLSearchParams | Record<string, string>): string {
  const [base, hash = base.split('/').at(-1) ?? ''] = path.split('#', 2);
  const [view, existing] = hash.split('?', 2);
  const params = new URLSearchParams(existing);
  new URLSearchParams(values).forEach((value, key) => params.set(key, value));
  return params.size ? base + '#' + view + '?' + params : path;
}

/** Public link to a Help topic on the browser host. */
export function managementHelpLink(guide: string, { installed = false } = {}): string {
  const path = browserPath({ space: 'service', area: 'manage', view: 'help' });
  const params = new URLSearchParams({ guide });
  if (installed) params.set('library', 'installed');
  return managementBookmark(path, params);
}

export function managementBookmarkParams(view: ManageView, hash: string): URLSearchParams {
  const prefix = '#' + view + '?';
  return new URLSearchParams(hash.startsWith(prefix) ? hash.slice(prefix.length) : '');
}

export function parseBrowserPath(path: string): BrowserRoute | undefined {
  const match = /^\/admin\/spaces\/(service|prj_[0-9a-f]{32})\/(manage|workbench)\/([a-z-]+)(?:\/([0-9a-f]{32}))?$/.exec(path);
  if (!match) return undefined;
  const [, space, area, view, record] = match;
  if (area === 'manage' && !record && MANAGE_VIEWS.some(entry => entry === view)) {
    if (space !== 'service' && (view === 'projects' || view === 'records' || view === 'scoring')) return undefined;
    return { space, area, view: view as ManageView };
  }
  if (!projectId(space) || area !== 'workbench') return undefined;
  if ((view === 'search' || view === 'evidence' || view === 'context' || view === 'activity') && !record) return { space, area, view };
  // Older conversation bookmarks open the current project Search page.
  if (view === 'compose' && (record === undefined || recordId(record))) return { space, area, view: 'search' };
  if (view === 'records' && (record === undefined || recordId(record))) {
    return { space, area, view, ...(record ? { record } : {}) };
  }
  return undefined;
}

export function browserPath(route: BrowserRoute): string {
  const path = '/admin/spaces/' + route.space + '/' + route.area + '/' + route.view;
  return 'record' in route && route.record ? path + '/' + route.record : path;
}
