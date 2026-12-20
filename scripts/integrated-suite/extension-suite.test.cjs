// SPDX-License-Identifier: Apache-2.0
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');
const { test } = require('node:test');
const { verifyUpgradePair, verifyVersionPair } = require('./extension-suite.cjs');
const { retireFixtureIndex, createFixtureIndex } = require('./extension-fixture.cjs');
const { cases, coveringWorkspace, settledSearchAfterBusy } = require('./extension-cases.cjs');
const { withRecordProject } = require('./records-cases.cjs');

const { restrictedCase, trustSettings, trustArguments, checkBlockingDialog } = require('./unattended-editor.cjs');

test('the host publishes separate immutable requests for successive commands', async () => {
    const { EditorCase } = require('./extension-window.cjs');
    const directory = await fs.mkdtemp(path.join(require('node:os').tmpdir(), 'airk-requests-'));
    const host = { directory, sequence: 0, commands: [] };
    try {
        await EditorCase.prototype.request.call(host, 'quit');
        const first = await fs.readFile(path.join(directory, 'request-1.json'), 'utf8');
        await EditorCase.prototype.request.call(host, 'quit');
        assert.equal(await fs.readFile(path.join(directory, 'request-1.json'), 'utf8'), first);
        assert.equal(JSON.parse(await fs.readFile(path.join(directory, 'request-2.json'), 'utf8')).seq, 2);
        assert.deepEqual((await fs.readdir(directory)).sort(), ['request-1.json', 'request-2.json']);
    } finally {
        await fs.rm(directory, { recursive: true, force: true });
    }
});

test('all editor cases use unattended trust settings and only 13.18 observes Restricted Mode', async () => {
    assert.equal(restrictedCase, '13.18');
    for (const id of Object.keys(cases)) {
        const restricted = id === '13.18';
        assert.equal(trustSettings(restricted)['security.workspace.trust.enabled'], restricted);
        assert.equal(trustSettings(restricted)['security.workspace.trust.startupPrompt'], 'never');
        assert.deepEqual(trustArguments(restricted), restricted ? [] : ['--disable-workspace-trust']);
    }
    await checkBlockingDialog({ workbench: async () => ({value:null}) }, 'startup');
    await assert.rejects(checkBlockingDialog({ workbench: async () => ({value:'Workspace Trust'}) }, 'startup'),
        { code: 'editor_modal_blocked' });
});

test('the Connect case overrides hostile outer agent and editor homes for every agents command', async () => {
    const { EditorCase, editorEnvironment } = require('./extension-window.cjs');
    const directory = path.resolve('private-connect-case');
    const home = path.join(directory,'home');
    const vars = {HOME:home,USERPROFILE:home,CODEX_HOME:path.join(home,'.codex'),
        CLAUDE_CONFIG_DIR:path.join(home,'.claude'),COPILOT_HOME:path.join(home,'.copilot'),
        XDG_CONFIG_HOME:path.join(home,'.config'),APPDATA:path.join(home,'AppData','Roaming'),
        LOCALAPPDATA:path.join(home,'AppData','Local')};
    const hostile = Object.fromEntries([...Object.keys(vars),'VSCODE_PORTABLE','HOMEDRIVE','HOMEPATH'].map(name=>[name,'hostile-' + name]));
    const actual = editorEnvironment(directory,{},hostile);
    for (const [key,value] of Object.entries(vars)) assert.equal(actual[key],value);
    assert.equal(Object.values(actual).some(value=>String(value).includes('hostile-')),false);
    const calls = [];
    const fixture = {id:'13.20',directory,input:{airk:'fixture-airk'},process:async (exe,args,options)=>{
        calls.push(options.env);
        return {stdout:'{}'};
    }};
    const old = Object.fromEntries(Object.keys(hostile).map(key=>[key,process.env[key]]));
    try {
        Object.assign(process.env,hostile);
        for (const action of ['manual','list','hooks']) await EditorCase.prototype.cli.call(fixture,['agents',action],{env:hostile});
    } finally {
        for (const [key,value] of Object.entries(old)) {
            if (value === undefined) delete process.env[key];
            else process.env[key] = value;
        }
    }
    for (const env of calls) for (const [key,value] of Object.entries(vars)) assert.equal(env[key],value);
    assert.ok(calls.every(env=>env.VSCODE_PORTABLE === undefined));
});

