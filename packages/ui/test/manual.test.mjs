// SPDX-License-Identifier: Apache-2.0
// The order and the search of the installed manual, over topics written by hand.
import assert from 'node:assert/strict';
import test from 'node:test';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
const { build } = createRequire(new URL('../../vscode/package.json', import.meta.url))('esbuild');
const bundle = await build({ stdin: { contents: `export * from './manual';`, resolveDir: fileURLToPath(new URL('../src/', import.meta.url)) }, bundle: true, write: false, platform: 'node', format: 'esm' });
const { namedArticle, openManual, SECTIONS, terminalCommand } = await import(`data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString('base64')}`);

const guide = (id, title, text) => ({ id, title, text });
const manual = openManual({ version: '1.10.0',
  topics: [guide('service', 'Service', '# Service\n\nStart and stop AIRK.'), guide('indexing', 'Indexing', 'Approve a folder.'), guide('ignore-files', 'Ignore files', 'Patterns go in `.airkignore`.'), guide('retired', 'Retired', 'Folder patterns.')],
  cliCommands: { '': 'airk', service: 'Runs the local service.\n\nUsage: airk service', 'service start': 'Starts it.', folder: 'Folders.' },
  tools: [{ name: 'airk_search', description: 'Finds evidence.', inputSchema: { type: 'object' } }],
  presentation: { search: { stopWords: ['the', 'how'], stemSuffixes: ['s'], minimumStemBytes: 3, aliases: { 'ignore-files': ['skip pdf'] } } } });
const ids = question => manual.search(question).map(article => article.id);

test('a topic that no section names is not shown, and each command and tool has one article', () => {
  assert.deepEqual(manual.articles.map(article => article.id), ['indexing', 'ignore-files', 'service', 'command.service', 'command.service.start', 'command.folder', 'tool.airk_search']);
  assert.deepEqual(manual.of('troubleshooting').map(article => article.id), ['service']);
  assert.equal(manual.find('service').summary, 'Start and stop AIRK.');
});

test('an exact name comes first, and a guide leads a command of the same name', () => {
  assert.deepEqual(ids('service').slice(0, 2), ['service', 'command.service']);
  assert.deepEqual(ids('airk service start').slice(0, 1), ['command.service.start']);
  assert.deepEqual(ids('airk help folder').slice(0, 1), ['command.folder']);
  assert.deepEqual(ids('skip the pdfs'), ['ignore-files']);
  assert.deepEqual(ids('  '), []);
  assert.deepEqual(ids('zebra'), []);
});

test('each article names the terminal command that shows it, and such a command leads back', () => {
  assert.deepEqual(['ignore-files', 'command.service.start', 'tool.airk_search'].map(id => terminalCommand(manual.find(id))), ['airk help ignore-files', 'airk service start --help', 'airk mcp describe airk_search']);
  assert.equal(namedArticle(manual, 'airk help ignore-files').id, 'ignore-files');
  assert.equal(namedArticle(manual, 'airk help service start').id, 'command.service.start');
  assert.equal(namedArticle(manual, 'airk service start'), null);
});

test('reporting and community guides are listed in their sections with terminal commands', () => {
  const support = openManual({ version: '1.10.0',
    topics: [guide('report-a-problem', 'Report a problem', 'Open the AIRK feedback issue.'),
      guide('join-the-community', 'Join the community', 'Join the Ioka Discord community.')],
    cliCommands: {}, tools: [],
    presentation: { search: { stopWords: [], stemSuffixes: [], minimumStemBytes: 3, aliases: {} } } });
  assert.deepEqual(support.of('troubleshooting').map(({ id }) => id), ['report-a-problem']);
  assert.deepEqual(support.of('getting-started').map(({ id }) => id), ['join-the-community']);
  assert.equal(terminalCommand(support.find('report-a-problem')), 'airk help report-a-problem');
  assert.equal(terminalCommand(support.find('join-the-community')), 'airk help join-the-community');
});

test('each topic that a person wrote is in exactly one section, and a section names no other topic', () => {
  const written = readFileSync(new URL('../../../crates/airk-mcp/src/help/docs.md', import.meta.url), 'utf8').match(/^## (?=[a-z0-9-]+$).+$/gm).map(line => line.slice(3));
  assert.ok(written.length > 30, `${written.length} topics`);
  assert.deepEqual(SECTIONS.flatMap(section => section.topics).sort(), written.sort());
});
