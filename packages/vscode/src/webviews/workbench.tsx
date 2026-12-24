// SPDX-License-Identifier: Apache-2.0
// The shared Workbench in the side bar. This file is its host in VS Code: it
// carries reads to the window session and opens originals in the editor.
import { h, render, type JSX } from 'preact';
import { useEffect, useRef } from 'preact/hooks';
import { pathOf, topicPath } from '../../../admin/src/address';
import { call, callReviewed, reviewOf } from '../../../admin/src/api';
import { createBrowserEvidenceHost } from '../../../admin/src/evidenceHost';
import { setPageHost } from '../../../admin/src/pageHost';
import { currentSession } from '../../../admin/src/session';
import type { EvidenceHost, HostReply, OpenOutcome, Opening, ScopeList, Tab } from '../../../ui/src/evidence/host';
import { mountWorkbench, type WorkbenchHandle } from '../../../ui/src/evidence/mount';
import type { ElementFactory } from '../../../ui/src/evidence/view';
import type { EvidenceOperation, EvidenceReadReply, EvidenceReadRequest } from '../../../ui/src/evidence/wire';
import { withdraws, type ActiveFile, type Ask, type ShownEvidence, type WorkbenchRequest } from '../views/protocol';
import { AppearanceMenu, followTheme } from './appearance';
import { activeSourceOf, openingFor } from './mapChange';
import { editorPages } from './pages';
import { ActionMenu, Away, ServiceStep, useConnection, useWindow } from './parts';
import { act, app, ask, connected, followService, forgetService, initial, keep, kept, onCommand, onConnection, onWindowState, ready } from './port';
import './workbench.css';

const pause = (milliseconds: number, signal: AbortSignal): Promise<void> => new Promise(done => {
  if (signal.aborted) { done(); return; }
  const finish = () => { clearTimeout(timer); signal.removeEventListener('abort', finish); done(); };
  const timer = setTimeout(finish, milliseconds);
  signal.addEventListener('abort', finish);
});
/** Refusals that pass in a moment, and how often the same read is sent again, as in the browser. */
const BUSY = new Set(['publication_busy', 'selection_busy']), MOST_REPEATS = 5;
type Relayed<T> = HostReply<T> | { kind: 'restarted' };
/** One evidence read. While the service is busy for a moment it is sent again, unchanged, after the wait that the service names. */
async function relay<T>(question: Ask, signal: AbortSignal): Promise<HostReply<T>> {
  const own = access;
  for (let repeats = 0; ; repeats++) {
    const reply = await ask<Relayed<T>>(question, signal);
    if (own !== access) return { kind: 'signed_out' };
    if (signal.aborted) return { kind: 'cancelled' };
    if (reply === null) return { kind: 'unreachable' };
    if (reply.kind === 'restarted') { restart(); return { kind: 'signed_out' }; }
    // The shared page then removes its evidence and says why.
    if (withdraws(reply)) revoke();
    if (reply.kind !== 'refused' || !reply.retryable || !BUSY.has(reply.code) || reply.retryAfterMs === undefined || repeats === MOST_REPEATS) return reply;
    await pause(reply.retryAfterMs, signal);
    if (own !== access) return { kind: 'signed_out' };
    if (signal.aborted) return { kind: 'cancelled' };
  }
}
/** The user's access to one service process. A reply that belongs to an earlier one is nobody's. */
let access = {};
/** The folders that the page knows, and the file of the active editor. */
let folders: ScopeList | null = null, active: ActiveFile | null = null;
/** The question behind each list on the page and the publications that answered it, and the tab that the user sees. */
let shown: Partial<Record<EvidenceOperation['op'], ShownEvidence>> = {}, tab: Tab = 'overview';
const QUESTIONS: Record<Tab, EvidenceOperation['op']> = { overview: 'overview', find: 'search', map: 'map' };
/** What began under this access does nothing any more. */
function revoke(): void { access = {}; folders = null; shown = {}; }
/** Another process, or a window that may not run AIRK: the page starts again without its evidence. */
function end(): void { revoke(); usable = false; ended = true; workbench?.endSession(); }
/** The service was replaced. The evidence goes at once, and the window finds the new process after that. */
function restart(): void { end(); forgetService(); }

