// SPDX-License-Identifier: Apache-2.0
// Compare the installed libtest fixture's positive controls with the shipping executable.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFile, realpath } from 'node:fs/promises';
import path from 'node:path';

const [debugPath, releasePath] = process.argv.slice(2);
assert.ok(debugPath && releasePath && process.argv.length === 4, 'Expected a debug libtest and a release airk executable');
const [debug, release] = await Promise.all([realpath(debugPath), realpath(releasePath)]);
assert.match(path.basename(debug), /^airkctl-[0-9a-f]+\.exe$/i);
assert.equal(path.basename(release).toLowerCase(), 'airk.exe');
assert.equal(path.basename(path.dirname(release)).toLowerCase(), 'release');
const markers = [
  'pinned_editor_recording_session',
  'AIRK_TEST_UI_EDITOR_RECORDING',
  'editor recording requires its pinned I4 helper and state',
  'editor recording launcher must be the pinned I4 helper',
  'editor recording needs one launcher for both pipes',
  'editor recording requires a disposable state under test TEMP',
  'unverified editor recording fixture',
  'editor recording launcher has a different owner',
  'editor recording launcher is not the parent',
  'editor recording launcher is unavailable',
  'installed editor recording owner failed',
  'installed editor session stopped with',
  'Workbench editor review',
  'AIRK_TEST_UI_EDITOR_CONTROL',
];
const inspect = async (file, expected) => {
  const bytes = await readFile(file);
  for (const marker of markers) {
    const present = ['utf8', 'utf16le'].some(encoding => bytes.includes(Buffer.from(marker, encoding)));
    assert.equal(present, expected, 'Unexpected recording fixture marker in ' + path.basename(file) + ' (' + marker + ')');
  }
  return createHash('sha256').update(bytes).digest('hex');
};
console.log('Debug positive controls', await inspect(debug, true));
console.log('Release fixture entry point and markers absent', await inspect(release, false));