test('fixture citation and private target checks reject a mismatched reply', async t => {
    const { assertPassage, privateAgentTargets } = require('./suite-assertions.cjs');
    const root = await fs.mkdtemp(path.join(require('node:os').tmpdir(),'airk-connect-targets-'));
    t.after(()=>fs.rm(root,{recursive:true,force:true}));
    const target = path.join(root,'home','settings.json');
    assert.deepEqual(await privateAgentTargets(root,[target]),[target]);
    await assert.rejects(privateAgentTargets(root,[undefined]),/omitted a private target/);
    await assert.rejects(privateAgentTargets(root,[path.join(root,'..','outside.json')]),/out-of-case/);
    const expected = {path:'seed.md',revision:'seed-revision',text:'first\nsecond\n'};
    const reply = {path:expected.path,revision:expected.revision,start:2,end:2,text:'second'};
    assertPassage(reply,expected);
    assert.throws(()=>assertPassage({...reply,text:'wrong'},expected),/seeded file/);
    assert.throws(()=>assertPassage({...reply,revision:'stale'},expected),/wrong indexed revision/);
});

test('Can read compares projects and their individual folders', () => {
    const { assertProjectNames } = require('./suite-assertions.cjs');
    const scope = [{project:'Coast',folders:['Inlet','Estuary']},{project:'Weather',folders:['Wind']}];
    assertProjectNames('Weather: Wind · Coast: Estuary, Inlet',scope);
    for (const wrong of ['Coast: Inlet, Estuary','Coast: Inlet · Weather: Wind',
        'Coast: Inlet, Wind · Weather: Estuary','Coast: Inlet, Estuary · AIRK could not name project prj_1: Wind']) {
        assert.throws(()=>assertProjectNames(wrong,scope),/fixture folders|unnamed scope/);
    }
});

test('Connect requires both private recovery copies and confirmed hook contents', async t => {
    const { assertRecoveryCopies, assertHookResult } = require('./suite-assertions.cjs');
    const root = await fs.mkdtemp(path.join(require('node:os').tmpdir(),'airk-connect-recovery-'));
    t.after(()=>fs.rm(root,{recursive:true,force:true}));
    const originals = [Buffer.from('# config'),Buffer.from('{"hooks":{}}')];
    const paths = [path.join(root,'config copy.toml'),path.join(root,'hook copy.json')];
    for (const [i, file] of paths.entries()) await fs.writeFile(file,originals[i]);
    const notice = file => 'The recovery copy at ' + file + ' holds your earlier settings.';
    const valid = paths.map(notice);
    assert.deepEqual(await assertRecoveryCopies(root,[...valid].reverse(),originals),[...paths].reverse());
    await assert.rejects(assertRecoveryCopies(root,valid.slice(0,1),originals),/one recovery notice/);
    await assert.rejects(assertRecoveryCopies(root,[...valid.slice(0,1),notice(path.join(root,'..','outside'))],originals),/out-of-case/);
    await fs.writeFile(paths[1],'wrong bytes');
    await assert.rejects(assertRecoveryCopies(root,valid,originals),/original settings/);
    const current = Buffer.from('{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"fixture-airk hook"}]}]}}');
    const observed = {events:[{event:'SessionStart',installed:true,current:true}]};
    const message = 'AIRK saved the Codex connection. Recording hooks installed.';
    assertHookResult(message,originals[1],current,observed);
    assert.throws(()=>assertHookResult(message,originals[1],originals[1],observed),/did not change/);
    assert.throws(()=>assertHookResult(message,originals[1],current,{events:[{event:'SessionStart',installed:false,current:false}]}),/did not confirm/);
});

const currentSchema = 'airk-install-record/2';

