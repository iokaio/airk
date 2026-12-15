// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import Module from 'node:module';
import path from 'node:path';

const first = 'idx_' + '11'.repeat(16), second = 'idx_' + '22'.repeat(16);
const project = 'prj_' + '33'.repeat(16), source = 'src_' + '44'.repeat(16);
const namespace = '55'.repeat(16), identity = '66'.repeat(32), revision = 7;
const root = path.resolve(__dirname, '..');
const selection = (ids = [first]) => ({
    scope_identity: identity,
    window_scope_selection: { index_ids: ids, project_ids: [project], namespace, expected_catalog_revision: revision },
});

const mapBody = { schema: 'airk.agent.map/1', focus: 'components', files: 2,
    text: 'Fictional folder connects the API to the queue.' };

function deferred() {
    let resolve!: () => void;
    const promise = new Promise<void>(next => { resolve = next; });
    return { promise, resolve };
}

function fixture(action: string) {
    let command!: () => Promise<void>;
    const state = { selection: selection() as ReturnType<typeof selection> | undefined, workspace: root, git: 0,
        beforeChoices: async () => {}, beforeRead: async () => {}, beforeAttach: async () => {}, rootMatch: true, canonicalPath: root,
        toolResult: (_tool: string, _args: Record<string, unknown>): object | undefined => undefined };
    const executed: unknown[][] = [], errors: string[] = [], reads: { name: string; arguments: unknown }[] = [], opened: import('../management/impact/resultData').ResultState[] = [], attached: unknown[] = [];
    const prompts: { options: (string | { label: string })[]; selected: string | undefined }[] = [];
    const exports: unknown[] = [], clipboard: string[] = [];
    const choices = [action, 'Component relationships', 'Add current result to outgoing context'];
    const answers = ['wb_probe', ''];
    const sessionSelections: (string | undefined)[] = [];
    const sessionPrompts: { title: string; placeholder: string; labels: string[] }[] = [];
    type SessionItem = { label: string; description?: string };
    const stub = {
        env: { clipboard: { writeText: async (value: string) => { clipboard.push(value); } } },
        workspace: { isTrusted: true, get workspaceFolders() { return [{ uri: { fsPath: state.workspace, scheme: 'file' } }]; },
            textDocuments: [{ uri: { fsPath: path.join(root, 'probe.rs'), scheme: 'file' }, isDirty: true }],
            openTextDocument: async (value: unknown) => value },
        window: {
            createQuickPick: () => {
                let onAccept = () => {}, onHide = () => {};
                const disposable = { dispose() {} };
                return {
                    title: '', placeholder: '', items: [] as SessionItem[], activeItems: [] as SessionItem[], selectedItems: [] as SessionItem[],
                    onDidAccept: (listener: () => void) => { onAccept = listener; return disposable; },
                    onDidHide: (listener: () => void) => { onHide = listener; return disposable; },
                    onDidChangeActive: () => disposable,
                    hide: () => onHide(), dispose() {},
                    show() {
                        setImmediate(() => {
                            sessionPrompts.push({ title: this.title, placeholder: this.placeholder,
                                labels: this.items.map(item => [item.label, item.description].filter(Boolean).join(' · ')) });
                            const choice = sessionSelections.shift();
                            this.selectedItems = this.items.filter(item => choice !== undefined && item.label.includes(choice));
                            if (this.selectedItems.length) onAccept();
                            else onHide();
                        });
                    },
                };
            },
            showQuickPick: async (options: (string | { label: string })[]) => {
                const label = choices.shift();
                prompts.push({ options, selected: label });
                if (label === 'Add current result to outgoing context') await state.beforeAttach();
                return options.find(option => (typeof option === 'string' ? option : option.label) === label);
            },
            showInputBox: async () => answers.shift(),
            showTextDocument: async () => { assert.fail('Impact must not open a JSON text document.'); },
            showErrorMessage: async (value: string) => { errors.push(value); },
            showWarningMessage: async (value: string, ...actions: string[]) => { errors.push(value); return actions[0]; },
        },
        commands: { registerCommand: (_name: string, run: () => Promise<void>) => { command = run; return { dispose() {} }; },
            executeCommand: async (...args: unknown[]) => { executed.push(args); } },
        extensions: { getExtension: () => {
            state.git++;
            const change = { status: 0, uri: { fsPath: path.join(root, 'probe.rs') } };
            return { isActive: true, exports: { getAPI: () => ({ repositories: [{ rootUri: { fsPath: root },
                state: { mergeChanges: [], indexChanges: [change], workingTreeChanges: [change] } }] }) } };
        } },
    };
    const loader = Module as unknown as { _load: (name: string, ...args: unknown[]) => unknown };
    const original = loader._load;
    loader._load = (name, ...args) => name === 'vscode' ? stub : name === './resultPanel' ? {
        HostResultPanel: class { show(value: import('../management/impact/resultData').ResultState) { opened.push(value); } },
    } : original.call(loader, name, ...args);
    let register: typeof import('../management/impact/impact').registerImpactManagement;
    try {
        for (const file of ['../management/impact/impact', '../management/impact/workingTree', '../reviewGitChanges', '../workbench/export']) {
            delete require.cache[require.resolve(file)];
        }
        ({ registerImpactManagement: register } = require('../management/impact/impact'));
    } finally { loader._load = original; }

    const scope = { active: true, retryScope: () => state.selection,
        agentDefaultScope: () => { throw Error('The agent default was used.'); },
        loadChoices: () => state.beforeChoices(),
        searchScopeChoices: () => ({ namespace, revision, indexes: [{ id: first, name: 'Harbor', backing: { root }, tombstone: false }] }),
        refused: () => {} };
    const airkctl = { state: { kind: 'ready' }, oneShot: async (argv: string[], options: { input: string }) => {
        exports.push({ argv, request: JSON.parse(options.input) });
        return { class: 'success', stdout: 'projected native result' };
    }, session: {
        closed: false,
        invoke: async (argv: string[]) => {
            reads.push({ name: argv[2], arguments: JSON.parse(argv[4]) });
            await state.beforeRead();
            const body = state.toolResult(argv[2], JSON.parse(argv[4])) ?? (argv[2] === 'index_status' ? { scope_observation: {
                selection: { owner: 'window', scope_identity: identity, catalog_revision: revision },
                members: [{ index_id: first, source_root_ids: [source] }],
            } } : argv[2] === 'airk_session_map' ? mapBody : { status: 'complete', files: [] });
            return { class: 'success', stdout: JSON.stringify({ isError: false, structuredContent: body }) };
        },
        control: async (input: { catalog_page: { request: { max_bytes: number } } }) => {
            assert.equal(input.catalog_page.request.max_bytes, 48 * 1024, 'Catalog source reads must fit the native page budget.');
            return { status: 'catalog_page', page: { namespace, revision, items: [{ kind: 'source',
                value: { id: state.rootMatch ? source : 'src_' + '88'.repeat(16), index_id: first, canonical_path: state.canonicalPath,
                    owner: true, enabled: true, aliases: [] } }] } };
        },
    } };
    register({ windowScope: scope } as never, airkctl as never, async (...item) => { attached.push(item); });
    return { command, executed, state, choices, reads, errors, opened, attached, exports, clipboard, prompts, sessionSelections, sessionPrompts };
}

