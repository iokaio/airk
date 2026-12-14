// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { pageName, WORKBENCH_DESTINATIONS, type WorkbenchDestinationId } from '../../ui/src/destinations';
import { browserPath, INDEX_LIBRARY, LOCAL_SCORING_ANCHOR, parseBrowserPath, PROJECTS, WORKBENCH_REVIEW_ANCHOR, WORKSPACE_SWITCHING_ANCHOR, type BrowserRoute } from './browserRoutes';
import { BrowserFeedback } from './BrowserFeedback';
import { BrowserWorkbench } from './BrowserWorkbench';
import type { ContextItem } from '../../ui/src/workbench/composeDraft';
import { describeProject, rememberProject, type ProjectSpace } from './projectSpace';
import type { KnownSpace } from './recordBrowser';
import { AgentSettings } from './settings';
import { AgentProfiles } from './AgentProfiles';
import { AgentTrailSessions } from './AgentTrailSessions';
import { BrowserServiceHelp, browserHelpDestinations } from './browserServiceHelp';
import { IndexLibrary } from './indexLibrary';
import { folderLabels } from './folderPicker';
import { Logs } from './pages';
import { onSessionChange } from './session';
import { TERMS } from '../../ui/src/terms';
import { fields } from '../../ui/src/workbench/search';
import { workbenchDestination, workbenchPath } from './browserProjectNavigation';
import { workbench } from './graphicalWorkbench';

const manage = (view: 'overview' | 'activity' | 'service' | 'agents') => browserPath({ space: 'service', area: 'manage', view });
/** The pages that manage the whole installation. Each opens in a new tab, so a message in progress stays here. */
const MANAGEMENT_PAGES = [
  [pageName('overview'), manage('overview')], [pageName('projects'), PROJECTS], [pageName('indexes'), INDEX_LIBRARY],
  [pageName('activity'), manage('activity')], [pageName('service'), manage('service')], [pageName('agents'), manage('agents')],
  [pageName('settings'), manage('agents') + WORKSPACE_SWITCHING_ANCHOR],
] as const;

