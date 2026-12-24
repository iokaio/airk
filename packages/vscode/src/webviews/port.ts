// SPDX-License-Identifier: Apache-2.0
// A page's side of the messages: the state of the window, one answer for each
// question, and the Admin session that the shared pages call.
import { parseEnvelope } from '../../../admin/src/envelope';
import { adoptNativeSession, dropSession, onSessionChange } from '../../../admin/src/session';
import type { ApiResult, RetainedPreparation } from '../../../ui/src/apiPort';
import { createNativeSessionLifetime, type NativeSessionLifetime } from '../../../ui/src/nativeSessionLifetime';
import type { AdminUiObservation, AdminUiRequest } from '../adminUiContract';
import type { Action, Ask, HostMessage, InitialPage, ViewMessage, ViewState } from '../views/protocol';

type Editor = { postMessage(message: ViewMessage): void; getState(): unknown; setState(value: unknown): void };
declare function acquireVsCodeApi(): Editor;

const editor = acquireVsCodeApi();
export const app = document.getElementById('app')!;
export const initial = JSON.parse(app.dataset.initial!) as InitialPage;
delete app.dataset.initial;

/** What this view keeps while VS Code unloads it. It never holds evidence. */
export const kept = <T>(): T | null => (editor.getState() ?? null) as T | null;
export const keep = (value: unknown): void => editor.setState(value);

let state = initial.state;
const watchers = new Set<(state: ViewState) => void>();
export const windowState = (): ViewState => state;
export function onWindowState(listener: (state: ViewState) => void): () => void {
  watchers.add(listener);
  return () => { watchers.delete(listener); };
}
export function setWindowState(next: ViewState): void {
  state = next;
  for (const watcher of [...watchers]) watcher(next);
}

export type Command = Exclude<HostMessage, { type: 'state' | 'answer' | 'admin-result' }>;
const listeners = new Set<(command: Command) => void>();
/** A component subscribes in a layout effect. A later effect runs after `ready`, and misses a command that waited for the page. */
export function onCommand(listener: (command: Command) => void): () => void {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}
export const act = (action: Action): void => editor.postMessage({ type: 'do', action });

const questions = new Map<number, (value: unknown) => void>();
let asked = 0;
/** Null when the window could not answer, or when `signal` ended the question. */
export function ask<T>(question: Ask, signal?: AbortSignal): Promise<T | null> {
  if (signal?.aborted) return Promise.resolve(null);
  const id = ++asked;
  return new Promise(done => {
    const settle = (value: unknown) => {
      if (!questions.delete(id)) return;
      signal?.removeEventListener('abort', cancel);
      done((value ?? null) as T | null);
    };
    const cancel = () => { editor.postMessage({ type: 'cancel', id }); settle(null); };
    questions.set(id, settle);
    signal?.addEventListener('abort', cancel);
    editor.postMessage({ type: 'ask', id, ask: question });
  });
}

const calls = new Map<string, (result: unknown) => void>();
let called = 0;
/** The window ends an Admin call after 120 seconds. */
const CALL_MS = 125_000, EPOCH = 1;
type AdminPart = { type: 'admin.session' } | Pick<Extract<AdminUiRequest, { type: 'admin.call' }>, 'type' | 'operation' | 'payload'>;
function admin<T>(part: AdminPart): Promise<T | null> {
  const requestId = `page-${++called}`;
  return new Promise(done => {
    const settle = (result: unknown) => { clearTimeout(timer); calls.delete(requestId); done((result ?? null) as T | null); };
    const timer = setTimeout(() => settle(null), CALL_MS);
    calls.set(requestId, settle);
    editor.postMessage({ ...part, v: 1, epoch: EPOCH, requestId } as AdminUiRequest);
  });
}

window.addEventListener('message', ({ data }: MessageEvent<HostMessage>) => {
  switch (data?.type) {
    case 'state': setWindowState(data.state); return;
    case 'answer': questions.get(data.id)?.(data.value); return;
    case 'admin-result': calls.get(data.requestId)?.(data.result); return;
    case undefined: return;
    default: for (const listener of [...listeners]) listener(data);
  }
});
/** The page listens, so the window can send what waits for it. */
export const ready = (): void => editor.postMessage({ type: 'ready' });

// ---- The Admin session ----
/** `turn` counts the sessions, so a page reads again after a break. */
export type Connection = { open: boolean; turn: number };
let connection: Connection = { open: false, turn: 0 }, instance: string | undefined, lifetime: NativeSessionLifetime | null = null, attempt = 0;
const connections = new Set<(connection: Connection) => void>();
const AGAIN_MS = 2000;
export const connected = (): Connection => connection;
export function onConnection(listener: (connection: Connection) => void): () => void {
  connections.add(listener);
  return () => { connections.delete(listener); };
}
function report(open: boolean): void {
  if (!open && !connection.open) return;
  connection = { open, turn: open ? connection.turn + 1 : connection.turn };
  for (const listener of [...connections]) listener(connection);
}

async function connect(): Promise<void> {
  const service = instance, own = ++attempt;
  if (service === undefined) return;
  const opened = await admin<{ epoch?: unknown; serviceInstance?: unknown; pending?: unknown }>({ type: 'admin.session' });
  if (own !== attempt || instance !== service) return;
  if (opened?.epoch !== EPOCH || opened.serviceInstance !== service || !Array.isArray(opened.pending)) { again(own); return; }
  const owner: NativeSessionLifetime = createNativeSessionLifetime({
    kind: 'native', serviceInstance: service, preparations: opened.pending as RetainedPreparation[],
    isCurrent: () => instance === service && lifetime === owner,
    // The other views of this window use the same session. The window ends it.
    close: async () => {},
    async call(operation, body): Promise<ApiResult> {
      const answer = await admin<AdminUiObservation | { refusal: string }>({ type: 'admin.call', operation, payload: { body } });
      // The session that asked is over, so nobody waits for this answer. The page opens the next session and asks again.
      if (answer && 'refusal' in answer && answer.refusal === 'admin_ui_context_changed') { if (lifetime === owner) dropSession(); return { kind: 'no_session' }; }
      if (answer && 'refusal' in answer) return { kind: 'failed', status: 409, envelope: { schema: 'airk-admin/1', ok: false, error: { code: answer.refusal, class: 'refused', retryable: false } } };
      if (!answer || answer.epoch !== EPOCH) return { kind: 'transport', status: null, message: 'AIRK did not return a result.' };
      if ('transport' in answer.reply) return { kind: 'transport', status: answer.reply.httpStatus, message: answer.reply.message };
      return parseEnvelope(answer.reply.httpStatus, answer.reply.body);
    },
  });
  lifetime = owner;
  adoptNativeSession(owner);
  report(true);
}
function again(own: number): void {
  setTimeout(() => { if (own === attempt && instance !== undefined && !connection.open) void connect(); }, AGAIN_MS);
}
function follow({ service }: ViewState): void {
  const next = service.kind === 'ready' ? service.instance : undefined;
  if (next === instance) return;
  instance = next;
  attempt++;
  if (lifetime) { lifetime = null; dropSession(); }
  report(false);
  void connect();
}
/** Another process took the place of the service. The next state of the window names it, and a new session opens then. */
export function forgetService(): void {
  instance = undefined;
  attempt++;
  if (lifetime) { lifetime = null; dropSession(); }
  report(false);
}
/** Follows the service from now on. A new process, or a session that the service ended, opens a new one. */
export function followService(): void {
  onSessionChange(session => {
    if (session !== null || lifetime === null) return;
    lifetime = null;
    report(false);
    again(++attempt);
  });
  onWindowState(follow);
  follow(state);
}
