// SPDX-License-Identifier: Apache-2.0
import { appearanceHeader, appearanceStyles } from '../appearanceView';
import { agentControlsScript } from '../airkctl/agents/managementWebview';
import { MANAGEMENT_OPERATIONS, MANAGEMENT_SCREENS } from './contracts';
import { serviceControls } from './serviceWebview';

import { catalogControls } from './catalog';
import { PROJECT_SETTING_VIEWS } from '../adminUiContract';
import { SERVICE_LIFECYCLE } from '../serviceLifecycle';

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
.airk-management nav section { min-width: 0; }
.airk-management .wk-rail nav button { white-space: normal; }
.airk-management .wk-header { grid-template-columns: minmax(0, 1fr); }
.airk-management .wk-header h1 { grid-row: auto; padding: 0; }
.airk-management .wk-header p { margin: 0; }
.airk-management a { color: var(--wk-purple); }
.airk-management :is(input, select, textarea) { color: var(--wk-ink); background: var(--wk-native-input, var(--wk-white)); border: 1px solid var(--wk-edge); border-radius: 6px; padding: .38rem .5rem; min-width: 0; max-width: 100%; }
.airk-management textarea { min-height: 8rem; width: 100%; resize: vertical; font-family: var(--wk-code); }
.airk-management input[type="checkbox"] { accent-color: var(--wk-action); }
.airk-management button:not(:disabled):hover, .airk-export > summary:hover { border-color: var(--wk-focus); }
.airk-management button.wk-primary { border: 1px solid var(--wk-action); }
.airk-management .wk-main button.secondary { background: var(--airk-secondary, var(--wk-white)); color: var(--airk-secondary-ink, var(--wk-purple)); }
.skip { position: absolute; left: -9999px; } .skip:focus { left: .5rem; top: .5rem; z-index: 4; padding: .5rem; background: var(--wk-white); }
.airk-management .status { display: flex; flex-wrap: wrap; gap: .5rem; margin: 1rem 0; }
.airk-management .error, .airk-management .danger { color: var(--wk-native-error, #932d2e); }
.airk-management .actions, .airk-management .fields { display: flex; flex-wrap: wrap; align-items: end; gap: .65rem; margin: .8rem 0; }
.airk-management label { display: grid; gap: .2rem; min-width: min(10rem, 100%); } .airk-management label.inline { display: inline-flex; min-width: 0; align-items: center; gap: .35rem; }
.airk-management .card { margin: .8rem 0; } .airk-management .card h2, .airk-management .card h3 { margin-top: 0; }
.airk-management .operation { border: 1px solid var(--wk-edge); border-radius: 6px; margin: .7rem 0; } .airk-management .operation summary { padding: .55rem .7rem; cursor: pointer; } .operation-body { padding: .1rem .8rem .8rem; }
.airk-management pre { white-space: pre-wrap; overflow-wrap: anywhere; max-height: 28rem; overflow: auto; background: var(--wk-canvas); padding: .65rem; }
.airk-management .muted { color: var(--wk-muted); } .airk-management .signals { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(12rem, 100%), 1fr)); gap: .5rem; }
.airk-management .signals div { border-left: 3px solid var(--wk-edge); padding-left: .45rem; } .airk-management .signals strong { display: block; }
.airk-management details > summary { font-weight: 600; cursor: pointer; }
.airk-export { position: relative; }
.airk-export > summary { padding: 6px 13px; color: var(--wk-purple); background: var(--wk-white); border: 1px solid var(--wk-edge); border-radius: 6px; }
.airk-export-options { position: absolute; top: calc(100% + 4px); z-index: 1; min-width: 100%; width: max-content; max-width: calc(100vw - 38px); display: grid; gap: 4px; padding: 8px; background: var(--wk-white); border: 1px solid var(--wk-edge); border-radius: 7px; }
.airk-export-options button { text-align: left; }
@media (max-width:550px) { .airk-management .wk-rail nav { display: flex; overflow: auto; } }
@media (forced-colors: active) { .airk-management :is(button, input, select, textarea, .wk-card, .operation, .airk-export-options) { border: 1px solid CanvasText; } .airk-management nav [aria-current="page"] { outline: 2px solid Highlight; } }
</style>
${appearanceStyles(nonce, true)}</head>
<body class="airk-surface">${appearanceHeader(nonce)}
<a class="skip" href="#main">Skip to management screen</a>
<div class="wk-shell airk-management"><aside class="wk-rail"><div class="wk-brand"><i aria-hidden="true"></i>AIRK</div>
<nav id="navigation" aria-label="AIRK management screens"></nav></aside>
<main class="wk-main" id="main" tabindex="-1"><header class="wk-header"><h1 id="title">AIRK Management (v2)</h1><p id="description"></p></header>
<div id="readiness" class="status"></div><p id="lifecycle-outcome" role="status" hidden></p>
<section id="controls" aria-label="Management controls"></section><section id="observations" class="wk-card" aria-label="Complete native results" aria-live="polite"></section></main></div>
<script nonce="${nonce}">
const vscode = acquireVsCodeApi();
initializeAirkAppearance(vscode);
const screens = ${json(MANAGEMENT_SCREENS)};
const operations = ${json(MANAGEMENT_OPERATIONS)};
const lifecycle = ${json(SERVICE_LIFECYCLE)};
let state = { screen: 'indexes', ready: { trusted: false, nativeEnabled: false, service: 'not_observed' }, busy: false, observations: [], workspaceChoices: [], workspaceFolders: [] };
const $ = id => document.getElementById(id);
const text = (tag, value, className) => { const node = document.createElement(tag); node.textContent = value; if (className) node.className = className === 'card' ? 'card wk-card' : className; return node; };
const button = (label, run, secondary = false) => { const node = text('button', label, secondary ? 'secondary' : 'wk-primary'); node.type = 'button'; node.addEventListener('click', run); return node; };
const field = (label, control) => { const node = text('label', label); node.append(control); return node; };
let nativeLifecycleDraft;
const selectedIds = () => [...document.querySelectorAll('input[data-observation]:checked')].map(node => node.dataset.observation);
function navigate(screen) { vscode.postMessage({ type: 'screen', screen }); }
function renderNavigation() {
    const root = $('navigation'); root.replaceChildren();
    const groups = state.focusedIndex ? [['Manage', ['indexes', 'jobs']]] : [
        ['Manage', ['indexes', 'jobs', 'service', 'agents']],
        ['Settings', ['workspace', 'records', 'scoring']],
        ['Help', ['help']],
    ];
    for (const [label, ids] of groups) {
        const group = text('section', '');
        group.append(text('span', label, 'wk-eyebrow'));
        for (const id of ids) {
            const screen = screens.find(row => row.id === id);
            const item = button(screen.title, () => navigate(screen.id), true);
            if (state.screen === screen.id) item.setAttribute('aria-current', 'page');
            group.append(item);
        }
        root.append(group);
    }
}
function renderReadiness() {
    const root = $('readiness'); root.replaceChildren(
        text('span', 'Workspace trust: ' + (state.ready.trusted ? 'trusted' : 'untrusted'), 'wk-badge'),
        text('span', 'Native execution: ' + (state.ready.nativeEnabled ? 'enabled' : 'disabled'), 'wk-badge'),
        text('span', 'Service: ' + (state.screen === 'service' && state.ready.service === 'ready' ? 'running' : state.ready.service), 'wk-badge'));
    const outcome = $('lifecycle-outcome');
    const completed = state.screen === 'service' && state.lifecycle?.phase === 'done' ? state.lifecycle : undefined;
    outcome.textContent = completed?.outcome ?? '';
    outcome.className = completed?.failed ? 'error' : '';
    outcome.setAttribute('role', completed?.failed ? 'alert' : 'status');
    outcome.hidden = !completed;
}
function refresh() { vscode.postMessage({ type: 'refresh' }); }
function addNativeControls(root) {
    const details = document.createElement('details'), summary = text('summary', 'Run an exact native management operation');
    const select = document.createElement('select'), body = document.createElement('textarea');
    select.setAttribute('aria-label', 'Native management operation'); body.setAttribute('aria-label', 'Complete native request body');
    for (const operation of operations[state.screen] ?? []) { const option = document.createElement('option'); option.value = operation; option.textContent = operation; select.append(option); }
    body.value = '{}';
    const run = button(state.screen === 'indexes' || state.screen === 'service' ? 'Review and run native request' : 'Run native request', () => {
        try {
            const value = JSON.parse(body.value);
            if (select.value === 'service.stop' || select.value === 'service.restart') nativeLifecycleDraft = body.value;
            vscode.postMessage({ type: 'native', operation: select.value, body: value });
        }
        catch { body.setCustomValidity('Enter valid JSON.'); body.reportValidity(); setTimeout(() => body.setCustomValidity(''), 2000); }
    });
    const pending = state.lifecycle?.phase === 'pending' ? state.lifecycle.action : undefined;
    if (state.screen === 'service' && pending && pending !== 'start') {
        run.textContent = lifecycle[pending].pending;
        run.disabled = true;
        run.setAttribute('aria-busy', 'true');
        select.value = 'service.' + pending;
        body.value = nativeLifecycleDraft ?? '{}';
        details.open = true;
    }
    const actions = text('div', '', 'actions'); actions.append(field('Operation', select), run);
    details.append(summary, text('p', 'The exact JSON body is sent unchanged through the verified owner session. Mutations require review. Unknown outcomes are retained and are never automatically replayed.', 'muted'), actions, field('Request body (JSON)', body));
    root.append(details);
}
function addScoringControls(root) {
    const observation = [...state.observations].reverse().find(item => item.operation === 'workbench.scoring_status');
    const status = observation?.ok && observation.output;
    if (!state.scoringLines || !status) return;

    const card = text('section', '', 'card');
    card.append(text('h2', 'Local scoring'));
    for (const line of state.scoringLines ?? []) card.append(text('p', line));
    const choices = [['search', 'Search reranking', status.search_enabled], ['screen-context', 'Screen-context selection', status.screen_context_enabled]];
    for (const [setting, label, enabled] of choices) {
        const row = text('p', '');
        const toggle = button(enabled ? 'Turn off ' + label : 'Enable ' + label, () => vscode.postMessage({
            type: 'scoring-setting', setting, enabled: !enabled, expectedRevision: status.configuration_revision,
        }));
        toggle.disabled = state.busy;
        row.append(toggle);
        card.append(row);
    }
    root.append(card);
}
${serviceControls}

