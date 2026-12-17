// SPDX-License-Identifier: Apache-2.0
// The browser's current project view and the private native host lifetime are separate.
import { isNativeUiSession, nativeLifetimeOf, type NativeSessionLifetime, type NativeUiSession } from '../../ui/src/nativeSessionLifetime';

import type { PreviousServiceExit } from '../../contracts-gen/i3';

export type BrowserSession = Readonly<{
  kind: 'browser';
  space: string;
  serviceInstance: string | null;
  /** Retained across project navigation within this browser login. */
  lifetime: object;
  previousExit?: PreviousServiceExit;
}>;
export type Session = BrowserSession | NativeUiSession;
export type SessionEnd = 'expired' | 'service-unreachable' | 'logged_out';

let current: Session | null = null;
let stopNativeObservation: (() => void) | null = null;
let browserSignOut: BroadcastChannel | undefined;
let browserOpenedAt = 0;

export function browserSignOutStartedAt(): number {
  return Date.now();
}

export function confirmBrowserSignOut(startedAt: number): void {
  browserSignOut?.postMessage({ kind: 'signed_out', startedAt });
  dropSession('logged_out');
}

function observeBrowserSignOut(): void {
  if (browserSignOut || typeof window === 'undefined' || !window.BroadcastChannel) return;
  browserSignOut = new window.BroadcastChannel('airk-browser-sign-out');
  browserSignOut.onmessage = ({ data }) => {
    if (current?.kind === 'browser' && data?.kind === 'signed_out'
        && typeof data.startedAt === 'number' && Number.isFinite(data.startedAt)
        && data.startedAt >= browserOpenedAt) {
      dropSession('logged_out');
    }
  };
}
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
  browserOpenedAt = Date.now();
  observeBrowserSignOut();
  publish(Object.freeze({ kind: 'browser', space, serviceInstance, lifetime: {}, ...(previousExit && { previousExit }) }));
}

/** Move the project view within this tab's existing browser session. */
export function selectBrowserProject(space: string): boolean {
  if (current?.kind !== 'browser' || current.space === 'service' || space === 'service') return false;
  if (current.space !== space) publish(Object.freeze({ ...current, space }));
  return true;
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
