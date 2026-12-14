// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdir, readFile, realpath, writeFile } from 'node:fs/promises';
import { isAbsolute, join, dirname } from 'node:path';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { download as browserDownload } from '../../packages/admin/test/catalogExports.mjs';
import { catalogControls } from '../../packages/admin/test/catalogSetup.mjs';
import { TERMS } from '../../packages/ui/src/terms.ts';
import { branchAdminAssets } from './branch-admin-assets.mjs';

const modeSwitch = 'document.querySelector(".wk-title-bar button[role=switch]")';
const pageText = 'document.querySelector("main")?.innerText';

export async function run({ entry, project, client, control, catalogRoot }) {
  const receipt = process.env.AIRK_FOUNDATION_CONTROL_RECEIPT;
  assert.ok(receipt && isAbsolute(receipt));
  const report = { origin: entry.origin, control, catalogRoot, checks: [] };
  const start = performance.now();
  const responses = new Map();
  const directory = process.env.AIRK_FOUNDATION_BROWSER_ASSETS;
  const overlay = directory ? await branchAdminAssets(directory, entry.origin) : undefined;
  let overlayError;
  const browser = await browserHarness((name, event) => {
    if (name === 'Fetch.requestPaused') {
      void overlay.respond(browser, event).catch(error => { overlayError ??= error.message; });
      return;
    }
    if (name !== 'Network.responseReceived') return;
    const url = new URL(event.response.url);
    if (url.origin === entry.origin && url.pathname.includes('/call/')) {
      responses.set(event.requestId, { operation: url.pathname.split('/').at(-1), status: event.response.status });
    }
  });
  const includes = (expression, text) => browser.observed(expression + '?.includes(' + JSON.stringify(text) + ')');
  const visit = async (url, title) => {
    await browser.call('Page.navigate', { url });
    await browser.observed('document.querySelector(".wk-title-bar .wk-brand")?.textContent === ' + JSON.stringify(title));
  };
  const appearance = mode => browser.observed('document.body.dataset.airkAppearance === ' + JSON.stringify(mode) +
    ' && ' + modeSwitch + '?.getAttribute("aria-checked") === ' + JSON.stringify(String(mode === 'dark')));
  const reply = async operation => {
    const item = [...responses].findLast(([, value]) => value.operation === operation);
    assert.ok(item, 'No private native response observed for ' + operation);
    const [requestId, observation] = item;
    const data = await browser.call('Network.getResponseBody', { requestId });
    return { ...observation, body: JSON.parse(data.base64Encoded ? Buffer.from(data.body, 'base64').toString('utf8') : data.body) };
  };
  const ui = catalogControls(browser, label =>
    '[...document.querySelectorAll("main button")].find(button => button.checkVisibility() && button.textContent.trim() === ' +
    JSON.stringify(label) + ')');

  try {
    report.clientSha256 = createHash('sha256').update(await readFile(client)).digest('hex');
    report.serviceSha256 = createHash('sha256').update(await readFile(join(dirname(client), 'airksvc.exe'))).digest('hex');
    await browser.call('Network.enable');
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
    if (overlay) {
      const revision = process.env.AIRK_FOUNDATION_ASSET_REVISION;
      assert.match(revision ?? '', /^[a-f0-9]{40}$/);
      report.browserAssets = { revision, method: 'Same-origin static response overlay', files: overlay.files,
        servedShellSha256: overlay.servedShellSha256 };
      await browser.call('Fetch.enable', { patterns: overlay.patterns });
    }
    report.stage = 'appearance';
    await visit(entry.href, 'AIRK Management');
    await appearance('dark');
    await browser.evaluate(modeSwitch + '.focus()');
    await browser.call('Input.dispatchKeyEvent', { type: 'keyDown', key: ' ', code: 'Space', windowsVirtualKeyCode: 32 });
    await browser.call('Input.dispatchKeyEvent', { type: 'keyUp', key: ' ', code: 'Space', windowsVirtualKeyCode: 32 });
    await appearance('light');
    assert.equal(await browser.evaluate('localStorage.getItem("airk.appearance")'), 'light');
    await visit(entry.origin + '/admin/spaces/' + project + '/workbench/search', 'AIRK Workbench');
    await appearance('light');
    await browser.evaluate(modeSwitch + '.click()');
    await appearance('dark');
    await visit(entry.origin + '/admin/spaces/service/manage/help', 'AIRK Help');
    await appearance('dark');
    assert.equal(await browser.evaluate('document.querySelectorAll(".airk-technical-details").length'), 0);
    await browser.evaluate(modeSwitch + '.click()');
    await appearance('light');
    await visit(entry.origin + '/admin/spaces/service/manage/index-library', 'AIRK Management');
    await appearance('light');
    report.checks.push({ control: 'Browser appearance', hosts: ['Management', 'Workbench', 'Help'], persisted: true });

    report.stage = 'refusal';
    const scratch = join(dirname(control), 'foundation-controls');
    const goodFolder = join(scratch, 'Field Notes');
    await mkdir(scratch);
    await mkdir(goodFolder);
    await writeFile(join(goodFolder, 'notes.txt'), 'Fictional field notes for a private AIRK test.\n', { flag: 'wx' });
    await ui.click(TERMS.addFolder);
    const primary = 'Folder to index';
    await ui.fill(primary, join(scratch, 'Missing notes'));
    await ui.open('[...document.querySelectorAll("main form summary")].find(node => node.textContent === "Advanced")?.parentElement');
    await ui.fill('Index storage folder', join(scratch, 'index-cache'));
    await ui.click('Review setup');
    await includes(pageText, 'This source folder could not be found.');
    const denied = await reply('catalog.index_setup_draft');
    assert.equal(denied.body.ok, false);
    assert.equal(denied.body.error.code, 'index_setup_path_missing');
    assert.match(await browser.evaluate(pageText), /Check the path or choose the folder again/);
    assert.doesNotMatch(await browser.evaluate(pageText), /index_setup_path_missing/);
    report.checks.push({ control: 'Error catalog guidance', operation: denied.operation, status: denied.status, code: denied.body.error.code });

    report.stage = 'reviewed change';
    // The refusal keeps the form as it was filled in, and opens the folder picker over it.
    await ui.click('Choose another folder');
    await ui.see('document.querySelector("main [role=dialog] button[title]")');
    await ui.type('[...document.querySelectorAll("main [role=dialog] label")].find(node => node.textContent.trim() === "Path")?.querySelector("input")', goodFolder);
    await ui.click('Go');
    await ui.see('document.querySelector("main [role=dialog] p strong")?.title.endsWith("Field Notes")');
    await ui.click('Use this folder');
    await ui.see('!document.querySelector("main [role=dialog]")');
    await browser.evaluate('window.foundationPending = []; new MutationObserver(() => {' +
      ' for (const node of document.querySelectorAll("main .airk-loading-state[role=status]")) {' +
      ' if (node.checkVisibility()) window.foundationPending.push(node.textContent); }' +
      ' }).observe(document.body, { childList: true, subtree: true }); true');
    await ui.click('Review setup');
    await ui.click('Add folder');
    const added = 'document.querySelector("main .airk-outcome-success")';
    const more = added + '?.querySelector(":scope > .airk-technical-details")';
    const details = more + '?.querySelector(".airk-technical-details")';
    await browser.observed(details);
    const draft = await reply('catalog.index_setup_draft');
    const applied = await reply('catalog.index_setup_apply');
    assert.equal(draft.body.ok, true);
    assert.equal(applied.body.ok, true);
    const request = draft.body.result.draft.request;
    assert.equal(request.name, 'Field Notes');
    assert.equal(await realpath(request.registration.root), await realpath(goodFolder));
    const pending = await browser.evaluate('window.foundationPending');
    assert.ok(pending.includes('Checking the folder…') || pending.includes('Adding Field Notes…'));
    report.checks.push({ control: 'Loading state', announcements: [...new Set(pending)] });
    assert.equal(applied.body.request.state, 'completed');
    await includes(added + '?.querySelector("h3")?.innerText', 'Folder added');
    report.checks.push({ control: 'Outcome', operation: applied.operation, status: applied.status });

    report.stage = 'technical details';
    assert.equal(await browser.evaluate(more + '.open'), false);
    await ui.open(more);
    assert.equal(await browser.evaluate(details + '.open'), false);
    await ui.open(details);
    assert.ok(await browser.evaluate(details + '.querySelector("pre").checkVisibility()'));
    const shown = JSON.parse(await browser.evaluate(details + '.querySelector("pre").textContent'));
    const observed = shown.apply;
    const publicReply = { ...applied.body };
    delete publicReply.review;
    assert.equal(observed.operation, applied.operation);
    assert.deepEqual(observed.response.envelope, publicReply);
    report.checks.push({ control: 'Technical details', operation: applied.operation, responseMatchesWire: true });
    const downloadDir = join(scratch, 'downloads');
    await mkdir(downloadDir);
    await browser.call('Browser.setDownloadBehavior', { behavior: 'allow', downloadPath: downloadDir });
    const filename = 'airk-folder-added.json';
    const text = JSON.stringify(shown, null, 2) + '\n';
    const button = label => '[...' + details + '.querySelectorAll("button")].find(item => item.textContent === ' +
      JSON.stringify(label) + ')';
    const saved = await browserDownload(ui.press, button('Download JSON'), filename, downloadDir);
    assert.equal(saved.toString('utf8'), text);
    report.checks.push({ control: 'Technical details Download JSON', matchesPublicResult: true });
    await browser.call('Browser.grantPermissions', {
      origin: entry.origin, permissions: ['clipboardReadWrite', 'clipboardSanitizedWrite'],
    });
    await browser.call('Emulation.setFocusEmulationEnabled', { enabled: true });
    await ui.press(button('Copy JSON'));
    await includes(details + '.querySelector(".airk-technical-status").textContent', 'Details copied.');
    const copied = await browser.evaluate('navigator.clipboard.readText()');
    // Windows clipboard text uses CRLF. The downloaded JSON stays byte-exact.
    assert.equal(copied.replaceAll('\r\n', '\n'), text);
    report.checks.push({ control: 'Technical details Copy JSON', matchesPublicResult: true });
    // The page closes the form after a confirmed add, so the original receipt has no button there.
    const readback = await browser.evaluate(`fetch('/admin/api/v1/call/catalog.index_setup_receipt', { method: 'POST', credentials: 'same-origin',
      headers: { 'Content-Type': 'application/json', 'X-AIRK-Request': '1' },
      body: ${JSON.stringify(JSON.stringify({ review: draft.body.review, method: { catalog_index_setup_receipt: {} } }))} })
      .then(async response => ({ status: response.status, body: await response.json() }))`);
    assert.equal(readback.body.ok, true);
    assert.equal(readback.body.result.receipt.index_id, applied.body.result.receipt.index_id);
    report.checks.push({ control: 'Original receipt still answers after the add', operation: 'catalog.index_setup_receipt', status: readback.status });
    report.stage = 'evidence names and list';
    await visit(entry.origin + '/admin/spaces/' + project + '/workbench/search', 'AIRK Workbench');
    const evidence = 'document.querySelector(\'nav[aria-label="Project navigation"] [aria-label="Evidence desk"]\')';
    await browser.observed(evidence);
    await browser.evaluate(evidence + '.click()');
    const folderChoice = 'document.querySelector(\'select[aria-label="Evidence folder"]\')';
    await browser.observed(folderChoice + '?.options.length === 2');
    const folderId = await browser.evaluate(folderChoice + '.options[1].value');
    assert.equal(await browser.evaluate(folderChoice + '.options[1].textContent'), 'combined2');
    assert.match(folderId, /^idx_[a-f0-9]{32}$/);
    await ui.choose(folderChoice, folderId);
    const evidenceTask = 'document.querySelector(\'[aria-label="Project evidence"] form select\')';
    await ui.choose(evidenceTask, 'airk_symbols');
    const evidenceInput = 'document.querySelector(\'[aria-label="Project evidence"] input\')';
    await ui.type(evidenceInput, 'wb_probe');
    await ui.click('Find a symbol');
    const list = 'document.querySelector(\'ul.airk-compact-list[aria-label="Evidence results"]\')';
    const error = 'document.querySelector(\'[aria-label="Project evidence"] [role=alert]\')';
    await browser.observed(list + ' || ' + error);
    const evidenceReply = await reply('search.call');
    if (await browser.evaluate('!!' + error)) report.evidenceFailure = evidenceReply;
    assert.equal(evidenceReply.body.ok, true);
    assert.match(JSON.stringify(evidenceReply.body), /\bwb_probe\b/);
    const rendered = await browser.evaluate(list + '.innerText');
    report.evidenceList = rendered;
    assert.match(rendered, /\bwb_probe\b/);
    assert.match(rendered, /\bcombined2\b/);
    assert.doesNotMatch(rendered, /\bidx_[a-f0-9]{32}\b/);
    report.checks.push({ control: 'Compact list and index name resolution', operation: evidenceReply.operation,
      folder: 'combined2', symbol: 'wb_probe' });

    report.stage = 'empty Help results';
    await visit(entry.origin + '/admin/spaces/service/manage/help', 'AIRK Help');
    const help = 'document.querySelector("form.help-search input[name=question]")';
    await browser.observed(help);
    await browser.evaluate('(() => { const input = ' + help +
      '; input.value = "qzxmvzkqpwzgjxq"; input.dispatchEvent(new Event("input",{bubbles:true})); input.form.requestSubmit(); })()');
    await includes('document.querySelector(".airk-empty-state h3")?.innerText', 'No guides match this question');
    const empty = await reply('search.call');
    assert.equal(empty.body.ok, true);
    const content = empty.body.result.result;
    const search = content.structuredContent ?? JSON.parse(content.content.find(item => item.type === 'text').text);
    assert.deepEqual(search.documents, []);
    assert.deepEqual(search.more, []);
    await browser.evaluate('document.querySelector(".airk-empty-state button").click()');
    await browser.observed('!document.querySelector(".airk-empty-state")');
    report.checks.push({ control: 'Empty state with Browse topics', operation: empty.operation, status: empty.status });

    report.stage = 'original public input';
    assert.deepEqual(observed.input?.catalog_index_setup_apply?.draft, draft.body.result.draft,
      'The Index Library caller must pass the public draft to Technical details');
    report.checks.push({ control: 'Technical details original input', matchesPublicDraft: true });
    assert.equal(overlayError, undefined);
    report.stage = 'passed';
  } catch (error) {
    report.failure = overlayError ?? error.message;
    report.page = await browser.evaluate('({ path: location.pathname, title: document.title, alerts: [...document.querySelectorAll("[role=alert]")].map(alert => alert.innerText), body: document.body?.innerText.slice(0, 800) })')
      .catch(() => undefined);
    throw error;
  } finally {
    await browser.close();
    report.browser = browser.observation;
    report.elapsedSeconds = (performance.now() - start) / 1000;
    await writeFile(receipt, JSON.stringify(report, null, 2) + '\n', { flag: 'wx' });
  }
}