test('Impact uses the current WindowScope and attaches the exact native read', async t => {
    const f = fixture('Read session map');
    await f.command();
    assert.deepEqual(f.reads, [{ name: 'airk_session_map', arguments: { focus: 'components', response_mode: 'full' } }]);
    assert.equal(f.opened.length, 1);
    const opened = f.opened[0];
    assert.equal(opened.phase, 'success');
    assert.match(JSON.stringify(opened.summary), /Fictional folder connects the API to the queue/);
    assert.deepEqual(f.prompts[1].options.map(item => typeof item === 'string' ? item : item.label),
        ['All observed relationships', 'Component relationships', 'Test relationships']);
    assert.equal(f.errors.length, 0);
    const [origin, text] = f.attached[0] as [object, string];
    assert.deepEqual(origin, { operation: 'session_map', read_scope_id: identity });
    assert.deepEqual(JSON.parse(text), { arguments: { focus: 'components', response_mode: 'full' }, result: mapBody });
    t.diagnostic(JSON.stringify(f.prompts));
});

test('Impact cancels the next picker without reading or attaching results', async t => {
    const f = fixture('Read session map');
    f.choices.splice(1);
    await f.command();
    assert.equal(f.prompts.length, 2);
    assert.equal(f.prompts[1].selected, undefined);
    assert.deepEqual([f.reads, f.opened, f.attached, f.errors], [[], [], [], []]);
    t.diagnostic(JSON.stringify({ prompts: f.prompts, cancelled: true, nativeReads: f.reads.length }));
});

test('Impact Related uses only the exact active Project and index subset', async () => {
    const f = fixture('Read related code');
    f.state.selection = selection([first, second]);
    f.choices.splice(1, 1, 'Indexed path or symbol', 'Trace related code', 'Full location detail');
    await f.command();
    assert.equal(f.errors.length, 0);
    assert.deepEqual(f.reads, [{ name: 'airk_related_code', arguments: { target: 'wb_probe', purpose: 'trace', detail: true,
        index_ids: [first, second], project_ids: [project], member_availability: 'report', response_mode: 'full' } }]);
});

