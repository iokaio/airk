// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
const { build } = createRequire(new URL('../../vscode/package.json', import.meta.url))('esbuild');
const bundle = await build({ entryPoints: [fileURLToPath(new URL('../src/helpRoute.ts', import.meta.url))], bundle: true,
  write: false, platform: 'node', format: 'esm' });
const actual = await import(`data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString('base64')}`);

test('Help bookmarks preserve query, guide and selected library while dropping exact tool controls', () => {
  const state = { query: 'missing results 日本語', guide: 'request-recovery', installed: true };
  assert.deepEqual(actual.parseHelpLocation(actual.formatHelpLocation(state)), state);
  assert.deepEqual([...actual.formatHelpLocation({ ...state, tool: 'help', csrf: 'ignored', key: 'ignored' }).keys()],
    ['q', 'guide', 'library']);
  assert.equal(actual.parseHelpLocation(new URLSearchParams('guide=engine.request-recovery')).guide, 'request-recovery');
});

test('Help bookmarks reject active selectors and bound the question without interpreting it as a command', () => {
  assert.deepEqual(actual.parseHelpLocation(new URLSearchParams('guide=command%3Aexecute&tool=help&caller=ignored&key=ignored')),
    { query: '', guide: null });
  assert.equal(actual.parseHelpLocation(new URLSearchParams({ q: 'x'.repeat(700) })).query.length, 500);
  assert.deepEqual(actual.parseHelpLocation(undefined), { query: '', guide: null });
});

test('every shared Help starting action, topic and common problem opens an existing native guide', async () => {
  assert.deepEqual(actual.HELP_STARTING_TASKS, [
    ['index-folder', 'Create your first index', 'Make a folder searchable.'],
    ['workbench-search', 'Find a passage', 'Search files and check a source.'],
    ['connect-agent', 'Connect an agent', 'Choose which files it can read.'],
  ]);
  const native = JSON.parse(await readFile(new URL('../../../crates/airk-mcp/src/help/content.json', import.meta.url)));
  for (const [id] of [...actual.HELP_STARTING_TASKS, ...actual.HELP_TOPICS, ...actual.HELP_PROBLEMS]) {
    assert.equal(native.topics.filter(topic => topic.id === id).length, 1, id);
  }
});
