// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const require = createRequire(new URL('../../admin/package.json', import.meta.url));
const { build } = require('esbuild');
const input = fileURLToPath(new URL('../src/workbench/contextList.ts', import.meta.url));
const bundled = await build({ entryPoints: [input], bundle: true, write: false, format: 'esm', platform: 'node' });
const { CONTEXT_FULL, contextAction, contextList, contextSources, contextSummary, attachedItemBytes, contextScopeNotice } =
  await import('data:text/javascript;base64,' + Buffer.from(bundled.outputFiles[0].contents).toString('base64'));

const row = (key, rest = {}) => ({ key, removed: false, pinned: false, text: 'text of ' + key, ...rest });
const list = contextList({ key: item => item.key, removed: item => item.removed, pinned: item => item.pinned,
  mark: (item, change) => ({ ...item, ...change }) });
const rows = (prefix, count, rest) => Array.from({ length: count }, (_, at) => row(prefix + at, rest));
const keys = (items, removed) => items.filter(item => item.removed === removed).map(item => item.key);

test('128 active items are the limit and removed items do not use it', () => {
  const held = [...rows('a', 127), ...rows('r', 32, { removed: true })];
  const added = list.add(held, row('last'));
  assert.equal(added.outcome, 'added');
  assert.deepEqual(list.counts(added.items), { active: 128, removed: 32, pinned: 0 });
  const refused = list.add(added.items, row('one more'));
  assert.equal(refused.outcome, 'full');
  assert.equal(refused.items, added.items);
});

test('adding a held item merges the pin and never makes a second item', () => {
  const held = [row('a')];
  const pinned = list.add(held, row('a', { pinned: true, text: 'a newer read' }));
  assert.equal(pinned.outcome, 'present');
  assert.deepEqual(pinned.items, [row('a', { pinned: true })]);
  assert.deepEqual(list.add(pinned.items, row('a')).items, pinned.items, 'a later add does not unpin');
});

test('a removed item goes to the end of the restorable list and the oldest one is forgotten at 32', () => {
  const full = [...rows('a', 2), ...rows('r', 32, { removed: true })];
  const result = list.remove(full, 'a0');
  assert.equal(result.outcome, 'removed');
  assert.equal(result.forgotten.key, 'r0');
  assert.deepEqual(keys(result.items, false), ['a1']);
  assert.deepEqual(keys(result.items, true), [...rows('r', 32).slice(1).map(item => item.key), 'a0']);
  assert.equal(list.remove(result.items, 'a0').outcome, 'missing', 'an item is removed once');
});

test('restore returns the item with its text, and at the limit it changes neither list', () => {
  const held = [row('a'), row('gone', { removed: true, text: 'trimmed', pinned: true })];
  const restored = list.restore(held, 'gone');
  assert.equal(restored.outcome, 'restored');
  assert.deepEqual(restored.items, [row('a'), row('gone', { text: 'trimmed', pinned: true })]);
  const full = [...rows('a', 128), row('gone', { removed: true })];
  for (const refused of [list.restore(full, 'gone'), list.add(full, row('gone'))]) {
    assert.equal(refused.outcome, 'full');
    assert.equal(refused.items, full);
  }
  assert.equal(list.restore(full, 'a1').outcome, 'missing');
});

test('forget clears only the removed items', () => {
  const held = [...rows('a', 128), ...rows('r', 32, { removed: true })];
  const result = list.forget(held);
  assert.equal(result.forgotten, 32);
  assert.deepEqual(result.items, rows('a', 128));
});

test('the summaries count what is there', () => {
  assert.equal(contextSummary({ active: 2, removed: 0, pinned: 1 }), '2 in context · 0 removed · 1 pinned');
  assert.equal(contextSources(1, 1), '1 from search · 1 from a screen');
  assert.equal(contextSources(3, 0), '3 from search');
  assert.equal(contextSources(0, 2), '2 from a screen');
  assert.equal(contextSources(0, 0), '');
  assert.equal(CONTEXT_FULL, 'Context is full. Remove one active item before restoring or adding another. Nothing was removed.');
});

test('a source card names what its context button does', () => {
  assert.deepEqual(contextAction(undefined), { id: 'find', label: 'Find a source' });
  assert.deepEqual(contextAction({ removed: false }), { id: 'show', label: 'Show in context' });
  assert.deepEqual(contextAction({ removed: true }), { id: 'restore', label: 'Restore to context' });
});

test('a changed scope says what left, why, and whether a message was kept', () => {
  const none = { folders: 0, paths: 0, screens: 0 };
  assert.equal(contextScopeNotice('window', none, false), '');
  assert.equal(contextScopeNotice('window', none, true), "The window's folders changed. Your message was kept.");
  assert.equal(contextScopeNotice('window', { folders: 2, paths: 0, screens: 0 }, true),
    "The window's folders changed. Your message was kept; 2 context items from the old folders were removed.");
  assert.equal(contextScopeNotice('project', none, true, 'Removed: notes.'),
    'The folders of this project changed. Removed: notes. Your message was kept. Search again.');
  assert.equal(contextScopeNotice('project', { folders: 0, paths: 1, screens: 0 }, false),
    'The folders of this project changed. 1 context item was removed because the project no longer includes its file.');
  assert.equal(contextScopeNotice('project', { folders: 1, paths: 2, screens: 1 }, true),
    'The folders of this project changed. Your message was kept; 1 context item from the old folders was removed. '
    + '2 context items were removed because the project no longer includes their files. 1 screen item was removed. Add it again from its page.');
});

test('the size of an item is its size in the encoded attachment', () => {
  // Written out from the attachment of airk-core: one line break is two bytes there, and é is two bytes.
  const evidence = { id: 'x', origin: { a: 1 }, lines: null, original_text: 'é\n', edit: 'original', pinned: false, removed: false };
  assert.equal(attachedItemBytes(evidence), '{"origin":{"a":1},"lines":null,"state":"original","text":"??\\n"}'.length);
  assert.equal(attachedItemBytes({ ...evidence, edit: { replace: 'ab' } }), '{"origin":{"a":1},"lines":null,"state":"edited","text":"ab"}'.length);
});