test('Impact refuses an absent authority and a scope change during catalog loading', async t => {
    const absent = fixture('Changed files');
    absent.state.selection = undefined;
    await absent.command();
    assert.match(absent.errors[0], /review the scope/i);
    const changed = fixture('Changed files');
    changed.state.beforeChoices = async () => { changed.state.selection = selection([second]); };
    await changed.command();
    assert.match(changed.errors[0], /review the scope/i);
    assert.equal(absent.reads.length + changed.reads.length + absent.state.git + changed.state.git, 0);
    t.diagnostic(JSON.stringify({ absentScope: absent.errors, changedScope: changed.errors }));
});

test('Impact checks workspace containment and the granted source before opening Git, and offers to paste the changes', async () => {
    const outside = fixture('Changed files');
    outside.state.workspace = path.join(root, 'test');
    await outside.command();
    assert.deepEqual(outside.errors, ['AIRK could not read Git in Harbor. Paste a diff or the changed paths.']);
    assert.deepEqual(outside.reads, []);
    const foreign = fixture('Changed files');
    foreign.state.rootMatch = false;
    await foreign.command();
    assert.deepEqual(foreign.errors, outside.errors);
    assert.equal(outside.state.git + foreign.state.git, 0);
    await new Promise(resolve => setImmediate(resolve));
    assert.deepEqual([outside.executed, foreign.executed], [[['airk.workbench2.open', 'Impact']], [['airk.workbench2.open', 'Impact']]], 'the page takes the pasted changes');
    const accepted = fixture('Changed files');
    await accepted.command();
    assert.equal(accepted.state.git, 1);
    assert.deepEqual(accepted.reads.at(-1), { name: 'review_changes', arguments: {
        view: 'changes', input: { format: 'editor_git', files: [{ path: 'probe.rs', change: 'modified', staged: true, unstaged: true, dirty: true }] },
        response_mode: 'full',
    } });
});

test('Impact accepts a granted root returned as a Windows verbatim path', { skip: process.platform !== 'win32' }, async () => {
    const f = fixture('Changed files');
    f.state.canonicalPath = path.toNamespacedPath(root);
    assert.notEqual(f.state.canonicalPath, root, 'the fixture must exercise the verbatim prefix');
    await f.command();
    assert.deepEqual(f.errors, []);
    assert.equal(f.state.git, 1);
    assert.equal(f.reads.at(-1)?.name, 'review_changes');
});

test('Impact drops a late native result and refuses attachment after scope changes', async () => {
    const read = fixture('Read session map');
    const hold = deferred(), started = deferred();
    read.state.beforeRead = async () => { started.resolve(); await hold.promise; };
    const pending = read.command();
    await started.promise;
    read.state.selection = undefined;
    hold.resolve();
    await pending;
    assert.ok(read.opened.every(result => result.phase === 'error'));
    assert.equal(read.attached.length, 0);
    const attach = fixture('Read session map');
    attach.state.beforeAttach = async () => { attach.state.selection = selection([second]); };
    await attach.command();
    assert.equal(attach.opened.length, 1);
    assert.equal(attach.attached.length, 0);
});
test('session-map exports use the complete retained request and response', async () => {
    const f = fixture('Read session map');
    f.choices.splice(2, 1, 'Copy or save retained results', 'Complete retained result', 'Copy Markdown');
    await f.command();
    assert.deepEqual(f.errors, []);
    assert.deepEqual(f.clipboard, ['projected native result']);
    const captured = f.exports[0] as { argv: string[]; request: any };
    assert.deepEqual(captured.argv, ['result', 'export', 'retained', '--output', 'json']);
    assert.equal(captured.request.format, 'markdown');
    assert.deepEqual(captured.request.selection, { mode: 'complete' });
    assert.equal(captured.request.pages.length, 1);
    assert.deepEqual(captured.request.pages[0].response, { isError: false, structuredContent: mapBody });
    assert.deepEqual(captured.request.pages[0].request, { name: 'airk_session_map', arguments: { focus: 'components', response_mode: 'full' } });
});


