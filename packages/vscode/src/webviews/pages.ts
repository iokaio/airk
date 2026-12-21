// SPDX-License-Identifier: Apache-2.0
// VS Code as the host of the shared Admin and Help pages.
import type { PageHost } from '../../../admin/src/pageHost';
import { act, ask } from './port';

export const copy = async (text: string): Promise<boolean> => await ask<boolean>({ kind: 'copy', text }) === true;
export const editorPages: PageHost = {
  kind: 'editor',
  openWorkbench: opening => act({ kind: 'workbench', opening }),
  copy,
  saveText: async (name, text) => await ask<boolean>({ kind: 'save', name, text }) === true,
  skills: null,
  openBrowser: () => act({ kind: 'browser' }),
};
