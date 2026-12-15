// SPDX-License-Identifier: Apache-2.0
// The admin shell: session gate, navigation and the end-of-session screens.
import { h, type ComponentChildren, type JSX } from 'preact';
import { appearanceTitleBar } from '../../ui/src/appearance';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { isDigest } from './operations';
import { IndexLibrary } from './indexLibrary';
import type { LogTarget } from './activity';
import { JobsAndLogs, type JobTab } from './jobsAndLogs';
import { ServiceCommand, type ServiceTab } from './service';
import type { CallState } from './render';
import { Agents } from './agents';
import { AgentSettings } from './settings';
import { AdminAgentProfiles } from './BrowserAgentProfiles';
import { Help } from './help';
import { BrowserScoringStatus, Overview, Search, ServiceWorkspace } from './pages';
import { currentSession, dropSession, logout, onSessionChange, type BrowserSession, type Session } from './session';
import { Usage } from './usage';
import { BundledHelp } from './bundledHelp';
import { BrowserServiceHelp, browserHelpDestinations } from './browserServiceHelp';
import { browserDestination, evidenceDestination, EVIDENCE_TOOLS, DESTINATION_ICONS, MAIN_DESTINATIONS, type Destination } from '../../ui/src/navigation';
import { DESTINATIONS, pageName, type DestinationGroup, type DestinationId } from '../../ui/src/destinations';
import { isBrowserEvidenceRoute } from './browserEvidenceRoutes';
import { browserReviewAction, isBrowserReviewRoute } from './ReviewScreen';
import { guidedEvidenceAction } from './EvidenceToolsScreen';
import { isGuidedEvidenceRoute } from './guidedEvidence';
import { PreparedActions } from './preparedActions';
import { browserServiceUnreachable, observedInstance, observeBrowserHealth, onPreparationChange, preparationOf, sendBrowserPost, serviceInstanceOf, type CallResult } from './api';
import { endsSession } from './envelope';
import { presentationComponents } from '../../ui/src/presentation';
import { PageVisible } from './pageVisibility';
import { BrowserProjects } from './BrowserProjects';
import { BrowserRecordSettings } from './recordSettings';
import { WorkspaceDefaults } from './workspaceDefaults';
import { browserPath, managementBookmark, managementBookmarkParams, parseBrowserPath, projectId, WORKSPACE_SWITCHING_ANCHOR, type ManageView } from './browserRoutes';
import { opensOnce } from './folderPrefill';
import { PageHead, PageTabs, standalone } from './pageParts';
import { listProjects, rememberedProject } from './projectSpace';
import { ProjectsPage } from './projectsPage';

const ui = presentationComponents<JSX.Element>(h);

const PAGES = [
  ['overview', 'Overview'],
  ['projects', 'Projects'],
  ['index-library', 'Indexes and sources'],
  ['activity', 'Jobs and logs'],
  ['agents', 'Agents'],
  ['agent-settings', 'Agent profiles'],
  ['storage', 'Storage'],
  ['recovery', 'Recovery'],
  ['service', 'Service and recovery'],
  ['logs', 'Logs'],
  ['usage', 'Usage'],
  ['search', 'Search'],
  ['help', 'Help'],
] as const;

const serviceTabRoutes: Record<ServiceTab, 'service' | 'storage' | 'recovery'> = {
  runtime: 'service', storage: 'storage', verification: 'recovery',
};
/** The tabs of the Settings page, each with its own address. */
const SETTINGS = [
  ['workspace-switching', pageName('folder-defaults')], ['records', pageName('records')], ['scoring', pageName('scoring')],
] as const;
type SettingsPage = (typeof SETTINGS)[number][0];
export type PageId = (typeof PAGES)[number][0] | SettingsPage;
const settingsPage = (page: PageId): SettingsPage | undefined => SETTINGS.find(([id]) => id === page)?.[0];

/**
 * A page route from the fragment, `#<page>[?<query>]`, for example
 * `#index-library?root=<folder>` (U97). A route only selects a page and
 * prefills fields; it never starts an action. `seq` changes on every route so
 * a page can apply the same prefill again.
 */
export type Route = { page: PageId; params: URLSearchParams; seq: number; logLabel?: string };
/** Agent settings is a second view of the Agents destination. */
const destinationOf = (page: string) => browserDestination(page === 'agent-settings' ? 'agents' : page);
type NavigationEntry = { id: DestinationId | Destination; label: string; icon: string };
type NavigationGroup = { title: string; entries: readonly NavigationEntry[] };
const BROWSER_GROUPS: readonly NavigationGroup[] = (['Manage', 'Open'] as const satisfies readonly DestinationGroup[])
  .map(title => ({ title, entries: DESTINATIONS.filter(entry => 'group' in entry && entry.group === title) }));
