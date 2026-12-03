// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { callProject } from './api';
import { browserPath, PICKER, type BrowserRoute } from './browserRoutes';
import { describeProject, type ProjectSpace } from './projectSpace';
import { ProjectRecords } from './ProjectRecords';
import type { KnownSpace } from './recordBrowser';
import { WorkbenchSearchScreen } from './WorkbenchSearchScreen';
import { AgentSettings } from './settings';
import { BundledHelp } from './bundledHelp';
import { IndexLibrary } from './indexLibrary';
import { PageVisible } from './pageVisibility';
import { fields } from '../../ui/src/workbench/search';

function AgentChat(props: { project: string }): JSX.Element {
  const [state, setState] = useState<'checking' | 'missing' | 'connected' | 'unavailable'>('checking');
  const [reload, setReload] = useState(0);
  useEffect(() => {
    let live = true;
    setState('checking');
    void callProject(props.project, 'workbench.capabilities', {}).then(reply => {
      if (!live) return;
      if (reply.kind === 'ok' && fields(reply.envelope.result).status === 'capabilities') setState('connected');
      else if (reply.kind === 'failed' && reply.envelope.error.code === 'workbench_helper_unavailable') setState('missing');
      else setState('unavailable');
    });
    return () => { live = false; };
  }, [props.project, reload]);

  return <section aria-labelledby="project-chat">
    <h1 id="project-chat">Agent chat</h1>
    {state === 'checking' ? <p role="status">Checking for a project helper…</p> : null}
    {state === 'missing' ? <p role="status">Start the Workbench helper for this project with <code>{'airkctl workbench open --project ' + props.project}</code>.</p> : null}
    {state === 'connected' ? <p role="status">The Workbench helper is connected. Use the CLI or VS Code to send a turn.</p> : null}
    {state === 'unavailable' ? <p role="status">The service could not confirm this project's helper.</p> : null}
    {state !== 'checking' ? <button type="button" class="secondary" onClick={() => setReload(n => n + 1)}>Check helper</button> : null}
  </section>;
}

async function locationStamps(project: KnownSpace) {
  const result: Record<string, string> = {};
  for (const member of project.members) for (const root of member.roots) {
    if (root.missing) continue;
    const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(root.path));
    result[root.id] = Array.from(new Uint8Array(digest), byte => byte.toString(16).padStart(2, '0')).join('');
  }
  return result;
}

