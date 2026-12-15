// SPDX-License-Identifier: Apache-2.0
// The first thing that a VS Code window still needs before its Workbench can search.
import type { AirkctlState } from './airkctl/states';
import { guidance } from './airkctl/status/guidance';
import type { ManagementSetupView } from './management/pageState';
import type { SetupFacts } from './setupReadiness';
import type { WindowStep } from './workbench/contracts';

export interface WindowFacts {
    readonly trusted: boolean;
    /** The folders that this window searches are known. */
    readonly searchable: boolean;
    readonly folder?: string;
}

export function windowStep(state: AirkctlState, setup: ManagementSetupView<SetupFacts>, window: WindowFacts): WindowStep | undefined {
    const folder = window.folder;
    if (!window.trusted) return { id: 'trust' };
    switch (state.kind) {
        case 'ready': break;
        case 'gated': return { id: state.reason === 'workspace_untrusted' ? 'trust' : 'native' };
        case 'checking': return { id: 'connecting' };
        case 'not_installed': return { id: 'install' };
        case 'stopped': return setup.starting ? { id: 'connecting' } : { id: 'start' };
        default: return { id: 'service', message: guidance(state).message };
    }
    const { indexCount, textReady, textFilesDone: done, textFilesTotal: total } = setup.facts;
    const unread = textReady === 'building' ? { id: 'indexing' as const, folder, ...(done !== undefined && total !== undefined ? { done, total } : {}) }
        : textReady === 'failed' ? { id: 'index-failed' as const, folder } : undefined;
    // Search works as soon as one folder can be read. A window with several folders says in its results which one is not ready.
    if (window.searchable) return indexCount === 1 ? unread : undefined;
    if (setup.folderOpen && indexCount === 0) return { id: 'index', folder };
    if (setup.folderOpen && unread) return unread;
    if (setup.folderOpen && indexCount === undefined && setup.checking) return { id: 'connecting' };
    return { id: 'folders', folder };
}

/** The command that takes the step. */
export const STEP_COMMANDS: { readonly [step in WindowStep['id']]?: string } = {
    trust: 'airk.manageWorkspaceTrust',
    native: 'airk.enableNativeExecution',
    install: 'airk.downloadService',
    start: 'airk.serviceStart',
    service: 'airk.management2.service',
    index: 'airk.setupAddFolder',
    indexing: 'airk.setupViewProgress',
    'index-failed': 'airk.setupViewProgress',
    folders: 'airk.management2.workspace',
};
