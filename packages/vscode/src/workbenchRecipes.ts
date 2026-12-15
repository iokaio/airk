// SPDX-License-Identifier: Apache-2.0
import { randomBytes } from 'node:crypto';
import * as vscode from 'vscode';
import { type Airkctl, errorOf } from './airkctl/index';
import type { AirkctlExplorerHost } from './airkctl/features/explorerHost';
import { AirkctlToolSession } from './airkctl/tools';
import { AirkctlCommandError } from './airkctl/session';
import type { RecipeMutation, ReusableReadPlanInputs, SavedQueryInputs } from './generated/i3';
import { HostResultPanel } from './management/impact/resultPanel';
import type { ResultSummary, ResultTable } from './management/impact/resultData';
import { chooseWorkbenchExport } from './workbench/export';
import { captureRecipeWindow, recipeMembershipRoots, recipeReadMatchesScope, serializeRecipeResponse } from './workbenchRecipeScope';

const classes = ['saved_query', 'reusable_read_plan'] as const;
const isRecipeClass = (value: unknown): value is typeof classes[number] =>
    classes.some(candidate => candidate === value);
const fields = (value: unknown): Record<string, unknown> =>
    value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};
const required = (value: string) => value.trim() ? undefined : 'Enter a value.';
const input = (prompt: string) => vscode.window.showInputBox({ prompt, validateInput: required });

const recipeTypes = [
    { label: 'Saved searches', value: 'saved_query' },
    { label: 'Workflow guides', value: 'reusable_read_plan' },
] as const;
const workflowGuides = [
    { label: 'Investigate a bug', value: 'bug' },
    { label: 'Trace an API contract', value: 'api' },
    { label: 'Explain a component', value: 'explain' },
    { label: 'Find a definition', value: 'definition' },
    { label: 'Find document evidence', value: 'documents' },
    { label: 'Review a change', value: 'impact' },
    { label: 'Find covering tests', value: 'tests' },
    { label: 'Inspect a component', value: 'component' },
    { label: 'Check index readiness', value: 'readiness' },
] as const;
function recipeType(value: typeof classes[number]): string {
    return value === 'saved_query' ? 'Saved search' : 'Workflow guide';
}
function words(value: unknown): string | undefined {
    return typeof value === 'string' && value.trim() ? value : undefined;
}
function rows(value: unknown): Record<string, unknown>[] {
    return Array.isArray(value) ? value.map(fields) : [];
}
function recordSummary(result: Record<string, unknown>, success: string): ResultSummary {
    const status = result.status;
    return { status: status === 'recording_off' ? 'Recording is off for this record type. Nothing was saved.'
        : status === 'missing' ? 'The selected record is unavailable.'
        : status === 'expired' ? 'The selected record has expired.'
        : status === 'saved' || status === 'previewed' || status === 'removed' || status === 'found'
            || status === 'exported' || (!!result.manifest && Array.isArray(result.omissions))
            ? success : 'AIRK could not confirm the requested change. Review the original result.' };
}
function savedDate(value: unknown): string {
    return typeof value === 'number' && Number.isFinite(value) && value >= 0 && value <= 8.64e15
        ? new Date(value).toISOString().slice(0, 10) : 'Date unavailable';
}

export class RecipeHandoffError extends Error {
    constructor(readonly destination: 'workspace' | 'service', message: string, cause?: unknown) {
        super(message, { cause });
    }
}

