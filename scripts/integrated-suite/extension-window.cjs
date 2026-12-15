// SPDX-License-Identifier: Apache-2.0
const fs = require('node:fs/promises');
const { closeSync, openSync } = require('node:fs');
const path = require('node:path');
const net = require('node:net');
const { execFile, fork, spawn } = require('node:child_process');
const { promisify } = require('node:util');
const { editorUi, until, privateEditorEnvironment, privateClientEnvironment } = require('../editor-ui.cjs');
const { publishMailbox, readMailbox } = require('../editor-mailbox.cjs');

const { restrictedCase, trustArguments, checkBlockingDialog } = require('./unattended-editor.cjs');

const execute = promisify(execFile);
const driver = path.join(__dirname, 'extension-driver');
const appId = 'iokaio.airk';

class CaseError extends Error {
    constructor(kind, message) {
        super(message);
        this.kind = kind;
    }
}
function expect(condition, message) {
    if (!condition) throw new CaseError('product failure', message);
}
function requireInput(condition, message) {
    if (!condition) throw new CaseError('blocked', message);
}
function samePath(a, b) {
    return typeof a === 'string' && typeof b === 'string' &&
        path.normalize(a.replace(/^\\\\\?\\/, '')).toLowerCase() === path.normalize(b.replace(/^\\\\\?\\/, '')).toLowerCase();
}

async function availablePort() {
    const server = net.createServer();
    await new Promise((resolve, reject) => {
        server.once('error', reject);
        server.listen(0, '127.0.0.1', resolve);
    });
    const { port } = server.address();
    await new Promise(resolve => server.close(resolve));
    return port;
}

