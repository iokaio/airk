// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { callProject } from './api';
import { recordId } from './browserRoutes';
import { body } from './operations';
import { browserResult, projectSelection } from './projectSpace';
import type { KnownSpace } from './recordBrowser';
import { searchBody } from './SearchScreen';

type Page = { rows: string[]; next?: string; scanLimited: boolean; receipt: string };

export function AgentTrailSessions({ project }: { project: KnownSpace }): JSX.Element {
  const members = project.members.filter(member => member.roots.length);
  const [index, setIndex] = useState(members[0]?.id ?? '');
  const [page, setPage] = useState<Page>();
  const [problem, setProblem] = useState('');
  const [loading, setLoading] = useState(false);
  const generation = useRef(0);

  useLayoutEffect(() => {
    setIndex(project.members.find(member => member.roots.length)?.id ?? '');
    setPage(undefined);
    setLoading(false);
    setProblem('');
    return () => { generation.current++; };
  }, [project]);

  async function list(after?: string) {
    const ticket = ++generation.current;
    setLoading(true);
    setProblem('');
    setPage(undefined);
    try {
      const selection = projectSelection(project, [index]);
      const method = body.searchCall('workbench_trail_sessions', after ? { after } : {}, 'full');
      const response = await callProject(project.id, 'search.call', { selection, method });
      const result = searchBody(browserResult(response));
      if (result.schema !== 'airk.workbench.trail-sessions/1' || result.index_id !== index
          || !Array.isArray(result.sessions) || !result.sessions.every(recordId)
          || (result.next_after !== null && !recordId(result.next_after))
          || typeof result.scan_limited !== 'boolean') throw Error('The service did not return trail sessions for this index.');
      if (ticket === generation.current) setPage({
        rows: result.sessions, next: result.next_after ?? undefined, scanLimited: result.scan_limited,
        receipt: JSON.stringify({ selection, method, response }, null, 2),
      });
    } catch (error) {
      if (ticket === generation.current) setProblem(error instanceof Error ? error.message : String(error));
    } finally {
      if (ticket === generation.current) setLoading(false);
    }
  }

  return <section class="wk-card">
    <h2>Workbench trail sessions</h2>
    <p>Use the CLI or VS Code to preview and remove Activity records for a session.</p>
    <label>Index <select value={index} disabled={loading} onChange={event => {
      setIndex(event.currentTarget.value); setPage(undefined); setProblem('');
    }}>
      {members.map(member => <option value={member.id} key={member.id}>{member.name}</option>)}
    </select></label>
    <button type="button" disabled={!index || loading} onClick={() => void list()}>List trail sessions</button>
    {problem ? <p role="alert">{problem}</p> : null}
    {page ? <>
      {page.rows.length ? <ul>{page.rows.map(session => <li key={session}><code>{session}</code></li>)}</ul>
        : <p>{page.scanLimited ? 'No visible sessions in this scan.' : 'No retained trail sessions.'}</p>}
      {page.scanLimited ? <p>The service reached the trail scan limit.</p> : null}
      {page.next ? <button type="button" onClick={() => void list(page.next)}>Next page</button> : null}
      <details><summary>Complete trail session request and result</summary><pre>{page.receipt}</pre></details>
    </> : null}
  </section>;
}
