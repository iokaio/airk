// SPDX-License-Identifier: Apache-2.0
// The addresses of the browser pages. The service owns the list. An address
// names a page and a Help topic, never a query, a folder or a selection.
import { BROWSER_PAGES } from '../../contracts-gen/i3.routes';

export type PageName = (typeof BROWSER_PAGES)[number]['page'];
export type ManagePage = Exclude<PageName, 'workbench' | 'help'>;
/** `topic` is '' for Help home. */
export type Place = { page: PageName; topic: string } | { page: 'landing' } | { page: 'unknown' };

export const pathOf = (page: PageName): string => BROWSER_PAGES.find(item => item.page === page)!.path;
export const topicPath = (topic: string): string => topic === '' ? pathOf('help') : `${pathOf('help')}/${topic}`;

export function placeAt(path: string): Place {
  if (path === '/admin' || path === '/admin/') return { page: 'landing' };
  const page = BROWSER_PAGES.find(item => item.path === path);
  if (page) return { page: page.page, topic: '' };
  const topic = path.startsWith(pathOf('help') + '/') ? path.slice(pathOf('help').length + 1) : '';
  return /^[a-z0-9._-]{1,64}$/.test(topic) ? { page: 'help', topic } : { page: 'unknown' };
}

/** `airk open` without a page: Add folder until one folder is approved, then the Workbench, also while its first index is built. */
export const landingPage = (approvedFolders: number): PageName => approvedFolders === 0 ? 'folders' : 'workbench';

const OPENING = /^#open=([0-9a-f]{32})$/;
/** The one-use name of a CLI opening. The page removes it from the address before anything else. */
export const openingIn = (hash: string): string | null => OPENING.exec(hash)?.[1] ?? null;
/** Folders with Add folder ready. */
export const ADD_FOLDER = '#add';
