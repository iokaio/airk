// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { indexes, project, respond } from '../../packages/ui/test/fixtures/workbenchSearch.mjs';

const require = createRequire(new URL('../../packages/vscode/package.json', import.meta.url));
const { workbenchHtml } = require('./out/workbench/webview.js');
const { managementHtml } = require('./out/management/webview.js');
const { initialState } = require('./out/workbench/model.js');

const themeTokens = {
  light: { foreground: '#333333', descriptionForeground: '#616161', 'editor-background': '#ffffff',
    'editorWidget-background': '#f3f3f3', 'sideBar-background': '#f3f3f3', 'panel-border': '#d4d4d4',
    focusBorder: '#0090f1', 'textLink-foreground': '#006ab1', 'input-background': '#ffffff',
    'input-foreground': '#333333', 'button-background': '#007acc', 'button-foreground': '#ffffff',
    'button-secondaryBackground': '#5f6a79', 'button-secondaryForeground': '#ffffff',
    'list-hoverBackground': '#e8e8e8', 'list-activeSelectionBackground': '#0060c0', 'list-activeSelectionForeground': '#ffffff' },
  dark: { foreground: '#cccccc', descriptionForeground: '#9d9d9d', 'editor-background': '#1e1e1e',
    'editorWidget-background': '#252526', 'sideBar-background': '#252526', 'panel-border': '#454545',
    focusBorder: '#007fd4', 'textLink-foreground': '#3794ff', 'input-background': '#3c3c3c',
    'input-foreground': '#cccccc', 'button-background': '#0e639c', 'button-foreground': '#ffffff',
    'button-secondaryBackground': '#3a3d41', 'button-secondaryForeground': '#ffffff',
    'list-hoverBackground': '#2a2d2e', 'list-activeSelectionBackground': '#094771', 'list-activeSelectionForeground': '#ffffff' },
};
const input = { catalog_page: { request: { kind: 'indexes' } } };
const managementState = { screen: 'indexes', ready: { trusted: true, nativeEnabled: true, service: 'ready' }, busy: false,
  workspaceChoices: [], workspaceFolders: [],
  observations: [{ id: 'demo', operation: 'catalog.page', input, output: respond('catalog.page', input), ok: true, httpStatus: null,
    capturedAt: '2026-12-08T20:00:00Z', signals: { readiness: ['Three indexed roots'], coverage: ['Complete'], continuation: [], truncated: false } }] };
const workbenchState = { ...initialState(), tree: { binding: project, label: 'Payout exporter', nodes: [{
  id: project, kind: 'project', label: 'Payout exporter',
  children: indexes.map(index => ({ id: index.id, kind: 'index', label: index.name, path: index.root, status: '1 root', coverage: 'Search coverage · complete' })),
}] } };

const [phase, directory, ...rest] = process.argv.slice(2);
assert.ok(['before', 'after'].includes(phase) && directory && !rest.length, 'Usage: capture.mjs before|after <existing output directory>');
const browser = await browserHarness();
try {
  await browser.call('Emulation.setDeviceMetricsOverride', { width: 1460, height: 960, deviceScaleFactor: 1, mobile: false });
  for (const [surface, render, state, ready] of [
    ['workbench', workbenchHtml, workbenchState, 'document.querySelector(".wk-header h1")'],
    ['management', managementHtml, managementState, 'document.querySelector("#title").textContent.includes("Indexes and sources")'],
  ]) {
    for (const [theme, colors] of Object.entries(themeTokens)) {
      for (const mode of ['airk', 'vscode']) {
        await browser.call('Page.navigate', { url: 'about:blank' });
        await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: theme }] });
        const nonce = 'appearance-fixture';
        const tag = '<script nonce="' + nonce + '">';
        const declarations = Object.entries(colors).map(([name, value]) => '--vscode-' + name + ':' + value).join(';');
        const fixtureStyle = '<style nonce="' + nonce + '">body{' + declarations + ';--vscode-font-family:Segoe UI,sans-serif;--vscode-editor-font-family:Consolas,monospace;--vscode-font-size:13px;background:var(--vscode-editor-background);color:var(--vscode-foreground)}</style>';
        const html = render(nonce).replace('<title', fixtureStyle + '<title').replace(tag, tag +
          'document.body.classList.add("vscode-' + theme + '");window.acquireVsCodeApi=()=>({postMessage(){}});');
        const { frameTree } = await browser.call('Page.getFrameTree');
        await browser.call('Page.setDocumentContent', { frameId: frameTree.frame.id, html });
        await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({ type: 'state', state }) + '})); true');
        await browser.observed(ready);
        if (phase === 'after') {
          await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({ type: 'appearance.state', mode }) + '})); true');
          await browser.observed('document.body.dataset.airkAppearance===' + JSON.stringify(mode));
        }
        await browser.evaluate('document.fonts.ready.then(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve(true)))))');
        const { data } = await browser.call('Page.captureScreenshot', { format: 'png', captureBeyondViewport: false });
        const output = join(resolve(directory), phase + '-' + surface + '-' + mode + '-' + theme + '.png');
        await writeFile(output, Buffer.from(data, 'base64'), { flag: 'wx' });
        console.log(output);
      }
    }
  }
} finally {
  await browser.close();
}
