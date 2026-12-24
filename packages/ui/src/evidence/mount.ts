// SPDX-License-Identifier: Apache-2.0
// The entry point. It draws the state, watches the width and keeps focus where
// the user left it.
import { createController } from './controller';
import { expressionSpan } from './expression';
import { frame } from './frame';
import type { EvidenceHost, Opening } from './host';
import type { State } from './state';
import type { ElementFactory } from './view';

const NARROW = 720;
/** The control that opens each dialog. It takes focus back when nothing else had it. */
const OPENERS: Readonly<Record<string, string>> = { where: 'where', filter: 'filter', builder: 'builder', details: 'details', citations: 'citations', briefing: 'briefing', command: 'command', refresh: 'refresh' };

export interface WorkbenchHandle {
  /** Opens a tab, a scope, a search or a target. */
  open(opening: Opening): void;
  /** The page is not visible, or it leaves for good. No evidence can be seen or reached any more when this returns. */
  suspend(how?: 'hidden' | 'leaving'): void;
  /** The page is visible again, or a new session began. Access and revisions are checked before evidence is shown. */
  resume(): void;
  /** The session is over, or another one took its place. */
  endSession(): void;
  /**
   * The service does not answer (true), or it does again (false). Only the state line changes: it says that what it
   * shows was the last check, and when that was. "Away" holds until the host takes it back, or until a request that
   * began after it succeeds. Without a word of the host the views go by the answers to their own requests.
   */
  serviceAway(away: boolean): void;
  /** Folders, groups or index state changed elsewhere. */
  scopesChanged(): void;
  /** Cancels reads, keeps the view and empties the root. */
  dispose(): void;
}
export type MountOptions = {
  /** The first question, for example from the CLI. Null restores the saved view. */
  opening?: Opening | null; clock?: () => number;
};

