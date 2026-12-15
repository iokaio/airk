// SPDX-License-Identifier: Apache-2.0
// The Context page: the one list of evidence for the next message. Presentation only: each host keeps the list,
// makes the changes and says what came of them.
import type { EvidenceDraft } from '../../../contracts-gen/i3';
import { presentationComponents } from '../presentation';
import { attachedItemBytes, contextItems, contextSources, contextSummary, MAX_ACTIVE_CONTEXT, MAX_REMOVED_CONTEXT, CONTEXT_FULL, type ContextChange } from './contextList';
import { evidenceText, textBytes, trimSelection, withheldReason, type ContextItem } from './composeDraft';
import { indexedSourceLabel, readableScreenContext } from './roleReview';
import { indexedVersion } from './search';
import { passageLines } from './searchPage';

type Child<N> = N | string | null;
type View<N> = (tag: string, attributes: Record<string, unknown> | null, ...children: Child<N>[]) => N;

export type ContextFilter = 'All' | 'Pinned' | 'Removed';
export const CONTEXT_FILTERS: readonly ContextFilter[] = ['All', 'Pinned', 'Removed'];

/** What the person is doing on the page. The host keeps it, so that it is still there after a visit to another page. */
export type ContextView = {
  filter: ContextFilter;
  /** The excerpt that is being trimmed or edited, with the text that is not saved yet. */
  editor?: { key: string; mode: 'trim' | 'edit'; text: string; problem: string };
  /** The question before the removed items are forgotten. */
  forgetting: boolean;
  notice?: { text: string; refused?: boolean };
};
export const initialContextView: ContextView = { filter: 'All', forgetting: false };

/** Pinned evidence that the service could not fit into the turn. `changed` says that the list is not the one it measured. */
export type ContextOverLimit = { required: number; allowed: number; changed?: boolean; request?: undefined }
  /** The whole request of the preview is too large to send. Without `required`, only the service measured it. */
  | RequestOverLimit & { request: true; changed?: boolean };
/** `sender` is what sends the request to AIRK. */
export type RequestOverLimit = { sender: 'The browser' | 'VS Code'; required?: number; allowed: number };

/** The size of the attachment in KB, as the person types it. `leave` runs once they are done with the field. */
export type ContextLimitField = { value: string; problem: string; type(value: string): void; leave(): void };

export type ContextPageOptions<N> = {
  items: readonly ContextItem[];
  view: ContextView;
  show(view: ContextView): void;
  attached: boolean;
  attach(value: boolean): void;
  /** Bytes when the limit is fixed, and the field where the person can change it. */
  limit: number | ContextLimitField;
  over?: ContextOverLimit;
  closeOver(): void;
  /** A source that is being opened, and what went wrong with an item. */
  opening?: string;
  problems?: Readonly<Record<string, { message: string; technical?: string }>>;
  source(item: ContextItem): string;
  open(item: ContextItem): void;
  pin(item: ContextItem, pinned: boolean): void;
  remove(item: ContextItem): void;
  restore(item: ContextItem): void;
  forget(): void;
  change(item: ContextItem, edit: EvidenceDraft['edit']): void;
  find(): void;
  details(item: ContextItem): N;
  /** An editor opened or closed on this item, so the keyboard goes there. */
  moved(key: string): void;
  headingRef?(node: HTMLElement | null): void;
  itemRef?(key: string, node: HTMLElement | null): void;
};

const number = (value: number) => value.toLocaleString('en-US');

export const MIN_ATTACHMENT_KB = 4;
export const MAX_ATTACHMENT_KB = 32;
const LIMIT_PROBLEM = `Enter a number from ${MIN_ATTACHMENT_KB} to ${MAX_ATTACHMENT_KB}.`;

/** The limit in bytes, or why the text is no limit. */
export function attachmentLimit(text: string): { bytes: number } | { problem: string } {
  const value = /^\d+(\.\d+)?$/.test(text.trim()) ? Number(text) : NaN;
  return value >= MIN_ATTACHMENT_KB && value <= MAX_ATTACHMENT_KB ? { bytes: Math.round(value * 1024) } : { problem: LIMIT_PROBLEM };
}

