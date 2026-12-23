// SPDX-License-Identifier: Apache-2.0
// The views that this tab keeps while the user reads Help or another page. The
// views are in this tab's session storage. A history entry holds only a random
// name, so an old entry has nothing to show once the views are forgotten.
import type { ExpressionVisit } from '../../ui/src/evidence/host';
import { takeWaitingOpening } from './workbenchOpening';

const KEY = 'airk-workbench-view';
/** Entries of the browser's history that keep a view of their own. */
const MOST = 16;
/** Expressions never enter the session storage record. Back restores them within this document. */
const expressions = new Map<string, ExpressionVisit>();
type Kept = { last: string | null; views: Record<string, unknown> };
export type KeptPorts = {
  /** False once the address belongs to another page, so its history entry stays that page's own. */
  here(): boolean;
  history: Pick<History, 'state' | 'replaceState'>;
  session: Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
  /** A name that is new in this tab. */
  name(): string;
};
const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);

export function createKeptViews({ here, history, session, name }: KeptPorts) {
  const named = (): string | null => isRecord(history.state) && typeof history.state.workbench === 'string' ? history.state.workbench : null;
  let own = named();
  function stored(): Kept {
    try {
      const value: unknown = JSON.parse(session.getItem(KEY) ?? 'null');
      if (isRecord(value) && isRecord(value.views)) return { last: typeof value.last === 'string' ? value.last : null, views: value.views };
    } catch { /* A record that cannot be read counts as none. */ }
    return { last: null, views: {} };
  }
  return {
    /** The view of this history entry. An entry without a name, for example from the menu, starts with the latest view. */
    load(): unknown {
      const { last, views } = stored(), from = own ?? last;
      return from !== null && Object.hasOwn(views, from) ? views[from] : null;
    },
    save(view: unknown): void {
      own ??= name();
      const { [own]: _, ...others } = stored().views, views = Object.fromEntries([...Object.entries(others), [own, view] as const].slice(-MOST));
      try { session.setItem(KEY, JSON.stringify({ last: own, views } satisfies Kept)); } catch { /* A browser without storage starts fresh. */ }
      if (!here() || named() === own) return;
      try { history.replaceState({ ...(isRecord(history.state) ? history.state : {}), workbench: own }, ''); } catch { /* The latest view still opens. */ }
    },
    loadExpression(): ExpressionVisit | null {
      const from = own ?? stored().last;
      return from === null ? null : expressions.get(from) ?? null;
    },
    saveExpression(view: ExpressionVisit): void {
      if (own === null) return;
      expressions.delete(own);
      if (view.mode === 'expression' || view.draft !== '') expressions.set(own, view);
      if (expressions.size > MOST) expressions.delete(expressions.keys().next().value!);
    },
    clear(): void {
      expressions.clear();
      own = null;
      try { session.removeItem(KEY); } catch { /* Nothing was kept. */ }
    },
  };
}
/** For the shell, at sign-out and when another session takes over: this tab keeps no view and no waiting question. */
export function forgetWorkbenchViews(session: Pick<Storage, 'removeItem'> = window.sessionStorage): void {
  takeWaitingOpening();
  expressions.clear();
  try { session.removeItem(KEY); } catch { /* Nothing was kept. */ }
}
