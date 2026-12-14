// SPDX-License-Identifier: Apache-2.0
// Shared presentation only. Each host supplies its scoped operations and their results.
import { appearanceTitleBar, type AppearanceTitle } from '../appearance';
export const WORKBENCH_NAVIGATION = [
  ['Workspace', ['Workflow guide', 'Search', 'Evidence desk', 'Briefs', 'Conflicts']],
  ['Supervision', ['Run activity', 'Change reports', 'Assignments', 'Query records']],
  ['Manage', ['Indexes', 'Agents', 'Service', 'Jobs and logs']],
  ['Settings', ['Conversation', 'Local records', 'Workspaces', 'Local model', 'Policy settings']],
  ['Help', ['Workbench Help']],
] as const;
export type Destination = typeof WORKBENCH_NAVIGATION[number][1][number];
export type WorkbenchTab = 'Conversation' | 'Context' | 'Tool activity';
export type TreeEntry = { id: string; label: string; state?: string; title?: string; children?: readonly TreeEntry[];
  action?: boolean; shortLabel?: string; fullName?: boolean; detail?: string; notice?: string; checkStatus?(): void; expand?(): void; open?(): void };
type Child<N> = N | string | null;
type View<N> = (tag: string, attributes: Record<string, unknown> | null, ...children: Child<N>[]) => N;
type ShellOptions<N> = {
  project: string; destination?: Destination; title: string; subtitle?: string;
  tree: readonly TreeEntry[]; onNavigate?(destination: Destination): void; link?(destination: Destination): string | undefined;
  destinations?: readonly Destination[]; className?: string; hostTitleBar?: boolean; brandTitle?: AppearanceTitle; mainRef?(node: HTMLElement | null): void;
  switchProject: N; search?: N; content: N; conversation?: N; footer?: N; notice?: N; projectTools?: N;
};

// Icons use a common 20px stroke grid on both hosts. Navigation labels remain visible.
const iconPaths: Record<Destination, string> = {
  'Workflow guide': 'M2 4q4-2 8 1 4-3 8-1v12q-4-2-8 1-4-3-8-1z M10 5v12',
  Search: 'M14 14l4 4 M15 8a6 6 0 1 1-12 0 6 6 0 0 1 12 0',
  'Evidence desk': 'M6 2h11v13H6z M3 6v12h10', Briefs: 'M4 2h9l3 4v12H4z M7 9h6m-6 4h6',
  Conflicts: 'M10 2l8 15H2z M10 7v4m0 2v1', 'Run activity': 'M1 10h4l3-7 4 14 3-9 3 2',
  'Change reports': 'M4 2h12v16H4z M7 6h6m-6 4h6m-6 4h4', Assignments: 'M4 4h12v13H4z M7 9l2 2 4-5',
  'Query records': 'M6 5l-5 5 5 5m8-10l5 5-5 5', Indexes: 'M2 5l8-3 8 3-8 3z M2 10l8 3 8-3m-16 5l8 3 8-3',
  Agents: 'M6 7a4 4 0 1 0 8 0 4 4 0 0 0-8 0 M2 18q1-6 8-6t8 6',
  Service: 'M2 3h16v6H2z M2 12h16v6H2z M5 6h1m-1 9h1',
  'Jobs and logs': 'M3 3h14v14H3z M6 7h8m-8 4h8m-8 3h5',
  Conversation: 'M2 3h16v11H8l-5 4v-4H2z', 'Local records': 'M4 2h12v16H4z M7 6h6m-6 4h6m-6 4h6',
  Workspaces: 'M2 5h6l2 2h8v10H2z', 'Local model': 'M5 5h10v10H5z M7 2v3m6-3v3m-6 10v3m6-3v3M2 7h3m10 0h3M2 13h3m10 0h3',
  'Policy settings': 'M3 5h14M3 10h14M3 15h14M7 3v4m6 1v4m-6 1v4',
  'Workbench Help': 'M10 1a9 9 0 1 1 0 18 9 9 0 0 1 0-18 M7 7q0-4 4-3 5 2 0 6l-1 2m0 2v1',
};

/** A long path may go to the next line after a separator, so that a name in it stays whole. */
export function breakablePath<N>(h: View<N>, path: string): Child<N>[] {
  return path.split(/(?<=[\\/])/).flatMap((part, at) => at ? [h('wbr', null), part] : [part]);
}

