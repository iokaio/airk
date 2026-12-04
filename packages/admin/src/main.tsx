// SPDX-License-Identifier: Apache-2.0
import { render } from 'preact';
import { App } from './app';
import { BrowserProjectPage } from './BrowserProjectPage';
import { browserPath, parseBrowserPath, LOCAL_SCORING_ANCHOR, PICKER } from './browserRoutes';
import { observeBrowserHealth, observedInstance } from './api';
import { adoptBrowserSpace } from './session';

async function start(): Promise<void> {
  const root = document.getElementById('app');
  if (root === null) return;
  const { pathname, hash, search } = window.location;
  // The root redirect carries the old fragment to the project picker.
  const legacyHelp = hash === '#help' && (pathname === '/admin' || pathname === '/admin/' || pathname === PICKER);
  const path = legacyHelp ? browserPath({ space: 'service', area: 'manage', view: 'help' }) : pathname;
  const route = parseBrowserPath(path);
  if (!route) {
    render(<div class="gate"><h1>Choose a project space</h1><a href={PICKER}>Open project picker</a></div>, root);
    return;
  }
  const anchor = route.area === 'workbench' && route.view === 'search' && hash === LOCAL_SCORING_ANCHOR ? hash : '';
  if (hash !== anchor || search) window.history.replaceState(null, '', path + anchor);
  root.className = '';
  root.replaceChildren();
  document.title = route.area === 'workbench' ? 'AIRK Workbench' : 'AIRK Admin';
  if (route.space === 'service' && route.area === 'manage') {
    const instance = route.view === 'help' ? null : observedInstance(await observeBrowserHealth());
    adoptBrowserSpace(route.space, instance);
    render(<App initialGate={{ kind: 'none' }} browserView={route.view} />, root);
  } else {
    adoptBrowserSpace(route.space, null);
    render(<BrowserProjectPage route={route} />, root);
  }
}

void start().catch(() => {
  const root = document.getElementById('app');
  if (root === null) return;
  root.className = 'gate';
  render(<div><h1>AIRK Admin</h1><p>Could not open this page. Reload it or choose a project space.</p>
    <a href={PICKER}>Open project picker</a></div>, root);
});
