// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { TrailQuery, TrailQueryResult } from '../../contracts-gen/workbench_reads';
import { callProject } from './api';
import { recordId } from './browserRoutes';
import { body } from './operations';
import { browserResult, projectSelection } from './projectSpace';
import type { KnownSpace } from './recordBrowser';
import { searchBody } from './SearchScreen';
import { trailEventLabel, trailReadStatus } from '../../ui/src/workbench/runActivity';
import { snapshotNotice } from '../../ui/src/workbench/disposition';
import { workbenchPresentation as ui } from './WorkbenchPresentation';

const PAGE_SIZE = 8;
const date = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' });

type Roster = { ids: string[]; next?: string; limited: boolean };
type Observation = { request: unknown; response: unknown; trail: TrailQueryResult };

export function ProjectRunActivity({ project }: { project: KnownSpace }): JSX.Element {
  const members = project.members.filter(member => member.roots.length);
  const [index, setIndex] = useState(members[0]?.id ?? '');
  const [session, setSession] = useState('');
  const [problem, setProblem] = useState('');
  const [pending, setPending] = useState(false);
  const [observation, setObservation] = useState<Observation>();
  const [roster, setRoster] = useState<Roster>();
  const [rosterOffset, setRosterOffset] = useState(0);
  const [dates, setDates] = useState<Record<string, number | null>>({});
  const [listing, setListing] = useState(false);
  const generation = useRef(0), rosterGeneration = useRef(0);
  useLayoutEffect(() => () => { generation.current++; rosterGeneration.current++; }, []);

  async function trail(id: string, options: Pick<TrailQuery, 'cursor' | 'limit'> = {}): Promise<Observation> {
    const query: TrailQuery = { session: id, recording_index: index, capture: 'outline', ...options };
    const request = { selection: projectSelection(project, members.map(member=>member.id).sort()), method: body.searchCall('trail_query', query, 'full') };
    const reply = await callProject(project.id, 'search.call', request);
    const response = browserResult(reply);
    const packet = searchBody(response);
    if (packet.schema !== 'airk.workbench.trail-query/1' || !packet.result || typeof packet.result !== 'object') {
      throw Error('The service did not return activity for this session.');
    }
    const outcome = packet as unknown as TrailQueryResult;
    if ('status' in outcome.result && (outcome.result.session_id !== id || outcome.result.index_id !== index)) {
      throw Error('The service returned activity for a different session.');
    }
    return { request, response, trail: outcome };
  }

  async function read(id: string, cursor?: string) {
    if (pending || !recordId(id)) return;
    const ticket = ++generation.current;
    if (!cursor) { setSession(id); setObservation(undefined); }
    setPending(true);
    setProblem('');
    try {
      const page = await trail(id, cursor ? { cursor } : {});
      if (ticket === generation.current) setObservation(page);
    } catch {
      if (ticket === generation.current) setProblem('Could not read this session. Select it again to retry.');
    } finally {
      if (ticket === generation.current) setPending(false);
    }
  }

  async function dateRows(ids: readonly string[], ticket: number) {
    for (const id of ids) {
      if (ticket !== rosterGeneration.current) return;
      let at: number | null = null;
      try {
        const { trail: { result } } = await trail(id, { limit: 1 });
        const timestamp = 'status' in result ? result.events[0]?.row.observed_at_ms : undefined;
        if (typeof timestamp === 'number' && Number.isSafeInteger(timestamp) && timestamp > 0 && timestamp <= 8.64e15) at = timestamp;
      } catch { /* A roster row remains selectable when its earliest timestamp is unavailable. */ }
      if (ticket === rosterGeneration.current) setDates(current => ({ ...current, [id]: at }));
    }
  }

  async function list(after?: string) {
    if (!index || listing) return;
    const ticket = ++rosterGeneration.current;
    setListing(true);
    setProblem('');
    try {
      const selection = projectSelection(project, [index]);
      const method = body.searchCall('workbench_trail_sessions', after ? { after } : {}, 'full');
      const packet = searchBody(browserResult(await callProject(project.id, 'search.call', { selection, method })));
      if (packet.schema !== 'airk.workbench.trail-sessions/1' || packet.index_id !== index || !Array.isArray(packet.sessions)
        || !packet.sessions.every(recordId) || (packet.next_after !== null && !recordId(packet.next_after))
        || typeof packet.scan_limited !== 'boolean') throw Error('The service did not return sessions for this folder.');
      if (ticket !== rosterGeneration.current) return;
      setRoster({ ids: packet.sessions, next: packet.next_after ?? undefined, limited: packet.scan_limited });
      setRosterOffset(0);
      void dateRows(packet.sessions.slice(0, PAGE_SIZE), ticket);
    } catch {
      if (ticket === rosterGeneration.current) setProblem('Could not list recorded sessions. Check the selected folder and try again.');
    } finally {
      if (ticket === rosterGeneration.current) setListing(false);
    }
  }

  const result = observation?.trail.result;
  const page = result && 'status' in result ? result : undefined;
  return <section aria-label="Run activity">
    <h2>Run activity</h2>
    <div class="wb-actions">
      <label>Folder<select value={index} onChange={event => {
        generation.current++; rosterGeneration.current++;
        setIndex(event.currentTarget.value); setSession(''); setPending(false); setListing(false);
        setProblem(''); setObservation(undefined); setRoster(undefined); setRosterOffset(0); setDates({});
      }}>
        {members.map(member => <option value={member.id} key={member.id}>{member.name}</option>)}
      </select></label>
      <button type="button" disabled={!index || listing} onClick={() => void list()}>Find recorded sessions</button>
    </div>
    {listing ? ui.LoadingState({ message: 'Looking for recorded sessions…' }) : null}
    {problem ? <p role="alert">{problem}</p> : null}
    <div class="wb-list-detail">
      {roster ? <section aria-label="Recorded sessions">
        {roster.ids.length ? ui.CompactList({ label: 'Recorded sessions', items: roster.ids.slice(rosterOffset, rosterOffset + PAGE_SIZE).map((id, position) => ({
          key: id, content: <button type="button" aria-pressed={id === session} disabled={pending} onClick={() => void read(id)}>
            Session {rosterOffset + position + 1} · {dates[id] === undefined ? 'Checking date…' : dates[id] === null
              ? 'Date unavailable' : 'First recorded activity ' + date.format(dates[id]!)}
          </button>,
        })) }) : ui.EmptyState({ title: 'No recorded sessions found' })}
        {roster.limited ? <p>The service could only check part of this folder's recording history.</p> : null}
        {rosterOffset + PAGE_SIZE < roster.ids.length ? <button type="button" onClick={() => {
          const offset = rosterOffset + PAGE_SIZE;
          setRosterOffset(offset);
          void dateRows(roster.ids.slice(offset, offset + PAGE_SIZE), ++rosterGeneration.current);
        }}>Show more sessions</button> : roster.next ? <button type="button" disabled={listing} onClick={() => void list(roster.next)}>Show more sessions</button> : null}
      </section> : !listing && !problem ? ui.EmptyState({ title: 'Choose a folder and find its recorded sessions.' }) : null}
      <section aria-label="Activity timeline">
        {pending ? ui.LoadingState({ message: 'Reading recorded activity…' }) : null}
        {result ? <p role="status">{trailReadStatus(result)}</p> : null}
        {page ? <>
          {page.write_folder_outside_project && <p>The agent worked outside the indexed project.</p>}
          {page.unavailable?.length ? <p>{page.unavailable.length === 1 ? 'One activity is' : page.unavailable.length + ' activities are'} unavailable in the selected folders.</p> : null}
          {page.gaps.length ? <p>Some activity could not be recorded. See Technical details for the affected events.</p> : null}
          {page.events.length ? <ol aria-label="Activity events">{page.events.map(({ row, snapshot_status }) => {
            const notice = snapshotNotice(snapshot_status);
            return <li key={row.id}>{trailEventLabel(row)} {notice && <span class="wk-badge wk-pending">{notice}</span>}</li>;
          })}</ol> : null}
          {page.next_cursor ? <button type="button" disabled={pending} onClick={() => void read(session, page.next_cursor ?? undefined)}>Show more activity</button> : null}
        </> : null}
        {observation ? ui.TechnicalDetails({ value: { request: observation.request, response: observation.response }, filename: 'airk-run-activity.json' }) : null}
      </section>
    </div>
  </section>;
}
