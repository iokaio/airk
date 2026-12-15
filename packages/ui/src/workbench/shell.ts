// SPDX-License-Identifier: Apache-2.0
// Shared presentation only. Each host supplies its scoped operations and their results.
export const WORKBENCH_NAVIGATION = [
  ['Workspace', ['Workflow guide', 'Search', 'Evidence desk', 'Briefs', 'Conflicts']],
  ['Supervision', ['Run activity', 'Change reports', 'Assignments', 'Query records']],
  ['Manage', ['Indexes', 'Agents', 'Service', 'Jobs and logs']],
  ['Settings', ['Conversation', 'Local records', 'Workspaces', 'Local model', 'Policy settings']],
  ['Help', ['Workbench Help']],
] as const;
export type Destination = typeof WORKBENCH_NAVIGATION[number][1][number];
export type TreeEntry = { id: string; label: string; state?: string; title?: string; children?: readonly TreeEntry[];
  action?: boolean; shortLabel?: string; fullName?: boolean; detail?: string; notice?: string; checkStatus?(): void; expand?(): void; open?(): void };
type Child<N> = N | string | null;
type View<N> = (tag: string, attributes: Record<string, unknown> | null, ...children: Child<N>[]) => N;
/** A long path may go to the next line after a separator, so that a name in it stays whole. */
export function breakablePath<N>(h: View<N>, path: string): Child<N>[] {
  return path.split(/(?<=[\\/])/).flatMap((part, at) => at ? [h('wbr', null), part] : [part]);
}

export function workbenchComponents<N>(h: View<N>) {
  const label = (text: string) => h('span', { class: 'wk-eyebrow' }, text);
  const badge = (text: string, tone = '') => h('span', { class: 'wk-badge ' + tone }, text);
  function treeNode(node: TreeEntry): N {
    const name = h('span', { title: node.title ?? node.label }, ...breakablePath(h, node.shortLabel ?? node.label));
    const state = node.state ? badge(node.state==='intended folder'?'intended':node.state, node.state==='writable'||node.state==='intended folder'?'wk-write':'') : null;
    const path = node.state === 'writable' || node.state === 'intended folder' ? 'M3 12l1-4 7-7 3 3-7 7z'
      : node.state === 'read-only' ? 'M3 7h10v7H3zM5 7V4a3 3 0 016 0v3' : 'M3 2h6l4 4v8H3zM9 2v4h4';
    const rootIcon = h('svg', {width:14, height:14, viewBox:'0 0 16 16', fill:'none', stroke:'currentColor', 'stroke-width':1.5},
      h('path', {d:path}));
    const notice = node.notice ? h('small', {class:'wk-tree-notice'}, node.notice) : null;
    const detail = !node.detail ? null : node.checkStatus
      ? h('button', {type:'button', class:'wk-tree-status', onClick:node.checkStatus, title:node.title, 'aria-label':'Check index status for '+node.label}, node.detail)
      : h('small', {class:'wk-tree-status', title:node.title}, node.detail);
    if (node.children || node.expand) return h('details', { class: node.fullName ? 'wk-tree-node wk-named-root' : 'wk-tree-node', key: node.id,
      onToggle: (event: Event) => { if ((event.currentTarget as HTMLDetailsElement).open) node.expand?.(); } },
      h('summary', null, h('span',{class:'wk-root-icon','aria-hidden':'true'},rootIcon),name,state,notice), detail, ...(node.children ?? []).map(treeNode));
    return node.open ? h('button', { type: 'button', class: node.action ? 'wk-tree-file wk-tree-action' : 'wk-tree-file', key: node.id, 'data-tree-id': node.id, onClick: node.open, 'aria-label': node.shortLabel ? node.label : undefined }, name, state)
      : h('div', { class: 'wk-tree-leaf', key: node.id }, name, state);
  }
  function Card(title: string, content: N, eyebrow?: string): N {
    return h('section', { class: 'wk-card wk-task' }, eyebrow ? label(eyebrow) : null, h('h2', null, title), content);
  }
  function Source(title: string, detail: N, actions?: N, status?: string, heading = 'Current source'): N {
    return h('section', { class: 'wk-card wk-source' }, h('div',{class:'wk-source-head'},label(heading),status ? badge(status) : null),
      h('h2', null, title), detail, actions ?? null);
  }
  const Tree = (nodes: readonly TreeEntry[]): N => h('section', { class: 'wk-project-tree', 'aria-label': 'Project files' }, ...nodes.map(treeNode));
  return { Tree, Card, Source };
}