test('section 13 keeps the automated editor cases and leaves N15 to the manual checklist', () => {
    assert.deepEqual(Object.keys(cases).filter(id => id.startsWith('13.')).sort(),
        Array.from({ length: 20 }, (_, i) => '13.' + (i + 1)).filter(id => id !== '13.12').sort());
});

test('a live version mismatch requires an explicit diagnostic override', () => {
    const input = { candidate: { version: '1.8.218' }, version: { version: '1.8.219' } };
    assert.throws(() => verifyVersionPair(input), /1\.8\.218 differs from installed AIRK 1\.8\.219/);
    assert.equal(input.versionSkew, true);
    input.allowVersionSkew = true;
    verifyVersionPair(input);
    assert.equal(input.versionSkew, true);
    input.candidate.version = '1.8.219';
    input.allowVersionSkew = false;
    verifyVersionPair(input);
    assert.equal(input.versionSkew, false);
});

test('the upgrade accepts older current-format VSIX bytes and refuses an old decoder or reversed versions', () => {
    const input = {
        installRecordSchema: currentSchema,
        previous: { version: '1.8.218', installRecordSchema: currentSchema },
        candidate: { version: '1.8.219', installRecordSchema: currentSchema },
    };
    verifyUpgradePair(input);
    input.previous.installRecordSchema = 'airk-install-record/1';
    assert.throws(() => verifyUpgradePair(input), /both packaged VSIX decoders/);
    input.previous.installRecordSchema = currentSchema;
    input.previous.version = '1.8.220';
    assert.throws(() => verifyUpgradePair(input), /older previous candidate/);
    delete input.previous;
    assert.throws(() => verifyUpgradePair(input), /requires -PreviousVsix/);
});

test('13.9 waits for a new search rather than accepting a replayed retry state', () => {
    const query = 'current query';
    const other = { query: 'other query', busy: true };
    const prior = { query: 'prior query', hits: [{ path: 'prior.md' }] };
    const interrupted = { query, busy: false, result: prior, failure: { retryable: true } };
    const pending = { query, busy: true, result: prior };
    const completed = { query, busy: false, result: { query, hits: [{ path: 'current.md' }] } };
    const select = (...sessions) => settledSearchAfterBusy(sessions.map(state => ({ state })), query);
    assert.equal(select(interrupted, other), undefined);
    assert.equal(select(interrupted, pending), undefined);
    assert.equal(select(interrupted, pending, completed), completed);
    assert.equal(select(interrupted, pending, interrupted), interrupted);
});

test('13.5, 13.7 and 13.10 choose a disposable covering route when scope resolve returns a stored default', async () => {
    const munarium = path.resolve('fake-munarium'), index = { id: 'idx_' + 'a'.repeat(32) };
    const source = path.resolve('private-editor-fixture'), alternate = { id: 'idx_' + 'b'.repeat(32) };
    const project = 'prj_' + 'c'.repeat(32), commands = [], records = [];
    const stored = { workspace: munarium, default: { index_ids: [index.id], index_set_ids: [] } };
    let initial = stored, fixtureScope = { selection: { index_ids: [alternate.id], project_ids: [project] } };
    let fixtureCalls = 0;
    const c = {
        input: { munarium, index, queries: { search: [{ query: 'original query' }] } },
        async cli(args) {
            commands.push(args);
            return args[1] === munarium ? initial : fixtureScope;
        },
        async record(name, value) {
            records.push([name, value]);
            return path.resolve(name + '.json');
        },
    };
    const create = async () => { fixtureCalls++; c.fixture = { source }; return alternate; };
    assert.deepEqual(await coveringWorkspace(c, create), { workspace: source, index: alternate, query: 'Juniper Observatory' });
    assert.deepEqual(commands, [['--root', munarium, 'scope', 'resolve'], ['--root', source, 'scope', 'resolve']]);
    assert.deepEqual(records, [['scope-resolve', stored], ['fixture-scope-resolve', fixtureScope]]);
    initial = { selection: { index_ids: [index.id], project_ids: [project] } };
    assert.deepEqual(await coveringWorkspace(c, create), { workspace: munarium, index, query: 'original query' });
    assert.equal(fixtureCalls, 1, 'An existing covering route needs no fixture mutation');
    initial = stored;
    for (const invalid of [stored, { selection: { index_ids: [index.id], project_ids: [project] } },
        { selection: { index_ids: [alternate.id], project_ids: [] } }]) {
        fixtureScope = invalid;
        await assert.rejects(coveringWorkspace(c, create), /single covering index with project membership/);
    }
});

