// SPDX-License-Identifier: Apache-2.0
// The browser shell: Workbench, Admin and Help below one header. Help works
// without a session, without an index and while the service is stopped.
import { openPopup } from '../../ui/src/popup';
import type { ComponentChildren, JSX } from 'preact';
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { Opening } from '../../ui/src/evidence/host';
import type { WorkbenchHandle } from '../../ui/src/evidence/mount';
import { APPEARANCES, applyAppearance, type Appearance, type BrowserAppearance } from '../../ui/src/appearance';
import { ADD_FOLDER, landingPage, pathOf, placeAt, type Place } from './address';
import { observeBrowserHealth, observedInstance, onServiceReach, serviceAnswers, SIGN_OUT_MS, signOutBrowsers, takeOpening } from './api';
import { endsSession } from './envelope';
import { HelpPage } from './help/HelpPage';
import { Icon, Logo } from './icons';
import { discardedAtEnd } from './kept';
import { AdminPage, LIST, type View } from './manage/AdminPage';
import { createUsageMemory } from './manage/usageData';
import type { SignOutState } from './manage/Diagnostics';
import { approvedFolders } from './manage/catalog';
import { Button, Command, Notice } from './manage/parts';
import { Link, type Go } from './navigation';
import { adoptBrowserSpace, announceSignOut, confirmBrowserSignOut, currentSession, doubtBrowserSession, dropSession, onBrowserNews, onSessionChange, type SessionEnd } from './session';
import { forgetWorkbenchViews } from './workbenchKept';
import { WorkbenchPage } from './WorkbenchPage';

/** `opening` waits for the first answer. `stopped` never had one, and `signed_out` needs a new sign-in. */
export type Gate = 'opening' | 'ready' | 'stopped' | 'signed_out';
const RETRY_MS = 3000, IDLE_MS = 10_000;
/** Why the page asks the service for its state and, with that, whether this session goes on. */
type Why = 'open' | 'retry' | 'idle' | 'return' | 'doubt';
const viewIn = (state: unknown): View => (state as { view?: View } | null)?.view ?? LIST;
const TITLES = { workbench: 'Workbench', folders: 'Folders', groups: 'Groups', diagnostics: 'Diagnostics', agents: 'Agent setup', usage: 'Usage', help: 'Help' } as const;
export const titleOf = (place: Place): string => 'page' in place && place.page in TITLES ? `${TITLES[place.page as keyof typeof TITLES]} - AIRK` : 'AIRK';

