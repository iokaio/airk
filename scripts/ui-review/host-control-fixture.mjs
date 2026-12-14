// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdir, readFile, realpath, stat, writeFile } from 'node:fs/promises';
import Module, { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { basename, dirname, isAbsolute, join, relative, sep } from 'node:path';
import { isolateAgentProfiles } from './host-console-fixture/agent-profiles.mjs';

const require = createRequire(import.meta.url);
const output = '../../packages/vscode/out/';
const presentBody = state => JSON.stringify(state.summary ?? state.status);
const inside = (parent, child) => {
    const location = relative(parent, child);
    return location && location !== '..' && !location.startsWith('..' + sep) && !isAbsolute(location);
};

/** Run compiled host commands with the fixture's real client and scope. The seam supplies VS Code selections. */
export async function runHostControlFixture({ project, client, control, folder, entry }) {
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
    const inherited = airkctlEnvironment({ ...process.env });
    for (const key of Object.keys(inherited)) if (key.toUpperCase().startsWith('GIT_')) delete inherited[key];
    delete inherited.AIRK_TEST_I4_REAL_ACP;
    delete inherited.AIRK_UI_REVIEW_ENTRY;
    inherited.TEMP = inherited.TMP = temporary;
    const { environment, verify } = isolateAgentProfiles(temporary, serviceRoot, inherited);
    const requests = [], cases = [], children = [], sessionEvents = [];
    const session = new AirkctlSession({ clientVersion: '1.9.0', label: 'Private host control review',
        launch: image => {
            verify();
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
            if (method === 'invoke') verify(args[0]);
            const result = await send(...args);
            requests.push({ transport: 'I2', method, request: args[0], result });
            return result;
        };
    }
    const cli = async (args, options = {}) => {
        verify(args);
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
        Uri: { file: fsPath => ({ fsPath, scheme: 'file' }), parse: value => new URL(value) },
        env: { clipboard: { writeText: async value => { interaction.clipboard = value; } } },
        McpHttpServerDefinition: class {
            constructor(label, uri, headers) { Object.assign(this, { label, uri, headers }); }
        },
        workspace: { isTrusted: true, textDocuments: [], getConfiguration: () => ({ get: (_key, fallback) => fallback }),
            workspaceFolders: [{ name: 'Fictional parent', uri: { fsPath: dirname(workspace), scheme: 'file' } },
                { name: 'Coastal Atlas', uri: { fsPath: workspace, scheme: 'file' } }] },
        extensions: { getExtension: () => ({ isActive: true, exports: { getAPI: () => ({ repositories: [{
            rootUri: { fsPath: workspace }, state: { mergeChanges: [], indexChanges: [], workingTreeChanges: interaction.changedPaths ?? [] },
        }] }) } }) },
        commands: {
            registerCommand: (_id, command) => { run = command; return { dispose() {} }; },
            executeCommand: async name => { interaction.command = name; },
        },
        window: {
            showQuickPick: async (items, options) => choose('choices', items, options),
            createQuickPick: () => {
                let accept, hide;
                const disposable = { dispose() {} };
                return {
                    onDidAccept(listener) { accept = listener; return disposable; },
                    onDidChangeActive() { return disposable; },
                    onDidHide(listener) { hide = listener; return disposable; },
                    show() {
                        const selected = choose('choices', this.items, { title: this.title });
                        this.selectedItems = selected ? [selected] : [];
                        queueMicrotask(() => selected ? accept() : hide());
                    },
                    hide() { hide(); },
                    dispose() {},
                };
            },
            showInputBox: async options => { interaction.prompts.push({ kind: 'input', title: options.title, prompt: options.prompt }); return interaction.inputs.shift(); },
            showInformationMessage: async (message, ...items) => choose('notices', items, { message }),
            showWarningMessage: async (message, options, ...items) => {
                const selected = choose('notices', items, { message, options });
                await interaction.onWarning?.(message, selected);
                return selected;
            },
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
            : (name === './workbench/index' || name === './management/index') ? {}
                : nativeLoad.call(Module, name, ...args);
    let manageWorkbenchRecipes, registerImpactManagement, SplitExtension;
    try {
        ({ manageWorkbenchRecipes } = require(output + 'workbenchRecipes.js'));
        ({ registerImpactManagement } = require(output + 'management/impact/impact.js'));
        ({ SplitExtension } = require(output + 'serviceExtension.js'));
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
        await exercise('Open the authenticated Local records bookmark', { choices: ['Import saved searches and guides'],
            notices: ['Open browser Workbench'] }, async () => {
            const path = '/admin/spaces/' + project + '/workbench/records';
            await manageWorkbenchRecipes({ ...airing, async openAdmin(args) {
                assert.deepEqual(args, ['--path', path]);
                const { browserHarness } = await import('../../packages/ui/test/browserHarness.mjs');
                const browser = await browserHarness();
                try {
                    await browser.call('Page.navigate', { url: entry.href });
                    await browser.observed('location.origin === ' + JSON.stringify(entry.origin)
                        + ' && location.pathname === ' + JSON.stringify(path)
                        + ' && !!document.body && document.title !== "Open AIRK"');
                    interaction.bookmark = { path, boundToPrivateOrigin: true };
                } catch {
                    throw new Error('The private browser could not open the authenticated Local records page.');
                } finally {
                    await browser.close();
                }
                return { class: 'success' };
            } }, host, () => true);
        }, record => assert.equal(record.bookmark.boundToPrivateOrigin, true));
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
            const state = record.states.at(-1);
            assert.equal(state.summary.status, 'The record bundle was saved.');
            assert.deepEqual(state.summary.facts.find(fact => fact.label === 'Records exported'), { label: 'Records exported', value: 1 });
            assert.deepEqual(state.summary.tables.find(table => table.label === 'Exported records').rows,
                [['Record 1', 'Saved search', 'Included in the bundle']]);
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
        await exercise('Open scope failure', { choices: ['Read session map'], notices: ['Choose folders'] }, async () => {
            await session.scopeRelease();
            admitted = false;
            await run();
        }, record => {
            assert.ok(record.prompts.some(prompt => prompt.options?.error && /Review the scope and try again/.test(prompt.options.message)));
            assert.equal(record.command, 'airk.management2.workspace');
        });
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
        await exercise('Copy the retained session map', { choices: ['Read session map', 'Component relationships',
            'Copy or save retained results', 'Complete retained result', 'Copy Markdown'] }, run, (record, calls) => {
            const exported = calls.find(call => call.request[0] === 'result');
            assert.equal(exported.input.format, 'markdown');
            assert.equal(exported.input.selection.mode, 'complete');
            assert.equal(exported.result.class, 'success');
            assert.equal(record.clipboard, exported.result.stdout);
            assert.ok(record.clipboard.length > 100);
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
        const recordedSession = process.env.AIRK_HOST_CONTROL_TRAIL_SESSION;
        assert.match(recordedSession, /^[0-9a-f]{32}$/);
        await exercise('Read the named session and its recording limit', {
            choices: ['Read activity from a recorded session', 'Recorded session 1'],
        }, () => run('workbench'), record => {
            const summary = record.states.at(-1).summary;
            assert.deepEqual(summary.tables[0].rows.map(row => row.slice(2)), [
                ['Command started', 'Command text is unavailable.'], ['Command finished', 'Command completed successfully.'],
            ]);
            assert.deepEqual(summary.tables.find(table => table.label === 'Coverage notices').rows, [
                ['Recording reached its size limit.', '2 · individual details were not recorded'],
            ]);
            assert.ok(!JSON.stringify(summary).includes(recordedSession));
        });
        await exercise('Verify each native hook home before connecting agents', {}, async () => {
            interaction.hookHomes = [];
            for (const [name, home, filename] of [
                ['claude', 'CLAUDE_CONFIG_DIR', 'settings.json'],
                ['codex', 'CODEX_HOME', 'hooks.json'],
                ['copilot', 'COPILOT_HOME', 'settings.json'],
            ]) {
                const reply = await airing.oneShotJson(['agents', 'hooks', 'status', '--client', name, '--development']);
                const expected = join(environment[home], filename);
                assert.ok(reply.file === expected, 'The native hook home did not resolve to the fixture directory.');
                await assert.rejects(stat(expected), { code: 'ENOENT' });
                interaction.hookHomes.push(name);
            }
        }, record => assert.deepEqual(record.hookHomes, ['claude', 'codex', 'copilot']));
        assert.ok(cases.at(-1).pass, 'Native hook home verification failed. Agent connections were not attempted.');
        const settings = new Map();
        const pointer = JSON.parse(await readFile(join(serviceRoot, 'install-pointer', 'current.json'), 'utf8'));
        assert.match(pointer.install_id, /^[a-f0-9]{32}$/);
        const extension = Object.assign(Object.create(SplitExtension.prototype), {
            airkctl: { ...airing, installation: { pointer }, state: { kind: 'ready', capabilities: session.hello.capabilities } },
            context: { workspaceState: {
                get: key => settings.get(key), update: async (key, value) => { settings.set(key, value); },
            } },
            definitions: { fire() {} }, output: { appendLine() {} },
            notify: (_kind, message) => interaction.notification = message,
            agentReport: (_kind, title, summary, value) => { interaction.agentReport = { title, summary, value }; },
        });
        // Existing config mutations require a real reviewed Git/npm project for the recovery copy.
        const agentWorkspace = join(serviceRoot, 'tmp', 'agent-config-workspace');
        await mkdir(agentWorkspace);
        const git = process.env.AIRK_HOST_CONTROL_GIT;
        assert.ok(git && isAbsolute(git), 'Supply an absolute Git executable for the private agent workspace.');
        const gitRun = async args => {
            const result = await spawnBounded(git, ['--no-optional-locks', '-c', 'core.fsmonitor=false', ...args], {
                cwd: agentWorkspace, env: environment, timeoutMs: 5000, maxStdout: 32 * 1024, maxStderr: 32 * 1024,
            });
            assert.equal(result.exitCode, 0, result.stderr.toString('utf8'));
        };
        await gitRun(['init', '--quiet', '--template=']);
        const excludes = join(agentWorkspace, 'empty-excludes');
        await writeFile(excludes, '', { flag: 'wx' });
        await gitRun(['config', 'core.excludesFile', excludes]);
        await writeFile(join(agentWorkspace, '.gitignore'), '.airk/\n', { flag: 'wx' });
        await writeFile(join(agentWorkspace, 'package.json'), JSON.stringify({ name: 'airk-agent-host-fixture', version: '0.0.0',
            packageManager: 'npm@11.12.1', files: ['payload'], main: 'payload/main.js' }), { flag: 'wx' });
        await mkdir(join(agentWorkspace, 'payload'));
        await writeFile(join(agentWorkspace, 'payload/main.js'), '// Fictional package payload\n', { flag: 'wx' });
        stub.workspace.workspaceFolders[1].uri.fsPath = agentWorkspace;
        const config = join(agentWorkspace, '.codex', 'config.toml');
        await exercise('Connect Codex in the selected folder', { choices: ['Coastal Atlas', 'Codex'] }, () => extension.connectAgent(), async record => {
            assert.match(record.notification, /Codex is configured for/);
            assert.match(await readFile(config, 'utf8'), /\[mcp_servers\.airk\]/);
            await assert.rejects(stat(join(dirname(workspace), '.codex', 'config.toml')), { code: 'ENOENT' });
        });
        await exercise('Enable and disable the Copilot endpoint', { choices: ['Make AIRK available to Copilot',
            'Disable the AIRK connection for Copilot'] }, async () => {
            await extension.manageVscodeMcp();
            interaction.definitions = await extension.provideDefinitions();
            await extension.manageVscodeMcp();
            assert.deepEqual(await extension.provideDefinitions(), []);
        }, record => {
            assert.equal(record.definitions.length, 1);
            assert.equal(record.definitions[0].uri.hostname, '127.0.0.1');
            assert.equal(record.definitions[0].headers['X-AIRK-Response-Mode'], 'terse');
        });
        const fresh = await readFile(config, 'utf8');
        const endpoint = fresh.match(/http:\/\/127\.0\.0\.1:\d+\/mcp/);
        assert.ok(endpoint, 'Connect produced an ordinary private service endpoint.');
        const retired = '\n[mcp_servers.airk-retired]\ncommand = "airk"\n';
        const stale = fresh.replace(endpoint[0], 'http://127.0.0.1:1/mcp') + retired;
        await writeFile(config, stale);
        await exercise('Cancel agent repair', {}, () => extension.reconnectAgents(), async record => {
            assert.ok(record.prompts.some(prompt => prompt.options?.message === 'Repair agent connections?'));
            assert.equal(await readFile(config, 'utf8'), stale);
        });
        await exercise('Repair but keep the retired agent entry', { notices: ['Repair connections', 'Keep entries'] },
            () => extension.reconnectAgents(), async record => {
                assert.match(record.agentReport.summary.status, /Repaired 1 agent connection \(Codex\)/);
                assert.match(record.agentReport.summary.status, /retired connections are still in place/);
                const configText = await readFile(config, 'utf8');
                assert.ok(configText.includes(endpoint[0]));
                assert.ok(configText.includes(retired));
            });
        await exercise('Remove the reviewed retired agent entry', { notices: ['Remove entries'] }, () => extension.reconnectAgents(), async record => {
            assert.match(record.agentReport.summary.status, /Removed 1 retired connection/);
            const configText = await readFile(config, 'utf8');
            assert.ok(configText.includes(endpoint[0]));
            assert.doesNotMatch(configText, /airk-retired/);
        });
        const different = retired.replace('"airk"', '"another-tool"');
        await writeFile(config, fresh + retired);
        await exercise('Report a real retired entry that changed before removal', {
            notices: ['Remove entries'],
            async onWarning(message) {
                if (message === 'Remove retired agent connections?') await writeFile(config, fresh + different);
            },
        }, async () => {
            await assert.rejects(extension.reconnectAgents(), /review is incomplete/i);
        }, async (record, calls) => {
            const followup = record.agentReport.summary.tables.find(table => table.label === 'Follow-up checks');
            assert.deepEqual(followup.rows, [['airk-retired', config, 'Entry changed before removal',
                'Open Agents to review this configuration, then reconnect if needed.']]);
            assert.equal(calls.filter(call => call.request.includes('remove')).length, 0);
            assert.match(await readFile(config, 'utf8'), /another-tool/);
        });
        if (process.env.AIRK_HOST_TERMINAL_CONTROLS === '1') {
            const python = process.env.AIRK_TEST_UI_PYTHON;
            assert.ok(python && isAbsolute(python));
            const path = join(dirname(evidence), 'terminal-controls.json');
            const script = 'scripts/ui-review/host-console-controls.py';
            const terminal = await spawnBounded(python, ['-B', script, client, control, workspace, project, index, recordedSession, path], {
                env: environment, cwd: process.cwd(), timeoutMs: 220_000, maxStdout: 32 * 1024, maxStderr: 128 * 1024,
            });
            assert.equal(terminal.exitCode, 0, terminal.stderr.toString('utf8'));
            console.log('Win32 console control receipt: ' + path);
            if (process.env.AIRK_HOST_CONSOLE_CAPTURE_RECEIPTS === '1') {
                const captures = join(dirname(evidence), 'console-captures');
                await mkdir(captures);
                const result = await spawnBounded(python, ['-B', 'scripts/ui-review/host-console-capture.py',
                    client, control, workspace, project, index, recordedSession, captures], {
                    env: environment, cwd: process.cwd(), timeoutMs: 200_000, maxStdout: 32 * 1024, maxStderr: 128 * 1024,
                });
                assert.equal(result.exitCode, 0, result.stderr.toString('utf8'));
                console.log('Private console screenshots: ' + captures);
            }
        }
    } finally {
        session.dispose();
        await Promise.all(children);
        const agentHomes = Object.fromEntries(['CODEX_HOME', 'COPILOT_HOME', 'CLAUDE_CONFIG_DIR', 'HOME', 'USERPROFILE']
            .map(key => [key, environment[key]]));
        await writeFile(evidence, JSON.stringify({ started, finished: new Date().toISOString(), serviceRoot,
            workspace, project, client, agentHomes, sessionEvents, requests, cases }, null, 2) + '\n', { flag: 'wx' });
    }
    const failures = cases.filter(record => !record.pass);
    assert.equal(failures.length, 0, failures.map(record => record.name + '\n' + record.failure).join('\n'));
    console.log(cases.length + ' compiled host control cases passed against private I4 service.');
}
