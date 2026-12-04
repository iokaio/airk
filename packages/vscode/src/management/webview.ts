// SPDX-License-Identifier: Apache-2.0
import { agentControlsScript } from '../airkctl/agents/managementWebview';
import { MANAGEMENT_OPERATIONS, MANAGEMENT_SCREENS } from './contracts';
import { serviceControls } from './serviceWebview';

import { catalogControls } from './catalog';
import { PROJECT_SETTING_VIEWS } from '../adminUiContract';

const json = (value: unknown) => JSON.stringify(value).replace(/</g, '\\u003c');
export function managementHtml(nonce: string): string {
    return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-${nonce}'; style-src 'nonce-${nonce}'">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>AIRK Management (v2)</title>
<style nonce="${nonce}">
:root { color-scheme: light dark; font: 14px/1.45 var(--vscode-font-family); color: var(--vscode-foreground); background: var(--vscode-editor-background); }
* { box-sizing: border-box; } body { margin: 0; } a { color: var(--vscode-textLink-foreground); } button, input, select, textarea { font: inherit; color: inherit; background: var(--vscode-input-background); border: 1px solid var(--vscode-input-border, transparent); }
button { cursor: pointer; padding: .42rem .7rem; background: var(--vscode-button-background); color: var(--vscode-button-foreground); }
button.secondary { background: var(--vscode-button-secondaryBackground); color: var(--vscode-button-secondaryForeground); }
button:focus-visible, input:focus-visible, select:focus-visible, textarea:focus-visible, summary:focus-visible { outline: 2px solid var(--vscode-focusBorder); outline-offset: 2px; }
button:disabled { opacity: .55; cursor: not-allowed; } textarea { min-height: 8rem; width: 100%; resize: vertical; font-family: var(--vscode-editor-font-family); }
.skip { position: absolute; left: -9999px; } .skip:focus { left: .5rem; top: .5rem; z-index: 4; padding: .5rem; background: var(--vscode-editor-background); }
.shell { display: grid; grid-template-columns: minmax(12rem, 16rem) minmax(0, 1fr); min-height: 100vh; }
nav { border-right: 1px solid var(--vscode-panel-border); padding: 1rem .75rem; position: sticky; top: 0; height: 100vh; overflow: auto; }
nav h2 { font-size: 1rem; margin: .2rem .4rem .7rem; } nav button { width: 100%; margin: .15rem 0; text-align: left; background: transparent; color: inherit; border: 0; }
nav button[aria-current="page"] { background: var(--vscode-list-activeSelectionBackground); color: var(--vscode-list-activeSelectionForeground); }
main { padding: 1rem clamp(1rem, 3vw, 2.5rem); min-width: 0; } h1 { margin: 0 0 .2rem; } .intro { color: var(--vscode-descriptionForeground); margin-top: 0; }
.status { display: flex; flex-wrap: wrap; gap: .5rem 1rem; border: 1px solid var(--vscode-panel-border); padding: .6rem; margin: 1rem 0; }
.badge { border: 1px solid var(--vscode-panel-border); border-radius: 99px; padding: .1rem .45rem; } .error { color: var(--vscode-errorForeground); }
.actions, .fields { display: flex; flex-wrap: wrap; align-items: end; gap: .65rem; margin: .8rem 0; } label { display: grid; gap: .2rem; min-width: 10rem; } label.inline { display: inline-flex; min-width: 0; align-items: center; gap: .35rem; }
.card { border: 1px solid var(--vscode-panel-border); padding: .8rem; margin: .8rem 0; } .card h2, .card h3 { margin-top: 0; }
.operation { border: 1px solid var(--vscode-panel-border); margin: .7rem 0; } .operation summary { padding: .55rem .7rem; cursor: pointer; } .operation-body { padding: .1rem .8rem .8rem; }
pre { white-space: pre-wrap; overflow-wrap: anywhere; max-height: 28rem; overflow: auto; background: var(--vscode-textCodeBlock-background); padding: .65rem; }
.muted { color: var(--vscode-descriptionForeground); } .signals { display: grid; grid-template-columns: repeat(auto-fit, minmax(12rem, 1fr)); gap: .5rem; }
.signals div { border-left: 3px solid var(--vscode-panel-border); padding-left: .45rem; } .signals strong { display: block; } .danger { color: var(--vscode-errorForeground); }
details > summary { font-weight: 600; } .sr-only { position: absolute; width: 1px; height: 1px; padding: 0; margin: -1px; overflow: hidden; clip: rect(0,0,0,0); white-space: nowrap; border: 0; }
@media (max-width: 760px) { .shell { grid-template-columns: 1fr; } nav { position: static; height: auto; border-right: 0; border-bottom: 1px solid var(--vscode-panel-border); } nav div { display: flex; flex-wrap: wrap; } nav button { width: auto; } }
@media (forced-colors: active) { button, input, select, textarea, .card, .operation, .status, nav { border: 1px solid CanvasText; } nav button[aria-current="page"] { outline: 2px solid Highlight; } }
</style>
</head>
<body>
<a class="skip" href="#main">Skip to management screen</a>
<div class="shell"><nav aria-label="AIRK management screens"><h2>AIRK Management (v2)</h2><div id="navigation"></div></nav>
<main id="main" tabindex="-1"><h1 id="title">AIRK Management (v2)</h1><p id="description" class="intro"></p><div id="readiness" class="status"></div>
<section id="controls" aria-label="Management controls"></section><section id="observations" aria-label="Complete native results" aria-live="polite"></section></main></div>
<script nonce="${nonce}">
const vscode = acquireVsCodeApi();
const screens = ${json(MANAGEMENT_SCREENS)};
const operations = ${json(MANAGEMENT_OPERATIONS)};
let state = { screen: 'indexes', ready: { trusted: false, nativeEnabled: false, service: 'not_observed' }, busy: false, observations: [], workspaceChoices: [], workspaceFolders: [] };
const $ = id => document.getElementById(id);
const text = (tag, value, className) => { const node = document.createElement(tag); node.textContent = value; if (className) node.className = className; return node; };
const button = (label, run, secondary = false) => { const node = text('button', label, secondary ? 'secondary' : ''); node.type = 'button'; node.addEventListener('click', run); return node; };
const field = (label, control) => { const node = text('label', label); node.append(control); return node; };
const selectedIds = () => [...document.querySelectorAll('input[data-observation]:checked')].map(node => node.dataset.observation);
function navigate(screen) { vscode.postMessage({ type: 'screen', screen }); }
function renderNavigation() {
    const root = $('navigation'); root.replaceChildren();
    for (const screen of screens.filter(row=>!state.focusedIndex || row.id==='indexes' || row.id==='jobs')) { const item = button(screen.title, () => navigate(screen.id)); item.setAttribute('aria-current', state.screen === screen.id ? 'page' : 'false'); root.append(item); }
}
function renderReadiness() {
    const root = $('readiness'); root.replaceChildren(
        text('span', 'Workspace trust: ' + (state.ready.trusted ? 'trusted' : 'untrusted'), 'badge'),
        text('span', 'Native execution: ' + (state.ready.nativeEnabled ? 'enabled' : 'disabled'), 'badge'),
        text('span', 'Service: ' + state.ready.service, 'badge'));
}
function refresh() { vscode.postMessage({ type: 'refresh' }); }
function addNativeControls(root) {
    const details = document.createElement('details'), summary = text('summary', 'Run an exact native management operation');
    const select = document.createElement('select'), body = document.createElement('textarea');
    select.setAttribute('aria-label', 'Native management operation'); body.setAttribute('aria-label', 'Complete native request body');
    for (const operation of operations[state.screen] ?? []) { const option = document.createElement('option'); option.value = operation; option.textContent = operation; select.append(option); }
    body.value = '{}';
    const run = button(state.screen === 'indexes' || state.screen === 'service' ? 'Review and run native request' : 'Run native request', () => {
        try { const value = JSON.parse(body.value); vscode.postMessage({ type: 'native', operation: select.value, body: value }); }
        catch { body.setCustomValidity('Enter valid JSON.'); body.reportValidity(); setTimeout(() => body.setCustomValidity(''), 2000); }
    });
    const actions = text('div', '', 'actions'); actions.append(field('Operation', select), run);
    details.append(summary, text('p', 'The exact JSON body is sent unchanged through the verified owner session. Mutations require review. Unknown outcomes are retained and are never automatically replayed.', 'muted'), actions, field('Request body (JSON)', body));
    root.append(details);
}
function addScoringControls(root) {
    const observation = [...state.observations].reverse().find(item => item.operation === 'workbench.scoring_status');
    const status = observation?.ok && observation.output;
    if (status?.schema !== 'airk.workbench.scoring-status/1') return;

    const card = text('section', '', 'card');
    card.append(text('h2', 'Local scoring'),
        text('p', status.download ? status.download.model + ' · ' + status.download.bytes.toLocaleString() + ' bytes · ' + status.download.adapter
            : 'No scoring model is available.'),
        text('p', 'Target: ' + (status.target ?? 'unavailable')));
    if (status.ordinary_retrieval) card.append(text('p', 'Ordinary retrieval is available.'));
    if (status.routes.length) {
        const routes = document.createElement('ul');
        for (const route of status.routes) routes.append(text('li', route.vendor + ' · ' + route.backend + ' · ' + route.availability));
        card.append(routes);
    }
    const choices = [['search', 'Search reranking', status.search_enabled], ['screen-context', 'Screen-context selection', status.screen_context_enabled]];
    for (const [setting, label, enabled] of choices) {
        const row = text('p', label + (enabled ? ' requested ' : ' off '));
        const toggle = button(enabled ? 'Turn off ' + label : 'Enable ' + label, () => vscode.postMessage({
            type: 'scoring-setting', setting, enabled: !enabled, expectedRevision: status.configuration_revision,
        }));
        toggle.disabled = state.busy;
        row.append(toggle);
        card.append(row);
    }
    if (status.offer) {
        const actions = text('div', '', 'actions');
        for (const [action, label] of [['provision', 'Download model'], ['import', 'Import model'], ['cancel', 'Cancel acquisition'], ['recover', 'Recover acquisition'], ['remove', 'Remove model']]) {
            const control = button(label, () => vscode.postMessage({
                type: 'scoring-acquisition', action, expectedRevision: status.configuration_revision, profileSha256: status.offer,
            }));
            control.disabled = state.busy;
            actions.append(control);
        }
        card.append(actions);
    }
    root.append(card);
}
${serviceControls}

${agentControlsScript}

const settingViews = ${json(PROJECT_SETTING_VIEWS)};
${catalogControls}
function addScreenControls(root) {
    if (state.focusedIndex) {
        const card=text('section','','card');
        card.append(text('h2',(state.screen==='jobs'?'Jobs and logs for ':'Index ')+state.focusedIndex),
            button('Return to Workbench',()=>vscode.postMessage({type:'focus.return'})));
        for (const [label,type] of state.screen==='jobs'?[['Read scoped project logs','refresh']]:
            [['Read scoped status','refresh'],['Resume indexing','focus.resume'],['Queue reindex','focus.reindex']]) {
            const action=button(label,()=>vscode.postMessage({type}));action.disabled=state.busy || !!state.error;card.append(action);
        }
        root.append(card);return;
    }
    const actions = text('div', '', 'actions');
    actions.append(button('Refresh', refresh), button('Copy complete JSON', () => vscode.postMessage({ type: 'copy', selected: [] }), true),
        button('Save complete JSON', () => vscode.postMessage({ type: 'save', selected: [] }), true),
        button('Copy selected JSON', () => { const ids = selectedIds(); if (ids.length) vscode.postMessage({ type: 'copy', selected: ids }); }, true),
        button('Save selected JSON', () => { const ids = selectedIds(); if (ids.length) vscode.postMessage({ type: 'save', selected: ids }); }, true),
        button('Copy complete Markdown', () => vscode.postMessage({ type: 'copy', selected: [], format: 'markdown' }), true),
        button('Save complete Markdown', () => vscode.postMessage({ type: 'save', selected: [], format: 'markdown' }), true),
        button('Copy selected Markdown', () => { const ids = selectedIds(); if (ids.length) vscode.postMessage({ type: 'copy', selected: ids, format: 'markdown' }); }, true),
        button('Save selected Markdown', () => { const ids = selectedIds(); if (ids.length) vscode.postMessage({ type: 'save', selected: ids, format: 'markdown' }); }, true),
        button('Feedback and issue reporting', () => vscode.postMessage({ type: 'feedback' }), true));
    if (state.screen === 'indexes' && state.observations.some(row => row.operation === 'catalog.page')) {
        actions.append(button('Export catalog rows', () => vscode.postMessage({ type: 'export-catalog', selected: selectedIds() }), true));
    }
    root.append(actions);
    if (state.screen === 'jobs') addJobsControls(root);
    if (state.screen === 'service') {
        root.append(button('Start AIRK Service', () => vscode.postMessage({ type: 'service-command' }), true));
        addServiceRecoveryControls(root);
    }
    if (state.screen === 'indexes') addCatalogControls(root);
    if (state.screen === 'workspace') {
        const card = text('section', '', 'card'); card.append(text('h2', 'Read scope'),
            text('p', 'Select index sets to read their members. Also select indexes to narrow the read within those sets.', 'muted'));
        const choices = text('div', '', 'fields');
        for (const choice of state.workspaceChoices) { const input = document.createElement('input'); input.type = 'checkbox'; input.checked = choice.selected; input.dataset.scope = choice.kind; input.value = choice.id;
            const label = text('label', choice.name, 'inline'); label.prepend(input); choices.append(label); }
        card.append(choices, button('Review and apply workspace scope', () => {
            const indexIds = [...card.querySelectorAll('input[data-scope="index"]:checked')].map(node => node.value);
            const projectIds = [...card.querySelectorAll('input[data-scope="set"]:checked')].map(node => node.value);
            if (state.workspaceRevision) vscode.postMessage({ type: 'workspace', indexIds, projectIds, reviewed: state.workspaceRevision });
        })); root.append(card);
    }
    if (state.screen === 'agents') addAgentControls(root);
    if (state.screen === 'records') {
        root.append(button('Saved searches and workflow guides', () => vscode.postMessage({ type: 'recipes' })));
        const card = text('section', '', 'card'), record = document.createElement('select'), revision = document.createElement('input'), capture = document.createElement('select'), retention = document.createElement('select');
        for (const value of ['activity', 'conversation', 'brief', 'decision', 'selectedEvidence', 'changeReport', 'reviewNote', 'savedQuery', 'reusableReadPlan']) { const option = document.createElement('option'); option.value = value; option.textContent = value; record.append(option); }
        revision.maxLength = 128; revision.setAttribute('aria-label', 'Expected settings revision');
        for (const value of ['', 'outline', 'full_text']) { const option = document.createElement('option'); option.value = value; option.textContent = value || 'Keep capture'; capture.append(option); }
        for (const value of ['', 'days_90', 'until_removed']) { const option = document.createElement('option'); option.value = value; option.textContent = value || 'Keep retention'; retention.append(option); }
        card.append(text('h2', 'Revision-checked record policy'), field('Record class', record), field('Expected revision from complete result', revision),
            field('Capture', capture), field('Retention', retention), button('Review and apply record setting', () => vscode.postMessage({ type: 'record-settings', recordClass: record.value,
                expectedRevision: revision.value, ...(capture.value ? { capture: capture.value } : {}), ...(retention.value ? { retention: retention.value } : {}) })));
        const disclosure = document.createElement('input'); disclosure.type = 'checkbox';
        card.append(field('Full saved-record text for same-user local programs', disclosure),
            button('Review disclosure change', () => vscode.postMessage({ type: 'record-disclosure', enabled: disclosure.checked }), true));
        root.append(card);
        addRunActivityControls(root);
    }
    if (state.screen === 'scoring') addScoringControls(root);
    if (state.screen === 'help') {
        const card = text('section', '', 'card'), topic = document.createElement('input'); topic.maxLength = 256; topic.placeholder = 'Topic id (leave empty for Help index)';
        card.append(text('h2', 'Native Help'), text('p', 'Offline screen guidance remains available without a selected project. Service-ready Help reads use the exact owner-channel result.', 'muted'),
            button('Search bundled guides', () => vscode.postMessage({ type: 'open-guides' })),
            field('Help topic', topic), button('Read Help', () => vscode.postMessage({ type: 'help', topic: topic.value }))); root.append(card);
    }
    if (operations[state.screen]?.length) addNativeControls(root);
}
function addRunActivityControls(root) {
    const card = text('section', '', 'card'), session = document.createElement('input');
    const latest = [...state.observations].reverse().find(row => row.operation === 'trail_query');
    const page = latest?.output?.structuredContent?.result;
    const previous = latest?.input?.request?.arguments?.session;
    session.maxLength = 32;
    session.value = previous ?? '';
    session.pattern = '[0-9a-f]{32}';
    const read = cursor => {
        if (!session.value || !session.reportValidity()) return;
        vscode.postMessage({ type: 'run-activity', session: session.value, ...(cursor ? { cursor } : {}) });
    };
    card.append(text('h2', 'Run activity'), field('Workbench session ID', session),
        button('Read trail', () => read()));
    if (page?.status) {
        card.append(text('p', 'Trail ' + page.status.replaceAll('_', ' ') + ' · Recording ' + page.recording
            + ' · Client coverage ' + page.client_coverage + ' · Capture ' + page.disclosed_capture.replaceAll('_', ' ')));
        if (page.gaps?.length) {
            const gaps = document.createElement('ul');
            gaps.setAttribute('aria-label', 'Recording gaps');
            for (const gap of page.gaps) gaps.append(text('li', gap.kind.replaceAll('_', ' ') + ' · ' + (gap.count ?? 'count unknown')));
            card.append(gaps);
        }
        for (const { row } of page.events ?? []) {
            const event = row.event;
            const label = [row.sequence, row.status, row.witness.kind.replaceAll('_', ' '), event.kind.replaceAll('_', ' ')];
            if (event.kind === 'test_receipt') {
                label.push(event.runner, event.completion.replaceAll('_', ' '), 'capture ' + event.capture_state);
                if (event.counts) label.push(event.counts.passed + ' passed, ' + event.counts.failed + ' failed, ' + event.counts.ignored + ' ignored');
                if (event.failing_names.length) label.push(event.failing_names.join(', '));
            }
            card.append(text('p', label.join(' · ')));
        }
        if (page.next_cursor) card.append(button('Read next trail page', () => {
            if (session.value === previous) read(page.next_cursor);
        }, true));
    }
    root.append(card);
}
function signal(label, value) { const node = text('div', ''); node.append(text('strong', label), text('span', value)); return node; }
function renderObservation(observation) {
    const details = document.createElement('details'), summary = document.createElement('summary');
    const selected = document.createElement('input'); selected.type = 'checkbox'; selected.dataset.observation = observation.id; selected.setAttribute('aria-label', 'Select ' + observation.operation + ' for export');
    summary.append(selected, document.createTextNode(' ' + observation.operation + (observation.ok ? ' — complete' : ' — error')));
    const body = text('div', '', 'operation-body'), signals = text('div', '', 'signals');
    signals.append(signal('Readiness', observation.signals.readiness.join('; ') || 'Not reported'), signal('Coverage', observation.signals.coverage.join('; ') || 'Not reported'),
        signal('Continuation', observation.signals.continuation.length ? JSON.stringify(observation.signals.continuation) : 'None reported'),
        signal('Truncation', observation.signals.truncated ? 'Native result reports truncation or omission' : 'None reported'),
        signal('Error', observation.error || 'None'),
        signal('Retry', observation.ok ? 'Not needed' : observation.retryable === true ? 'Native response permits retry' :
            observation.retryable === false ? 'Native response refuses retry' : 'Outcome unconfirmed. Check the original request.'),
        signal('Retry after', observation.retryAfterMs === undefined ? 'Unreported' : observation.retryAfterMs + ' ms'));
    body.append(signals, text('p', 'Captured ' + observation.capturedAt + (observation.httpStatus === null ? '' : ' · HTTP ' + observation.httpStatus), 'muted'),
        text('h3', 'Complete input'), text('pre', JSON.stringify(observation.input, null, 2)), text('h3', 'Complete output'), text('pre', JSON.stringify(observation.output, null, 2)));
    details.className = 'operation'; details.append(summary, body); return details;
}
function render() {
    const definition = screens.find(item => item.id === state.screen) ?? screens[0];
    $('title').textContent = definition.title + ' — AIRK Management (v2)'; $('description').textContent = definition.description;
    renderNavigation(); renderReadiness(); const controls = $('controls'); controls.replaceChildren(); if (state.busy) controls.append(text('p', 'Reading exact native results…', 'muted'));
    if (state.error) controls.append(text('p', state.error, 'error')); addScreenControls(controls);
    const results = $('observations'); results.replaceChildren(text('h2', 'Complete native results'));
    if (!state.observations.length && !state.busy) results.append(text('p', 'No result has been read yet.', 'muted'));
    for (const observation of state.observations) results.append(renderObservation(observation));
}
window.addEventListener('message', event => { if (event.data?.type === 'state') { state = event.data.state; render(); } });
vscode.postMessage({ type: 'ready' });
</script>
</body></html>`;
}
