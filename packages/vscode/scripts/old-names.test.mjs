// SPDX-License-Identifier: Apache-2.0
// Lint the extension's rendered text, its command and setting text, and the
// text written in every UI package for the names "project" replaced. The old
// names that later screens remove are listed with the screen that removes them,
// so a new one fails and so does a listed one that is gone. Run
// `npm run compile --prefix packages/vscode`, then
// `node --test packages/vscode/scripts/old-names.test.mjs`.
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, relative } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';
import { oldNames, renderedText, report } from '../../ui/test/oldNames.mjs';
import { indexes, project, respond } from '../../ui/test/fixtures/workbenchSearch.mjs';

const require = createRequire(import.meta.url);
const packages = fileURLToPath(new URL('../../', import.meta.url));

// Shown on the extension's pages today.
const onPages = {
  'SCR-03': ['"select a workspace" in "Select a workspace"'],
  'SCR-06': ['"workspaces" in "Workspaces"', '"workspaces" in "Open Workspaces"',
    '"index set" in "Choose this window\'s readable indexes and index sets."'],
};

// How many old names each source file still writes.
const written = {
  'SCR-02': { 'admin/src/BrowserWorkbench.tsx': 1, 'admin/src/SearchScreen.tsx': 5, 'admin/src/WorkbenchSearchScreen.tsx': 2,
    'admin/src/browserProjectNavigation.ts': 3, 'admin/src/workbenchSearch.ts': 6, 'ui/src/workbench/shell.ts': 1 },
  'SCR-03': { 'vscode/src/editorWebview/editorShell.tsx': 6, 'vscode/src/explorerErrors.ts': 3, 'vscode/src/explorerSearch.ts': 1,
    'vscode/src/workbench/index.ts': 1, 'vscode/src/workbench/panel.ts': 4, 'vscode/src/workbenchRecipes.ts': 1 },
  'SCR-05': { 'admin/src/recordSettings.tsx': 1, 'ui/src/helpRoute.ts': 1 },
  'SCR-06': { 'admin/src/AgentProfiles.tsx': 2, 'admin/src/agents.tsx': 1, 'vscode/src/airkctl/features/adminOpener.ts': 2,
    'vscode/src/airkctl/features/windowAgents.ts': 1, 'vscode/src/airkctl/features/windowScope.ts': 37, 'vscode/src/airkctl/version.ts': 1,
    'vscode/src/indexingCatalog.ts': 1, 'vscode/src/management/contracts.ts': 3, 'vscode/src/management/impact/impact.ts': 5,
    'vscode/src/management/native.ts': 2, 'vscode/src/management/panel.ts': 1 },
  'SCR-07': { 'vscode/src/explorerStatus.ts': 1 },
  // A web address, which keeps its spelling so that saved links still open.
  address: { 'admin/src/browserRoutes.ts': 1 },
};

const input = { catalog_page: { request: { kind: 'indexes' } } };
const management = { ready: { trusted: true, nativeEnabled: true, service: 'ready' }, busy: false,
  workspaceChoices: [{ kind: 'index', id: indexes[0].id, name: 'Exporter', selected: true },
    { kind: 'set', id: project, name: 'Payout exporter', selected: false }],
  workspaceFolders: ['C:\\fixture\\exporter'],
  observations: [{ id: 'demo', operation: 'catalog.page', input, output: respond('catalog.page', input), ok: true, httpStatus: null,
    capturedAt: '2026-12-13T20:00:00Z', signals: { readiness: ['Three indexed roots'], coverage: ['Complete'], continuation: [], truncated: false } }] };
const tree = { binding: project, label: 'Payout exporter', nodes: [{ id: project, kind: 'project', label: 'Payout exporter',
  children: indexes.map(index => ({ id: index.id, kind: 'index', label: index.name, path: index.root, status: '1 root', coverage: 'Complete' })) }] };

