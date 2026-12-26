// SPDX-License-Identifier: Apache-2.0
// Admin, Help and local setup in one editor tab. The pages are the ones of the
// browser. This file draws the header and moves between them.
import { render, type JSX } from 'preact';
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { ADD_FOLDER, pathOf, placeAt, type ManagePage } from '../../../admin/src/address';
import { HelpPage } from '../../../admin/src/help/HelpPage';
import { Logo } from '../../../admin/src/icons';
import { ADMIN_TABS, AdminPage, LIST, type View } from '../../../admin/src/manage/AdminPage';
import { createUsageMemory } from '../../../admin/src/manage/usageData';
import { onSessionChange } from '../../../admin/src/session';
import { Link, type Go } from '../../../admin/src/navigation';
import { setPageHost } from '../../../admin/src/pageHost';
import { SETUP_PATH } from '../views/protocol';
import { AppearanceMenu, followTheme } from './appearance';
import { editorPages } from './pages';
import { ActionMenu, Away, ServiceStep, useConnection } from './parts';
import { act, app, followService, initial, keep, kept, onCommand, ready } from './port';
import { SetupPage } from './setupPage';
import './admin.css';

type At = { path: string; view: View };
/** `#add` names the Add folder form of Folders. An address without a page of this tab shows Folders. */
function placed(to: string): At {
  const [path, fragment] = to.split('#') as [string, string?], page = path === SETUP_PATH ? 'setup' : placeAt(path).page;
  return page === 'landing' || page === 'unknown' || page === 'workbench' ? { path: pathOf('folders'), view: LIST }
    : { path, view: fragment === ADD_FOLDER.slice(1) ? { name: 'add' } : LIST };
}
const saved = kept<At>();
const first: At = initial.path !== '' ? placed(initial.path) : typeof saved?.path === 'string' ? { path: placed(saved.path).path, view: saved.view ?? LIST } : placed('');

function Admin(): JSX.Element {
  const [at, setAt] = useState(first), [changes, setChanges] = useState(0), [returned, setReturned] = useState(0), connection = useConnection(), shown = useRef(false), moved = useRef(false), main = useRef<HTMLElement>(null);
  // A tab that VS Code restored waits for a press before it runs the installer's review.
  const asked = useRef(initial.path === SETUP_PATH);
  if (connection.open) shown.current = true;
  const usage = useRef(createUsageMemory());
  useLayoutEffect(() => onSessionChange(session => { if (session === null) usage.current = createUsageMemory(); }), []);
  const go: Go = useCallback((to, firstView) => {
    if (to !== SETUP_PATH && placeAt(to.split('#')[0]!).page === 'workbench') { act({ kind: 'workbench', opening: null }); return; }
    asked.current = to === SETUP_PATH;
    moved.current = true;
    const target = placed(to);
    setAt(firstView ? { ...target, view: firstView } : target);
  }, []);
  const show = useCallback((view: View) => { moved.current = true; setAt(now => ({ ...now, view })); }, []);
  useLayoutEffect(() => onCommand(command => {
    if (command.type === 'go') go(command.path);
    else if (command.type === 'changed' || command.type === 'shown') {
      setReturned(Date.now());
      setChanges(now => now + 1);
    }
  }), []);
  useEffect(() => keep(at.view.name === 'skill-review' || (at.view.name === 'sharing' && at.view.fromUsage) ? { ...at, view: LIST } : at), [at]);
  const heading = JSON.stringify(at);
  useLayoutEffect(() => {
    if (!moved.current) return;
    moved.current = false;
    main.current?.scrollTo(0, 0);
    (main.current?.querySelector<HTMLElement>('h2[tabindex], h1') ?? main.current)?.focus({ preventScroll: true });
  }, [heading]);

  const setup = at.path === SETUP_PATH, place = setup ? null : placeAt(at.path), page = place?.page;
  return <>
    <a class="skip" href="#main" onClick={event => { event.preventDefault(); main.current?.focus(); }}>Skip to the page</a>
    <header class="bar">
      <Link to={pathOf('folders')} go={go} look="brand"><Logo /><span>AIRK</span></Link>
      <nav aria-label="Admin">{ADMIN_TABS.map(([name, label]) => <Link key={name} to={pathOf(name)} go={go} current={page === name}>{label}</Link>)}</nav>
      <span class="grow" />
      <AppearanceMenu button />
      <ActionMenu label="More actions" items={[
        { label: 'Help', run: () => go(pathOf('help')) }, { label: 'Local setup', run: () => go(SETUP_PATH) },
        { label: 'Show AIRK log', run: () => act({ kind: 'setup-log' }) },
      ]}><svg class="icon" viewBox="0 0 24 24" width="18" height="18" aria-hidden="true" fill="currentColor"><circle cx="5" cy="12" r="1.7" /><circle cx="12" cy="12" r="1.7" /><circle cx="19" cy="12" r="1.7" /></svg></ActionMenu>
    </header>
    {!connection.open && shown.current && !setup && page !== 'help' && <Away />}
    <main id="main" ref={main} tabIndex={-1}>
      {setup ? <SetupPage go={go} asked={asked.current} />
        : place?.page === 'help' ? <HelpPage topic={place.topic} go={go} />
        : !shown.current ? <div class="page"><ServiceStep compact={false} /></div>
        : <AdminPage usage={usage.current} usageSession={connection.turn} usageAvailable={connection.open} page={page as ManagePage} view={at.view} show={show} go={go} epoch={connection.turn + changes} doubted={returned} />}
    </main>
  </>;
}

followTheme();
setPageHost(editorPages);
followService();
render(<Admin />, app);
ready();
