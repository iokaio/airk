// SPDX-License-Identifier: Apache-2.0
// A change to another project moves the window to a newer catalog revision with the same folders (decision 155).
import assert from 'node:assert/strict';
import Module from 'node:module';
import test from 'node:test';

const vscode = { workspace: { isTrusted: true, getConfiguration: () => ({ inspect: () => undefined, get: () => undefined }) },
    window: {}, EventEmitter: class { event = () => ({ dispose() {} }); fire() {} dispose() {} } };
const loader = Module as unknown as { _load: (name: string, ...args: unknown[]) => unknown };
const original = loader._load;
let saved: { folder: string; scope: unknown }[] = [];
loader._load = function (this: unknown, name: string, ...args: unknown[]) {
    const loaded = name === 'vscode' ? vscode : original.call(this, name, ...args) as object;
    return name.endsWith('/agents/index') ? { ...loaded, saveReviewedFolderDefault: async (_: unknown, folder: string, scope: unknown) => { saved.push({ folder, scope }); return true; } } : loaded;
};
const { ManagementNative } = require('../management/native') as typeof import('../management/native');
const { ManagementController } = require('../management/panel') as typeof import('../management/panel');
loader._load = original;

const namespace = '21'.repeat(16), project = `prj_${'22'.repeat(16)}`, index = `idx_${'23'.repeat(16)}`, binding = 'ab'.repeat(32);
const before = 'cd'.repeat(32), after = 'ce'.repeat(32);
const at = (revision: number) => ({ namespace, expected_catalog_revision: revision, project_ids: [project], index_ids: [index] });

test('an index opened from setup stays open after a change to another project', () => {
    const owner = { managementSelection: () => at(8), searchScopeSummary: () => ({ active: true, scopeIdentity: after }),
        searchScopeChoices: () => ({ namespace, revision: 8, indexes: [{ id: index, name: 'Field Notes', backing: { binding } }], projects: [] }),
        sameFolders: (identity: unknown) => identity === before || identity === after };
    const focused = (windowScope: object) => ManagementNative.prototype.focusedRegistration.call(
        { deps: { host: { trusted: () => true, windowScope } } } as never, { index, project, revision: 7, identity: before });
    assert.equal(focused(owner)?.binding, binding);
    assert.equal(focused({ ...owner, sameFolders: () => false }), undefined, 'other folders end it');
});

test('a reviewed agent default is saved after a change to another project, and not after another choice', async () => {
    for (const [now, state, calls] of [[at(8), 'saved', 1], [{ ...at(8), index_ids: [] }, 'changed', 0]] as const) {
        saved = [];
        const controller = { disposed: false, state: { screen: 'agents', agentDefaultOffer: { receipt: 'r1', state: 'available' } },
            agentDefaultReview: { receipt: 'r1', folder: 'C:\\Projects', install: 'i1', selection: at(7) },
            agentWritesAvailable: () => true, agentFolders: () => ['C:\\Projects'], airkctl: { installation: { pointer: { install_id: 'i1' } } },
            host: { windowScope: { managementSelection: () => now } }, sendAll() {} };
        await (ManagementController.prototype as unknown as { saveAgentDefault(receipt: string): Promise<void> }).saveAgentDefault.call(controller, 'r1');
        assert.equal(controller.state.agentDefaultOffer.state, state);
        assert.equal(saved.length, calls);
    }
});
