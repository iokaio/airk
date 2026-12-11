// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { readFile } from 'node:fs/promises';
const { build } = createRequire(new URL('../../vscode/package.json', import.meta.url))('esbuild');
const bundle = await build({ entryPoints: [fileURLToPath(new URL('../src/helpSearch.ts', import.meta.url))], bundle: true,
  write: false, platform: 'node', format: 'esm' });
const { installedHelpScorer, helpExcerpt } = await import(`data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString('base64')}`);
const release = JSON.parse(await readFile(new URL('../generated/help-manifest.json', import.meta.url))).native;
const { search, previewCases } = release.presentation;
const guide = { id: 'uncommon-test-guide', title: 'Install the service', text: 'Install without VS Code. Chemins français et 日本語 are supported.' };

test('installed Help uses exact authored aliases, native stemming and complete Unicode words', () => {
  const score = phrase => installedHelpScorer({ ...search, aliases: { [guide.id]: ['quiet preparation'] } }, phrase)(guide);
  for (const phrase of ['without VS Code', 'quiet preparation', 'français', '日本語']) assert.ok(score(phrase) > 0, phrase);
  for (const phrase of ['a the', 'unrelatedword', 'uncommon-test-guide', 'installation', ' ']) assert.equal(score(phrase), 0, phrase);
  for (const [question, expected] of [['indexing', 'index-folder'], ['reindex', 'index-rebuild'], ['how do I add an index', 'index-folder']]) {
    const rank = installedHelpScorer(search, question);
    const hits = release.topics.map(topic => [topic.id, rank(topic)]).filter(([, relevance]) => relevance > 0)
      .sort((a, b) => b[1] - a[1]);
    assert.ok(hits.some(([id]) => id === expected), JSON.stringify(hits));
    if (question === 'how do I add an index') {
      assert.equal(hits[0][0], expected);
      assert.ok(hits.every(([id]) => id !== 'about-ioka'), JSON.stringify(hits));
    }
  }
});

test('the renderer uses the Rust-emitted excerpt cases and omits text after a release or content change', () => {
  assert.ok(previewCases.length > 0);
  for (const { id, text, expected, preview } of previewCases) {
    const testRelease = { version: 'fixture', topics: [{ id, text, title: 'Fixture' }],
      presentation: { previews: preview === null ? {} : { [id]: preview } } };
    assert.equal(helpExcerpt(testRelease, 'fixture', id, text), expected ?? undefined);
    assert.equal(helpExcerpt(testRelease, 'other release', id, text), undefined);
    assert.equal(helpExcerpt(testRelease, 'fixture', id, text + ' changed'), undefined);
  }
});

test('all published guide previews leave command syntax and selectors in their source guide', () => {
  const previews = release.topics.flatMap(topic => {
    const excerpt = helpExcerpt(release, release.version, topic.id, topic.text);
    return excerpt === undefined ? [] : [excerpt];
  });
  assert.ok(previews.length > 20);
  for (const excerpt of previews) {
    assert.doesNotMatch(excerpt, /[`_[\]{}*]|--[a-z]|\b(?:airk|airksvc)\s+[a-z]|\b[0-9a-f]{16,}\b/);
    assert.ok(!release.topics.some(topic => topic.id.includes('-') && excerpt.split(/[^a-z0-9-]+/i).includes(topic.id)), excerpt);
  }
});