${agentControlsScript}

const settingViews = ${json(PROJECT_SETTING_VIEWS)};
${catalogControls}
function exportMenu() {
    const menu = text('details', '', 'airk-export');
    const summary = text('summary', 'Copy or save…');
    const options = text('div', '', 'airk-export-options');
    for (const [format, label] of [['json', 'JSON'], ['markdown', 'Markdown']]) {
        for (const [scope, selection] of [['complete', () => []], ['selected', selectedIds]]) {
            for (const [type, action] of [['copy', 'Copy'], ['save', 'Save']]) {
                options.append(button(action + ' ' + scope + ' ' + label, () => {
                    const selected = selection();
                    if (scope === 'selected' && !selected.length) return;
                    vscode.postMessage({ type, selected, ...(format === 'markdown' ? { format } : {}) });
                    menu.open = false;
                    summary.focus();
                }, true));
            }
        }
    }
    menu.addEventListener('keydown', event => {
        if (event.key === 'Escape' && menu.open) {
            event.preventDefault();
            menu.open = false;
            summary.focus();
        }
    });
    menu.append(summary, options);
    return menu;
}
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
    actions.append(button('Refresh', refresh), exportMenu(),
        button('Feedback and issue reporting', () => vscode.postMessage({ type: 'feedback' }), true));
    if (state.screen === 'indexes' && state.observations.some(row => row.operation === 'catalog.page')) {
        actions.append(button('Export catalog rows', () => vscode.postMessage({ type: 'export-catalog', selected: selectedIds() }), true));
    }
    root.append(actions);
    if (state.screen === 'jobs') addJobsControls(root);
    if (state.screen === 'service') {
        const pending = state.lifecycle?.phase === 'pending';
        const starting = pending && state.lifecycle.action === 'start';
        const start = button(starting ? lifecycle.start.pending : lifecycle.start.label,
            () => vscode.postMessage({ type: 'service-command' }), true);
        start.disabled = pending;
        if (starting) start.setAttribute('aria-busy', 'true');
        root.append(start);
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