/** The Management pages outside the browser keep the evidence tools in the menu. */
const NATIVE_GROUPS: readonly NavigationGroup[] = ([
  { title: 'Manage', ids: ['overview', 'indexes', 'activity', 'service', 'agents'] },
  { title: 'Investigate', ids: ['search', 'code', 'docs', 'evidence', 'review'] },
  { title: 'Help', ids: ['help'] },
] as const satisfies readonly { title: string; ids: readonly Destination[] }[]).map(({ title, ids }) => ({ title, entries: ids.map(id => {
  const entry = MAIN_DESTINATIONS.find(item => item.id === id)!;
  const label = DESTINATIONS.find(item => item.id === id && 'group' in item && item.group === 'Manage')?.label ?? entry.title;
  return { id: entry.id, label, icon: DESTINATION_ICONS[entry.id] };
}) }));

/** Browser hub is inert: unavailable guided editor operations stay explicitly limited. */
export function SearchWorkspace(props:{route:Route;onView(tools:boolean,tool?:string):void}):JSX.Element {
  const tools=props.route.params.get('view')==='tools',guided=props.route.params.get('tool'),route=isBrowserEvidenceRoute(guided)?guided:undefined,queryMounted=useRef(false);const lastTool=useRef<string>();if(route)lastTool.current=route;
  if(!tools||route)queryMounted.current=true;
  const toolsHelp = { Code: 'Find symbols, textual occurrences and selected-source outlines. Text matches can include unrelated uses of the same name.',
    Review: 'Suggest files and tests to check for your changes. These suggestions don’t run tests.',
  };
  const destination=route?evidenceDestination(route):'search',title=MAIN_DESTINATIONS.find(entry=>entry.id===destination)?.title??'Search';
  return <section aria-label={`${title} workspace`}><h1>{title}</h1><div class="actions" aria-label="Search views">
    <button type="button" class={tools?'secondary':''} aria-current={!tools?'page':undefined} onClick={()=>props.onView(false)}>Query</button>
    <button type="button" class={tools?'':'secondary'} aria-current={tools?'page':undefined} onClick={()=>props.onView(true)}>Evidence tools</button>
    </div>{queryMounted.current?<section hidden={tools&&!route}><Search guidedRoute={route}/></section>:null}{tools&&!route?<section class="evidence-tools" aria-label="Evidence tools hub">{lastTool.current?<button onClick={()=>props.onView(true,lastTool.current)}>Continue last guided tool</button>:null}<section><h2>Evidence tools</h2>{EVIDENCE_TOOLS.map(group => <section key={group.title}>
      <h3>{group.title}</h3>
      <p>{group.title === 'Code' || group.title === 'Review' ? toolsHelp[group.title] : group.description}</p>
      {group.entries.map(([target]) => (isGuidedEvidenceRoute(target) || isBrowserReviewRoute(target)) &&
        <button key={target} type="button" onClick={() => props.onView(true, target)}>
          {isBrowserReviewRoute(target) ? browserReviewAction(target) : guidedEvidenceAction(target)}
        </button>)}
      <a href={`#help?guide=${encodeURIComponent(group.guide)}`}>Read {group.title} guide</a>
    </section>)}</section></section>:null}</section>;
}


function parseRoute(text: string, seq: number): Route | null {
  const fragment = text.startsWith('#') ? text.slice(1) : text;
  const mark = fragment.indexOf('?');
  const id = mark < 0 ? fragment : fragment.slice(0, mark);
  if (isBrowserEvidenceRoute(id)) return { page: 'search', params: new URLSearchParams({ view: 'tools', tool: id }), seq };
  const entry = PAGES.find(([page]) => page === id);
  if (entry === undefined) return null;
  return { page: entry[0], params: new URLSearchParams(mark < 0 ? '' : fragment.slice(mark + 1)), seq };
}

function browserPageRoute(page: PageId, seq: number): Route {
  const params = page === 'workspace-switching' ? new URLSearchParams()
    : managementBookmarkParams(page, window.location.hash);
  if (page === 'agents' && params.get('view') === 'workspaces') {
    return { page: 'workspace-switching', seq, params };
  }
  if (page === 'help' && !params.size && window.history.state?.help) {
    return { page, seq, params: new URLSearchParams(window.history.state.help) };
  }
  const fragment = parseRoute(window.location.hash, seq);
  return fragment?.page === page ? fragment : { page, seq, params };
}

/** Why the shell has no session. */
export type Gate =
  | { kind: 'opening' }
  | { kind: 'invalid-page' }
  | { kind: 'startup-error' }
  | { kind: 'service-unreachable' }
  | { kind: 'none' }
  | { kind: 'expired' }
  | { kind: 'logged_out' }
  | { kind: 'stopped' }
  | { kind: 'restarted' };

