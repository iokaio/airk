// SPDX-License-Identifier: Apache-2.0
import * as vscode from 'vscode';
import { isAbsolute, relative, sep } from 'node:path';
import { realpath } from 'node:fs/promises';
import { catalogItems } from '../../indexingCatalog';
import type { Airkctl } from '../../airkctl';
import type { AirkctlExplorerHost } from '../../airkctl/features/explorerHost';
import { AirkctlToolSession, ToolCallError } from '../../airkctl/tools';
import { agentFactRequest, agentFactView, nativeRefusal, type AgentFactRequest } from '../../agentFacts';
import { errorOf } from '../../airkctl/index';
import { presentError } from '../../errorCatalog';
import { HostResultPanel } from './resultPanel';
import type { ResultPage, ResultState, ResultSummary, ResultTable } from './resultData';
import { changedPaths } from '../../reviewGitChanges';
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
    { id: 'trail', label: 'Read activity from a recorded session' },
] as const;

function record(value: unknown): Record<string, unknown> {
    return value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {};
}

function input(title: string, prompt?: string) {
    return vscode.window.showInputBox({ title, prompt });
}

async function factRequest(action: 'map' | 'covering' | 'related') {
    if (action === 'map') {
        const focus = await vscode.window.showQuickPick([
            { label: 'All observed relationships', description: 'Components, files and tests', value: 'full' },
            { label: 'Component relationships', description: 'How source files are organized', value: 'components' },
            { label: 'Test relationships', description: 'How tests relate to source files', value: 'testing' },
        ] as const, { title: 'Choose what to show on the session map' });
        return focus ? agentFactRequest({ read: 'map', focus: focus.value }) : undefined;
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
    const purpose = await vscode.window.showQuickPick([
        { label: 'Investigate a change', value: 'change' },
        { label: 'Trace related code', value: 'trace' },
    ] as const, { title: 'What do you want to find out?' });
    if (!purpose) return;
    const detail = await vscode.window.showQuickPick(['Standard location detail', 'Full location detail'], {
        title: 'Choose the related-code detail',
    });
    return detail ? agentFactRequest({
        read: 'related', purpose: purpose.value, detail: detail === 'Full location detail',
        ...(kind === 'Described change' ? { change: subject } : { symbol: subject }),
    }) : undefined;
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

function records(value: unknown): Record<string, unknown>[] {
    return Array.isArray(value) ? value.map(record) : [];
}

function text(value: unknown): string {
    return typeof value === 'string' ? value : '';
}

function date(value: unknown): string {
    return typeof value === 'number' && Number.isFinite(value) && value >= 0 && value <= 8.64e15
        ? new Date(value).toISOString().slice(0, 16).replace('T', ' ') + ' UTC' : 'Date unavailable';
}

const clientNames: Readonly<Record<string, string>> = {
    claude_code: 'Claude Code', codex: 'Codex', copilot: 'Copilot', grok: 'Grok', antigravity: 'Antigravity',
};
const activityNames: Readonly<Record<string, string>> = {
    command_launch: 'Command started', command_exit: 'Command finished', agent_statement: 'Agent reply',
    output_assertion: 'Output checked', file_action: 'File activity', test_receipt: 'Test result',
    case_witness: 'Witnessed test case', mcp_read: 'Source read', agent_decision: 'Agent decision',
    gap: 'Coverage gap', workspace_change: 'Workspace change', workspace_change_coverage: 'Workspace change coverage',
};
const gapDetails: Readonly<Record<string, string>> = {
    unsupported: 'The client could not record this activity.', completion_unknown: 'Completion could not be confirmed.',
    stream_interrupted: 'The activity stream ended early.', capture_truncated: 'Recording reached its size limit.',
    out_of_root: 'This activity concerns a file outside the recorded folders.',
    revision_unavailable: 'The indexed version could not be verified.',
    undisclosed_text: 'The current recording detail does not include the text.',
    source_scope_omitted: 'Some activity concerns files outside the selected folders.',
    scan_limited: 'The scan ended before all activity was examined.',
};
const unavailableActivity: Readonly<Record<string, string>> = {
    out_of_scope: 'Outside the selected folders', invalid_snapshot: 'The recorded source could not be verified',
    missing: 'The recording could not be found', expired: 'The recording has expired',
};

function location(value: unknown): string {
    const source = record(value);
    const path = text(source.source_relative_path), lines = record(source.lines);
    return path && typeof lines.first === 'number'
        ? path + ':' + lines.first + (typeof lines.last === 'number' && lines.last !== lines.first ? '–' + lines.last : '')
        : path;
}

function activityDetail(event: Record<string, unknown>): string {
    const kind = text(event.kind);
    switch (kind) {
        case 'command_launch': return text(event.command_text) || 'Command text is unavailable.';
        case 'command_exit': {
            const termination = record(event.termination);
            if (termination.kind === 'exit') return termination.code === 0 ? 'Command completed successfully.' : 'Command ended unsuccessfully.';
            if (termination.kind === 'timeout') return 'Command timed out.';
            if (termination.kind === 'cancellation') return 'Command was cancelled.';
            if (termination.kind === 'signal') return 'Command was interrupted.';
            return 'Command outcome could not be confirmed.';
        }
        case 'agent_statement': return text(event.statement_text) || 'Reply text is unavailable.';
        case 'mcp_read': {
            const sources = records(event.citations).map(location).filter(Boolean);
            if (record(event.outcome).kind === 'refused') return 'The service refused the read.';
            return sources.length ? sources.join(', ') : 'No source location was recorded.';
        }
        case 'output_assertion':
            return [location(event.output), event.outcome === 'passed' ? 'Passed' : 'Failed'].filter(Boolean).join(' · ');
        case 'file_action': {
            const action = text(event.action);
            const actionNames: Readonly<Record<string, string>> = { read: 'Read', edit: 'Edited', search: 'Searched' };
            return [location(event.source), actionNames[action] ?? 'Activity observed'].filter(Boolean).join(' · ');
        }
        case 'test_receipt': {
            const completions: Readonly<Record<string, string>> = {
                finished_tests: 'Tests finished', build_failed: 'Build failed', build_only: 'Build only',
                discovery_only: 'Test discovery only', interrupted: 'Test run interrupted',
            };
            const counts = record(event.counts);
            const tally = Object.keys(counts).length
                ? [counts.passed, counts.failed, counts.ignored].map((count, i) =>
                    typeof count === 'number' ? count + [' passed', ' failed', ' ignored'][i] : '').filter(Boolean).join(', ') : '';
            const failing = Array.isArray(event.failing_names) ? event.failing_names.map(text).filter(Boolean) : [];
            return [completions[text(event.completion)] ?? 'Test completion unknown', tally, ...failing].filter(Boolean).join(' · ');
        }
        case 'case_witness': return [location(event.fixture), event.exit_code === 0 ? 'Command succeeded' : 'Command failed',
            ...records(event.assertions).map((assertion, i) => 'Check ' + (i + 1) + (assertion.outcome === 'passed' ? ' passed' : ' failed')),
        ].filter(Boolean).join(' · ');
        case 'workspace_change': return [text(event.path), changeNames[text(event.change)] ?? 'Changed',
            event.sensitive === true ? 'Contents withheld' : ''].filter(Boolean).join(' · ');
        case 'workspace_change_coverage': return [text(event.write_folder) || 'Write folder',
            event.complete === true ? 'Scan completed' : 'Scan was incomplete'].join(' · ');
        case 'agent_decision': {
            const decision = record(event.decision);
            if (decision.stage === 'prompt') return text(decision.text) || 'Permission was requested.';
            if (decision.stage === 'feedback') return text(decision.message) || 'The agent reported a problem.';
            if (decision.answer === 'allow') return 'Permission allowed.';
            if (decision.answer === 'deny') return 'Permission denied.';
            return decision.outcome === 'expired' ? 'Permission request expired.' : 'No decision was recorded.';
        }
        case 'gap': return 'Some activity could not be recorded.';
        default: return 'Individual details were not recorded.';
    }
}

const changeNames: Readonly<Record<string, string>> = {
    added: 'Added', modified: 'Modified', deleted: 'Deleted', renamed: 'Renamed', untracked: 'Untracked', conflicted: 'Conflicted',
};

type ReadPage = (tool: string, args: Record<string, unknown>, retain?: boolean) => Promise<WorkbenchExportPage>;

function sessions(page: WorkbenchExportPage, index: string): { ids: string[]; next?: string; limited: boolean } {
    const value = body(page);
    if (value.schema !== 'airk.workbench.trail-sessions/1' || value.index_id !== index || !Array.isArray(value.sessions)
        || !value.sessions.every(id => typeof id === 'string' && /^[0-9a-f]{32}$/.test(id))) {
        throw Error('The recorded session list is unavailable in this index.');
    }
    return {
        ids: value.sessions as string[],
        next: typeof value.next_after === 'string' && /^[0-9a-f]{32}$/.test(value.next_after) ? value.next_after : undefined,
        limited: value.scan_limited === true,
    };
}

type SessionChoice = vscode.QuickPickItem & { session?: string; more?: string };

async function chooseSession(read: ReadPage, index: string, current: () => boolean): Promise<string | undefined> {
    let after: string | undefined;
    let listed = 0;
    let partial = false;
    do {
        const page = sessions(await read('workbench_trail_sessions', after ? { after } : {}, false), index);
        if (!current()) return;
        if (!page.ids.length && !page.next) {
            void vscode.window.showInformationMessage(page.limited
                ? 'No visible sessions were found within this scan.' : 'No recorded sessions are available in this index.');
            return;
        }
        const picker = vscode.window.createQuickPick<SessionChoice>();
        partial ||= page.limited;
        picker.title = partial ? 'Choose a recorded session · Partial scan' : 'Choose a recorded session';
        if (partial) picker.placeholder = 'Some recorded sessions may not be listed.';
        picker.matchOnDescription = true;
        const choices: SessionChoice[] = page.ids.map((session, offset) => ({
            label: 'Recorded session ' + (listed + offset + 1), description: 'First recorded activity not checked', session,
        }));
        if (page.next) choices.push({ label: 'Load more sessions', more: page.next });
        picker.items = choices;
        let visible = true;
        const lookup = async (choice: SessionChoice) => {
            if (!choice.session || choice.description !== 'First recorded activity not checked') return;
            choice.description = 'Checking first recorded activity…';
            let description = 'Date unavailable';
            try {
                const response = await read('trail_query', { session: choice.session, capture: 'outline', limit: 1 }, false);
                const result = record(body(response).result);
                const first = record(records(result.events)[0]?.row);
                if (result.session_id === choice.session && result.index_id === index && first.session_id === choice.session) {
                    const client = clientNames[text(record(first.witness).client)];
                    if (client) choice.label = client + ' · ' + choice.label;
                    const observed = date(first.observed_at_ms);
                    description = observed === 'Date unavailable' ? observed : 'First recorded activity · ' + observed;
                }
            } catch {
                // Missing metadata leaves the native session selectable.
            }
            choice.description = description;
            if (visible && current()) {
                const selected = picker.activeItems;
                picker.items = [...choices];
                picker.activeItems = selected;
            }
        };
        const selected = await new Promise<SessionChoice | undefined>(resolve => {
            const selected = picker.onDidAccept(() => { resolve(picker.selectedItems[0]); picker.hide(); });
            const active = picker.onDidChangeActive(items => { if (items[0]) void lookup(items[0]); });
            const closed = picker.onDidHide(() => {
                visible = false;
                selected.dispose();
                active.dispose();
                closed.dispose();
                resolve(undefined);
                picker.dispose();
            });
            picker.show();
            for (const choice of choices.slice(0, 4)) void lookup(choice);
        });
        if (!selected || !current()) return;
        if (selected.session) return selected.session;
        listed += page.ids.length;
        after = selected.more;
    } while (after);
}

function factTables(request: AgentFactRequest, payload: Record<string, unknown>): ResultSummary {
    const view = agentFactView(request, payload);
    if (view.error) return { status: 'The evidence could not be displayed. Review the selected source and try again.' };
    const tables: ResultTable[] = view.sections.map(section => ({
        label: section.title, columns: ['Name', 'Location', 'Evidence'],
        rows: section.rows.length ? section.rows.map(row => [
            row.title, row.location ?? '', [...row.tags, ...row.lines].join(' · '),
        ]) : [[section.empty ?? 'Nothing was returned.', '', '']],
    }));
    if (view.text) tables.unshift({ label: 'Relationships', columns: ['Indexed observations'], rows: view.text.split('\n').map(line => [line]) });
    return {
        status: [view.headline, view.note, ...view.cuts].filter(Boolean).join(' '),
        facts: view.facts.filter(fact => !['Revision', 'Publication', 'Settings', 'Test-run catalog entry', 'Size'].includes(fact.label)),
        tables,
    };
}

function impactSummary(action: typeof actions[number], pages: WorkbenchExportPage[], fact?: AgentFactRequest): ResultSummary {
    const latest = body(pages[pages.length - 1]);
    if (fact) return factTables(fact, latest);
    if (action.id === 'trail' || action.id === 'sessions') {
        const trail = record(latest.result);
        const events = records(trail.events).map(item => record(item.row));
        const omitted = records(trail.unavailable), gaps = records(trail.gaps);
        const tables: ResultTable[] = [{ label: 'Run activity', columns: ['Observed', 'Client', 'Activity', 'Details'], rows: events.map(row => {
            const event = record(row.event);
            return [date(row.observed_at_ms), clientNames[text(record(row.witness).client)] ?? 'Client unavailable',
                activityNames[text(event.kind)] ?? 'Recorded activity', activityDetail(event)];
        }) }];
        if (omitted.length) tables.push({ label: 'Events not included', columns: ['Event', 'Reason'], rows: omitted.map((row, i) => [
            'Event ' + (typeof row.sequence === 'number' ? row.sequence : i + 1),
            unavailableActivity[text(row.reason)] ?? 'Reason unavailable',
        ]) });
        if (gaps.length) tables.push({ label: 'Coverage notices', columns: ['Observation', 'Affected items'], rows: gaps.map(gap => [
            gapDetails[text(gap.kind)] ?? 'Some activity could not be checked.',
            typeof gap.count === 'number' ? gap.count + ' · individual details were not recorded' : 'Count unavailable',
        ]) });
        return {
            status: [events.length ? events.length + (events.length === 1 ? ' recorded event.' : ' recorded events.') : 'No visible events for this session.',
                omitted.length ? omitted.length + (omitted.length === 1 ? ' event withheld.' : ' events withheld.') : '',
                gaps.length ? gaps.length + (gaps.length === 1 ? ' coverage notice.' : ' coverage notices.') : '',
                trail.next_cursor ? 'More events are available.' : ''].filter(Boolean).join(' '),
            tables,
        };
    }
    const files = pages.flatMap(page => records(body(page).files));
    const facts: ResultSummary['facts'] = [
        { label: 'Changed files shown', value: files.length },
        ...(typeof latest.total === 'number' ? [{ label: 'Changed files supplied', value: latest.total }] : []),
        ...(typeof latest.tests_executed === 'number' ? [{ label: 'Tests run', value: latest.tests_executed }] : []),
    ];
    const tables: ResultTable[] = [{ label: 'Changed files', columns: ['Path', 'Change', 'Test candidate'],
        rows: files.map(file => [text(file.path), changeNames[text(record(file.change).change)] ?? 'Changed',
            file.test_candidate === true ? 'Candidate' : '']) }];
    const failures: (string | number)[][] = [];
    for (const file of files) {
        for (const observation of records(file.reads)) {
            const request = record(observation.request), response = record(observation.response);
            const tool = request.tool;
            if (tool !== 'related_code' && tool !== 'covering_tests') continue;
            const payload = record(response.structuredContent);
            const refusal = nativeRefusal(payload);
            if (response.isError === true || response.status === 'failure' || refusal) {
                const diagnostic = record(payload.error ?? response.error);
                const read = tool === 'related_code' ? 'Related code' : 'Covering tests';
                const guidance = presentError({ code: refusal?.code ?? text(diagnostic.code), class: text(diagnostic.class),
                    retryable: diagnostic.retryable === true,
                    retry_after_ms: typeof diagnostic.retry_after_ms === 'number' ? diagnostic.retry_after_ms : undefined },
                { action: 'reading ' + read.toLowerCase() + ' evidence', dispatch: 'read' });
                const wait = guidance.retryAfterSeconds === undefined ? '' : ' Try again after ' + guidance.retryAfterSeconds + ' seconds.';
                failures.push([text(file.path), read, guidance.message, guidance.nextStep + wait]);
                continue;
            }
            const candidate = agentFactRequest({ read: tool === 'related_code' ? 'related' : 'tests', path: text(file.path) });
            const summary = factTables(candidate, payload);
            tables.push(...(summary.tables ?? []).map(table => ({ ...table, label: text(file.path) + ' · ' + table.label })));
        }
    }
    if (failures.length) tables.push({ label: 'Evidence reads to retry', columns: ['Path', 'Read', 'Problem', 'Next step'], rows: failures });
    else if (pages.some(page => body(page).read_errors === true)) {
        const guidance = presentError({}, { action: 'reading changed-file evidence', dispatch: 'read' });
        tables.push({ label: 'Evidence reads to retry', columns: ['Problem', 'Next step'], rows: [[guidance.message, guidance.nextStep]] });
    }
    return {
        status: [files.length ? 'Changed files and available evidence are listed below.' : 'No changed files were observed.',
            latest.next_offset !== null && latest.next_offset !== undefined ? 'More changed files are available.' : ''].filter(Boolean).join(' '),
        facts, tables,
    };
}

export function registerImpactManagement(host: AirkctlExplorerHost, airkctl: Airkctl, attach: ScreenEvidenceSink): vscode.Disposable {
    return vscode.commands.registerCommand(IMPACT_COMMAND, async (origin?: unknown) => {
        let transport: AirkctlToolSession | undefined;
        let panel: HostResultPanel | undefined;
        let title = 'Read impact and activity';
        const pending = 'Reading indexed evidence…';
        try {
            if (!vscode.workspace.isTrusted || airkctl.state.kind !== 'ready') {
                throw Error('Impact reads require a trusted workspace and the verified AIRK Service.');
            }
            const action = await vscode.window.showQuickPick([...actions], { title: 'AIRK Evidence desk and Run activity' });
            if (!action) return;
            title = action.label;
            const location: ResultPage = origin === 'workbench'
                ? { surface: 'workbench', page: action.id === 'sessions' || action.id === 'trail' ? 'Run activity' : 'Evidence desk' }
                : { surface: 'management', page: 'impact' };
            const scope = host.windowScope;
            const confirmed = record(scope.retryScope());
            const active = record(confirmed.window_scope_selection);
            const readScope = confirmed.scope_identity;
            const indexes = active.index_ids, projects = active.project_ids;
            if (!scope.active || typeof readScope !== 'string' || !/^[0-9a-f]{64}$/.test(readScope)
                || typeof active.namespace !== 'string' || !Number.isSafeInteger(active.expected_catalog_revision)
                || !Array.isArray(indexes) || !indexes.length || !indexes.every(id => typeof id === 'string')
                || !Array.isArray(projects) || !projects.every(id => typeof id === 'string')) {
                throw Error('In AIRK Management, open Projects and choose what this window can search.');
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
            let fact: AgentFactRequest | undefined;
            const read: ReadPage = async (name, args, retain = true) => {
                requireCurrent();
                if (retain) panel ??= new HostResultPanel(title, pending, current, location);
                const requestsFull = name !== 'trail_query' && name !== 'workbench_trail_sessions';
                const request = { name, arguments: { ...args, ...(requestsFull ? { response_mode: 'full' } : {}) } };
                let response: unknown;
                try {
                    response = await nativeSession().request('tools/call', request, 90_000);
                } catch (error) {
                    if (!(error instanceof ToolCallError) || !error.result) throw error;
                    response = { status: 'failure', error: error.result.error, stdout: error.result.stdout, stderr: error.result.stderr };
                }
                if (!current()) throw Error('The window scope changed before the native read returned.');
                const page = { request, response };
                if (retain) pages.push(page);
                return page;
            };
            if (action.id === 'sessions' || action.id === 'trail') {
                if (selection.index_ids.length !== 1) throw Error('In AIRK Management, open Projects and choose one index to browse its recorded sessions.');
                const session = await chooseSession(read, selection.index_ids[0], current);
                if (session === undefined) return;
                await read('trail_query', { session });
            } else if (action.id === 'related' || action.id === 'covering' || action.id === 'map') {
                const request = await factRequest(action.id);
                if (!request) return;
                fact = request;
                const combined = action.id === 'related' && selection.index_ids.length > 1;
                if (!combined && selection.index_ids.length !== 1) {
                    throw Error('In AIRK Management, open Projects and choose one index for this read.');
                }
                if (combined && !selection.project_ids.length) throw Error('Choose a Project for the combined Related read.');
                operation = action.id === 'map' ? 'session_map' : action.id === 'covering' ? 'covering_tests' : 'related_code';
                await read(request.tool, combined ? {
                    ...request.arguments, ...selection, member_availability: 'report',
                } : request.arguments);
            } else {
                if (selection.index_ids.length !== 1) throw Error('In AIRK Management, open Projects and choose one index for changed-file review.');
                await scope.loadChoices();
                requireCurrent();
                const choices = scope.searchScopeChoices();
                const index = choices?.indexes.find(row => row.id === selection.index_ids[0]);
                const root = record(index?.backing).root;
                if (!index || index.tombstone === true || choices?.namespace !== active.namespace
                    || choices?.revision !== active.expected_catalog_revision || typeof root !== 'string' || !isAbsolute(root)) {
                    throw Error('AIRK could not verify a Git folder for this index. In Projects, choose an index for a Git checkout.');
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
                    expected_catalog_revision: active.expected_catalog_revision, limit: 32, max_bytes: 48 * 1024,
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
            if (!current() || !pages.length || !panel) return;
            const page = pages[pages.length - 1];
            const result = record(page.response);
            const technical = { value: pages, filename: 'airk-evidence.json' };
            const failed = pages.find(item => {
                const response = record(item.response);
                return response.status === 'failure' || response.isError === true || nativeRefusal(body(item));
            });
            const native = failed && (nativeRefusal(body(failed)) ?? record(record(failed.response).error));
            const state: ResultState = native ? {
                phase: 'error', title, pending, dispatch: 'read', diagnostic: native, technical,
            } : { phase: 'success', title, pending, summary: impactSummary(action, pages, fact), technical };
            panel.show(state);
            if (failed) return;
            const choices = ['Leave result open'];
            if (readScope && operation && result.isError === false && result.structuredContent !== undefined) {
                choices.push('Add current result to outgoing context');
            }
            choices.push('Copy or save retained results');
            const choice = await vscode.window.showQuickPick(choices, { title: 'AIRK Evidence desk' });
            if (!current()) return;
            if (choice === 'Add current result to outgoing context' && readScope && operation) {
                await attach({ operation, read_scope_id: readScope },
                    JSON.stringify({ arguments: record(page.request).arguments, result: result.structuredContent }, null, 2), action.label);
            }
            if (choice === 'Copy or save retained results') await chooseWorkbenchExport(airkctl, 'evidence', pages, current);
        } catch (error) {
            if (panel) {
                const detail = errorOf(error);
                panel.show({ phase: 'error', title, pending, dispatch: 'read',
                    diagnostic: { code: detail.code, retryable: detail.retryable } });
            } else {
                void Promise.resolve(vscode.window.showErrorMessage('AIRK could not read the selected evidence. Review the scope and try again.',
                    'Choose folders')).then(choice => {
                    if (choice === 'Choose folders') return vscode.commands.executeCommand('airk.management2.workspace');
                });
            }
        } finally {
            transport?.close();
        }
    });
}
