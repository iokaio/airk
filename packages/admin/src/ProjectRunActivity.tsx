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

export function ProjectRunActivity({ project }: { project: KnownSpace }): JSX.Element {
  const members = project.members.filter(member => member.roots.length);
  const [index, setIndex] = useState(members[0]?.id ?? '');
  const [session, setSession] = useState('');
  const [problem, setProblem] = useState('');
  const [pending, setPending] = useState(false);
  const [observation, setObservation] = useState<{
    request: unknown;
    response: unknown;
    trail?: TrailQueryResult;
  }>();
  const generation = useRef(0);
  useLayoutEffect(() => () => { generation.current++; }, []);

  async function read(cursor?: string) {
    if (pending || !recordId(session)) return;
    const ticket = ++generation.current;
    setPending(true);
    setProblem('');
    try {
      const query: TrailQuery = { session, recording_index: index, capture: 'outline', ...(cursor ? { cursor } : {}) };
      const request = { selection: projectSelection(project, members.map(member=>member.id).sort()), method: body.searchCall('trail_query', query, 'full') };
      const reply = await callProject(project.id, 'search.call', request);
      if (ticket !== generation.current) return;
      setObservation({ request, response: reply });
      const response = browserResult(reply);
      const packet = searchBody(response);
      if (packet.schema !== 'airk.workbench.trail-query/1' || !packet.result || typeof packet.result !== 'object') {
        throw Error('The service did not return an admitted trail page.');
      }
      setObservation({ request, response: reply, trail: packet as unknown as TrailQueryResult });
    } catch (error) {
      if (ticket === generation.current) setProblem(error instanceof Error ? error.message : String(error));
    } finally {
      if (ticket === generation.current) setPending(false);
    }
  }

  function resetRead() {
    generation.current++;
    setPending(false);
    setProblem('');
    setObservation(undefined);
  }

  const result = observation?.trail?.result;
  const page = result && 'status' in result ? result : undefined;
  return <section aria-label="Run activity">
    <h2>Run activity</h2>
    <form class="wb-actions" onSubmit={event => { event.preventDefault(); void read(); }}>
      <label>Recording index<select value={index} onChange={event => { setIndex(event.currentTarget.value); resetRead(); }}>
        {members.map(member => <option value={member.id} key={member.id}>{member.name}</option>)}
      </select></label>
      <label>Workbench session ID<input value={session} maxLength={32} pattern="[0-9a-f]{32}"
        onInput={event => { setSession(event.currentTarget.value); resetRead(); }} required /></label>
      <button type="submit" disabled={pending || !index || !recordId(session)}>Read trail</button>
    </form>
    {pending ? <p role="status">Reading trail…</p> : null}
    {problem ? <p role="alert">{problem}</p> : null}
    {result ? <p role="status">{trailReadStatus(result)}</p> : null}
    {page ? <>
      <p>Recording {page.recording} · Client coverage {page.client_coverage} · Capture {page.disclosed_capture.replaceAll('_', ' ')}</p>
      {page.write_folder_outside_project && <p>Write folder is outside the indexed project</p>}
      {page.unavailable?.length ? <ul aria-label="Unavailable activity">{page.unavailable.map(item=><li key={item.sequence}>Activity {item.sequence} unavailable · {item.reason.replaceAll('_',' ')}</li>)}</ul> : null}
      {page.gaps.length ? <ul aria-label="Recording gaps">{page.gaps.map(gap =>
        <li key={gap.kind}>{gap.kind.replaceAll('_', ' ')} · {gap.count ?? 'count unknown'}</li>)}</ul> : null}
      {page.events.length ? <ol aria-label="Trail observations">{page.events.map(({ row, snapshot_status }) => {
        const notice = snapshotNotice(snapshot_status);
        return <li key={row.id}>{trailEventLabel(row)} {notice && <span class="wk-badge wk-pending">{notice}</span>}</li>;
      })}</ol> : null}
      {page.next_cursor ? <button type="button" disabled={pending} onClick={() => void read(page.next_cursor ?? undefined)}>Read next trail page</button> : null}
    </> : null}
    {observation ? <details>
      <summary>Complete native input and output</summary>
      <pre class="wb-record-text">{JSON.stringify({ request: observation.request, response: observation.response }, null, 2)}</pre>
    </details> : null}
  </section>;
}