function fixtureCase(t, { existing, failedReadiness, lostApply, changedSet, lostDelete } = {}) {
    const namespace = 'a'.repeat(32);
    const digest = 'b'.repeat(64);
    const id = 'idx_' + 'c'.repeat(32);
    const projectId = 'prj_' + 'd'.repeat(32);
    const sourceId = 'src_' + 'e'.repeat(32);
    const fixtureName = 'editor-fixture-' + 'f'.repeat(32);
    const applied = { status: 'catalog_change', steps: [{ status: 'catalog_applied', receipt: { catalog_revision: 8 } }] };
    const ready = {
        index_state: 'available', publication: { token: 'published' },
        discovery_readiness: { state: 'ready' },
    };
    const writes = t.mock.method(fs, 'writeFile', async () => {});
    const commands = [];
    const records = new Map();
    let index = existing;
    let request;
    let setDeleted = false;
    function catalogPage(items) {
        return { status: 'catalog_page', page: { namespace, revision: 7, continuation: null, items } };
    }
    function receipt() {
        return { stage: 'ready', index_id: id, request_digest: digest, request, source_ids: [sourceId] };
    }
    const c = {
        directory: path.resolve('fake-extension-case'),
        fixtureName,
        input: {
            index: { id: 'idx_' + 'e'.repeat(32) }, munarium: path.resolve('fake-munarium'),
            health: { observation: { catalog_clock: { namespace } } },
        },
        async record(name, value) {
            records.set(name, value);
            return path.join(this.directory, name + '.json');
        },
        async cli(args) {
            commands.push(args);
            if (args[0] === 'index') {
                assert.equal(args[3], index.id);
                return failedReadiness
                    ? { ...ready, discovery_readiness: { state: 'failed', failure: 'fixture observation failed' } }
                    : ready;
            }
            if (args[0] === 'service') {
                assert.equal(args[3], path.join(this.directory, 'fixture-lookup.json'));
                assert.deepEqual(records.get('fixture-lookup'), { catalog_index_setup_receipt: { caller: request.caller, key: request.key } });
                return { status: 'catalog_index_setup_receipt', receipt: receipt() };
            }
            switch (args[1]) {
                case 'list':
                    if (args[3] === 'memberships') {
                        assert(!setDeleted);
                        assert(args.includes(id) || args.includes(projectId));
                        const rules = index_id => [{ id: 'rule_' + '6b'.repeat(16), mode: 'subtree', reviewed_root: '6c'.repeat(32),
                            at: { index_id, source_root_id: sourceId, path: '' } }];
                        const items = [{ kind: 'membership', value: { project_id: projectId, index_id: id, revision: 1, rules: rules(id) } }];
                        if (changedSet && args.includes(projectId)) {
                            items.push({ kind: 'membership', value: { project_id: projectId, index_id: this.input.index.id, revision: 1, rules: rules(this.input.index.id) } });
                        }
                        return catalogPage(items);
                    }
                    return { status: 'catalog_list', pages: [catalogPage([existing, index === existing ? null : index].filter(Boolean)
                        .map(value => ({ kind: 'index', value })))] };
                case 'show':
                    if (setDeleted) {
                        assert.deepEqual(args, ['library', 'show', '--set', projectId]);
                        return { status: 'catalog_detail', detail: { namespace, item: null } };
                    }
                    assert.deepEqual(args, ['library', 'show', '--set', projectId, '--revision', '7']);
                    return { status: 'catalog_detail', detail: { namespace, item: { kind: 'project', value: {
                        id: projectId, name: fixtureName, definition_revision: 1, scope_revision: 2, defaults_revision: 1,
                    } } } };
                case 'change':
                    assert.deepEqual(JSON.parse(args[3]), { operation: 'delete_project', id: projectId,
                        expected_definition_revision: 1, expected_scope_revision: 2, expected_defaults_revision: 1 });
                    assert.deepEqual(args.slice(4), ['--yes', '--confirm', fixtureName]);
                    setDeleted = true;
                    if (lostDelete) throw Error('set deletion acknowledgment lost');
                    return applied;
                case 'setup':
                    request = {
                        caller: 'f'.repeat(32), key: { namespace }, name: args[3],
                        registration: { root: args[5], data_root: args[7], collection: args[9] },
                        sources: [{ owner: true, canonical_path: args[5] }],
                    };
                    return { status: 'catalog_index_setup_draft', request_digest: digest,
                        draft: { request, storage_action: 'claim_existing_empty_storage' } };
                case 'setup-apply':
                    assert.equal(args[3], path.join(this.directory, 'fixture-draft.json'));
                    index = { id, name: request.name, tombstone: false, source_import: 'complete', backing: request.registration };
                    if (lostApply) throw Error('setup acknowledgment lost');
                    return { status: 'catalog_index_setup_applied', receipt: receipt() };
                case 'retire':
                    assert.deepEqual(args, ['library', 'retire', '--index', id, '--yes', '--confirm', index.name]);
                    assert(setDeleted);
                    index = { ...index, tombstone: true };
                    return applied;
                default:
                    throw Error('Unexpected fake native command ' + args.join(' '));
            }
        },
    };
    return { c, commands, records, writes };
}

