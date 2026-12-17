// SPDX-License-Identifier: Apache-2.0
// Execute the live Workbench extension against only the native fixture supplied by the I4 runner.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { createReadStream } from 'node:fs';
import { cp, mkdir, mkdtemp, readFile, realpath, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, isAbsolute, join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { launchWindowsBrowserJob } from '../../packages/ui/test/windowsBrowserJob.mjs';
import helpers from '../editor-ui.cjs';
import { seedSweepFiles } from './workbench-browser-control-sweep.mjs';
import { verifyEditorControls, waitForEditorProject } from './workbench-editor-control-sweep.mjs';
import { run as seedBrowserRecipes } from './verify-workbench-browser.mjs';

const repo = fileURLToPath(new URL('../../', import.meta.url));
const q = JSON.stringify;
const one = selector => 'document.querySelector(' + q(selector) + ')';
const exact = (selector, text) => '[...document.querySelectorAll(' + q(selector) + ')].find(node => ' +
  'node.getClientRects().length && (node.getAttribute("aria-label") ?? node.textContent.trim()) === ' + q(text) + ')';

async function sha256(path) {
  const hash = createHash('sha256');
  for await (const bytes of createReadStream(path)) hash.update(bytes);
  return hash.digest('hex');
}

export async function run({ entry, project, client, control, folder, catalogRoot }) {
  const started = performance.now();
  const scratch = await realpath(tmpdir());
  for (const path of [client, control, folder]) {
    const inventory = relative(scratch, await realpath(path));
    assert.ok(inventory && !isAbsolute(inventory) && !inventory.startsWith('..' + sep));
  }
  assert.equal(await realpath(client), join(dirname(await realpath(control)), 'program', 'runtime', 'airk.exe'));
  assert.equal(await sha256(client), process.env.AIRK_VERIFY_CLIENT_SHA256);
  const service = join(dirname(client), 'airksvc.exe');
  assert.equal(await sha256(service), process.env.AIRK_VERIFY_SERVICE_SHA256);
  const finalControls = process.env.AIRK_VERIFY_FINAL_CONTROLS === '1';
  const output = process.env.AIRK_WORKBENCH_EDITOR_RECEIPT;
  assert.ok(output && isAbsolute(output), 'Use a checked, absolute private receipt path');
  const peer = process.env.AIRK_VERIFY_OWNER_PEER;
  if (peer) {
    assert.ok(isAbsolute(peer) && isAbsolute(process.env.AIRK_VERIFY_RUNNER));
    assert.equal(await sha256(peer), process.env.AIRK_VERIFY_OWNER_SHA256);
    assert.equal(await sha256(process.env.AIRK_VERIFY_RUNNER), process.env.AIRK_VERIFY_RUNNER_SHA256);
  }
  const modes = new Set((process.env.AIRK_WORKBENCH_SWEEP ?? '').split(',').filter(Boolean));
  for (const mode of modes) assert.ok(['navigation', 'search', 'tree', 'recipes', 'evidence', 'selectors', 'activity'].includes(mode));
  const seeded = modes.has('tree') || modes.has('evidence') ? await seedSweepFiles({ client, control, folder, project }) : undefined;
  let recipes;
  if (modes.has('recipes')) {
    const recipeReceipt = process.env.AIRK_WORKBENCH_EDITOR_RECIPE_SEED_RECEIPT;
    assert.ok(isAbsolute(recipeReceipt) && dirname(recipeReceipt) === dirname(output) && recipeReceipt !== output);
    await seedBrowserRecipes({ entry, project, client, control, folder, catalogRoot,
      receiptPath: recipeReceipt, sweepModes: new Set(['recipes']), startAgent: false });
    recipes = { control: 'Seed saved searches and a guide through the same private service', file: recipeReceipt };
  }
  const executable = await realpath(process.env.AIRK_VERIFY_CODE);
  const batch = await mkdtemp(join(scratch, 'workbench-editor-'));
  const profile = join(batch, 'userdata');
  const user = join(profile, 'User');
  const extensions = join(batch, 'extensions');
  const development = join(batch, 'extension');
  await mkdir(user, { recursive: true });
  await mkdir(extensions);
  await mkdir(development);
  await writeFile(join(user, 'settings.json'), q({
    'window.dialogStyle': 'custom',
    'files.simpleDialog.enable': finalControls,
    'workbench.enableExperiments': false,
    'telemetry.telemetryLevel': 'off',
    'extensions.autoUpdate': false,
    'extensions.autoCheckUpdates': false,
    'update.mode': 'none',
    'github.gitAuthentication': false,
    'git.enabled': false,
    'chat.disableAIFeatures': true,
  }), { flag: 'wx' });
  const vscode = join(repo, 'packages', 'vscode');
  const manifest = JSON.parse(await readFile(join(vscode, 'package.json'), 'utf8'));
  await cp(join(vscode, 'out'), join(development, 'out'), { recursive: true, errorOnExist: true, force: false });
  await cp(join(vscode, 'images'), join(development, 'images'), { recursive: true, errorOnExist: true, force: false });
  for (const file of manifest.files.filter(file => file.startsWith('node_modules/'))) {
    assert.ok(file.split('/').every(part => /^[a-z0-9_.@-]+$/i.test(part) && part !== '.' && part !== '..'));
    const destination = join(development, file);
    await mkdir(dirname(destination), { recursive: true });
    await cp(join(vscode, file), destination, { errorOnExist: true, force: false });
  }
  await cp(join(repo, 'scripts/ui-review/verify-workbench-extension.cjs'), join(development, 'extension.cjs'));
  await cp(join(repo, 'scripts/ui-review/verify-workbench-fixture-frames.cjs'), join(development, 'verify-workbench-fixture-frames.cjs'));
  await writeFile(join(development, 'package.json'), q({
    name: 'airk-control-verification', publisher: 'iokaio', version: manifest.version,
    engines: manifest.engines, activationEvents: ['onStartupFinished'], main: './extension.cjs',
    contributes: { configuration: manifest.contributes.configuration },
  }), { flag: 'wx' });

  const clientHome = join(batch, 'client-home');
  const environment = helpers.privateClientEnvironment(helpers.privateEditorEnvironment(), clientHome);
  environment.COPILOT_HOME = join(clientHome, '.copilot');
  const privateBatch = await realpath(batch);
  for (const key of ['HOME', 'USERPROFILE', 'COPILOT_HOME', 'CODEX_HOME', 'CLAUDE_CONFIG_DIR']) {
    await mkdir(environment[key], { recursive: true });
    const child = relative(privateBatch, await realpath(environment[key]));
    assert.ok(child && !isAbsolute(child) && !child.startsWith('..' + sep), key + ' must resolve inside private Code scratch');
  }
  delete environment.NODE_OPTIONS;
  delete environment.AIRK_UI_REVIEW_ENTRY;
  Object.assign(process.env, environment, {
    AIRK_VERIFY_CLIENT: client, AIRK_VERIFY_CONTROL: control, AIRK_VERIFY_PROJECT: project, AIRK_VERIFY_FOLDER: folder,
    AIRK_VERIFY_ACTIVATION: join(batch, 'activation.txt'),
  });
  delete process.env.NODE_OPTIONS;
  delete process.env.AIRK_UI_REVIEW_ENTRY;
  const args = ['--disable-workspace-trust', '--new-window', '--user-data-dir', profile,
    '--extensions-dir', extensions, '--shared-data-dir', join(batch, 'shared'),
    '--extensionDevelopmentPath=' + development, '--disable-extensions', '--disable-updates', '--disable-telemetry',
    '--skip-welcome', '--skip-release-notes', '--remote-debugging-port=0',
    '--remote-debugging-address=127.0.0.1', folder];
  const jobObservation = {};
  const job = launchWindowsBrowserJob(executable, args, jobObservation);
  const checks = seeded ? [{ control: 'Queue private indexed source pages', ...seeded }] : [];
  if (recipes) checks.push(recipes);
  const deadline = Date.now() + (modes.size ? 240000 : 90000);
  const { until } = helpers;
  let ui, error;
  let step = 'Open private Code';
  try {
    const debugPath = join(profile, 'DevToolsActivePort');
    const endpoint = await until(() => readFile(debugPath, 'utf8').catch(cause => {
      if (!['ENOENT', 'EBUSY'].includes(cause.code)) throw cause;
    }), 'private Code debugger', 25000);
    const port = Number(endpoint.split(/\r?\n/)[0]);
    assert.ok(Number.isSafeInteger(port) && port > 0 && port <= 65535);
    ui = await helpers.editorUi(port, deadline);
    const panel = 'document.title === "AIRK Workbench" && !!document.querySelector(".wk-shell")';
    const observe = async expression => (await ui.document(panel, expression))?.value;
    const visible = (expression, label) => until(() => observe(expression), label, 15000);
    const ready = target => '!!(' + target + ') && !(' + target + ').disabled';
    const click = async target => {
      await visible(ready(target), 'enabled Workbench control ' + target);
      return ui.dispatch(panel, ready(target), '(' + target + ').click(); true');
    };
    const fill = async (target, value) => {
      await visible(ready(target), 'editable Workbench field ' + target);
      return ui.dispatch(panel, ready(target), '(() => { const input = ' + target + '; input.value = ' + q(value) +
        '; input.dispatchEvent(new Event("input", { bubbles: true })); return true; })()');
    };
    const outside = expression => async () => (await ui.workbench(expression))?.value;
    await until(async () => {
      const status = await readFile(process.env.AIRK_VERIFY_ACTIVATION, 'utf8').catch(error => {
        if (error.code !== 'ENOENT') throw error;
      });
      if (status?.includes('Activation failed')) throw Error(status);
      return status?.includes('Workbench opened');
    }, 'fixture extension activation', 30000);
    if (modes.size) {
      const check = async (name, execute) => {
        step = name;
        try { await execute(); }
        catch (cause) {
          const workbench = await observe('document.body.innerText.slice(0, 4000)').catch(() => undefined);
          const management = await ui.management('document.body.innerText.slice(0, 2500)').catch(() => undefined);
          const native = await ui.workbench(`({
            picker: [...document.querySelectorAll(".quick-input-widget")].filter(node => node.getBoundingClientRect().height)
              .map(node => ({ title: node.querySelector(".quick-input-title")?.textContent,
                rows: [...node.querySelectorAll(".monaco-list-row")].map(row => row.innerText) })),
            notifications: [...document.querySelectorAll(".notification-list-item")].map(node => node.innerText),
            tabs: [...document.querySelectorAll(".tabs-container [role=tab]")].map(node => ({
              label: node.getAttribute("aria-label"), active: node.getAttribute("aria-selected") })),
          })`).catch(() => undefined);
          checks.push({ control: name, error: cause.message.slice(0, 1000), workbench, management: management?.value, native: native?.value });
        }
      };
      if (modes.has('activity')) await check('Open a native recorded session with its agent and date', async () => {
        const gateSession = process.env.AIRK_VERIFY_GATE_SESSION;
        const session = gateSession ?? process.env.AIRK_HOST_CONTROL_TRAIL_SESSION;
        const agent = process.env.AIRK_VERIFY_TRAIL_AGENT ?? 'Codex';
        assert.ok(['Codex', 'Claude Code', 'GitHub Copilot'].includes(agent));
        assert.match(session, /^[a-f0-9]{32}$/);
        const started = Number(process.env.AIRK_VERIFY_TRAIL_STARTED_MS);
        assert.ok(Number.isSafeInteger(started) && started > 0);
        const nav = exact('.wk-shell a, .wk-shell button', 'Activity');
        await waitForEditorProject(observe, until);
        await click(nav);
        await click(exact('main button', 'Find recorded sessions'));
        const roster = one('table[aria-label="Recorded sessions"]');
        const date = 'new Intl.DateTimeFormat(undefined,{dateStyle:"medium",timeStyle:"short"}).format(' + started + ')';
        await visible(roster + '?.innerText.includes(' + q(agent) + ') && ' + roster + '?.innerText.includes(' + date + ')',
          'native first event agent and date');
        await click(exact('table[aria-label="Recorded sessions"] button', 'Session 1'));
        await visible(one('[aria-label="Activity timeline"]') + '?.innerText.includes("Command started")',
          'native recorded session activity');
        const native = gateSession ? JSON.parse(await until(
          () => readFile(join(batch, 'native-trail.json'), 'utf8').catch(cause => {
            if (cause.code !== 'ENOENT') throw cause;
          }), 'native editor trail receipt', 10000)) : undefined;
        checks.push({ control: 'Open a native recorded session with its agent and date', session, agent, native });
      });
      await verifyEditorControls(modes, { ui, observe, click, fill, visible, until, check, receipt: checks });
      if (checks.some(check => check.error)) throw Error('The Code Workbench control sweep recorded failed operations.');
      return;
    }
    const palette = one('button.airk-appearance-toggle[role=switch]');
    step = 'Change the Workbench palette';
    await visible(palette, 'Workbench appearance control');
    await click(palette);
    await visible('document.body.dataset.airkAppearance === "light"', 'light Workbench palette');
    await click(palette);
    await visible('document.body.dataset.airkAppearance === "dark"', 'dark Workbench palette');
    checks.push(step);
    const query = one('form[role=search] input[type=search]');
    await waitForEditorProject(observe, until);
    step = 'Search the selected project for the seeded passage';
    await fill(query, 'wb_probe');
    await click(one('form[role=search] button[type=submit]'));
    const fixturePath = 'api/probe.rs';
    const resultsList = one('ul[aria-label="Search results"]');
    await visible(resultsList + '?.innerText.includes(' + q(fixturePath) + ')', 'fixture result');
    const searchDetails = one('main section.wk-task > details');
    await click(searchDetails + '?.querySelector(":scope > summary")');
    const techDetails = searchDetails + '?.querySelector("details.airk-technical-details")';
    await click(techDetails + '?.querySelector("summary")');
    const searchReceipt = await observe(techDetails + '?.querySelector("pre")?.textContent');
    assert.ok(searchReceipt?.includes(fixturePath), 'Retained native receipt omitted the displayed path');
    checks.push(step, { search_response_sha256: createHash('sha256').update(searchReceipt).digest('hex') });
    await click(searchDetails + '?.querySelector(":scope > summary")');
    step = 'Inspect the indexed search passage';
    await click(one('ul[aria-label="Search results"] [data-help-action=open-citation]'));
    await visible(one('ul[aria-label="Search results"] .passage') + '?.innerText.includes("wb_probe")', 'the indexed passage');
    await click(exact('ul[aria-label="Search results"] .passage button', 'Close'));
    checks.push(step);
    const addPassage = one('ul[aria-label="Search results"] .wk-result-add');
    await click(addPassage);
    await visible(addPassage + '?.getAttribute("aria-pressed") === "true"', 'retained indexed passage');
    checks.push('Add the verified search passage to the draft');

    if (finalControls) {
      const readClipboard = promisify(execFile);
      const observeBytes = path => readFile(path, 'utf8').catch(error => {
        if (error.code !== 'ENOENT') throw error;
      });
      const quickPick = async (label, title) => {
        await until(outside('!!(' + exact('.quick-input-widget [role=option]', label) + ')'), title + ' contains ' + label, 10000);
        await ui.quickPick(label, title);
      };
      const deliveries = ['Copy JSON', 'Copy Markdown', 'Save JSON', 'Save Markdown'];
      for (const [index, delivery] of deliveries.entries()) {
        step = 'Deliver a complete retained Workbench export through ' + delivery;
        try {
          if (delivery.startsWith('Copy') && process.env.AIRK_VERIFY_DESKTOP_CLIPBOARD !== '1') continue;
          if (!await observe(searchDetails + '?.open')) await click(searchDetails + '?.querySelector(":scope > summary")');
          await click(exact('main section.wk-task > details button', 'Export…'));
          await quickPick('Complete retained result', 'Workbench export');
          await quickPick(delivery, 'Copy or save Workbench export');
          const count = process.env.AIRK_VERIFY_DESKTOP_CLIPBOARD === '1' ? index + 1 : index - 1;
          const nativePath = join(batch, 'native-export-' + count + '.json');
          const native = JSON.parse(await until(() => observeBytes(nativePath), 'verified native ' + delivery + ' response', 10000));
          const digest = value => createHash('sha256').update(value).digest('hex');
          const format = delivery.endsWith('JSON') ? 'json' : 'markdown';
          assert.equal(native.selection.mode, 'complete');
          assert.equal(native.format, format);
          assert.ok(native.text.includes('api/probe.rs'));
          if (delivery.startsWith('Copy')) {
            await until(async () => {
              const result = await readClipboard('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command',
                '[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false);[Console]::Write((Get-Clipboard -Raw))'],
              { windowsHide: true, maxBuffer: 1048576, timeout: 4000 });
              return result.stdout === native.text;
            }, 'actual Code clipboard export bytes', 8000);
          } else {
            const extension = format === 'json' ? 'json' : 'md';
            const target = join(batch, 'retained.' + extension);
            const dialog = await until(async () => {
              const result = await ui.workbench('(() => { const widget = document.querySelector(".quick-input-widget");'
                + 'return /^Save(?: Workbench export| As)?$/i.test(widget?.querySelector(".quick-input-title")?.innerText.trim())'
                + ' && !!widget.querySelector("input:focus"); })()');
              return result?.value ? result : undefined;
            }, 'private save destination input', 10000);
            const input = 'document.querySelector(".quick-input-widget input:focus")';
            await dialog.client.evaluate(dialog.context, '(' + input + ').select()');
            await dialog.client.call('Input.insertText', { text: target });
            await until(outside(input + '?.value === ' + q(target)), 'exact checked private save path', 5000);
            await dialog.client.call('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
            await dialog.client.call('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
            assert.equal(await until(() => observeBytes(target), 'written private export file', 10000), native.text);
          }
          checks.push({ control: delivery + ' delivers the complete native export', sha256: digest(native.text) });
        } catch (error) {
          const state = await ui.workbench('({ picker: document.querySelector(".quick-input-widget .quick-input-title")?.textContent,'
            + 'notifications: [...document.querySelectorAll(".notification-list-item")].map(item => item.innerText) })');
          checks.push({ control: delivery, error: error.message, native: state?.value });
          const dialog = await ui.workbench('!!document.querySelector(".quick-input-widget input:focus")');
          if (dialog?.value) {
            await dialog.client.call('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
            await dialog.client.call('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
          }
        }
      }
    }
    step = 'Export the scoped retained result and select rows';
    if (!await observe(searchDetails + '?.open')) await click(searchDetails + '?.querySelector(":scope > summary")');
    await click(exact('main section.wk-task > details button', 'Export…'));
    await until(outside('!!(' + exact('.quick-input-widget [role=option]', 'Select rows') + ')'), 'native export scope', 10000);
    await ui.quickPick('Select rows', 'Workbench export');
    await until(outside(one('.quick-input-widget .quick-input-title') + '?.textContent.includes("Choose the loaded rows")'), 'native export rows', 12000);
    checks.push(step);
    const nativeWidget = await ui.workbench('document.title');
    await nativeWidget.client.call('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
    await nativeWidget.client.call('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
    await until(outside(one('.quick-input-widget .quick-input-title') + '?.textContent.includes("Filter selected rows")'), 'native export text filter', 12000);
    checks.push('Native export filter InputBox');
    await nativeWidget.client.call('Input.insertText', { text: 'wb_probe' });
    await nativeWidget.client.call('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
    await nativeWidget.client.call('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
    await until(outside('!!(' + exact('.quick-input-widget [role=option]', 'Save JSON') + ')'), 'native export delivery choices', 12000);
    checks.push('Native export delivery QuickPick');
    await nativeWidget.client.call('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
    await nativeWidget.client.call('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
    await until(outside('!document.querySelector(".quick-input-widget input:focus")'), 'return to Workbench after export cancellation', 8000);
    checks.push('Cancel export returns to Workbench without delivering bytes');
    step = 'Read Evidence in the current window scope';
    const rail = label => '[...document.querySelectorAll(\'nav[aria-label="Workbench pages"] a\')].find(node => node.getClientRects().length && node.querySelector(".wk-nav-label")?.textContent.trim() === ' + q(label) + ')';
    const activeRail = label => '(' + rail(label) + ')?.getAttribute("aria-current") === "page"';
    await click(rail('Evidence'));
    await visible(activeRail('Evidence'), 'active Evidence');
    const evidenceForm = one('.wk-work form:has(select):has(input)');
    await fill(evidenceForm + '.querySelector("input")', 'wb_probe');
    await click(evidenceForm + '.querySelector("button[type=submit]")');
    await visible(one('.wk-work') + '?.innerText.includes(' + q(fixturePath) + ')', 'scoped Evidence result');
    checks.push(step);
    await click(rail('Records'));
    await visible(activeRail('Records'), 'active Records');
    checks.push('Records opens under its own route');

    step = 'Confirm and reopen an actual saved review';
    await click(exact('[aria-label="Records"] button', 'New decision'));
    const review = one('[aria-label="Review decisions"]');
    const note = 'Harbor survey confirms the indexed probe.';
    const noteEditor = review + '?.querySelector("textarea")';
    if (finalControls) {
      const folder = review + '?.querySelector("label select")';
      await visible(folder + '?.selectedOptions[0]?.textContent === "combined2"', 'qualified review folder');
      await ui.dispatch(panel, '!!(' + review + ')', '(() => { const select = ' + review + '.querySelector("form select");'
        + 'select.value = "accept_wording"; select.dispatchEvent(new Event("change",{bubbles:true})); return true; })()');
    }
    const reviewCitations = one('[aria-label="Citations selected for this decision"]');
    await visible(reviewCitations + '?.innerText.includes("api/probe.rs · line")', 'exact selected citation before native confirmation');
    await fill(review + '?.querySelector("input")', 'Harbor QA');
    await fill(noteEditor, note);
    const submitReview = review + '?.querySelector("form button")';
    await click(submitReview);
    await ui.confirm('Cancel', ['Harbor QA']);
    await visible(submitReview + ' && !' + submitReview + '.disabled', 'cancelled save leaves the review editable');
    checks.push('Cancel review confirmation leaves the draft intact');
    assert.equal(await observe(noteEditor + '.value'), note);
    await click(submitReview);
    await ui.confirm('Confirm save', ['Harbor QA']);
    const savedReview = one('[aria-label="Saved decision outcome"]');
    await visible(savedReview + '?.innerText.includes("Decision saved with 1 citation.")', 'native saved review result');
    await visible(savedReview + '?.innerText.includes("api/probe.rs · line")', 'native saved citation location');
    checks.push('Confirm save persists the exact review and its selected citation');
    await click(exact('[aria-label="Records"] button', 'Close decision form'));
    await click(exact('[aria-label="Records"] button', 'Back to first page'));
    await click(exact('table[aria-label="Saved records"] tbody a', 'Review note'));
    const selected = one('[aria-label="Selected record"]');
    await click(exact('[aria-label="Selected record"] button', 'Open saved decision'));
    await visible(selected + '?.innerText.includes(' + q(note) + ')', 'native saved review text');
    checks.push('List and reopen the saved decision with exact note text');
    if (finalControls) {
      await click(exact('[aria-label="Selected record"] button', 'Open receipt'));
      await visible(selected + '?.innerText.includes("Accept wording · Harbor QA")', 'stored disposition and reviewer');
      await click(exact('[aria-label="Receipt citations"] button', 'Open source'));
      await until(outside('[...document.querySelectorAll(".tabs-container [role=tab]")].some(tab => '
        + 'tab.getAttribute("aria-selected") === "true" && (tab.getAttribute("aria-label") ?? tab.textContent).includes("probe.rs"))'),
      'opened verified saved source', 12000);
      checks.push({ control: 'Show saved citations and open the scoped original snapshot', path: 'api/probe.rs', folder: 'combined2' });
      const tab = exact('.tabs-container [role=tab]', 'AIRK Workbench');
      const picked = await ui.workbench('(() => { const bounds = (' + tab + ')?.getBoundingClientRect();'
        + 'return bounds?.width ? { x: bounds.x + bounds.width / 2, y: bounds.y + bounds.height / 2 } : null; })()');
      assert.ok(picked?.value);
      const press = { ...picked.value, button: 'left', clickCount: 1 };
      await picked.client.call('Input.dispatchMouseEvent', { type: 'mousePressed', ...press });
      await picked.client.call('Input.dispatchMouseEvent', { type: 'mouseReleased', ...press });
      await until(outside('(' + tab + ')?.getAttribute("aria-selected") === "true"'), 'Workbench after opening the citation', 12000);
      await click(rail('Search'));
    } else await click(rail('Search'));

    if (peer) {
      step = 'Preview and send to the deterministic editor peer';
      const collapsed = one('.chat-closed button');
      if (await observe('Boolean(' + collapsed + ')')) await click(collapsed);
      await click(one('[data-help-action=check-helper]'));
      const chooser = one('select[data-help-action=client]');
      await visible('[...(' + chooser + '?.options ?? [])].some(option => option.value === "claude")', 'deterministic editor picker');
      const choose = (target, value) => ui.dispatch(panel, '!!(' + target + ') && !(' + target + ').disabled',
        '(() => { const field = ' + target + '; field.value = ' + q(value) +
        '; field.dispatchEvent(new Event("change", { bubbles: true })); return true; })()');
      await choose(chooser, 'claude');
      const level = one('select[data-help-action=permission-level]');
      await visible(level + '?.getClientRects().length', 'native editing policy selector');
      await choose(level, 'ask_before_editing');
      const options = one('details.wk-conversation-options');
      if (!await observe(options + '?.open')) await click(options + '.querySelector("summary")');
      await visible(options + '?.innerText.includes("In effect: Ask before editing.")', 'reviewed Ask before editing policy');
      const ackButton = exact('.wk-agent button', 'I acknowledge the Full access risk');
      const saveButton = exact('.wk-conversation-options button', 'Save for this agent');
      const clearButton = exact('.wk-conversation-options button', 'Clear saved level');
      const revokeButton = exact('.wk-conversation-options button', 'Revoke Full access acknowledgement');
      if (finalControls) {
        await choose(level, 'full_access');
        await visible('!!(' + ackButton + ')', 'native Full access draft requires acknowledgement');
        await choose(level, 'ask_before_editing');
        await visible('!(' + ackButton + ') && ' + options + '?.innerText.includes("Ask before editing")',
          'native Ask preference returned before Save');
        await click(saveButton);
        await visible('!!(' + clearButton + ')', 'persisted editing level');
        checks.push('Save for this agent persists Ask before editing');
        await click(clearButton);
        await visible('!(' + clearButton + ')', 'cleared editing level');
        checks.push('Clear saved level clears the native agent preference');
        await choose(level, 'ask_before_editing');
        await visible(options + '?.innerText.includes("In effect: Ask before editing.")', 'native Ask before editing access');
        checks.push('Editing level picker applies verified Ask before editing');
      }
      const prompt = one('textarea[data-help-action=message]');
      const prepare = one('[data-help-action=prepare-turn]');
      const send = one('[data-help-action=send-turn]');
      await fill(prompt, 'Check the isolated fixture.');
      await visible(send + '?.disabled', 'Send remains disabled before a verified preview');
      await click(prepare);
      await visible(one('section[aria-label="Outgoing message"]') + '?.innerText.includes("Check the isolated fixture.") && !' + send + '.disabled',
        'frozen outgoing prompt');
      if (finalControls) {
        await visible(one('.wk-agent dl.reviewed') + '?.innerText.includes("Off. The terminal Workbench can allow them with /subagents on.")',
          'sub-agents off note in review');
        checks.push('Editor turns keep sub-agents off and state the terminal command in the review');
      }
      checks.push('Preview shows the frozen message for the deterministic recipient');
      await click(send);
      await visible(one('[aria-label="Current turn"]') + '?.innerText.includes("fixture cwd verified")', 'deterministic native reply');
      checks.push('Send reaches only the deterministic peer in the reviewed folder');
      if (finalControls) {
        const agentTab = label => '[...document.querySelectorAll(".wk-agent-tabs button")].find(node => node.getClientRects().length && (node.textContent.trim() === '
          + q(label) + ' || node.textContent.trim().startsWith(' + q(label + ' (') + ')))';
        await click(agentTab('Tool activity'));
        await visible(one('section[aria-label="Recorded tool activity"]'), 'deterministic tool activity');
        await click(agentTab('Conversation'));
        await visible(one('[aria-label="Current turn"]') + '?.innerText.includes("fixture cwd verified")',
          'live turn remains available after viewing Tool activity');
        assert.equal(await observe('!!document.querySelector(\'[aria-label="Permission request"]\')'), false);
        checks.push('Tool activity observes the deterministic turn without a pending write prompt');
      }
      const stop = one('[data-help-action=stop-turn]');
      await click(stop);
      await visible('!(' + stop + ') || (' + stop + ').disabled', 'settled deterministic turn');
      checks.push('Stop settles the addressed deterministic turn');

      step = 'Full access confirmation and acknowledgement';
      await choose(level, 'full_access');
      await click(ackButton);
      const warning = 'Full access lets the agent edit files';
      await until(outside(one('.monaco-dialog-box') + '?.innerText.includes(' + q(warning) + ')'), 'trusted Full access modal', 10000);
      await ui.confirm('Cancel', [warning]);
      await visible('!!(' + ackButton + ')', 'cancel retains the unacknowledged policy');
      checks.push('Cancel leaves Full access unacknowledged');
      await click(ackButton);
      await ui.confirm('Acknowledge Full access', [warning]);
      if (!await observe(options + '?.open')) await click(options + '.querySelector("summary")');
      await visible('!!(' + revokeButton + ')', 'accepted Full access policy');
      checks.push('Confirm acknowledges Full access in the private native policy');
      await click(revokeButton);
      await visible('!!(' + ackButton + ')', 'revoked Full access policy');
      checks.push('Revoke removes Full access acknowledgement');
      if (finalControls) {
        if (!await observe(options + '?.open')) await click(options + '.querySelector("summary")');
        await choose(one('select[data-help-action=activity-skill]'), 'Help chat');
        await visible(one('.wk-agent') + '?.innerText.includes("Read only. Release documentation only.")', 'read-only Help policy');
        await click(prepare);
        await visible(send + '?.disabled', 'read-only Help cannot Send through the deterministic fixture');
        checks.push('Read-only Help displays the documentation-only boundary with no Send');
      }
    }
  } catch (cause) {
    const visible = await ui?.document('!!document.querySelector(".wk-shell")',
      'document.querySelector(".wk-shell")?.innerText.slice(0, 6000)').catch(() => undefined);
    error = { step, message: cause.message.slice(0, 1000), visible: visible?.value };
  } finally {
    ui?.close();
    await job.drain(true);
    await writeFile(output, q({
      schema: 1, surface: 'VS Code Workbench', checks, failure: error, job: jobObservation,
      fixture: { control, service, port: Number(entry.port), profile }, elapsed_ms: Math.round(performance.now() - started),
    }, null, 2) + '\n', { flag: 'wx' });
  }
  if (error) throw Error(error.step + '. ' + error.message);
}
