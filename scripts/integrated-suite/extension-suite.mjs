// SPDX-License-Identifier: Apache-2.0
// The extension in a real VS Code window with a private profile. The pages are
// checked with the steps of scripts/ui-review/editor-steps.mjs; the cases here
// add what only a window shows: views, commands, notifications, the editor, a
// setup review, a stopped service, an update and a removal. Invoke-ExtensionSuite.ps1 starts it and checks its inputs.
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { access, cp, mkdir, readFile, readdir, rename, stat, writeFile } from 'node:fs/promises';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { promisify } from 'node:util';
import { named } from '../ui-review/admin-steps.mjs';
import { editorSteps } from '../ui-review/editor-steps.mjs';
import { workbenchExpressionJourney, workbenchSteps } from '../ui-review/workbench-steps.mjs';
import { EXTENSION, installExtension, openWindow, privateEditor, removeExtension } from './editor-window.mjs';

const execute = promisify(execFile), sha = bytes => createHash('sha256').update(bytes).digest('hex'), text = value => JSON.stringify(value);
const NOT_INSTALLED = 'AIRK is not installed on this computer.', NATIVE_OFF = { 'airk.runtime.nativeExecution': false };
/** What a review offers on a computer without AIRK, and for an installed AIRK of another version. */
const INSTALL = ['Choose shortcut'], CHANGE = ['Upgrade', 'Replace', 'Repair', 'Continue setup'];
const absent = path => access(path).then(() => false, error => error.code === 'ENOENT');
/** What a review must leave as it is: the record of the installation, its programs and the running services. It asks no AIRK, because an earlier one has other commands. */
async function installation({ input }) {
  const pointer = await readFile(join(process.env.LOCALAPPDATA, 'AIRK', 'install-pointer', 'current.json'), 'utf8').catch(error => { if (error.code !== 'ENOENT') throw error; return null; });
  // A name that no process has would end the command with exit code 1.
  const services = (await execute('pwsh', ['-NoProfile', '-NonInteractive', '-Command', 'Get-Process | Where-Object Name -eq airksvc | Sort-Object Id | ForEach-Object { "$($_.Id) $($_.StartTime.Ticks) $($_.Path)" }'], { windowsHide: true })).stdout, files = [];
  if (input.airk) for (const entry of await readdir(dirname(dirname(input.airk)), { recursive: true, withFileTypes: true })) {
    const path = join(entry.parentPath, entry.name);
    if (entry.isFile()) files.push([path, (await stat(path)).mtimeMs, sha(await readFile(path))]);
  }
  return { pointer, services, files: files.sort(([a], [b]) => a < b ? -1 : 1) };
}
/** The process that answers now, or null while the service is stopped. */
const instance = async cli => { const { service } = await cli('service', 'status'); return service.state === 'running' ? service.health.instance : null; };
const shown = selector => `document.querySelector(${text(selector)})?.checkVisibility()`;

