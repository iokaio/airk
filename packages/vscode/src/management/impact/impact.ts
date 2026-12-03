// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import { isAbsolute, relative, sep } from 'node:path';
import { realpath } from 'node:fs/promises';
import { catalogItems } from '../../indexingCatalog';
import type { Airkctl } from '../../airkctl';
import type { AirkctlExplorerHost } from '../../airkctl/features/explorerHost';
import { AirkctlToolSession, ToolCallError } from '../../airkctl/tools';
import { agentFactRequest, MAP_FOCI, RELATED_PURPOSES, SESSIONS_ARGV } from '../../agentFacts';
import { changedPaths } from '../../explorerReview';
import { caseFold, displayPath } from '../../explorerSource';
import { chooseWorkbenchExport } from '../../workbench/export';
import type { WorkbenchExportPage } from '../../generated/i3';
import type { ScreenContextOrigin, ScreenOperation } from '../../generated/i2';

export type ScreenEvidenceSink = (origin: ScreenContextOrigin, text: string, label: string) => Promise<void>;

export const IMPACT_COMMAND = 'airk.management2.impact';
const actions = [
    { id: 'changes', label: 'Changed files' },
    { id: 'impact', label: 'Map impact candidates' },
    { id: 'tests', label: 'Review test candidates' },
    { id: 'map', label: 'Read session map' },
    { id: 'covering', label: 'Read covering tests' },
    { id: 'related', label: 'Read related code' },
    { id: 'sessions', label: 'Tracked agent sessions' },
    { id: 'trail', label: 'Read run activity by session ID' },
] as const;

function record(value: unknown): Record<string, unknown> {
    return value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};
}

function input(title: string, prompt?: string) {
    return vscode.window.showInputBox({ title, prompt });
}

async function factRequest(action: 'map' | 'covering' | 'related') {
    if (action === 'map') {
        const focus = await vscode.window.showQuickPick(MAP_FOCI.map(label => ({ label })), { title: 'Session map focus' });
        return focus ? agentFactRequest({ read: 'map', focus: focus.label }) : undefined;
    }
    if (action === 'covering') {
        const path = await input('Indexed source path');
        if (path === undefined) return;
        const symbol = await input('Symbol', 'Leave blank to inspect the whole file.');
        return symbol === undefined ? undefined : agentFactRequest({ read: 'tests', path, symbol });
    }
    const kind = await vscode.window.showQuickPick(['Indexed path or symbol', 'Described change'], { title: 'Related code input' });
    if (!kind) return;
    const subject = await input(kind === 'Described change' ? 'Describe the change' : 'Target path, path:line or symbol');
    if (subject === undefined) return;
    const purpose = await vscode.window.showQuickPick(RELATED_PURPOSES.map(label => ({ label })), { title: 'Related code purpose' });
    if (!purpose) return;
    const detail = await vscode.window.showQuickPick(['Full location detail', 'Standard location detail'], { title: 'Related code detail' });
    if (!detail) return;
    const deadline = await vscode.window.showInputBox({
        title: 'Related code deadline in milliseconds',
        prompt: 'Leave blank to use the service default.',
        validateInput: value => !value || (/^[0-9]+$/.test(value) && Number(value) >= 1 && Number(value) <= 30000)
            ? undefined : 'Use a whole number from 1 to 30000.',
    });
    if (deadline === undefined) return;
    const request = agentFactRequest({
        read: 'related', purpose: purpose.label, detail: detail === 'Full location detail',
        ...(kind === 'Described change' ? { change: subject } : { symbol: subject }),
    });
    return deadline ? { ...request, arguments: { ...request.arguments, deadline_ms: Number(deadline) } } : request;
}

async function editorChanges(root: string) {
    const result = await changedPaths(root);
    if (result.git !== 'available') throw Error('The built-in Git extension has no change observation for this index root.');
    const dirty = new Set(vscode.workspace.textDocuments.filter(document => document.uri.scheme === 'file' && document.isDirty)
        .map(document => caseFold(document.uri.fsPath)));
    return { format: 'editor_git', files: result.changes.map(change => ({
        path: change.path, change: change.change, staged: change.staged, unstaged: change.workingTree ?? false,
        dirty: dirty.has(caseFold(change.file)),
        ...(change.originalPath ? { original_path: change.originalPath } : {}),
    })) };
}