/** An address from an earlier release opens the page that has its content now. */
function currentPage(route: BrowserRoute): BrowserRoute {
  const { space } = route;
  if (route.area === 'manage' && route.view === 'search') return { space, area: 'workbench', view: 'search' };
  if (route.area === 'workbench' && route.view === 'search' && window.location.hash === WORKBENCH_REVIEW_ANCHOR) {
    return { space, area: 'workbench', view: 'activity' };
  }
  return route;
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
  const [route, setRoute] = useState(() => currentPage(props.route));
  const [items, setItems] = useState<ContextItem[]>([]);
  const main = useRef<HTMLElement>(null);
  const [focusSearch, setFocusSearch] = useState(0);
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
    setItems([]);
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
        setItems([]);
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
        // A project that is already on view stays, with its search and the message in progress.
        setProblem(error instanceof Error ? error.message : 'This project could not be loaded.');
      }
    });
    return () => { live = false; };
  }, [route.space, reload]);

  useEffect(() => {
    const restore = (event: PageTransitionEvent) => { if (event.persisted) setReload(n => n + 1); };
    window.addEventListener('pageshow', restore);
    return () => window.removeEventListener('pageshow', restore);
  }, []);

  useLayoutEffect(() => {
    const open = () => {
      const found = parseBrowserPath(window.location.pathname);
      if (found?.space !== props.route.space) return;
      if (found.area === 'workbench' && found.view === 'search' && window.location.hash === LOCAL_SCORING_ANCHOR) {
        window.location.replace(browserPath({ space: 'service', area: 'manage', view: 'scoring' }));
        return;
      }
      const next = currentPage(found), anchor = next.area === 'workbench' && next.view === 'activity' ? window.location.hash : '';
      if (browserPath(next) !== window.location.pathname) window.history.replaceState(null, '', browserPath(next) + anchor);
      setRoute(next);
      setSetup(undefined);
    };
    open();
    window.addEventListener('popstate', open);
    return () => window.removeEventListener('popstate', open);
  }, [props.route.space]);
  useEffect(() => {
    const focus = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== 'k') return;
      event.preventDefault();
      navigate('search');
      setFocusSearch(n => n + 1);
    };
    window.addEventListener('keydown', focus);
    return () => window.removeEventListener('keydown', focus);
  }, [route.space]);

  function openPage(next: BrowserRoute) {
    const path = browserPath(next);
    if (path !== window.location.pathname || window.location.hash) window.history.pushState(null, '', path);
    setRoute(next);
    setSetup(undefined);
    main.current?.focus();
  }
  function navigate(id: WorkbenchDestinationId) { openPage(parseBrowserPath(workbenchPath(route.space, id))!); }

  function keepExcerpt(item: ContextItem): boolean {
    if (items.length >= 128 && !items.some(row => row.key === item.key)) return false;
    setItems(previous => {
      const existing = previous.find(row => row.key === item.key);
      if (!existing) return [...previous, item];
      return previous.map(row => row === existing ? { ...row,
        evidence: { ...row.evidence, removed: false, pinned: row.evidence.pinned || item.evidence.pinned } } : row);
    });
    return true;
  }

  const space = route.space;
  const project = observation?.state !== 'not_found' ? observation : undefined;
  const chooseIndex = (root?: string) => setSetup({ params: new URLSearchParams(root ? { root } : {}), seq: ++sequence.current });
  const reloadProject = <button type="button" class="secondary" onClick={() => setReload(n => n + 1)}>Reload project</button>;
  const scopeNotice = project && <>
          {problem ? <div class="alert" role="alert"><p>{problem}</p>{reloadProject}</div> : null}
          {project.state === 'partial' ? <p role="status">Partial project coverage.</p> : null}
          {changed ? <p role="status">A project folder moved. Management shows its current location.</p> : null}
          {project.truncated ? <p>The service returned part of the project's index membership.</p> : null}</>;
  const folderNames = folderLabels(project?.members.flatMap(member => member.roots.map(root => root.path)) ?? []);
  const projectFolders = project && (<section aria-label="Folders in this project" class="wk-card">
          <h2>{project.name}</h2>
          {project.members.length ? <ul>{project.members.map(member => <li key={member.id}>
            {member.name}{member.state !== 'catalogued' ? ' · ' + member.state : ''}
            {member.roots.length ? <ul>{member.roots.map(root => <li key={root.id}>
              {folderNames.get(root.path)}{root.missing ? ' · Folder missing' : ''}
              <details class="airk-source-path">
                <summary>Show folder path</summary>
                <p>{root.path}</p>
              </details>
            </li>)}</ul> : null}
          </li>)}</ul> : <p>No indexed folders.</p>}
          <div class="row-actions">
            <button type="button" class="wk-primary" data-help-action="project-index-library" onClick={() => chooseIndex()}>Add a folder</button>
            <button type="button" class="secondary" data-help-action="refresh-project" onClick={() => setReload(n => n + 1)}>Refresh project</button>
            <button type="button" onClick={() => openPage({ space, area: 'manage', view: 'logs' })}>Project logs</button>
            <button type="button" onClick={() => openPage({ space, area: 'manage', view: 'agent-settings' })}>Policy settings</button>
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
  const helpPage = <BrowserServiceHelp params={help.params} seq={help.seq}
    onNavigate={params => setHelp(previous => ({ params, seq: previous.seq + 1 }))}
    destinations={{ ...browserHelpDestinations(space), report: project ? { open: () => {
      setReport(true);
      requestAnimationFrame(() => document.getElementById('project-help-report')?.focus());
    } } : {
      label: 'Report a problem', instruction: 'Choose a project, then open Help and select Report a problem to prepare a draft.',
    } }}
    reportPanel={report && project ? <div id="project-help-report" tabIndex={-1}>
      <BrowserFeedback key={space} project={space} />
    </div> : undefined} />;
  const other = route.area !== 'manage' ? undefined
    : route.view === 'help' ? { title: 'Help', content: helpPage }
    : !project ? undefined
    : route.view === 'logs' ? { title: 'Logs', content: <Logs key={space + ':' + project.namespace + ':' + project.revision} project={project} /> }
    : route.view === 'agents' ? { title: 'Agent sessions', content: <AgentTrailSessions project={project} /> }
    : route.view === 'agent-settings' ? { title: 'Policy settings', content: <><AgentProfiles project={space} /><AgentSettings readOnly /></> }
    : { title: 'Management', content: <><section class="wk-card" aria-label="AIRK Management">
      <h2>Manage this installation</h2>
      <p>These pages cover every project. Each opens in a new tab, so your work here stays open.</p>
      <ul class="detail-list">{MANAGEMENT_PAGES.map(([label, href]) => <li key={label}><a href={href} target="_blank" rel="noopener">{label}</a></li>)}</ul>
    </section>{projectFolders}</> };
  const folderCount = project?.members.reduce((count, member) => count + member.roots.filter(root => !root.missing).length, 0) ?? 0;
  const folders = !project ? '' : !folderCount ? 'No indexed folders' : folderCount === 1 ? '1 indexed folder' : folderCount + ' indexed folders';
  const menu = (name: string) => <><strong>{name}</strong> <a href={PROJECTS}>{TERMS.switchProject}</a></>;
  const mainRef = (node: HTMLElement | null) => { main.current = node; };
  if (project) {
    return <BrowserWorkbench key={project.id} scopeKey={lastScope.current!} notice={scopeNotice} route={route} project={project} items={items}
      projectMenu={menu(project.name)} folders={folders} other={other} setup={setupView} focusSearch={focusSearch} mainRef={mainRef}
      onContext={keepExcerpt} updateItem={item => setItems(previous => previous.map(row => row.key === item.key ? item : row))}
      open={openPage} navigate={navigate} showIndexes={chooseIndex} showExistingIndex={id => {
        if (project.members.some(member => member.id === id)) setSetup({ params: new URLSearchParams({ index: id }), seq: ++sequence.current });
      }} />;
  }
  const missing = observation?.state === 'not_found';
  return <>{workbench.Page({
    project: menu(missing || problem ? 'Project unavailable' : 'Loading…'), folders, current: workbenchDestination(route),
    title: other?.title ?? (missing ? 'Project not found' : WORKBENCH_DESTINATIONS.find(entry => entry.id === workbenchDestination(route))!.label), link: id => workbenchPath(space, id), navigate, beside: false, mainRef,
    work: other?.content ?? <section class="wk-card">
      {missing ? <p><a href={PROJECTS}>Choose a project</a></p>
        : problem ? <><p role="alert">{problem}</p>{reloadProject}</>
        : <p role="status">Loading project…</p>}
    </section>,
  })}</>;
}
