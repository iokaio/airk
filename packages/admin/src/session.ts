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
/** `logged_out_unsaved`: every session of the running service ended, and its record of that could not be written. */
export type SessionEnd = 'expired' | 'service-unreachable' | 'logged_out' | 'logged_out_unsaved';

let current: Session | null = null;
let stopNativeObservation: (() => void) | null = null;
let browserSignOut: BroadcastChannel | undefined;
let browserOpenedAt = 0;

/** A sign-out of all browsers was sent. Every tab, this one too, covers what it shows until the outcome is known. */
export function announceSignOut(startedAt: number): void {
  browserSignOut?.postMessage({ kind: 'sent', startedAt });
  tell('sent', true);
}
export function confirmBrowserSignOut(startedAt: number, saved = true): void {
  browserSignOut?.postMessage({ kind: 'signed_out', startedAt });
  dropSession(saved ? 'logged_out' : 'logged_out_unsaved');
}

/**
 * What the tabs of this browser tell each other. `sent`: a sign-out is under way, so what a tab shows is covered. `check`:
 * its answer was lost, so the cover stays until the service says that the session goes on. `changed`: folders, groups or
 * indexes changed.
 */
export type BrowserNews = 'sent' | 'check' | 'changed';
/** `own` marks the tab in which it happened. */
const newsListeners = new Set<(news: BrowserNews, own: boolean) => void>();
export function onBrowserNews(listener: (news: BrowserNews, own: boolean) => void): () => void {
  newsListeners.add(listener);
  return () => { newsListeners.delete(listener); };
}
const tell = (news: BrowserNews, own: boolean): void => { for (const listener of newsListeners) listener(news, own); };

/** The answer to a sign-out was lost, so nobody knows whether this session goes on. */
export function doubtBrowserSession(startedAt: number): void {
  browserSignOut?.postMessage({ kind: 'check', startedAt });
  tell('check', true);
}
export function announceChange(): void {
  browserSignOut?.postMessage({ kind: 'changed' });
}

function observeBrowserSignOut(): void {
  if (browserSignOut || typeof window === 'undefined' || !window.BroadcastChannel) return;
  browserSignOut = new window.BroadcastChannel('airk-browser-sign-out');
  browserSignOut.onmessage = ({ data }) => {
    if (current?.kind !== 'browser') return;
    if (data?.kind === 'changed') { tell('changed', false); return; }
    // A session that began after the sign-out is another one.
    if (typeof data?.startedAt !== 'number' || !Number.isFinite(data.startedAt) || data.startedAt < browserOpenedAt) return;
    if (data.kind === 'signed_out') dropSession('logged_out');
    else if (data.kind === 'sent' || data.kind === 'check') tell(data.kind, false);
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