test('each Records slot supplies its checked source name to the shared fixture setup', async t => {
    const writes = t.mock.method(fs, 'writeFile', async () => {});
    const directory = path.resolve('fake-records-case');
    for (const [slot, suffix] of [['records-a', 'a'], ['records-b', 'b']]) {
        const fixtureName = 'editor-fixture-' + suffix.repeat(32);
        const slotDirectory = path.join(directory, slot);
        const records = new Map();
        const stop = new Error('Stop before applying setup');
        const c = {
            input: { health: { observation: { catalog_clock: { namespace: 'c'.repeat(32) } } } },
            async cli(args) {
                assert.equal(args[1], 'setup');
                assert.equal(args[3], fixtureName);
                assert.equal(args[5], path.join(slotDirectory, 'fixture', fixtureName));
                throw stop;
            },
            async record(label, value) { records.set(label, value); },
        };
        await assert.rejects(withRecordProject(c, [{ slot, fixtureName, directory: slotDirectory }],
            () => assert.fail('A Records case needs applied setup')), stop);
        assert.equal(records.get(slot + '-fixture-cleanup').removable, true);
        assert.equal(records.get('records-fixture-cleanup').removable, true);
    }
    assert.equal(writes.mock.callCount(), 2);
});

test('13.1 ignores an unrelated ready index and retires its own fixture', async t => {
    const existing = { id: 'idx_' + 'd'.repeat(32), tombstone: false, source_import: 'complete',
        backing: { root: path.resolve('fake-existing') } };
    const { c, commands, records, writes } = fixtureCase(t, { existing });
    const fixture = await createFixtureIndex(c);
    assert.notEqual(fixture.id, existing.id);
    await retireFixtureIndex(c);
    assert.equal(commands.some(args => args.includes(existing.id)), false);
    assert.equal(writes.mock.callCount(), 1);
    assert.equal(records.get('fixture-cleanup').index, fixture.id);
});

test('13.1 creates one reviewed private index and proves retirement before permitting deletion', async t => {
    const { c, commands, records, writes } = fixtureCase(t);
    const index = await createFixtureIndex(c);
    assert.equal(index.backing.root, path.join(c.directory, 'fixture', c.fixtureName));
    assert.equal(index.backing.data_root, path.join(c.directory, 'fixture', 'data'));
    assert.equal(writes.mock.callCount(), 1);
    await retireFixtureIndex(c);
    assert.equal(commands.filter(args => args[1] === 'setup-apply').length, 1);
    assert.equal(commands.at(-1)[1], 'list');
    assert.equal(records.get('fixture-cleanup').index, index.id);
    assert.match(records.get('fixture-cleanup').set, /^prj_[a-f0-9]{32}$/);
});

