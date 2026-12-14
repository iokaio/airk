// SPDX-License-Identifier: Apache-2.0
import type { TreeEntry } from './shell';
import { rootWriteAccess, type WriteAccess } from './search';

import type { ProjectTreeNode } from './projectTreeTypes';
export type { ProjectTreeNode } from './projectTreeTypes';

export interface ProjectTreeActions {
  expand(id: string, more: boolean): void;
  search(id: string): void;
  readStatus?(id: string): void;
  open(id: string): void;
  context(id: string): void;
  manage(id: string, screen: 'indexes' | 'jobs'): void;
}

/** What is true of every ordinary folder of a project. The browser tree names only what differs from it. */
const ORDINARY = new Set(['indexed', 'in scope', 'intended folder', 'contains intended folder']);

function railBadge(access: string | undefined, search: ProjectTreeNode['search']): string | undefined {
  if (!search) return access;
  if (search.reasons.includes('unpublished')) return 'not published';
  if (search.reasons.includes('could not verify') || search.state === 'unavailable') return 'unavailable';
  if (search.state === 'unqueried') return 'not searched';
  if (search.state !== 'complete' && search.state !== 'partial') return 'unavailable';
  return access === 'in scope' || !access ? 'indexed' : access;
}

export function projectTree(nodes: readonly ProjectTreeNode[], access: WriteAccess, actions: ProjectTreeActions, options?: { directFiles?: boolean }): TreeEntry[] {
  function entry(node: ProjectTreeNode, label = node.label): TreeEntry {
    if (options?.directFiles && node.kind === 'file') {
      return { id: node.id, label, title: node.path ?? label, open: () => actions.open(node.id) };
    }
    const child = (key: string, label: string, open?: () => void, shortLabel?: string): TreeEntry => ({ id: node.id + '/' + key, label, shortLabel, open, action: !!open });
    const singleRoot = node.kind === 'index' && node.children?.length === 1 && !node.more && !node.partial;
    const children: TreeEntry[] = (node.children ?? []).map(item =>
      entry(item, singleRoot && item.kind === 'root' ? node.label : item.label));
    if (node.loading) children.push(child('loading', 'Loading…'));
    if (node.problem) children.push(child('problem', node.problem), child('retry', 'Retry', () => actions.expand(node.id, !!node.more)));
    if (node.more && !node.loading) children.push(child('more', 'Load more files', () => actions.expand(node.id, true)));
    if (node.kind === 'file') {
      children.push(child('open', 'Open cited file', () => actions.open(node.id)), child('context', 'Add to context', () => actions.context(node.id)));
    }
    children.push(child('search', 'Search within ' + node.kind, () => actions.search(node.id), 'Search'));
    if (node.kind === 'index' || node.kind === 'root') {
      children.push(child('manage', 'Manage index', () => actions.manage(node.id, 'indexes'), 'Manage'),
        child('jobs', 'Jobs and logs', () => actions.manage(node.id, 'jobs'), 'Jobs'));
    }
    const checkStatus = node.kind === 'index' && actions.readStatus ? () => actions.readStatus!(node.id) : undefined;
    const status = node.path ? node.status : undefined;
    const readiness = node.readiness === 'Readiness unavailable' ? 'Index status unknown'
      : node.readiness?.replace(/^Discovery readiness · /, 'Index status: ') ?? (checkStatus ? 'Check status' : undefined);
    const coverage = node.search?.state === 'complete' || node.coverage === 'Search coverage · complete' ? 'Searched'
      : node.search?.state === 'partial' ? 'Partly searched'
      : node.search ? 'Search unavailable' : node.coverage;
    const watch = node.watchLabel === 'Watch unavailable' ? 'Update monitoring status unknown'
      : node.watchLabel === 'Watch paused' ? 'Update monitoring paused'
      : node.watchLabel === 'Watching' ? 'Monitoring updates'
      : node.watchLabel === 'Not watching' ? 'Update monitoring off'
      : node.watchLabel === 'Reading watch status…' ? 'Checking update monitoring…' : node.watchLabel;
    const shown = (label: string | undefined) => options?.directFiles && label && ORDINARY.has(label) ? undefined : label;
    const accessLabel = node.path ? rootWriteAccess(node.path, access) : node.status;
    const badge = railBadge(accessLabel, node.search);
    const state = shown(badge);
    const separateAccess = badge !== accessLabel ? shown(accessLabel) : undefined;
    const detail = [status, separateAccess, watch, coverage, readiness].filter(Boolean).join('\u2009·\u2009');
    const title = [node.path ?? label, state, status, separateAccess, watch, coverage, readiness].filter(Boolean).join(' · ');
    return { id: node.id, label, title, detail, checkStatus, fullName: node.kind === 'root' || node.kind === 'index', notice: node.partial && node.path ? node.status : undefined,
      state, children,
      expand: node.kind==='index' && actions.readStatus ? ()=>{
        if (!node.children && !node.loading && !node.problem) actions.expand(node.id,false);
        if (!node.readiness) actions.readStatus!(node.id);
      } : node.kind !== 'file' && !node.children && !node.loading && !node.problem ? () => actions.expand(node.id, false) : undefined };
  }
  return nodes.map(node => entry(node));
}