test('Run activity keeps partial coverage visible while paging across named sessions', async () => {
    const firstSession = 'a'.repeat(32), secondSession = 'b'.repeat(32);
    const f = fixture('Read activity from a recorded session');
    f.sessionSelections.push('Load more sessions', 'Recorded session 2');
    f.state.toolResult = (tool, args) => {
        if (tool === 'workbench_trail_sessions') return args.after === firstSession
            ? { schema: 'airk.workbench.trail-sessions/1', index_id: first, sessions: [secondSession], scan_limited: false }
            : { schema: 'airk.workbench.trail-sessions/1', index_id: first, sessions: [firstSession], next_after: firstSession, scan_limited: true };
        if (tool === 'trail_query') return { result: { session_id: args.session, index_id: first,
            events: [
                { row: { session_id: args.session, observed_at_ms: 1_700_000_000_000, witness: { client: 'codex' },
                    event: { kind: 'command_exit', termination: { kind: 'exit', code: 0 } } } },
                { row: { session_id: args.session, observed_at_ms: 1_700_000_000_001, witness: { client: 'codex' },
                    event: { kind: 'output_assertion', output: { source_relative_path: 'test-output.txt', lines: { first: 4, last: 4 } },
                        outcome: 'failed' } } },
            ],
            unavailable: [{ sequence: 7, turn_id: firstSession, reason: 'out_of_scope' }],
            gaps: [{ kind: 'capture_truncated', count: 3 }],
        } };
    };
    await f.command();
    assert.deepEqual(f.reads.filter(read => read.name === 'workbench_trail_sessions'), [
        { name: 'workbench_trail_sessions', arguments: {} }, { name: 'workbench_trail_sessions', arguments: { after: firstSession } },
    ]);
    assert.deepEqual(f.reads.at(-1), { name: 'trail_query', arguments: { session: secondSession } });
    assert.deepEqual(f.sessionPrompts.map(prompt => prompt.title), [
        'Choose a recorded session · Partial scan', 'Choose a recorded session · Partial scan',
    ]);
    assert.match(f.sessionPrompts[1].labels[0], /Codex.*Recorded session 2.*First recorded activity/);
    assert.doesNotMatch(JSON.stringify(f.sessionPrompts), /[ab]{32}|idx_/);
    const opened = f.opened[0];
    assert.equal(opened.phase, 'success');
    assert.deepEqual(opened.summary?.tables?.map(table => [table.label, table.rows.map(row => table.label === 'Run activity'
        ? row.slice(2) : row)]), [
        ['Run activity', [['Command finished', 'Command completed successfully.'], ['Output checked', 'test-output.txt:4 · Failed']]],
        ['Events not included', [['Event 7', 'Outside the selected folders']]],
        ['Coverage notices', [['Recording reached its size limit.', '3 · individual details were not recorded']]],
    ]);
    assert.doesNotMatch(JSON.stringify(opened.summary), /[ab]{32}|idx_|capture_truncated/);
});

test('canceling the Run activity picker makes no full trail read', async () => {
    const f = fixture('Tracked agent sessions');
    const session = 'a'.repeat(32);
    f.state.toolResult = tool => tool === 'workbench_trail_sessions'
        ? { schema: 'airk.workbench.trail-sessions/1', index_id: first, sessions: [session] } : undefined;
    await f.command();
    assert.deepEqual(f.reads, [
        { name: 'workbench_trail_sessions', arguments: {} },
        { name: 'trail_query', arguments: { session, capture: 'outline', limit: 1 } },
    ]);
    assert.match(f.sessionPrompts[0].labels[0], /Recorded session 1.*Date unavailable/);
    assert.deepEqual([f.opened, f.attached, f.errors], [[], [], []]);
});

test('Impact explains which changed-file evidence read failed and how to retry', async () => {
    const f = fixture('Map impact candidates');
    f.state.toolResult = tool => tool === 'review_changes' ? { status: 'complete', files: [{
        path: 'probe.rs', change: { change: 'modified' }, reads: [{ request: { tool: 'covering_tests' },
            response: { isError: true, structuredContent: { error: { code: 'window_scope_not_granted' } } } }],
    }] } : undefined;
    await f.command();
    assert.equal(f.opened[0].phase, 'success');
    const table = f.opened[0].summary?.tables?.find(item => item.label === 'Evidence reads to retry');
    assert.deepEqual(table?.rows[0].slice(0, 2), ['probe.rs', 'Covering tests']);
    assert.equal(table?.rows[0][2], 'This item is outside the selected folders.');
    assert.equal(table?.rows[0][3], 'Review the workspace selection, then choose a source inside it.');
    assert.doesNotMatch(JSON.stringify(table), /window_scope_not_granted/);
});

test('a tool that is off says where it is turned on', () => {
    const { presentError } = require('../errorCatalog') as typeof import('../errorCatalog');
    const { message, nextStep } = presentError({ code: 'tool_disabled' }, { action: 'read session map', dispatch: 'read' });
    assert.deepEqual([message, nextStep], ['This agent tool is off.', 'In the VS Code Command Palette, open AIRK Management. Choose Agents, then Agent policy settings.']);
});
