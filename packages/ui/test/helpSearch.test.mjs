// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
const { build } = createRequire(new URL('../../vscode/package.json', import.meta.url))('esbuild');
const bundle = await build({ entryPoints: [fileURLToPath(new URL('../src/helpSearch.ts', import.meta.url))], bundle: true,
  write: false, platform: 'node', format: 'esm' });
const { helpScore, helpExcerpt } = await import(`data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString('base64')}`);
const guide = { id: 'engine.installation', title: 'Install AIRK', aliases: ['silent setup'],
  body: 'Install the service without VS Code. Chemins français et 日本語 are supported.' };

test('installed Help searches complete article text, titles, aliases and Unicode words', () => {
  assert.ok(helpScore(guide, 'without VS Code') > 0);
  assert.ok(helpScore(guide, 'silent setup') > 0);
  assert.ok(helpScore(guide, 'français') > 0);
  assert.ok(helpScore(guide, '日本語') > 0);
  assert.ok(helpScore(guide, 'engine.installation') > 0);
  assert.equal(helpScore(guide, 'unrelatedword'), 0);
  assert.equal(helpScore(guide, '  '), 0);
  assert.ok(helpScore(guide, 'Install AIRK') > helpScore(guide, 'without VS Code'));
});

test('installed Help ignores filler and requires meaningful whole-word matches', () => {
  const indexing = { id: 'index-folder', title: 'Create your first index', aliases: ['add an index'],
    body: 'Choose a folder to make its files searchable.' };
  const falseSubstring = { id: 'colors', title: 'Address a theme preference', aliases: [],
    body: 'Change the indexer’s theme indicator.' };
  const matches = [guide, falseSubstring, indexing]
    .filter(topic => helpScore(topic, 'how do I add an index') > 0).map(topic => topic.id);
  assert.deepEqual(matches, ['index-folder']);
  assert.equal(helpScore(falseSubstring, 'how do I add a guide'), 0);
  assert.equal(helpScore(falseSubstring, 'a the'), 0);
  assert.equal(helpScore(falseSubstring, 'index'), 0);
  assert.ok(helpScore(indexing, 'index') > 0);
});

test('result excerpts use readable prose and exclude selectors, errors, digests and parameter examples', () => {
  const text = [
    '### Example',
    '',
    'Run airk library setup --name NAME for FOLDER.',
    '',
    'A refusal can return scope_required, idx_6e1032, prj_45bad1 or 39bc913fee1709cb.',
    '',
    'Your agent reads the folders you selected when you connected it.',
    '',
    'Use X-AIRK-Scope to send a selector.',
  ].join('\n');
  const keys = new Set(['workbench-agent-feedback']);
  const excerpt = helpExcerpt(text, keys);
  assert.equal(excerpt, 'Your agent reads the folders you selected when you connected it.');
  assert.doesNotMatch(excerpt, /idx_|prj_|scope_required|39bc913fee1709cb|X-AIRK-Scope|--name/);
  assert.equal(helpExcerpt('Run airk library setup --root PATH to register a folder.', keys), undefined);
  assert.equal(helpExcerpt('A request failed with invalid_help_question.', keys), undefined);
  assert.equal(helpExcerpt('\x60\x60\x60json\n{"topic":"index-folder"}\n\x60\x60\x60', keys), undefined);
  assert.equal(helpExcerpt('See workbench-agent-feedback for prompts and recovery steps. A read-only mode is available for some clients.', keys),
    'A read-only mode is available for some clients.');
  assert.equal(helpExcerpt('See workbench-agent-feedback for prompts and recovery steps.', keys), undefined);
});
