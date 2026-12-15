// SPDX-License-Identifier: Apache-2.0
// The browser's current project view and the private native host lifetime are separate.
import { isNativeUiSession, nativeLifetimeOf, type NativeSessionLifetime, type NativeUiSession } from '../../ui/src/nativeSessionLifetime';

import type { PreviousServiceExit } from '../../contracts-gen/i3';

export type BrowserSession = Readonly<{
  kind: 'browser';
  space: string;
  serviceInstance: string | null;
  previousExit?: PreviousServiceExit;
}>;
export type Session = BrowserSession | NativeUiSession;
export type SessionEnd = 'expired' | 'service-unreachable' | 'logged_out';

let current: Session | null = null;
let stopNativeObservation: (() => void) | null = null;
const listeners = new Set<(session: Session | null, end?: SessionEnd) => void>();

export function currentSession(): Session | null {
  return current;
}

export function onSessionChange(listener: (session: Session | null, end?: SessionEnd) => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function publish(session: Session | null, end?: SessionEnd): void {
  current = session;
  for (const listener of listeners) listener(session, end);
}

export function adoptBrowserSpace(space: string, serviceInstance: string | null, previousExit?: PreviousServiceExit): void {
  stopNativeObservation?.();
  stopNativeObservation = null;
  publish(Object.freeze({ kind: 'browser', space, serviceInstance, ...(previousExit && { previousExit }) }));
}

export function adoptNativeSession(lifetime: NativeSessionLifetime): NativeUiSession | null {
  if (nativeLifetimeOf(lifetime.session) !== lifetime || !lifetime.isOpen()) return null;
  const prior = current;
  stopNativeObservation?.();
  stopNativeObservation = null;
  if (prior !== null && isNativeUiSession(prior) && prior !== lifetime.session) nativeLifetimeOf(prior)?.invalidate();
  const stop = lifetime.subscribe(() => {
    if (current === lifetime.session) publish(null);
    stop();
    if (stopNativeObservation === stop) stopNativeObservation = null;
  });
  stopNativeObservation = stop;
  publish(lifetime.session);
  return lifetime.session;
}

export function dropSession(end?: SessionEnd): void {
  if (current !== null && isNativeUiSession(current)) {
    const prior = current;
    nativeLifetimeOf(prior)?.invalidate();
    if (current !== prior) return;
  }
  publish(null, end);
}

export async function logout(): Promise<void> {
  const session = current;
  dropSession();
  if (session !== null && isNativeUiSession(session)) {
    try { await nativeLifetimeOf(session)?.close(); } catch { /* The captured UI lifetime is already closed. */ }
  }
}