/** What to say after a change of the list, and the filter that shows its result. */
export function contextNotice(change: ContextChange<ContextItem>, title: string, view: ContextView): ContextView {
  const said = (text: string, refused = false): ContextView => ({ ...view, forgetting: false, notice: { text, refused } });
  switch (change.outcome) {
    case 'full': return said(CONTEXT_FULL, true);
    case 'missing': return said(`${title} is no longer in this list.`, true);
    case 'removed': return said(title + ' removed.' + (change.forgotten ? ' The oldest removed item was forgotten.' : ''));
    case 'restored': return { ...said(title + ' restored to context.'), filter: 'All' };
    default: return said(title + ' is in context.');
  }
}

export const forgottenNotice = (count: number, view: ContextView): ContextView => ({ ...view, forgetting: false, filter: 'All',
  notice: { text: count === 1 ? 'Removed items forgotten.' : number(count) + ' removed items forgotten.' } });

/** What the page says once a change of one excerpt is in the draft. */
export const pinNotice = (pinned: boolean): string => pinned ? 'Pinned in context.' : 'Unpinned. The passage is still in context.';
export const excerptNotice = (edit: EvidenceDraft['edit']): string => edit === 'original' ? 'Original excerpt restored.'
  : 'trim' in edit ? 'Selection kept in this draft.' : 'Excerpt saved in this draft.';

/** The path of an indexed file in its own folder, as the system writes it. */
export const originalLocation = (folder: string, path: string): string => folder.includes('\\')
  ? folder.replace(/\\$/, '') + '\\' + path.replaceAll('/', '\\') : folder.replace(/\/$/, '') + '/' + path;

/** Rounded up, so that a size over its limit never reads as the limit. */
const inKB = (bytes: number) => (Math.ceil(bytes / 102.4) / 10).toLocaleString('en-US') + ' KB';

/** Why the preview did not go to AIRK. The items are named only when some would go with it. */
export function requestLimitMessage({ sender, required, allowed }: RequestOverLimit, items: boolean): string {
  return (required === undefined ? 'This turn is too large to prepare.' : `This turn needs ${inKB(required)} to prepare.`)
    + ` ${sender} can send ${inKB(allowed)} at once. ` + (items
      ? `The evidence, your message and the instructions all count. This limit cannot be changed. It is not ${sender === 'VS Code' ? 'the evidence size limit, which sets how much of the evidence' : 'the 4 KB of evidence that'} the agent receives. Remove an item, then preview again.`
      : 'Your message and the instructions count. Shorten the message, then preview again.');
}

export function overLimitMessage(over: ContextOverLimit, adjustable: boolean): string {
  if (over.changed) return 'The evidence changed. Preview the turn again to check its size.';
  if (over.request) return requestLimitMessage(over, true);
  const { required, allowed } = over;
  return `Pinned evidence needs ${number(required)} bytes. This turn allows ${number(allowed)} bytes. Trim an excerpt, or unpin or remove a pinned item, then preview again.`
    + (adjustable && required <= MAX_ATTACHMENT_KB * 1024 ? ' You can also raise the limit above.' : '');
}