/** Folders, groups and refresh go through the Admin session, as in the browser. */
function editorHost(): EvidenceHost {
  let preferences = initial.preferences;
  // A stopped service gives no answer. Only another service, or none that this window may use, ends the access.
  const reach: typeof call = async (operation, body, signal) => {
    const reply = connected().open ? await call(operation, body, signal) : null;
    return reply === null || reply.kind === 'no_session' ? { kind: 'transport', status: null, message: '' } : reply;
  };
  const shared = createBrowserEvidenceHost({
    call: reach, reviewOf, applyReviewed: (operation, method, review) => callReviewed(operation, method, review), session: () => access,
    go: path => act({ kind: 'admin', path }), kept: { load: () => kept(), save: keep, clear: () => keep(null) }, lasting: { getItem: () => null, setItem: () => {} },
    copy: async (text, signal) => await ask<boolean>({ kind: 'copy', text }, signal) === true,
    wait: pause, shell: /Windows/i.test(navigator.userAgent) ? 'powershell' : 'posix',
  });
  /** Folders, groups and refresh can end the access too. The reply goes on as it is, because a change keeps its outcome. */
  const told = async <T,>(request: Promise<HostReply<T>>): Promise<HostReply<T>> => {
    const own = access, reply = await request;
    if (own === access && withdraws(reply)) revoke();
    return reply;
  };
  return {
    ...shared,
    kind: 'editor',
    saveGroup: (draft, signal) => told(shared.saveGroup(draft, signal)),
    refresh: (folderIds, watch) => told(shared.refresh(folderIds, watch)),
    async read(request, signal) {
      const reply = await relay<EvidenceReadReply>({ kind: 'evidence', request }, signal);
      if (reply.kind === 'ok') note(request, reply.value);
      return reply;
    },
    tree: (request, signal) => relay({ kind: 'tree', request }, signal),
    expression: (request, signal) => relay({ kind: 'expression', request }, signal),
    async scopes(signal) {
      const own = access, reply = await shared.scopes(signal);
      if (own !== access) return { kind: 'signed_out' };
      if (withdraws(reply)) revoke();
      if (reply.kind === 'ok') folders = reply.value;
      return reply;
    },
    async openOriginal({ at, location }, signal) {
      const own = access, from = shown[QUESTIONS[tab]], ended: OpenOutcome = { opened: false, reason: 'AIRK no longer shows this source.' };
      if (from === undefined) return ended;
      const outcome = await ask<OpenOutcome & { access?: 'withdrawn' | 'restarted' }>({ kind: 'open-original', at, location, shown: from }, signal);
      if (own !== access) return ended;
      if (outcome?.access === 'restarted') restart();
      // The page reads its folders and its question again, and says what it may still show.
      if (outcome?.access === 'withdrawn') { revoke(); workbench?.resume(); }
      return outcome ?? { opened: false, reason: 'VS Code did not answer.' };
    },
    saveState(state) { tab = state.tab; shared.saveState(state); },
    clearState() { folders = null; shared.clearState(); },
    loadPreferences: () => preferences,
    savePreferences: next => { preferences = next; act({ kind: 'preferences', value: next }); },
    activeSource: () => activeSourceOf(active, folders),
  };
}
/** A later page, a preview and a briefing answer inside a list that is noted already. */
function note({ base, locations, operation, continuation }: EvidenceReadRequest, { context }: EvidenceReadReply): void {
  if (operation.op !== 'read' && continuation === undefined && !(operation.op === 'overview' && operation.input.brief)) shown[operation.op] = { base, locations, context };
}

/** `usable`: the page showed the Workbench since the access began, so it stays under the banner while AIRK is away.
 * `ended`: the access ended, so the page reads its question again when it has the next one. */
