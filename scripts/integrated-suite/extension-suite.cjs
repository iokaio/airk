// SPDX-License-Identifier: Apache-2.0
const fs = require('node:fs/promises');
const path = require('node:path');
const { execFile } = require('node:child_process');
const { createHash } = require('node:crypto');
const { promisify } = require('node:util');
const { EditorCase, CaseError, requireInput, samePath } = require('./extension-window.cjs');
const { cases } = require('./extension-cases.cjs');
const { catalogIndexes, retireFixtureIndex } = require('./extension-fixture.cjs');

const { trustSettings, restrictedCase, checkBlockingDialog } = require('./unattended-editor.cjs');

const execute = promisify(execFile);
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
const installMoreThanOnce = new Set(['12.6', '12.8']);

async function optionalRead(file) {
    try {
        return await fs.readFile(file, 'utf8');
    } catch (error) {
        if (error.code !== 'ENOENT') throw error;
        return null;
    }
}
async function write(file, value) {
    await fs.writeFile(file, JSON.stringify(value, null, 2) + '\n', { flag: 'wx' });
}
async function native(input, args, cwd = input.run) {
    const { stdout } = await execute(input.airk, [...args, '--output', 'json'], { cwd, timeout: 45_000, windowsHide: true });
    return JSON.parse(stdout);
}
async function archive(file, digest, predecessor = false) {
    const { stdout } = await execute('python', ['-B', path.join(__dirname, 'extension-inventory.py'), file, digest,
        ...(predecessor ? ['--predecessor'] : [])], {
        windowsHide: true, timeout: 25_000,
    });
    return JSON.parse(stdout);
}
function verifyVersionPair(input) {
    const candidate = input.candidate.version;
    const installed = input.version.version;
    input.versionSkew = candidate !== installed;
    requireInput(!input.versionSkew || input.allowVersionSkew === true,
        'Candidate VSIX ' + candidate + ' differs from installed AIRK ' + installed +
        '. Supply a matching VSIX or explicitly set -AllowVersionSkew.');
}

function verifyUpgradePair(input) {
    requireInput(input.previous, 'Case 12.6 requires -PreviousVsix and -PreviousVsixSha256');
    const schema = 'airk-install-record/2';
    requireInput(input.installRecordSchema === schema &&
        input.previous.installRecordSchema === schema && input.candidate.installRecordSchema === schema,
        'Case 12.6 requires the installed record and both packaged VSIX decoders to use ' + schema);
    const parse = version => {
        requireInput(typeof version === 'string' && /^\d+\.\d+\.\d+$/.test(version), 'Expected numeric candidate versions for 12.6');
        return version.split('.').map(Number);
    };
    const previous = parse(input.previous.version);
    const candidate = parse(input.candidate.version);
    const differing = previous.findIndex((part, i) => part !== candidate[i]);
    requireInput(differing !== -1 && previous[differing] < candidate[differing],
        'Case 12.6 requires an older previous candidate VSIX');
}

const EDITOR_SETTINGS = Object.freeze({
    'airk.mcp.registrationEnabled': false,
    'airk.runtime.nativeExecution': true,
    'extensions.autoCheckUpdates': false,
    'extensions.autoUpdate': false,
    'chat.disableAIFeatures': true,
    'telemetry.telemetryLevel': 'off',
    'update.mode': 'none',
    'window.restoreWindows': 'none',
    'window.dialogStyle': 'custom',
    'workbench.startupEditor': 'none',
    'workbench.enableExperiments': false,
    ...trustSettings(),
});

async function resolveEditor(input) {
    require('@vscode/test-electron');
    const directory = path.dirname(input.editor);
    const launcher = await fs.readFile(path.join(directory, 'bin', 'code.cmd'), 'utf8');
    const match = /"%~dp0\.\.\\([0-9a-f]+\\)?resources\\app\\out\\cli\.js"/i.exec(launcher);
    requireInput(match, 'The selected Code.exe did not provide a recognized Windows CLI launcher');
    input.editorCli = await fs.realpath(path.join(directory, match[1] ?? '', 'resources/app/out/cli.js'));
    requireInput(!path.relative(directory, input.editorCli).startsWith('..'), 'VS Code CLI resolves outside the selected editor installation');
    input.candidate = await archive(input.vsix, input.vsixSha256);
}

