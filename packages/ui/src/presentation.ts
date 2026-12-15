// SPDX-License-Identifier: Apache-2.0
import type { OutcomeAction, OutcomeView } from './resultPresenter';

type View<N> = (tag: string, attributes: Record<string, unknown> | null, ...children: (N | string | null)[]) => N;

export type TechnicalDetailsOptions<N = never> = {
  /** Complete public data from the operation owner. Never pass credentials or private transport state. */
  value: unknown;
  filename: string;
  description?: string;
  /** Names the data when the page already has its own Details. */
  label?: string;
  allowDownload?: boolean;
  extraActions?: N;
  copy?(text: string): Promise<void>;
  export?(filename: string, text: string): void;
};

export type CompactTableOptions<Row, N> = {
  label: string;
  rows: readonly Row[];
  key(row: Row): string;
  columns: readonly { label: string; cell(row: Row): N | string | null }[];
};
export type CompactListOptions<N> = { label: string; items: readonly { key: string; content: N | string }[] };
export type ToolbarOptions<N> = { label: string; items: readonly (N | string)[] };
export type EmptyStateOptions = { title: string; description?: string; action?: OutcomeAction };

function exportJson(filename: string, text: string): void {
  const url = URL.createObjectURL(new Blob([text], { type: 'application/json' }));
  const link = document.createElement('a');
  link.href = url;
  link.download = filename;
  link.rel = 'noopener noreferrer';
  link.click();
  window.setTimeout(() => URL.revokeObjectURL(url), 0);
}

/** Preserve exact copy/export bytes while making direction changes visible in the viewer. */
function displayJson(text: string): string {
  return text.replace(/[\u007f-\u009f\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069\ufeff]/g, character =>
    '<U+' + character.charCodeAt(0).toString(16).toUpperCase().padStart(4, '0') + '>');
}

export function presentationComponents<N>(h: View<N>) {
  function actionNode(action: OutcomeAction | undefined): N | null {
    if (!action) return null;
    return 'href' in action
      ? h('a', { href: action.href }, action.label)
      : h('button', { type: 'button', onClick: action.run }, action.label);
  }

  function TechnicalDetails(options: TechnicalDetailsOptions<N>): N {
    const content = (JSON.stringify(options.value, null, 2) ?? 'null') + '\n';
    async function copy(event: Event) {
      const button = event.currentTarget as HTMLButtonElement;
      const details = button.closest('details');
      const status = details?.querySelector('.airk-technical-status');
      if (button.disabled) return;
      button.disabled = true;
      try {
        if (options.copy) await options.copy(content);
        else await navigator.clipboard.writeText(content);
        if (status?.isConnected) status.textContent = 'Details copied.';
      } catch {
        if (!status?.isConnected) return;
        const preview = details?.querySelector('pre');
        const selection = button.ownerDocument.getSelection();
        if (details?.open && preview?.textContent === content && selection) {
          selection.selectAllChildren(preview);
          status.textContent = 'Could not copy the details. Use your copy shortcut on the selected text.';
        } else status.textContent = options.allowDownload === false
          ? 'Could not copy the details. Check clipboard access and try again.'
          : 'Could not copy the details. Choose Download JSON to save the exact reply.';
      } finally {
        if (button.isConnected) button.disabled = false;
      }
    }
    return h('details', { class: 'airk-technical-details', key: options.filename },
      h('summary', null, options.label ?? 'Details'),
      options.description ? h('p', null, options.description) : null,
      h('div', { class: 'airk-technical-actions' },
        h('button', { type: 'button', onClick: copy }, 'Copy JSON'),
        options.allowDownload === false ? null : h('button', { type: 'button', onClick: () => {
          (options.export ?? exportJson)(options.filename, content);
        } }, 'Download JSON'), options.extraActions ?? null),
      h('p', { class: 'airk-technical-status', role: 'status', key: content }),
      h('pre', null, displayJson(content)));
  }

  function LoadingState(options: { message: string }): N {
    return h('p', { class: 'airk-loading-state', role: 'status' }, options.message);
  }

  function EmptyState(options: EmptyStateOptions): N {
    return h('section', { class: 'airk-empty-state' }, h('h3', null, options.title),
      options.description ? h('p', null, options.description) : null, actionNode(options.action));
  }

  function Outcome(view: OutcomeView, technical?: TechnicalDetailsOptions<N>): N {
    if (view.phase === 'empty') return EmptyState({ title: view.title, description: view.status, action: view.action });
    if (view.phase === 'loading') return LoadingState({ message: view.status });
    const contents = h('div', { role: view.phase === 'error' ? 'alert' : 'status' },
      h('h3', null, view.title), view.status ? h('p', null, view.status) : null,
      view.facts?.length ? h('dl', null, ...view.facts.map(fact =>
        h('div', { key: fact.label }, h('dt', null, fact.label), h('dd', null, String(fact.value))))) : null,
      view.nextStep ? h('p', null, view.nextStep) : null);
    return h('section', { class: 'airk-outcome airk-outcome-' + view.phase, key: view.phase }, contents,
      view.more?.length ? h('div', { class: 'actions' }, actionNode(view.action),
        ...view.more.map(action => 'href' in action ? actionNode(action)
          : h('button', { type: 'button', class: 'secondary', key: action.label, onClick: action.run }, action.label)))
        : actionNode(view.action), technical ? TechnicalDetails(technical) : null);
  }

  function CompactTable<Row>(options: CompactTableOptions<Row, N>): N {
    return h('table', { class: 'airk-compact-table', 'aria-label': options.label },
      h('thead', null, h('tr', null, ...options.columns.map(column =>
        h('th', { key: column.label, scope: 'col' }, column.label)))),
      h('tbody', null, ...options.rows.map(row => h('tr', { key: options.key(row) },
        ...options.columns.map(column => h('td', { key: column.label }, column.cell(row)))))));
  }

  function CompactList(options: CompactListOptions<N>): N {
    return h('ul', { class: 'airk-compact-list', 'aria-label': options.label }, ...options.items.map(item =>
      h('li', { key: item.key }, item.content)));
  }

  function Toolbar(options: ToolbarOptions<N>): N {
    return h('div', { class: 'airk-toolbar', role: 'group', 'aria-label': options.label }, ...options.items);
  }

  /** What a failure itself says. Its plain sentence stands above. */
  function FailureDetails(technical: string | undefined): N | null {
    return technical ? h('details', { class: 'airk-failure-details' }, h('summary', null, 'Details'), h('p', null, technical)) : null;
  }

  return { Outcome, TechnicalDetails, FailureDetails, CompactTable, CompactList, Toolbar, EmptyState, LoadingState };
}
