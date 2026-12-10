// SPDX-License-Identifier: Apache-2.0
import type { Operation } from '../adminUiContract';
import type { NativeObservation } from './contracts';

type AdminRead = (operation: Operation, input: unknown) => Promise<NativeObservation>;
const record = (value: unknown): Record<string, unknown> | undefined =>
    value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : undefined;

export async function readCatalogOverview(read: AdminRead): Promise<NativeObservation[]> {
    const health = await read('service.health', 'health');
    const indexes = await read('indexes.list', { projects: { after: null, revision: null, limit: 32 } });
    const catalog = await read('catalog.page', { catalog_page: { request: { kind: 'indexes', index_id: null, project_id: null,
        after: null, expected_catalog_revision: null, limit: 32, max_bytes: 48 * 1024 } } });
    const observations = [health, indexes, catalog];
    const projects = indexes.ok && record(record(record(indexes.output)?.result)?.page)?.projects;
    if (!Array.isArray(projects)) return observations;
    const bindings = projects.map(project => record(record(project)?.registration)?.binding)
        .filter((binding): binding is string => typeof binding === 'string' && /^[0-9a-f]{64}$/.test(binding));
    observations.push(await read('service.workers', { workers: { projects: bindings } }));
    for (const project of bindings) observations.push(await read('indexes.progress', { progress: { project } }));
    return observations;
}
export const catalogControls = `
const catalogForm = { project: '', view: 'roots', draft: '', usedReview: '' };
function addCatalogControls(root) {
    const card = text('section', '', 'card'), pick = document.createElement('select'), view = document.createElement('select');
    const send = (operation, body) => vscode.postMessage({ type: 'native', operation, body });
    const pages = state.observations.filter(item => item.operation === 'indexes.list' && item.ok);
    const bindings = new Map();
    for (const entry of pages) for (const item of entry.output?.result?.page?.projects ?? []) {
        const project = item.registration;
        if (project && /^[0-9a-f]{64}$/.test(project.binding)) bindings.set(project.binding, project);
    }
    for (const project of bindings.values()) {
        const option = document.createElement('option'); option.value = project.binding;
        option.textContent = project.collection + ' · ' + project.root; pick.append(option);
    }
    for (const name of settingViews) {
        const option = document.createElement('option'); option.value = name; option.textContent = name.replaceAll('_', ' '); view.append(option);
    }
    let invalidate = () => {};
    if (bindings.has(catalogForm.project)) pick.value = catalogForm.project;
    view.value = catalogForm.view;
    pick.onchange = () => { catalogForm.project = pick.value; invalidate(); };
    view.onchange = () => { catalogForm.view = view.value; };
    card.append(text('h2', 'Registered indexes'));
    const after = pages.at(-1)?.output?.result?.page;
    if (after?.after) card.append(button('Load more registered indexes', () => send('indexes.list',
        { projects: { after: after.after, revision: after.revision, limit: 32 } })));
    const catalogs = state.observations.filter(item => item.operation === 'catalog.page' && item.ok && item.input?.catalog_page?.request.kind === 'indexes');
    const last = catalogs.at(-1);
    const page = last?.output?.result?.page;
    if (page?.continuation) card.append(button('Load more catalog indexes', () => send('catalog.page',
        { catalog_page: { request: { ...last.input.catalog_page.request, after: page.continuation, expected_catalog_revision: page.revision } } })));
    card.append(button('Read model catalog', () => send('models.catalog', { model_catalog: {} }), true));
    if (bindings.size) {
        card.append(field('Registered index', pick), field('Project settings view', view),
            button('Read settings', () => send('usage.document', { usage_document: { project: pick.value, read: { settings: { view: view.value } } } })),
            button('Inspect source status', () => send('indexes.inspect', { inspection: { project: pick.value } }), true),
            button('Read progress', () => send('indexes.progress', { progress: { project: pick.value } }), true),
            button('Watch status', () => vscode.postMessage({ type: 'catalog-watch-status', project: pick.value }), true));
        for (const paused of [true, false]) card.append(button(paused ? 'Pause indexing' : 'Resume indexing',
            () => send('indexes.pause', { pause: { project: pick.value, paused } }), true));
        for (const enabled of [true, false]) card.append(button(enabled ? 'Enable watch' : 'Disable watch',
            () => send('indexes.watch', { configure_watch: { project: pick.value, enabled } }), true));
        card.append(button('Queue reindex', () => send('jobs.enqueue', { enqueue: { project: pick.value, kind: 'rebuild' } }), true));
        const draft = document.createElement('textarea'); draft.value = catalogForm.draft;
        draft.placeholder = '{"operation":"vectors","enabled":false}';
        card.append(field('Configuration draft (JSON)', draft), button('Review configuration', () => {
            try { send('indexes.prepare_configuration', { prepare_configuration: { project: pick.value, draft: JSON.parse(draft.value) } }); }
            catch { draft.setCustomValidity('Enter valid JSON.'); draft.reportValidity(); }
        }));
        draft.oninput = () => { draft.setCustomValidity(''); catalogForm.draft = draft.value; invalidate(); };
        // The captured request may only be applied to its original binding and unchanged draft.
        const prepared = state.observations.filter(item => item.operation === 'indexes.prepare_configuration').at(-1);
        const request = prepared?.ok && prepared.output?.result?.status === 'configuration_prepared' && prepared.output.result.request;
        const project = prepared?.input?.prepare_configuration?.project;
        if (request && bindings.has(project)) {
            const apply = button('Apply this reviewed configuration', () => {
                if (apply.disabled) return;
                catalogForm.usedReview = prepared.id;
                apply.disabled = true;
                send('indexes.configure', { configure_project: { project, request } });
            });
            invalidate = () => {
                let matches = false;
                try { matches = JSON.stringify(JSON.parse(draft.value)) === JSON.stringify(prepared.input.prepare_configuration.draft); } catch { /* incomplete draft */ }
                apply.disabled = !matches || pick.value !== project || catalogForm.usedReview === prepared.id;
            };
            invalidate();
            card.append(text('h3', 'Review configuration for ' + bindings.get(project).root), text('pre', JSON.stringify(request, null, 2)), apply);
        }
    }
    root.append(card);
}
`;