/** A copy of an installed extension with another version and a mark that its Workbench page shows, sealed as the package is. */
export async function nextVersion(from, to, version) {
  await cp(from, to, { recursive: true });
  const manifest = JSON.parse(await readFile(join(to, 'package.json'), 'utf8')), inventory = JSON.parse(await readFile(join(to, 'airk-update.json'), 'utf8'));
  delete manifest.__metadata;
  manifest.version = inventory.version = version;
  inventory.package_manifest = JSON.stringify(manifest);
  const assets = join(to, 'out/views/assets.js'), source = await readFile(assets, 'utf8'), start = source.indexOf('exports.views = ') + 'exports.views = '.length;
  const views = JSON.parse(source.slice(start, source.lastIndexOf(';')));
  for (const view of Object.values(views)) view.script += `\ndocument.documentElement.dataset.version = ${text(version)};\n`;
  await writeFile(assets, `${source.slice(0, start)}${JSON.stringify(views)};\n`);
  await writeFile(join(to, 'package.json'), inventory.package_manifest);
  for (const name of ['package.json', 'out/views/assets.js']) inventory.files[name] = sha(await readFile(join(to, name)));
  await writeFile(join(to, 'airk-update.json'), JSON.stringify(inventory));
}
/** What VS Code records when it replaces the installed version of an extension. */
export async function register(extensions, folder, version) {
  const file = join(extensions, 'extensions.json'), partial = `${file}.partial`, entries = JSON.parse(await readFile(file, 'utf8').catch(() => '[]')).filter(entry => entry.identifier.id.toLowerCase() !== EXTENSION);
  const { pathname } = pathToFileURL(folder);
  entries.push({ identifier: { id: EXTENSION }, version, location: { $mid: 1, path: decodeURIComponent(pathname), scheme: 'file' }, relativeLocation: basename(folder), metadata: { installedTimestamp: Date.now(), source: 'vsix' } });
  await writeFile(partial, JSON.stringify(entries));
  await rename(partial, file);
}
/** How long the installer may take to unpack itself and to look at the computer. */
const INSTALLER = { patience: 120_000 };
const later = version => version.replace(/\d+$/, patch => String(Number(patch) + 1));
/** The icon in the Activity Bar that shows the folder list. */
const showFolders = window => window.user.press(`[...document.querySelectorAll('.activitybar a.action-label')].find(node => node.getAttribute('aria-label')?.startsWith('AIRK'))`);

/**
 * Each case gets `c`: `own`, a new private editor; `open`, which opens a window in it; `extension`, the folder of the
 * installed candidate; `version`;
 * `input`, what the run got; and with an installed service also `cli`, `journey` and `root`, the source folder of `journey.folder`.
 */
