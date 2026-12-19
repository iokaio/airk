// SPDX-License-Identifier: Apache-2.0
import { render } from 'preact';
import { bindAppearanceControl, browserAppearancePreference } from '../../ui/src/appearance';
import { App } from './app';
import { isBrowserEvidenceRoute } from './browserEvidenceRoutes';
import { BrowserProjectPage } from './BrowserProjectPage';
import { opensOnce } from './folderPrefill';
import { browserPath, isWorkspaceSwitchingBookmark, managementBookmarkParams, parseBrowserPath, projectId, INDEX_LIBRARY, LOCAL_SCORING_ANCHOR, PROJECTS, WORKBENCH_REVIEW_ANCHOR } from './browserRoutes';
import { browserServiceUnreachable, observeBrowserHealth, observedInstance } from './api';
import { adoptBrowserSpace, currentSession, dropSession } from './session';
import { endsSession } from './envelope';
import type { PreviousServiceExit } from '../../contracts-gen/i3';


async function start(): Promise<void> {
  const root = document.getElementById('app');
  if (root === null) return;
  const { pathname, hash, search } = window.location;
  // The root redirect carries the old fragment to the page it opens.
  const legacyHelp = (hash === '#help' || hash.startsWith('#help?'))
    && (pathname === '/admin' || pathname === '/admin/' || pathname === INDEX_LIBRARY || pathname === PROJECTS
      || pathname === browserPath({ space: 'service', area: 'manage', view: 'search' }));
  const path = legacyHelp ? browserPath({ space: 'service', area: 'manage', view: 'help' }) : pathname;
  const route = parseBrowserPath(path);
  if (!route) {
    root.className = '';
    root.replaceChildren();
    render(<App initialGate={{ kind: 'invalid-page' }} browserView="overview" />, root);
    return;
  }
  const searchAnchor = route.area === 'workbench'
    && (route.view === 'search' && hash === LOCAL_SCORING_ANCHOR
      || route.view === 'search' && hash === WORKBENCH_REVIEW_ANCHOR
      || route.view === 'activity' && (hash === WORKBENCH_REVIEW_ANCHOR || hash === '#review/impact' || hash === '#review/tests')
      || route.view === 'evidence' && isBrowserEvidenceRoute(hash.slice(1)) && !hash.startsWith('#review/'));
  const evidenceAnchor = route.area === 'manage' && route.space === 'service' && route.view === 'search'
    && isBrowserEvidenceRoute(hash.slice(1));
  const params = route.area === 'manage' ? managementBookmarkParams(route.view, hash) : new URLSearchParams();
  const workspaceAnchor = route.area === 'manage' && route.space === 'service' && route.view === 'agents'
    && isWorkspaceSwitchingBookmark(hash);
  const jobsAnchor = route.area === 'manage' && route.space === 'service'
    && (route.view === 'activity' || route.view === 'logs' || route.view === 'usage')
    && hash.startsWith('#' + route.view + '?');
  // `airk open` names a folder or an index once, and a link names a project once.
  const onceAnchor = opensOnce(path, hash);
  const from = params.get('from');
  const managementAnchor = route.area === 'manage' && params.size > 0 && (
    route.view === 'help' || route.view === 'logs' && route.space !== 'service'
    || route.space === 'service' && from !== null && projectId(from)
  );
  const anchor = searchAnchor || evidenceAnchor || workspaceAnchor || jobsAnchor || onceAnchor || managementAnchor ? hash : '';
  const address = browserPath(route) + anchor;
  if (pathname + search + hash !== address) window.history.replaceState(null, '', address);
  root.className = '';
  root.replaceChildren();
  document.title = route.space !== 'service' ? 'AIRK Workbench' : route.view === 'help' ? 'Help' : 'AIRK Management';
  if (route.space === 'service' && route.area === 'manage') {
    if (route.view !== 'help') render(<App initialGate={{ kind: 'opening' }} browserView={route.view} />, root);
    const health = route.view === 'help' ? null : await observeBrowserHealth(AbortSignal.timeout(5_000));
    const instance = health ? observedInstance(health) : null;
    const previous = health?.kind === 'ok'
      ? (health.envelope.result as { observation?: { previous_exit?: PreviousServiceExit } } | undefined)?.observation?.previous_exit
      : undefined;
    const expired = health !== null && health.kind !== 'no_session' && endsSession(health);
    const unreachable = health !== null && browserServiceUnreachable(health);
    const kind = expired ? 'expired' : unreachable ? 'service-unreachable' : 'none';
    if (kind === 'none') adoptBrowserSpace(route.space, instance, previous);
    else dropSession(kind);
    const serviceObservedAt = instance ? Date.now() : undefined;
    const owner = currentSession();
    render(<App initialGate={{ kind }} browserView={route.view} serviceObservedAt={serviceObservedAt}
      openingHealth={owner && health?.kind === 'ok' && serviceObservedAt !== undefined ? {
        owner, observation: { phase: 'done', operation: 'service.health', result: health, at: serviceObservedAt },
      } : undefined} />, root);
    // The page holds the choice now, so drop it from the address and history.
    // A page that could not open keeps it for the next reload.
    if (onceAnchor && kind === 'none') window.history.replaceState(null, '', path);
  } else {
    adoptBrowserSpace(route.space, null);
    render(<BrowserProjectPage route={route} />, root);
  }
}

function mount(): Promise<void> {
  return start().catch(() => {
    const root = document.getElementById('app');
    if (root === null) return;
    root.className = '';
    dropSession();
    render(<App key="startup-error" initialGate={{ kind: 'startup-error' }} browserView="overview" />, root);
  });
}

function initializeAppearance(): void {
  document.body.classList.add('airk-surface');
  bindAppearanceControl(document.body, browserAppearancePreference(window));
}

// The CSP-authorized script runs before the opening shell is parsed.
if (document.body) initializeAppearance();
else document.addEventListener('DOMContentLoaded', initializeAppearance, { once: true });
if (document.readyState === 'loading' && !document.getElementById('app')) {
  document.addEventListener('DOMContentLoaded', mount, { once: true });
} else void mount();
