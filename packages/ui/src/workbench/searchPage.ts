// SPDX-License-Identifier: Apache-2.0
// The Workbench page: its title bar, the side menu, the page on view and the conversation beside it.
// Presentation only: each host supplies the content and decides what each entry opens.
import { appearanceTitleBar } from '../appearance';
import { WORKBENCH_DESTINATIONS, type WorkbenchDestinationId } from '../destinations';
import { breakablePath } from './shell';
import type { ContextItem } from './composeDraft';
import { snapshotNotice } from './disposition';
import { frozenAttachmentRows } from './roleReview';
import { searchDetailsLabel, searchNoteGroups, SEARCH_KINDS, type SearchCoverage, type SearchFailureView, type SearchKind } from './search';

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

export type ProblemAction = { label: string; run(event: Event): void; link?: boolean; primary?: boolean };

export type SearchDetailsOptions<N> = {
  coverage: readonly SearchCoverage[];
  /** The index of each result on view. */
  found: readonly string[];
  indexes: number;
  searched: number;
  indexing: number;
  notes: readonly string[];
  /** What the local model did with the order, when it scored the results. */
  scoring?: string;
  /** Why the results were not scored. It also stands on the closed line. */
  unscored?: string;
  extra?: readonly (N | null)[];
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

/** The lines of a passage as a person reads them. */
export const passageLines = (lines: ContextItem['evidence']['lines'] | undefined): string | undefined =>
  lines ? (lines.first === lines.last ? 'line ' + lines.first : 'lines ' + lines.first + '–' + lines.last) : undefined;

/** The receipt of a prepared message as the rows of its review: what goes out, in its exact text, and what stays. */
export function reviewRows(prepared: {
  attachment: string;
  included: readonly string[];
  omissions: readonly { item_id: string; reason: string; secret_rule?: string | null }[];
  warnings?: readonly { item_id: string; status: Parameters<typeof snapshotNotice>[0] }[] | null;
  /** The items as they were when the message was prepared, and as they are now. */
  items: readonly ContextItem[];
  live: readonly ContextItem[];
  source(item: ContextItem): string;
  restore(item: ContextItem): void;
}): { excerpts: ReviewExcerpt[]; omissions: ReviewOmission[]; attached?: ReturnType<typeof frozenAttachmentRows> } {
  const byId = new Map(prepared.items.map(item => [item.evidence.id, item]));
  const rows = frozenAttachmentRows(prepared.attachment), attached = rows?.length === prepared.included.length ? rows : undefined;
  const place = (item: ContextItem | undefined): { source?: string; path?: string; lines?: string } => {
    if (!item) return {};
    const { origin } = item.evidence;
    return 'screen_context' in origin ? { source: item.title, path: 'From this screen' }
      : { source: prepared.source(item), path: origin.source_relative_path, lines: passageLines(item.evidence.lines) };
  };
  return { attached,
    excerpts: prepared.included.map((id, position) => {
      const { source = 'Context item', ...where } = place(byId.get(id));
      return { key: id, source, ...where, text: attached?.[position].text,
        warning: snapshotNotice(prepared.warnings?.find(row => row.item_id === id)?.status) };
    }),
    // Only active items go to the service, so the items that the person removed are added here.
    omissions: [...prepared.omissions, ...prepared.items.filter(item => item.evidence.removed && !prepared.omissions.some(row => row.item_id === item.evidence.id))
      .map(item => ({ item_id: item.evidence.id, reason: 'user_removed', secret_rule: null }))].map((omission, at) => {
      const item = byId.get(omission.item_id), now = prepared.live.find(row => row.evidence.id === omission.item_id) ?? item;
      const removed = omission.reason === 'user_removed';
      return { key: omission.item_id + '-' + at, ...place(item),
        ...(item || omission.reason === 'secret_redaction' ? {} : { source: 'Context item' }),
        reason: removed ? 'You removed it' : omission.reason === 'budget' ? 'Outside the attachment budget'
          : 'Sensitive content · ' + (omission.secret_rule ?? 'redacted').replaceAll('_', ' '),
        restore: removed && now?.evidence.removed ? () => prepared.restore(now) : undefined };
    }) };
}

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
      h('kbd', null, /Mac|iPhone|iPad/.test(navigator.platform) ? '⌘K' : 'Ctrl+K'),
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

  const buttons = (actions: readonly ProblemAction[], extra: N | null = null): N => h('div', { class: 'row-actions' },
    ...actions.map(item => h('button', { key: item.label, type: 'button', class: item.link ? 'wk-link' : item.primary ? 'wk-primary' : undefined, onClick: item.run }, item.label)), extra);

  /** Something that was asked for and did not happen, with the ways on. */
  const Problem = (title: string, message: string, actions: readonly ProblemAction[]): N => h('div', { class: 'alert', role: 'alert' },
    h('p', null, h('strong', null, title), ' ', message), actions.length ? buttons(actions) : null);

  /** An indexed passage, open under its own result. */
  function Passage(options: { text: string; notes?: readonly string[]; actions: readonly (N | null)[]; details?: N | null;
      close(): void; headingRef?(node: HTMLElement | null): void }): N[] {
    return [h('div', { class: 'passage-head' }, h('h3', { tabIndex: -1, ref: options.headingRef }, 'Indexed passage'),
      h('button', { type: 'button', class: 'wk-link', onClick: options.close }, 'Close')),
    ...(options.notes ?? []).map((note, at) => h('p', { key: 'n-' + at, class: 'muted' }, note)),
    h('pre', null, options.text),
    h('div', { class: 'row-actions' }, ...options.actions, h('span', { class: 'muted' }, 'Read from the indexed version.')),
    ...(options.details ? [options.details] : [])];
  }

  /** A search that failed is never shown as a search without results. */
  function Failure(options: { failure: SearchFailureView; retry(): void; command?: { advice: string; copy(event: Event): void; copied: string }; raw?: N | null }): N {
    const { failure, command } = options;
    return Results({ status: '', rows: [], empty: h('div', null,
      h('div', { class: 'alert', role: 'alert' }, h('p', null, h('strong', null, failure.title), ' ', failure.message),
        command && failure.command ? h('p', null, command.advice) : null,
        command && failure.command ? h('code', { class: 'command' }, failure.command) : null,
        buttons([{ label: 'Try again', primary: true, run: options.retry },
          ...(command && failure.command ? [{ label: 'Copy command', run: command.copy }] : [])],
        command?.copied ? h('span', { class: 'muted', role: 'status' }, command.copied) : null)),
      failure.code || options.raw ? h('details', null, h('summary', null, 'Details'),
        failure.code ? h('p', null, 'Code: ', h('code', null, failure.code)) : null, options.raw ?? null) : null) });
  }

  /** `rest` says that a part of the project was not read, so the page claims nothing about that part. */
  const NoMatches = (project: string, query: string, kind: SearchKind, rest?: 'more' | 'cut'): N => h('div', { class: 'empty' },
    h('p', null, rest ? `AIRK has read a part of ${project} and nothing there matches “${query}”.` + (rest === 'more' ? ' Load more results reads on.' : '')
      : `Nothing in ${project} matches “${query}”.`),
    h('p', { class: 'muted' }, kind === 'passages' ? 'Try fewer words, or change Type to Code to look for an exact name.'
      : 'Try fewer words, or change Type to Passages to search by words or meaning.'));

  const BeforeSearch = (): N => h('section', { class: 'wk-card empty' },
    h('p', { class: 'muted' }, 'Search for a name, a setting or a question. Results show the file and lines they come from.'));

  /** What was searched in each index, the notes about source outlines and the raw replies. Closed until it is asked for. */
  function SearchDetails(options: SearchDetailsOptions<N>): N {
    const counts = new Map<string, number>(), notes = searchNoteGroups(options.notes);
    for (const index of options.found) counts.set(index, (counts.get(index) ?? 0) + 1);
    return h('details', null, h('summary', null, searchDetailsLabel(options)),
      h('ul', { class: 'detail-list' }, ...options.coverage.map(row => {
        const count = counts.get(row.indexId) ?? 0;
        return h('li', { key: row.kind + row.indexId },
          (row.summary ?? (row.name + ' · ' + (row.state === 'complete' ? 'searched' : row.state))) + ' · ' + count + (count === 1 ? ' match' : ' matches'));
      }), ...notes.groups.map(group => h('li', { key: group.title }, group.title + ': ',
        ...group.files.flatMap((file, at) => [at ? ', ' : '', h('code', { key: file }, file)]))),
      ...notes.other.map(note => h('li', { key: note }, note)),
      options.scoring ? h('li', { key: 'scoring' }, options.scoring) : null), ...(options.extra ?? []));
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

  return { Page, SearchForm, Results, Problem, Passage, Failure, NoMatches, BeforeSearch, SearchDetails, PathText, Notice, Review };
}
