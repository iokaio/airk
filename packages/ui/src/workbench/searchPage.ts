// SPDX-License-Identifier: Apache-2.0
// The Workbench page: its title bar, the side menu, the page on view and the conversation beside it.
// Presentation only: each host supplies the content and decides what each entry opens.
import { appearanceTitleBar } from '../appearance';
import { WORKBENCH_DESTINATIONS, type WorkbenchDestinationId } from '../destinations';

type Child<N> = N | string | null;
type View<N> = (tag: string, attributes: Record<string, unknown> | null, ...children: Child<N>[]) => N;

export type PageOptions<N> = {
  /** The project menu, or the project's name where the host has no menu. */
  project: N;
  folders: string;
  current: WorkbenchDestinationId;
  title: string;
  counts?: Partial<Record<WorkbenchDestinationId, number>>;
  link(id: WorkbenchDestinationId): string;
  navigate(id: WorkbenchDestinationId): void;
  /** Browse files, with the tree while it is open. */
  files?: N | null;
  /** A line under the title bar, such as the choice to keep or discard a draft. */
  notice?: N | null;
  work: N;
  /** The conversation. It stays in the page while another page is on view, so a message in progress is kept. */
  conversation?: N | null;
  /** Whether the conversation stands beside the work. */
  beside: boolean;
  /** The button that opens the conversation again. Present only while the conversation is collapsed. */
  collapsed?: N | null;
  hostTitleBar?: boolean;
  mainRef?(node: HTMLElement | null): void;
};

const plainClick = (event: MouseEvent): boolean =>
  event.button === 0 && !event.ctrlKey && !event.metaKey && !event.shiftKey && !event.altKey;

export function searchPageComponents<N>(h: View<N>) {
  const entry = (id: WorkbenchDestinationId, options: PageOptions<N>): N => {
    const { label, icon } = WORKBENCH_DESTINATIONS.find(item => item.id === id)!;
    const count = options.counts?.[id] ?? 0;
    return h('a', { key: id, href: options.link(id), 'aria-current': id === options.current ? 'page' : undefined,
      'data-help-action': id === 'help' ? 'help' : undefined,
      onClick: (event: MouseEvent) => {
        if (!plainClick(event)) return;
        event.preventDefault();
        options.navigate(id);
      } },
      h('svg', { width: 17, height: 17, viewBox: '0 0 20 20', fill: 'none', stroke: 'currentColor',
        'stroke-width': 1.5, 'stroke-linejoin': 'round', 'aria-hidden': 'true' }, h('path', { d: icon })),
      h('span', { class: 'wk-nav-label' }, label),
      count ? h('span', { class: 'wk-count', 'aria-label': count === 1 ? '1 item' : count + ' items' }, String(count)) : null);
  };
  const group = (ids: readonly WorkbenchDestinationId[], options: PageOptions<N>) =>
    h('section', null, ...ids.map(id => entry(id, options)));

  function Page(options: PageOptions<N>): N {
    return h('div', { class: 'wk-shell wk-page' },
      options.hostTitleBar ? null : appearanceTitleBar(h, 'AIRK Workbench'),
      h('aside', { class: 'wk-rail', 'aria-label': 'Workbench menu' },
        h('div', { class: 'project-pick' }, h('span', { class: 'wk-eyebrow' }, 'Project'), options.project,
          h('small', null, options.folders)),
        h('nav', { 'aria-label': 'Workbench pages' },
          group(['search', 'evidence', 'context', 'activity', 'records'], options), group(['management', 'help'], options)),
        options.files ? h('div', { class: 'browse' }, options.files) : null),
      h('main', { class: 'wk-main', tabIndex: -1, ref: options.mainRef },
        h('header', { class: 'wk-header plain' }, h('h1', null, options.title), options.collapsed ?? null),
        options.notice ?? null,
        h('div', { class: options.beside && !options.collapsed ? 'wk-columns' : 'wk-single' },
          h('div', { class: 'wk-work' }, options.work), options.conversation ?? null)));
  }

  return { Page };
}