export const CASES = {
  /** A computer without AIRK: the extension activates, offers setup once, and does nothing after Not now. */
  async setup(c) {
    const installHome = join(c.own.directory, 'empty-home'), workspace = join(c.own.directory, 'workspace');
    await mkdir(installHome); await mkdir(workspace);
    // The test mode of VS Code runs the extension from its folder; only there it can look for AIRK in another home.
    const open = () => c.open({ workspace, development: c.extension, installHome });
    let window = await open();
    await window.notification(NOT_INSTALLED);
    await window.capture('offer');
    await window.answer(NOT_INSTALLED, 'Not now');
    await window.noNotification(NOT_INSTALLED);
    await showFolders(window);
    await (await window.page('folders')).says('Set up AIRK');
    await window.command('AIRK: Open Workbench');
    await (await window.page('workbench')).says('Set up AIRK');
    await window.capture('declined');
    await window.close();
    window = await open();
    await showFolders(window);
    await (await window.page('folders')).says('Set up AIRK');
    await window.noNotification(NOT_INSTALLED);
    assert.deepEqual(await readdir(installHome), [], 'Nothing was installed after Not now');
  },
  /** A newer version of the extension takes over the open views, and the window stays open. */
  async update(c) {
    const next = later(c.version), folder = join(c.own.extensions, `${EXTENSION}-${next}`), stage = join(c.own.directory, 'next');
    await nextVersion(c.extension, stage, next);
    const window = await c.open();
    await window.command('AIRK: Open Admin');
    await window.command('AIRK: Open Workbench');
    const workbench = await window.page('workbench'), admin = await window.page('admin');
    await workbench.says('Turn on native execution');
    await rename(stage, folder);
    await register(c.own.extensions, folder, next);
    for (const page of [workbench, admin]) await page.user.see(`document.documentElement.dataset.version === ${text(next)}`, { patience: 60_000 });
    await workbench.says('Turn on native execution');
    await window.capture('updated');
    assert.equal(await window.evaluate(`document.querySelectorAll('.tab[aria-label*="AIRK Admin"]').length`), 1, 'Admin has one tab');
  },
  /** The three views on the installed service: the folder list, the Workbench in the Secondary Side Bar and the Admin tab. */
  async views(c) {
    const steps = editorSteps(c.cli, c.journey), window = await c.open();
    await showFolders(window);
    const folders = await window.page('folders');
    await steps.folders(folders);
    await steps.folder(folders, c.journey.folder);
    const workbench = await window.page('workbench');
    await steps.chosen(workbench, c.journey.folder);
    assert.ok(await window.evaluate(shown('.part.auxiliarybar')), 'The Workbench opens in the Secondary Side Bar');
    await window.capture('workbench');
    await window.command('AIRK: Open Admin');
    await steps.admin(await window.page('admin'));
    await window.capture('admin');
  },
  /** The whole investigation in the side bar of a first visit, up to the original in the editor beside the list. */
  async investigation(c) {
    const steps = editorSteps(c.cli, c.journey), window = await c.open();
    await window.command('AIRK: Open Workbench');
    const workbench = await window.page('workbench'), answer = await steps.investigate(workbench);
    await window.capture('investigation');
    const { file, lines } = await steps.original(workbench, answer, original => readFile(original, 'utf8')), source = await readFile(file, 'utf8'), cited = source.split(/\r?\n/).slice(lines.start - 1, lines.end);
    // The profile of this case puts the whole path of the active editor in the title.
    await window.user.see(`document.title.toLowerCase().includes(${text(file.toLowerCase())})`);
    // VS Code counts the characters of the selection, with the line ends between them.
    const selected = cited.reduce((sum, line) => sum + [...line].length, (cited.length - 1) * (source.includes('\r\n') ? 2 : 1));
    await window.user.see(`document.querySelector('.statusbar').innerText.replace(/\\s+/g, ' ').includes(${text(`Ln ${lines.end}, Col ${cited.at(-1).length + 1} (${selected} selected)`)})`);
    assert.ok(await window.evaluate(shown('.part.auxiliarybar')) && await window.evaluate(shown('.part.editor .monaco-editor')), 'The Workbench stays beside the editor');
    await steps.list(workbench, answer);
    await window.capture('original');
  },
  /** An expression in the installed Find view keeps the host's citations and paging. */
  async 'search-expression'(c) {
    const args = ['search', 'root', '--kind', 'text', '--language', 'python',
      '--exclude-ext', '.md', '--limit', '4', '--in', c.journey.scope];
    const first = await c.cli(...args);
    assert.ok(first.continuation, 'The expression fixture needs a second page');
    const second = await c.cli(...args, '--continue', first.continuation);
    const window = await c.open();
    await window.command('AIRK: Open Workbench');
    const { user, browser } = await window.page('workbench');
    await workbenchExpressionJourney(user, browser, c.journey.scope.replace(/^(folder|group):/, ''),
      first.results, second.results);
  },
  /** The service stops and starts again under an open window, and then restarts. */
  async service(c) {
    const { cli, journey } = c, steps = editorSteps(cli, journey), window = await c.open(), AGAIN = { patience: 60_000 };
    try {
      await window.command('AIRK: Open Workbench');
      const workbench = await window.page('workbench'), { user, browser } = workbench, work = workbenchSteps(user, browser), answer = await cli('search', journey.question, '--in', journey.scope);
      /** The rows of one access are marked, so that their end is seen. */
      const mark = () => browser.evaluate(`(window.airkRows = [...document.querySelectorAll('.ev-row')]).length > 0`);
      const kept = `window.airkRows.every(row => row.isConnected)`, gone = `window.airkRows.every(row => !row.isConnected)`;
      await work.choose(journey.scope.replace(/^(folder|group):/, ''));
      await work.find(journey.question);
      await steps.list(workbench, answer);
      assert.ok(await mark());
      const first = await instance(cli);
      await cli('service', 'stop');
      assert.equal(await instance(cli), null, 'The service is stopped before the preview read');
      // A preview reads more evidence without replacing the result rows.
      await user.press(`[...document.querySelectorAll('button.ev-row-open')].find(node => node.checkVisibility())`);
      try {
        await workbench.says('AIRK does not answer.');
      } catch (error) {
        // Preserve observations while the service is still stopped. Any later banner leaves the case failed.
        const observe = async () => ({
          notices: await browser.evaluate(`[...document.querySelectorAll('[role="status"], [role="alert"], .ev-service-banner')]
            .filter(node => node.checkVisibility()).map(node => node.innerText.trim())`),
          page: await workbench.text(),
          stopped: await instance(cli) === null,
        });
        try {
          await window.capture('stopped-at-deadline');
          const atDeadline = await observe();
          const clock = performance.now();
          const appeared = await workbench.says('AIRK does not answer.').then(() => true, () => false);
          const later = await observe();
          await window.capture('stopped-after-observation');
          error.stack += `\nStopped editor observation: ${text({ atDeadline, later, appeared, extraMs: Math.round(performance.now() - clock) })}`;
        } catch (observation) { error.stack += `\nStopped editor observation failed: ${observation.message}`; }
        throw error;
      }
      assert.ok(await browser.evaluate(kept), 'The results stay under the banner while the service is stopped');
      await window.capture('stopped');
      await user.press(named('Start service'));
      await user.see(gone, AGAIN);
      await steps.again(workbench, AGAIN);
      await steps.list(workbench, answer);
      const second = await instance(cli);
      assert.ok(second && second !== first, 'Start service started another process');
      await window.capture('started');
      assert.ok(await mark());
      await cli('service', 'restart');
      await user.see(gone, AGAIN);
      await steps.again(workbench, AGAIN);
      await steps.list(workbench, answer);
      assert.notEqual(await instance(cli), second);
      await window.command('AIRK: Open Admin');
      await steps.admin(await window.page('admin'));
      await window.capture('restarted');
    } finally { if (await instance(cli) === null) await cli('service', 'start'); }
  },
  /** Setup reads what it would do, is declined, and is opened again later. The computer stays as it was. */
  async review(c) {
    const offers = c.input.airk ? CHANGE : INSTALL, before = await installation(c), window = await c.open(), offered = `(${offers.map(name => named(name)).join(' ?? ')})`;
    assert.equal(before.pointer === null, !c.input.airk, 'Name the installed AIRK, or use an account without one');
    if (!c.input.airk) { await window.notification(NOT_INSTALLED); await window.answer(NOT_INSTALLED, 'Not now'); }
    async function readAndDecline(label) {
      await window.command('AIRK: Set Up or Repair AIRK');
      const admin = await window.page('admin'), { user } = admin, ask = ['Review setup', 'Review upgrade', 'Review repair'].map(name => named(name)).join(' ?? ');
      // Setup reviews by itself when AIRK cannot be used. Otherwise the user asks for it.
      const reading = `[...document.querySelectorAll('button')].some(button =>
        button.checkVisibility() && button.disabled && button.innerText.trim() === 'Reading')`;
      const state = await user.see(`${offered} ? 'offered' : (${reading}) ? 'reading' : (${ask}) ? 'ask' : false`, INSTALLER);
      if (state === 'ask') await user.press(ask, INSTALLER);
      if (state !== 'offered') await user.see(offered, INSTALLER);
      // A notification would cover the buttons.
      if (await window.evaluate(`Boolean(document.querySelector('.notification-toast'))`)) await window.command('Notifications: Clear All Notifications');
      await user.press(named('View setup details'));
      const folders = await user.see(`(all => all.length === 5 && all)([...document.querySelectorAll('#setup-details dd')].map(node => node.innerText))`);
      if (!c.input.airk) for (const folder of folders) assert.ok(await absent(folder), `The review made ${folder}`);
      await window.capture(label);
      if (!c.input.airk) { await user.press(named('Choose shortcut')); await user.press(named('Cancel')); }
      await user.press(named('Not now'));
      await window.user.see(`!document.querySelector('.tab[aria-label*="AIRK Admin"]')`);
      assert.deepEqual(await installation(c), before, 'A review changes nothing');
      return folders;
    }
    const first = await readAndDecline('review');
    assert.deepEqual(await readAndDecline('review-later'), first);
  },
  /** VS Code removes the extension. AIRK and its indexes work on without it. */
  async removal(c) {
    const { cli, journey } = c, search = () => cli('search', journey.question, '--in', journey.scope), before = await search(), serving = await instance(cli), window = await c.open();
    assert.ok(before.results.length && serving, 'The service runs and answers the question');
    await showFolders(window);
    await (await window.page('folders')).says(journey.folder);
    await removeExtension(c.own);
    await window.command('Developer: Reload Window');
    await window.user.see(`document.querySelector('.activitybar a.action-label') && ![...document.querySelectorAll('.activitybar a.action-label')].some(node => node.getAttribute('aria-label')?.startsWith('AIRK'))`, { patience: 60_000 });
    await window.capture('removed');
    const after = await search();
    assert.deepEqual([after.members, after.results], [before.members, before.results], 'The CLI gives the same answer without the extension');
    assert.equal(await instance(cli), serving, 'The same service process answers');
  },
  /** Map change from a selected symbol: with its keys, and from the Command Palette after an edit that is not saved. */
  async 'map-change'(c) {
    const { journey } = c, file = join(c.root, journey.source), column = (await readFile(file, 'utf8')).split('\n')[journey.line - 1].indexOf(journey.symbol) + 1;
    assert.ok(column > 0, `${journey.symbol} is not on line ${journey.line} of ${journey.source}`);
    const steps = editorSteps(c.cli, journey), window = await c.open({ workspace: c.root, goto: `${file}:${journey.line}:${column}` });
    const status = words => window.user.see(`document.querySelector('.statusbar').innerText.includes(${text(words)})`);
    await status(`Ln ${journey.line}, Col ${column}`);
    await window.keys('d', 'KeyD', 2);
    await status(`(${journey.symbol.length} selected)`);
    await window.keys('k', 'KeyK', 2);
    await window.keys('m', 'KeyM', 1);
    const mapped = async unsaved => {
      const page = await window.page('workbench');
      try { await steps.mapped(page, { unsaved }); }
      catch (error) {
        if (!error.message.includes('The press did not click') || !error.message.includes('citations')) throw error;
        try {
          await window.capture(unsaved ? 'map-unsaved-press-miss' : 'map-press-miss');
          const hit = await page.browser.evaluate(`(() => {
            const node = window.personPress?.node;
            if (!node?.isConnected || node.disabled || !node.checkVisibility()) return null;
            const { x, y, width, height } = node.getBoundingClientRect();
            node.focus();
            return { x, y, width, height, active: document.activeElement === node, label: node.innerText };
          })()`);
          const frame = await page.size();
          const windowHit = hit && frame ? await window.evaluate(`(() => {
            const node = document.elementFromPoint(${frame.x + hit.x + hit.width / 2}, ${frame.y + hit.y + hit.height / 2});
            return node && { tag: node.tagName, id: node.id, className: String(node.className), role: node.getAttribute('role') };
          })()`) : null;
          let keyboardOpenedDialog = false;
          if (hit?.active) {
            await page.user.key('Enter');
            keyboardOpenedDialog = await page.user.see(`!!document.querySelector('.ev dialog[open] pre')`)
              .then(() => true, () => false);
          }
          if (keyboardOpenedDialog) await window.capture(unsaved ? 'map-unsaved-keyboard-preview' : 'map-keyboard-preview');
          error.stack += `\nCitation press observation: ${text({ hit, frame, windowHit, keyboardOpenedDialog })}`;
        } catch (observation) { error.stack += `\nCitation press observation failed: ${observation.message}`; }
        throw error;
      }
    };
    await mapped(false);
    // A space before the line, which stays unsaved. The saved line keeps its number.
    await window.command('View: Focus Active Editor Group');
    await window.user.key('Home');
    await window.user.key(' ');
    await window.user.see(`document.querySelector('.tab.active').classList.contains('dirty')`);
    await window.keys('g', 'KeyG', 2);
    await window.user.see(`document.activeElement.matches('.quick-input-widget input')`);
    for (const character of `${journey.line}:${column + 1}`) await window.user.key(character);
    await window.user.key('Enter');
    await status(`Ln ${journey.line}, Col ${column + 1}`);
    await window.command('AIRK: Map Change');
    await mapped(true);
    await window.capture('unsaved');
  },
  /** An extension of an earlier release is replaced by the candidate; the window shows the candidate after a reload. */
  async upgrade(c) {
    await installExtension(c.own, c.input.previousVsix, c.input.previousVersion);
    const window = await c.open();
    await installExtension(c.own, c.input.vsix, c.version);
    await window.command('Developer: Reload Window');
    await showFolders(window);
    await (await window.page('folders')).says(c.journey.folder);
    await window.capture('upgraded');
  },
};
/** The cases that need no installed AIRK. They never look at one either. */
export const WITHOUT_AIRK = ['setup', 'update'];
/** The case that runs without an installed AIRK, or with one of another version. */
export const EITHER = ['review'];
/** The settings of a case, on top of those that every private window has. */
const SETTINGS = { update: NATIVE_OFF, investigation: { 'window.title': '${activeEditorLong}' } };
/** The case that installs the extension itself. */
const INSTALLS = ['upgrade'];