test('no extension page shows a name that "project" replaced',
  { skip: browserAvailable ? false : 'Chromium unavailable.', timeout: 120_000 }, async () => {
    const { managementHtml } = require('../out/management/webview.js');
    const { workbenchHtml } = require('../out/workbench/webview.js');
    const { initialState } = require('../out/workbench/model.js');
    const pages = [
      ...[['indexes', 'Indexes and sources'], ['jobs', 'Jobs and logs'], ['service', 'Service and recovery'], ['workspace', 'This window'],
        ['agents', 'Agents'], ['records', 'Record settings'], ['scoring', 'Local scoring status']]
        .map(([screen, ready]) => ['Management ' + screen, managementHtml, { ...management, screen }, ready]),
      ['Management indexes, no folders', managementHtml, { ...management, screen: 'indexes', workspaceChoices: [], observations: [] }, 'Indexes and sources'],
      ['Workbench connecting', workbenchHtml, undefined, 'Connecting to the Workbench'],
      ['Workbench, no project', workbenchHtml, initialState(), 'Search the project'],
      ['Workbench', workbenchHtml, { ...initialState(), tree }, 'Payout exporter'],
    ];
    const browser = await browserHarness(), shown = [];
    try {
      for (const [name, render, state, ready] of pages) {
        const nonce = 'old-names-fixture', tag = '<script nonce="' + nonce + '">';
        await browser.call('Page.navigate', { url: 'about:blank' });
        const { frameTree } = await browser.call('Page.getFrameTree');
        await browser.call('Page.setDocumentContent', { frameId: frameTree.frame.id,
          html: render(nonce).replace(tag, tag + 'window.acquireVsCodeApi=()=>({postMessage(){}});') });
        if (state) await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({ type: 'state', state }) + '})); true');
        await browser.observed(`document.body.innerText.includes(${JSON.stringify(ready)})`)
          .catch(async () => assert.fail(`${name} did not show "${ready}": ` + (await browser.evaluate('document.body.innerText')).slice(0, 600)));
        shown.push([name, await browser.evaluate(`(${renderedText})()`)]);
      }
    } finally { await browser.close(); }
    assert.equal(shown.length, pages.length);
    assert.deepEqual(report(shown).map(line => line.split(' — ')[0]).sort(), Object.values(onPages).flat().sort());
  });

test('no command, setting or walkthrough text uses a name that "project" replaced', () => {
  const manifest = JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8'));
  const shown = [];
  const visit = (value, path) => {
    if (typeof value === 'string') {
      if (/(^|\.)(title|description|markdownDescription|label|name|shortTitle|enumDescriptions\.\d+|contents|altText)$/i.test(path)) shown.push([path, value]);
    } else if (value && typeof value === 'object') for (const [key, child] of Object.entries(value)) visit(child, path ? path + '.' + key : key);
  };
  visit(manifest.contributes, '');
  assert.ok(shown.length > 20);
  // SCR-06 renames the command that chooses what this window searches.
  assert.deepEqual(report(shown), ['"switch workspace" in "AIRK: Switch Workspace Scope" — commands.21.title']);
});

// Catches the messages that only appear after an unusual refusal. Comments,
// identifiers, tests and generated files are not text a user sees.
test('no text written in the UI packages uses a name that "project" replaced', () => {
  const ts = require('typescript'), shown = [];
  const files = directory => readdirSync(directory, { withFileTypes: true }).flatMap(entry => {
    const path = join(directory, entry.name);
    if (entry.isDirectory()) return entry.name === 'test' || entry.name === 'generated' ? [] : files(path);
    return /\.tsx?$/.test(entry.name) && !entry.name.endsWith('.d.ts') ? [path] : [];
  });
  for (const path of ['admin/src', 'ui/src', 'vscode/src'].flatMap(name => files(join(packages, name)))) {
    const source = ts.createSourceFile(path, readFileSync(path, 'utf8'), ts.ScriptTarget.Latest, true);
    const visit = node => {
      if (ts.isStringLiteralLike(node) || ts.isJsxText(node) || ts.isTemplateHead(node) || ts.isTemplateMiddle(node) || ts.isTemplateTail(node)) {
        shown.push([relative(packages, path).replaceAll('\\', '/') + ':' + (source.getLineAndCharacterOfPosition(node.getStart()).line + 1),
          node.text.replace(/\s+/g, ' ')]);
      }
      ts.forEachChild(node, visit);
    };
    visit(source);
  }
  assert.ok(shown.length > 5_000);
  const found = {}, lines = [];
  for (const [place, text] of shown) {
    const file = place.replace(/:\d+$/, ''), names = oldNames(text);
    if (!names.length) continue;
    found[file] = (found[file] ?? 0) + names.length;
    lines.push(...report([[place, text]]));
  }
  assert.deepEqual(found, Object.assign({}, ...Object.values(written)), lines.join('\n'));
});