function body(page: WorkbenchExportPage): Record<string, unknown> {
    return record(record(page.response).structuredContent);
}

export function registerImpactManagement(host: AirkctlExplorerHost, airkctl: Airkctl, attach: ScreenEvidenceSink): vscode.Disposable {
    return vscode.commands.registerCommand(IMPACT_COMMAND, async () => {
        let transport: AirkctlToolSession | undefined;
        try {
            if (!vscode.workspace.isTrusted || airkctl.state.kind !== 'ready') {
                throw Error('Impact reads require a trusted workspace and the verified AIRK Service.');
            }
            const action = await vscode.window.showQuickPick([...actions], { title: 'AIRK Evidence desk and Run activity' });
            if (!action) return;
            const scope = host.windowScope;
            const confirmed = record(scope.retryScope());
            const active = record(confirmed.window_scope_selection);
            const readScope = confirmed.scope_identity;
            const indexes = active.index_ids, projects = active.project_ids;
            if (!scope.active || typeof readScope !== 'string' || !/^[0-9a-f]{64}$/.test(readScope)
                || typeof active.namespace !== 'string' || !Number.isSafeInteger(active.expected_catalog_revision)
                || !Array.isArray(indexes) || !indexes.length || !indexes.every(id => typeof id === 'string')
                || !Array.isArray(projects) || !projects.every(id => typeof id === 'string')) {
                throw Error('Choose a readable WindowScope in Workspace switching.');
            }
            const selection = { index_ids: indexes, project_ids: projects };
            const authority = JSON.stringify(confirmed);
            const current = () => vscode.workspace.isTrusted && airkctl.state.kind === 'ready' && scope.active
                && JSON.stringify(scope.retryScope()) === authority;
            const requireCurrent = () => {
                if (!current()) throw Error('The window scope changed. Start the read again.');
            };
            const nativeSession = () => transport ??= new AirkctlToolSession(airkctl.session, { window: true }, {
                windowReadScope: () => scope.retryScope(),
                windowReadFailed: code => scope.refused(code),
            });
            const pages: WorkbenchExportPage[] = [];
            let operation: ScreenOperation | undefined;
            const read = async (name: string, args: Record<string, unknown>) => {
                requireCurrent();
                const request = { name, arguments: { ...args, ...(name === 'trail_query' ? {} : { response_mode: 'full' }) } };
                let response: unknown;
                try {
                    response = await nativeSession().request('tools/call', request, 90_000);
                } catch (error) {
                    if (!(error instanceof ToolCallError) || !error.result) throw error;
                    response = { status: 'failure', error: error.result.error, stdout: error.result.stdout, stderr: error.result.stderr };
                }
                if (!current()) throw Error('The window scope changed before the native read returned.');
                pages.push({ request, response });
            };
            if (action.id === 'sessions') {
                if (!current()) return;
                const response = await airkctl.session.json(SESSIONS_ARGV);
                if (!current()) throw Error('The window scope changed before the native read returned.');
                pages.push({ request: { argv: SESSIONS_ARGV }, response });
            } else if (action.id === 'trail') {
                if (selection.index_ids.length !== 1) throw Error('Choose one index in Workspace switching for run activity.');
                const session = await input('Tracked session ID');
                if (session === undefined) return;
                await read('trail_query', { session });
            } else if (action.id === 'related' || action.id === 'covering' || action.id === 'map') {
                const request = await factRequest(action.id);
                if (!request) return;
                const combined = action.id === 'related' && selection.index_ids.length > 1;
                if (!combined && selection.index_ids.length !== 1) {
                    throw Error('Choose one index in Workspace switching for this read.');
                }
                if (combined && !selection.project_ids.length) throw Error('Choose a Project for the combined Related read.');
                operation = action.id === 'map' ? 'session_map' : action.id === 'covering' ? 'covering_tests' : 'related_code';
                await read(request.tool, combined ? {
                    ...request.arguments, ...selection, member_availability: 'report',
                } : request.arguments);
            } else {
                if (selection.index_ids.length !== 1) throw Error('Choose one index in Workspace switching for changed-file review.');
                await scope.loadChoices();
                requireCurrent();
                const choices = scope.searchScopeChoices();
                const index = choices?.indexes.find(row => row.id === selection.index_ids[0]);
                const root = record(index?.backing).root;
                if (!index || index.tombstone === true || choices?.namespace !== active.namespace
                    || choices?.revision !== active.expected_catalog_revision || typeof root !== 'string' || !isAbsolute(root)) {
                    throw Error('The current index has no confirmed Git root. Refresh Workspace switching.');
                }
                const canonical = await realpath(root);
                const folders = (vscode.workspace.workspaceFolders ?? []).filter(folder => folder.uri.scheme === 'file');
                const inWorkspace = await Promise.all(folders.map(async folder => {
                    const workspace = await realpath(folder.uri.fsPath).catch(() => undefined);
                    if (!workspace) return false;
                    const offset = relative(workspace, canonical);
                    return offset !== '..' && !offset.startsWith('..' + sep) && !isAbsolute(offset);
                }));
                requireCurrent();
                if (!inWorkspace.some(Boolean)) throw Error('The indexed Git root is outside the current workspace.');

                // Status requires whole-index metadata authority, so a partial membership cannot
                // authorize enumerating Git changes for an entire registered root.
                const status = record(await nativeSession().request('tools/call', {
                    name: 'index_status', arguments: { response_mode: 'full' },
                }, 30_000));
                requireCurrent();
                const observed = record(record(status.structuredContent).scope_observation);
                const admitted = record(observed.selection);
                const members = Array.isArray(observed.members) ? observed.members : [];
                const row = record(members[0]);
                if (status.isError !== false || admitted.owner !== 'window' || admitted.scope_identity !== readScope
                    || admitted.catalog_revision !== active.expected_catalog_revision || row.index_id !== index.id
                    || members.length !== 1 || !Array.isArray(row.source_root_ids)) {
                    throw Error('The current scope does not grant the Git root.');
                }
                const response = await airkctl.session.control({ catalog_page: { request: {
                    kind: 'sources', index_id: index.id, project_id: null, after: null,
                    expected_catalog_revision: active.expected_catalog_revision, limit: 32, max_bytes: 65536,
                } } });
                requireCurrent();
                const page = record(record(response).page);
                const roots: unknown[] = row.source_root_ids;
                if (record(response).status !== 'catalog_page' || page.namespace !== active.namespace
                    || page.revision !== active.expected_catalog_revision
                    || !catalogItems(record(response)).some(({ kind, value }) => kind === 'source' && value.enabled === true
                        && value.index_id === index.id && roots.includes(value.id)
                        && typeof value.canonical_path === 'string' && caseFold(displayPath(value.canonical_path)) === caseFold(displayPath(canonical)))) {
                    throw Error('The current scope does not grant the Git root.');
                }
                const changeInput = await editorChanges(canonical);
                const arguments_ = { input: changeInput, view: action.id };
                operation = 'review_changes';
                await read('review_changes', arguments_);
                for (;;) {
                    const report = body(pages[pages.length - 1]);
                    const next = report.next_offset;
                    if (typeof next !== 'number' || !current()) break;
                    const answer = await vscode.window.showQuickPick(['Load next changed-file page', 'Show retained pages'], {
                        title: String(next) + ' of ' + String(report.total) + ' changed files loaded',
                    });
                    if (answer !== 'Load next changed-file page') break;
                    await read('review_changes', { ...arguments_, offset: next });
                }
            }
            if (!current() || !pages.length) return;
            const document = await vscode.workspace.openTextDocument({ language: 'json', content: JSON.stringify(pages, null, 2) });
            if (!current()) return;
            await vscode.window.showTextDocument(document, { preview: true });
            const page = pages[pages.length - 1];
            const result = record(page.response);
            const choices = ['Leave result open'];
            if (readScope && operation && result.isError === false && result.structuredContent !== undefined) {
                choices.push('Add current result to outgoing context');
            }
            if (operation === 'review_changes') choices.push('Copy or save review export');
            if (choices.length === 1) return;
            const choice = await vscode.window.showQuickPick(choices, { title: 'AIRK Evidence desk' });
            if (!current()) return;
            if (choice === 'Add current result to outgoing context' && readScope && operation) {
                await attach({ operation, read_scope_id: readScope },
                    JSON.stringify({ arguments: record(page.request).arguments, result: result.structuredContent }, null, 2), action.label);
            }
            if (choice === 'Copy or save review export') await chooseWorkbenchExport(airkctl, 'evidence', pages, current);
        } catch (error) {
            void vscode.window.showErrorMessage(error instanceof Error ? error.message : String(error));
        } finally {
            transport?.close();
        }
    });
}
