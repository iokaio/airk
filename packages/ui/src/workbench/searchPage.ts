// SPDX-License-Identifier: Apache-2.0
// The Workbench page: its title bar, the side menu, the page on view and the conversation beside it.
// Presentation only: each host supplies the content and decides what each entry opens.
import { appearanceTitleBar } from '../appearance';
import { WORKBENCH_DESTINATIONS, type WorkbenchDestinationId } from '../destinations';
import { breakablePath } from './shell';
import { SEARCH_KINDS, type SearchKind } from './search';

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
  headingRef?(node: HTMLHeadingElement | null): void;
};

export type SearchFormOptions = {
  query: string;
  kind: SearchKind;
  scope: string;
  scopes: readonly { id: string; label: string }[];
  busy: boolean;
  /** Placeholder text when the project has no searchable folder; switches the form off. */
  unavailable?: string;
  /** Locks Type and Scope while searching inside a chosen file or tree branch. */
  scopeLocked?: boolean;
  inputRef?(node: HTMLInputElement | null): void;
  type(value: string): void;
  search(): void;
  chooseKind(kind: SearchKind): void;
  chooseScope(scope: string): void;
};

export type ResultRow<N> = {
  key: string;
  tag: string;
  title: string;
  locator: string;
  excerpt?: string;
  score?: { label: string; title: string };
  added: boolean;
  opening?: boolean;
  adding?: boolean;
  opened?: N;
  problem?: N;
  titleRef?(node: HTMLButtonElement | null): void;
  addRef?(node: HTMLButtonElement | null): void;
  open(): void;
  close?(): void;
  toggle(): void;
};

export type ResultsOptions<N> = {
  status: string;
  order?: N | null;
  notices?: readonly N[];
  details?: N | null;
  rows: readonly ResultRow<N>[];
  empty?: N | null;
  more?: N | null;
};

export type ReviewExcerpt = {
  key: string;
  source: string;
  path?: string;
  lines?: string;
  warning?: string;
  /** The exact text that goes to the agent. Left out when the prepared evidence could not be split by item. */
  text?: string;
};

export type ReviewOmission = {
  key: string;
  source?: string;
  path?: string;
  lines?: string;
  reason: string;
  restore?(): void;
};

export type ReviewHistoryItem = {
  role: string;
  text: string;
};