/** Runs the cases one after another, each in a private editor of its own, and returns one receipt for each. */
export async function runCases(names, { editor, directory, install, more = {} }) {
  const receipts = [];
  for (const name of names) {
    const started = performance.now(), captures = [], receipt = { case: name, captures };
    let window;
    try {
      const own = await privateEditor({ editor, directory: join(directory, name), settings: SETTINGS[name] ?? {} });
      const installed = INSTALLS.includes(name) ? {} : await install(own);
      const open = async options => {
        const opened = window = await openWindow(own, options);
        return { ...opened, async capture(label) { captures.push(`${label}.png`); await opened.capture(join(own.directory, `${label}.png`)); } };
      };
      await CASES[name]({ ...more, ...installed, own, open });
      receipt.result = 'passed';
    } catch (error) {
      Object.assign(receipt, { result: 'failed', error: error.stack });
      if (name !== 'search-expression') {
        await window?.capture(join(directory, name, 'failure.png')).catch(() => {});
      }
    }
    await window?.close().catch(error => { receipt.result = 'failed'; receipt.error ??= error.stack; });
    receipt.seconds = Math.round((performance.now() - started) / 100) / 10;
    receipts.push(receipt);
    console.log(`${receipt.result}: ${name} (${receipt.seconds} s)${receipt.error ? `\n${receipt.error}` : ''}`);
  }
  return receipts;
}

