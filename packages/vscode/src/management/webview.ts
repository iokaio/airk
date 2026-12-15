// SPDX-License-Identifier: Apache-2.0
import { appearanceAttribute, appearanceHeader, appearanceStyles, type AppearanceMode } from '../appearanceView';
import { MANAGEMENT_SCREENS } from './contracts';

declare const MANAGEMENT_PAGE_SCRIPT: string;
declare const MANAGEMENT_PAGE_STYLE: string;

const screens = JSON.stringify(MANAGEMENT_SCREENS).replace(/</g, '\\u003c');
export function managementHtml(nonce: string, mode: AppearanceMode = 'dark'): string {
    return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-${nonce}'; style-src 'nonce-${nonce}'">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>AIRK Management</title>
${appearanceStyles(nonce, true)}
<style nonce="${nonce}">
${MANAGEMENT_PAGE_STYLE}
.airk-management { font-size: var(--airk-body-size, 13px); }
.airk-management .wk-main { min-width: 0; }
.airk-management .wk-header { grid-template-columns: minmax(0, 1fr); }
.airk-management .wk-header h1 { grid-row: auto; padding: 0; font-size: var(--airk-heading-size, 19px); }
.airk-management .wk-header p { margin: 0; font-size: var(--airk-body-size, 13px); }
.airk-management .wk-rail nav button { justify-content: start; padding-inline: 6px; white-space: nowrap; }
.airk-management .mgmt-nav-icon { display: block; flex: none; }
.airk-management #management-settings { padding-inline-start: 8px; }
@media (max-width: 850px) { .airk-management #management-settings { padding-inline-start: 0; } }
.airk-management .management-setup-list {
  display: grid; grid-template-columns: minmax(0, 1.1fr) minmax(0, 1fr) max-content;
  column-gap: var(--airk-gap, 6px); list-style: none; padding: 0; margin-block: var(--airk-gap, 6px);
}
.airk-management .management-setup-list > li {
  display: grid; grid-template-columns: subgrid; grid-column: 1 / -1;
  align-items: center; border-block-start: 1px solid var(--wk-edge);
  padding-block: var(--airk-gap, 6px); overflow-wrap: anywhere;
}
.airk-management strong.management-setup-status { color: var(--wk-green); }
.airk-management .management-setup-action { justify-self: start; }
.airk-management .management-setup-action:empty { display: none; }
@media (max-width: 650px) {
  .airk-management .management-setup-list { grid-template-columns: minmax(0, 1fr); }
  .airk-management .management-setup-list > li { row-gap: var(--airk-gap, 6px); }
}
.airk-management .agent-list { list-style: none; padding: 0; margin-block: var(--airk-gap, 6px); }
.airk-management .agent-line {
  display: grid; grid-template-columns: minmax(8rem, 1fr) minmax(9rem, 1fr) minmax(12rem, 2fr);
  align-items: baseline; gap: var(--airk-gap, 6px); border-block-start: 1px solid var(--wk-edge); padding-block: var(--airk-gap, 6px);
}
.airk-management .agent-line > :is(p, .agent-feedback, .agent-connection-result) { grid-column: 1 / -1; }
.airk-management .agent-state p { margin: 0; }
.airk-management .agent-connected { color: var(--wk-green); }
.airk-management .agent-actions { justify-content: end; }
.airk-management .agent-feedback.actions { justify-content: start; }
@media (max-width: 650px) {
  .airk-management .agent-line { display: flex; flex-wrap: wrap; align-items: baseline; }
  .airk-management .agent-line > :is(p, .agent-feedback, .agent-connection-result) { flex-basis: 100%; }
  .airk-management .agent-actions { margin-inline-start: auto; }
}
@media (max-width: 850px) {
  .wk-shell.airk-management { display: grid; grid-template-columns: 48px minmax(0, 1fr); }
  .airk-management .wk-rail { position: sticky; height: auto; }
  .airk-management .wk-rail nav section { display: block; }
  .airk-management .wk-rail nav button { justify-content: center; padding-inline: 0; }
  .airk-management :is(.wk-rail .wk-eyebrow, .mgmt-nav-label) { display: none; }
  .airk-management .mgmt-nav-icon { display: block; }
  .airk-management .wk-rail nav [aria-current="page"] { border-inline-start: 2px solid var(--wk-nav-marker); }
}
.airk-management .wk-rail { top: var(--wk-title-bar-height); max-height: calc(100dvh - var(--wk-title-bar-height)); }
.airk-management .panel, .airk-management .airk-outcome, .airk-management .airk-empty-state {
  margin-block: var(--airk-gap, 6px); padding: var(--airk-gap, 6px);
  border: 1px solid var(--wk-edge); background: var(--wk-white);
}
.airk-management .agent-connection-result > .airk-outcome { border: 0; margin: 0; padding: 0; background: transparent; }
.airk-management :is(h2,h3,h4) { font-size: var(--airk-panel-heading-size, 14px); margin-block: var(--airk-gap, 6px); }
.airk-management p { margin-block: var(--airk-gap, 6px); }
.airk-management button { min-height: var(--airk-control-height, 26px); padding-block: 0; }
.airk-management .summary { display: grid; grid-template-columns: minmax(8rem, max-content) minmax(0, 1fr); column-gap: var(--airk-gap, 6px); }
.airk-management .summary > :is(dt,dd) { margin: 0; padding-block: 3px; overflow-wrap: anywhere; }
.airk-management .field.wide { flex: 1 1 20rem; }
.airk-management :is(.actions,.row,.airk-toolbar,.airk-scoring-choice) { display: flex; flex-wrap: wrap; gap: var(--airk-gap, 6px); align-items: center; }
.airk-management :is(input,select,textarea) { color: var(--wk-ink); background: var(--wk-white); border: 1px solid var(--wk-edge); font: inherit; max-width: 100%; }
.airk-management input[type="checkbox"] { accent-color: var(--wk-action); }
.airk-management .field { display: grid; gap: .2rem; }
.airk-management .agent-workspace-folder { min-width: 0; max-width: 100%; }
.airk-management .agent-workspace-folder .field { width: fit-content; max-width: 100%; }
.airk-management .agent-workspace-folder select { min-width: 0; }
.airk-management .agent-workspace-folder p { overflow-wrap: anywhere; }
.airk-management table { width: 100%; border-collapse: collapse; }
.airk-management :is(th,td) { text-align: start; padding: 2px var(--airk-gap, 6px); border-bottom: 1px solid var(--wk-edge); height: var(--airk-row-height, 26px); overflow-wrap: anywhere; }
.airk-management .airk-compact-list { list-style: none; padding: 0; }
.airk-management .airk-compact-list > li { min-height: var(--airk-row-height, 26px); }
.airk-management .muted { color: var(--wk-muted); }
.airk-management :is(.error,[role=alert]) { color: var(--wk-native-error, var(--wk-ink)); }
.airk-management pre { white-space: pre-wrap; overflow-wrap: anywhere; max-height: 28rem; overflow: auto; }
.airk-management [hidden] { display: none; }
.skip { position: absolute; left: -9999px; }
.skip:focus { left: .5rem; top: .5rem; z-index: 4; padding: .5rem; background: var(--wk-white); }
@media (forced-colors: active) { .airk-management :is(button,input,select,textarea,.panel) { border: 1px solid CanvasText; } }
</style>
</head>
<body class="airk-surface" ${appearanceAttribute(mode)}>
${appearanceHeader(nonce, 'AIRK Management', mode)}
<a class="skip" href="#main">Skip to management screen</a>
<div class="wk-shell airk-management">
  <aside class="wk-rail"><nav id="navigation" aria-label="AIRK management screens"></nav></aside>
  <main class="wk-main" id="main" tabindex="-1">
    <header class="wk-header"><h1 id="title">Overview</h1></header>
    <div id="shared-management" aria-live="polite"><p id="management-bootstrap" role="status">Opening Management…</p></div>
    <details id="management-export" hidden>
      <summary>Export this page</summary>
      <div class="actions">
        <label class="field">Format<select id="management-export-format" aria-label="Export format">
          <option value="json">JSON</option><option value="markdown">Markdown</option>
        </select></label>
        <label class="field">Scope<select id="management-export-scope" aria-label="Export scope" aria-describedby="management-export-hint">
          <option value="all">All</option><option value="selected" disabled>Selected</option>
        </select></label>
      </div>
      <p id="management-export-hint">Tick one or more observations</p>
      <div id="management-export-items"></div>
      <div class="actions">
        <button type="button" data-export="copy">Copy</button>
        <button type="button" data-export="save">Save</button>
      </div>
    </details>
  </main>
</div>
<script nonce="${nonce}">${MANAGEMENT_PAGE_SCRIPT}</script>
<script nonce="${nonce}">
const vscode = acquireVsCodeApi();
initializeAirkAppearance(vscode);
const definitions = ${screens};
const destinations = EditorManagement.DESTINATIONS;
const desktopScreen = { overview: 'overview', projects: 'workspace', settings: 'records', scoring: 'scoring' };
const screenFor = entry => entry.vscode ?? desktopScreen[entry.id];
const settingsScreens = ['records', 'scoring'];
const navigation = document.getElementById('navigation');
const root = document.getElementById('shared-management');
const send = message => vscode.postMessage(message);
const exportLabels = {
    'catalog.page': 'Indexes and sources', 'catalog.detail': 'Index details', 'indexes.status': 'Index status',
    'events.page': 'Recent events', 'jobs.get': 'Selected job', 'jobs.retry': 'Job retry', 'jobs.cancel': 'Cancel job',
    'requests.list': 'Saved requests', 'logs.recent': 'Service logs', 'logs.project_recent': 'Folder logs',
    'service.health': 'Service status', 'service.resources': 'Resource use', 'storage.inventory': 'Storage use',
    'agents.list': 'Agent connections', 'workbench.clients': 'Agent sign-in check',
    'workbench.records.settings': 'Capture and retention', 'workbench.scoring_status': 'Local scoring status',
    'window.scope': 'This window', 'scope.defaults': 'Saved folder defaults',
};
const selections = new Set();
const exportRoot = document.getElementById('management-export');
const roster = document.getElementById('management-export-items');
const exportFormat = document.getElementById('management-export-format');
const exportScope = document.getElementById('management-export-scope');
const exportHint = document.getElementById('management-export-hint');
const exportActions = exportRoot.querySelectorAll('button[data-export]');
function updateExport() {
    const canSelect = selections.size > 0;
    exportScope.options[1].disabled = !canSelect;
    exportHint.hidden = canSelect;
    for (const action of exportActions) {
        action.disabled = exportRoot.hidden || (exportScope.value === 'selected' && !canSelect);
    }
}
exportScope.addEventListener('change', updateExport);
function renderExport(state) {
    exportRoot.hidden = !state.observations.length;
    if (exportRoot.hidden) exportRoot.open = false;
    const current = new Set(state.observations.map(row => row.id));
    for (const id of selections) if (!current.has(id)) selections.delete(id);
    roster.replaceChildren();
    for (const observation of state.observations) {
        const label = document.createElement('label');
        const select = document.createElement('input');
        select.type = 'checkbox';
        select.checked = selections.has(observation.id);
        select.addEventListener('change', () => {
            if (select.checked) selections.add(observation.id);
            else selections.delete(observation.id);
            updateExport();
        });
        const observedAt = new Date(observation.capturedAt).toLocaleString();
        label.append(select, (Object.hasOwn(exportLabels, observation.operation) ? exportLabels[observation.operation] : 'Saved observation') + ' · ' + observedAt);
        roster.append(label);
    }
    updateExport();
}
for (const action of exportActions) action.addEventListener('click', () => {
    if (action.disabled) return;
    const selected = exportScope.value === 'selected' ? [...selections] : [];
    exportRoot.open = false;
    send({ type: action.dataset.export, format: exportFormat.value, selected });
});

let activePage = '';
let previousFocus = false;
let settingsExpanded;
let folderDefaultsRequested = false;
let lastFolderDefaultSequence;
function navButton(label, icon, action, selected) {
    const button = document.createElement('button');
    button.type = 'button';
    button.title = label;
    button.setAttribute('aria-label', label);
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    svg.classList.add('mgmt-nav-icon');
    svg.setAttribute('width', '16');
    svg.setAttribute('height', '16');
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('fill', 'none');
    svg.setAttribute('stroke', 'currentColor');
    svg.setAttribute('stroke-width', '1.5');
    svg.setAttribute('stroke-linecap', 'round');
    svg.setAttribute('stroke-linejoin', 'round');
    svg.setAttribute('aria-hidden', 'true');
    const path = document.createElementNS(svg.namespaceURI, 'path');
    path.setAttribute('d', icon);
    svg.append(path);
    const name = document.createElement('span');
    name.className = 'mgmt-nav-label';
    name.textContent = label;
    button.append(svg, name);
    if (selected) button.setAttribute('aria-current', 'page');
    button.addEventListener('click', action);
    return button;
}
function renderNavigation(state) {
    navigation.replaceChildren();
    for (const label of ['Manage', 'Open']) {
        const group = document.createElement('section');
        const title = document.createElement('span');
        title.className = 'wk-eyebrow';
        title.textContent = label;
        group.append(title);
        for (const entry of destinations.filter(entry => entry.group === label)) {
            const screen = screenFor(entry);
            if (entry.id === 'workbench') {
                group.append(navButton(state.focusedIndex ? 'Back to Workbench' : entry.label, entry.icon,
                    () => send({ type: state.focusedIndex ? 'focus.return' : 'open-workbench' })));
            } else if (entry.id === 'help') {
                group.append(navButton(entry.label, entry.icon, () => send({ type: 'open-guides' })));
            } else if (screen && (!state.focusedIndex || screen === 'indexes' || screen === 'jobs')) {
                const selected = entry.id === 'settings' ? settingsScreens.includes(state.screen) : screen === state.screen;
                const isSettings = entry.id === 'settings';
                const expanded = settingsExpanded ?? settingsScreens.includes(state.screen);
                const button = navButton(entry.label, entry.icon, () => {
                    if (isSettings) {
                        settingsExpanded = !expanded;
                        renderNavigation(state);
                        navigation.querySelector('button[aria-label="Settings"]')?.focus();
                    } else send({ type: 'screen', screen });
                }, selected);
                group.append(button);
                if (isSettings) {
                    button.setAttribute('aria-expanded', String(expanded));
                    if (!expanded) continue;
                    const settings = document.createElement('div');
                    settings.id = 'management-settings';
                    settings.setAttribute('role', 'group');
                    settings.setAttribute('aria-label', 'Settings views');
                    for (const child of destinations.filter(item => ['folder-defaults', 'records', 'scoring'].includes(item.id))) {
                        const target = child.id === 'folder-defaults' ? 'workspace' : screenFor(child);
                        settings.append(navButton(child.label, child.icon, () => {
                            folderDefaultsRequested = child.id === 'folder-defaults';
                            send({ type: 'screen', screen: target });
                        }, target === state.screen));
                    }
                    group.append(settings);
                }
            }
        }
        navigation.append(group);
    }
}
renderNavigation({ screen: 'overview' });
window.addEventListener('message', ({data}) => {
    if (data?.type !== 'state') return;
    const state = data.state;
    const definition = definitions.find(screen => screen.id === state.screen);
    if (!definition) return;
    document.getElementById('management-bootstrap')?.remove();
    const focused = Boolean(state.focusedIndex);
    if (activePage !== state.screen || previousFocus !== focused) {
        if (activePage) EditorManagement.unmount(root);
        exportRoot.open = false;
        activePage = state.screen;
        previousFocus = focused;
        const destination = destinations.find(entry => screenFor(entry) === state.screen && entry.id !== 'settings');
        document.getElementById('title').textContent = destination?.label ?? definition.title;
        renderNavigation(state);
    }
    renderExport(state);
    if (focused) EditorManagement.renderFocused(root, state, send);
    else if (state.screen === 'scoring') EditorManagement.renderScoring(root, state, send);
    else if (state.screen === 'records') EditorManagement.renderRecords(root, state, send);
    else EditorManagement.renderManagement(root, state, send);
    const folderDefaultSequence = state.folderDefault?.sequence;
    if (state.screen === 'workspace' && (folderDefaultsRequested
        || folderDefaultSequence !== undefined && folderDefaultSequence !== lastFolderDefaultSequence)) {
        folderDefaultsRequested = false;
        lastFolderDefaultSequence = folderDefaultSequence;
        const heading = document.getElementById('workspace-defaults-heading');
        if (heading) {
            heading.tabIndex = -1;
            heading.focus();
        }
    }
});
send({ type: 'ready' });
</script>
</body></html>`;
}