export type ReviewOptions<N> = {
  stale?: boolean;
  message: string;
  history?: readonly ReviewHistoryItem[];
  scoringLines?: readonly string[];
  bytes: number;
  budget: number;
  excerpts: readonly ReviewExcerpt[];
  /** The whole prepared evidence, when it could not be split by item. */
  prepared?: string;
  omissions: readonly ReviewOmission[];
  details?: N | null;
  editSelection(): void;
  back(): void;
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
        h('header', { class: 'wk-header plain' },
          h('h1', { tabIndex: options.headingRef ? -1 : undefined, ref: options.headingRef }, options.title),
          options.collapsed ?? null),
        options.notice ?? null,
        h('div', { class: options.beside && !options.collapsed ? 'wk-columns' : 'wk-single' },
          h('div', { class: 'wk-work' }, options.work), options.conversation ?? null)));
  }

  function SearchForm(options: SearchFormOptions): N {
    const off = options.unavailable !== undefined;
    const locked = off || options.scopeLocked === true;
    const kind = SEARCH_KINDS.find(item => item.id === options.kind)!;
    const menu = (label: string, help: string, value: string, rows: readonly { id: string; label: string }[], choose: (id: string) => void) =>
      h('label', null, label + ' ', h('select', { 'aria-label': label, 'data-help-action': help, value, disabled: locked,
        onChange: (event: Event) => choose((event.currentTarget as HTMLSelectElement).value) },
        ...rows.map(row => h('option', { key: row.id, value: row.id, selected: row.id === value }, row.label))));
    return h('form', { class: 'wk-card query', role: 'search', onSubmit: (event: Event) => {
      event.preventDefault();
      if (!off && !options.busy) options.search();
    } },
      h('input', { type: 'search', 'aria-label': 'Search this project', value: options.query, disabled: off, ref: options.inputRef,
        placeholder: options.unavailable ?? 'Search this project',
        onInput: (event: Event) => options.type((event.currentTarget as HTMLInputElement).value) }),
      h('button', { type: 'submit', class: 'wk-primary', 'data-help-action': 'search', disabled: off || options.busy }, options.busy ? 'Searching…' : 'Search'),
      h('kbd', null, 'Ctrl+K'),
      h('div', null, menu('Type', 'search-type', options.kind, SEARCH_KINDS, id => options.chooseKind(id as SearchKind)),
        menu('Scope', 'search-scope', options.scope, options.scopes, options.chooseScope), h('span', null, kind.description)));
  }

  function Result(row: ResultRow<N>): N {
    const open = row.opened !== undefined;
    return h('li', { key: row.key, class: ['wb-citation wk-result', row.added && 'wk-in-context', (open || row.problem) && 'open'].filter(Boolean).join(' '),
      onKeyDown: open && row.close ? (event: KeyboardEvent) => { if (event.key === 'Escape') { event.stopPropagation(); row.close!(); } } : undefined },
      h('span', { class: 'wk-file-kind' }, row.tag),
      h('button', { type: 'button', class: 'wk-result-title', 'data-help-action': 'open-citation', 'aria-expanded': String(open), 'aria-busy': row.opening ? 'true' : undefined,
        disabled: row.opening, ref: row.titleRef, onClick: row.open }, row.title),
      h('code', { class: 'wb-locator' }, ...breakablePath(h, row.locator)),
      row.score ? h('span', { class: 'wk-score', title: row.score.title }, row.score.label) : null,
      h('button', { type: 'button', class: 'wk-result-add', 'data-help-action': 'add-to-context', 'aria-pressed': row.added ? 'true' : undefined,
        'aria-busy': row.adding ? 'true' : undefined, disabled: row.adding, ref: row.addRef, onClick: row.toggle },
        row.adding ? 'Adding…' : row.added ? '✓ In context · Remove' : '+ Add to context'),
      row.excerpt && !open ? h('span', { class: 'wk-result-excerpt' }, row.excerpt) : null,
      row.opening && !open ? h('p', { class: 'passage', role: 'status' }, 'Opening…') : null,
      row.problem ? h('div', { class: 'passage' }, row.problem) : null,
      open ? h('div', { class: 'passage' }, row.opened!) : null);
  }

  /** One card: how many matches and how much was searched, then what was left out, then the list. */
  function Results(options: ResultsOptions<N>): N {
    return h('section', { class: 'wk-card wk-task' },
      h('div', { class: 'results-head' }, h('h2', null, 'Results'),
        options.status || options.order ? h('p', { role: 'status' }, options.status, options.order ?? null) : null),
      ...(options.notices ?? []), options.details ?? null,
      options.rows.length ? h('ul', { class: 'wb-citations', 'aria-label': 'Search results' }, ...options.rows.map(Result)) : options.empty ?? null,
      options.more ? h('div', { class: 'more' }, options.more) : null);
  }

  const PathText = (path: string): N => h('span', null, ...breakablePath(h, path));

  const Notice = (text: Child<N>, action?: N | null): N => h('div', { class: 'coverage' }, h('span', null, text), action ?? null);

  function Review(options: ReviewOptions<N>): N {
    const count = options.excerpts.length;
    const summary = count === 0
      ? 'No evidence goes with this message.'
      : `${count} ${count === 1 ? 'excerpt' : 'excerpts'} · ${options.bytes.toLocaleString('en-US')} of ${options.budget.toLocaleString('en-US')} bytes`;
    return h('section', { class: 'wk-card review', 'aria-label': 'Outgoing message' },
      options.stale ? Notice('The draft changed after this preview.') : null,
      h('h2', null, 'Message'),
      h('p', { class: 'said' }, options.message),
      ...(options.history?.length ? [
        h('h2', null, 'Earlier messages'),
        ...options.history.map((item, at) => h('p', { key: 'h-' + at, class: 'said' }, h('strong', null, item.role + ': '), item.text)),
      ] : []),
      h('h2', null, 'Included evidence'),
      ...(options.scoringLines ?? []).map((line, at) => h('p', { key: 's-' + at }, line)),
      h('p', null, summary),
      ...options.excerpts.flatMap(item => [
        h('p', { key: item.key + '-loc' },
          item.source,
          item.path ? ' · ' : null,
          item.path ? h('code', null, item.path) : null,
          item.lines ? ' · ' + item.lines : null,
          item.warning ? ' ' : null,
          item.warning ? h('span', { class: 'wk-badge wk-pending' }, item.warning) : null),
        item.text === undefined ? null : h('pre', { key: item.key + '-text' }, item.text),
      ]),
      options.prepared ? h('pre', null, options.prepared) : null,
      h('h2', null, 'Left out of this message'),
      ...(options.omissions.length
        ? options.omissions.map(item => h('p', { key: item.key },
            item.source ?? null,
            item.source && item.path ? ' · ' : null,
            item.path ? h('code', null, item.path) : null,
            item.lines ? ' · ' + item.lines : null,
            item.source || item.path ? ' ' : null,
            h('span', { class: 'removed' }, item.reason),
            item.restore ? ' ' : null,
            item.restore ? h('button', { type: 'button', class: 'wk-link', 'data-help-action': 'restore-item', onClick: item.restore }, 'Restore') : null))
        : [h('p', null, 'Nothing was left out.')]),
      options.details ?? null,
      h('div', { class: 'row-actions' },
        h('button', { type: 'button', 'data-help-action': 'edit-selection', onClick: options.editSelection }, 'Edit selection'),
        h('button', { type: 'button', 'data-help-action': 'back-to-search', onClick: options.back }, 'Back to search')));
  }

  return { Page, SearchForm, Results, PathText, Notice, Review };
}
