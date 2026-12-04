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

export function projectTree(nodes: readonly ProjectTreeNode[], access: WriteAccess, actions: ProjectTreeActions): TreeEntry[] {
  function entry(node: ProjectTreeNode): TreeEntry {
    const child = (key: string, label: string, open?: () => void): TreeEntry => ({ id: node.id + '/' + key, label, open });
    const children: TreeEntry[] = (node.children ?? []).map(entry);
    if (node.loading) children.push(child('loading', 'Loading…'));
    if (node.problem) children.push(child('problem', node.problem), child('retry', 'Retry', () => actions.expand(node.id, !!node.more)));
    if (node.more && !node.loading) children.push(child('more', 'Truncated · load more', () => actions.expand(node.id, true)));
    if (node.kind === 'file') {
      children.push(child('open', 'Open cited file', () => actions.open(node.id)), child('context', 'Add to context', () => actions.context(node.id)));
    }
    children.push(child('search', 'Search within ' + node.kind, () => actions.search(node.id)));
    if (node.kind === 'index' || node.kind === 'root') {
      children.push(child('manage', 'Manage index', () => actions.manage(node.id, 'indexes')),
        child('jobs', 'Jobs and logs', () => actions.manage(node.id, 'jobs')));
    }
    if (node.kind==='index' && actions.readStatus) {
      children.unshift(child('readiness',node.readiness ?? 'Check index readiness',()=>actions.readStatus!(node.id)));
    }
    if (node.coverage) children.unshift(child('coverage',node.coverage));
    if (node.watchLabel) children.unshift(child('watch',node.watchLabel));
    if (node.status && node.path) children.unshift(child('status', node.status));
    const label = [node.label, node.watchLabel, node.partial && node.path ? node.status : undefined].filter(Boolean).join(' · ');
    return { id: node.id, label, title: [node.path ?? node.label,node.watchLabel,node.readiness,node.coverage].filter(Boolean).join(' · '),
      state: node.path ? rootWriteAccess(node.path, access) : node.status, children,
      expand: node.kind==='index' && actions.readStatus ? ()=>{
        if (!node.children && !node.loading && !node.problem) actions.expand(node.id,false);
        if (!node.readiness) actions.readStatus!(node.id);
      } : node.kind !== 'file' && !node.children && !node.loading && !node.problem ? () => actions.expand(node.id, false) : undefined };
  }
  return nodes.map(entry);
}
