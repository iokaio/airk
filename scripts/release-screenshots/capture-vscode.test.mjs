// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { assertCleanFrame } from './capture-vscode.mjs';

test('the editor screenshot guard rejects a notification and an Extension Development Host', () => {
  const title = 'payout - Visual Studio Code';
  assert.doesNotThrow(() => assertCleanFrame({ title, toasts: 0 }, 'Payout Workbench'));
  assert.throws(() => assertCleanFrame({ title, toasts: 1 }, 'Payout Workbench'), /notification.*Capture refused/);
  assert.throws(() => assertCleanFrame({ title: '[Extension Development Host] payout', toasts: 0 }, ''), /Extension Development Host.*Capture refused/);
  assert.throws(() => assertCleanFrame({ title, toasts: 0 }, '[Extension Development Host] payout'), /Capture refused/);
  assert.throws(() => assertCleanFrame(undefined, ''), /could not be read/);
});