export function App({ appearance, first, opening: name }: { appearance: BrowserAppearance; first: { path: string; view: View }; /** The one-use name of a CLI opening. */ opening: string | null }): JSX.Element {
  const [path, setPath] = useState(first.path), [view, setView] = useState<View>(first.view), [gate, setGate] = useState<Gate>('opening');
  const [opening, setOpening] = useState<Opening | null>(null), [opened, setOpened] = useState(name === null), [answers, setAnswers] = useState(serviceAnswers()), [epoch, setEpoch] = useState(0), [seen, setSeen] = useState(0), [checking, setChecking] = useState(false);
  const [covered, setCovered] = useState(false), [end, setEnd] = useState<SessionEnd | undefined>();
  /** When the person came back to this page. What it shows from before that is old until it was read again. */
  const [returned, setReturned] = useState(0), [signingOut, setSigningOut] = useState<SignOutState['state']>('none');
  const main = useRef<HTMLElement>(null), held = useRef<WorkbenchHandle | null>(null), moved = useRef(false), hidden = useRef<{ focus: Element | null } | null>(null), place = placeAt(path), stopped = gate === 'stopped' || gate === 'ready' && !answers;

  const usage = useRef(createUsageMemory());
  const sharingVisits = useRef(new Map<number, View>()), nextVisit = useRef(0);
  const savedView = (next: View) => {
    if (next.name !== 'sharing' || !next.fromUsage) return { view: next };
    const visit = ++nextVisit.current;
    sharingVisits.current.set(visit, next);
    return { visit };
  };
  const go: Go = useCallback((to, firstView) => {
    const [target, fragment] = to.split('#') as [string, string?], next: View = firstView ?? (fragment === ADD_FOLDER.slice(1) ? { name: 'add' } : LIST);
    history.pushState(savedView(next), '', target);
    moved.current = true;
    setPath(target); setView(next);
  }, []);
  const show = useCallback((next: View) => {
    // Another choice in the same view replaces it, so that Back leaves the view.
    const same = next.name === 'sharing' && next.fromUsage ? true : viewIn(history.state).name === next.name;
    if (same) sharingVisits.current.delete(history.state?.visit);
    history[same ? 'replaceState' : 'pushState'](savedView(next), '');
    moved.current = !same;
    setView(next);
  }, []);
  useEffect(() => {
    const back = () => { moved.current = true; setPath(location.pathname); setView(sharingVisits.current.get(history.state?.visit) ?? viewIn(history.state)); };
    window.addEventListener('popstate', back);
    return () => window.removeEventListener('popstate', back);
  }, []);
  // `turn` numbers the checks, and only the newest counts. `broken`: AIRK did not answer since the last good check.
  // `old`: the page came back and was not read since. `settling`: until when a sign-out that a tab sent can still be without an outcome.
  const turn = useRef(0), asking = useRef(false), broken = useRef(true), doubt = useRef(false), old = useRef(false), settling = useRef(0);
  const cover = () => {
    hidden.current ??= { focus: document.activeElement };
    held.current?.suspend('hidden'); setCovered(true);
  };
  const uncover = () => {
    if (!hidden.current) return;
    setCovered(false);
    if (document.visibilityState === 'visible') held.current?.resume();
  };
  useLayoutEffect(() => {
    if (covered || !hidden.current) return;
    const { focus } = hidden.current;
    hidden.current = null;
    if (focus instanceof HTMLElement && focus !== document.body && document.activeElement === document.body) focus.focus({ preventScroll: true });
  }, [covered]);

  const look = useCallback(async (why: Why) => {
    const mine = ++turn.current;
    asking.current = true;
    if (why === 'open' || why === 'retry') setChecking(true);
    const reply = await observeBrowserHealth(AbortSignal.timeout(5000));
    if (mine !== turn.current) return;
    if (reply.kind !== 'ok' && reply.kind !== 'no_session' && endsSession(reply)) {
      // The sign-out of this tab took effect, although its answer was lost. The same call says whether it is saved.
      const saved = doubt.current ? await signOutBrowsers() : null;
      if (mine === turn.current) dropSession(saved === null ? 'expired' : saved === 'unsaved' ? 'logged_out_unsaved' : 'logged_out');
      return;
    }
    asking.current = false; setChecking(false);
    if (reply.kind !== 'ok') { setGate(now => now === 'opening' || why === 'open' || why === 'retry' ? 'stopped' : now); return; }
    const instance = observedInstance(reply), session = currentSession(), back = broken.current;
    // A break in the connection to the same service ends nothing: its late answers still count. A restarted service has the same user, so the question stays, and its evidence is read again.
    const fresh = session === null || session.serviceInstance !== instance;
    if (fresh) { held.current?.suspend('leaving'); adoptBrowserSpace('service', instance); }
    broken.current = false; doubt.current = false;
    setGate('ready');
    if (settling.current <= Date.now()) uncover();
    // The question of the CLI was asked once. After a break the saved view returns.
    if (fresh || back) { setOpening(null); setEpoch(now => now + 1); }
    else if (old.current || why === 'return' || why === 'doubt') setSeen(now => now + 1);
    old.current = false;
  }, []);
  useEffect(() => onServiceReach(now => {
    setAnswers(now);
    if (!now) broken.current = true;
    // Another request got the first answer after the break.
    else if (!asking.current && currentSession() !== null) void look('return');
  }), []);
  // The evidence goes before the page changes, and the tab keeps no question. The Workbench need not be on the screen.
  useEffect(() => onSessionChange((session, how) => {
    if (session !== null) { setEnd(undefined); return; }
    turn.current++; asking.current = false; doubt.current = old.current = false; settling.current = 0; hidden.current = null;
    held.current?.endSession(); forgetWorkbenchViews();
    usage.current = createUsageMemory(); sharingVisits.current.clear();
    if (history.state?.visit !== undefined) { history.replaceState({ view: LIST }, ''); setView(LIST); }
    setChecking(false); setCovered(false); setGate('signed_out');
    setEnd(before => before === 'logged_out_unsaved' ? before : how);
  }), []);
  useEffect(() => onBrowserNews((news, own) => {
    if (news === 'changed') { setSeen(now => now + 1); return; }
    cover();
    // The tab that sent it says how it ended. When that tab is closed instead, the answer would have come by then.
    if (news === 'sent') { settling.current = Date.now() + SIGN_OUT_MS + 2_000; return; }
    settling.current = 0; doubt.current ||= own;
    void look('doubt');
  }), []);
  // The shell sends the sign-out and tells the other tabs, whichever page is open when its answer arrives.
  const signOut = useCallback(async () => {
    const started = Date.now();
    setSigningOut('sent'); announceSignOut(started);
    const outcome = await signOutBrowsers();
    setSigningOut(outcome === 'unknown' ? 'unsure' : 'none');
    // It may have taken effect. Every tab stays covered and asks.
    if (outcome === 'unknown') doubtBrowserSession(started); else confirmBrowserSignOut(started, outcome !== 'unsaved');
  }, []);

  const hold = useCallback((workbench: WorkbenchHandle | null) => { held.current = workbench; if (hidden.current) workbench?.suspend('hidden'); }, []);
  useEffect(() => { void look('open'); }, []);
  // A page that nobody looks at shows and holds no evidence. On the return it is read again, and the session is checked.
  useEffect(() => {
    let blurred = false;
    const onReturn = () => {
      if (currentSession() === null) return;
      old.current = true; setReturned(Date.now());
      void look(hidden.current ? 'doubt' : 'return');
    };
    const seenNow = () => {
      if (document.visibilityState === 'hidden') { held.current?.suspend('hidden'); return; }
      blurred = false;
      if (!hidden.current) held.current?.resume();
      onReturn();
    };
    const away = () => { blurred = true; };
    const focused = () => {
      if (!blurred || document.visibilityState !== 'visible') return;
      blurred = false;
      onReturn();
    };
    const left = () => held.current?.suspend('leaving');
    const back = (event: PageTransitionEvent) => { if (!event.persisted) return; if (held.current) held.current.resume(); else void look('open'); };
    document.addEventListener('visibilitychange', seenNow);
    window.addEventListener('blur', away);
    window.addEventListener('focus', focused);
    window.addEventListener('pagehide', left);
    window.addEventListener('pageshow', back);
    return () => { document.removeEventListener('visibilitychange', seenNow); window.removeEventListener('blur', away); window.removeEventListener('focus', focused); window.removeEventListener('pagehide', left); window.removeEventListener('pageshow', back); };
  }, []);
  // The one timer of the page: it looks for a service that is away, and it notices the end of a session that nobody uses.
  const pace = gate === 'opening' || gate === 'signed_out' ? null : stopped ? 'retry' : covered ? 'doubt' : 'idle';
  useEffect(() => {
    if (pace === null) return;
    const timer = setInterval(() => { if (document.visibilityState === 'visible' && !asking.current) void look(pace); }, pace === 'idle' ? IDLE_MS : RETRY_MS);
    return () => clearInterval(timer);
  }, [pace]);
  // The name works once. The Workbench waits for the answer, so that an older view never shows first.
  useEffect(() => {
    if (gate !== 'ready' || opened) return;
    void takeOpening(name!).then(found => { setOpening(found as Opening | null); setOpened(true); });
  }, [gate, opened]);
  useEffect(() => {
    if (gate !== 'ready' || place.page !== 'landing') return;
    let current = true;
    void approvedFolders().then(folders => {
      if (!current) return;
      // Without an answer about the folders, Admin says what is wrong.
      const target = pathOf(folders.ok ? landingPage(folders.value) : 'folders');
      history.replaceState({ view: LIST }, '', target);
      setPath(target); setView(LIST);
    });
    return () => { current = false; };
  }, [gate, place.page, epoch]);

  const heading = JSON.stringify([path, view]);
  useLayoutEffect(() => {
    document.title = titleOf(place);
    if (!moved.current) return;
    moved.current = false;
    window.scrollTo(0, 0);
    if (place.page === 'usage' || view.name === 'sharing' && view.fromUsage) main.current?.scrollTo(0, 0);
    // The most specific heading that is on the page now names it for a screen reader.
    (main.current?.querySelector<HTMLElement>('h2[tabindex]') ?? main.current?.querySelector<HTMLElement>('h1') ?? main.current)?.focus({ preventScroll: true });
  }, [heading]);

  const area = areaOf(place);
  useEffect(() => { if (area !== 'workbench') setOpening(null); }, [area]);
  return <>
    <a class="skip" href="#main" onClick={event => { event.preventDefault(); main.current?.focus(); }}>Skip to the page</a>
    <header class="bar">
      <Link to={pathOf('workbench')} go={go} look="brand"><Logo /><span>AIRK</span></Link>
      <nav aria-label="AIRK"><Link to={pathOf('workbench')} go={go} current={area === 'workbench'}>Workbench</Link><Link to={pathOf('folders')} go={go} current={area === 'admin'}>Admin</Link><Link to={pathOf('help')} go={go} current={area === 'help'}>Help</Link></nav>
      <span class="grow" />
      <span class={`service ${stopped || gate === 'signed_out' ? 'away' : ''}`} role="status">{stopped ? 'Local service stopped' : gate === 'signed_out' ? 'Signed out' : gate === 'opening' ? 'Connecting' : 'Local service running'}</span>
      <AppearanceMenu appearance={appearance} />
    </header>
    {stopped && gate === 'ready' && area !== 'help' && <Stopped checking={checking} check={() => look('retry')} />}
    <main id="main" ref={main} tabIndex={-1} class={area === 'workbench' && gate === 'ready' ? 'fill' : undefined}>
      {place.page === 'help' ? <HelpPage topic={place.topic} go={go} />
        : place.page === 'unknown' ? <Panel title="This page does not exist"><p>The address may come from an earlier version of AIRK.</p><p><Link to={pathOf('folders')} go={go} look="button primary"><span>Open Admin</span></Link></p></Panel>
        : gate === 'signed_out' ? <SignedOut unsaved={end === 'logged_out_unsaved'} page={place.page === 'workbench' || place.page === 'landing' ? 'workbench' : place.page === 'diagnostics' ? 'diagnostics' : 'admin'} />
        : gate === 'stopped' ? <Panel title="AIRK is not running"><p>Your folders and indexes are safe. Start the local service, and this page continues by itself:</p><Command>airk service start</Command>
          <div class="actions"><Button busy={checking} onClick={() => void look('retry')}>Check again</Button><Link to={pathOf('help') + '/troubleshooting'} go={go} look="button link"><span>Troubleshooting</span></Link></div></Panel>
        : gate === 'opening' || place.page === 'landing' ? <div class="page"><p class="muted" role="status">Opening AIRK…</p></div>
        : <>
          {covered && <Panel title="Checking access"><p role="status">AIRK was asked to sign out all browsers. This page continues when AIRK confirms that this browser is still signed in.</p></Panel>}
          <div class="content" hidden={covered}>
            {place.page !== 'workbench' ? <AdminPage usage={usage.current} usageSession={epoch} usageAvailable={!stopped} page={place.page} view={view} show={show} go={go} epoch={epoch + seen} doubted={returned} signOut={{ state: signingOut, send: () => void signOut(), clear: () => setSigningOut('none') }} />
              : opened ? <WorkbenchPage key={epoch} go={go} opening={opening} hold={hold} /> : <div class="page"><p class="muted" role="status">Opening your search…</p></div>}
          </div>
        </>}
    </main>
  </>;
}
const areaOf = ({ page }: Place): 'workbench' | 'admin' | 'help' | null =>
  page === 'workbench' || page === 'help' ? page : page === 'landing' || page === 'unknown' ? null : 'admin';