let workbench: WorkbenchHandle | null = null, waiting: WorkbenchRequest | null = null, asked = 0, visible = true, usable = false, ended = false;
async function open(request: WorkbenchRequest, host: EvidenceHost): Promise<void> {
  const own = ++asked, begun = access, scopes = request.kind === 'source' ? await host.scopes(new AbortController().signal) : null;
  // The page did not ask for this list, so it does not know that its access is over. One read of its own tells it.
  if (scopes && withdraws(scopes) && !ended) workbench?.resume();
  const opening = request.kind === 'opening' ? request.opening as Opening : openingFor(request.source, scopes!);
  // A later question replaces one that still looks for its folder. A question under an earlier access ends with it.
  if (own === asked && begun === access) workbench?.open(opening);
}

/** Tells the views when they are out of sight and when the access ended. Whoever returns has to prove the access again. */
function watch(workbench: WorkbenchHandle, host: EvidenceHost): void {
  let service = currentSession()?.serviceInstance;
  onCommand(command => {
    if (command.type === 'open') void open(command.request, host);
    else if (command.type === 'hidden') workbench.suspend('hidden');
    else if (command.type === 'shown') workbench.resume();
    else if (command.type === 'changed') workbench.scopesChanged();
    else if (command.type === 'restarted') restart();
  });
  /** A session that ends and opens again on the same process takes nothing away. Another process does. */
  const follow = (next: string | null | undefined) => { if (next && next !== service) { service = next; end(); } };
  onConnection(now => {
    // The page says when its last check was, for as long as the banner says that AIRK does not answer.
    workbench.serviceAway(!now.open);
    if (!now.open) return;
    follow(currentSession()?.serviceInstance);
    usable = true;
    // The same process still stands behind what the page shows. Only the folders can have changed.
    if (!ended) { workbench.scopesChanged(); return; }
    ended = false;
    if (visible) workbench.resume();
  });
  onWindowState(({ service: now }) => { if (now.kind === 'gated') end(); else if (now.kind === 'ready') follow(now.instance); });
  window.addEventListener('pagehide', () => workbench.suspend('leaving'));
  // The view can be hidden before AIRK answered for the first time.
  if (!visible) workbench.suspend('hidden');
}

function WorkbenchHeader(): JSX.Element {
  const open = (path: string) => act({ kind: 'admin', path });
  return <header class="workbench-header">
    <strong>AIRK Workbench</strong>
    <AppearanceMenu button />
    <ActionMenu label="More actions" items={[
      { label: 'Open Admin', run: () => open(pathOf('folders')) },
      { label: 'Open Help', run: () => open(pathOf('help')) },
      { label: 'Report a problem', run: () => open(topicPath('report-a-problem')) },
      { label: 'Join the community', run: () => open(topicPath('join-the-community')) },
      { label: 'Show Log', run: () => act({ kind: 'setup-log' }) },
    ]}><span aria-hidden="true">•••</span></ActionMenu>
  </header>;
}

function Panel(): JSX.Element {
  const root = useRef<HTMLDivElement>(null), connection = useConnection();
  useWindow();
  if (connection.open) usable = true;
  useEffect(() => {
    if (!connection.open || workbench) return;
    const host = editorHost(), first = waiting;
    waiting = null;
    workbench = mountWorkbench(root.current!, host, { h: h as unknown as ElementFactory<JSX.Element>, render }, { opening: first?.kind === 'opening' ? first.opening as Opening : null });
    if (first?.kind === 'source') void open(first, host);
    watch(workbench, host);
  }, [connection.open]);
  return <>
    <WorkbenchHeader />
    {!connection.open && (usable ? <Away /> : <main><ServiceStep compact /></main>)}
    <div class="workbench-page" ref={root} hidden={!usable} />
  </>;
}

followTheme();
setPageHost(editorPages);
onCommand(command => {
  if (command.type === 'active') active = command.file;
  else if (command.type === 'hidden' || command.type === 'shown') visible = command.type === 'shown';
  else if (command.type === 'open' && !workbench) waiting = command.request;
});
followService();
render(<Panel />, app);
ready();
