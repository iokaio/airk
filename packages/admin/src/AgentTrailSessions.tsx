// SPDX-License-Identifier: Apache-2.0
import { h, type JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { presentationComponents } from '../../ui/src/presentation';
import { createNameResolver } from '../../ui/src/nameResolver';
import { fields } from '../../ui/src/workbench/search';
import { callProject } from './api';
import { recordId } from './browserRoutes';
import { body } from './operations';
import { selectionCall } from './projectScope';
import { browserResult, projectSelection } from './projectSpace';
import type { KnownSpace } from './recordBrowser';
import { searchBody } from './searchScope';

type SessionRow = { id: string; label: string; at?: number };
type Page = { rows: SessionRow[]; next?: string; scanLimited: boolean; receipt: unknown };
const ui = presentationComponents<JSX.Element>(h);

export function AgentTrailSessions({ project, indexId, selectedSessionId, onSelect }: {
  project: KnownSpace;
  indexId?: string;
  selectedSessionId?: string;
  onSelect?(selection: { indexId: string; sessionId: string }): void;
}): JSX.Element {
  const members = project.members.filter(member => member.roots.length);
  const [selectedIndex, setIndex] = useState(members[0]?.id ?? '');
  const index = indexId ?? selectedIndex;
  const folder = members.find(member => member.id === index)?.name;
  const [page, setPage] = useState<Page>();
  const [problem, setProblem] = useState(false);
  const [loading, setLoading] = useState(false);
  const generation = useRef(0);
  const focused = useRef<HTMLButtonElement>(null);
  const names = createNameResolver((page?.rows ?? []).map(row => ({
    kind: 'session', id: row.id, name: row.label, folder, at: row.at,
  })));

  useLayoutEffect(() => {
    setIndex(project.members.find(member => member.roots.length)?.id ?? '');
    setPage(undefined);
    setLoading(false);
    setProblem(false);
    return () => { generation.current++; };
  }, [project, indexId]);

  async function list(after?: string) {
    const ticket = ++generation.current;
    const active = () => ticket === generation.current;
    setLoading(true);
    setProblem(false);
    try {
      const method = body.searchCall('workbench_trail_sessions', after ? { after } : {}, 'full');
      const { selection, reply: response } = await selectionCall(projectSelection(project, [index]), selection =>
        callProject(project.id, 'search.call', { selection, method }));
      if (!active()) return;
      const result = searchBody(browserResult(response));
      if (result.schema !== 'airk.workbench.trail-sessions/1' || result.index_id !== index
          || !Array.isArray(result.sessions) || !result.sessions.every(recordId)
          || (result.next_after !== null && !recordId(result.next_after))
          || typeof result.scan_limited !== 'boolean') throw Error('Unexpected session list');
      const prior = after ? page?.rows ?? [] : [];
      const rows = [...prior];
      const observations: unknown[] = [];
      for (const id of result.sessions) {
        if (!active()) return;
        if (rows.some(row => row.id === id)) continue;
        const ordinal = rows.length + 1;
        let at: number | undefined;
        if (observations.length < 8) {
          const read = body.searchCall('trail_query', { session: id, capture: 'outline', limit: 1 }, 'full');
          // The time is an extra. A session that this scope cannot open keeps its number.
          const observed = await selectionCall(selection, selection => callProject(project.id, 'search.call', { selection, method: read }))
            .catch(error => ({ selection, reply: undefined, refused: error instanceof Error ? error.message : String(error) }));
          if (!active()) return;
          observations.push({ method: read, ...observed });
          const { reply } = observed;
          if (reply?.kind === 'ok') {
            const trail = fields(searchBody(reply.envelope.result).result);
            const event = Array.isArray(trail.events) ? fields(fields(trail.events[0]).row) : {};
            const time = event.observed_at_ms ?? fields(event.event).observed_unix_ms;
            if (typeof time === 'number' && Number.isSafeInteger(time) && Number.isFinite(new Date(time).getTime())) at = time;
          }
        }
        rows.push({ id, at, label: at === undefined ? `Saved session ${ordinal}` : new Date(at).toLocaleString() });
      }
      if (active()) setPage({
        rows, next: result.next_after ?? undefined, scanLimited: result.scan_limited,
        receipt: { previous: after ? page?.receipt : undefined, selection, method, response, observations },
      });
    } catch {
      if (active()) setProblem(true);
    } finally {
      if (active()) setLoading(false);
    }
  }

  return <section class="wk-card">
    <h2>Saved activity sessions</h2>
    {!indexId && <label>Folder <select value={index} disabled={loading} onChange={event => {
      generation.current++;
      setIndex(event.currentTarget.value);
      setPage(undefined);
      setProblem(false);
    }}>
      {members.map(member => <option value={member.id} key={member.id}>{member.name}</option>)}
    </select></label>}
    <button ref={focused} type="button" disabled={!folder || loading} onClick={() => void list()}>Check saved sessions</button>
    {loading && ui.LoadingState({ message: 'Checking saved activity sessions…' })}
    {problem && <p role="alert">AIRK could not read saved sessions for {folder ?? 'this folder'}. Check again.</p>}
    {page && <>
      {page.rows.length ? ui.CompactList({ label: 'Saved activity sessions in ' + folder, items: page.rows.map(row => ({
        key: row.id, content: onSelect ? <button type="button" class="link" disabled={loading || problem}
          aria-pressed={row.id === selectedSessionId}
          onClick={() => onSelect({ indexId: index, sessionId: row.id })}>{names.resolve('session', row.id).label}</button>
          : names.resolve('session', row.id).label,
      })) }) : ui.EmptyState({ title: page.scanLimited ? 'No sessions in the folders checked so far' : 'No saved activity sessions' })}
      {page.scanLimited && <p>Some saved activity was outside this scan.</p>}
      {page.next && <button type="button" disabled={loading} onClick={() => void list(page.next)}>Load more</button>}
      {ui.TechnicalDetails({ filename: 'airk-activity-sessions.json', value: page.receipt })}
    </>}
  </section>;
}