export function BrowserProjectPage(props: { route: BrowserRoute }): JSX.Element {
  const { route } = props;
  const [observation, setObservation] = useState<ProjectSpace>();
  const [problem, setProblem] = useState('');
  const [changed, setChanged] = useState(false);
  const [reload, setReload] = useState(0);
  const [help, setHelp] = useState({ params: new URLSearchParams(), seq: 0 });
  const sequence = useRef(0);
  const [setup, setSetup] = useState<{ params: URLSearchParams; seq: number }>();
  useEffect(() => {
    let live = true;
    setProblem('');
    setChanged(false);
    void describeProject(route.space).then(async project => {
      if (!live) return;
      setObservation(project);
      if (project.state === 'not_found') return;
      try {
        const next = await locationStamps(project);
        if (!live) return;
        const key = 'airk.browser.locations.' + project.id;
        const previous = fields(JSON.parse(localStorage.getItem(key) ?? '{}'));
        setChanged(Object.entries(next).some(([id, digest]) => typeof previous[id] === 'string' && previous[id] !== digest));
        localStorage.setItem(key, JSON.stringify(next));
      } catch { /* Current locations remain available when preferences cannot be read. */ }
    }, error => {
      if (live) {
        setProblem(error instanceof Error ? error.message : 'This project could not be loaded.');
        setObservation(undefined);
      }
    });
    return () => { live = false; };
  }, [route.space, reload]);

  useEffect(() => {
    const restore = (event: PageTransitionEvent) => { if (event.persisted) setReload(n => n + 1); };
    window.addEventListener('pageshow', restore);
    return () => window.removeEventListener('pageshow', restore);
  }, []);

  const space = route.space;
  const project = observation?.state !== 'not_found' ? observation : undefined;
  const manage = (view: 'overview' | 'agent-settings') => browserPath({ space, area: 'manage', view });
  const search = browserPath({ space, area: 'workbench', view: 'search' });
  const records = browserPath({ space, area: 'workbench', view: 'records' });
  const chat = browserPath({ space, area: 'workbench', view: 'compose' });
  const showSearch = route.view === 'search', showRecords = route.view === 'records';
  const noScope = project?.state === 'unindexed' || project?.revision === null;
  const chooseIndex = (root?: string) => setSetup({ params: new URLSearchParams(root ? { root } : {}), seq: ++sequence.current });
  return <div class="wb-project-shell">
    <header>
      <strong>AIRK</strong>
      <a href={PICKER}>Project picker</a>
      <nav aria-label="Project navigation">
        <a href={manage('overview')} aria-current={route.view === 'overview' ? 'page' : undefined}>Project</a>
        <a href={search} aria-current={showSearch ? 'page' : undefined}>Search</a>
        <a href={records} aria-current={showRecords ? 'page' : undefined}>Records</a>
        <a href={chat} aria-current={route.view === 'compose' ? 'page' : undefined}>Agent chat</a>
        <a href={manage('agent-settings')} aria-current={route.view === 'agent-settings' ? 'page' : undefined}>Policy settings</a>
      </nav>
    </header>
    <main class="wb-search">
      {observation?.state === 'not_found' ? <section>
        <h1>Project space not found</h1>
        <p><a href={PICKER}>Choose a project space</a></p>
      </section> : null}
      {problem ? <p role="alert">{problem}</p> : !observation ? <p role="status">Loading project…</p> : null}
      {problem ? <button type="button" class="secondary" onClick={() => setReload(n => n + 1)}>Reload project</button> : null}
      {project ? <>
        <section aria-label="Project coverage" class="wb-project-coverage">
          <h2>{project.name}</h2>
          {project.state === 'unindexed' ? <p role="status">This project is unindexed.</p> : null}
          {project.state === 'partial' ? <p role="status">Partial project coverage.</p> : null}
          {changed ? <p role="status">A project folder moved. Its current location is shown below.</p> : null}
          {project.truncated ? <p>The service returned part of the project's index membership.</p> : null}
          {project.members.length ? <ul>{project.members.map(member => <li key={member.id}>
            {member.name}{member.state !== 'catalogued' ? ' · ' + member.state : ''}
            {member.roots.length ? <ul>{member.roots.map(root => <li key={root.id}>
              <code>{root.path}</code>{root.missing ? ' · Folder missing' : ''}
            </li>)}</ul> : null}
          </li>)}</ul> : null}
          <div class="wb-actions">
            <button type="button" class="secondary" onClick={() => chooseIndex()}>Open Index Library</button>
            <button type="button" class="secondary" onClick={() => setReload(n => n + 1)}>Refresh project</button>
          </div>
        </section>
        {setup ? <section aria-label="Index setup">
          <div class="wb-actions">
            <button type="button" class="secondary" onClick={() => { setSetup(undefined); setReload(n => n + 1); }}>Return to project</button>
            <a href={browserPath({ space: 'service', area: 'manage', view: 'activity' })} target="_blank" rel="noopener">Indexing activity</a>
          </div>
          <IndexLibrary params={setup.params} seq={setup.seq} onActivity={() =>
            window.open(browserPath({ space: 'service', area: 'manage', view: 'activity' }), '_blank', 'noopener')} />
        </section> : null}
        {showSearch && !noScope ? <div hidden={!!setup}><PageVisible.Provider value={!setup}>
          <WorkbenchSearchScreen project={project} onIndexFolder={chooseIndex} onIndexLibrary={chooseIndex} />
        </PageVisible.Provider></div> : null}
        {showRecords && !noScope && !setup ? <ProjectRecords project={project} bookmark={'record' in route ? route.record : undefined} /> : null}
        {(showRecords || showSearch) && noScope ? <p>Set up an index in Index Library, then refresh this project.</p> : null}
        {route.view === 'compose' && !setup ? <AgentChat project={space} /> : null}
        {route.view === 'agent-settings' && !setup ? <AgentSettings readOnly /> : null}
        {route.view === 'help' ? <BundledHelp params={help.params} seq={help.seq}
          onNavigate={params => setHelp(previous => ({ params, seq: previous.seq + 1 }))} /> : null}
        {route.area === 'manage' && !['overview', 'search', 'agent-settings', 'help'].includes(route.view) ? <p>
          <a href={browserPath({ space: 'service', area: 'manage', view: route.view })}>Open the installation-wide {route.view.replaceAll('-', ' ')} page</a>
        </p> : null}
      </> : null}
    </main>
  </div>;
}
