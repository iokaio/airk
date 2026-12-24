// SPDX-License-Identifier: Apache-2.0
// The Workbench page under a small stand-in for the shell. It moves between
// addresses, shows a plain page for Help and Admin, and calls the access hooks
// where the shell calls them.
import { render } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import type { Opening } from '../../ui/src/evidence/host';
import type { WorkbenchHandle } from '../../ui/src/evidence/mount';
import { adoptBrowserSpace, currentSession, dropSession, onSessionChange } from '../src/session';
import { WORKBENCH, WorkbenchPage } from '../src/WorkbenchPage';
import { forgetWorkbenchViews } from '../src/workbenchKept';

// The shell takes the opening out of the address before it shows anything.
const opening = JSON.parse(sessionStorage.getItem('test-opening') ?? 'null') as Opening | null;
sessionStorage.removeItem('test-opening');
adoptBrowserSpace('service', null);

let held: WorkbenchHandle | null = null;
const hold = (workbench: WorkbenchHandle | null) => { held = workbench; };
const signIn = () => adoptBrowserSpace('service', null);
document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'hidden') held?.suspend('hidden'); else held?.resume(); });
addEventListener('pagehide', () => held?.suspend('leaving'));
addEventListener('pageshow', event => { if (event.persisted) held?.resume(); });
// A test signs out as another tab would, or puts another session in the place of this one.
Object.assign(window, { shell: { signOut: () => dropSession('logged_out'), replaceSession: signIn, scopesChanged: () => held?.scopesChanged(), serviceAway: (away: boolean) => held?.serviceAway(away) } });

function Shell() {
  const [path, setPath] = useState(location.pathname), [session, setSession] = useState(currentSession());
  useEffect(() => onSessionChange(next => {
    held?.endSession();
    forgetWorkbenchViews();
    setSession(next);
    if (next) held?.resume();
  }), []);
  useEffect(() => {
    const moved = () => setPath(location.pathname);
    addEventListener('popstate', moved);
    return () => removeEventListener('popstate', moved);
  }, []);
  const go = (to: string) => { history.pushState(null, '', to); setPath(to); };
  if (session === null) return <main><h1>Signed out</h1><button type="button" id="sign-in" onClick={signIn}>Open AIRK again</button></main>;
  return path === WORKBENCH ? <WorkbenchPage go={go} opening={opening} hold={hold} />
    : <main><h1>Another page</h1><p id="path">{path}</p><button type="button" id="workbench" onClick={() => go(WORKBENCH)}>Workbench</button></main>;
}
const style = document.documentElement.style;
style.height = '100%'; document.body.style.cssText = 'height:100%;margin:0'; document.getElementById('app')!.style.height = '100%';
render(<Shell />, document.getElementById('app')!);
