// SPDX-License-Identifier: Apache-2.0
import { h, render, type ComponentChildren } from 'preact';
import { appearanceTitleBar, bindAppearanceControl, browserAppearancePreference } from '../../ui/src/appearance';
import { App } from './app';
import { isBrowserEvidenceRoute } from './browserEvidenceRoutes';
import { BrowserProjectPage } from './BrowserProjectPage';
import { browserPath, parseBrowserPath, LOCAL_SCORING_ANCHOR, PICKER } from './browserRoutes';
import { observeBrowserHealth, observedInstance } from './api';
import { adoptBrowserSpace } from './session';
import { endsSession } from './envelope';
import type { PreviousServiceExit } from '../../contracts-gen/i3';

const managementTitle = () => appearanceTitleBar<ComponentChildren>((tag, attrs, ...children) => h(tag, attrs, ...children), 'AIRK Management');

async function start(): Promise<void> {
  const root = document.getElementById('app');
  if (root === null) return;
  document.body.classList.add('airk-surface');
  bindAppearanceControl(document.body, browserAppearancePreference(window));
  const { pathname, hash, search } = window.location;
  // The root redirect carries the old fragment to the project picker.
  const legacyHelp = hash === '#help' && (pathname === '/admin' || pathname === '/admin/' || pathname === PICKER);
  const path = legacyHelp ? browserPath({ space: 'service', area: 'manage', view: 'help' }) : pathname;
  const route = parseBrowserPath(path);
  if (!route) {
    root.className = '';
    root.replaceChildren();
    render(<>{managementTitle()}<div class="gate"><h1>Choose a project space</h1><a href={PICKER}>Open project picker</a></div></>, root);
    return;
  }
  const searchAnchor = route.area === 'workbench' && route.view === 'search' && hash === LOCAL_SCORING_ANCHOR;
  const evidenceAnchor = route.area === 'manage' && route.space === 'service' && route.view === 'search'
    && isBrowserEvidenceRoute(hash.slice(1));
  const anchor = searchAnchor || evidenceAnchor ? hash : '';
  if (hash !== anchor || search) window.history.replaceState(null, '', path + anchor);
  root.className = '';
  root.replaceChildren();
  document.title = route.view === 'help' ? 'Help' : route.area === 'workbench' ? 'AIRK Workbench' : 'AIRK Management';
  if (route.space === 'service' && route.area === 'manage') {
    const health = route.view === 'help' ? null : await observeBrowserHealth();
    const instance = health ? observedInstance(health) : null;
    const previous = health?.kind === 'ok'
      ? (health.envelope.result as { observation?: { previous_exit?: PreviousServiceExit } } | undefined)?.observation?.previous_exit
      : undefined;
    const expired = health !== null && health.kind !== 'no_session' && endsSession(health);
    if (!expired) adoptBrowserSpace(route.space, instance, previous);
    render(<App initialGate={{ kind: expired ? 'expired' : 'none' }} browserView={route.view} />, root);
  } else {
    adoptBrowserSpace(route.space, null);
    render(<BrowserProjectPage route={route} />, root);
  }
}

void start().catch(() => {
  const root = document.getElementById('app');
  if (root === null) return;
  root.className = '';
  render(<>{managementTitle()}<div class="gate"><h1>Could not open this page</h1><p>Reload it or choose a project space.</p>
    <a href={PICKER}>Open project picker</a></div></>, root);
});
