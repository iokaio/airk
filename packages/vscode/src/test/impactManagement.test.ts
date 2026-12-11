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
        beforeChoices: async () => {}, beforeRead: async () => {}, beforeAttach: async () => {}, rootMatch: true, canonicalPath: root };
    const errors: string[] = [], reads: { name: string; arguments: unknown }[] = [], opened: import('../management/impact/resultData').ResultState[] = [], attached: unknown[] = [];
    const prompts: { options: (string | { label: string })[]; selected: string | undefined }[] = [];
    const exports: unknown[] = [], clipboard: string[] = [];
    const choices = [action, 'Component relationships', 'Add current result to outgoing context'];
    const answers = ['wb_probe', ''];
    const stub = {
        env: { clipboard: { writeText: async (value: string) => { clipboard.push(value); } } },
        workspace: { isTrusted: true, get workspaceFolders() { return [{ uri: { fsPath: state.workspace, scheme: 'file' } }]; },
            textDocuments: [{ uri: { fsPath: path.join(root, 'probe.rs'), scheme: 'file' }, isDirty: true }],
            openTextDocument: async (value: unknown) => value },
        window: {
            showQuickPick: async (options: (string | { label: string })[]) => {
                const label = choices.shift();
                prompts.push({ options, selected: label });
                if (label === 'Add current result to outgoing context') await state.beforeAttach();
                return options.find(option => (typeof option === 'string' ? option : option.label) === label);
            },
            showInputBox: async () => answers.shift(),
            showTextDocument: async () => { assert.fail('Impact must not open a JSON text document.'); },
            showErrorMessage: async (value: string) => { errors.push(value); },
        },
        commands: { registerCommand: (_name: string, run: () => Promise<void>) => { command = run; return { dispose() {} }; } },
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
        for (const file of ['../management/impact/impact', '../reviewGitChanges', '../workbench/export']) {
            delete require.cache[require.resolve(file)];
        }
        ({ registerImpactManagement: register } = require('../management/impact/impact'));
    } finally { loader._load = original; }

    const scope = { active: true, retryScope: () => state.selection,
        agentDefaultScope: () => { throw Error('The agent default was used.'); },
        loadChoices: () => state.beforeChoices(),
        searchScopeChoices: () => ({ namespace, revision, indexes: [{ id: first, backing: { root }, tombstone: false }] }),
        refused: () => {} };
    const airkctl = { state: { kind: 'ready' }, oneShot: async (argv: string[], options: { input: string }) => {
        exports.push({ argv, request: JSON.parse(options.input) });
        return { class: 'success', stdout: 'projected native result' };
    }, session: {
        closed: false,
        invoke: async (argv: string[]) => {
            reads.push({ name: argv[2], arguments: JSON.parse(argv[4]) });
            await state.beforeRead();
            const body = argv[2] === 'index_status' ? { scope_observation: {
                selection: { owner: 'window', scope_identity: identity, catalog_revision: revision },
                members: [{ index_id: first, source_root_ids: [source] }],
            } } : argv[2] === 'airk_session_map' ? mapBody : { status: 'complete', files: [] };
            return { class: 'success', stdout: JSON.stringify({ isError: false, structuredContent: body }) };
        },
        control: async () => ({ status: 'catalog_page', page: { namespace, revision, items: [{ kind: 'source',
            value: { id: state.rootMatch ? source : 'src_' + '88'.repeat(16), index_id: first, canonical_path: state.canonicalPath,
                owner: true, enabled: true, aliases: [] } }] } }),
    } };
    register({ windowScope: scope } as never, airkctl as never, async (...item) => { attached.push(item); });
    return { command, state, choices, reads, errors, opened, attached, exports, clipboard, prompts };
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
    f.choices.splice(1, 1, 'Indexed path or symbol', 'Trace how code is connected', 'Full location detail');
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

test('Impact checks workspace containment and the granted source before opening Git', async () => {
    const outside = fixture('Changed files');
    outside.state.workspace = path.join(root, 'test');
    await outside.command();
    assert.match(outside.errors[0], /review the scope/i);
    assert.deepEqual(outside.reads, []);
    const foreign = fixture('Changed files');
    foreign.state.rootMatch = false;
    await foreign.command();
    assert.match(foreign.errors[0], /review the scope/i);
    assert.equal(outside.state.git + foreign.state.git, 0);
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