test('13.1 retires its registered fixture after a failed readiness probe', async t => {
    const { c, commands, records } = fixtureCase(t, { failedReadiness: true });
    await assert.rejects(createFixtureIndex(c), /Native index readiness failed/);
    await retireFixtureIndex(c);
    assert.equal(commands.filter(args => args[0] === 'index').length, 1);
    assert.equal(commands.filter(args => args[1] === 'retire').length, 1);
    assert.equal(records.get('fixture-cleanup').removable, true);
});

test('13.1 verifies a committed set deletion after an unsuccessful reply', async t => {
    const { c, records } = fixtureCase(t, { lostDelete: true });
    await createFixtureIndex(c);
    await retireFixtureIndex(c);
    assert.match(records.get('fixture-set-delete-error').error, /acknowledgment lost/);
    assert.equal(records.get('fixture-cleanup').removable, true);
});

test('13.1 preserves a set that gained another member before cleanup', async t => {
    const { c, commands, records } = fixtureCase(t, { changedSet: true });
    await createFixtureIndex(c);
    await assert.rejects(retireFixtureIndex(c), /other sources or members/);
    assert.equal(commands.some(args => ['change', 'retire'].includes(args[1])), false);
    assert.equal(records.has('fixture-cleanup'), false);
});

test('13.1 reconciles an unknown setup reply by receipt and never replays Apply', async t => {
    const { c, commands, records } = fixtureCase(t, { lostApply: true });
    await assert.rejects(createFixtureIndex(c), /setup acknowledgment lost/);
    await retireFixtureIndex(c);
    assert.equal(commands.filter(args => args[1] === 'setup-apply').length, 1);
    assert.equal(commands.filter(args => args[1] === 'rpc').length, 1);
    assert.equal(records.get('fixture-cleanup').removable, true);
});

test('13.6 compares folder-free Help search and guide with CLI and keeps native tool inspection in the CLI', async () => {
    const topic = 'index-folder', title = 'Create your first index', question = 'How do I make a folder searchable?';
    const text = 'Choose a folder on this computer.';
    const search = { version: '1.9.0', question, documents: [{ id: topic, title, text }], more: [], truncated: false };
    const page = { topic, title, version: '1.9.0', content: text, next_line: null };
    const tool = { tool: 'search_passages', content: '{"name":"search_passages","inputSchema":{"type":"object"}}' };
    const check = async (expected, selector = false) => {
        const replies = [{ output: { structuredContent: search } },
            { output: { content: [{ type: 'text', text: JSON.stringify(page) }] } }];
        const records = new Map(), requests = [];
        const context = {
            open: async workspace => { assert.equal(workspace, undefined); return { folders: [] }; },
            command: async id => assert.equal(id, 'airk.management2.help'),
            cli: async argv => {
                assert.deepEqual(argv.slice(0, 4), ['tools', 'call', 'airk_help', '--args']);
                const args = JSON.parse(argv[4]);
                requests.push(args);
                return args.question ? search : args.topic ? expected : tool;
            },
            ui: {
                until: action => action(),
                document: async (_view, expr) => ({ value: expr.includes('?.at(-1)?.result') ? replies.shift()
                    : expr.includes('diagnostics:page.innerText') ? { title, text, diagnostics: text, selector } : true }),
                dispatch: async () => {},
            },
            record: async (name, value) => records.set(name, value),
            takeScreenshot: async () => {},
        };
        await cases['13.6'](context);
        assert.deepEqual(requests, [{ question }, { topic }, { tool: 'search_passages' }]);
        assert.deepEqual(records.get('help-article').cli, expected);
        assert.deepEqual(records.get('help-tool'), { cli: tool });
        assert.equal(replies.length, 0);
    };
    await check(page);
    await assert.rejects(check({ ...page, next_line: 30 }), /different guide content/);
    await assert.rejects(check(page, true), /without internal controls/);
});