export function mountWorkbench<N>(
  root: HTMLElement, host: EvidenceHost,
  view: { h: ElementFactory<N>; render: (node: N | null, root: HTMLElement) => void }, options: MountOptions = {},
): WorkbenchHandle {
  const controller = createController(host, options.clock), { document } = root.ownerDocument.defaultView!;
  const find = (name: string | undefined): HTMLElement | null => name === undefined ? null
    : [...root.querySelectorAll<HTMLElement>('[data-focus]')].find(item => item.dataset.focus === name && !item.matches(':disabled') && item.getClientRects().length > 0) ?? null;
  let shown: State | null = null, opener: string | undefined, source: string | undefined, drawing = false, again = false;
  /** A control that had the focus and left the page while a list loads, and the control that has the focus meanwhile. */
  let absent: { name: string; meanwhile: Element | null } | null = null;
  /** The control that had the focus when the page was hidden. */
  let away: HTMLElement | null = null;

  function draw() {
    // A focus event during a draw can change the state. Draw once more instead of nesting.
    if (drawing) { again = true; return; }
    drawing = true;
    try { do { again = false; drawOnce(); } while (again); }
    finally { drawing = false; }
  }
  function drawOnce() {
    const before = shown, state = controller.state, active = document.activeElement as HTMLElement | null, inside = active !== null && root.contains(active);
    const name = inside ? active.closest<HTMLElement>('[data-focus]')?.dataset.focus : undefined, fallback = inside ? active.closest<HTMLElement>('[data-fallback]')?.dataset.fallback : undefined;
    view.render(frame({ h: view.h, c: controller, s: state }), root);
    shown = state;
    const dialog = root.querySelector<HTMLDialogElement>('dialog[data-dialog]'), covered = state.access === 'checking';
    if (covered) {
      // An open dialog lies above any cover, so it closes. It stays where it is, with its text and its position.
      if (before?.access !== 'checking') away = inside ? active : null;
      dialog?.close();
      if (inside && active.closest('[inert]')) active.blur();
      return;
    }
    if (dialog && !dialog.open) dialog.showModal();
    if (away) {
      const back = away;
      away = null;
      if (back.isConnected && (!dialog || dialog.contains(back))) { back.focus({ preventScroll: true }); return; }
    }
    const was = before?.dialog?.kind ?? null, now = state.dialog?.kind ?? null;
    if (was === null && now !== null) opener = name;
    if (now === 'where' && was !== 'where') { root.querySelector<HTMLElement>('#ev-where-title')?.focus(); return; }
    if (now === 'builder' && state.dialog?.kind === 'builder' && state.dialog.phase === 'editing'
      && (before?.dialog?.kind !== 'builder' || before.dialog.phase !== 'editing')) {
      find('builder-query')?.focus();
      return;
    }
    if (state.tab === 'find' && state.findMode === 'expression' && state.expression.error && state.expression.error !== before?.expression.error) {
      const query = find('query') as HTMLInputElement | null, span = expressionSpan(state.expression.draft, state.expression.error);
      if (query) { query.focus({ preventScroll: true }); if (span) query.setSelectionRange(...span); }
      if (was !== null && now === null) opener = undefined;
      return;
    }
    if (was !== null && now === null) { restoreScroll(state); (find(opener) ?? find(OPENERS[was]) ?? find('where'))?.focus({ preventScroll: true }); opener = undefined; return; }
    const old = before?.panes[before.tab].preview ?? null, next = state.panes[state.tab].preview, title = () => root.querySelector<HTMLElement>('#ev-preview-title')?.focus();
    if (before && before.tab === state.tab && next && name && /^(cite|start|ends)/.test(name) && next.source !== old?.source) source = name;
    if (before && before.tab === state.tab) {
      const row = old?.row ?? null, back = () => (find(source) ?? find(row === null ? undefined : `row:${row}`) ?? find(`tab:${state.tab}`))?.focus();
      if (state.layout === 'narrow' && before.showing !== state.showing) {
        if (state.showing === 'preview') title(); else { restoreScroll(state); back(); source = undefined; }
        return;
      }
      // A link to another place replaces the preview that holds it, so the focus goes to the name of the new one.
      if (next && old && next.source !== old.source && name?.startsWith('link:')) { title(); return; }
      if (old && !next && name === 'close-preview') { back(); source = undefined; return; }
    }
    if (!before || before.tab !== state.tab || before.access !== state.access || before.panes[state.tab].status === null && state.panes[state.tab].status !== null
      || before.panes[state.tab].scroll !== state.panes[state.tab].scroll) restoreScroll(state);
    if (inside && (document.activeElement === document.body || document.activeElement === null || !active.isConnected)) {
      const added = before && state.tab !== 'overview' && before.panes[state.tab].phase === 'more' ? state.panes[state.tab].rows[before.panes[state.tab].rows.length] : undefined;
      const same = find(name);
      (same ?? (added ? find(`row:${added.key}`) : null) ?? find(fallback) ?? find('query') ?? find(`tab:${state.tab}`))?.focus();
      if (same === null && name !== undefined) absent = { name, meanwhile: document.activeElement };
    }
    if (absent && document.activeElement !== absent.meanwhile) absent = null;
    const back = absent && find(absent.name);
    if (back) { absent = null; back.focus(); }
  }
  /** What the page remembers of a control can name a file, so it goes when the evidence goes. */
  const forget = () => {
    opener = source = undefined;
    away = null;
    if (absent && !/^[a-z-]+$|^(row|check|tab):\w+$/.test(absent.name)) absent = null;
  };
  function restoreScroll(state: State) {
    const list = root.querySelector<HTMLElement>('[data-scroll]'), { scroll } = state.panes[state.tab];
    if (list && list.scrollTop !== scroll) list.scrollTop = scroll;
  }

  const measure = () => { if (root.clientWidth > 0) controller.setLayout(root.clientWidth < NARROW ? 'narrow' : 'wide'); };
  const width = new ResizeObserver(measure);
  const unsubscribe = controller.subscribe(draw);
  measure();
  draw();
  width.observe(root);
  // A user who has gone on typing or pressing keeps the focus where it is.
  const goneOn = () => { absent = null; };
  for (const input of ['keydown', 'pointerdown']) root.addEventListener(input, goneOn, true);
  void controller.start(options.opening ?? null);
  return {
    open: controller.open, resume: controller.resume, serviceAway: controller.serviceAway, scopesChanged: controller.scopesChanged,
    suspend(how) { controller.suspend(how); if (how === 'leaving') forget(); },
    endSession() { controller.endSession(); forget(); },
    dispose() {
      width.disconnect(); unsubscribe();
      for (const input of ['keydown', 'pointerdown']) root.removeEventListener(input, goneOn, true);
      controller.dispose();
      view.render(null, root);
    },
  };
}