function SessionNotice({ gate, browser, service, onHelp, onRetry }: {
  gate: Gate;
  browser: boolean;
  service?: BrowserLifecycle['service'];
  onHelp(): void;
  onRetry(): void;
}): JSX.Element {
  const messages: Record<Gate['kind'], { title: string; instruction: JSX.Element }> = {
    opening: { title: 'Opening AIRK Management', instruction: <p role="status">Checking the local service and session.</p> },
    'invalid-page': { title: 'Page unavailable', instruction: <p>Open Overview to return to Management.</p> },
    'startup-error': { title: 'Could not open this page', instruction: <p>AIRK couldn’t restore the requested page.</p> },
    'service-unreachable': {
      title: 'Cannot reach AIRK Service',
      instruction: <p>Check that the local service is running, then check this connection again.</p>,
    },
    none: { title: 'Open AIRK Management', instruction: <p>Run <code>airk open</code> in a terminal to open a new session.</p> },
    expired: {
      title: 'Your session expired',
      instruction: browser ? <p>Run <code>airk open</code> in a terminal to open a new session.</p>
        : <p>Open AIRK Management again from VS Code.</p>,
    },
    logged_out: { title: 'You signed out', instruction: <p>Run <code>airk open</code> in a terminal to open a new session.</p> },
    stopped: { title: 'The service is stopping', instruction: <p>Start the service again with <code>airk service start</code> or Start in VS Code, then reload this bookmark.</p> },
    restarted: { title: 'The service accepted stop for restart', instruction: <p>After it exits, run <code>airk service start</code> in a terminal, then reopen AIRK Management.</p> },
  };
  const stopped = gate.kind === 'stopped' || gate.kind === 'service-unreachable' || service === 'unavailable'
    || gate.kind === 'restarted' && service !== 'restarted' && service !== 'sign_in';
  const shortcut = /Windows/i.test(navigator.userAgent) ? 'Open AIRK Management from the Start menu.'
    : /Macintosh/i.test(navigator.userAgent) ? 'Open AIRK Management from Applications.'
    : 'Open AIRK Management from your applications menu.';
  const observed = service === 'restarted' ? 'The service restarted'
    : service === 'sign_in' ? 'Your connection needs a new session' : undefined;
  const message = observed ? messages.none : messages[gate.kind];
  return <>
    <h1>{observed ?? message.title}</h1>
    <div class="admin-session-actions">
      {browser && gate.kind !== 'opening' ? <>
        {stopped && <><p>Start AIRK Service in a terminal or use Start AIRK Service in VS Code.</p>
          <ServiceCommand command="airk service start" /></>}
        <p>{shortcut} In VS Code, use AIRK: Open Management in Browser. Or run this command in a terminal.</p>
        <ServiceCommand command="airk open" />
      </> : message.instruction}
      {(gate.kind === 'startup-error' || gate.kind === 'service-unreachable' || gate.kind === 'stopped') &&
        <button type="button" onClick={onRetry}>Check again</button>}
      {gate.kind !== 'opening' && <button type="button" class="secondary" onClick={onHelp}>Read offline Help</button>}
    </div>
  </>;
}

type BrowserLifecycle = {
  session: BrowserSession;
  action: 'stop' | 'restart';
  result: CallResult;
  unknown: boolean;
  accepted: boolean;
  at: number;
  service: 'checking' | 'unavailable' | 'original' | 'restarted' | 'sign_in';
  lastSeenRunningAt?: number;
};

function BrowserLifecycleStatus({ observation, showService = true }: { observation: BrowserLifecycle; showService?: boolean }): JSX.Element {
  const action = observation.action === 'stop' ? 'Stop' : 'Stop for restart';
  const original = observation.unknown ? action + ' outcome unknown. Check service status.'
    : action + (observation.accepted ? ' accepted.' : ' refused.');
  const service = {
    checking: 'Checking service status.',
    unavailable: 'Service unavailable at this address. Start it with airk service start.',
    original: 'The original service still answers.',
    restarted: 'Service restarted. Sign in again.',
    sign_in: 'Service reachable. Sign-in required.',
  }[observation.service];
  const prepared = preparationOf(observation.result);
  return <section class="panel" aria-label="Service lifecycle">
    <p role="status">{original}{showService ? ' ' + service : ''}</p>
    {ui.TechnicalDetails({
      filename: 'airk-service-change.json',
      value: { operation: 'service.' + observation.action, input: prepared?.body,
        acknowledgment: prepared?.acknowledgment, output: observation.result, observedAt: observation.at },
    })}
  </section>;
}