const Panel = ({ title, children }: { title: string; children: ComponentChildren }): JSX.Element =>
  <div class="page"><section class="card panel"><h1 tabIndex={-1}>{title}</h1>{children}</section></div>;

/** `unsaved`: the service could not write the sign-out down, so it holds only until the service restarts. */
function SignedOut({ page, unsaved }: { page: string; unsaved: boolean }): JSX.Element {
  const [state, setState] = useState<'open' | 'busy' | 'failed' | 'saved'>('open'), { drafts, unsure } = discardedAtEnd();
  const save = async () => { setState('busy'); const reply = await signOutBrowsers(); setState(reply === 'saved' || reply === 'ended' ? 'saved' : 'failed'); };
  return <Panel title="Sign in to AIRK">
    {unsaved && (state === 'saved' ? <Notice tone="good">The sign-out of all browsers is saved.</Notice>
      : <Notice tone="bad" action={<Button look="link" busy={state === 'busy'} onClick={() => void save()}>Save the sign-out</Button>}>All browsers are signed out, but AIRK could not save that. After a restart of the service, an old sign-in of another browser could work again.{state === 'failed' && ' AIRK still could not save it.'}</Notice>)}
    <p>This browser is signed out. Run this command to open the page again:</p><Command>{`airk open ${page}`}</Command>
    {drafts && <p>What you had typed and not saved was discarded.</p>}
    {unsure.length > 0 && <p>It is not known whether AIRK finished: {unsure.join(', ')}. Look at the page after you sign in.</p>}
  </Panel>;
}

