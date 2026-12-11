// SPDX-License-Identifier: Apache-2.0
const path = require('node:path');
const vscode = require('vscode');
const { publishMailbox, readMailbox } = require('../../editor-mailbox.cjs');
const { watch } = require('node:fs');

const extensionId = 'iokaio.airk';
const commands = new Set([
    'workbench.view.extension.airk', 'airk.checkAgain', 'airk.management2.workspace',
    'airk.workbench2.open', 'airk.workbench2.searchSelection',
    'airk.workbench2.exportRecords', 'airk.workbench2.runRecordRequest',
    'airk.management2.help', 'airk.management2.indexes', 'airk.management2.scoring',
    'airk.management2.service', 'airk.management2.jobs', 'airk.downloadService',
]);

function editorLocation() {
    const editor = vscode.window.activeTextEditor;
    return editor && { path: editor.document.uri.fsPath, line: editor.selection.active.line + 1,
        selection: editor.document.getText(editor.selection) };
}

function observeEmptyRelease(extension) {
    if (process.env.AIRK_INTEGRATED_EMPTY_BOOTSTRAP !== '1') return undefined;
    if (!process.env.AIRK_TEST_INSTALL_HOME || extension.isActive) {
        throw Error('Offline bootstrap observation must precede activation in the isolated Test extension');
    }
    const trace = { releaseRequests: [], manualUrls: [], outcome: null };
    const fetch = globalThis.fetch;
    const open = vscode.env.openExternal;
    const create = vscode.window.createOutputChannel;
    // Security review: this interception lives in the external test driver. It
    // never installs or executes bytes and is unavailable to shipping activation.
    vscode.env.openExternal = async uri => {
        if (uri.toString() !== 'https://airk.ioka.io/index.html') return await open(uri);
        trace.manualUrls.push(uri.toString());
        return true;
    };
    vscode.window.createOutputChannel = (name, ...args) => {
        const output = create(name, ...args);
        if (name !== 'AIRK') return output;
        const append = output.appendLine.bind(output);
        output.appendLine = line => {
            const prefix = 'AIRK installation: ';
            if (line.startsWith(prefix)) trace.outcome = JSON.parse(line.slice(prefix.length));
            return append(line);
        };
        return output;
    };
    globalThis.fetch = async (input, options = {}) => {
        const agent = new Headers(options.headers).get('User-Agent');
        if (agent !== 'AIRK-VSCode-bootstrap') return await fetch(input, options);
        const url = String(input);
        trace.releaseRequests.push(url);
        if (url === 'https://api.github.com/repos/iokaio/airk/releases?per_page=20&page=1') {
            return new Response('[]', { headers: { 'Content-Type': 'application/json' } });
        }
        throw Error('The offline bootstrap fixture denies every non-catalog request');
    };
    return { trace, restore() { globalThis.fetch = fetch; vscode.env.openExternal = open; vscode.window.createOutputChannel = create; } };
}

async function execute(request, extension, api, bootstrap) {
    switch (request.action) {
        case 'command':
            if (!commands.has(request.id)) throw Error('Unexpected suite command: ' + request.id);
            return await vscode.commands.executeCommand(request.id, ...(request.args ?? []));
        case 'extension':
            await api.whenReady();
            return { id: extension.id, version: extension.packageJSON.version,
                path: extension.extensionPath, pid: process.pid, folders: vscode.workspace.workspaceFolders?.map(folder => folder.uri.fsPath) ?? [] };
        case 'workbenchTabs':
            return vscode.window.tabGroups.all.flatMap(group => group.tabs)
                .filter(tab => tab.input instanceof vscode.TabInputWebview && tab.input.viewType.endsWith('airk.workbench2'))
                .map(tab => ({ active: tab.isActive, title: tab.label }));
        case 'editor':
            return editorLocation();
        case 'fixtureInstallVerification': {
            const home = process.env.AIRK_TEST_INSTALL_HOME;
            if (!home || !path.isAbsolute(home) || vscode.env.remoteName || process.platform !== 'win32') {
                throw Error('The verification control requires the isolated Windows installation fixture');
            }
            const { AirkctlVerifier, systemVerifyHost } = require(path.join(extension.extensionPath, 'out', 'airkctl', 'verify.js'));
            const result = await new AirkctlVerifier({ ...systemVerifyHost(false), home }).verify();
            return { state: result.state, code: result.code };
        }
        case 'recordInput': {
            if (typeof request.file !== 'string' || !/^[a-z]+(?:-[a-z0-9]+)*-request\.json$/.test(request.file)) {
                throw Error('Expected a named Records request in the private suite mailbox');
            }
            const file = path.join(process.env.AIRK_INTEGRATED_MAILBOX, request.file);
            const document = await vscode.workspace.openTextDocument(vscode.Uri.file(file));
            await vscode.window.showTextDocument(document);
            return;
        }
        case 'recordReply': {
            const document = vscode.window.activeTextEditor?.document;
            if (!document?.isUntitled || document.languageId !== 'json') throw Error('Expected an untitled JSON Records reply');
            const reply = JSON.parse(document.getText());
            await vscode.commands.executeCommand('workbench.action.revertAndCloseActiveEditor');
            return reply;
        }
        case 'bootstrap':
            if (!bootstrap) throw Error('Offline bootstrap trace is available only in the empty-release case');
            return bootstrap.trace;
        case 'select': {
            const absolute = path.resolve(request.file);
            const root = vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;
            if (!root || path.relative(root, absolute).startsWith('..')) throw Error('Selection escapes the workspace');
            const document = await vscode.workspace.openTextDocument(vscode.Uri.file(absolute));
            const line = document.lineAt(request.line - 1).text;
            const column = line.indexOf(request.identifier);
            if (column < 0) throw Error('Reviewed identifier is absent on its fixture line');
            const editor = await vscode.window.showTextDocument(document);
            editor.selection = new vscode.Selection(request.line - 1, column, request.line - 1, column + request.identifier.length);
            return editorLocation();
        }
        default:
            throw Error('Unexpected suite driver action: ' + request.action);
    }
}

