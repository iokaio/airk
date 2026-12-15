// SPDX-License-Identifier: Apache-2.0
// Generation boundary cases; these synthetic inputs do not qualify native Help.
import assert from 'node:assert/strict';
import test from 'node:test';
import { createRequire } from 'node:module';
import { mkdtemp, readdir, readFile, writeFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve, sep } from 'node:path';
const { engineGuides, nativeHelpContent, sharedHelpManifest } = createRequire(import.meta.url)('../../vscode/scripts/build-explorer.cjs');

test('bundled Workbench Search Help describes the approved route from a result to a review', async () => {
  const manifest = JSON.parse(await readFile(new URL('../generated/help-manifest.json', import.meta.url), 'utf8'));
  const search = manifest.native.topics.find(topic => topic.id === 'workbench-search');
  assert.match(search.text, /Open \*\*Search\*\*.*\*\*Add to context\*\*.*\*\*Records\*\*.*\*\*New review\*\*/);
  for (const topic of manifest.native.topics) {
    assert.doesNotMatch(topic.text, /fill the search box from a sample|open the role guide|Choose or refresh clients|Open citation and check|Add excerpt to chat|Pin excerpt for chat|\*\*Project dispositions\*\*/i, topic.id);
  }
});

test('bold control names in Help exist in the AIRK surfaces', async () => {
  const docs = await readFile(new URL('../../../crates/airk-mcp/src/help/docs.md', import.meta.url), 'utf8');
  const [admin, ui, vscode] = await Promise.all(['admin', 'ui', 'vscode'].map(async pkg => {
    const dir = new URL('../../' + pkg + '/src/', import.meta.url);
    const files = (await readdir(dir, { recursive: true })).filter(file =>
      /\.[jt]sx?$/.test(file) && !/^(test|generated)[/\\]/.test(file));
    return (await Promise.all(files.map(file => readFile(new URL(file.replaceAll('\\', '/'), dir), 'utf8')))).join('\n');
  }));
  // Both hosts render the shared Records page, which is maintained under admin.
  const records = await readFile(new URL('../../admin/src/RecordsPage.tsx', import.meta.url), 'utf8');
  const sources = { browser: admin + ui, 'VS Code': vscode + ui + records, both: admin + ui + vscode };
  const external = new Set([
    'AIRK: Open Help', 'Extensions', 'Install from VSIX…', 'Search Selection in Workbench',
    'Workspaces: Manage Workspace Trust', 'Keep my indexes and settings (recommended)', 'Remove everything',
  ]);
  const missing = new Set();
  for (const clause of docs.split(/(?<=[.!?])\s+|\s+or\s+(?=\*\*)/)) {
    const host = /^In (?:the )?browser,|\bin browser Management[.!?]?$/i.test(clause) ? 'browser'
      : /^In VS Code,|\bin VS Code[.!?]?$/.test(clause) ? 'VS Code' : 'both';
    for (const [, label] of clause.matchAll(/\*\*([^*\r\n]+)\*\*/g)) {
      if (external.has(label)) continue;
      const escaped = label.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
      const control = new RegExp("(['\x60\"])" + escaped + "\\1|>\\s*" + escaped + "(?:\\s*[<{]|\\s+\\{)");
      if (!control.test(sources[host])) missing.add(`${host}: ${label}`);
    }
  }
  assert.deepEqual([...missing], []);
});

test('Workbench permission Help distinguishes terminal Read only and graphical project switches', async () => {
  const docs = await readFile(new URL('../../../crates/airk-mcp/src/help/docs.md', import.meta.url), 'utf8');
  const topic = docs.split('## workbench-client-and-permission\n')[1].split('\n## ')[0];
  assert.match(topic, /\*\*Read only\*\* \(\x60\/mode read-only\x60\) applies to this conversation and cannot be saved as the default/);
  assert.match(topic, /stays on after a reconnect or a change of agent until you choose another permission with \x60\/mode\x60/);
  assert.match(topic, /In VS Code and the browser, your chosen agent and permission stay when you switch projects/);
});

test('shared native guide body preserves multiline commands and tables exactly after its heading', () => {
  const text = '| Action | Result |\n| --- | --- |\n| status | observed |\n\n```sh\nairkctl command \\\n  --option literal\n```';
  const [guide] = engineGuides({ topics: [{ id: 'fixture', title: 'Native fixture', text }] });
  assert.equal(guide.body, `# Native fixture\n\n${text}`);
  assert.equal(guide.source, 'crates/airk-mcp/src/help/content.json');
});

test('shared Help manifest keeps whole Rust-emitted content and complete schemas without filtering', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'airk-help-manifest-'));
  try {
    const native = { schema: 'airk.help.native-content/1', version: '1.2.3',
      topics: Array.from({ length: 20 }, (_, i) => ({ id: `topic-${i}`, title: `Topic ${i}`, text: `Full native text ${i}\nSecond line`, futureTopic: { retained: true } })),
      cliCommands: { future: { command: 'full help', description: 'Schemas may describe caller/request_key fields.' } },
      helpRequestSchema: { type: 'object', futureSchema: [1, true, null] },
      tools: [{ name: 'example', inputSchema: { type: 'object', futureInput: { kept: true } }, annotations: { future: true } }],
      nativeTools: [{ name: 'local-example', inputSchema: { type: 'object', additionalProperties: false } }],
      futureNative: { all: ['unknown', true, null] } };
    const file = join(directory, 'native.json');
    await writeFile(file, JSON.stringify(native));
    const parsed = nativeHelpContent(file, '1.2.3');
    assert.deepEqual(parsed, native);
    const topics = [{ id: 'authored', title: 'Authored UI topic', body: 'Whole authored content', futureAuthored: true }];
    const manifest = sharedHelpManifest({ catalogVersion: 1, extensionVersion: '1.2.3', topics }, parsed);
    assert.deepEqual(manifest.native, native);
    assert.equal(manifest.tools, parsed.tools);
    assert.equal(manifest.helpRequestSchema, parsed.helpRequestSchema);
    assert.equal(manifest.cliCommands, parsed.cliCommands);
    assert.equal(manifest.topics, topics);
    assert.equal(manifest.channel, null, 'channel belongs to artifact identity');
    assert.equal(manifest.productVersion, manifest.extensionVersion);
    assert.throws(() => sharedHelpManifest({ extensionVersion: '9.0.0' }, parsed), /versions differ/);
    assert.throws(() => nativeHelpContent(file, '9.0.0'), /version-mismatched/);
    const duplicate = structuredClone(native); duplicate.topics[1].id = duplicate.topics[0].id;
    await writeFile(file, JSON.stringify(duplicate));
    assert.throws(() => nativeHelpContent(file, '1.2.3'), /duplicate topic/);
  } finally {
    assert.ok(resolve(directory).startsWith(`${resolve(tmpdir())}${sep}`));
    await rm(directory, { recursive: true, force: true });
  }
});
