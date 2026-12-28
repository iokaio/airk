// SPDX-License-Identifier: Apache-2.0
// Generation boundary cases; these synthetic inputs do not qualify native Help.
import assert from 'node:assert/strict';
import test from 'node:test';
import { createRequire } from 'node:module';
import { mkdtemp, readdir, readFile, writeFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve, sep } from 'node:path';
const { engineGuides, nativeHelpContent, sharedHelpManifest } = createRequire(import.meta.url)('../../vscode/scripts/build-views.cjs');

test('the bundled Help names no page or control of the retired Workbench', async () => {
  const manifest = JSON.parse(await readFile(new URL('../generated/help-manifest.json', import.meta.url), 'utf8'));
  for (const topic of manifest.native.topics) {
    // Decision 191 restores Usage in Admin on both surfaces.
    const withoutAdminUsage = topic.text.replaceAll('**Admin**, then **Usage**', '**Admin**')
      .replaceAll('**Usage** in browser Admin or VS Code Management', 'Usage in browser Admin or VS Code Management');
    assert.doesNotMatch(withoutAdminUsage, /\*\*(?:Records|New review|Add to context|Activity|Usage|Jobs and logs|Indexes|Projects|Project dispositions|Management)\*\*|Open citation and check|excerpt for chat|agent turn credential/i, topic.id);
  }
});

function boldControlText(topic) {
  // A bold introduction names a step or an entry.
  return topic.replace(/^(\s*(?:- |\d+\. )?)\*\*[^*\r\n]*[.:,?]\*\*/gm, '$1')
    .replace(/\b([Ss]ee) \*\*([^*\r\n]+)\*\* below\b/g, (reference, see, heading, at, text) =>
      // An in-topic cross-reference names a heading only if it actually follows.
      [...text.slice(at + reference.length).matchAll(/^#{3,6} (.+)$/gm)]
        .some(([, title]) => title.trim() === heading) ? see + ' ' + heading + ' below' : reference);
}

test('a bold Help cross-reference must point to a later heading in its topic', () => {
  const introduction = '**A long introduction that is removed before checking the controls:**\n\n';
  const heading = '### Details';
  assert.match(boldControlText(introduction + heading + '\n\nSee **Details** below.'), /\*\*Details\*\*/);
  assert.match(boldControlText(introduction + 'See **Details** below.\n\n' + heading), /See Details below\./);
  assert.match(boldControlText(introduction + 'See **Missing** below.\n\n' + heading), /\*\*Missing\*\*/);
  // The same inside a sentence, which keeps its small letter.
  const inside = 'For an old version, see **Details** below.';
  assert.match(boldControlText(introduction + inside + '\n\n' + heading), /^For an old version, see Details below\.$/m);
  for (const unproven of [heading + '\n\n' + inside, inside, inside + '\n\n### Other', inside + '\n\n### details',
    'Oversee **Details** below.\n\n' + heading]) {
    assert.match(boldControlText(introduction + unproven), /ee \*\*Details\*\* below\./, unproven);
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
  const [macWindow, macInstaller] = await Promise.all(
    ['main.swift', 'InstallerView.swift'].map(file =>
      readFile(new URL('../../../installers/macos/' + file, import.meta.url), 'utf8'))
  );
  const macControls = new Set([
    /\bwindow\.title\s*=\s*"([^"\r\n]+)"/.exec(macWindow)?.[1],
    /\bbutton\("([^"\r\n]+)",\s*\.management\b/.exec(macInstaller)?.[1],
  ]);
  // The Admin tab of VS Code shows the pages of the browser.
  const sources = { browser: admin + ui, 'VS Code': vscode + ui + admin, both: admin + ui + vscode };
  const external = new Set([
    // Controls of VS Code and of the operating system.
    'AIRK: Open Help', 'Extensions', 'Install from VSIX', 'Installed apps',
    // Controls of the standalone installer and uninstaller, and extension setup.
    'Reuse', 'Upgrade', 'Review upgrade', 'Remove everything',
  ]);
  const missing = new Set();
  const text = docs.split(/^## /m).map(boldControlText).join('\n');
  for (const clause of text.split(/(?<=[.!?])\s+|\s+or\s+(?=\*\*)/)) {
    const host = /^In (?:the )?browser,|\bin browser Management[.!?]?$/i.test(clause) ? 'browser'
      : /^In VS Code,|\bin VS Code[.!?]?$/.test(clause) ? 'VS Code' : 'both';
    for (const [, label] of clause.matchAll(/\*\*([^*\r\n]+)\*\*/g)) {
      if (external.has(label) || macControls.has(label)) continue;
      const escaped = label.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
      const control = new RegExp("(['\x60\"])" + escaped + "\\1|>\\s*" + escaped + "(?:\\s*[<{]|\\s+\\{)");
      if (!control.test(sources[host])) missing.add(`${host}: ${label}`);
    }
  }
  assert.deepEqual([...missing], []);
});

test('Help uses the words of the Workbench for the state of an index and of a source', async () => {
  const docs = await readFile(new URL('../../../crates/airk-mcp/src/help/docs.md', import.meta.url), 'utf8');
  const words = await readFile(new URL('../src/evidence/words.ts', import.meta.url), 'utf8');
  for (const state of ['Index current', 'Changes detected', 'Refreshing', 'Freshness unknown', 'Source verified', 'Source changed since indexing', 'Source file is missing', 'Not checked']) {
    assert.ok(docs.includes(`**${state}`), `Help does not explain ${state}`);
    assert.ok(words.includes(state), `The Workbench does not say ${state}`);
  }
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
