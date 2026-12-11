// SPDX-License-Identifier: Apache-2.0
import { randomBytes } from 'node:crypto';
import * as vscode from 'vscode';
import { type Airkctl, errorOf } from './airkctl/index';
import type { AirkctlExplorerHost } from './airkctl/features/explorerHost';
import { AirkctlToolSession } from './airkctl/tools';
import type { RecipeMutation, ReusableReadPlanInputs } from './generated/i3';
import { chooseWorkbenchExport } from './workbench/export';
import { captureRecipeWindow, recipeMembershipRoots, recipeReadMatchesScope, serializeRecipeResponse } from './workbenchRecipeScope';

const classes = ['saved_query', 'reusable_read_plan'] as const;
const isRecipeClass = (value: unknown): value is typeof classes[number] =>
    classes.some(candidate => candidate === value);
const fields = (value: unknown): Record<string, unknown> =>
    value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};
const required = (value: string) => value.trim() ? undefined : 'Enter a value.';
const input = (prompt: string) => vscode.window.showInputBox({ prompt, validateInput: required });

async function showDocument(value: unknown, check: () => void): Promise<void> {
    check();
    const document = await vscode.workspace.openTextDocument({ language: 'json', content: serializeRecipeResponse(value, 2) });
    check();
    await vscode.window.showTextDocument(document);
}

