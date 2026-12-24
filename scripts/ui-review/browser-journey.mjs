// SPDX-License-Identifier: Apache-2.0
// One person uses the browser against a real private service: the folders of a
// payout investigation are added in Admin, searched in the Workbench, shared
// with AI agents and removed. Each case needs the ones before it.
//
// The owner of the service starts `node browser-journey.mjs <empty private
// directory> [--skip <case>]…` and answers one JSON line for each line that
// this program writes:
//   {"need":"sign_in"}                          {"address":"http://127.0.0.1:…"}, good for one sign-in
//   {"need":"command","arguments":[…]}          {"code":0,"stdout":"…","stderr":"…"} of the command line
//   {"need":"stop"}                             {} when the service has stopped
// Everything for people goes to the error output. crates/airk-cli/tests/browser_journey.rs is that owner.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync } from 'node:fs';
import { cp, mkdir, readFile, readdir, rename, rm, writeFile } from 'node:fs/promises';
import { basename, dirname, join, resolve } from 'node:path';
import { homedir } from 'node:os';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import { person } from '../../packages/admin/test/person.mjs';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { redactBrowserAddresses } from '../../packages/ui/test/browserCdp.mjs';
import { adminSteps, named, text } from './admin-steps.mjs';
import { button, field, workbenchJourney, workbenchSteps } from './workbench-steps.mjs';

/** Indexing and a refresh take longer than one page. The limit ends a journey that is stuck. */
const INDEXING = { patience: 120_000 };
const FIXTURES = fileURLToPath(new URL('../../fixtures/workbench-v2/workspace/', import.meta.url));
/** One word at every place that a selection includes or leaves out, and nowhere else. */
const PLANTED = 'quietharbour';
/** Where the payout investigation finds its evidence, read in the files and written by hand. */
const WRITER = { file: 'src/csv.rs', line: 87, code: 'let settlement_date = payout.submitted_at.date();' };
const WORKBOOK = { file: 'Payments/Payments.xlsx', cell: 'Payouts!D18' };

async function sources(root) {
  const folder = name => join(root, name);
  await cp(join(FIXTURES, 'exporter'), folder('exporter'), { recursive: true });
  await cp(join(FIXTURES, 'payments'), join(folder('specs'), 'Payments'), { recursive: true });
  await cp(join(FIXTURES, 'importer'), folder('importer'), { recursive: true });
  const add = async (path, words) => { await mkdir(join(root, path, '..'), { recursive: true }); await writeFile(join(root, path), words); };
  await add('exporter/src/planted.rs', `// ${PLANTED} in the exporter\npub fn planted_exporter() {}\n`);
  await add('exporter/private-notes/planted.md', `${PLANTED} in a folder that is never indexed\n`);
  await add('specs/Payments/planted.md', `${PLANTED} in the current requirements\n`);
  await add('specs/Payments/Drafts/planted-draft.md', `${PLANTED} in a draft that agents must not see\n`);
  await add('specs/Archive/planted-old.md', `${PLANTED} in the archive\n`);
  await add('importer/tests/planted.rs', `// ${PLANTED} in the importer\n`);
  return { exporter: folder('exporter'), specs: folder('specs'), importer: folder('importer') };
}
/** Path and content of every source file, to show that AIRK changed none. */
async function digest(folders) {
  const found = [];
  for (const folder of Object.values(folders)) {
    for (const entry of await readdir(folder, { recursive: true, withFileTypes: true })) {
      if (!entry.isFile()) continue;
      const path = join(entry.parentPath, entry.name);
      found.push(`${path} ${createHash('sha256').update(await readFile(path)).digest('hex')}`);
    }
  }
  return found.sort();
}

function owner() {
  const lines = createInterface({ input: process.stdin })[Symbol.asyncIterator]();
  return async question => {
    process.stdout.write(`${JSON.stringify(question)}\n`);
    const { value, done } = await lines.next();
    assert.ok(!done, 'The owner of the service went away');
    return JSON.parse(value);
  };
}