async function main(file) {
  const input = JSON.parse(await readFile(file, 'utf8')), here = dirname(fileURLToPath(import.meta.url));
  /** Checks a VSIX against its reviewed digest and file list, and returns its version. */
  const inspect = async (vsix, digest, ...more) => JSON.parse((await execute('python', ['-B', join(here, 'extension-inventory.py'), vsix, digest, ...more], { windowsHide: true })).stdout).version;
  const unknown = input.cases.filter(name => !Object.hasOwn(CASES, name));
  assert.ok(input.cases.length && !unknown.length, `Select cases of ${Object.keys(CASES).join(', ')}`);
  const version = await inspect(input.vsix, input.vsixSha256), more = { input, version };
  if (input.cases.includes('upgrade')) input.previousVersion = await inspect(input.previousVsix, input.previousVsixSha256, '--predecessor');
  const installed = input.cases.some(name => ![...WITHOUT_AIRK, ...EITHER].includes(name));
  if (input.airk) {
    more.cli = async (...args) => {
      const reply = JSON.parse((await execute(input.airk, [...args, '--json'], { cwd: input.run, windowsHide: true, maxBuffer: 16 * 1024 * 1024 })).stdout);
      assert.deepEqual([reply.schema, reply.ok], ['airk.cli/1', true], args.join(' '));
      return reply.data;
    };
  }
  if (installed) {
    more.journey = input.journey;
    more.root = resolve((await more.cli('folder', 'show', input.journey.folder)).folder.sources.find(({ owner }) => owner).canonical_path.replace(/^\\\\\?\\/, ''));
  }
  const receipts = await runCases(input.cases, { editor: input.editor, directory: input.run, more, install: async own => ({ extension: await installExtension(own, input.vsix, version) }) });
  await writeFile(join(input.run, 'summary.json'), JSON.stringify({ version, vsixSha256: input.vsixSha256, airk: input.airk, source: input.source, receipts }, null, 2), { flag: 'wx' });
  if (receipts.some(({ result }) => result !== 'passed')) process.exitCode = 1;
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await main(process.argv[2]);
