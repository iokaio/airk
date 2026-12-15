// SPDX-License-Identifier: Apache-2.0
// The Context page of the VS Code Workbench. The extension host keeps the list, makes each change and opens the
// files; this page keeps what the person is doing on it and says what came of each change.
import { h, type ComponentChildren, type JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { ContextChange } from '../../../ui/src/workbench/contextList';
import {
  attachmentLimit, contextNotice, contextPageComponents, excerptNotice, forgottenNotice, initialContextView, originalLocation, pinNotice, requestLimitMessage,
  type ContextOverLimit, type ContextView,
} from '../../../ui/src/workbench/contextPage';
import type { ContextItem } from '../../../ui/src/workbench/composeDraft';
import type { ContextResult, SearchState } from '../workbench/contracts';

const element = (tag: string, props: Record<string, unknown> | null, ...children: ComponentChildren[]) => h(tag, props, ...children);
const context = contextPageComponents<ComponentChildren>(element);
type Send = (message: Record<string, unknown>) => void;

const EDITS = { original: 'original', trimmed: { trim: { start: 0, end: 0 } }, edited: { replace: '' } } as const;
const LIMIT_FIRST = 'Correct the evidence attachment limit on the Context page.';

/** What the page says after a change that the host made. */
function told(result: ContextResult, view: ContextView): ContextView {
  const { change, title = 'The item' } = result, said = (text: string): ContextView => ({ ...view, editor: undefined, forgetting: false, notice: { text } });
  switch (change) {
    case 'forgotten': return forgottenNotice(result.forgotten ?? 0, view);
    case 'pinned': case 'unpinned': return said(pinNotice(change === 'pinned'));
    case 'original': case 'trimmed': case 'edited': return said(excerptNotice(EDITS[change]));
    default: return contextNotice({ items: [], outcome: change, ...(result.forgotten ? { forgotten: {} } : {}) } as unknown as ContextChange<ContextItem>, title, view);
  }
}

/** The turn needs more than one request to AIRK can carry, and some of it is evidence. */
const requestOverLimit = (c: SearchState['composer']): ContextOverLimit | undefined => c.tooLarge && includesEvidence(c)
  ? { request: true, sender: 'VS Code', ...c.tooLarge } : undefined;
const includesEvidence = (c: SearchState['composer']) => c.contextEnabled && !c.helpChat && c.items.some(item => !item.removed);
/** Why the turn could not go to AIRK to be prepared. */
export const requestProblem = (c: SearchState['composer']) => c.tooLarge && requestLimitMessage({ sender: 'VS Code', ...c.tooLarge }, includesEvidence(c));

export function useEditorContext({ state, items, send, shown, open }: { state: SearchState; items: readonly ContextItem[]; send: Send; shown: boolean; open(): void }) {
  const c = state.composer;
  const [view, show] = useState(initialContextView);
  const [over, setOver] = useState<ContextOverLimit>();
  const [limit, setLimit] = useState(() => ({ value: String(c.attachmentBudgetBytes / 1024), problem: '' }));
  const heading = useRef<HTMLElement | null>(null), entries = useRef(new Map<string, HTMLElement>());
  const [focus, setFocus] = useState<{ key?: string }>();
  // A change that was made before this page was there has been said already.
  const heard = useRef(c.changed?.serial ?? 0);
  useLayoutEffect(() => {
    const result = c.changed;
    if (!result || result.serial === heard.current) return;
    heard.current = result.serial;
    show(now => told(result, now));
    if (!shown) return;
    if (result.change === 'restored' || result.change === 'original' || result.change === 'trimmed' || result.change === 'edited') setFocus({ key: result.id });
    else if (result.change === 'removed' || result.change === 'forgotten') setFocus({});
  }, [c.changed?.serial]);
  useLayoutEffect(() => {
    if (!focus || !shown) return;
    (focus.key && entries.current.get(focus.key) || heading.current)?.focus();
    setFocus(undefined);
  }, [focus, shown]);
  // A preview that AIRK could not prepare opens this page with the sizes. Each new preview takes the last answer away first.
  const blocked = c.preview?.blocked, pins = blocked?.reason === 'oversized_pins' && blocked.requiredBytes !== undefined && blocked.budget !== undefined;
  const tooLarge = requestOverLimit(c), refused = pins || !!tooLarge;
  useLayoutEffect(() => {
    if (!refused) return;
    setOver(tooLarge ?? { required: blocked!.requiredBytes!, allowed: blocked!.budget! });
    show(initialContextView);
    setFocus({});
    open();
  }, [refused]);
  const draft = JSON.stringify([c.attachmentBudgetBytes, c.items.map(item => [item.id, item.removed, item.pinned, item.text])]);
  const measured = useRef(draft);
  useLayoutEffect(() => {
    if (refused) measured.current = draft;
    else if (measured.current !== draft) setOver(now => now && { ...now, changed: true });
  }, [draft, refused]);
  useLayoutEffect(() => { if (c.preview?.request) setOver(undefined); }, [c.preview?.request?.packet_id]);
  useLayoutEffect(() => {
    if (view.editor && !items.some(item => item.key === view.editor!.key && !item.evidence.removed)) show({ ...view, editor: undefined });
  }, [items.map(item => item.key + item.evidence.removed).join()]);

  const change = (item: ContextItem, action: string, more: Record<string, unknown> = {}) => send({ type: 'composer.item', id: item.key, action, ...more });
  const check = (value: string) => {
    const found = attachmentLimit(value);
    return 'problem' in found ? found.problem : '';
  };
  const limitOff = !!check(limit.value);
  return {
    /** Shows the list from the start, or one item of it. */
    show(key?: string) { show(initialContextView); setFocus({ key }); },
    blocked: limitOff ? LIMIT_FIRST : undefined,
    ownsPrimary: context.contextOwnsPrimary(items, view),
    page: (from: { source(item: ContextItem): string; scope: string; open(id: string): void; find(): void }): JSX.Element => {
      const file = state.itemFile;
      return <>
        {!items.some(item => item.withheld) ? null : c.itemsCheck === 'checking' ? <p role="status">Checking that this window can still read these items…</p>
          : c.itemsCheck === 'no_folders' ? <p role="status">This window has no folders to read now, so excerpts are hidden. They come back when AIRK confirms its folders.</p>
          : <div class="coverage"><span role="alert">AIRK could not confirm that this window can still read these items.</span>
            <button type="button" onClick={() => { send({ type: 'composer.check' }); setFocus({}); }}>Check again</button></div>}
        {context.ContextPage({
          items, view, show, attached: c.contextEnabled, attach: value => send({ type: 'composer.context', enabled: value }),
          limit: { ...limit,
            type: value => {
              const found = attachmentLimit(value);
              setLimit({ value, problem: '' });
              if ('bytes' in found && found.bytes !== c.attachmentBudgetBytes) send({ type: 'composer.budget', bytes: found.bytes });
            },
            leave: () => setLimit(now => ({ ...now, problem: check(now.value) })) },
          over, closeOver: () => setOver(undefined), source: from.source,
          opening: file?.busy ? file.id : undefined, problems: file?.problem ? { [file.id]: { message: file.problem, technical: file.technical } } : undefined,
          open: item => from.open(item.key),
          pin: (item, pinned) => change(item, 'pin', { on: pinned }),
          remove: item => change(item, 'remove'),
          restore: item => change(item, 'restore'),
          forget: () => send({ type: 'composer.forget' }),
          change: (item, edit) => edit === 'original' ? change(item, 'original')
            : 'trim' in edit ? change(item, 'trim', { ...edit.trim }) : change(item, 'edit', { text: edit.replace }),
          find: from.find,
          details: item => {
            const { origin } = item.evidence, root = c.items.find(row => row.id === item.key)?.file?.root;
            return context.ItemDetails(item, { folder: from.source(item), scope: from.scope, download: false,
              original: 'index_id' in origin && root ? originalLocation(root, origin.source_relative_path) : undefined });
          },
          moved: key => setFocus({ key }),
          headingRef: node => { heading.current = node; },
          itemRef: (key, node) => { if (node) entries.current.set(key, node); else entries.current.delete(key); },
        })}
      </>;
    },
  };
}