/** Runs only on the native management host and keeps the selected window scope attached to every read. */
export async function manageWorkbenchRecipes(airkctl: Airkctl, host: AirkctlExplorerHost, active: () => boolean,
    importOnly = false, projectMembers?: readonly { id: string; name: string }[]): Promise<void> {
    const editor = vscode.window.activeTextEditor;
    const selectedText = editor && !editor.selection.isEmpty ? editor.document.getText(editor.selection).trim() : '';
    const greeting = airkctl.session.hello;
    const window = host.windowScope;
    const rawScope = window.retryScope();
    const initialScope = JSON.stringify(rawScope);
    let destination = importOnly ? projectMembers?.[0]?.id : undefined;
    if (importOnly && projectMembers && projectMembers.length > 1) {
        destination = (await vscode.window.showQuickPick(projectMembers.map(member => ({ ...member, label: member.name })),
            { title: 'Destination folder for the imported records' }))?.id;
        if (!destination) return;
    }
    if (!active() || !host.trusted() || initialScope !== JSON.stringify(window.retryScope()))
        throw Error('The window folders changed. Choose the destination folder again.');
    const captured = captureRecipeWindow(rawScope, destination);
    if (!greeting?.serviceInstance || !captured || window.searchScopeSummary().automatic) {
        throw new RecipeHandoffError('workspace', 'In Projects, apply one project and one index to this window, then try again.');
    }
    const selected = captured;
    const { index, project, namespace, revision } = selected;
    const identity = JSON.stringify(rawScope);
    const current = () => active() && host.trusted() && airkctl.session.hello === greeting
        && !window.searchScopeSummary().automatic && JSON.stringify(window.retryScope()) === identity;
    const check = () => {
        if (!current()) throw Error('The recipe window scope has changed.');
    };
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
    const action = importOnly ? 'Import saved searches and guides' : await vscode.window.showQuickPick([
        'Preview a workflow guide', 'Save a search',
        'List saved searches and guides', 'Open a saved search or guide', 'Review removal',
        'Export saved searches and guides', 'Import saved searches and guides',
    ], { title: 'Saved searches and workflow guides', placeHolder: 'Choose a saved record action' });
    if (!action) return;
    const windowLabel = projectMembers?.find(member => member.id === index)?.name
        ?? window.searchScopeSummary().label ?? 'Selected project and folder';
    if (action === 'Import saved searches and guides' && !importOnly) {
        const choice = await vscode.window.showInformationMessage(
            'Review and import saved searches and workflow guides in the browser Workbench.',
            'Open browser Workbench',
        );
        if (choice !== 'Open browser Workbench') return;
        check();
        const args = ['--path', `/admin/spaces/${project}/workbench/records`];
        try {
            const result = await airkctl.openAdmin(args);
            if (result.class !== 'success') throw new AirkctlCommandError(args, result);
        } catch (cause) {
            throw new RecipeHandoffError('service', 'AIRK couldn’t open the browser Workbench. Check the service connection before trying the import again.', cause);
        }
        return;
    }
    const pending = 'Reading saved searches and workflow guides…';
    let panel: HostResultPanel | undefined;
    const start = () => panel ??= new HostResultPanel(action, pending, current, {
        surface: 'workbench', page: 'Local records', heading: action === 'Preview a workflow guide' ? 'Workflow guide' : undefined,
    });
    let lastOwnerReceipt: { request: unknown; response: unknown } | undefined;
    const show = (title: string, summary: ResultSummary, value: unknown) => {
        check();
        const retained = lastOwnerReceipt?.response === value ? lastOwnerReceipt : value;
        serializeRecipeResponse(retained);
        const technical = { value: retained, filename: 'airk-record-result.json' };
        start().show({ phase: 'success', title, pending, summary: {
            ...summary, facts: [{ label: 'Scope', value: windowLabel }, ...(summary.facts ?? [])],
        }, technical });
    };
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
        start();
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
        if (!importOnly) start();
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
        const parsed = fields(response);
        const receipt = { request, response: parsed };
        serializeRecipeResponse(receipt);
        lastOwnerReceipt = receipt;
        return parsed;
    }
    const mutate = (request: RecipeMutation) => owner({ action: 'recipe', scope, request });

    async function importRecipes(): Promise<void> {
        const requested = await vscode.window.showQuickPick(recipeTypes.map(choice => ({ ...choice, picked: true })),
            { canPickMany: true, title: 'Record types to import into ' + windowLabel });
        if (!requested?.length) return;
        check();
        const file = (await vscode.window.showOpenDialog({ title: 'Choose a saved search or workflow guide bundle',
            filters: { JSON: ['json'] }, canSelectMany: false }))?.[0];
        if (!file) return;
        check();
        if (file.scheme !== 'file' || (await vscode.workspace.fs.stat(file)).size > 60 * 1024)
            throw Error('Choose a local recipe bundle of at most 60 KiB.');
        const bytes = await vscode.workspace.fs.readFile(file);
        if (bytes.byteLength > 60 * 1024) throw Error('Recipe bundle exceeds 60 KiB.');
        check();
        const bundle = new TextDecoder('utf-8', { fatal: true }).decode(bytes);
        const offered = fields(fields(JSON.parse(bundle)).manifest).classes;
        const chosen = requested.map(choice => choice.value).filter(value => Array.isArray(offered) && offered.includes(value));
        if (!chosen.length) throw Error('The file contains none of the selected recipe types.');
        const preview = await mutate({ operation: 'preview_bundle', bundle, classes: chosen });
        if (preview.status !== 'previewed' || typeof preview.review !== 'string' ||
            !/^[a-f0-9]{32}$/.test(preview.review)) throw Error('AIRK could not review this recipe bundle.');
        const plan = fields(preview.plan);
        const items = rows(plan.items), ready = items.filter(item => item.outcome === 'imported').length;
        const omissions = rows(plan.citation_omissions).length;
        if (!ready) {
            void vscode.window.showInformationMessage('No new items can be imported from the selected file.');
            return;
        }
        const accept = await vscode.window.showWarningMessage('Import ' + ready + (ready === 1 ? ' item' : ' items') + ' into ' + windowLabel + '?',
            { modal: true, detail: ready + ' of ' + items.length + ' items can be imported. ' + omissions + ' records have citation omissions.' }, 'Import reviewed items');
        if (accept !== 'Import reviewed items') return;
        check();
        try {
            const result = await mutate({ operation: 'apply_bundle', bundle, review: preview.review });
            if (result.status !== 'applied' || !Array.isArray(fields(result.result).items)) throw Error('The import was not confirmed.');
            const count = rows(fields(result.result).items).filter(item => item.outcome === 'imported').length;
            void vscode.window.showInformationMessage('Imported ' + count + (count === 1 ? ' item' : ' items') + ' into ' + windowLabel + '.');
        } catch (error) {
            if (error instanceof AirkctlCommandError && error.result.class === 'refused') throw error;
            throw Error('AIRK could not confirm the import. Review the same bundle again to check what was saved.', { cause: error });
        }
    }

    if (importOnly) {
        try { await importRecipes(); } finally { transport.close(); }
        return;
    }

    async function plan(arguments_: Record<string, unknown>): Promise<void> {
        const preview = await read('airk_parse', { schema: 'airk.parse.request/1', mode: 'prepare', ...arguments_ });
        const payload = fields(preview.response.structuredContent);
        const prepared = fields(payload.plan);
        if (payload.status !== 'prepared' || payload.executed !== false || typeof prepared.digest !== 'string') {
            start().show({ phase: 'error', title: 'Review workflow guide', pending, dispatch: 'read',
                diagnostic: { code: 'workflow_plan_unavailable' }, technical: { value: preview, filename: 'airk-workflow.json' } });
            return;
        }
        const stepCount = rows(prepared.steps).length;
        show('Review workflow guide', {
            status: 'Review the reads below before running this guide.',
            facts: words(prepared.path_prefix) ? [{ label: 'Folder filter', value: String(prepared.path_prefix) }] : [],
            workflow: { plan: prepared },
        }, preview);
        const choice = await vscode.window.showInformationMessage(
            stepCount === 1 ? 'Review the step below before running or saving this guide.'
                : 'Review the ' + stepCount + ' workflow steps below before running or saving this guide.',
            'Run reviewed guide', 'Save workflow guide',
        );
        check();
        if (choice === 'Run reviewed guide') {
            const result = await read('airk_parse', { schema: 'airk.parse.request/1', mode: 'execute', plan: prepared, expected_digest: prepared.digest });
            const payload = fields(result.response.structuredContent);
            show('Workflow run', {
                status: payload.executed === true ? 'The service ran the reviewed guide.' : 'AIRK could not confirm execution of this guide.',
                workflow: { plan: prepared, results: rows(payload.steps).map(step => words(step.status) ?? '') },
            }, { preview, result });
            if (await vscode.window.showInformationMessage('Copy or save the reviewed plan and its receipt?', 'Export receipt') === 'Export receipt') {
                check();
                await chooseWorkbenchExport(airkctl, 'evidence', [preview, result], current);
            }
        } else if (choice === 'Save workflow guide') {
            const title = await input('Name this workflow guide');
            if (!title) return;
            const { tier, path_prefix, steps, budgets, output, verification_scope,
                verification, verification_max_sources, verification_max_bytes, verification_deadline_ms } = prepared;
            const inputs = { tier, path_prefix, steps, budgets, output, verification_scope,
                verification, verification_max_sources, verification_max_bytes, verification_deadline_ms };
            const saved = await mutate({ operation: 'save_read_plan', id: randomBytes(16).toString('hex'),
                recipe: { title, capture: 'full_text', inputs: inputs as ReusableReadPlanInputs } });
            show('Save workflow guide', recordSummary(saved, title + ' was saved.'), saved);
        }
    }
    async function replay(body: Record<string, unknown>, expected: string) {
        const args = fields(fields(body.recipe).inputs);
        if (body.class !== expected || !Object.keys(args).length) throw Error('The recipe has no retained inputs.');
        if (expected === 'saved_query') {
            const result = await read('airk_search', args);
            const hits = rows(fields(result.response.structuredContent).hits);
            const table: ResultTable = { label: 'Matching passages', columns: ['Source', 'Excerpt'], rows: hits.map(hit => {
                const citation = fields(hit.citation), path = words(citation.path) ?? words(hit.path) ?? 'Source unavailable';
                const first = citation.start_line;
                return [typeof first === 'number' ? path + ':' + first : path, words(hit.text) ?? 'Excerpt unavailable'];
            }) };
            show('Saved search results', {
                status: hits.length ? hits.length + ' matching passages returned.' : 'No matching passages were returned.',
                facts: words(args.query) ? [{ label: 'Search', value: String(args.query) }] : [],
                tables: [table],
            }, result);
        } else await plan({ plan: { schema: 'airk.parse.plan/1', ...args } });
    }

    try {
        switch (action) {
            case 'Preview a workflow guide': {
                const picked = await vscode.window.showQuickPick([...workflowGuides],
                    { title: 'Choose a workflow guide' });
                if (!picked) return;
                const guide = picked.value;
                const path = await vscode.window.showInputBox({
                    title: 'Folder within this index (optional)',
                    prompt: 'Leave blank to use the whole selected index.',
                });
                if (path === undefined) return;
                let id: string = guide;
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
            case 'Save a search': {
                const query = await vscode.window.showInputBox({
                    prompt: 'Search query', value: selectedText,
                    validateInput: value => !value.trim() || Buffer.byteLength(value, 'utf8') > 4096
                        ? 'Enter a search of up to 4,096 UTF-8 bytes.' : undefined,
                });
                if (!query) return;
                const folder = await vscode.window.showInputBox({ prompt: 'Folder within the index', placeHolder: 'Any readable folder' });
                if (folder === undefined) return;
                const omitted = await vscode.window.showInputBox({ prompt: 'Exclude a folder', placeHolder: 'No excluded folder' });
                if (omitted === undefined) return;
                const title = await input('Name this saved search');
                if (!title) return;
                const inputs: SavedQueryInputs = { query,
                    ...(folder.trim() ? { path_prefix: folder.trim() } : {}),
                    ...(omitted.trim() ? { exclude_path_prefix: omitted.trim() } : {}),
                };
                const saved = await mutate({ operation: 'save_query', id: randomBytes(16).toString('hex'),
                    recipe: { title, capture: 'full_text', inputs } });
                const summary = recordSummary(saved, title + ' was saved.');
                show('Save search', { ...summary, facts: [{ label: 'Search', value: query }] }, saved);
                return;
            }
            case 'Export saved searches and guides': {
                const selected = await vscode.window.showQuickPick([...recipeTypes], { canPickMany: true, title: 'Choose what to export' });
                if (!selected?.length) return;
                const file = await vscode.window.showSaveDialog({
                    title: 'Save AIRK record bundle',
                    saveLabel: 'Save',
                    defaultUri: vscode.workspace.workspaceFolders?.[0]?.uri,
                    filters: { 'AIRK transfer bundle': ['json'] },
                });
                if (file?.scheme !== 'file') return;
                const request = { action: 'export', source: { kind: 'native', scope, workspace: 'Workbench' },
                    classes: selected.map(item => item.value), output: file.fsPath };
                const result = await owner(request);
                const summary = recordSummary(result, 'The record bundle was saved.');
                const manifest = fields(result.manifest);
                const omissions = rows(result.omissions), references = rows(result.unbundled_references);
                const included = rows(manifest.entries), scoped = rows(manifest.omissions);
                const omitted = typeof result.omitted_count === 'number' ? result.omitted_count : omissions.length + scoped.length;
                const unrecorded = Math.max(0, omitted - omissions.length - scoped.length);
                const reasons: Readonly<Record<string, string>> = {
                    capture_excluded: 'Excluded by recording settings', expired: 'Retention expired', outside_scope: 'Outside selected folders',
                };
                const tables: ResultTable[] = [];
                if (omitted) tables.push({ label: 'What was left out', columns: ['Item', 'Reason'], rows: [
                    ...omissions.map((item, index) => [
                        'Record ' + (index + 1), reasons[words(item.reason) ?? ''] ?? 'Reason unavailable',
                    ]),
                    ...scoped.flatMap((item, index) => rows(item.citations).map(citation => {
                        const cited = fields(citation.locator), lines = fields(cited.lines);
                        const path = words(cited.source_relative_path);
                        const label = 'Record with withheld citations ' + (index + 1);
                        const position = typeof citation.ordinal === 'number' ? ' · Citation ' + (citation.ordinal + 1) : '';
                        if (path) return [label + position, 'In scope · ' + path + (typeof lines.first === 'number' ? ':' + lines.first : '')];
                        return [label + position, citation.reason === 'outside_scope' ? 'Outside selected folders' : 'Location unavailable'];
                    })),
                    ...(unrecorded ? [[unrecorded + (unrecorded === 1 ? ' additional omission' : ' additional omissions'),
                        'Individual details were not recorded']] : []),
                ] });
                if (included.length) tables.unshift({ label: 'Exported records', columns: ['Record', 'Type', 'Outcome'],
                    rows: included.map((entry, index) => ['Record ' + (index + 1),
                        isRecipeClass(entry.class) ? recipeType(entry.class) : 'Type unavailable', 'Included in the bundle']) });
                if (references.length) tables.push({ label: 'References outside the bundle', columns: ['Reference', 'Outcome'],
                    rows: references.map((_, index) => ['Reference ' + (index + 1), 'Linked record was not included; its name was not supplied']) });
                show('Export saved records', { ...summary, facts: [
                    { label: 'Requested record types', value: selected.map(item => item.label).join(', ') },
                    { label: 'Destination', value: file.fsPath },
                    ...(Array.isArray(manifest.entries) ? [{ label: 'Records exported', value: included.length }] : []),
                    ...(omitted ? [{ label: 'Omissions', value: omitted }] : []),
                ], tables }, { request, response: result });
                return;
            }
            default: {
                const pages = [];
                const cursors: (string | undefined)[] = [undefined];
                let position = 0;
                for (;;) {
                    const cursor = cursors[position];
                    const result = await read('read_work', { view: 'list', project_id: project, classes, limit: 32,
                        ...(cursor ? { cursor } : {}) });
                    pages[position] = result;
                    const page = fields(fields(result.response.structuredContent).result);
                    if ((page.disclosure !== 'titles_only' && page.disclosure !== 'full_text') || !Array.isArray(page.records)) {
                        throw Error('The service did not return saved record titles.');
                    }
                    const next = words(page.next_cursor);
                    const more = next && !cursors.slice(0, position + 1).includes(next);
                    const options = rows(page.records).flatMap(row => {
                        const ref = fields(row.ref), record = fields(row.record);
                        return words(record.title) && typeof ref.id === 'string' && /^[0-9a-f]{32}$/.test(ref.id) && isRecipeClass(ref.class)
                            ? [{ label: String(record.title), description: recipeType(ref.class),
                                detail: savedDate(fields(record.full_text).saved_at_ms), ref: { id: ref.id, class: ref.class } }] : [];
                    });
                    if (!options.length && !more && position === 0) {
                        start().show({ phase: 'empty', title: 'Saved searches and workflow guides', pending,
                            status: 'No saved searches or workflow guides in this folder.',
                            technical: { value: pages, filename: 'airk-saved-records.json' } });
                        return;
                    }
                    show('Saved searches and workflow guides', {
                        status: more ? 'More saved entries are available.' : options.length + ' entries on this page.',
                        tables: [{ label: 'Saved records', columns: ['Title', 'Type', 'Saved'],
                            rows: options.map(item => [item.label, item.description, item.detail]) }],
                    }, [...pages]);
                    const previousPage = { label: 'Previous page' };
                    const nextPage = { label: 'Load more saved recipes', description: 'More saved entries' };
                    if (action === 'List saved searches and guides') {
                        if (!more || await vscode.window.showInformationMessage(
                            'More saved entries are available.', nextPage.label,
                        ) !== nextPage.label) return;
                        cursors[++position] = next;
                        continue;
                    }
                    const choice = await vscode.window.showQuickPick([
                        ...options, ...(position ? [previousPage] : []), ...(more ? [nextPage] : []),
                    ], {
                        title: 'Saved recipes · page ' + (position + 1),
                        placeHolder: options.length.toLocaleString() + ' shown' + (more ? ' · more available' : ''),
                    });
                    if (!choice) return;
                    check();
                    if (choice === previousPage) { position--; continue; }
                    if (choice === nextPage && more) { cursors[++position] = next; continue; }
                    const item = options.find(option => option === choice);
                    if (!item) return;
                    if (action === 'Review removal') {
                        const preview = await mutate({ operation: 'preview_removal', ...item.ref });
                        const snapshot = fields(preview.preview).snapshot;
                        show('Review removal', recordSummary(preview, 'Review removing ' + item.label + ' from this folder.'), preview);
                        if (typeof snapshot !== 'string' || await vscode.window.showWarningMessage(
                            'Remove ' + item.label + ' from ' + windowLabel + '?',
                            { modal: true }, 'Remove saved item',
                        ) !== 'Remove saved item') return;
                        const removed = await mutate({ operation: 'remove', ...item.ref, expected_snapshot: snapshot });
                        show('Remove saved item', recordSummary(removed, item.label + ' was removed.'), removed);
                        return;
                    }
                    const opened = await read('read_work', { ref: item.ref, view: 'detail' });
                    const detail = fields(fields(opened.response.structuredContent).result);
                    const saved = fields(detail.record);
                    const stored = fields(fields(saved.full_text).body), args = fields(fields(stored.recipe).inputs);
                    const query = words(args.query), folder = words(args.path_prefix), omit = words(args.exclude_path_prefix);
                    const browse = item.ref.class === 'saved_query' ? 'Run saved search' : 'Review workflow guide';
                    show(item.label, {
                        status: detail.status === 'found' ? item.description : 'The saved item is unavailable.',
                        facts: [
                            ...(query ? [{ label: 'Search query', value: query }] : []),
                            ...(folder ? [{ label: 'Folder filter', value: folder }] : []),
                            ...(omit ? [{ label: 'Excluded folder', value: omit }] : []),
                            { label: 'Saved date', value: savedDate(fields(saved.full_text).saved_at_ms) },
                        ],
                        ...(item.ref.class === 'reusable_read_plan' ? { workflow: { plan: args } } : {}),
                    }, opened);
                    if (detail.status === 'found' && Object.keys(args).length
                        && await vscode.window.showInformationMessage(item.label, browse) === browse) {
                        check();
                        await replay(stored, item.ref.class);
                    }
                    return;
                }
            }
        }
    } catch (error) {
        if (!panel) throw error;
        const diagnostic = errorOf(error);
        panel.show({ phase: 'error', title: action, pending, dispatch: 'read',
            diagnostic: { code: diagnostic.code, retryable: diagnostic.retryable },
            technical: { value: diagnostic, filename: 'airk-record-error.json' } });
    } finally {
        transport.close();
    }
}