function windowsArgument(value) {
    // test-electron 2.5.2 calls spawn with shell:true on Windows.
    if (/[!%"&|<>^\r\n]/.test(value)) throw Error('Unsafe character in VS Code launch argument');
    return '"' + value + '"';
}

async function electron(config) {
    if (config.persistent) {
        // VS Code's --extensionTestsPath exits on Reload Window and rejects
        // modal dialogs. Use the same private driver in an ordinary window
        // for reload and for the real Records confirmation.
        await new Promise((resolve, reject) => {
            const child = spawn(config.editor, [...config.args,
                '--extensionDevelopmentPath=' + driver], { stdio: 'inherit' });
            child.once('error', reject);
            child.once('exit', (code, signal) => {
                if (code === 0) resolve();
                else reject(Error('Persistent private editor exited: ' + (code ?? signal)));
            });
        });
        return;
    }
    const { runTests } = require('@vscode/test-electron');
    await runTests({
        vscodeExecutablePath: config.editor,
        extensionDevelopmentPath: config.development.map(windowsArgument),
        extensionTestsPath: windowsArgument(path.join(driver, 'test.cjs')),
        reuseMachineInstall: true, // the caller passes all three private data paths
        launchArgs: config.args.map(windowsArgument),
    });
}

if (require.main === module) {
    electron(JSON.parse(process.argv[2])).catch(error => {
        console.error(error);
        process.exitCode = 1;
    });
}

function editorEnvironment(directory, extra = {}, outer = process.env) {
    const home = path.join(directory, 'home');
    const privateKeys = new Set([
        'HOME', 'USERPROFILE', 'HOMEDRIVE', 'HOMEPATH', 'CODEX_HOME', 'CLAUDE_CONFIG_DIR',
        'COPILOT_HOME', 'VSCODE_PORTABLE', 'XDG_CONFIG_HOME', 'APPDATA', 'LOCALAPPDATA',
    ]);
    const parent = privateEditorEnvironment(outer);
    for (const key of Object.keys(parent)) {
        if (privateKeys.has(key.toUpperCase())) delete parent[key];
    }
    const env = privateClientEnvironment(parent, home);
    env.COPILOT_HOME = path.join(home, '.copilot');
    for (const key of Object.keys(env)) {
        if (/^(AIRK_TEST_|AIRK_SERVICE_|AIRK_RUNTIME_|AIRK_EDITOR_|AIRK_INSTALL_|AIRK_INTEGRATED_)/i.test(key)) delete env[key];
    }
    return { ...env, AIRK_INTEGRATED_MAILBOX: directory, ...extra };
}

class EditorCase {
    constructor(input, id) {
        this.input = input;
        this.id = id;
        this.fixtureName = input.fixtureNames?.[id];
        this.directory = path.join(input.run, id);
        this.profile = path.join(this.directory, 'profile');
        this.extensions = path.join(this.directory, 'extensions');
        this.profileArgs = ['--user-data-dir', this.profile, '--extensions-dir', this.extensions,
            '--shared-data-dir', path.join(this.directory, 'shared')];
        this.commands = [];
        this.screenshots = [];
        this.sequence = 0;
        this.windows = 0;
    }

    async record(name, value) {
        await fs.writeFile(path.join(this.directory, name + '.json'), JSON.stringify(value, null, 2) + '\n', { flag: 'wx' });
        return path.join(this.directory, name + '.json');
    }

    async process(command, args, { cwd = this.directory, env, timeout = 45_000, allowFailure = false } = {}) {
        const index = this.commands.length + 1;
        const start = performance.now();
        const receipt = { command, args, cwd };
        this.commands.push(receipt);
        try {
            const result = await execute(command, args, { cwd, env, timeout, windowsHide: true, maxBuffer: 16 * 1024 ** 2 });
            Object.assign(receipt, { code: 0, stdout: result.stdout, stderr: result.stderr });
        } catch (error) {
            Object.assign(receipt, { code: error.code ?? null, signal: error.signal ?? null, stdout: error.stdout,
                stderr: error.stderr, error: String(error) });
            if (!allowFailure) throw Error(path.basename(command) + ' failed: ' + (error.stderr || error.message));
        } finally {
            receipt.elapsed_ms = Math.round(performance.now() - start);
            await this.record('command-' + index, receipt);
        }
        return receipt;
    }

    async cli(args, options = {}) {
        if (this.id === '13.20' && args.includes('agents')) {
            options = { ...options, env: editorEnvironment(this.directory) };
        }
        const result = await this.process(this.input.airk, [...args, '--output', 'json'], options);
        return JSON.parse(result.stdout || result.stderr);
    }

    async code(args, extra = {}) {
        return await this.process(this.input.editor, [this.input.editorCli, ...this.profileArgs, ...trustArguments(this.id === restrictedCase), ...args],
            { env: editorEnvironment(this.directory, { ELECTRON_RUN_AS_NODE: '1', ...extra }) });
    }

    async install(archive = this.input.vsix, candidate = this.input.candidate) {
        await this.code(['--install-extension', archive, '--force']);
        const listing = await this.code(['--list-extensions', '--show-versions']);
        expect(listing.stdout.split(/\r?\n/).includes(appId + '@' + candidate.version),
            'VS Code extension listing differs from the installed VSIX version');
        const entries = await fs.readdir(this.extensions, { withFileTypes: true });
        const entry = entries.find(file => file.isDirectory() && file.name.toLowerCase() === appId + '-' + candidate.version.toLowerCase());
        requireInput(entry, 'VS Code extension folder could not be identified');
        return path.join(this.extensions, entry.name);
    }

    async open(workspace, installed, { fixtureHome, extraPath, persistent = false, installedOnly = false, peerWorkspace } = {}) {
        this.installedOnly = installedOnly;
        const port = await availablePort();
        const args = [...(workspace ? [workspace] : []), ...this.profileArgs, '--new-window',
            '--disable-extension', 'vscode.git', '--disable-telemetry',
            ...trustArguments(this.id === restrictedCase),
            '--remote-debugging-address=127.0.0.1', '--remote-debugging-port=' + port];
        const development = fixtureHome ? [driver, installed] : [driver];
        const launch = { editor: this.input.editor, args, development, persistent };
        const index = ++this.windows;
        this.commands.push({ command: installedOnly ? 'VS Code private installed extension' :
            persistent ? 'VS Code private ordinary window' : '@vscode/test-electron runTests', ...launch });
        const file = path.join(this.directory, 'window-' + index + '.log');
        const log = openSync(file, 'wx');
        try {
            const env = editorEnvironment(this.directory, {
                ...(fixtureHome ? { AIRK_TEST_INSTALL_HOME: fixtureHome } : {}),
                ...(persistent ? { AIRK_INTEGRATED_PERSISTENT_WINDOW: '1' } : {}),
                ...(peerWorkspace && this.id === '13.16' ? {
                    AIRK_INTEGRATED_PEER_WORKSPACE: peerWorkspace,
                    AIRK_INTEGRATED_PEER_MAILBOX: path.join(this.directory,'peer'),
                } : {}),
                ...(this.id === '12.4' ? { AIRK_INTEGRATED_EMPTY_BOOTSTRAP: '1' } : {}),
                ...(extraPath ? { PATH: extraPath + path.delimiter + process.env.PATH } : {}),
            });
            this.child = installedOnly
                ? spawn(launch.editor, args, { env, stdio: ['ignore', log, log], windowsHide: true })
                : fork(__filename, [JSON.stringify(launch)], { env, stdio: ['ignore', log, log, 'ipc'] });
        } finally {
            closeSync(log);
        }
        this.exited = new Promise(resolve => {
            this.child.once('exit', (code, signal) => resolve({ code, signal }));
            this.child.once('error', error => resolve({ error: String(error) }));
        });
        this.ui = await editorUi(port, Date.now() + 180_000);
        await this.ui.until(async () => {
            const renderer = await this.ui.workbench('document.readyState === "complete"');
            if (!renderer?.value) return false;
            await checkBlockingDialog(this.ui, 'editor startup');
            return true;
        }, 'private editor startup', 30_000);
        if (installedOnly) return;
        const ready = await this.waitReady(this.driverPid);
        this.driverPid = ready.pid;
        const value = await this.request('extension');
        requireInput(path.relative(installed, value.path) === '', 'Activated AIRK did not come from the installed VSIX directory');
        return value;
    }

    async waitReady(previous) {
        const ready = until(async () => {
            await checkBlockingDialog(this.ui, 'extension activation');
            const entries = await fs.readdir(this.directory);
            const name = entries.find(entry => {
                const found = /^ready-(\d+)\.json$/.exec(entry);
                return found && Number(found[1]) !== previous && !this.seenPids?.has(Number(found[1]));
            });
            return name && await readMailbox(path.join(this.directory, name));
        }, 'editor test API handshake', 30_000);
        const value = await Promise.race([ready, this.exited.then(result => {
            throw Error('VS Code test host exited before the driver handshake: ' + JSON.stringify(result));
        })]);
        (this.seenPids ??= new Set()).add(value.pid);
        return value;
    }

    async request(action, fields = {}) {
        const seq = ++this.sequence;
        const request = { action, ...fields, seq };
        this.commands.push({ command: 'VS Code test driver', ...request });
        await publishMailbox(path.join(this.directory, 'request-' + seq + '.json'), request);
        if (action === 'quit') return;
        const result = await Promise.race([
            until(() => readMailbox(path.join(this.directory, 'reply-' + seq + '.json')), action, 60_000),
            this.exited.then(value => { throw Error('Editor exited before replying: ' + JSON.stringify(value)); }),
        ]);
        if (!result.ok) throw new CaseError('product failure', result.error + (result.code ? ' (' + result.code + ')' : ''));
        return result.value;
    }

    command(id, ...args) {
        return this.request('command', { id, args });
    }

    async reload() {
        await this.request('reload');
        const ready = await this.waitReady(this.driverPid);
        this.driverPid = ready.pid;
        return await this.request('extension');
    }

    async takeScreenshot(label) {
        const page = await this.ui.until(() => this.ui.workbench('document.title'), 'isolated VS Code renderer', 4000);
        const image = await page.client.call('Page.captureScreenshot', { format: 'png' });
        const name = label + '.png';
        await fs.writeFile(path.join(this.directory, name), Buffer.from(image.data, 'base64'), { flag: 'wx' });
        this.screenshots.push(name);
    }

    async close() {
        if (!this.child) return;
        const child = this.child;
        let result;
        try {
            if (this.installedOnly) {
                const renderer = await this.ui?.workbench('document.title');
                // Shutdown can disconnect CDP before acknowledging the request.
                await renderer?.client.call('Browser.close').catch(() => {});
            } else {
                await this.request('quit');
            }
            let timer;
            try {
                result = await Promise.race([this.exited, new Promise(resolve => { timer = setTimeout(resolve, 8000); })]);
            } finally {
                clearTimeout(timer);
            }
            if (!result && child.pid) {
                await this.process('taskkill.exe', ['/PID', String(child.pid), '/T', '/F'], { timeout: 10_000, allowFailure: true });
                throw Error('VS Code did not close the isolated test window cleanly');
            }
            if (result?.code !== 0) throw Error('VS Code test host exited unsuccessfully: ' + JSON.stringify(result));
        } finally {
            this.ui?.close();
            this.child = undefined;
        }
    }
}

module.exports = { EditorCase, CaseError, expect, requireInput, samePath, editorEnvironment };
