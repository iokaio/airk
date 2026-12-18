// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { pageName, WORKBENCH_DESTINATIONS, type WorkbenchDestinationId } from '../../ui/src/destinations';
import { browserPath, managementBookmark, managementBookmarkParams, INDEX_LIBRARY, LOCAL_SCORING_ANCHOR, parseBrowserPath, PROJECTS, WORKBENCH_REVIEW_ANCHOR, WORKSPACE_SWITCHING_ANCHOR, type BrowserRoute } from './browserRoutes';
import { useBrowserFeedback } from './BrowserFeedback';
import { ProjectScoringLink } from './BrowserProjects';
import { BrowserWorkbench } from './BrowserWorkbench';
import type { BrowserConversationChoice, HeldBrowserTurn } from './BrowserComposer';
import type { WorkbenchTurnSnapshot } from '../../contracts-gen/i3';
import { turnSettled } from './composeEvents';
import { unsettledSaveLine, waitingDraftLine, type ContextItem } from '../../ui/src/workbench/composeDraft';
import { describeProjectScope, lastObservedIndexing, listProjects, projectHolds, rememberProject, type KnownProject, type ProjectSpace } from './projectSpace';
import { adoptProject, holdProject, PROJECT_UNCONFIRMED, projectChanges, projectScopeKey, type ProjectCheck } from './projectScope';
import { contextItems, contextScopeNotice, type ContextChange } from '../../ui/src/workbench/contextList';
import type { KnownSpace } from './recordBrowser';
import { AgentSettings } from './settings';
import { AgentProfiles } from './AgentProfiles';
import { AgentTrailSessions } from './AgentTrailSessions';
import { BrowserServiceHelp, browserHelpDestinations } from './browserServiceHelp';
import { IndexLibrary } from './indexLibrary';
import { folderLabels } from './folderPicker';
import { isCatalogId, isDigest } from './operations';
import { Logs } from './pages';
import { currentSession, onSessionChange, selectBrowserProject } from './session';
import { fields } from '../../ui/src/workbench/search';
import { workbenchDestination, workbenchPath } from './browserProjectNavigation';
import { workbench } from './graphicalWorkbench';
import { watchUnsettledSaves } from './reviewHost';
import { workbenchReadProblem } from './WorkbenchPresentation';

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

function PreviousTurn({ turn }: { turn: HeldBrowserTurn }): JSX.Element {
  const [snapshot, setSnapshot] = useState<WorkbenchTurnSnapshot>();
  const [stopping, setStopping] = useState(false);
  const [problem, setProblem] = useState('');
  const observed = useRef(0);
  const settled = turnSettled(snapshot);

  useEffect(() => {
    if (settled) return;
    let live = true, timer: ReturnType<typeof setTimeout> | undefined;
    async function check() {
      const ticket = ++observed.current;
      try {
        const result = await turn.api.read(turn.address);
        if (!live) return;
        if (ticket === observed.current) setSnapshot(previous => turnSettled(previous) ? previous : result.turn);
        if (!turnSettled(result.turn)) timer = setTimeout(() => void check(), 1000);
      } catch {
        if (live && ticket === observed.current) setProblem('AIRK could not check the previous turn.');
      }
    }
    void check();
    return () => { live = false; clearTimeout(timer); };
  }, [turn, settled]);

  async function stop() {
    if (stopping) return;
    setStopping(true);
    setProblem('');
    const ticket = ++observed.current;
    try {
      const result = await turn.api.stop(turn.address);
      if (ticket === observed.current || turnSettled(result.turn)) setSnapshot(result.turn);
    } catch {
      setProblem('Stop could not be confirmed. Press Stop previous turn again.');
    } finally {
      setStopping(false);
    }
  }

  const text = settled
    ? (snapshot?.terminal_kind === 'cancelled' ? 'The turn in ' + turn.projectName + ' stopped.' : 'The turn in ' + turn.projectName + ' ended.')
    : turn.agent + ' is still working in ' + turn.projectName + '.';
  return <>{workbench.Notice(<span role="status">{text}{problem && !settled ? ' ' + problem : ''}</span>, settled ? undefined :
    <button type="button" disabled={stopping || snapshot?.stop_status === 'stopping' && !problem} onClick={() => void stop()}>Stop previous turn</button>)}</>;
}