export function workbenchComponents<N>(h: View<N>) {
  const label = (text: string) => h('span', { class: 'wk-eyebrow' }, text);
  const badge = (text: string, tone = '') => h('span', { class: 'wk-badge ' + tone }, text);
  const icon = (id: Destination) => h('svg', { width: 17, height: 17, viewBox: '0 0 20 20', fill: 'none',
    stroke: 'currentColor', 'stroke-width': 1.5, 'stroke-linejoin': 'round', 'aria-hidden': 'true' },
    h('path', { d: iconPaths[id], class: id === 'Local records' ? 'wk-nav-wide-icon' : undefined }),
    id === 'Local records' ? h('path', { class: 'wk-nav-compact-icon', d: 'M3 3h14v4H3z M4 7v10h12V7 M8 11h4' }) : null);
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
  function Shell(props: ShellOptions<N>): N {
    return h('div', { class: props.className ? 'wk-shell ' + props.className : 'wk-shell' },
      props.hostTitleBar ? null : appearanceTitleBar(h, props.brandTitle ?? 'AIRK Workbench'),
      h('aside', { class: 'wk-rail', 'aria-label': 'Workbench navigation' },
        h('nav', { 'aria-label': 'Project navigation' }, ...WORKBENCH_NAVIGATION.flatMap(([group, items]) => {
          const available = items.filter(item => !props.destinations || props.destinations.includes(item));
          if (!available.length) return [];
          return [h('section', { key: group }, label(group), ...available.map(item => {
            const href = props.link?.(item);
            const name = item === 'Workbench Help' ? 'Help' : item;
            return h(href ? 'a' : 'button', { key: item, href, type: href ? undefined : 'button', 'aria-label': name,
              'data-help-action': item === 'Workbench Help' ? 'help' : undefined,
              'aria-current': item === props.destination ? 'page' : undefined, onClick: (event: MouseEvent) => {
                if (!props.onNavigate || href && (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey)) return;
                event.preventDefault(); props.onNavigate(item);
              } }, icon(item), h('span', { class: 'wk-nav-label', 'aria-hidden': 'true' }, name));
          }))];
        })),
        h('section', { class: 'wk-project-tree', 'aria-label': 'Project, indexes, roots and files' },
          label('Active project'), h('strong', null, props.project), ...props.tree.map(treeNode),props.projectTools ? h('details',{class:'wk-project-actions'},h('summary',null,'Project actions'),props.projectTools) : null)),
      h('main', { class: 'wk-main', tabIndex: -1, ref: props.mainRef },
        h('header', { class: 'wk-header' },
          h('div', { class: 'wk-breadcrumb' }, 'Workspace', h('span', { 'aria-hidden': 'true' }, '/'), h('strong', null, props.project), props.destination ? h('span', { 'aria-hidden': 'true' }, '/') : null,
            props.destination ? h('span', { 'aria-current': 'page' }, props.destination === 'Workbench Help' ? 'Help' : props.destination) : null),
          props.search ? h('div', { class: 'wk-global-search' }, icon('Search'), props.search, h('kbd', null, 'Ctrl+K')) : null,
          h('h1', null, props.title), h('div', { class: 'wk-switch' }, props.switchProject),
          props.subtitle ? h('p', null, props.subtitle) : null), props.notice ?? null,
        h('div', { class: props.conversation ? 'wk-columns' : 'wk-single' },
          h('div', { class: 'wk-work' }, props.content), props.conversation ?? null), props.footer ?? null));
  }
  function Card(title: string, content: N, eyebrow?: string): N {
    return h('section', { class: 'wk-card wk-task' }, eyebrow ? label(eyebrow) : null, h('h2', null, title), content);
  }
  function Source(title: string, detail: N, actions?: N, status?: string, heading = 'Current source'): N {
    return h('section', { class: 'wk-card wk-source' }, h('div',{class:'wk-source-head'},label(heading),status ? badge(status) : null),
      h('h2', null, title), detail, actions ?? null);
  }
  function Agent(options: { picker: N; boundaries: N; active: WorkbenchTab; select(tab: WorkbenchTab): void;
    curate?: N; permission?: N; body: N; composer: N; status: N }): N {
    return h('section', { class: 'wk-card wk-agent', 'aria-label': 'Agent conversation' },
      h('div', { class: 'wk-agent-heading' }, h('h2', null, 'Agent conversation'), options.picker), options.boundaries,
      h('div', { class: 'wk-agent-tabs', 'aria-label': 'Agent views' },
        ...(['Conversation', 'Context', 'Tool activity'] as const).map(tab => h('button', { type: 'button',
          'aria-pressed': options.active === tab, onClick: () => options.select(tab) }, tab)), options.curate ?? null),
      options.permission ?? null,
      h('div', { class: 'wk-agent-body' }, options.body),
      h('div', { class: 'wk-composer' }, options.composer),
      h('footer', { class: 'wk-agent-status' }, options.status));
  }
  const Tree = (nodes: readonly TreeEntry[]): N => h('section', { class: 'wk-project-tree', 'aria-label': 'Project files' }, ...nodes.map(treeNode));
  return { Shell, Tree, Card, Source, Agent, badge };
}
