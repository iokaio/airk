// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { mkdir, mkdtemp, realpath } from 'node:fs/promises';
import { isAbsolute, join, relative, sep } from 'node:path';
import helpers from '../editor-ui.cjs';

const homes = ['HOME', 'USERPROFILE', 'COPILOT_HOME', 'CODEX_HOME', 'CLAUDE_CONFIG_DIR',
  'XDG_CONFIG_HOME', 'APPDATA', 'LOCALAPPDATA'];

export async function privateWorkbenchClientEnvironment(checkedRoot) {
  const scratch = await realpath(checkedRoot);
  const clientHome = await mkdtemp(join(scratch, 'workbench-peer-home-'));
  const parent = helpers.privateEditorEnvironment();
  for (const key of Object.keys(parent)) {
    if (homes.includes(key.toUpperCase())) delete parent[key];
  }
  const environment = helpers.privateClientEnvironment(parent, clientHome);
  environment.COPILOT_HOME = join(clientHome, '.copilot');
  for (const key of homes) {
    await mkdir(environment[key], { recursive: true });
    const contained = relative(scratch, await realpath(environment[key]));
    assert.ok(contained && contained !== '..' && !isAbsolute(contained) && !contained.startsWith('..' + sep),
      key + ' must resolve inside the checked private fixture');
  }
  return environment;
}