export function BrowserProjectPage(props: { route: BrowserRoute }): JSX.Element {
  const [route, setRoute] = useState(() => currentPage(props.route));
  const [items, setItems] = useState<ContextItem[]>([]);
  const itemsRef = useRef(items);
  // Every change starts from the items as they are now, also when several changes come before the next drawing.
  const changeItems = (next: ContextItem[]) => { itemsRef.current = next; setItems(next); };
  const removedAt = useRef(new Map<string, number>());
  const main = useRef<HTMLElement>(null);
  const projectSelect = useRef<HTMLSelectElement>(null);
  const [focusSearch, setFocusSearch] = useState(0);
  const [observation, setObservation] = useState<ProjectSpace>();
  const [signedOut, setSignedOut] = useState(false);
  const [problem, setProblem] = useState('');
  const [changed, setChanged] = useState(false);
  const [removedNotice, setRemovedNotice] = useState('');
  const [reload, setReload] = useState(0);
  /** The folders of the project are read again, so its excerpts are hidden until the answer confirms them. */
  const [foldersCheck, setFoldersCheck] = useState<'checking' | 'failed'>();
  const readAgain = () => { setFoldersCheck('checking'); setReload(value => value + 1); };
  const [projectList, setProjectList] = useState<{ status: 'loading' | 'ready' | 'error'; projects: KnownProject[] }>({ status: 'loading', projects: [] });
  const [listReload, setListReload] = useState(0);
  type SwitchTarget = KnownProject & { historyOffset?: number };
  const [switchTarget, setSwitchTarget] = useState<SwitchTarget>();
  const historyPosition = useRef(0);
  const returning = useRef<SwitchTarget>();
  const approvedHistory = useRef<number>();
  const latest = useRef<{ projects: KnownProject[]; pending: boolean }>({ projects: [], pending: false });
  const [waiting, setWaiting] = useState<{ message: boolean; items: number; runningAgent?: string }>({ message: false, items: 0 });
  const [turns, setTurns] = useState<Record<string, HeldBrowserTurn>>({});
  function retainTurn(project: string, turn: HeldBrowserTurn, running: boolean) {
    setTurns(previous => {
      if (running) return previous[project] === turn ? previous : { ...previous, [project]: turn };
      if (previous[project] !== turn) return previous;
      const next = { ...previous };
      delete next[project];
      return next;
    });
  }
  const [saves, setSaves] = useState(0);
  latest.current = { projects: projectList.projects, pending: !!(waiting.runningAgent || waiting.message || waiting.items || saves) };
  useEffect(() => watchUnsettledSaves(setSaves), []);
  const waitingRef = useRef(waiting);
  waitingRef.current = waiting;
  const [logBookmark, setLogBookmark] = useState<{ index?: string; job?: string; seq: number }>({ seq: 0 });
  const [help, setHelp] = useState(() => ({ params: managementBookmarkParams('help', window.location.hash), seq: 0 }));
  const [report, setReport] = useState(() => managementBookmarkParams('help', window.location.hash).get('report') === '1');
  const sequence = useRef(0);
  const lastScope = useRef<string>();
  const conversationChoice = useRef<BrowserConversationChoice>();
  /** The project on view. It stays the same object while its folders are the same, and then only its revision and names change. */
  const held = useRef<KnownSpace>(), release = useRef<() => void>();
  const [, redraw] = useState(0);
  /** Counts the times that the person had the project read again. The file tree then starts over. */
  const [refreshed, setRefreshed] = useState(0);
  const reads = useRef({ mounted: true, ticket: 0, latestTicket: 0, latest: undefined as Promise<ProjectCheck> | undefined, checking: undefined as Promise<ProjectCheck> | undefined });
  useLayoutEffect(() => () => {
    reads.current.mounted = false;
    reads.current.ticket++;
    release.current?.();
  }, []);
  useLayoutEffect(() => onSessionChange((session, end) => {
    if (end === 'logged_out') setSignedOut(true);
    else if (session?.kind === 'browser') setSignedOut(false);
    lastScope.current = undefined;
    held.current = undefined;
    if (!session) {
      conversationChoice.current = undefined;
      setTurns({});
    }
    setWaiting({ message: false, items: 0 });
    removedAt.current.clear();
    changeItems([]);
    setRemovedNotice('');
    setSwitchTarget(undefined);
    setObservation(undefined);
    readAgain();
    setListReload(value => value + 1);
  }), []);
  useEffect(() => {
    let live = true;
    const session = currentSession();
    const check = () => { if (!live || session !== currentSession()) throw Error('Cancelled.'); };
    setProjectList(previous => ({ status: 'loading', projects: previous.projects }));
    void listProjects(check).then(
      rows => { if (live && session === currentSession()) setProjectList({ status: 'ready', projects: rows }); },
      () => { if (live && session === currentSession()) setProjectList(previous => ({ status: 'error', projects: previous.projects })); },
    );
    return () => { live = false; };
  }, [listReload]);
  const [setup, setSetup] = useState<{ params: URLSearchParams; seq: number }>();
  /** The items that the project still admits. The others leave, and the notice says what changed. */
  function changeScope(before: KnownSpace, project: KnownSpace) {
    const gone = { folders: 0, paths: 0, screens: 0 };
    changeItems(itemsRef.current.filter(({ evidence: { origin, removed } }) => {
      const place = 'index_id' in origin ? projectHolds(project, origin) : undefined;
      if (place === 'held') return true;
      if (!removed) gone[place === undefined ? 'screens' : place === 'file_gone' ? 'paths' : 'folders']++;
      return false;
    }));
    setRemovedNotice(contextScopeNotice('project', gone, waitingRef.current.message, projectChanges(before, project)));
  }
  /**
   * Reads the project and takes it into the page. The newest read counts, and an earlier one ends as that one does.
   * With `afterRefusal` a request found a newer catalog: the page stays as it is until this read says otherwise.
   */
  function readProject(space: string, afterRefusal = false): Promise<ProjectCheck> {
    const ticket = ++reads.current.ticket, session = currentSession();
    const check = () => { if (!reads.current.mounted || ticket !== reads.current.ticket || session !== currentSession()) throw Error('Cancelled.'); };
    const work: Promise<ProjectCheck> = (async () => {
      try {
        const project = await describeProjectScope(space, check);
        check();
        // Evidence that cannot be checked against the project's folders is neither kept as checked nor thrown away.
        if (project.state !== 'not_found' && project.revision !== null && project.members.length && !project.scope && (afterRefusal || itemsRef.current.length)) {
          throw Error('The project folders could not be read.');
        }
        setProblem('');
        setFoldersCheck(undefined);
        if (project.state === 'not_found') {
          held.current = undefined;
          lastScope.current = project.id;
          changeItems([]);
          setRemovedNotice('');
          setObservation(project);
          return 'gone';
        }
        const before = held.current?.id === project.id && held.current.namespace === project.namespace ? held.current : undefined;
        const found = before ? adoptProject(before, project) : 'changed';
        if (found === 'changed') {
          if (before) changeScope(before, project);
          else {
            changeItems([]);
            setRemovedNotice('');
          }
          held.current = project;
          lastScope.current = projectScopeKey(project);
          release.current = holdProject(project, () => checkAgain(project));
          setObservation(project);
        } else redraw(value => value + 1);
        if (!afterRefusal) setRefreshed(value => value + 1);
        rememberProject(project.id);
        void noteLocations(project, check);
        return found;
      } catch (error) {
        // A newer read took this one's place.
        if (ticket !== reads.current.ticket && reads.current.latestTicket > ticket) return reads.current.latest!;
        try { check(); } catch { return 'unconfirmed'; }
        // A project that is already on view stays, with its search and the message in progress.
        setProblem(afterRefusal ? PROJECT_UNCONFIRMED : workbenchReadProblem(error, 'opening this project'));
        setFoldersCheck('failed');
        return 'unconfirmed';
      }
    })();
    Object.assign(reads.current, { latest: work, latestTicket: ticket });
    return work;
  }
  /** One read answers all the requests that fail together. */
  async function checkAgain(project: KnownSpace): Promise<ProjectCheck> {
    const { checking } = reads.current;
    if (checking) {
      const found = await checking;
      // That read can be older than the change that refused this request.
      if (found !== 'unchanged') return found;
    }
    if (held.current !== project) return 'changed';
    return reads.current.checking ??= readProject(project.id, true).finally(() => { reads.current.checking = undefined; });
  }
  async function noteLocations(project: KnownSpace, check: () => void) {
    try {
      const next = await locationStamps(project);
      check();
      const key = 'airk.browser.locations.' + project.id;
      const previous = fields(JSON.parse(localStorage.getItem(key) ?? '{}'));
      setChanged(Object.entries(next).some(([id, digest]) => typeof previous[id] === 'string' && previous[id] !== digest));
      localStorage.setItem(key, JSON.stringify(next));
    } catch { /* Current locations remain available when preferences cannot be read. */ }
  }
  useEffect(() => {
    setProblem('');
    setChanged(false);
    setFoldersCheck('checking');
    void readProject(route.space);
    return () => { reads.current.ticket++; };
  }, [route.space, reload]);

  useEffect(() => {
    const restore = (event: PageTransitionEvent) => { if (event.persisted) readAgain(); };
    window.addEventListener('pageshow', restore);
    return () => window.removeEventListener('pageshow', restore);
  }, []);

  useLayoutEffect(() => {
    window.history.replaceState({ ...window.history.state, workbenchProject: props.route.space, workbenchPosition: historyPosition.current }, '');
    const open = (event?: PopStateEvent) => {
      const found = parseBrowserPath(window.location.pathname), session = currentSession();
      if (!found || found.space === 'service' || session?.kind !== 'browser') return;
      // Only a Workbench navigation can switch the project in this tab's history.
      if (found.space !== session.space && event?.state?.workbenchProject !== found.space) return;
      const position = event?.state?.workbenchPosition ?? historyPosition.current;
      if (returning.current && position === historyPosition.current && found.space === session.space) {
        setSwitchTarget(returning.current);
        returning.current = undefined;
        return;
      }
      const approved = approvedHistory.current === position;
      approvedHistory.current = undefined;
      if (found.space !== session.space && latest.current.pending && !approved) {
        const historyOffset = position - historyPosition.current;
        const target = latest.current.projects.find(row => row.id === found.space) ?? { id: found.space, name: 'the other project' };
        // The browser has moved its cursor already. Return to the current
        // entry so the decision leaves both Back and Forward intact.
        if (historyOffset) {
          returning.current = { ...target, historyOffset };
          window.history.go(-historyOffset);
        } else {
          window.history.replaceState({ workbenchProject: session.space, workbenchPosition: historyPosition.current }, '',
            workbenchPath(session.space, 'search'));
          setSwitchTarget(target);
        }
        return;
      }
      if (!selectBrowserProject(found.space)) return;
      historyPosition.current = position;
      if (found.space !== session.space) setSwitchTarget(undefined);
      if (found.area === 'workbench' && found.view === 'search' && window.location.hash === LOCAL_SCORING_ANCHOR) {
        window.location.replace(browserPath({ space: 'service', area: 'manage', view: 'scoring' }));
        return;
      }
      const next = currentPage(found), anchor = next.area === 'workbench' && next.view === 'activity' ? window.location.hash : '';
      if (browserPath(next) !== window.location.pathname) window.history.replaceState(window.history.state, '', browserPath(next) + anchor);
      setRoute(next);
      setSetup(undefined);
      if (next.area === 'manage' && next.view === 'logs') {
        const params = managementBookmarkParams('logs', window.location.hash);
        const index = params.get('index'), job = params.get('job');
        setLogBookmark(previous => ({
          index: index && isCatalogId('idx_', index) ? index : undefined,
          job: job && isDigest(job) ? job : undefined,
          seq: previous.seq + 1,
        }));
      }
      if (next.area === 'manage' && next.view === 'help') {
        const params = managementBookmarkParams('help', window.location.hash);
        setHelp(previous => ({ params, seq: previous.seq + 1 }));
        setReport(params.get('report') === '1');
      }
    };
    open();
    window.addEventListener('popstate', open);
    return () => window.removeEventListener('popstate', open);
  }, []);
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

  function writeHistory(space: string, url: string, replace = false) {
    if (!replace) ++historyPosition.current;
    const state = { workbenchProject: space, workbenchPosition: historyPosition.current };
    if (replace) window.history.replaceState(state, '', url);
    else window.history.pushState(state, '', url);
  }

  function openPage(next: BrowserRoute, nextLogIndex?: string) {
    if (next.space !== route.space && !selectBrowserProject(next.space)) return;
    const path = browserPath(next);
    const logs = next.area === 'manage' && next.view === 'logs';
    const url = logs && nextLogIndex ? managementBookmark(path, { index: nextLogIndex }) : path;
    if (url !== window.location.pathname + window.location.hash) writeHistory(next.space, url);
    if (logs) setLogBookmark(previous => ({ index: nextLogIndex, seq: previous.seq + 1 }));
    setRoute(next);
    setSetup(undefined);
    main.current?.focus();
  }
  function navigate(id: WorkbenchDestinationId) { openPage(parseBrowserPath(workbenchPath(route.space, id))!); }

  function took(change: ContextChange<ContextItem>) {
    if (change.items !== itemsRef.current) changeItems(change.items);
    return change;
  }
  const keepExcerpt = (item: ContextItem) => took(contextItems.add(itemsRef.current, item));
  /** Writes an item as it is now. Removing and restoring follow the limits of the list. */
  function updateItem({ withheld: _shown, ...item }: ContextItem): ContextChange<ContextItem> {
    const held = itemsRef.current, before = held.find(row => row.key === item.key);
    if (!before) return { items: held, outcome: 'missing' };
    if (item.evidence.removed !== before.evidence.removed) {
      if (!item.evidence.removed) return took(contextItems.restore(held, item.key, item.evidence.pinned));
      removedAt.current.set(item.key, performance.now());
      return took(contextItems.remove(held, item.key));
    }
    return took({ items: held.map(row => row === before ? item : row), outcome: 'present' });
  }
  const forgetRemoved = () => {
    const { items: left, forgotten } = contextItems.forget(itemsRef.current);
    changeItems(left);
    return forgotten;
  };

  const space = route.space;
  const previousTurns = Object.entries(turns).filter(([id]) => id !== space).map(([id, turn]) =>
    <PreviousTurn key={id + '/' + turn.address.click_id} turn={turn} />);
  const project = observation?.id === space && observation.state !== 'not_found' ? observation : undefined;
  const [indexing, setIndexing] = useState<{ project: KnownSpace; at?: number; failed?: boolean }>();
  const [indexingAttempt, checkIndexing] = useState(0);
  const projectOverview = route.area === 'manage' && route.view === 'overview';
  useLayoutEffect(() => {
    if (!project || !projectOverview || setup) return;
    let live = true;
    const session = currentSession();
    const check = () => { if (!live || currentSession() !== session) throw Error('The project page changed.'); };
    setIndexing(undefined);
    void lastObservedIndexing(project, check).then(at => {
      if (live && currentSession() === session) setIndexing({ project, at });
    }, () => {
      if (live && currentSession() === session) setIndexing({ project, failed: true });
    });
    return () => { live = false; };
  }, [project, refreshed, projectOverview, setup, indexingAttempt]);
  const lastIndexing = indexing?.project === project ? indexing : undefined;
  const chooseIndex = (root?: string) => setSetup({ params: new URLSearchParams(root ? { root } : {}), seq: ++sequence.current });
  const hidden = items.some(item => !item.evidence.removed);
  const reloadProject = <button type="button" class="secondary" onClick={readAgain}>{hidden || problem === PROJECT_UNCONFIRMED ? 'Check again' : 'Reload project'}</button>;
  const switchHref = switchTarget ? workbenchPath(switchTarget.id, 'search') : '';
  const waitingText = switchTarget && project ? (
    waiting.runningAgent
      ? [saves && unsettledSaveLine(saves, project.name), `${waiting.runningAgent} is still working in ${project.name}. Its answer will not show in ${switchTarget.name}.`].filter(Boolean).join(' ')
      : waitingDraftLine({ message: waiting.message, items: waiting.items, saves, project: project.name, next: switchTarget.name })
  ) : undefined;
  const scopeNotice = project && (problem || project.state === 'partial' || changed || project.truncated || removedNotice || (switchTarget && waitingText)) ? <>
          {switchTarget && waitingText && workbench.Notice(
            waitingText,
            <span class="row-actions">
              <a href={switchHref} target="_blank" rel="noopener" onClick={() => setSwitchTarget(undefined)}>Open {switchTarget.name} in a new tab</a>
              <button type="button" onClick={() => {
                if (switchTarget.historyOffset) {
                  approvedHistory.current = historyPosition.current + switchTarget.historyOffset;
                  window.history.go(switchTarget.historyOffset);
                } else openPage({ space: switchTarget.id, area: 'workbench', view: 'search' });
              }}>
                {waiting.runningAgent ? 'Switch anyway' : 'Switch and discard'}
              </button>
              <button type="button" onClick={() => { setSwitchTarget(undefined); projectSelect.current?.focus(); }}>
                Stay here
              </button>
            </span>,
          )}
          {removedNotice ? workbench.Notice(removedNotice, <button type="button" class="wk-link" onClick={() => setRemovedNotice('')}>Close</button>) : null}
          {problem ? <div class="alert" role="alert"><p>{problem}{hidden ? ' Excerpts are hidden until AIRK confirms the folders of this project.' : ''}</p>{reloadProject}</div> : null}
          {project.state === 'partial' ? <p role="status">Partial project coverage.</p> : null}
          {changed ? <p role="status">A project folder moved. Management shows its current location.</p> : null}
          {project.truncated ? <p>The service returned part of the project's index membership.</p> : null}</> : undefined;
  const folderNames = folderLabels(project?.members.flatMap(member => member.roots.map(root => root.path)) ?? []);
  const projectFolders = project && (<section aria-label="Folders in this project" class="wk-card">
          <h2>{project.name}</h2>
          <dl class="summary">
            <dt>Coverage</dt><dd>{project.members.filter(member => member.state === 'catalogued').length} of {project.members.length}
              {' '}listed indexes are registered and available to the project.</dd>
            <dt>Last indexing observed</dt><dd>
              {!lastIndexing ? <span role="status">Checking recent jobs…</span>
                : lastIndexing.failed ? <>AIRK could not check recent jobs. <button type="button" class="link"
                  onClick={() => checkIndexing(n => n + 1)}>Check again</button></>
                : lastIndexing.at !== undefined ? new Date(lastIndexing.at).toLocaleString()
                : 'No completed indexing in the recent events read.'}
              {' '}<a href={managementBookmark(manage('activity'), { from: space })}>Check Jobs and logs</a>
            </dd>
          </dl>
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
            <button type="button" class="secondary" data-help-action="refresh-project" onClick={readAgain}>Refresh project</button>
            <button type="button" class="secondary" onClick={() => openPage({ space, area: 'manage', view: 'logs' })}>Project logs</button>
            <button type="button" class="secondary" onClick={() => openPage({ space, area: 'manage', view: 'agent-settings' })}>Policy settings</button>
            <ProjectScoringLink project={space} />
            {project.state === 'unindexed' ? <span>Index a folder before opening Workbench.</span>
              : <button type="button" class="secondary" onClick={() => navigate('search')}>Open Workbench</button>}
          </div>
        </section>);
  const setupView = setup ? <section class="wk-card" aria-label="Index setup">
          <div class="wb-actions">
            <button type="button" class="secondary" data-help-action="return-to-project" onClick={() => { setSetup(undefined); readAgain(); }}>Return to project</button>
            <a href={browserPath({ space: 'service', area: 'manage', view: 'activity' })} target="_blank" rel="noopener">Indexing activity</a>
          </div>
          <IndexLibrary params={setup.params} seq={setup.seq} preferred={space}
            workbench={{ href: id => browserPath({ space: id, area: 'workbench', view: 'search' }) }} onActivity={job => {
            const activity = browserPath({ space: 'service', area: 'manage', view: 'activity' });
            window.open(activity + (job ? '#activity?' + new URLSearchParams({ job }) : ''), '_blank', 'noopener');
          }} />
        </section> : undefined;
  const feedback = useBrowserFeedback(space, project ? lastScope.current : undefined,
    !setup && route.area === 'manage' && route.view === 'help', report, () => setReport(true));
  const helpPage = <BrowserServiceHelp params={help.params} seq={help.seq}
    onNavigate={(params, replace) => {
      const next = new URLSearchParams(params);
      if (report) next.set('report', '1');
      const url = managementBookmark(browserPath({ space, area: 'manage', view: 'help' }), next);
      writeHistory(space, url, replace);
      setHelp(previous => ({ params: next, seq: previous.seq + 1 }));
    }}
    destinations={{ ...browserHelpDestinations(space), report: project ? { open: () => {
      setReport(true);
      requestAnimationFrame(() => document.getElementById('project-help-report')?.focus());
    } } : {
      label: 'Report a problem', instruction: 'Choose a project, then open Help and select Report a problem to prepare a draft.',
    } }}
    reportPanel={feedback ? <div id="project-help-report" tabIndex={-1}>
      {feedback}
    </div> : undefined} />;
  const other = route.area !== 'manage' ? undefined
    : route.view === 'help' ? { title: 'Help', content: helpPage }
    : !project ? undefined
    : route.view === 'logs' ? { title: 'Logs', content: <>
      <p><button type="button" class="wk-link" onClick={() => openPage({ space, area: 'manage', view: 'overview' })}>Back to {project.name}</button></p>
      <Logs key={space + ':' + lastScope.current + ':' + refreshed + ':' + logBookmark.seq}
        project={project} initialIndexId={logBookmark.index} target={{ job: logBookmark.job }} />
    </> }
    : route.view === 'agents' ? { title: 'Agent sessions', content: <AgentTrailSessions project={project} /> }
    : route.view === 'agent-settings' ? { title: 'Policy settings', content: <><AgentProfiles project={space} /><AgentSettings readOnly /></> }
    : { title: 'Management', content: <><section class="wk-card" aria-label="AIRK Management">
      <h2>Manage this installation</h2>
      <p>These pages cover every project. Each opens in a new tab, so your work here stays open.</p>
      <ul class="detail-list">{MANAGEMENT_PAGES.map(([label, href]) => <li key={label}><a href={managementBookmark(href, { from: space })} target="_blank" rel="noopener">{label}</a></li>)}</ul>
    </section>{projectFolders}</> };
  const folderCount = project?.members.reduce((count, member) => count + member.roots.filter(root => !root.missing).length, 0) ?? 0;
  const folders = !project ? '' : !folderCount ? 'No indexed folders' : folderCount === 1 ? '1 indexed folder' : folderCount + ' indexed folders';
  const missing = observation?.state === 'not_found';
  const menu = (fallbackLabel: string) => {
    const hasCurrent = projectList.projects.some(entry => entry.id === space);
    const options: KnownProject[] = hasCurrent
      ? projectList.projects.map(entry => entry.id === space ? { id: space, name: fallbackLabel } : entry)
      : [{ id: space, name: fallbackLabel }, ...projectList.projects];
    return <>
      <select
        ref={projectSelect}
        aria-label="Project"
        data-help-action="choose-project"
        value={space}
        onKeyDown={event => {
          const select = event.currentTarget;
          if (event.ctrlKey || event.metaKey || event.altKey) return;
          // An open list takes its own keys. A browser that cannot say whether it is open keeps its own behavior.
          try { if (select.matches(':open')) return; } catch { return; }
          if (['ArrowDown', 'ArrowUp', 'Home', 'End', 'PageDown', 'PageUp'].includes(event.key)
            || (event.key.length === 1 && /\S/.test(event.key))) {
            event.preventDefault();
            try { (select as HTMLSelectElement & { showPicker?(): void }).showPicker?.(); } catch { /* Picker unavailable. */ }
          }
        }}
        onChange={event => {
          const targetId = event.currentTarget.value;
          if (!targetId || targetId === space) return;
          const target = options.find(entry => entry.id === targetId);
          if (!target) return;
          if (project && latest.current.pending) {
            event.currentTarget.value = space;
            setSwitchTarget(target);
            return;
          }
          openPage({ space: target.id, area: 'workbench', view: 'search' });
        }}
      >
        {options.map(entry => <option key={entry.id} value={entry.id}>{entry.name}</option>)}
      </select>
      {projectList.status === 'loading' && <small role="status">Loading projects…</small>}
      {projectList.status === 'error' && <div class="project-list-problem">
        <small role="status">The other projects could not be listed.</small>
        <button type="button" onClick={() => setListReload(n => n + 1)}>Try again</button>
      </div>}
    </>;
  };
  const mainRef = (node: HTMLElement | null) => { main.current = node; };
  if (signedOut) return <main aria-label="Workbench session">
    <h1>You signed out</h1>
    <p>Run <code>airk open</code> to open AIRK again.</p>
  </main>;
  if (project) {
    return <BrowserWorkbench key={project.id} conversationChoice={conversationChoice} scopeKey={lastScope.current!} refreshed={refreshed}
      notice={previousTurns.length ? <>{scopeNotice}{previousTurns}</> : scopeNotice} route={route} project={project} items={items}
      retainedTurn={turns[project.id]} onTurn={(turn, running) => retainTurn(project.id, turn, running)}
      projectMenu={menu(project.name)} folders={folders} other={other} setup={setupView} focusSearch={focusSearch} mainRef={mainRef}
      onWaiting={setWaiting} foldersCheck={foldersCheck}
      onContext={keepExcerpt} updateItem={updateItem} forgetRemoved={forgetRemoved}
      removedSince={(key, asked) => (removedAt.current.get(key) ?? -1) > asked}
      open={openPage} navigate={navigate} showIndexes={chooseIndex} showExistingIndex={id => {
        if (project.members.some(member => member.id === id)) setSetup({ params: new URLSearchParams({ index: id }), seq: ++sequence.current });
      }} />;
  }
  return <>{workbench.Page({
    project: menu(missing || problem ? 'Project unavailable' : 'Loading…'), folders, current: workbenchDestination(route),
    title: other?.title ?? (missing ? 'Project not found' : WORKBENCH_DESTINATIONS.find(entry => entry.id === workbenchDestination(route))!.label), link: id => workbenchPath(space, id), navigate, beside: false, mainRef,
    notice: <>{previousTurns}</>,
    work: other?.content ?? <section class="wk-card">
      {missing ? <p><a href={PROJECTS}>Choose a project</a></p>
        : problem ? <><p role="alert">{problem}</p>{reloadProject}</>
        : <p role="status">Loading project…</p>}
    </section>,
  })}</>;
}