exports.activate = function activate() {
    if (process.env.AIRK_INTEGRATED_PERSISTENT_WINDOW !== '1') return;
    // An ordinary private window starts this driver on activation. On reload
    // the replacement extension host announces its own PID.
    void exports.run().catch(error => console.error(error)).finally(() =>
        vscode.commands.executeCommand('workbench.action.quit'));
};

exports.run = async function run() {
    const directory = process.env.AIRK_INTEGRATED_MAILBOX;
    if (!directory || !path.isAbsolute(directory)) throw Error('Private suite mailbox required');
    const extension = vscode.extensions.getExtension(extensionId);
    if (!extension) throw Error('The isolated AIRK VSIX is not installed');
    const bootstrap = observeEmptyRelease(extension);
    const api = await extension.activate();
    if (typeof api?.whenReady !== 'function') throw Error('The installed AIRK activation API does not expose readiness');
    await api.whenReady();
    // A replacement host starts after the previous host's last request. The parent
    // waits for ready before publishing the first request for this host.
    const entries = await require('node:fs/promises').readdir(directory);
    let previous = entries.reduce((latest, name) => {
        const match = /^request-(\d+)\.json$/.exec(name);
        return match ? Math.max(latest, Number(match[1])) : latest;
    }, 0);

    let wake;
    const observer = watch(directory, () => wake?.());
    try {
        await publishMailbox(path.join(directory, 'ready-' + process.pid + '.json'), { pid: process.pid });
        for (;;) {
            const request = await new Promise((resolve, reject) => {
                const timer = setTimeout(() => reject(Error('Suite request deadline expired')), 180_000);
                let reading = false;
                let changed = false;
                const file = path.join(directory, 'request-' + (previous + 1) + '.json');
                async function observe() {
                    changed = true;
                    if (reading) return;
                    reading = true;
                    try {
                        while (changed) {
                            changed = false;
                            const value = await readMailbox(file);
                            if (value) {
                                if (value.seq !== previous + 1) throw Error('editor_request_sequence_mismatch');
                                clearTimeout(timer);
                                resolve(value);
                                return;
                            }
                        }
                    } catch (error) {
                        clearTimeout(timer);
                        reject(error);
                    } finally {
                        reading = false;
                    }
                }
                wake = observe;
                void observe();
            });
            previous = request.seq;
            if (request.action === 'quit') return;
            if (request.action === 'reload') {
                await publishMailbox(path.join(directory, 'reply-' + request.seq + '.json'), { pid: process.pid, ok: true });
                await vscode.commands.executeCommand('workbench.action.reloadWindow');
                await new Promise((_, reject) => {
                    setTimeout(() => reject(Error('VS Code did not replace the test host after Reload Window')), 20_000);
                });
                return;
            }
            let reply;
            try {
                const value = await execute(request, extension, api, bootstrap);
                reply = { ok: true, value: value ?? null, pid: process.pid };
            } catch (error) {
                reply = { ok: false, code: error.code ?? null, error: String(error), pid: process.pid };
            }
            await publishMailbox(path.join(directory, 'reply-' + request.seq + '.json'), reply);
        }
    } finally {
        observer.close();
        bootstrap?.restore();
    }
};