async function preflight(input) {
    await resolveEditor(input);
    if (input.cases.includes('12.6') && input.previousVsix) input.previous = await archive(input.previousVsix, input.previousVsixSha256, true);
    input.pointerBefore = await optionalRead(input.pointer);
    if (input.allowServiceRemoval) {
        requireInput(!input.pointerBefore, 'The no-service check requires an already empty disposable installation');
        return;
    }
    requireInput(input.pointerBefore, 'Installed AIRK pointer is absent');
    const pointer = JSON.parse(input.pointerBefore);
    const program = await fs.realpath(pointer.program);
    const cli = await fs.realpath(input.airk);
    const record = await fs.readFile(path.join(program, 'install-record.json'));
    requireInput(pointer.schema === 'airk-install-pointer/1' && pointer.record === 'install-record.json' &&
        hash(record) === pointer.record_sha256 && samePath(cli, path.join(program, 'bin', 'airk.exe')),
        'CLI or install record differs from its verified account pointer');
    requireInput(pointer.install_id === input.disposableInstallId, "disposable_install_id_mismatch");
    input.installId = pointer.install_id;
    input.installRecordSchema = JSON.parse(record).schema;
    input.version = await native(input, ['version']);
    input.health = await native(input, ['service', 'health']);
    requireInput(input.version.installation?.install_id === input.installId &&
        input.version.installation?.pair === 'exact' && input.version.version === pointer.version &&
        input.version.executable_sha256 === hash(await fs.readFile(cli)) &&
        input.health.observation?.version === input.version.version &&
        input.health.observation?.user === input.identity.UserSid,
        'Installed CLI and healthy service failed version, user or installation-ID binding');
    if (input.expectedServiceVersion) {
        requireInput(input.version.version === input.expectedServiceVersion, 'Installed AIRK differs from -ExpectedServiceVersion');
    }
    verifyVersionPair(input);
    const catalog = await native(input, ['library', 'list', '--all']);
    input.indexes = catalogIndexes(catalog, input.health.observation.catalog_clock.namespace)
        .filter(index => index.source_import === 'complete' && index.tombstone === false);
    input.index = input.indexes.find(index => samePath(index.backing?.root, input.munarium));
    input.queries = JSON.parse(await fs.readFile(path.join(__dirname, 'munarium-queries.json'), 'utf8'));
}

async function runCase(input, id, preflightIssue) {
    const started = performance.now();
    const c = new EditorCase(input, id);
    const receipt = { id, commands: c.commands, screenshots: c.screenshots };
    try {
        if (id === '12.4' && !input.allowServiceRemoval) throw new CaseError('missing input', 'empty_slot_transition_required');
        if (preflightIssue) throw preflightIssue;
        if (id === '12.6') verifyUpgradePair(input);
        if (id.startsWith('13.') && !['13.6', '13.11', '13.16', '13.17', '13.19', '13.20', restrictedCase].includes(id)) requireInput(input.index, 'Munarium has no ready index on the installed service');
        await write(path.join(c.profile, 'User', 'settings.json'), {
            ...EDITOR_SETTINGS, ...trustSettings(id === restrictedCase), ...(['13.11','13.16'].includes(id) ? { 'files.simpleDialog.enable': true } : {}),
        });
        if (!installMoreThanOnce.has(id)) {
            c.installed = await c.install();
        } else if (id === '12.6' && input.previous) {
            c.installed = await c.install(input.previousVsix, input.previous);
        }
        await cases[id](c);
        receipt.result = 'pass';
    } catch (error) {
        receipt.result = error.kind ?? 'harness failure';
        receipt.detail = error.message;
        if (c.ui) {
            try { await checkBlockingDialog(c.ui, id); }
            catch (diagnostic) {
                if (diagnostic.code === 'editor_modal_blocked') {
                    receipt.code = diagnostic.code;
                    receipt.detail = diagnostic.message;
                }
            }
        }
        if (error.code) receipt.code ??= error.code;
        receipt.stack = error.stack;
        if (c.ui) {
            try {
                await c.takeScreenshot('failure');
            } catch (captureError) {
                receipt.screenshotError = String(captureError);
            }
        }
    } finally {
        try {
            if (c.ui) await c.record('renderer-evidence-' + c.windows, c.ui.diagnostics());
        } catch (error) {
            receipt.diagnosticsError = String(error);
            if (receipt.result === 'pass') receipt.result = 'harness failure';
        }
        try {
            await c.close();
            if (id === '13.1' || c.fixture) await retireFixtureIndex(c);
        } catch (error) {
            receipt.cleanupError = String(error);
            if (receipt.result === 'pass') receipt.result = 'harness failure';
        }
        receipt.elapsed_ms = Math.round(performance.now() - started);
        if (id !== '12.4' || input.allowServiceRemoval) await c.record('receipt', receipt);
        console.log(id + ' ' + receipt.result + ' (' + receipt.elapsed_ms + ' ms)' + (receipt.detail ? ' — ' + receipt.detail : ''));
    }
    return receipt;
}

