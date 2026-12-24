// SPDX-License-Identifier: Apache-2.0
// The browser Workbench. It mounts the shared views of packages/ui and gives
// them the browser host.
import { h, render, type JSX } from 'preact';
import { useEffect, useRef } from 'preact/hooks';
import type { Opening } from '../../ui/src/evidence/host';
import { mountWorkbench, type WorkbenchHandle } from '../../ui/src/evidence/mount';
import type { ElementFactory } from '../../ui/src/evidence/view';
import { call, callReviewed, reviewOf } from './api';
import { createBrowserEvidenceHost } from './evidenceHost';
import { thisShell } from './pageHost';
import { currentSession } from './session';
import { createKeptViews } from './workbenchKept';
import { takeWaitingOpening } from './workbenchOpening';

export const WORKBENCH = '/admin/workbench';

async function copy(text: string, signal: AbortSignal): Promise<boolean> {
  if (signal.aborted) return false;
  try { await navigator.clipboard.writeText(text); return true; } catch { return false; }
}
const pause = (milliseconds: number, signal: AbortSignal): Promise<void> => new Promise(done => {
  if (signal.aborted) { done(); return; }
  const timer = setTimeout(finish, milliseconds);
  function finish() { clearTimeout(timer); signal.removeEventListener('abort', finish); done(); }
  signal.addEventListener('abort', finish);
});

export function WorkbenchPage({ go, opening, hold }: {
  /** Moves inside the shell without reloading. */
  go(path: string): void;
  /** The one-time CLI opening that the shell took from the address, or null. */
  opening: Opening | null;
  /** Gets the handle after each mount and null after each unmount. The shell decides when the page is away or signed out. */
  hold(workbench: WorkbenchHandle | null): void;
}): JSX.Element {
  const root = useRef<HTMLDivElement>(null), latest = useRef({ go, hold });
  latest.current = { go, hold };
  useEffect(() => {
    const host = createBrowserEvidenceHost({
      call, reviewOf, applyReviewed: (operation, method, review) => callReviewed(operation, method, review),
      session: () => { const session = currentSession(); return session?.kind === 'browser' ? session.lifetime : session; },
      go: path => latest.current.go(path), lasting: window.localStorage,
      kept: createKeptViews({ here: () => window.location.pathname === WORKBENCH, history: window.history, session: window.sessionStorage, name: () => crypto.randomUUID() }),
      copy, wait: pause, shell: thisShell(),
    });
    const left = takeWaitingOpening();
    const workbench = mountWorkbench(root.current!, host, { h: h as unknown as ElementFactory<JSX.Element>, render }, { opening: opening ?? left });
    latest.current.hold(workbench);
    return () => { latest.current.hold(null); workbench.dispose(); };
  }, [opening]);
  return <div class="workbench-page" ref={root} />;
}