function Stopped({ checking, check }: { checking: boolean; check(): Promise<void> }): JSX.Element {
  return <div class="stopped"><Notice tone="bad" action={<Button look="link" busy={checking} onClick={() => void check()}>Check again</Button>}>
    <strong>AIRK does not answer.</strong> What you see may be out of date. Start the service, and this page continues by itself. <Command>airk service start</Command></Notice></div>;
}

const NAMES: Record<Appearance, string> = { system: 'Follow system', light: 'Light', dark: 'Dark' };
export function AppearanceMenu({ appearance }: { appearance: BrowserAppearance }): JSX.Element {
  const [choice, setChoice] = useState(appearance.read()), [open, setOpen] = useState(false), box = useRef<HTMLDivElement>(null), button = useRef<HTMLButtonElement>(null);
  useEffect(() => appearance.subscribe(setChoice), []);
  useLayoutEffect(() => applyAppearance(document.documentElement, choice), [choice]);
  const panel = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (!open || !panel.current) return;
    const release = openPopup(panel.current, button.current, () => setOpen(false));
    panel.current.querySelector<HTMLElement>('[aria-checked=true]')?.focus({ preventScroll: true });
    return release;
  }, [open]);
  useEffect(() => {
    if (!open) return;
    const outside = (event: Event) => { if (event.target instanceof Node && !box.current?.contains(event.target)) setOpen(false); };
    document.addEventListener('pointerdown', outside);
    return () => document.removeEventListener('pointerdown', outside);
  }, [open]);
  const close = () => { setOpen(false); button.current?.focus({ preventScroll: true }); };
  const keys = (event: KeyboardEvent) => {
    if (event.key === 'Escape' && open) { event.preventDefault(); close(); return; }
    if (event.key === 'Tab') { setOpen(false); return; }
    const items = [...box.current!.querySelectorAll<HTMLElement>('[role=menuitemradio]')], at = items.indexOf(document.activeElement as HTMLElement);
    const next = event.key === 'ArrowDown' ? (at + 1) % items.length : event.key === 'ArrowUp' ? (at + items.length - 1) % items.length : event.key === 'Home' ? 0 : event.key === 'End' ? items.length - 1 : -1;
    if (!open || next < 0) return;
    event.preventDefault(); items[next]!.focus();
  };
  return <div class="appearance" ref={box} onKeyDown={keys}>
    <button ref={button} type="button" aria-haspopup="menu" aria-expanded={open ? 'true' : 'false'} aria-label={`Appearance: ${NAMES[choice]}`} onClick={() => setOpen(now => !now)}><Icon name="sun" /><span>{NAMES[choice]}</span><Icon name="chevron" size={14} /></button>
    {open && <div class="menu" popover="manual" ref={panel}><p id="appearance-title">Appearance</p>
      <div role="menu" aria-labelledby="appearance-title" aria-describedby="appearance-note">{APPEARANCES.map(item => <button key={item} type="button" role="menuitemradio" tabIndex={-1} aria-checked={item === choice ? 'true' : 'false'}
        onClick={() => { appearance.write(item); setChoice(item); close(); }}><Icon name="check" /><span>{NAMES[item]}</span></button>)}</div>
      <p id="appearance-note" class="muted">Applies to AIRK in this browser. High contrast takes priority.</p></div>}
  </div>;
}