export function App(props: { initialGate: Gate; browserView?: ManageView; serviceObservedAt?: number;
  openingHealth?: { owner: Session; observation: Extract<CallState, { phase: 'done' }> } }): JSX.Element {
  const [session, setSession] = useState<Session | null>(currentSession());
  const sessionOwner = useRef({ session, generation: 0 });
  if (sessionOwner.current.session !== session) sessionOwner.current = { session, generation: sessionOwner.current.generation + 1 };
  const [, refreshPrepared] = useState(0);
  useEffect(() => onPreparationChange(() => refreshPrepared(value => value + 1)), [session]);
  const [closedGate, setGate] = useState<Gate>();
  const gate = closedGate ?? props.initialGate;
  const [lifecycle, setLifecycle] = useState<BrowserLifecycle>();
  const lifecycleSession = lifecycle?.session;
  const observeUntilStopped = lifecycle?.accepted || lifecycle?.unknown;
  const lifecycleReply = lifecycle?.result;
  useEffect(() => {
    if (!lifecycleSession || session !== lifecycleSession) return;
    const previousInstance = serviceInstanceOf(lifecycleSession);
    const lifetime = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const update = (service: BrowserLifecycle['service']) => {
      const lastSeenRunningAt = service === 'original' ? Date.now() : undefined;
      setLifecycle(current => current?.session === lifecycleSession
        ? { ...current, service, lastSeenRunningAt: lastSeenRunningAt ?? current.lastSeenRunningAt } : current);
    };
    const check = async () => {
      const result = await observeBrowserHealth(AbortSignal.any([lifetime.signal, AbortSignal.timeout(5_000)]));
      if (lifetime.signal.aborted || currentSession() !== lifecycleSession) return;
      if (result.kind !== 'no_session' && endsSession(result)) {
        update('sign_in');
        dropSession('expired');
        return;
      }
      const nextInstance = observedInstance(result);
      if (nextInstance && nextInstance !== previousInstance) {
        update(previousInstance ? 'restarted' : 'sign_in');
        dropSession('expired');
        return;
      }
      update(nextInstance ? 'original' : result.kind === 'transport' ? 'unavailable' : 'checking');
      if (observeUntilStopped) timer = setTimeout(() => void check(), 1500);
    };
    void check();
    return () => { lifetime.abort(); clearTimeout(timer); };
  }, [session, lifecycleSession, lifecycleReply, observeUntilStopped]);
  const [feedbackProjects, setFeedbackProjects] = useState(false);
  const [workbenchReason, setWorkbenchReason] = useState<string>();
  const [menuOpen, setMenuOpen] = useState(false);
  const content = useRef<HTMLElement>(null);
  const browser = props.browserView !== undefined;
  const [route, setRoute] = useState<Route>(() => {
    if (props.browserView) return browserPageRoute(props.browserView, 1);
    const initial = window.location.hash;
    return parseRoute(initial, 1) ?? { page: 'overview', params: new URLSearchParams(), seq: 0 };
  });
  const page = route.page;
  const rawOrigin = browser ? route.params.get('from') : null;
  const origin = rawOrigin && projectId(rawOrigin) ? rawOrigin : undefined;
  const [originName, setOriginName] = useState<{ id: string; name: string }>();
  useEffect(() => {
    if (!origin || !session) return;
    let live = true;
    void listProjects(() => {
      if (!live || currentSession() !== session) throw Error('The project bookmark changed.');
    }).then(projects => {
      const project = projects.find(project => project.id === origin);
      if (live && currentSession() === session && project) setOriginName({ id: origin, name: project.name });
    }).catch(() => { /* The bookmark remains usable while a project name is unavailable. */ });
    return () => { live = false; };
  }, [origin, session]);
  const pageDestination = destinationOf(page);
  const workspacePage = pageDestination === 'service' || pageDestination === 'activity' ? pageDestination : page;
  const guidedTool = route.params.get('tool');
  const setting = settingsPage(page);
  const currentDestination = setting ? 'settings' : page === 'search' && guidedTool ? evidenceDestination(guidedTool) : pageDestination ?? page;
  // These pages print their own name, with their actions beside it.
  const ownHead = page === 'index-library' ? standalone() : browser && (page === 'projects' || setting !== undefined);
  const pageTitle = page === 'help' ? null : setting ? pageName('settings')
    : page === 'search' ? (browser ? isBrowserReviewRoute(guidedTool) ? 'Review' : 'Search and evidence' : null)
    : PAGES.find(([id]) => id === workspacePage)?.[1];
  const retained = useRef({ generation: sessionOwner.current.generation, routes: new Map<PageId, Route>() });
  if (retained.current.generation !== sessionOwner.current.generation) retained.current = { generation: sessionOwner.current.generation, routes: new Map() };
  if (session !== null) retained.current.routes.set(workspacePage, route);
  const pageRoute = (id: PageId): Route => retained.current.routes.get(id) ?? route;
  const jobRoute = pageRoute('activity');
  const jobTab = jobRoute.params.get('tab');
  const jobsTab: JobTab = jobRoute.page === 'logs' ? 'logs' : jobRoute.page === 'usage' ? 'usage'
    : jobTab === 'events' || jobTab === 'requests' ? jobTab : 'jobs';
  const logId = (key: 'job' | 'project'): string | undefined => {
    const value = jobRoute.params.get(key);
    return value !== null && isDigest(value) ? value : undefined;
  };
  const servicePage = pageRoute('service').page;
  const serviceTab: ServiceTab = servicePage === 'storage' ? 'storage' : servicePage === 'recovery' ? 'verification' : 'runtime';
  const view = (id: PageId, children: ComponentChildren): ComponentChildren => retained.current.routes.has(id)
    ? <section hidden={workspacePage !== id}><PageVisible.Provider value={workspacePage === id}>{children}</PageVisible.Provider></section> : null;
  const destination = (id: PageId, fallback: string): string => {
    if (!browser) return fallback;
    return id === 'workspace-switching'
      ? browserPath({ space: 'service', area: 'manage', view: 'agents' }) + WORKSPACE_SWITCHING_ANCHOR
      : browserPath({ space: 'service', area: 'manage', view: id });
  };
  const setPage = (id: PageId): void => {
    if (id === 'overview' && (gate.kind === 'invalid-page' || gate.kind === 'startup-error')) {
      window.location.assign(destination('overview', '#overview'));
      return;
    }
    setRoute((current) => ({ page: id, params: new URLSearchParams(), seq: current.seq + 1 }));
    const path = destination(id, `#${id}`);
    if ((browser ? window.location.pathname + window.location.hash : window.location.hash) !== path) {
      window.history.pushState(null, '', path);
    }
  };
  const navigateSearch = (tools:boolean,tool?:string):void => {
    const params=new URLSearchParams(tools?{view:'tools',...(isBrowserEvidenceRoute(tool)?{tool}:{})}:{});
    setRoute(current=>({page:'search',params,seq:current.seq+1}));
    const fragment = isBrowserEvidenceRoute(tool) && tools ? `#${tool}` : `#search${params.size ? '?' + params : ''}`;
    const path = browser ? browserPath({ space: 'service', area: 'manage', view: 'search' }) + (tools ? fragment : '') : fragment;
    if ((browser ? window.location.pathname + window.location.hash : window.location.hash) !== path) {
      window.history.pushState(null, '', path);
    }
  };
  const navigateJobs = (tab: JobTab, target?: LogTarget): void => {
    const id = tab === 'logs' || tab === 'usage' ? tab : 'activity';
    const params = new URLSearchParams();
    if (tab === 'events' || tab === 'requests') params.set('tab', tab);
    if (target?.job) params.set('job', target.job);
    if (target?.project) params.set('project', target.project);
    setRoute(current => ({ page: id, params, seq: current.seq + 1, logLabel: target?.label }));
    const anchor = '#' + id + (params.size ? '?' + params : '');
    const path = browser ? destination(id, anchor) + (params.size ? anchor : '') : anchor;
    if ((browser ? window.location.pathname + window.location.hash : window.location.hash) !== path) {
      window.history.pushState(null, '', path);
    }
  };
  const navigateCatalogItem = (selection?: { index?: string }): void => {
    const params = new URLSearchParams(selection?.index ? { index: selection.index } : {});
    setRoute(current => ({ page: 'index-library', params, seq: current.seq + 1 }));
    const path = destination('index-library', `#index-library${params.size ? '?' + params : ''}`);
    if ((browser ? window.location.pathname : window.location.hash) !== path) window.history.pushState(null, '', path);
  };
  const navigateProjects = (project?: string): void => {
    setRoute(current => ({ page: 'projects', params: new URLSearchParams(project ? { project } : {}), seq: current.seq + 1 }));
    const path = destination('projects', '#projects');
    if (window.location.pathname !== path) window.history.pushState(null, '', path);
  };
  /** The project opened last, else the only one, else the page that lists them. */
  const latest = useRef(route);
  latest.current = route;
  const [workbenchAttempt, setWorkbenchAttempt] = useState<{ route: Route; state: 'checking' | 'failed' }>();
  const pendingWorkbench = useRef<Route>();
  const openWorkbench = async (): Promise<void> => {
    const asked = latest.current;
    if (pendingWorkbench.current === asked) return;
    pendingWorkbench.current = asked;
    setWorkbenchAttempt({ route: asked, state: 'checking' });
    const current = (): boolean => latest.current === asked && currentSession() === session;
    try {
      const projects = await listProjects(() => { if (!current()) throw Error('Another page was opened.'); });
      if (!current()) return;
      const target = projects.find(({ id }) => id === rememberedProject()) ?? (projects.length === 1 ? projects[0] : undefined);
      setWorkbenchAttempt(undefined);
      if (target) window.location.assign(workbench.href(target.id));
      else navigateProjects();
    } catch {
      if (current()) setWorkbenchAttempt({ route: asked, state: 'failed' });
    } finally {
      if (pendingWorkbench.current === asked) pendingWorkbench.current = undefined;
    }
  };
  const workbench = { href: (space: string) => browserPath({ space, area: 'workbench', view: 'search' }) };
  const [settingsRead, readSettings] = useState(0);
  const [projectChanges, setProjectChanges] = useState(0);
  const navigateHelp = (params: URLSearchParams, replace: boolean): void => {
    setRoute(current => ({ page: 'help', params, seq: current.seq + 1 }));
    const path = browser ? managementBookmark(destination('help', '#help'), params)
      : destination('help', `#help${params.size ? `?${params}` : ''}`);
    const state = null;
    if (replace) window.history.replaceState(state, '', path);
    else window.history.pushState(state, '', path);
  };

  useEffect(() => {
    const onLocation = (): void => {
      if (browser) {
        const { pathname, hash } = window.location;
        const parsed = parseBrowserPath(pathname);
        if (parsed?.space === 'service' && parsed.area === 'manage') {
          // An address that names an item can arrive in a tab that shows its page already.
          const items = parsed.view === 'index-library' || parsed.view === 'projects';
          const leave = (): void => window.history.replaceState(window.history.state, '', pathname);
          const once = items && opensOnce(pathname, hash);
          const from = managementBookmarkParams(parsed.view, hash).get('from');
          if (items && hash && !once && (!from || !projectId(from))) leave();
          const next = browserPageRoute(parsed.view, 0);
          if (once) leave();
          setRoute(current => ({ ...next, seq: current.seq + 1 }));
        }
      } else setRoute(current => parseRoute(window.location.hash, current.seq + 1) ?? current);
    };
    const event = browser ? 'popstate' : 'hashchange';
    window.addEventListener(event, onLocation);
    return () => window.removeEventListener(event, onLocation);
  }, [browser]);

  // Observe session revocation before mounted controls can issue a request.
  // A passive listener can miss an immediate native auth-ended notification.
  useLayoutEffect(() => {
    let checking: AbortController | undefined;
    const unsubscribe = onSessionChange((next, end) => {
      setSession(next);
      checking?.abort();
      if (next !== null) return;
      if (end || !browser) {
        setGate(previous => previous ?? { kind: end ?? 'expired' });
        return;
      }
      // A dropped browser session without a reason must not imply an expired credential.
      setGate(previous => previous ?? { kind: 'opening' });
      const probe = new AbortController();
      checking = probe;
      void observeBrowserHealth(AbortSignal.any([probe.signal, AbortSignal.timeout(5_000)])).then(result => {
        if (probe.signal.aborted || currentSession() !== null) return;
        const kind = browserServiceUnreachable(result) ? 'service-unreachable'
          : result.kind !== 'no_session' && endsSession(result) ? 'expired' : 'none';
        setGate(previous => previous?.kind === 'opening' ? { kind } : previous);
      });
    });
    return () => { checking?.abort(); unsubscribe(); };
  }, [browser]);

  const pendingSignOut = useRef<BrowserSession>();
  const [signOut, setSignOut] = useState<{ owner: BrowserSession; state: 'pending' | 'unconfirmed' }>();
  const signOutState = signOut?.owner === session ? signOut?.state : undefined;
  const signOutBrowser = async (): Promise<void> => {
    if (session?.kind !== 'browser' || currentSession() !== session || pendingSignOut.current) return;
    pendingSignOut.current = session;
    setSignOut({ owner: session, state: 'pending' });
    try {
      const reply = await sendBrowserPost('/admin/api/v1/session/logout', undefined, AbortSignal.timeout(5_000));
      if (currentSession() !== session) return;
      if (reply.status === 204) {
        setSignOut(undefined);
        if (latest.current.page === 'help') setPage('overview');
        dropSession('logged_out');
      } else setSignOut({ owner: session, state: 'unconfirmed' });
    } catch {
      if (currentSession() === session) setSignOut({ owner: session, state: 'unconfirmed' });
    } finally {
      pendingSignOut.current = undefined;
    }
  };

  const endWith = (next: Gate): void => {
    setGate(next);
    void logout();
  };

  const openDestination = (id: NavigationEntry['id']): void => {
    if (id === 'workbench') { void openWorkbench(); return; }
    const name = MAIN_DESTINATIONS.find(entry => entry.id === id)?.title;
    const tool = EVIDENCE_TOOLS.find(group => group.title === name)?.entries[0][0];
    if (tool) navigateSearch(true, tool);
    else setPage(DESTINATIONS.find(entry => entry.id === id)!.browser);
  };

  const titleBar = appearanceTitleBar<ComponentChildren>((tag, attrs, ...children) => h(tag, attrs, ...children), page === 'help' ? 'AIRK Help' : 'AIRK Management', undefined,
    browser && session !== null ? <button type="button" class="sign-out" aria-describedby="browser-sign-out-note"
      disabled={signOutState === 'pending'} onClick={() => void signOutBrowser()}>
      {signOutState === 'pending' ? 'Signing out…' : 'Sign out'}
    </button> : null);

  return (
    <>{titleBar}<div class={'layout admin-console wk-theme' + (browser ? ' browser-management' : '')}>
      <header class={browser ? 'admin-mobile-menu' : undefined}>
        {!browser && <span class="muted instance">Local service</span>}
        <button class="secondary console-menu" type="button" aria-controls="console-navigation" aria-expanded={menuOpen} onClick={() => setMenuOpen(open => !open)}>Menu</button>
        {!browser && session && <button type="button" class="small secondary" onClick={() => endWith({ kind: 'logged_out' })}>Close connection</button>}
      </header>
      <nav id="console-navigation" class={'wk-navigation' + (menuOpen ? ' menu-open' : '')} aria-label="AIRK main navigation">
        {session === null && <p class="muted small">Open a session to use these pages.</p>}
        {(browser ? BROWSER_GROUPS : NATIVE_GROUPS).map(group => <section class="console-nav-group" key={group.title} aria-label={group.title}>
          <h2>{group.title}</h2>
          {group.entries.map(({ id, label, icon }) => <button key={id} type="button" title={label} aria-label={label}
            class={`nav${id === currentDestination ? ' current' : ''}${id === 'code' ? ' nav-divider' : id === 'help' ? ' nav-help' : ''}`}
            aria-current={id === currentDestination ? 'page' : undefined}
            aria-describedby={id === 'workbench' && workbenchReason ? 'overview-workbench-reason' : undefined}
            disabled={(session === null && id !== 'overview' && id !== 'help') || (id === 'workbench' && Boolean(workbenchReason))}
            onClick={() => { openDestination(id); setMenuOpen(false); content.current?.focus(); }}>
            <svg class="destination-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65"
              stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={icon} /></svg><span class="nav-label">{label}</span>
          </button>)}
          {group.title === 'Open' && workbenchReason && <p class="muted small" id="overview-workbench-reason">{workbenchReason}</p>}
        </section>)}
      </nav>
      <main ref={content} tabIndex={-1} aria-label={session === null ? 'Management session' : 'Admin workspace'}>
        {browser && session !== null && <div class="admin-sign-out-note" id="browser-sign-out-note">
          Signing out closes access in every AIRK tab in this browser. Run <code>airk open</code> to open AIRK again.
          {' '}Any agent already working keeps running. Reopen AIRK to answer its permission questions.
          {signOutState === 'unconfirmed' && <p class="alert" role="alert">AIRK could not confirm sign-out. Choose Sign out to try again.</p>}
        </div>}
        {session === null ? page === 'help'
          ? <BundledHelp params={route.params} seq={route.seq} onNavigate={navigateHelp}
            destinations={{ management: { open: () => setPage('overview') }, report: {
              label: 'Report a problem', instruction: 'Open a project in Workbench, then open Help and choose Report a problem to prepare a draft.',
            } }} />
          : <>
            {pageTitle && <p class="admin-breadcrumb">Management <span aria-hidden="true">/</span> <strong>{pageTitle}</strong></p>}
            <section class="panel gate admin-session-gate" aria-label="AIRK session">
              <SessionNotice gate={gate} browser={browser} service={lifecycle?.service} onHelp={() => setPage('help')} onRetry={() => gate.kind === 'service-unreachable' ? window.location.reload() : setPage('overview')} />
            </section>
            {lifecycle && <BrowserLifecycleStatus observation={lifecycle} />}
          </>
          : <div key={sessionOwner.current.generation}>
        {pageTitle && !ownHead ? <><p class="admin-breadcrumb">Management <span aria-hidden="true">/</span> <strong>{pageTitle}</strong></p><h1>{pageTitle}</h1></> : null}
        {workbenchAttempt?.route === route && (workbenchAttempt.state === 'checking'
          ? <p role="status">Checking projects for Workbench…</p>
          : <p class="alert" role="alert">AIRK could not check your projects. Choose Open Workbench to try again or{' '}
            <button type="button" class="link" onClick={() => navigateProjects()}>open Projects</button>.</p>)}
        {origin && <p><a href={browserPath({ space: origin, area: 'manage', view: 'overview' })}>
          Back to {originName?.id === origin ? originName.name : 'project'}
        </a></p>}
        {page !== 'help' && <>
          {lifecycle && <BrowserLifecycleStatus observation={lifecycle} showService={page !== 'service'} />}
          <PreparedActions recoveryInPage={page === 'service' && lifecycle?.unknown
            ? preparationOf(lifecycle.result)?.preparation.preparation : undefined} />
        </>}
        {destinationOf(page) === 'agents' ? <div class="actions" aria-label="Agents views">{(['agents', 'agent-settings'] as const).map(id =>
          <button type="button" class={page === id ? '' : 'secondary'} aria-current={page === id ? 'page' : undefined} onClick={() => setPage(id)}>{PAGES.find(entry => entry[0] === id)![1]}</button>)}</div> : null}
        {view('overview', <Overview onIndexes={() => setPage('index-library')} onActivity={() => setPage('activity')}
          onService={() => setPage('service')} onAgents={() => setPage('agents')} onOpenIndex={index => navigateCatalogItem({ index })}
          onWorkbench={browser ? () => void openWorkbench() : undefined}
          onWorkbenchReason={browser ? setWorkbenchReason : undefined}
          onAddFolder={() => {
            setRoute(current => ({ page: 'index-library', params: new URLSearchParams({ view: 'add' }), seq: current.seq + 1 }));
            window.history.pushState(null, '', destination('index-library', '#index-library'));
          }} />)}
        {browser && view('projects', <ProjectsPage wanted={pageRoute('projects').params.get('project')} seq={pageRoute('projects').seq}
          preferred={rememberedProject()} workbench={workbench} onOpenIndex={index => navigateCatalogItem({ index })}
          onChanged={() => setProjectChanges(value => value + 1)} onAddFolder={() => {
            setRoute(current => ({ page: 'index-library', params: new URLSearchParams({ view: 'add' }), seq: current.seq + 1 }));
            window.history.pushState(null, '', destination('index-library', '#index-library'));
          }} />)}
        {view('index-library', <IndexLibrary params={pageRoute('index-library').params} seq={pageRoute('index-library').seq}
          workbench={browser ? workbench : undefined} onProjects={browser ? navigateProjects : undefined} changes={projectChanges} preferred={browser ? rememberedProject() : null}
          onActivity={job => job ? navigateJobs('jobs', { job }) : setPage('activity')} onOpenItem={navigateCatalogItem} />)}
        {view('activity', <JobsAndLogs tab={jobsTab} initialJob={jobsTab === 'jobs' ? logId('job') : undefined} target={{ job: logId('job'), project: logId('project'), label: jobRoute.logLabel }}
          onTab={navigateJobs} usage={<Usage />} />)}
        {view('agents', <Agents showInventory={browser} />)}
        {browser && setting && <>
          <PageHead title={pageName('settings')}><button type="button" class="secondary" onClick={() => readSettings(value => value + 1)}>Refresh</button></PageHead>
          <PageTabs label="Settings views" tabs={SETTINGS} current={setting} choose={id => setPage(id)} />
        </>}
        {browser && view('workspace-switching', <WorkspaceDefaults reload={settingsRead} />)}
        {view('agent-settings', browser
          ? <AdminAgentProfiles onAgents={() => setPage('agents')} />
          : <><AdminAgentProfiles onAgents={() => setPage('agents')} /><AgentSettings /></>)}
        {view('service', <ServiceWorkspace tab={serviceTab} onTab={tab => setPage(serviceTabRoutes[tab])}
          openingHealth={props.openingHealth?.owner === session ? props.openingHealth.observation : undefined}
          serviceObservation={lifecycleSession === session && observeUntilStopped && lifecycle
            ? { state: lifecycle.service, lastSeenRunningAt: lifecycle.lastSeenRunningAt } : undefined}
          onLifecycle={action => endWith({ kind: action === 'stop' ? 'stopped' : 'restarted' })}
          lifecyclePending={lifecycleSession === session && observeUntilStopped}
          onBrowserLifecycle={session.kind === 'browser' ? (action, result, unknown, accepted) =>
            setLifecycle(previous => ({ session, action, result, unknown, accepted, at: Date.now(), service: 'checking',
              lastSeenRunningAt: previous?.session === session ? previous.lastSeenRunningAt ?? props.serviceObservedAt : props.serviceObservedAt,
            })) : undefined}
        />)}
        {browser && page === 'records' && <div key={settingsRead}><BrowserRecordSettings /><BrowserProjects purpose="records" /></div>}
        {browser && page === 'scoring' && <div key={settingsRead}><BrowserScoringStatus allowDownload={false} /></div>}
        {view('search', browser ? <BrowserProjects purpose={isBrowserReviewRoute(pageRoute('search').params.get('tool')) ? 'review' : 'search'}
          tool={pageRoute('search').params.get('tool')} />
          : <SearchWorkspace route={pageRoute('search')} onView={navigateSearch} />)}
        {view('help', <>
          {browser ? <BrowserServiceHelp params={pageRoute('help').params} seq={pageRoute('help').seq} onNavigate={navigateHelp}
            destinations={{ ...browserHelpDestinations(), report: { open: () => {
              setFeedbackProjects(true);
              requestAnimationFrame(() => document.getElementById('help-report-draft')?.focus());
            } } }}
            reportPanel={page === 'help' && feedbackProjects ? <section id="help-report-draft" class="panel" tabIndex={-1}>
              <h2>Report a problem</h2><BrowserProjects purpose="feedback" />
            </section> : undefined} /> : <Help params={pageRoute('help').params} seq={pageRoute('help').seq} onNavigate={navigateHelp}
            destinations={{ indexes: { open: () => setPage('index-library') }, workbench: { open: () => setPage('search') },
              management: { open: () => setPage('overview') },
              report: { label: 'Report a problem', instruction: 'Run AIRK: Feedback and Issue Reporting in the VS Code Command Palette to prepare a draft.' },
            }} />}
        </>)}
          </div>}
      </main>
    </div></>
  );
}
