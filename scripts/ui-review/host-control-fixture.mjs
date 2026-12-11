// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFile, realpath, stat, writeFile } from 'node:fs/promises';
import Module, { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { basename, dirname, isAbsolute, join, relative, sep } from 'node:path';

const require = createRequire(import.meta.url);
const output = '../../packages/vscode/out/';
const presentBody = state => JSON.stringify(state.summary ?? state.status);
const inside = (parent, child) => {
    const location = relative(parent, child);
    return location && location !== '..' && !location.startsWith('..' + sep) && !isAbsolute(location);
};

/** Run compiled host commands with the fixture's real client and scope. The seam supplies VS Code selections. */
export async function runHostControlFixture({ project, client, control, folder }) {
    const temporary = await realpath(tmpdir());
    const serviceRoot = dirname(await realpath(control));
    assert.equal(basename(serviceRoot), 'i4');
    assert.ok(inside(temporary, serviceRoot));
    assert.equal(await realpath(client), join(serviceRoot, 'program', 'runtime', 'airk.exe'));
    const workspace = await realpath(folder);
    assert.ok(inside(temporary, workspace));
    const evidence = process.env.AIRK_HOST_CONTROL_RECEIPT;
    const reports = await realpath('temp/host-console');
    assert.ok(evidence && isAbsolute(evidence) && inside(reports, evidence), 'Choose a private host receipt path.');
    await realpath(dirname(evidence));
    const started = new Date().toISOString();
    const { AirkctlSession, AirkctlCommandError } = require(output + 'airkctl/session.js');
    const { spawnBounded, splitErrorLine, exitClass, airkctlEnvironment } = require(output + 'airkctl/runner.js');
    const { presentError } = require(output + 'errorCatalog.js');
    const environment = airkctlEnvironment({ ...process.env });
    delete environment.AIRK_TEST_I4_REAL_ACP;
    delete environment.AIRK_UI_REVIEW_ENTRY;
    environment.TEMP = environment.TMP = temporary;
    const requests = [], cases = [], children = [], sessionEvents = [];
    const session = new AirkctlSession({ clientVersion: '1.9.0', label: 'Private host control review',
        launch: image => {
            const child = spawn(image.path, ['--service-runtime-dir', control, 'session', '--owner-watch'],
                { cwd: workspace, env: environment, windowsHide: true, shell: false, stdio: 'pipe' });
            const observation = { pid: child.pid, stdoutBytes: 0, stderr: '' };
            sessionEvents.push(observation);
            child.stdout.on('data', bytes => { observation.stdoutBytes += bytes.length; });
            child.stderr.on('data', bytes => { observation.stderr = (observation.stderr + bytes.toString('utf8')).slice(-4096); });
            children.push(new Promise(resolve => child.once('close', (code, signal) => {
                Object.assign(observation, { code, signal });
                resolve();
            })));
            return child;
        } });
    session.onEvent(event => { if (event.kind === 'session_lost') sessionEvents.push(event); });
    session.bind({ path: client, version: '1.9.0', sha256: createHash('sha256').update(await readFile(client)).digest('hex') });
    for (const method of ['control', 'invoke']) {
        const send = session[method].bind(session);
        session[method] = async (...args) => {
            const result = await send(...args);
            requests.push({ transport: 'I2', method, request: args[0], result });
            return result;
        };
    }
    const cli = async (args, options = {}) => {
        const invoked = await spawnBounded(client, ['--service-runtime-dir', control, ...args], {
            env: environment, cwd: workspace, input: options.input, timeoutMs: options.timeoutMs ?? 30_000,
            maxStdout: 4 * 1024 * 1024, maxStderr: 128 * 1024,
        });
        assert.equal(invoked.timedOut, false);
        assert.equal(invoked.overflow, false);
        const result = { ...splitErrorLine(invoked.stderr.toString('utf8')),
            stdout: invoked.stdout.toString('utf8'), class: exitClass(invoked.exitCode), exitCode: invoked.exitCode };
        requests.push({ transport: 'CLI owner', request: args, input: options.input ? JSON.parse(options.input) : undefined, result });
        return result;
    };
    const airing = { session, state: { kind: 'ready' },
        oneShot: cli, async oneShotJson(args, options) {
            const result = await cli([...args, '--output', 'json'], options);
            if (result.class !== 'success') throw new AirkctlCommandError(args, result);
            return JSON.parse(result.stdout);
        },
    };

    let run, interaction;
    const choose = (kind, items, options) => {
        assert.ok(interaction, 'Unexpected prompt outside a test case.');
        const labels = items.map(item => typeof item === 'string' ? item : item.label ?? item.title);
        interaction.prompts.push({ kind, options, labels });
        const answer = interaction[kind].shift();
        if (answer === undefined) return;
        if (Array.isArray(answer)) return answer.map(label => {
            const index = labels.indexOf(label);
            assert.notEqual(index, -1, label);
            return items[index];
        });
        const index = labels.indexOf(answer);
        assert.notEqual(index, -1, answer);
        return items[index];
    };
    const stub = {
        Uri: { file: fsPath => ({ fsPath, scheme: 'file' }) },
        workspace: { isTrusted: true, textDocuments: [], workspaceFolders: [{ name: 'Coastal Atlas', uri: { fsPath: workspace, scheme: 'file' } }] },
        extensions: { getExtension: () => ({ isActive: true, exports: { getAPI: () => ({ repositories: [{
            rootUri: { fsPath: workspace }, state: { mergeChanges: [], indexChanges: [], workingTreeChanges: interaction.changedPaths ?? [] },
        }] }) } }) },
        commands: { registerCommand: (_id, command) => { run = command; return { dispose() {} }; } },
        window: {
            showQuickPick: async (items, options) => choose('choices', items, options),
            showInputBox: async options => { interaction.prompts.push({ kind: 'input', title: options.title, prompt: options.prompt }); return interaction.inputs.shift(); },
            showInformationMessage: async (message, ...items) => choose('notices', items, { message }),
            showWarningMessage: async (message, options, ...items) => choose('notices', items, { message, options }),
            showErrorMessage: async (message, ...items) => choose('notices', items, { message, error: true }),
            showSaveDialog: async options => { interaction.prompts.push({ kind: 'destination', title: options.title }); return interaction.destination; },
        },
    };
    const nativeLoad = Module._load;
    const hostPanel = { HostResultPanel: class {
        constructor(title, _pending, _current, location) { interaction.panels.push({ title, location }); }
        show(state) { interaction.states.push(state); }
    } };
    Module._load = (name, ...args) => name === 'vscode' ? stub
        : (name === './management/impact/resultPanel' || name === './resultPanel') ? hostPanel
            : nativeLoad.call(Module, name, ...args);
    let manageWorkbenchRecipes, registerImpactManagement;
    try {
        ({ manageWorkbenchRecipes } = require(output + 'workbenchRecipes.js'));
        ({ registerImpactManagement } = require(output + 'management/impact/impact.js'));
    } finally {
        Module._load = nativeLoad;
    }
    const exercise = async (name, select, action, verify) => {
        interaction = { name, choices: [], notices: [], inputs: [], prompts: [], panels: [], states: [], ...select };
        const offset = requests.length;
        try {
            await action();
            await verify(interaction, requests.slice(offset));
            interaction.pass = true;
        } catch (error) {
            interaction.pass = false;
            interaction.failure = String(error.stack ?? error);
        }
        interaction.requests = requests.slice(offset);
        cases.push(interaction);
        interaction = undefined;
    };
    try {
        const catalog = await session.control({ catalog_page: { request: {
            kind: 'memberships', index_id: null, project_id: project, after: null,
            expected_catalog_revision: null, limit: 32, max_bytes: 48 * 1024,
        } } });
        assert.equal(catalog.status, 'catalog_page');
        const membership = catalog.page.items.find(item => item.kind === 'membership'
            && item.value.project_id === project);
        assert.ok(membership, 'The fictional project must have an index.');
        const index = membership.value.index_id;
        const selected = { namespace: catalog.page.namespace, expected_catalog_revision: catalog.page.revision,
            index_ids: [index], project_ids: [project] };
        const confirmed = await session.scopeSelect(selected);
        assert.equal(confirmed.status, 'scope');
        const scope = { scope_identity: confirmed.scope_identity, window_scope_selection: selected };
        let admitted = true;
        const windowScope = { active: true, retryScope: () => admitted ? scope : undefined,
            searchScopeSummary: () => ({ automatic: false, label: 'Coastal Atlas' }),
            loadChoices: async () => {}, searchScopeChoices: () => ({ namespace: selected.namespace,
                revision: selected.expected_catalog_revision, indexes: [{ id: index, backing: { root: workspace }, tombstone: false }] }),
            refused() {} };
        const host = { windowScope, trusted: () => true };
        registerImpactManagement(host, airing, async (origin, text) => { interaction.attachment = { origin, text }; });
        const recipe = () => manageWorkbenchRecipes(airing, host, () => true);
        const title = 'Probe review search';
        const bundle = join(workspace, 'coastal-atlas-bundle.json');
        await exercise('Save a search', { choices: ['Save a search'], inputs: ['wb_probe', 'api', '', title] }, recipe, record => {
            const state = record.states.at(-1);
            assert.equal(state.phase, 'success');
            assert.equal(state.summary.status, title + ' was saved.');
            assert.equal(state.technical.value.response.status, 'saved');
        });
        await exercise('Read exact saved search', { choices: ['Open a saved search or guide', title] }, recipe, record => {
            const state = record.states.at(-1);
            assert.equal(state.phase, 'success');
            assert.equal(state.title, title);
            assert.match(presentBody(state), /wb_probe/);
            assert.match(presentBody(state), /api/);
        });
        await exercise('Run the retained saved search', { choices: ['Open a saved search or guide', title], notices: ['Run saved search'] },
            recipe, record => {
                const state = record.states.at(-1);
                assert.equal(state.title, 'Saved search results');
                assert.ok(state.summary.tables[0].rows.some(row => row[0].includes('api/probe.rs')));
            });
        await exercise('Cancel bundle destination', { choices: ['Export saved searches and guides', ['Saved searches']] }, recipe, async (record, calls) => {
            assert.ok(record.prompts.some(prompt => prompt.kind === 'destination'));
            assert.ok(!calls.some(call => call.transport === 'CLI owner'));
            await assert.rejects(stat(bundle), { code: 'ENOENT' });
        });
        await exercise('Export saved search bundle', { choices: ['Export saved searches and guides', ['Saved searches']],
            destination: { fsPath: bundle, scheme: 'file' } }, recipe, async record => {
            assert.equal(record.states.at(-1).summary.status, 'The selected records were exported.');
            assert.match(await readFile(bundle, 'utf8'), /Probe review search/);
        });
        await exercise('Cancel reviewed removal', { choices: ['Review removal', title] }, recipe, (record, calls) => {
            assert.ok(record.prompts.some(prompt => prompt.options?.message === 'Remove ' + title + ' from Coastal Atlas?'));
            assert.deepEqual(calls.filter(call => call.input?.action === 'recipe').map(call => call.input.request.operation), ['preview_removal']);
        });
        await exercise('Confirm reviewed removal', { choices: ['Review removal', title], notices: ['Remove saved item'] }, recipe, (record, calls) => {
            assert.equal(record.states.at(-1).summary.status, title + ' was removed.');
            const [preview, removed] = calls.filter(call => call.input?.action === 'recipe');
            assert.equal(JSON.parse(preview.result.stdout).preview.snapshot, removed.input.request.expected_snapshot);
        });
        await exercise('Open empty saved records', { choices: ['List saved searches and guides'] }, recipe, record => {
            assert.equal(record.states.at(-1).phase, 'empty');
            assert.match(record.states.at(-1).status, /No saved searches or workflow guides/);
        });
        await exercise('Preview guide in selected folder', { choices: ['Preview a workflow guide', 'Inspect a component'], inputs: ['api'] },
            recipe, record => {
                const state = record.states.at(-1);
                assert.equal(state.title, 'Review workflow guide');
                assert.match(presentBody(state), /api/);
                assert.ok(state.summary.workflow.plan.steps.length > 0);
            });
        await exercise('Run the reviewed guide', { choices: ['Preview a workflow guide', 'Inspect a component'],
            inputs: ['api'], notices: ['Run reviewed guide'] }, recipe, record => {
            const state = record.states.at(-1);
            assert.equal(state.title, 'Workflow run');
            assert.equal(state.summary.status, 'The service ran the reviewed guide.');
            assert.equal(state.technical.value.result.response.structuredContent.executed, true);
        });
        await exercise('Save the reviewed guide', { choices: ['Preview a workflow guide', 'Inspect a component'],
            inputs: ['api', 'Inspect the Probe API'], notices: ['Save workflow guide'] }, recipe, record => {
            const state = record.states.at(-1);
            assert.equal(state.title, 'Save workflow guide');
            assert.equal(state.summary.status, 'Inspect the Probe API was saved.');
            assert.equal(state.technical.value.response.status, 'saved');
        });
        await exercise('Open scope failure', { choices: ['Read session map'] }, async () => {
            await session.scopeRelease();
            admitted = false;
            await run();
        }, record => assert.ok(record.prompts.some(prompt => prompt.options?.error &&
            /Review the scope and try again/.test(prompt.options.message))));
        admitted = true;
        assert.equal((await session.scopeSelect(selected)).status, 'scope');
        await exercise('Review empty change list', { choices: ['Changed files'] }, run, record => {
            const state = record.states.at(-1);
            assert.equal(state.phase, 'success');
            assert.match(state.summary.status, /No changed files were observed/);
            assert.equal(state.summary.facts.find(fact => fact.label === 'Changed files shown').value, 0);
        });
        await exercise('Review the selected changed file', { choices: ['Changed files'],
            changedPaths: [{ status: 0, uri: { fsPath: join(workspace, 'api', 'probe.rs') } }] }, run, record => {
                const state = record.states.at(-1);
                assert.equal(state.phase, 'success');
                assert.equal(state.summary.facts.find(fact => fact.label === 'Changed files shown').value, 1);
                assert.equal(state.summary.tables[0].rows[0][0], 'api/probe.rs');
            });
        const related = () => ({ choices: ['Read related code', 'Indexed path or symbol', 'Trace related code',
            'Full location detail', 'Add current result to outgoing context'], inputs: ['wb_probe'] });
        await exercise('Explain disabled related read', related(), async () => run('workbench'), record => {
            const state = record.states.at(-1);
            assert.equal(record.panels[0].location.page, 'Evidence desk');
            assert.equal(state.phase, 'error');
            assert.equal(state.diagnostic.code, 'tool_disabled');
            const guidance = presentError(state.diagnostic, { dispatch: 'read' });
            assert.ok(guidance.message && guidance.nextStep);
            assert.doesNotMatch(guidance.message, /tool_disabled/);
        });
        for (const tool of ['session-map', 'covering-tests', 'related']) {
            const settings = await airing.oneShotJson(['settings', 'show']);
            assert.match(settings.revision, /^(absent|[a-f0-9]{16})$/, 'Read the private service settings revision.');
            await airing.oneShotJson(['settings', 'tool', '--expected-revision', settings.revision, tool, 'on']);
        }
        await exercise('Read and attach session map', { choices: ['Read session map', 'Component relationships',
            'Add current result to outgoing context'] }, run, record => {
            assert.equal(record.states.at(-1).phase, 'success');
            assert.equal(record.attachment.origin.operation, 'session_map');
            assert.match(record.attachment.text, /airk.agent.map/);
        });
        await exercise('Read covering tests for a named symbol', { choices: ['Read covering tests'],
            inputs: ['api/probe.rs', 'wb_probe'] }, run, record => {
            const state = record.states.at(-1);
            assert.equal(state.phase, 'success');
            const [page] = state.technical.value;
            assert.deepEqual(page.request.arguments, { path: 'api/probe.rs', symbol: 'wb_probe', response_mode: 'full' });
            assert.equal(page.response.isError, false);
        });
        await exercise('Read and attach service-related evidence', related(), async () => run('workbench'), record => {
            const state = record.states.at(-1);
            assert.equal(state.phase, 'success');
            assert.equal(record.attachment.origin.operation, 'related_code');
            assert.match(JSON.stringify(state.technical), /wb_probe/);
        });
        await exercise('Show no recorded sessions', { choices: ['Tracked agent sessions'] }, run, record => {
            assert.ok(record.prompts.some(prompt => prompt.options?.message === 'No recorded sessions are available in this index.'));
            assert.deepEqual(record.states, []);
        });
    } finally {
        session.dispose();
        await Promise.all(children);
        await writeFile(evidence, JSON.stringify({ started, finished: new Date().toISOString(), serviceRoot,
            workspace, project, client, sessionEvents, requests, cases }, null, 2) + '\n', { flag: 'wx' });
    }
    const failures = cases.filter(record => !record.pass);
    assert.equal(failures.length, 0, failures.map(record => record.name + '\n' + record.failure).join('\n'));
    console.log(cases.length + ' compiled host control cases passed against private I4 service.');
}
