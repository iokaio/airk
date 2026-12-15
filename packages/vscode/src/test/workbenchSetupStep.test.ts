// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { STEP_COMMANDS, windowStep } from '../workbenchSetupStep';
import type { AirkctlState } from '../airkctl/states';

const ready: AirkctlState = { kind: 'ready', version: '1.9.1', capabilities: [], disabled: [], signature: 'signed' };
const view = (facts: Record<string, unknown> = {}, changes: Record<string, unknown> = {}) =>
    ({ facts, folderOpen: true, checking: false, outdated: false, starting: false, ...changes }) as never;
const window = (changes: Record<string, unknown> = {}) => ({ trusted: true, searchable: false, folder: 'payments', ...changes });

// The SCR-03 drawing: "The page names the first missing step only. The order is: trusted, native execution,
// installed, running, a folder indexed, folders chosen for this window."
test('the Workbench names only the first missing step, in the order of the SCR-03 drawing', () => {
    const indexed = view({ indexCount: 1, textReady: 'ready' });
    assert.equal(windowStep({ kind: 'gated', reason: 'native_execution_disabled' }, indexed, window({ trusted: false }))?.id, 'trust',
        'trust comes before native execution');
    assert.equal(windowStep({ kind: 'not_installed', predecessor: false }, indexed, window({ trusted: false }))?.id, 'trust');
    assert.equal(windowStep({ kind: 'gated', reason: 'native_execution_disabled' }, indexed, window())?.id, 'native');
    assert.equal(windowStep({ kind: 'not_installed', predecessor: false }, indexed, window())?.id, 'install');
    assert.equal(windowStep({ kind: 'stopped', version: '1.9.1', explicitlyStopped: true }, view({ indexCount: 0 }), window())?.id, 'start',
        'running comes before a folder indexed');
    assert.equal(windowStep({ kind: 'stopped', version: '1.9.1', explicitlyStopped: true }, view({}, { starting: true }), window())?.id, 'connecting',
        'a service that is starting is not offered Start again');
    assert.deepEqual(windowStep(ready, view({ indexCount: 0 }), window()), { id: 'index', folder: 'payments' });
    assert.deepEqual(windowStep(ready, view({ indexCount: 1, textReady: 'building', textFilesDone: 312, textFilesTotal: 1040 }), window()),
        { id: 'indexing', folder: 'payments', done: 312, total: 1040 });
    assert.deepEqual(windowStep(ready, view({ indexCount: 1, textReady: 'failed' }), window()), { id: 'index-failed', folder: 'payments' });
    assert.deepEqual(windowStep(ready, indexed, window()), { id: 'folders', folder: 'payments' });
    assert.deepEqual(windowStep(ready, view({ indexCount: 0 }, { folderOpen: false }), window({ folder: undefined })), { id: 'folders', folder: undefined },
        'a window with no local folder is asked to choose folders');
    assert.equal(windowStep(ready, indexed, window({ searchable: true })), undefined, 'nothing is missing');
    assert.equal(windowStep(ready, view({ indexCount: 3, textReady: 'building' }), window({ searchable: true })), undefined,
        'with several folders, search works while one of them is indexed');
});

test('each step button runs the same command as its row in the AIRK side bar', () => {
    // The drawing names the buttons; the side bar rows (serviceExtension.ts, R3 to R8) already run these commands.
    assert.deepEqual({ ...STEP_COMMANDS }, {
        trust: 'airk.manageWorkspaceTrust',
        native: 'airk.enableNativeExecution',
        install: 'airk.downloadService',
        start: 'airk.serviceStart',
        service: 'airk.management2.service',
        index: 'airk.setupAddFolder',
        indexing: 'airk.setupViewProgress',
        'index-failed': 'airk.setupViewProgress',
        folders: 'airk.management2.workspace',
    });
    assert.equal(STEP_COMMANDS.connecting, undefined, 'Connecting has no button');
});