export function contextPageComponents<N>(h: View<N>) {
  const { EmptyState, TechnicalDetails, FailureDetails } = presentationComponents(h);
  const button = (label: string, run: (event: Event) => void, options: { primary?: boolean; disabled?: boolean; help?: string; name?: string; busy?: boolean } = {}) =>
    h('button', { type: 'button', class: options.primary ? 'wk-primary' : undefined, disabled: options.disabled, 'aria-label': options.name,
      'aria-busy': options.busy ? 'true' : undefined, 'data-help-action': options.help, onClick: run }, label);
  const row = (...children: Child<N>[]) => h('div', { class: 'row-actions' }, ...children);

  function Summary(options: ContextPageOptions<N>): N {
    const { items, view, limit } = options, counts = contextItems.counts(items);
    const active = items.filter(item => !item.evidence.removed), screens = active.filter(item => 'screen_context' in item.evidence.origin).length;
    const sources = contextSources(active.length - screens, screens);
    const field = typeof limit === 'number' ? undefined : limit;
    return h('section', { class: 'wk-card wk-context-summary', 'aria-label': 'Selected evidence' },
      h('h2', { tabIndex: -1, ref: options.headingRef }, 'Selected evidence'),
      h('label', { class: 'attach' }, h('input', { type: 'checkbox', checked: options.attached && counts.active > 0, disabled: !counts.active,
        'data-help-action': 'include-context', onChange: (event: Event) => options.attach((event.currentTarget as HTMLInputElement).checked) }),
      ` Attach selected evidence (${counts.active} ${counts.active === 1 ? 'item' : 'items'})`),
      h('p', { class: 'muted' }, contextSummary(counts)),
      sources ? h('p', { class: 'muted' }, sources) : null,
      field ? h('div', { class: 'wk-context-limit' },
        h('label', null, 'Evidence attachment limit (KB) ', h('input', { type: 'number', min: MIN_ATTACHMENT_KB, max: MAX_ATTACHMENT_KB, step: 'any', value: field.value,
          'aria-invalid': field.problem ? 'true' : undefined, 'aria-describedby': 'wk-context-limit-range',
          onInput: (event: Event) => field.type((event.currentTarget as HTMLInputElement).value), onChange: field.leave })),
        h('span', { id: 'wk-context-limit-range', class: 'muted' }, `${MIN_ATTACHMENT_KB} to ${MAX_ATTACHMENT_KB} KiB`),
        field.problem ? h('span', { class: 'refused', role: 'alert' }, field.problem) : null)
        : h('p', { class: 'muted' }, `Evidence attachment limit: ${number(limit as number)} bytes per turn.`),
      h('div', { class: 'wk-agent-tabs', role: 'group', 'aria-label': 'Context filter' }, ...CONTEXT_FILTERS.map(filter =>
        h('button', { key: filter, type: 'button', 'aria-current': view.filter === filter ? 'true' : undefined,
          onClick: () => options.show({ ...view, filter, notice: undefined, forgetting: false }) }, filter))));
  }

  function Editor(item: ContextItem, editor: NonNullable<ContextView['editor']>, options: ContextPageOptions<N>): N {
    const { view } = options, trimming = editor.mode === 'trim', original = item.evidence.original_text;
    const close = () => { options.show({ ...view, editor: undefined }); options.moved(item.key); };
    const refuse = (problem: string) => options.show({ ...view, editor: { ...editor, problem } });
    const save = (event: Event) => {
      if (trimming) {
        const area = (event.currentTarget as HTMLElement).closest('section')!.querySelector('textarea')!;
        const edit = trimSelection(original, area.selectionStart, area.selectionEnd);
        if (edit) options.change(item, edit);
        else { refuse('Select text in the original excerpt.'); area.focus(); }
      } else if (textBytes(editor.text) > 65536) refuse('The edited excerpt exceeds 65,536 bytes.');
      else options.change(item, { replace: editor.text });
    };
    return h('section', { class: 'wk-card wk-context-entry', key: item.key, 'aria-label': (trimming ? 'Trim ' : 'Edit ') + item.title },
      h('h2', null, (trimming ? 'Trim ' : 'Edit ') + item.title),
      trimming ? h('p', null, 'Select the text to keep from the original excerpt.') : null,
      h('label', null, trimming ? 'Original excerpt' : 'Edited excerpt', h('textarea', { rows: 6, 'aria-readonly': trimming ? 'true' : undefined, ref: (node: HTMLElement | null) => options.itemRef?.(item.key, node),
        value: trimming ? original : editor.text,
        // A read-only field takes no caret keys in Chromium, so this one refuses each change instead and keyboard selection works.
        onbeforeinput: trimming ? (event: Event) => event.preventDefault() : undefined,
        onInput: trimming ? (event: Event) => { (event.currentTarget as HTMLTextAreaElement).value = original; } : (event: Event) => options.show({ ...view, editor: { ...editor, text: (event.currentTarget as HTMLTextAreaElement).value, problem: '' } }) })),
      editor.problem ? h('p', { class: 'refused', role: 'alert' }, editor.problem) : null,
      row(button(trimming ? 'Keep selection' : 'Save excerpt', save, { primary: true }), button('Cancel', close)),
      options.details(item));
  }

  function Item(item: ContextItem, options: ContextPageOptions<N>): N {
    const { view } = options, { evidence, title } = item, { origin, edit } = evidence;
    const { withheld } = item;
    if (view.editor?.key === item.key && !withheld) return Editor(item, view.editor, options);
    const screen = 'screen_context' in origin, text = evidenceText(evidence), problem = options.problems?.[item.key];
    const begin = (mode: 'trim' | 'edit') => () => {
      options.show({ ...view, notice: undefined, editor: { key: item.key, mode, text, problem: '' } });
      options.moved(item.key);
    };
    const where = screen ? ['From this screen', options.source(item)]
      : [options.source(item), origin.source_relative_path, passageLines(evidence.lines), indexedVersion(origin.publication.token)];
    return h('section', { class: 'wk-card wk-context-entry', key: item.key, 'aria-label': title },
      h('h2', { tabIndex: -1, ref: (node: HTMLElement | null) => options.itemRef?.(item.key, node) },
        title, edit === 'original' ? null : 'trim' in edit ? ' · Trimmed' : ' · Edited', evidence.pinned ? h('span', { class: 'wk-badge' }, 'Pinned') : null),
      h('p', { class: 'wb-locator' }, [...new Set(where)].filter(Boolean).join(' · ')),
      // The original text goes with an edited or trimmed item, so it counts in the request.
      options.over && !withheld ? h('p', { class: 'muted' }, options.over.request ? inKB(textBytes(JSON.stringify(evidence))) + ' in the request'
        : number(attachedItemBytes(evidence)) + ' bytes in the attachment') : null,
      withheld ? h('p', { class: 'muted' }, withheldReason(item))
        : h('pre', { class: 'wb-compose-text' }, screen ? readableScreenContext(origin.screen_context.operation, text) : text),
      problem ? h('p', { class: 'refused', role: 'alert' }, problem.message) : null, FailureDetails(problem?.technical),
      row(...(edit === 'original' || withheld ? [] : [button('Restore original excerpt', () => options.change(item, 'original'), { help: 'restore-item-text' })]),
        ...(screen || withheld ? [] : [button(options.opening === item.key ? 'Opening file…' : 'Open file', () => options.open(item),
          { help: 'open-context-file', disabled: options.opening === item.key, busy: options.opening === item.key })]),
        button(evidence.pinned ? 'Unpin' : 'Pin', () => options.pin(item, !evidence.pinned), { help: 'pin-item' }),
        button('Remove item', () => options.remove(item), { help: 'remove-or-restore-item' }),
        ...(screen || withheld ? [] : [button('Trim excerpt', begin('trim'), { help: 'trim-item' }), button('Edit excerpt', begin('edit'), { help: 'edit-item' })])),
      withheld ? null : options.details(item));
  }

  function Removed(items: readonly ContextItem[], options: ContextPageOptions<N>): N {
    const { view } = options, { active } = contextItems.counts(options.items), full = active >= MAX_ACTIVE_CONTEXT;
    if (view.forgetting && items.length) {
      const one = items.length === 1;
      return h('section', { class: 'wk-card', 'aria-label': 'Forget removed items' },
        h('h2', { tabIndex: -1, ref: (node: HTMLElement | null) => options.itemRef?.('forget', node) }, one ? 'Forget 1 removed item?' : `Forget ${number(items.length)} removed items?`),
        h('p', null, one ? `You will no longer be able to restore ${items[0].title} to this draft.`
          : 'These excerpts will no longer be available to restore.' + (active ? ` Your ${number(active)} active ${active === 1 ? 'item stays' : 'items stay'} attached.` : '')),
        row(button('Forget removed items', options.forget, { primary: true, help: 'forget-removed' }),
          button('Cancel', () => options.show({ ...view, forgetting: false }))));
    }
    return h('section', { class: 'wk-card', 'aria-label': 'Removed evidence' }, h('h2', null, 'Removed evidence'),
      full && items.length && !view.notice?.refused ? h('div', { class: 'coverage', role: 'status' }, h('span', null, CONTEXT_FULL)) : null,
      items.length ? h('ul', { class: 'wk-context-removed', 'aria-label': 'Removed items' }, ...items.map(item => h('li', { key: item.key },
        h('span', null, h('strong', null, item.title), ' ', h('span', { class: 'wb-locator' }, options.source(item) + ' · ' + indexedSourceLabel(item))),
        button('Restore', () => options.restore(item), { name: 'Restore ' + item.title, disabled: full, help: 'remove-or-restore-item' }))))
        : h('p', null, 'No removed items.'),
      items.length ? row(full ? button('View active items', () => options.show({ ...view, filter: 'All', notice: undefined })) : null,
        button('Forget removed items', () => options.show({ ...view, forgetting: true, notice: undefined }))) : null,
      items.length >= MAX_REMOVED_CONTEXT ? h('p', { class: 'muted' },
        `Up to ${MAX_REMOVED_CONTEXT} removed items can be restored. If you remove another while this list is full, the oldest removed item is forgotten.`) : null);
  }

  function ContextPage(options: ContextPageOptions<N>): N {
    const { items, view, over } = options, adjustable = typeof options.limit !== 'number';
    const active = items.filter(item => !item.evidence.removed), pinned = active.filter(item => item.evidence.pinned);
    const body = view.filter === 'Removed' ? [Removed(items.filter(item => item.evidence.removed), options)]
      : !active.length ? [h('section', { class: 'wk-card empty', 'aria-label': 'No evidence' }, h('h2', null, 'No evidence in this draft'),
          h('p', null, 'Add a passage or an observed screen result to include it here.'), row(button('Find evidence', options.find, { primary: true, help: 'find-evidence' })))]
      : view.filter === 'Pinned' && !pinned.length ? [EmptyState({ title: 'No pinned items', description: 'Pin an item to keep it in the turn when the evidence is over its limit.' })]
      : (view.filter === 'Pinned' ? pinned : active).map(item => Item(item, options));
    return h('div', { class: 'wk-context-page' }, Summary(options),
      over ? h('section', { class: 'wk-card', 'aria-label': 'Outgoing evidence' }, h('h2', null, 'Outgoing evidence'),
        h('div', { class: 'coverage', role: 'status' }, h('span', null, overLimitMessage(over, adjustable))),
        row(button('Back to Context', options.closeOver)),
        h('details', null, h('summary', null, 'Details'), h('dl', { class: 'reviewed' }, h('dt', null, over.request ? 'Request limit' : 'Attachment limit'), h('dd', null, over.request ? inKB(over.allowed) : number(over.allowed) + ' bytes'),
          h('dt', null, 'Prepared preview'), h('dd', null, over.request ? 'Unavailable until the request fits' : 'Unavailable until the pinned evidence fits')))) : null,
      view.notice ? h('div', { class: view.notice.refused ? 'coverage' : 'wk-said', role: 'status' }, h('span', null, view.notice.text)) : null,
      ...body);
  }

  /** Where an item came from. `original` is the file on this computer, and `scope` the project of a screen item. */
  function ItemDetails(item: ContextItem, from: { folder: string; original?: string; scope: string; download?: boolean }): N {
    const { origin, lines, edit, original_text } = item.evidence;
    const facts: [string, string][] = 'screen_context' in origin ? [['Origin', item.title], ['Scope', from.scope]]
      : [['Folder', from.folder], ['Source', [origin.source_relative_path, passageLines(lines)].filter(Boolean).join(' · ')],
        ['Indexed version', indexedVersion(origin.publication.token)], ['Original location', from.original ?? 'Unavailable']];
    return h('details', null, h('summary', null, 'Details'), h('dl', { class: 'reviewed' },
      ...facts.flatMap(([name, value]) => [h('dt', null, name), h('dd', null, value)]),
      ...(edit === 'original' ? [] : [h('dt', null, 'Original excerpt'), h('dd', { class: 'wb-compose-text' }, original_text)])),
      TechnicalDetails({ value: { origin, lines, text: evidenceText(item.evidence) }, filename: 'airk-context-item.json', label: 'Item as JSON', allowDownload: from.download }));
  }

  /** The page has a primary action of its own, so the conversation beside it has none. */
  const ownsPrimary = (items: readonly ContextItem[], view: ContextView): boolean => view.filter === 'Removed'
    ? view.forgetting && items.some(item => item.evidence.removed)
    : !items.some(item => !item.evidence.removed) || items.some(item => !item.evidence.removed && !item.withheld && item.key === view.editor?.key);

  return { ContextPage, ItemDetails, contextOwnsPrimary: ownsPrimary };
}