test('saveNote stages a hit from the completed Workbench search and confirms the retained note', async () => {
    const {saveNote} = require('./extension-cases.cjs');
    const hit = {id:'hit',startLine:2,endLine:3,lines:{first:2,last:3},origin:{source_relative_path:'payout.md',publication:{token:'a'.repeat(64)}}};
    const view = {results:[hit],searchRead:{response:{isError:false}}};
    const saved = {result:{id:'note',status:'saved',evidence:[hit]}};
    const recorded = [];
    const c = {id:'13.5',input:{run:'test-run',index:{id:'fixture'},queries:{search:[{query:'payout',path:'payout.md'}]}},command:async () => {},
        cli:async ([operation]) => operation === 'search'
            ? {publication:{token:'a'.repeat(64)},hits:[{citation:{path:'payout.md',start_line:2,end_line:3}}]}
            : {content:{read:{publication:{token:'a'.repeat(64)}}}},
        record:async (key,value) => recorded.push([key,value]),ui:{
            until:probe => probe(),dispatch:async () => {},workbench:async () => ({value:true}),
            confirm:async (button,lines) => { assert.equal(button,'Confirm save'); assert.ok(lines.includes('payout.md')); },
            document:async (_,expr) => {
                let value = true;
                if (expr.includes('settledSearchAfterBusy')) value = view;
                else if (expr.includes('state.composer.items')) value = hit;
                else if (expr.endsWith('?.at(-1)?.error')) value = undefined;
                else if (expr.endsWith('?.at(-1)')) value = saved;
                return {value};
            },
        }};
    assert.equal((await saveNote(c,'payout')).id,'note');
    assert.deepEqual(recorded.map(([key]) => key),['workbench-search','saved-review']);
    hit.startLine = 1;
    await assert.rejects(saveNote(c,'payout'),/Independent search did not report the same file, lines and revision/);
    hit.startLine = 2;
    view.searchRead.response.isError = true;
    await assert.rejects(saveNote(c,'payout'),/successful, citable search response/);
});

test('combined exit gate requires both live surfaces for each replacement', async t => {
    const {combinedExitSummary,verifyExitRows} = require('./previous-exit.cjs');
    const root = await fs.mkdtemp(path.join(require('node:os').tmpdir(),'airk-exits-'));
    t.after(() => fs.rm(root,{recursive:true,force:true}));
    const dirs = [];
    for (let i=0; i<4; i++) {
        const editor = i % 2 === 1, forced = i >= 2, dir = path.join(root,String(i));
        const id = editor ? '13.17' : '5.13';
        dirs.push(dir);
        await fs.mkdir(path.join(dir,id),{recursive:true});
        await fs.writeFile(path.join(dir,'summary.json'), JSON.stringify({source:'a'.repeat(40),installId:'b'.repeat(32),
            ...(editor ? {installedCliSha256:'c'.repeat(64),result:[{id,result:'pass'}]}
                : {installed_cli_sha256:'c'.repeat(64),results:[{id,verdict:'PASS'}]})}));
        await fs.writeFile(path.join(dir,id,'exit-control.json'),JSON.stringify({forced,prior:{instance:'prior'},
            replacement:{instance:forced ? 'forced' : 'clean'}}));
    }
    assert.equal((await combinedExitSummary(dirs)).verdict,'PASS');
    const summary = path.join(dirs[3],'summary.json');
    const missing = JSON.parse(await fs.readFile(summary,'utf8'));
    missing.result = [{id:'13.1',result:'pass'}];
    await fs.writeFile(summary,JSON.stringify(missing));
    await assert.rejects(combinedExitSummary(dirs),/exit_gate_case_missing/);
    const clean = {forced:false,prior:{instance:'prior'}};
    assert.throws(() => verifyExitRows(['Previous instance ended without a record: older'],clean,'service'));
    verifyExitRows(['Previous instance ended without a record: older'],clean,'logs');
});
