// SPDX-License-Identifier: Apache-2.0
import { h, type JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { TrailQuery, TrailQueryResult } from '../../contracts-gen/workbench_reads';
import { AGENT_CATALOG } from '../../contracts-gen/i3.agent-catalog';
import { recordId } from '../../ui/src/workbench/disposition';
import { recordScope, type KnownSpace, type RecordRead } from './recordReads';
import { searchBody } from '../../ui/src/workbench/search';
import { renderTrailPage, shownTrailText, trailReadStatus } from '../../ui/src/workbench/runActivity';
import { recordPresentation as ui, workbenchReadProblem } from './RecordsPage';

const PAGE_SIZE = 8;
const date = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' });
type SessionRow = { id: string; started?: number; agent?: string };
type Roster = { ids: string[]; next?: string; limited: boolean };
export type RecordedSession = { index: string; id: string };

export async function readRecordedTrail(project: KnownSpace, { index, id }: RecordedSession,
  options: Pick<TrailQuery, 'cursor' | 'limit' | 'kinds'>, read: RecordRead) {
  const indexes = project.members.filter(member => member.roots.length).map(member => member.id).sort();
  if (!indexes.includes(index) || !recordId(id)) throw Error('Choose a recorded session in this project.');
  const query: TrailQuery = { session: id, recording_index: index, capture: 'outline', ...options };
  const { request, response } = await read(project, indexes, 'trail_query', query);
  const packet = searchBody(response);
  if (packet.schema !== 'airk.workbench.trail-query/1' || !packet.result || typeof packet.result !== 'object') {
    throw Error('The service did not return activity for this session.');
  }
  const trail = packet as unknown as TrailQueryResult;
  if ('status' in trail.result && ((trail.result.session_id !== id && !(trail.result.session_id === null && trail.result.status === 'no_session')) || trail.result.index_id !== index
    || !Array.isArray(trail.result.events) || (trail.result.next_cursor !== null && typeof trail.result.next_cursor !== 'string'))) {
    throw Error('The service returned activity for a different session.');
  }
  return { request, response, trail };
}

async function readSessions(project: KnownSpace, index: string, after: string | undefined, read: RecordRead): Promise<Roster> {
  const { response } = await read(project, [index], 'workbench_trail_sessions', after ? { after } : {});
  const packet = searchBody(response);
  if (packet.schema !== 'airk.workbench.trail-sessions/1' || packet.index_id !== index || !Array.isArray(packet.sessions)
    || !packet.sessions.every(recordId) || (packet.next_after !== null && (!recordId(packet.next_after) || packet.next_after === after))
    || typeof packet.scan_limited !== 'boolean') throw Error('The service did not return sessions for this folder.');
  return { ids: packet.sessions, next: packet.next_after ?? undefined, limited: packet.scan_limited };
}

const eventRow = (id: string, outcome: TrailQueryResult['result']): SessionRow => {
  const first = 'status' in outcome ? outcome.events[0]?.row : undefined;
  const timestamp = first?.observed_at_ms;
  const client = first?.witness?.client;
  const agent = AGENT_CATALOG.windows.find(entry => entry.id === client || entry.aliases.some(alias => alias === client));
  return { id, started: typeof timestamp === 'number' && Number.isSafeInteger(timestamp) && timestamp > 0 && timestamp <= 8.64e15
    ? timestamp : undefined, agent: agent?.display_name };
};

export function RecordedActivity({ project, chooseSession, visible = true, paused = false, readTool, identity = () => undefined, problem = workbenchReadProblem }: {
  project: KnownSpace; chooseSession?: (session: RecordedSession) => void; visible?: boolean; paused?: boolean; readTool: RecordRead; identity?: () => unknown; problem?: typeof workbenchReadProblem;
}): JSX.Element {
  const members = project.members.filter(member => member.roots.length);
  const [folder, setFolder] = useState('');
  const index = members.some(member => member.id === folder) ? folder : members[0]?.id ?? '';
  const [selectedRun, setSelected] = useState('');
  const [readProblem, setReadProblem] = useState('');
  const [pending, setPending] = useState(false);
  const [retainedObservations, setObservations] = useState<Awaited<ReturnType<typeof readRecordedTrail>>[]>([]);
  const [retainedRoster, setRoster] = useState<Roster>();
  const [shown, setShown] = useState(PAGE_SIZE);
  const [annotations, setAnnotations] = useState<Record<string, SessionRow>>({});
  const [listProblem, setListProblem] = useState<{message: string; after?: string}>();
  const [listing, setListing] = useState(false);
  const generation = useRef(0), rosterGeneration = useRef(0), reading = useRef<string>(), listingNow = useRef(false);
  const loaded = useRef('');
  const scope = JSON.stringify([recordScope(project), index]);
  const activeScope = useRef('');
  const admits = activeScope.current === scope;
  const selected = admits ? selectedRun : '';
  const observations = admits ? retainedObservations : [];
  const roster = admits ? retainedRoster : undefined;
  const pendingAnnotations = useRef(new Map<string, Promise<SessionRow>>());
  const copyTicket = useRef(0);
  const [copyNotice, setCopyNotice] = useState('');
  const [manualCopy, setManualCopy] = useState('');
  useLayoutEffect(() => {
    setCopyNotice(''); setManualCopy('');
    return () => { copyTicket.current++; };
  }, [scope, visible, observations]);
  async function copyEvents() {
    const ticket = ++copyTicket.current, session = identity();
    const current = () => ticket === copyTicket.current && session === identity();
    const { count, text } = shownTrailText(combined ? [combined] : []);
    if (!visible || !count) return;
    setCopyNotice(''); setManualCopy('');
    try {
      await navigator.clipboard.writeText(text);
      if (current()) setCopyNotice('Copied ' + count + (count === 1 ? ' shown event.' : ' shown events.'));
    } catch {
      if (current()) { setCopyNotice('Could not copy automatically. Copy the shown results below.'); setManualCopy(text); }
    }
  }

  function clearSelection() {
    generation.current++;
    reading.current = undefined;
    setSelected(''); setPending(false); setReadProblem(''); setObservations([]);
  }

  async function read(id: string, cursor?: string) {
    const key = id + '/' + (cursor ?? '');
    if (reading.current === key || !recordId(id) || !visible || paused) return;
    reading.current = key;
    const ticket = ++generation.current, session = identity();
    const current = () => ticket === generation.current && session === identity();
    if (!cursor) { setSelected(id); setObservations([]); }
    setPending(true); setReadProblem('');
    try {
      const page = await readRecordedTrail(project, { index, id }, cursor ? { cursor } : {}, readTool);
      if (current()) setObservations(previous => cursor ? [...previous, page] : [page]);
    } catch (error) {
      if (current()) setReadProblem(problem(error, 'reading recorded activity'));
    } finally {
      if (current()) { reading.current = undefined; setPending(false); }
    }
  }

  async function annotate(ids: readonly string[], current: () => boolean) {
    for (const id of ids) {
      if (!current()) return;
      const key = scope + '/' + id;
      let read = pendingAnnotations.current.get(key);
      if (!read) {
        read = readRecordedTrail(project, { index, id }, { limit: 1 }, readTool)
          .then(observed => eventRow(id, observed.trail.result), () => ({ id }))
          .finally(() => pendingAnnotations.current.delete(key));
        pendingAnnotations.current.set(key, read);
      }
      const row = await read;
      if (current()) setAnnotations(previous => ({ ...previous, [id]: row }));
    }
  }

  async function list(after?: string) {
    if (!index || listingNow.current || !visible || paused) return;
    listingNow.current = true;
    const ticket = ++rosterGeneration.current, session = identity();
    const current = () => ticket === rosterGeneration.current && session === identity();
    setListing(true);
    setListProblem(undefined);
    try {
      const result = await readSessions(project, index, after, readTool);
      if (!current()) return;
      const prior = after ? roster?.ids ?? [] : [];
      const ids = [...new Set([...prior, ...result.ids])];
      const size = after ? shown + PAGE_SIZE : PAGE_SIZE;
      loaded.current = scope;
      setRoster({ ...result, ids, limited: result.limited || (after !== undefined && roster?.limited === true) });
      setShown(size);
    } catch (error) {
      if (current()) setListProblem({ message: problem(error, 'listing recorded sessions'), after });
    } finally {
      if (current()) { listingNow.current = false; setListing(false); }
    }
  }

  useLayoutEffect(() => {
    setListing(false);
    setPending(false);
    const changed = activeScope.current !== scope;
    if (changed) {
      activeScope.current = scope;
      loaded.current = '';
      clearSelection();
      setRoster(undefined); setShown(PAGE_SIZE); setAnnotations({}); setListProblem(undefined);
    }
    if (visible && !chooseSession && loaded.current !== scope && (changed || !listProblem)) void list();
    return () => {
      generation.current++; rosterGeneration.current++;
      reading.current = undefined; listingNow.current = false;
    };
  }, [scope, visible, paused]);

  useLayoutEffect(() => {
    if (!visible || paused || !roster || loaded.current !== scope) return;
    let live = true;
    const session = identity();
    void annotate(roster.ids.slice(0, shown).filter(id => !annotations[id]), () => live && session === identity());
    return () => { live = false; };
  }, [scope, roster, shown, visible, paused]);

  const result = observations.at(-1)?.trail.result;
  const pages = observations.flatMap(({ trail }) => 'status' in trail.result ? [trail.result] : []);
  const page = pages.at(-1);
  const cursor = page === result ? page?.next_cursor : null;
  const repeated = cursor && pages.slice(0, -1).some(earlier => earlier.next_cursor === cursor);
  const unavailable = new Map(pages.flatMap(loadedPage =>
    (loadedPage.unavailable ?? []).map(row => [row.sequence, row] as const)));
  const combined = page && {
    ...page,
    status: pages.some(loadedPage => loadedPage.status === 'found') ? 'found' as const : page.status,
    events: pages.flatMap(loadedPage => loadedPage.events),
    gaps: pages.flatMap(loadedPage => loadedPage.gaps),
    unavailable: [...unavailable.values()],
    write_folder_outside_project: pages.some(loadedPage => loadedPage.write_folder_outside_project),
    next_cursor: repeated ? null : cursor ?? null,
  };
  return <section class="wb-search" aria-label={chooseSession ? 'Find a witnessed run' : 'Run activity'}>
    <h2>{chooseSession ? 'Choose a recorded session' : 'Recorded sessions'}</h2>
    <div class="wb-actions">
      <label>Folder<select value={index} onChange={event => setFolder(event.currentTarget.value)}>
        {members.map(member => <option value={member.id} key={member.id}>{member.name}</option>)}
      </select></label>
      <button type="button" disabled={!index || listing} onClick={() => void list()}>Find recorded sessions</button>
    </div>
    {listing && ui.LoadingState({ message: 'Looking for recorded sessions…' })}
    {listProblem && <p role="alert">{listProblem.message} <button type="button" onClick={() => void list(listProblem.after)}>Try again</button></p>}
    {roster ? <>
      {roster.ids.length ? ui.CompactTable({ label: 'Recorded sessions', rows: roster.ids.slice(0, shown), key: id => id, columns: [
        { label: 'Run', cell: id => <button type="button" aria-pressed={selected === id}
          disabled={paused} onClick={() => chooseSession ? chooseSession({ index, id }) : void read(id)}>Session {roster.ids.indexOf(id) + 1}</button> },
        { label: 'Agent', cell: id => annotations[id]?.agent ?? (annotations[id] ? 'Agent unavailable' : 'Checking…') },
        { label: 'Folder', cell: () => members.find(member => member.id === index)?.name ?? '' },
        { label: 'Started', cell: id => {
          const row = annotations[id];
          return row?.started ? date.format(row.started) : row ? 'Date unavailable' : 'Checking…';
        } },
      ] }) : ui.EmptyState({ title: 'No recorded sessions found' })}
      {roster.limited && <p>The service could only check part of this folder's recording history.</p>}
      {shown < roster.ids.length ? <button type="button" onClick={() => setShown(shown + PAGE_SIZE)}>Show more sessions</button>
        : roster.next && <button type="button" disabled={listing} onClick={() => void list(roster.next)}>Show more sessions</button>}
    </> : !listing && !listProblem && <p>{index ? 'Find recorded sessions in the selected folder.' : 'No project folders are available to read.'}</p>}
    {selected && <section class="wk-card" aria-label="Activity timeline">
      <h3>Session {roster?.ids.includes(selected) ? roster.ids.indexOf(selected) + 1 : selected}</h3>
      <button type="button" onClick={clearSelection}>Back to Activity</button>
      {pending && ui.LoadingState({ message: 'Reading recorded activity…' })}
      {readProblem && <p role="alert">{readProblem} <button type="button" disabled={pending}
        onClick={() => void read(selected, page?.next_cursor ?? undefined)}>Try again</button></p>}
      {result && <p role="status">{trailReadStatus(result)}</p>}
      {repeated && <p role="alert">AIRK repeated the continuation. Reopen the session to check its activity.</p>}
      {combined && renderTrailPage<JSX.Element>(h, combined, { pending, onMore: next => void read(selected, next) })}
      {!!combined?.events.length &&
        <button type="button" onClick={() => void copyEvents()}>Copy shown results</button>}
      {copyNotice && <p role="status">{copyNotice}</p>}
      {manualCopy && <label>Shown activity<textarea readOnly value={manualCopy} onFocus={event => event.currentTarget.select()} /></label>}
      {observations.length > 0 && ui.TechnicalDetails({ value: observations.map(({ request, response }) =>
        ({ request, response })), filename: 'airk-run-activity.json' })}
    </section>}
  </section>;
}
