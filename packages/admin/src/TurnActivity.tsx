// SPDX-License-Identifier: Apache-2.0
// The recorded events of one turn. The trail holds the oldest events first, in pages, and grows while the agent works.
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { BrowserTurnAddress } from '../../contracts-gen/i3';
import type { TrailPage } from '../../contracts-gen/workbench_reads';
import { confirmedContext, joinTrailPages, turnActivityPage, type FrozenContext } from '../../ui/src/workbench/turnActivity';
import { callProject } from './api';
import { composerApi } from './composerApi';
import { body } from './operations';
import { onCurrentSelection } from './projectScope';
import { browserResult, composerIndexes, projectSelection } from './projectSpace';
import type { KnownSpace } from './recordBrowser';
import { searchBody } from './searchScope';
import { currentSession } from './session';

const PAGE_EVENTS = 100, MAX_PAGES = 10;
/** The agent can report many times a second. Its events are read again at most this often. */
const READ_AGAIN_MS = 5_000;
const NOT_RECORDED = 'Recording is off or unavailable in the current scope.';

type Observed = { page?: ReturnType<typeof turnActivityPage>; more?: boolean; notice?: string; sent?: string };
export type TurnActivityView = Observed & { reading: boolean; failure?: unknown; read(): void };

/** What the page sent: the packet, and the read scope of its preview. Both are gone once the folders of the project change. */
export type SentTurn = { packet?: FrozenContext; readScope?: string };

async function readTurn(project: KnownSpace, address: BrowserTurnAddress, sent: SentTurn, check: () => void): Promise<Observed> {
  const members = composerIndexes(project);
  return onCurrentSelection(projectSelection(project, members.map(member => member.id).sort()), selection =>
    readTurnAt(project, selection, address, sent, check));
}

async function readTurnAt(project: KnownSpace, selection: ReturnType<typeof projectSelection>, address: BrowserTurnAddress,
    { packet, readScope }: SentTurn, check: () => void): Promise<Observed> {
  const api = composerApi(project.id, callProject);
  const { turn } = await api.read(address, check);
  check();
  const recording = turn.recording_address, members = composerIndexes(project), sentIn = turn.receipt.read_scope_id;
  const liveScope = await api.scopeIdentity(selection);
  check();
  // The scope names the revision of the catalog, so it can be newer than the turn although the folders are the same.
  if (liveScope !== sentIn && readScope !== sentIn) throw Error('The turn belongs to a different scope.');
  if (!recording) return { sent: confirmedContext(packet, address, turn, sentIn), notice: NOT_RECORDED };
  if (!members.some(member => member.id === recording.index_id)) throw Error('Recording unavailable in the current scope.');
  const pages: TrailPage[] = [];
  let cursor: string | null = null;
  do {
    const method = body.searchCall('trail_query', { session: recording.session_id, recording_index: recording.index_id,
      capture: 'outline', limit: PAGE_EVENTS, ...(cursor ? { cursor } : {}) }, 'full');
    const response = searchBody(browserResult(await callProject(project.id, 'search.call', { selection, method })));
    check();
    if (response.schema !== 'airk.workbench.trail-query/1') throw Error('The trail read was unavailable.');
    const page = response.result as TrailPage;
    pages.push(page);
    cursor = page.next_cursor ?? null;
  } while (cursor && pages.length < MAX_PAGES);
  const page = turnActivityPage(turn, joinTrailPages(turn, pages));
  const scope = await api.scopeIdentity(selection);
  check();
  if (scope !== liveScope) throw Error('The turn scope changed.');
  const latest = (await api.read(address, check)).turn;
  check();
  if (latest.receipt.read_scope_id !== sentIn || latest.recording_address?.index_id !== recording.index_id
      || latest.recording_address?.session_id !== recording.session_id) return { notice: NOT_RECORDED };
  return { sent: confirmedContext(packet, address, latest, sentIn), page, more: cursor !== null };
}

/**
 * Reads the events when a turn starts, when its state changes (`state`) and while it reports (`progress`).
 * What was read stays in view during the next read. After a failed read only the person, or a new state, starts another.
 */
export function useTurnActivity({ project, address, sent, scope, state, progress, running }: {
  project: KnownSpace; address: BrowserTurnAddress | undefined; sent: () => SentTurn;
  scope: string; state: string; progress: number; running: boolean;
}): TurnActivityView {
  const [observed, setObserved] = useState<Observed>({});
  const [reading, setReading] = useState(false);
  const [failure, setFailure] = useState<unknown>();
  const work = useRef({ ticket: 0, reading: false, failed: false, waiting: false, timer: undefined as ReturnType<typeof setTimeout> | undefined });
  const inputs = useRef({ project, address, sent, running });
  inputs.current = { project, address, sent, running };
  const turn = address ? JSON.stringify([scope, address.owner_generation, address.conversation_id, address.click_id]) : '';

  const read = useCallback(() => {
    const row = work.current, { project, address, sent } = inputs.current;
    const ticket = ++row.ticket, session = currentSession();
    clearTimeout(row.timer);
    row.timer = undefined;
    if (!address) return;
    const current = () => row.ticket === ticket && session === currentSession();
    Object.assign(row, { reading: true, failed: false, waiting: false });
    setReading(true);
    const done = (failed: boolean) => {
      Object.assign(row, { reading: false, failed });
      setReading(false);
      if (!failed && row.waiting) again();
    };
    readTurn(project, address, sent(), () => { if (!current()) throw Error('superseded'); }).then(next => {
      if (!current()) return;
      setObserved(next);
      setFailure(undefined);
      done(false);
    }, error => {
      if (!current()) return;
      setFailure(error);
      done(true);
    });
  }, []);
  const again = useCallback(() => {
    const row = work.current;
    row.timer ??= setTimeout(() => { row.timer = undefined; read(); }, READ_AGAIN_MS);
  }, []);

  useLayoutEffect(() => { setObserved({}); setFailure(undefined); }, [turn]);
  useEffect(() => {
    read();
    return () => { work.current.ticket++; clearTimeout(work.current.timer); work.current.timer = undefined; };
  }, [turn, state]);
  useEffect(() => {
    const row = work.current;
    if (!progress || !inputs.current.running || row.failed) return;
    if (row.reading) row.waiting = true;
    else again();
  }, [progress]);
  return { ...observed, reading, failure, read };
}
