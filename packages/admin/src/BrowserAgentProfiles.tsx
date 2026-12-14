// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { callProject } from './api';
import { listProjects, type KnownProject } from './projectSpace';
import { browserPath } from './browserRoutes';
import { composerApi } from './composerApi';

export function AdminAgentProfiles({ onAgents }: { onAgents(): void }): JSX.Element {
  const [projects, setProjects] = useState<KnownProject[]>([]);
  const [project, setProject] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(true);
  const [helper, setHelper] = useState<'idle' | 'checking' | 'available' | 'unavailable'>('idle');
  const [copyNotice, setCopyNotice] = useState('');
  const sequence = useRef(0);
  async function loadProjects() {
    const ticket = ++sequence.current;
    setBusy(true);
    setError('');
    try {
      const known = await listProjects(() => {
        if (ticket !== sequence.current) throw Error('The project catalog changed.');
      });
      if (ticket !== sequence.current) return;
      setProjects(known);
      setError(known.length ? '' : 'No projects are available.');
    } catch {
      if (ticket !== sequence.current) return;
      setError('AIRK could not load projects. Check the service and try again.');
    } finally { if (ticket === sequence.current) setBusy(false); }
  }
  useEffect(() => { void loadProjects(); return () => { sequence.current++; }; }, []);
  async function checkHelper(id: string) {
    if (!id) return;
    const ticket = ++sequence.current;
    setHelper('checking');
    setError('');
    setCopyNotice('');
    try {
      const value = await composerApi(id, callProject).capabilities();
      if (ticket !== sequence.current) return;
      setHelper(value ? 'available' : 'unavailable');
    } catch {
      if (ticket !== sequence.current) return;
      setHelper('unavailable');
      setError('AIRK could not check whether Workbench was running. Check the terminal and try again.');
    }
  }
  const chooseProject = (id: string) => {
    sequence.current++;
    setProject(id);
    setHelper('idle');
    setCopyNotice('');
    setError('');
    if (id) void checkHelper(id);
  };
  const command = project ? `airk workbench --web --project ${project}` : '';
  const copyCommand = async () => {
    const ticket = sequence.current;
    let notice: string;
    try {
      await navigator.clipboard.writeText(command);
      notice = 'Command copied.';
    } catch {
      notice = 'Copy failed. Select and copy the command.';
    }
    if (ticket === sequence.current) setCopyNotice(notice);
  };
  return <section class="panel" aria-label="Agent profiles">
    <button type="button" class="secondary" onClick={onAgents}>Back to Agents</button>
    <p>Choose a project to inspect or change its agent profiles through Workbench.</p>
    {busy ? <p role="status">Loading projects…</p> : null}
    {!busy && projects.length > 0 && <label class="field">Project space<select value={project}
      onChange={event => chooseProject(event.currentTarget.value)}>
      <option value="">Choose a project</option>
      {projects.map(row => <option key={row.id} value={row.id}>{row.name}</option>)}</select></label>}
    {!busy && projects.length === 0 && <div class="actions"><button type="button" class="secondary"
      onClick={() => void loadProjects()}>Check projects again</button></div>}
    {helper === 'checking' && <p role="status">Checking Workbench…</p>}
    {helper === 'available' && project && <p>
      <a href={browserPath({ space: project, area: 'workbench', view: 'search' })}>Open Workbench</a>
    </p>}
    {helper === 'unavailable' && project && <>
      <p>Run this command in a terminal to open this project's browser Workbench.</p>
      <p><code>{command}</code></p>
      <p>Keep this terminal open while you use Workbench.</p>
      <div class="actions">
        <button type="button" onClick={() => void copyCommand()}>Copy command</button>
        <button type="button" class="secondary" onClick={() => void checkHelper(project)}>Check Workbench again</button>
      </div>
      {copyNotice && <p role="status">{copyNotice}</p>}
    </>}
    {error && <p role="status">{error}</p>}
  </section>;
}