async function main() {
    const input = JSON.parse(await fs.readFile(process.argv[2], 'utf8'));
    if (!Array.isArray(input.cases) || !input.cases.length) throw new CaseError('empty_case_selection','Select at least one editor case');
    let preflightIssue;
    try {
        await preflight(input);
    } catch (error) {
        preflightIssue = new CaseError(error.kind ?? 'harness failure', 'Preflight: ' + (error.stderr?.trim() || error.message));
    }
    await write(path.join(input.run, 'preflight.json'), {
        candidate: input.candidate, previous: input.previous, identity: input.identity, source: input.source,
        vsixSha256: input.vsixSha256, previousVsixSha256: input.previousVsixSha256,
        health: input.health, version: input.version, indexes: input.indexes, startFreeBytes: input.startFreeBytes,
        installRecordSchema: input.installRecordSchema, allowVersionSkew: input.allowVersionSkew, versionSkew: input.versionSkew,
        error: preflightIssue?.message,
    });
    const result = [];
    for (const id of input.cases) {
        if (!Object.hasOwn(cases, id)) throw Error('Unknown integrated case: ' + id);
        result.push(await runCase(input, id, preflightIssue));
    }
    let final;
    if (input.version) {
        try {
            final = { pointerUnchanged: input.pointerBefore === await optionalRead(input.pointer),
                health: await native(input, ['service', 'health']), version: await native(input, ['version']) };
        } catch (error) {
            final = { error: String(error) };
        }
    }
    const summary = { candidate: input.candidate?.version, service: input.version?.version, installId: input.installId,
        source: input.source, identity: input.identity, candidateSha256: input.vsixSha256,
        installedCliSha256: input.version?.executable_sha256,
        allowVersionSkew: input.allowVersionSkew, versionSkew: input.versionSkew, final, result };
    await write(path.join(input.run, 'summary.json'), summary);
    const lines = result.map(row => '| ' + row.id + ' | ' + row.result + ' | ' + row.elapsed_ms + ' | ' +
        (row.detail ?? '').replace(/[\r\n|]+/g, ' ') + ' | ' +
        (row.result === 'skipped' ? '' : '[receipt](' + row.id + '/receipt.json)') + ' |');
    const versions = 'VSIX ' + (summary.candidate ?? 'unavailable') + ' and installed AIRK ' + (summary.service ?? 'unavailable') +
        (summary.versionSkew ? (summary.allowVersionSkew ? ' (explicit version skew)' : ' (version mismatch refused)') : '') + '.\n\n';
    await fs.writeFile(path.join(input.run, 'summary.md'), '# VS Code integrated suite\n\n' + versions +
        '| Case | Result | Elapsed (ms) | Evidence | Receipt |\n| --- | --- | ---: | --- | --- |\n' + lines.join('\n') + '\n', { flag: 'wx' });
    if (!result.some(row => row.result === 'pass') || result.some(row => row.result !== 'pass') || final?.error || final?.pointerUnchanged === false) {
        process.exitCode = 1;
    }
}

if (require.main === module) {
    main().catch(error => {
        console.error(error);
        process.exitCode = 1;
    });
}

module.exports = { verifyUpgradePair, verifyVersionPair, resolveEditor, EDITOR_SETTINGS };