/** Runs only on the native management host and keeps the selected window scope attached to every read. */
export async function manageWorkbenchRecipes(airkctl: Airkctl, host: AirkctlExplorerHost, active: () => boolean): Promise<void> {
    const text = vscode.window.activeTextEditor?.document.getText();
    const greeting = airkctl.session.hello;
    const window = host.windowScope;
    const rawScope = window.retryScope();
    const captured = captureRecipeWindow(rawScope);
    if (!greeting?.serviceInstance || !captured || window.searchScopeSummary().automatic) {
        throw Error('Apply one project and one index in Workspace switching.');
    }
    const selected = captured;
    const { index, project, namespace, revision } = selected;
    const identity = JSON.stringify(rawScope);
    const current = () => active() && host.trusted() && airkctl.session.hello === greeting
        && !window.searchScopeSummary().automatic && JSON.stringify(window.retryScope()) === identity;
    const check = () => {
        if (!current()) throw Error('The recipe window scope has changed.');
    };
    const show = (value: unknown) => showDocument(value, check);
    const catalog = async (kind: 'memberships' | 'sources') => {
        check();
        const response = await airkctl.session.control({ catalog_page: { request: {
            kind, index_id: index, project_id: kind === 'memberships' ? project : null,
            expected_catalog_revision: revision, after: null, limit: 32, max_bytes: 48 * 1024,
        } } });
        check();
        serializeRecipeResponse(response);
        return response;
    };
    check();
    const action = await vscode.window.showQuickPick([
        'Preview a workflow guide', 'Save search arguments from the active editor',
        'List saved recipes', 'Rerun a saved recipe', 'Preview recipe removal',
        'Export recipe classes', 'Preview and import a recipe bundle',
    ], { title: 'Saved searches and workflow guides', placeHolder: 'Choose a recipe action' });
    if (!action) return;
    const membership = await catalog('memberships');
    const roots = recipeMembershipRoots(membership, selected);
    if (!roots.length) throw Error('The current project does not grant any roots in this index.');
    const scope = { index_id: index, roots };
    const transport = new AirkctlToolSession(airkctl.session, { window: true, requireWindowScope: {
        namespace, expected_catalog_revision: revision, index_ids: [index], project_ids: [project],
    } }, {
        windowReadScope: () => current() ? window.retryScope() : undefined,
        windowReadFailed: code => { if (current()) window.refused(code); },
    });
    async function read(name: string, args: Record<string, unknown>) {
        check();
        const request = { name, arguments: name === 'read_work' ? args : { ...args, response_mode: 'full' } };
        const response = fields(await transport.request('tools/call', request, 90_000));
        check();
        serializeRecipeResponse({ request, response });
        const payload = fields(response.structuredContent);
        if (!recipeReadMatchesScope(payload, { ...selected, owner: 'window', roots }, name, args)) {
            throw Error('The service returned a recipe result for a different selection.');
        }
        return { request, response };
    }
    async function owner(request: Record<string, unknown>) {
        check();
        const sourcePage = await catalog('sources');
        const page = fields(sourcePage.page);
        const whole = recipeMembershipRoots(membership, selected, true);
        const rows = Array.isArray(page.items) ? page.items.map(fields) : [];
        const enabled = rows.filter(row => fields(row.value).enabled === true);
        if (sourcePage.status !== 'catalog_page' || page.namespace !== namespace || page.revision !== revision || page.continuation !== null
            || !enabled.length || rows.some(row => row.kind !== 'source' || fields(row.value).index_id !== index)
            || enabled.some(row => !whole.includes(String(fields(row.value).id)))) {
            throw Error('Recipe transfers and changes require the whole current index.');
        }
        check();
        let response: unknown;
        try {
            response = await airkctl.oneShotJson(['records', 'owner'], { input: JSON.stringify(request) });
        } catch (error) {
            check();
            if (errorOf(error).code === 'import_archive_reset') {
                throw Error('The old import archive was reset. Preview the original bundle again to import it.');
            }
            throw error;
        }
        check();
        serializeRecipeResponse(response);
        return fields(response);
    }
    const mutate = (request: RecipeMutation) => owner({ action: 'recipe', scope, request });

    async function plan(arguments_: Record<string, unknown>): Promise<void> {
        const preview = await read('airk_parse', { schema: 'airk.parse.request/1', mode: 'prepare', ...arguments_ });
        await show(preview);
        const payload = fields(preview.response.structuredContent);
        const prepared = fields(payload.plan);
        if (payload.status !== 'prepared' || payload.executed !== false || typeof prepared.digest !== 'string') return;
        const choice = await vscode.window.showInformationMessage('Use the exact native plan in the JSON preview?', 'Run reviewed plan', 'Save reusable inputs');
        check();
        if (choice === 'Run reviewed plan') {
            const result = await read('airk_parse', { schema: 'airk.parse.request/1', mode: 'execute', plan: prepared, expected_digest: prepared.digest });
            await show({ preview, result });
            if (await vscode.window.showInformationMessage('Copy or save the reviewed plan and its receipt?', 'Export receipt') === 'Export receipt') {
                check();
                await chooseWorkbenchExport(airkctl, 'evidence', [preview, result], current);
            }
        } else if (choice === 'Save reusable inputs') {
            const title = await input('Name this reusable read plan');
            if (!title) return;
            const { tier, path_prefix, steps, budgets, output, verification_scope,
                verification, verification_max_sources, verification_max_bytes, verification_deadline_ms } = prepared;
            const inputs = { tier, path_prefix, steps, budgets, output, verification_scope,
                verification, verification_max_sources, verification_max_bytes, verification_deadline_ms };
            await show(await mutate({ operation: 'save_read_plan', id: randomBytes(16).toString('hex'),
                recipe: { title, capture: 'full_text', inputs: inputs as ReusableReadPlanInputs } }));
        }
    }
    async function replay(body: Record<string, unknown>, expected: string) {
        const args = fields(fields(body.recipe).inputs);
        if (body.class !== expected || !Object.keys(args).length) throw Error('The recipe has no retained inputs.');
        if (expected === 'saved_query') await show(await read('airk_search', args));
        else await plan({ plan: { schema: 'airk.parse.plan/1', ...args } });
    }

    try {
        switch (action) {
            case 'Preview a workflow guide': {
                const guide = await vscode.window.showQuickPick(
                    ['bug', 'api', 'explain', 'definition', 'documents', 'impact', 'tests', 'component', 'readiness'],
                    { placeHolder: 'Choose a workflow guide or read plan' });
                if (!guide) return;
                const path = await vscode.window.showInputBox({ prompt: 'Relative path prefix, or leave empty for the admitted index' });
                if (path === undefined) return;
                let id = guide;
                const parameters: Record<string, string> = {};
                if (guide === 'bug' || guide === 'api' || guide === 'explain') {
                    id = 'airk.core/' + guide;
                    if (guide !== 'explain') {
                        const query = await input('Search words');
                        if (query === undefined) return;
                        const symbol = await input('Symbol');
                        if (symbol === undefined) return;
                        Object.assign(parameters, { query, symbol });
                    }
                } else if (guide !== 'readiness' && guide !== 'component') {
                    const name = await vscode.window.showInputBox({ prompt: 'Name to look up, or leave empty for the default' });
                    if (name === undefined) return;
                    if (name.trim()) parameters.name = name.trim();
                }
                await plan({ recipe: { id, parameters }, ...(path || id.startsWith('airk.core/') ? { path_prefix: path } : {}) });
                return;
            }
            case 'Save search arguments from the active editor': {
                if (!text || Buffer.byteLength(text, 'utf8') > 24 * 1024) throw Error('Open search arguments as JSON up to 24 KiB.');
                const args = JSON.parse(text);
                const title = await input('Name this saved search');
                if (title) await show(await mutate({ operation: 'save_query', id: randomBytes(16).toString('hex'),
                    recipe: { title, capture: 'full_text', inputs: args } }));
                return;
            }
            case 'Export recipe classes': {
                const selected = await vscode.window.showQuickPick(classes, { canPickMany: true, placeHolder: 'Record classes to export' });
                if (!selected?.length) return;
                const file = await vscode.window.showSaveDialog({ filters: { 'AIRK transfer bundle': ['json'] } });
                if (file?.scheme !== 'file') return;
                await show(await owner({ action: 'export', source: { kind: 'native', scope, workspace: 'Workbench' }, classes: selected, output: file.fsPath }));
                return;
            }
            case 'Preview and import a recipe bundle': {
                const selected = await vscode.window.showQuickPick(classes, { canPickMany: true, placeHolder: 'Record classes to import' });
                if (!selected?.length) return;
                const [file] = await vscode.window.showOpenDialog({ canSelectMany: false, filters: { 'AIRK transfer bundle': ['json'] } }) ?? [];
                if (file?.scheme !== 'file') return;
                const preview = await owner({ action: 'preview_import', input: file.fsPath, classes: selected });
                await show(preview);
                if (typeof preview.review !== 'string' || await vscode.window.showWarningMessage(
                    'Import the exact reviewed manifest?', { modal: true }, 'Import reviewed bundle',
                ) !== 'Import reviewed bundle') return;
                const applied = await owner({ action: 'apply_import', input: file.fsPath, review: preview.review });
                await show(applied);
                const items = fields(applied.result).items;
                if (applied.status !== 'applied' || !Array.isArray(items)) return;
                const imported = items.flatMap(raw => {
                    const row = fields(raw), key = fields(row.key);
                    return isRecipeClass(row.class) && typeof key.id === 'string'
                        && (row.outcome === 'imported' || row.outcome === 'already_imported')
                        ? [{ label: key.id, description: row.class, key }] : [];
                });
                if (!imported.length) return;
                const choice = await vscode.window.showQuickPick(imported, { placeHolder: 'Use an imported recipe in this index' });
                if (!choice) return;
                const reopened = await owner({ action: 'reopen_import', key: choice.key });
                await show(reopened);
                if (reopened.status === 'found') {
                    const item = fields(fields(reopened.result).item);
                    await replay(fields(fields(item.payload).body), choice.description);
                }
                return;
            }
            default: {
                type Choice = (vscode.QuickPickItem & { ref: { id: string; class: typeof classes[number] } })
                    | (vscode.QuickPickItem & { page: 'previous' | 'next' });
                const cursors: (string | undefined)[] = [undefined];
                let position = 0;
                let choice: Extract<Choice, { ref: unknown }> | undefined;
                while (!choice) {
                    const cursor = cursors[position];
                    const { response } = await read('read_work', { view: 'list', project_id: project, classes, limit: 32,
                        ...(cursor && { cursor }) });
                    const page = fields(fields(response.structuredContent).result);
                    if ((page.disclosure !== 'titles_only' && page.disclosure !== 'full_text') || !Array.isArray(page.records)) {
                        throw Error('The service did not return saved recipe titles.');
                    }
                    const options: Choice[] = page.records.flatMap(raw => {
                        const row = fields(raw), ref = fields(row.ref), record = fields(row.record);
                        return typeof record.title === 'string' && typeof ref.id === 'string' && isRecipeClass(ref.class)
                            ? [{ label: record.title, description: ref.class === 'saved_query' ? 'Saved search' : 'Workflow guide',
                                ref: { id: ref.id, class: ref.class } }] : [];
                    });
                    const shown = options.length;
                    const next = typeof page.next_cursor === 'string' && page.next_cursor ? page.next_cursor : undefined;
                    const more = !!next && !cursors.slice(0, position + 1).includes(next);
                    if (position > 0) options.push({ label: 'Previous page', page: 'previous' });
                    if (more) options.push({ label: 'Load more saved recipes', page: 'next' });
                    if (!options.length) {
                        await vscode.window.showInformationMessage('No saved searches or workflow guides in this folder.');
                        return;
                    }
                    const selected = await vscode.window.showQuickPick(options, { title: 'Saved recipes · page ' + (position + 1),
                        placeHolder: shown.toLocaleString() + ' shown' + (more ? ' · more available' : '') });
                    if (!selected) return;
                    check();
                    if ('ref' in selected) choice = selected;
                    else if (selected.page === 'previous') position--;
                    else if (next) cursors[++position] = next;
                }
                if (action === 'List saved recipes') {
                    await vscode.window.showInformationMessage(choice.label + ' · ' + choice.description);
                    return;
                }
                if (action === 'Preview recipe removal') {
                    const preview = await mutate({ operation: 'preview_removal', ...choice.ref });
                    await show(preview);
                    const snapshot = fields(preview.preview).snapshot;
                    if (typeof snapshot !== 'string' || await vscode.window.showWarningMessage(
                        'Remove the reviewed recipe?', { modal: true }, 'Remove recipe',
                    ) !== 'Remove recipe') return;
                    await show(await mutate({ operation: 'remove', ...choice.ref, expected_snapshot: snapshot }));
                    return;
                }
                const opened = await read('read_work', { ref: choice.ref, view: 'detail' });
                const pageDetail = fields(fields(opened.response.structuredContent).result);
                await show(opened);
                await replay(fields(fields(fields(pageDetail.record).full_text).body), choice.ref.class);
            }
        }
    } finally {
        transport.close();
    }
}
