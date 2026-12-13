// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { browserPath, parseBrowserPath, PROJECTS, WORKBENCH_REVIEW_ANCHOR, type BrowserRoute } from './browserRoutes';
import { BrowserFeedback } from './BrowserFeedback';
import { BrowserWorkbench } from './BrowserWorkbench';
import { BrowserComposer } from './BrowserComposer';
import type { ContextItem } from '../../ui/src/workbench/composeDraft';
import { describeProject, rememberProject, type ProjectSpace } from './projectSpace';
import { ProjectRecords } from './ProjectRecords';
import type { KnownSpace } from './recordBrowser';
import { WorkbenchSearchScreen } from './WorkbenchSearchScreen';
import { AgentSettings } from './settings';
import { AgentProfiles } from './AgentProfiles';
import { AgentTrailSessions } from './AgentTrailSessions';
import { BrowserServiceHelp, browserHelpDestinations } from './browserServiceHelp';
import { IndexLibrary } from './indexLibrary';
import { folderLabels } from './folderPicker';
import { Logs } from './pages';
import { PageVisible } from './pageVisibility';
import { onSessionChange } from './session';
import { TERMS } from '../../ui/src/terms';
import { fields } from '../../ui/src/workbench/search';
import type { Destination } from '../../ui/src/workbench/shell';
import { projectDestinationPath, projectManagementPages, projectPageDestinations } from './browserProjectNavigation';
import { workbench } from './graphicalWorkbench';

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
  const [route, setRoute] = useState(props.route);
  const [context, setContext] = useState<ContextItem[]>([]);
  const main = useRef<HTMLElement>(null);
  const visitedSearch = useRef(false), visitedCompose = useRef<string | null | undefined>(null);
  const [observation, setObservation] = useState<ProjectSpace>();
  const [problem, setProblem] = useState('');
  const [changed, setChanged] = useState(false);
  const [reload, setReload] = useState(0);
  const [help, setHelp] = useState({ params: new URLSearchParams(), seq: 0 });
  const [report, setReport] = useState(false);
  const sequence = useRef(0);
  const lastScope = useRef<string>();
  useEffect(() => onSessionChange(() => {
    lastScope.current = undefined;
    setContext([]);
    setObservation(undefined);
    setReload(value => value + 1);
  }), []);
  const [setup, setSetup] = useState<{ params: URLSearchParams; seq: number }>();
  useEffect(() => {
    let live = true;
    setProblem('');
    setChanged(false);
    void describeProject(route.space).then(async project => {
      if (!live) return;
      const scope = project.state === 'not_found' ? project.id
        : JSON.stringify([project.id, project.namespace, project.revision, project.state, project.members, project.truncated]);
      if (scope !== lastScope.current) {
        lastScope.current = scope;
        setContext([]);
      }
      setObservation(project);
      if (project.state === 'not_found') return;
      rememberProject(project.id);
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

  useEffect(() => {
    const restore = () => {
      const next = parseBrowserPath(window.location.pathname);
      if (next?.space === props.route.space) { setRoute(next); setSetup(undefined); }
    };
    window.addEventListener('popstate', restore);
    return () => window.removeEventListener('popstate', restore);
  }, [props.route.space]);

  function navigate(item: Destination) {
    if (item === 'Indexes' && project) {
      chooseIndex();
      return;
    }
    const href = projectDestinationPath(route.space, item);
    const [path] = href.split('#');
    const next = parseBrowserPath(path);
    if (!next || next.space !== route.space) {
      window.location.assign(href);
      return;
    }
    if (href !== window.location.pathname + window.location.hash) window.history.pushState(null, '', href);
    setRoute(next);
    setSetup(undefined);
    main.current?.focus();
  }

  function keepExcerpt(item: ContextItem): boolean {
    if (context.length >= 128 && !context.some(row => row.key === item.key)) return false;
    setContext(previous => {
      const existing = previous.find(row => row.key === item.key);
      if (!existing) return [...previous, item];
      return previous.map(row => row === existing ? { ...row,
        evidence: { ...row.evidence, removed: false, pinned: row.evidence.pinned || item.evidence.pinned } } : row);
    });
    return true;
  }

  const space = route.space;
  const project = observation?.state !== 'not_found' ? observation : undefined;
  const showSearch = route.view === 'search', showRecords = route.view === 'records', showCompose = route.view === 'compose';
  visitedSearch.current ||= showSearch;
  if (route.area === 'workbench' && route.view === 'compose') visitedCompose.current = route.record;
  const noScope = project?.state === 'unindexed' || project?.revision === null;
  const chooseIndex = (root?: string) => setSetup({ params: new URLSearchParams(root ? { root } : {}), seq: ++sequence.current });
  const scopeNotice = project && <>{project.state === 'unindexed' ? <p role="status">This project is unindexed.</p> : null}
          {project.state === 'partial' ? <p role="status">Partial project coverage.</p> : null}
          {changed ? <p role="status">A project folder moved. Its current location is shown below.</p> : null}
          {project.truncated ? <p>The service returned part of the project's index membership.</p> : null}</>;
  const folderNames = folderLabels(project?.members.flatMap(member => member.roots.map(root => root.path)) ?? []);
  const projectCoverage = project && (<section aria-label="Project coverage" class="wk-card wb-project-coverage">
          <h2>{project.name}</h2>
          {scopeNotice}
          {project.members.length ? <ul>{project.members.map(member => <li key={member.id}>
            {member.name}{member.state !== 'catalogued' ? ' · ' + member.state : ''}
            {member.roots.length ? <ul>{member.roots.map(root => <li key={root.id}>
              {folderNames.get(root.path)}{root.missing ? ' · Folder missing' : ''}
              <details class="airk-source-path">
                <summary>Show folder path</summary>
                <p>{root.path}</p>
              </details>
            </li>)}</ul> : null}
          </li>)}</ul> : null}
          <div class="wb-actions">
            <button type="button" class="wk-primary" data-help-action="project-index-library" onClick={() => chooseIndex()}>Open Index Library</button>
            <button type="button" class="secondary" data-help-action="refresh-project" onClick={() => setReload(n => n + 1)}>Refresh project</button>
          </div>
        </section>);
  const setupView = setup ? <section class="wk-card" aria-label="Index setup">
          <div class="wb-actions">
            <button type="button" class="secondary" data-help-action="return-to-project" onClick={() => { setSetup(undefined); setReload(n => n + 1); }}>Return to project</button>
            <a href={browserPath({ space: 'service', area: 'manage', view: 'activity' })} target="_blank" rel="noopener">Indexing activity</a>
          </div>
          <IndexLibrary params={setup.params} seq={setup.seq} preferred={space}
            workbench={{ href: id => browserPath({ space: id, area: 'workbench', view: 'search' }) }} onActivity={job => {
            const activity = browserPath({ space: 'service', area: 'manage', view: 'activity' });
            window.open(activity + (job ? '#activity?' + new URLSearchParams({ job }) : ''), '_blank', 'noopener');
          }} />
        </section> : undefined;
  if (route.area === 'workbench' && project) {
    return <BrowserWorkbench key={project.id} scopeKey={lastScope.current!} notice={scopeNotice || undefined} route={route} project={project} projectTools={projectCoverage ?? undefined} items={context} onContext={keepExcerpt}
      updateItem={item=>setContext(previous=>previous.map(row=>row.key===item.key?item:row))}
      changeRoute={next=>{setSetup(undefined);setRoute(next);}} showIndexes={chooseIndex} showExistingIndex={id=>{
        if (project.members.some(member=>member.id===id)) setSetup({params:new URLSearchParams({index:id}),seq:++sequence.current});
      }} setup={setupView}/>;
  }
  const page = route.area === 'manage' ? projectManagementPages[route.view] : undefined;
  const reviewBookmark = route.area === 'workbench' && route.view === 'search' && window.location.hash === WORKBENCH_REVIEW_ANCHOR;
  const destination = page?.destination ?? (route.area === 'workbench'
    ? route.view === 'search' ? (reviewBookmark ? 'Evidence desk' : 'Search') : route.view === 'records' ? 'Local records' : 'Conversation'
    : undefined);
  const title = observation?.state === 'not_found' ? 'Project not found'
    : page?.title ?? (reviewBookmark ? 'Evidence desk' : route.view[0].toUpperCase() + route.view.slice(1).replaceAll('-', ' '));
  const unavailable = problem || observation?.state === 'not_found';
  const fallbackName = route.view === 'help' ? 'Help'
    : route.area === 'manage' ? (unavailable ? 'Project unavailable' : 'Project loading')
    : (unavailable ? 'Workspace unavailable' : 'Workspace loading');
  return <>{workbench.Shell({
    className: 'wk-theme', brandTitle: route.view === 'help' ? 'AIRK Help' : route.area === 'manage' ? 'AIRK Management' : 'AIRK Workbench', project: project?.name ?? fallbackName, title, destination, tree: [],
    destinations: reviewBookmark ? [...projectPageDestinations, 'Evidence desk'] : projectPageDestinations,
    link: item => projectDestinationPath(space, item) + (item === 'Evidence desk' ? WORKBENCH_REVIEW_ANCHOR : ''),
    onNavigate: item => { if (!reviewBookmark || item !== 'Evidence desk') navigate(item); },
    mainRef: node => { main.current = node; },
    switchProject: <><a href={PROJECTS}>{TERMS.switchProject}</a>{' '}
      <a data-help-action="help" href={browserPath({ space: 'service', area: 'manage', view: 'help' })}>Help</a></>,
    content: <>
      {route.view === 'help' ? <BrowserServiceHelp params={help.params} seq={help.seq}
        onNavigate={params => setHelp(previous => ({ params, seq: previous.seq + 1 }))}
        destinations={{ ...browserHelpDestinations(space), report: project ? { open: () => {
          setReport(true);
          requestAnimationFrame(() => document.getElementById('project-help-report')?.focus());
        } } : {
          label: 'Report a problem', instruction: 'Choose a project, then open Help and select Report a problem to prepare a draft.',
        } }}
        reportPanel={report && project ? <div id="project-help-report" tabIndex={-1}>
          <BrowserFeedback key={space} project={space} />
        </div> : undefined} /> : null}
      {route.view !== 'help' && observation?.state === 'not_found' ? <section class="wk-card">
        <p><a href={PROJECTS}>Choose a project</a></p>
      </section> : null}
      {route.view !== 'help' ? problem ? <p role="alert">{problem}</p> : !observation ? <p role="status">Loading project…</p> : null : null}
      {route.view !== 'help' && problem ? <button type="button" class="secondary" onClick={() => setReload(n => n + 1)}>Reload project</button> : null}
      {project ? <>
        {route.view !== 'help' ? projectCoverage : null}
        {route.view !== 'help' ? setupView : null}
        {visitedSearch.current && !noScope ? <div hidden={!showSearch || !!setup}><PageVisible.Provider value={showSearch && !setup}>
          <WorkbenchSearchScreen project={project} onIndexFolder={chooseIndex} onIndexLibrary={chooseIndex} onChatContext={keepExcerpt} />
        </PageVisible.Provider></div> : null}
        {showRecords && !noScope && !setup ? <ProjectRecords project={project} items={context} bookmark={'record' in route ? route.record : undefined} /> : null}
        {(showRecords || showSearch) && noScope ? <p>Set up an index in Index Library, then refresh this project.</p> : null}
        {visitedCompose.current !== null ? <div hidden={!showCompose || !!setup}>
          <BrowserComposer key={visitedCompose.current ?? 'new'} project={project} conversationId={visitedCompose.current}
            visible={showCompose && !setup} items={context} onContext={item =>
              setContext(previous => previous.map(row => row.key === item.key ? item : row))} />
        </div> : null}
        {route.view === 'logs' && !setup ? <Logs key={space + ':' + project.namespace + ':' + project.revision} project={project} /> : null}
        {route.view === 'agents' && !setup ? <AgentTrailSessions project={project} /> : null}
        {route.view === 'agent-settings' && !setup ? <><AgentProfiles project={space} /><AgentSettings readOnly /></> : null}
        {route.area === 'manage' && !['overview', 'search', 'agents', 'agent-settings', 'help', 'logs'].includes(route.view) ? <p>
          <a href={browserPath({ space: 'service', area: 'manage', view: route.view })}>Open the installation-wide {route.view.replaceAll('-', ' ')} page</a>
        </p> : null}
      </> : null}
    </>,
  })}</>;
}
