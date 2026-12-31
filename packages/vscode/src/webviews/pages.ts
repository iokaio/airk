// SPDX-License-Identifier: Apache-2.0
// VS Code as the host of the shared Admin and Help pages.
import type { PageHost } from '../../../admin/src/pageHost';
import type { CallResult } from '../../../admin/src/api';
import { CALLS } from '../../../admin/src/operations';
import { act, ask } from './port';

export const copy = async (text: string): Promise<boolean> => await ask<boolean>({ kind: 'copy', text }) === true;
const agent = (operation: string) => async (body: object, signal?: AbortSignal): Promise<CallResult> =>
  await ask<CallResult>({ kind: 'agent-setup', operation, body }, signal) ?? { kind: 'no_session' };

export const editorPages: PageHost = {
  kind: 'editor',
  openWorkbench: opening => act({ kind: 'workbench', opening }),
  copy,
  openAgentFile: (client, signal) => ask<'opened' | 'missing'>({ kind: 'open-agent-file', client }, signal),
  workspaceFolders: async signal => {
    const found = await ask<unknown>({ kind: 'workspace-folders' }, signal);
    return Array.isArray(found) ? found.filter((path): path is string => typeof path === 'string') : null;
  },
  saveText: async (name, text) => await ask<boolean>({ kind: 'save', name, text }) === true,
  skills: {
    list: agent(CALLS.skillsList), preview: agent(CALLS.skillsPreview),
    apply: agent(CALLS.skillsApply), compare: agent(CALLS.skillsCompare),
  },
  agentSetup: {
    status: agent(CALLS.agentsStatus), config: agent(CALLS.agentsConfig), test: agent(CALLS.agentsTest),
    preview: agent(CALLS.agentsPreview), apply: agent(CALLS.agentsApply),
    startup: agent(CALLS.startup), startupSet: agent(CALLS.startupSet),
  },
};