async function journey(directory, skipped, agentSetup) {
  // The last requests and replies of the service, kept in memory for the report about a page that failed.
  const replies = [], asked = new Map();
  const listen = (method, params) => {
    if (method === 'Network.requestWillBeSent') asked.set(params.requestId, params.request);
    if (method !== 'Network.loadingFinished' || !asked.get(params.requestId)?.url.includes('/admin/api/')) return;
    const { url, postData = '' } = asked.get(params.requestId), path = new URL(url).pathname;
    void browser.call('Network.getResponseBody', { requestId: params.requestId }).then(({ body }) => { replies.push(`${path}\n${postData.slice(0, 2_000)}\n${body.slice(0, 4_000)}`); replies.splice(0, replies.length - 40); }, () => {});
  };
  const ask = owner(), folders = await sources(directory), browser = await browserHarness(listen), done = [], left = [];
  const user = person(browser), admin = adminSteps(user), work = workbenchSteps(user, browser);
  const read = () => browser.evaluate(`document.body.innerText.replace(/\\s+/g, ' ')`);
  const gone = words => user.see(`!${text(words)}`);
  const size = (width, height) => browser.call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
  const media = features => browser.call('Emulation.setEmulatedMedia', { features: Object.entries(features).map(([name, value]) => ({ name, value })) });
  async function signIn() {
    const { address } = await ask({ need: 'sign_in' });
    await browser.call('Page.navigate', { url: address });
    // The one-use proof leaves the address before anything else is recorded.
    await user.see(`location.pathname !== '/admin/enter' && location.search === ''`);
  }
  async function command(...args) {
    const { code, stdout, stderr } = await ask({ need: 'command', arguments: args });
    return { code, stdout, stderr, reply: () => { assert.equal(code, 0, stderr || stdout); return JSON.parse(stdout).data; } };
  }
  /** The search of an agent in one folder that it may or may not read. */
  async function agentSearch(query, name) {
    const { folders: listed } = (await command('folder', 'list', '--json')).reply();
    return ask({ need: 'agent', query, folder: listed.find(({ index }) => index.name === name).index.id });
  }
  /** The listed results: the file name, folder and position that a person reads. */
  const rows = () => browser.evaluate(`[...document.querySelectorAll('.ev-row')].map(row => row.innerText.replace(/\\s+/g, ' '))`);
  /** The private storage that the page of the folder names, and the index inside it. */
  const storage = () => user.see(`[...document.querySelectorAll('dt')].find(node => node.innerText === 'Private storage')?.nextElementSibling.innerText`);
  const indexIn = (root, collection) => join(root, 'collections-1.4', collection);
  /** The service deletes a stored index in the background, and no page reports the end. */
  async function deleted(root, collection) {
    const index = indexIn(root, collection);
    for (const end = Date.now() + INDEXING.patience; existsSync(index); await new Promise(next => setTimeout(next, 200))) assert.ok(Date.now() < end, `${index} is still there`);
  }
  async function ready(name) {
    const state = await user.see(`[...document.querySelectorAll('.card h3')].map(node => node.innerText.trim()).find(words => words.startsWith(${JSON.stringify(name)}) && /Ready|Failed/.test(words))`, INDEXING);
    assert.match(state, /Ready/);
  }
  async function workbench(scope) {
    await admin.page('Workbench');
    await user.see(`document.querySelector('.ev')`);
    if (await browser.evaluate(`document.querySelector('.ev-where-name strong')?.innerText`) !== scope) {
      const [kind, name] = scope.split(':');
      await work.where();
      await user.choose(field('Start from'), `${kind}:${name}`);
      await work.apply();
      await user.see(`document.querySelector('.ev-where-name strong')?.innerText === ${JSON.stringify(name)}`);
    }
    await work.settled();
  }
  async function addFolder({ path, name, exclude, watch }) {
    await admin.reviewFolder({ path, name, exclude, watch });
    await admin.press('Approve and index');
    await admin.see(`${name} is approved`);
    await admin.see('AI agents cannot read it yet.');
    await admin.press('Follow progress in Folders');
    await ready(name);
  }
  async function refresh() {
    // A selection that covers part of a folder names the whole folders before it refreshes them.
    const review = await browser.evaluate(`Boolean(${button('Review refresh')})`);
    await work.press(review ? 'Review refresh' : 'Refresh');
    if (review) await user.press(`[...document.querySelectorAll('.ev dialog[open] button')].find(node => node.innerText.startsWith('Refresh the whole folder'))`);
    await user.see(`${button('Cancel refresh')} || document.querySelector('.ev-refresh')`);
    await user.see(`document.querySelector('.ev-refresh')?.innerText.trim() !== 'Cancel refresh' && document.querySelector('.ev [aria-label="Results"]')?.getAttribute('aria-busy') === 'false'`, INDEXING);
  }

  async function capture(name) {
    for (const theme of ['Light', 'Dark']) {
      await admin.appearance(theme);
      await user.see('document.fonts.status === "loaded"');
      // Admin scrolls inside main. Give that scroll area enough height before
      // asking Chromium for the full page, including the review at the end.
      const fullHeight = await browser.evaluate(
        '(() => { const main = document.querySelector("main"); return innerHeight + Math.max(0, main.scrollHeight - main.clientHeight) + 2; })()',
      );
      await size(1280, fullHeight);
      await browser.evaluate('document.querySelector("main").scrollTop = 0');
      const { cssContentSize: { width, height } } = await browser.call('Page.getLayoutMetrics');
      const { data } = await browser.call('Page.captureScreenshot', {
        format: 'png', captureBeyondViewport: true, clip: { x: 0, y: 0, width, height, scale: 1 },
      });
      await writeFile(join(directory, name + '-' + theme.toLowerCase() + '.png'), Buffer.from(data, 'base64'), { flag: 'wx' });
      await size(1280, 900);
    }
  }

  async function connectAndTest() {
    await signIn();
    // The scoped overview cites this manifest, which the test must open.
    await writeFile(join(folders.specs, 'Cargo.toml'), '[package]\nname = "agent-setup-fixture"\nversion = "0.1.0"\n', { flag: 'wx' });
    await admin.press('Add folder');
    await addFolder({ path: folders.specs, name: 'Specs', exclude: ['Archive'], watch: false });
    await admin.row('Specs', 'Change');
    await admin.press('Specs is available to AI agents');
    await admin.press('Review changes');
    await admin.press('Save sharing');
    await admin.see('Sharing for Specs is saved.');
    await admin.tab('Agent setup');
    const file = resolve((await ask({ need: 'client_file' })).file);
    assert.equal(basename(file), 'config.toml');
    assert.equal(basename(dirname(file)), '.codex');
    assert.equal(basename(dirname(dirname(file))), 'profile');
    assert.equal(basename(dirname(dirname(dirname(file)))), 'i4');
    assert.ok(resolve(file).toLowerCase().startsWith(resolve(directory, '..').toLowerCase() + '\\'));
    await admin.press('Test connection');
    await admin.see('Needs review');
    await user.see("document.querySelectorAll('.agent-stage').length === 5");
    await admin.see('Skipped');
    await gone('airk mcp connect codex --in NAME');
    await capture('connection-failed');
    await admin.press('Connect', 'Connection test');
    await admin.see('Connect an MCP client');
    await user.see('document.activeElement === (' + named('Default search location') + ')');
    const location = named('Default search location');
    const specs = await user.see('Array.from(' + location + '?.options ?? []).find(option => option.textContent.includes("Specs"))?.value');
    await admin.choose('Default search location', specs);
    await admin.press('View config');
    await admin.see(file);
    await admin.press('Connect');
    await admin.see('Review settings change');
    await capture('connection-review');
    const other = '[mcp_servers.other]\nurl = "https://example.invalid"\nheaders = { authorization = "journey-secret" }\n';
    await writeFile(file, other, { flag: 'wx' });
    await admin.press('Save change');
    await user.see(named('Close review'));
    await capture('connection-changed-file');
    await admin.press('Close review');
    assert.equal(await readFile(file, 'utf8'), other);
    assert.ok(!(await read()).includes('journey-secret'));
    await admin.press('Connect');
    await admin.see('Review settings change');
    await admin.press('Save change');
    await admin.see('AIRK’s entry is in the settings file.');
    assert.ok((await readFile(file, 'utf8')).includes(other.trimEnd()));
    await capture('connection-saved');
    await admin.press('Test connection');
    await admin.see('AIRK answered');
    await user.see("Array.from(document.querySelectorAll('.agent-stage')).filter(stage => stage.innerText.includes('Passed')).length === 5");
    await admin.see('Specs · 1 folder');
    await user.see("document.querySelector('.agent-citation')?.textContent.includes('Cargo.toml')");
    await capture('connection-passed');
  }

  async function startup() {
    await admin.see('Service startup');
    await admin.press('Start AIRK when I sign in');
    await admin.press('Review sign-in startup');
    await admin.see('Start AIRK at sign-in changes from Off to On.');
    await capture('startup-sign-in-review');
    await admin.press('Save change');
    await admin.see('At sign-in: On');
    await admin.press('Start AIRK manually');
    await admin.press('Review sign-in startup');
    await admin.press('Save change');
    await admin.see('At sign-in: Off');
    const keep = named('Keep running for agents');
    const previous = await user.see(keep + '?.getAttribute("aria-checked")');
    await admin.press('Keep running for agents');
    await admin.press('Review keep running');
    await admin.see('Keep running for agents changes');
    await capture('startup-keep-running-review');
    await admin.press('Save change');
    await admin.see(previous === 'true' ? 'Saved setting: Off.' : 'Saved setting: On.');
    await capture('startup-saved');
    await admin.press('Back to Agent setup');
    await admin.press('Disconnect');
    await admin.see('Review settings change');
    await admin.press('Save change');
    await admin.see('AIRK’s entry was removed.');
    await capture('connection-removed');
  }

  const cases = agentSetup ? [['connection review and test', connectAndTest], ['startup and disconnect', startup]] : [
    ['a first visit leads to Add folder, and nothing is indexed before the approval', async () => {
      await signIn();
      await admin.see('Add your first folder');
      await admin.press('Add folder');
      await admin.reviewFolder({ path: folders.exporter, name: 'Exporter', exclude: ['private-notes'], watch: false });
      await admin.press('Change');
      await admin.press('Cancel');
      await admin.see('Add your first folder');
    }],
    ['three folders are approved and indexed, one with an exclusion and without watching', async () => {
      await admin.press('Add folder');
      await addFolder({ path: folders.exporter, name: 'Exporter', exclude: ['private-notes'], watch: false });
      await admin.see('Changes since the last refresh are not checked, because watching is off.');
      for (const [name, path] of [['Specs', folders.specs], ['Importer', folders.importer]]) { await admin.press('Add folder'); await addFolder({ path, name, watch: true }); }
    }],
    ['a group holds a whole folder and part of another, without its drafts', async () => {
      await admin.tab('Groups');
      await admin.press('New group');
      await admin.type('Name', 'Payments');
      const choose = (label, words) => user.see(`[...(${named(label)}).options].find(option => option.innerText === ${JSON.stringify(words)})?.value`).then(value => admin.choose(label, value));
      const place = async (mode, path) => { await admin.choose('Selection', mode); await admin.type('Path in this folder', path); await admin.press('Add location'); };
      await choose('Indexed folder', 'Exporter');
      await admin.press('Add the whole folder');
      await choose('Indexed folder', 'Specs');
      await place('subtree', 'Payments');
      await place('exclude', 'Payments/Drafts');
      await admin.press('Create group');
      await admin.see('2 folders · 1 exclusion');
    }],
    ['a selection finds the planted word only where it looks', async () => {
      await workbench('group:Payments');
      await work.find(PLANTED);
      const found = await rows();
      assert.equal(found.length, 2, found.join('\n'));
      assert.ok(found.some(row => row.includes('src/planted.rs') && row.includes('Exporter')), found.join('\n'));
      assert.ok(found.some(row => row.includes('Payments/planted.md') && row.includes('Specs')), found.join('\n'));
      await work.see('Excluded Payments/Drafts');
      // One folder of the group is left out for this search only. The group itself stays as it is.
      await work.exclude('Payments', 'planted.md');
      assert.deepEqual((await rows()).map(row => row.includes('src/planted.rs')), [true]);
      await workbench('folder:Exporter');
      await work.find(PLANTED);
      assert.deepEqual((await rows()).map(row => row.includes('src/planted.rs')), [true]);
      await workbench('group:Payments');
      await work.find(PLANTED);
      assert.equal((await rows()).length, 2, 'The group lost a folder');
    }],
    ['the investigation reaches the writer, the workbook and the open questions', async () => {
      await workbench('group:Payments');
      const seen = await workbenchJourney(user, browser, { question: 'settlement_date', target: 'write_payout_row', file: 'src/csv.rs' });
      assert.ok(seen.find.includes(WRITER.file), seen.find);
      assert.ok(seen.preview.includes(WRITER.code) && seen.preview.includes(String(WRITER.line)), seen.preview);
      assert.ok(seen.citations.includes(WRITER.file), seen.citations);
      assert.match(seen.command, /^airk search "?settlement_date"? .*--in group:Payments/);
      // The page and the command line both map the change to the writer.
      const { relationships } = (await command('map', 'write_payout_row', '--in', 'group:Payments', '--json')).reply();
      const writer = relationships.find(({ role, support, subject }) =>
        role === 'edit_site' && support === 'definition' && subject.name === 'write_payout_row' && subject.at.path === WRITER.file);
      const lines = writer?.citations.find(({ at }) => at.path === WRITER.file)?.location.Lines;
      assert.ok(lines && lines.start <= WRITER.line && WRITER.line <= lines.end, 'The CLI does not cite the writer definition');
      const place = `${basename(WRITER.file)}:${lines.start}–${lines.end}`;
      assert.ok(seen.map.includes(`Edit site ${place} write_payout_row declares write_payout_row.`), seen.map);
      assert.ok(seen.returned.includes(WRITER.file), 'Help and back lost the results');
      await work.find('settlement date bank posts');
      await work.open('Payments.xlsx');
      const sheet = await browser.evaluate(`document.querySelector('.ev-preview').innerText`);
      assert.ok(sheet.includes('Settlement date: the date the bank posts the payout.'), sheet);
      assert.ok((await work.read()).includes(WORKBOOK.cell), 'The workbook cell is not named');
    }],
    ['the overview says what the folders declare, and names the workbook only as a place to look', async () => {
      await workbench('group:Payments');
      await work.tab('Overview');
      await work.settled();
      const whole = await work.read();
      assert.match(whole, /Languages\s+rust/i);
      assert.match(whole, /Requirements\s+At least 1 document to look in/);
      await user.press(`document.querySelector('.ev [data-focus="card:requirements"]')`);
      await work.settled();
      const page = await work.read();
      assert.equal(page.split('May hold requirements.').length - 1, 1, page);
      assert.ok(page.includes(`May hold requirements. AIRK did not read it for this overview: ${WORKBOOK.file}`), page);
      const { claims } = (await command('overview', '--in', 'group:Payments', '--focus', 'requirements', '--json')).reply();
      assert.deepEqual(claims.map(({ statement, subject }) => [statement.property, statement.value, subject.at.path]), [['requirement_location', 'uninspected', WORKBOOK.file]]);
      await work.press('Whole overview');
      await work.settled();
      assert.ok((await work.read()).includes('Languages'));
    }],
    ['the command line gives the same files, positions and order', async () => {
      for (const [question, scope] of [['settlement_date', 'group:Payments'], [PLANTED, 'group:Payments'], [PLANTED, 'folder:Specs']]) {
        await workbench(scope);
        await work.find(question);
        const shown = await rows(), { results } = (await command('search', question, '--in', scope, '--json')).reply();
        assert.equal(shown.length, results.length, `${question} in ${scope}: ${shown.join('\n')}`);
        for (const [at, { path, citation }] of results.entries()) {
          assert.ok(shown[at].includes(path), `${path} is not at ${at + 1}: ${shown[at]}`);
          if (citation?.location?.Lines) assert.ok(shown[at].includes(String(citation.location.Lines.start)), shown[at]);
          if (citation?.cells) assert.ok(shown[at].includes(citation.cells), shown[at]);
        }
      }
    }],
    ['a preview shows the cited lines of the file and the revision of the search', async () => {
      await workbench('group:Payments');
      await work.find('settlement_date');
      const { results } = (await command('search', 'settlement_date', '--in', 'group:Payments', '--json')).reply();
      const { revision, citation: { location: { Lines: { start, end } } } } = results.find(({ path }) => path === WRITER.file);
      await work.open('csv.rs');
      const lines = (await readFile(join(folders.exporter, WRITER.file), 'utf8')).split(/\r?\n/).slice(start - 1, end);
      await work.passage({ folder: 'Exporter', path: WRITER.file, revision, start, lines });
    }],
    ['short pages join to the whole list', async () => {
      await work.find('payout');
      const whole = await rows();
      assert.ok(whole.length > 4, whole.join('\n'));
      const perPage = `document.querySelector('.ev select[data-focus="per-page"]')`, before = await browser.evaluate(`${perPage}.value`);
      await user.choose(perPage, '4');
      await work.settled();
      assert.deepEqual(await rows(), whole.slice(0, 4));
      while (!(await work.read()).includes('All results listed')) { await work.more(); await work.settled(); }
      assert.deepEqual((await rows()).slice(0, whole.length), whole);
      await user.choose(perPage, before);
      await work.settled();
    }],
    ['new files stay unclaimed until a refresh finds them', async () => {
      await workbench('folder:Exporter');
      await writeFile(join(folders.exporter, 'src', 'late.rs'), 'pub fn late_settlement_total() -> u32 { 7 }\n');
      await writeFile(join(folders.exporter, 'checks', 'test_late.py'), 'def test_late_settlement_total():\n    assert "late_settlement_total"\n');
      await work.find('late_settlement_total');
      await work.see('No matches');
      assert.doesNotMatch(await work.read(), /Index current/);
      await refresh();
      await work.see('Index current');
      const found = await rows();
      assert.ok(found.some(row => row.includes('src/late.rs')) && found.some(row => row.includes('checks/test_late.py')), found.join('\n'));
      await rename(join(folders.exporter, 'src', 'late.rs'), join(folders.exporter, 'src', 'later.rs'));
      await rm(join(folders.exporter, 'checks', 'test_late.py'));
      await refresh();
      const after = await rows();
      assert.deepEqual(after.map(row => row.includes('src/later.rs')), [true], after.join('\n'));
    }],
    ['an index moves to other storage, keeps its exclusions and its group, and leaves nothing behind', async () => {
      await admin.page('Admin');
      await admin.row('Exporter', 'Storage and removal');
      const old = await storage(), next = join(directory, 'moved-exporter');
      await admin.press('Move index');
      await admin.type('New index storage', next);
      await admin.press('Review move');
      await admin.see('Review the move of Exporter');
      assert.ok(existsSync(indexIn(old, 'exporter')) && !existsSync(next), 'The review changed the storage');
      await admin.press('Move index', 'Review the move of Exporter');
      await admin.see('AIRK now keeps the index of Exporter in');
      await user.see(text('Searches use the new index now.'), INDEXING);
      await admin.press('Follow progress in Folders');
      await ready('Exporter');
      assert.ok(existsSync(indexIn(next, 'exporter')));
      await admin.page('Workbench');
      await work.see('The earlier evidence was removed from this page.');
      assert.equal((await rows()).length, 0, 'Results from before the move are still visible');
      await work.press('Load current results');
      await user.see(`document.querySelector('.ev-where-name strong')?.innerText === 'Exporter'`);
      await work.find(PLANTED);
      assert.deepEqual((await rows()).map(row => row.includes('src/planted.rs')), [true]);
      await workbench('group:Payments');
      await work.find(PLANTED);
      assert.equal((await rows()).length, 2);
      // The service deletes the old index once the new one can answer.
      await deleted(old, 'exporter');
    }],
    ['the keyboard alone finds and opens evidence, also at 200 percent and in high contrast', async () => {
      await size(540, 400);
      await media({ 'forced-colors': 'active', 'prefers-reduced-motion': 'reduce' });
      await workbench('group:Payments');
      await browser.evaluate(`document.activeElement?.blur()`);
      const reach = async (words, limit = 60) => {
        for (let step = 0; step < limit; step++) {
          await user.key('Tab');
          if (await browser.evaluate(`(document.activeElement?.getAttribute('aria-label') ?? document.activeElement?.innerText ?? '').includes(${JSON.stringify(words)})`)) return;
        }
        assert.fail(`Tab does not reach ${words}`);
      };
      await reach('What to find');
      await user.key('a', { modifiers: 2, commands: ['selectAll'] });
      for (const letter of PLANTED) await browser.call('Input.insertText', { text: letter });
      await user.key('Enter');
      await work.settled();
      await reach('planted');
      await user.key('Enter');
      await user.see(`document.querySelector('.ev-preview')?.innerText.includes(${JSON.stringify(PLANTED)})`);
      assert.ok(await browser.evaluate('document.documentElement.scrollWidth <= innerWidth'), 'The page is wider than the window');
      await media({});
      await size(1280, 900);
    }],
    ['the chosen appearance outlives a new page', async () => {
      await admin.page('Admin');
      await admin.appearance('Dark');
      await browser.call('Page.reload');
      await user.see(`document.documentElement.dataset.theme === 'dark'`);
      await admin.see('Indexed folders');
      await admin.appearance('Follow system');
    }],
    ['a folder is shared with AI agents except its drafts, and the browser still reads both', async () => {
      await admin.row('Specs', 'Change');
      await admin.press('Specs is available to AI agents');
      await admin.press('Add subfolder');
      await admin.type('Subfolder', 'Payments/Drafts');
      await admin.press('Add exception');
      await admin.press('Review changes');
      await admin.see('Every local MCP client can read Specs.');
      await admin.press('Save sharing');
      await admin.see('Sharing for Specs is saved.');
      await workbench('folder:Specs');
      await work.find(PLANTED);
      assert.ok((await rows()).some(row => row.includes('planted-draft.md')), 'The owner lost a protected native read');
    }],
    ['an agent reads what is shared and learns nothing about the rest', async () => {
      // While the service applies the new rules, agents get no answer at all.
      for (const end = Date.now() + INDEXING.patience; ;) {
        const { answered, words } = await agentSearch(PLANTED, 'Specs');
        assert.ok(!/planted-draft|Drafts/.test(words), `The reply names a closed subfolder: ${words}`);
        if (answered) { assert.ok(words.includes('Payments/planted.md'), words); break; }
        assert.ok(Date.now() < end, `Agents never got the shared folder: ${words}`);
        await new Promise(next => setTimeout(next, 500));
      }
      const { answered, words } = await agentSearch(PLANTED, 'Exporter');
      assert.ok(!answered && !/planted|csv\.rs/.test(words), `The refusal names closed files: ${words}`);
    }],
    ['the end of the sharing ends the reads of agents and leaves the browser alone', async () => {
      await admin.page('Admin');
      await admin.row('Specs', 'Manage exceptions');
      await admin.press('Specs is available to AI agents');
      await admin.press('Review changes');
      await admin.press('Save sharing');
      await admin.see('Sharing for Specs is saved.');
      const { answered, words } = await agentSearch(PLANTED, 'Specs');
      assert.ok(!answered && !/planted/.test(words), words);
      await workbench('folder:Specs');
      await work.find(PLANTED);
      assert.ok((await rows()).length >= 3);
    }],
    ['a removed folder leaves the search, and its files and index stay until they are deleted', async () => {
      const before = await digest(folders);
      await admin.page('Admin');
      await admin.row('Importer', 'Storage and removal');
      const stored = await storage();
      await admin.press('Review removal');
      await admin.type('Type Importer to confirm', 'Importer');
      await admin.press('Remove folder');
      await admin.see('This folder is removed, but its index still takes space in');
      await admin.press('Folders', 'Location');
      await admin.press('Review the stored index');
      await admin.press('Review and delete');
      await admin.type('Type Importer to confirm', 'Importer');
      await admin.press('Delete stored index');
      await user.see(text('AIRK has deleted the stored index.'), INDEXING);
      await deleted(stored, 'importer');
      assert.deepEqual(await digest(folders), before);
      await workbench('group:Payments');
      await work.where();
      assert.doesNotMatch(await browser.evaluate(`document.querySelector('.ev-where').innerText.replace(/\\s+/g, ' ')`), /Importer · Indexed folder/);
      await work.close();
    }],
    ['the skills that Admin installs are the ones that the command line lists and that stand in the folder', async () => {
      await admin.page('Admin');
      await admin.tab('Agent setup');
      const shown = await user.see(`document.querySelector('[data-skill-folder]')?.innerText`);
      // The fixture gives the service and the command line a private profile. Nothing is written before this is certain.
      assert.ok(!shown.toLowerCase().startsWith(join(homedir(), '.').toLowerCase() + '\\.'), shown);
      const listed = async () => (await command('skills', 'list', '--client', 'codex', '--json')).reply();
      const release = (await command('skills', 'show', 'airk-review', '--files', '--json')).reply().files;
      /** The folder on the page is the one of the command line, and it holds exactly these skills. */
      const agrees = async (folder, names) => {
        const { destination, skills } = await listed();
        assert.equal(folder, destination.path);
        assert.deepEqual(skills.filter(({ state }) => state !== 'missing').map(({ name, state, managed }) => [name, state, managed]), names.map(name => [name, 'current', true]));
        assert.deepEqual(existsSync(folder) ? (await readdir(folder)).sort() : [], [...names].sort());
      };
      await agrees(shown, []);
      await admin.press('Choose skills');
      const focused = expression => user.see('document.activeElement === (' + expression + ')');
      const client = named('Client'), folder = named('Skills folder');
      await user.see('document.activeElement?.textContent === "Choose AIRK skills"');
      await user.key('Tab');
      await focused(client);
      await user.key('ArrowDown');
      await focused(client);
      await user.key('ArrowDown');
      await user.see(client + '.value === "vscode"');
      await user.key('Tab');
      await focused(folder);
      await user.key('ArrowDown');
      await focused(folder);
      await user.see(folder + '.value === "shared"');
      await user.key('Tab', { modifiers: 8 });
      await focused(client);
      await user.key('ArrowUp');
      await user.key('ArrowUp');
      await user.see(client + '.value === "codex"');
      await focused(client);
      await admin.press('Custom');
      for (const title of ['Navigate', 'Map change', 'Requirements']) await admin.press(title);
      await admin.press('Review 2 skills');
      await admin.see('Install 2');
      await agrees(shown, []);
      await admin.press('Install 2');
      await admin.see('2 skills installed');
      const place = await browser.evaluate(`document.querySelector('[data-skill-folder]').innerText`);
      await agrees(place, ['airk-plan', 'airk-review']);
      // A page with another location, or with a skill that is not there, fails this check.
      await assert.rejects(agrees('C:\\Fixture\\Wrong', ['airk-plan', 'airk-review']), assert.AssertionError);
      await assert.rejects(agrees(place, ['airk-review']), assert.AssertionError);
      for (const { path, text: words } of release) assert.equal(await readFile(join(place, 'airk-review', path), 'utf8'), words);
      await writeFile(join(place, 'airk-plan', 'SKILL.md'), 'My own words\n');
      await user.see('document.activeElement?.id === "skills-ended"');
      for (let at = 0; at < 12 && !(await browser.evaluate('document.activeElement === (' + named('Review removal') + ')')); at++) await user.key('Tab');
      await focused(named('Review removal'));
      await user.key('Enter');
      await user.see('document.activeElement?.textContent === "Review skill removal"');
      await admin.type('Type codex to confirm', 'codex');
      await user.key('Tab');
      await focused(named('Cancel', 'Review skill removal'));
      await user.key('Tab');
      await focused(named('Remove 1'));
      await admin.press('Remove 1');
      await admin.see('Not every skill has the requested state');
      // What a person changed stays.
      assert.deepEqual(await readdir(place), ['airk-plan']);
      assert.equal(await readFile(join(place, 'airk-plan', 'SKILL.md'), 'utf8'), 'My own words\n');
      await admin.press('Done');
      await admin.see('AIRK skills');
      await workbench('group:Payments');
    }],
    ['a sign-out removes the evidence, and the next sign-in starts without it', async () => {
      await work.find(PLANTED);
      await admin.page('Admin');
      await admin.tab('Diagnostics');
      await admin.press('Sign out all browsers');
      await admin.press('Sign out', 'Sign out all browsers');
      await admin.see('This browser is signed out');
      assert.ok(!(await read()).includes(PLANTED));
      await browser.call('Page.navigate', { url: `${await browser.evaluate('location.origin')}/admin/workbench` });
      await user.see(`!${text(PLANTED)} && document.readyState === 'complete'`);
      // The locked page of the service names the command for the page that was asked for.
      await user.see(`document.querySelector('#open-command')?.innerText === 'airk open workbench'`);
      await browser.evaluate(`Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async words => { window.copied = words; } } })`);
      await user.press(`document.querySelector('#copy-open')`);
      await user.see(`document.querySelector('#copy-status').innerText === 'Copied' && window.copied === 'airk open workbench'`);
      await browser.evaluate(`navigator.clipboard.writeText = async () => { throw new Error('refused'); }`);
      await user.press(`document.querySelector('#copy-open')`);
      await user.see(`document.querySelector('#copy-status').innerText.includes('copy the selected text') && getSelection().toString() === 'airk open workbench'`);
      await signIn();
      await admin.page('Workbench');
      await user.see(`document.querySelector('.ev')`);
      await gone(PLANTED);
    }],
    ['a stopped service is named, and Help still works', async () => {
      await admin.page('Admin');
      await admin.see('Indexed folders');
      await ask({ need: 'stop' });
      await admin.page('Workbench');
      await user.see(`${text('AIRK is not running')} || ${text('AIRK does not answer')}`, { patience: 60_000 });
      await admin.page('Help');
      await admin.see('Common questions');
    }],
  ];

  try {
    await browser.call('Page.enable');
    await browser.call('Network.enable');
    await size(1280, 900);
    for (const [name, run] of cases) {
      if (skipped.includes(name)) { left.push(name); console.error(`not run  ${name}`); continue; }
      const started = Date.now();
      try { await run(); } catch (error) {
        const { data } = await browser.call('Page.captureScreenshot', { format: 'png' }).catch(() => ({ data: '' }));
        await writeFile(join(directory, 'failed-page.png'), Buffer.from(data, 'base64'));
        await writeFile(join(directory, 'failed-page.txt'), redactBrowserAddresses([await read().catch(() => ''), ...replies].join('\n\n')));
        throw new Error(`"${name}" failed after ${done.length} cases`, { cause: error });
      }
      done.push(name);
      console.error(`passed   ${name} (${((Date.now() - started) / 1000).toFixed(1)} s)`);
    }
  } finally { await browser.close(); }
  console.error(`${done.length} passed, ${left.length} not run`);
}

const [directory, ...flags] = process.argv.slice(2);
const agentSetup = flags.includes('--agent-setup');
const options = flags.filter(flag => flag !== '--agent-setup');
assert.ok(directory && options.every((word, at) => at % 2 === 1 || word === '--skip'), 'Usage: node browser-journey.mjs <empty private directory> [--agent-setup] [--skip <case>]…');
assert.deepEqual(await readdir(resolve(directory)), [], 'The directory must be empty');
await journey(resolve(directory), options.filter((_, at) => at % 2 === 1), agentSetup);
process.exit(0);
