// SPDX-License-Identifier: Apache-2.0
// The folder list of the Activity Bar and the Admin tab, in Chromium, with the
// shipped documents and styles. Every reply of the service is written by hand.
import assert from 'node:assert/strict';
import { after, test } from 'node:test';
import { payments } from '../../../admin/test/shellFixture.mjs';
import { browserHarness, browserSkip } from '../../../ui/test/browserHarness.mjs';
import { administration, control, editorPage, held, INTERNAL, overflow, RUNNING, SET_UP } from './editorPage.mjs';

const options = { skip: browserSkip }, BAR = { width: 240, height: 640 }, TAB = { width: 842, height: 640 }, NEXT = '2d'.repeat(16);
const away = (kind, sentence, more = {}) => ({ service: { kind, sentence, starting: false, ...more } });
let shared;
after(async () => { await (await shared)?.close(); });
async function open(t, name, more = {}) {
  const browser = await (shared ??= browserHarness()), f = await editorPage(browser, name, { size: name === 'folders' ? BAR : TAB, ...more });
  t.after(async () => { try { assert.deepEqual(await f.errors(), []); assert.doesNotMatch(await f.text(), INTERNAL); } finally { await f.close(); } });
  return { f, browser, did: async kind => { await f.until(() => f.actions.some(action => action.kind === kind)); return f.actions.filter(action => action.kind === kind).at(-1); } };
}
const row = name => `[...document.querySelectorAll('.row')].find(node => node.querySelector('.name').innerText === ${JSON.stringify(name)})`;

test('the list names each folder with its state and each group, and counts nothing itself', options, async t => {
  const { f, browser, did } = await open(t, 'folders');
  await f.user.see(`(${row('Specs')}).innerText.includes('Ready')`);
  assert.deepEqual(await browser.evaluate(`[...document.querySelectorAll('.row')].map(node => node.innerText.replace(/\\s+/g, ' ').trim())`),
    ['Exporter Ready', 'Importer Indexing', 'Specs Ready', 'Payments']);
  await f.says('Service running');
  await f.user.press(row('Exporter'));
  assert.deepEqual(await did('workbench'), { kind: 'workbench', opening: { base: { kind: 'named', name: 'folder:Exporter' } } });
  await f.user.press(row('Payments'));
  await f.user.see(`(${row('Payments')}).getAttribute('aria-current') === 'true'`);
  await f.until(() => f.actions.length === 2);
  assert.deepEqual(f.actions[1].opening.base, { kind: 'named', name: 'group:Payments' });
  assert.equal(f.sent('evidence.read').length, 0);
});

test('a keyboard alone reaches every control of the list, in its order', options, async t => {
  const { f, did } = await open(t, 'folders'), focus = [];
  await f.user.see(`(${row('Importer')}).innerText.includes('Indexing')`);
  for (let press = 0; press < 9; press++) { await f.user.key('Tab'); focus.push((await f.focused()).toLowerCase()); }
  assert.deepEqual(focus, ['indexed folders', 'add folder', 'exporter ready', 'importer indexing', 'specs ready', 'saved groups', 'manage groups', 'payments', 'open admin']);
  await f.user.key('Enter');
  assert.deepEqual(await did('admin'), { kind: 'admin', path: '/admin/manage/folders' });
  await f.user.press(control('Add folder'));
  await f.until(() => f.actions.at(-1).path === '/admin/manage/folders#add');
  await f.user.press(`document.querySelector('#indexed-folders button')`);
  await f.user.see(`!document.body.innerText.includes('Exporter')`);
  assert.equal(await f.user.see(`document.querySelector('#indexed-folders button').getAttribute('aria-expanded')`), 'false');
});

test('the first use offers one step, and a change elsewhere is read again', options, async t => {
  const state = administration({ folders: [], groups: [], defaults: [] }), { f } = await open(t, 'folders', { state });
  await f.says('AIRK searches only the folders that you approve.');
  Object.assign(state, payments());
  f.page.post({ type: 'changed' });
  await f.user.see(row('Exporter'));
});

for (const [name, view, title, label, action] of [
  ['checking', away('checking', ''), 'Checking AIRK', null],
  ['an update', away('updating', ''), 'AIRK setup is running', null],
  ['a stopped service', away('stopped', ''), 'The local service is stopped', 'Start service', { kind: 'start' }],
  ['a service that starts', away('stopped', '', { starting: true }), 'Starting the local service', null],
  ['no installation', away('not_installed', ''), 'Set up AIRK', 'Set up AIRK', { kind: 'admin', path: '/admin/setup' }],
  ['a changed program', away('unverified', 'The installed AIRK could not be verified.'), 'AIRK needs a repair', 'Review repair', { kind: 'admin', path: '/admin/setup' }],
  ['another version', away('incompatible', 'AIRK 1.9.12 does not work with this extension.'), 'AIRK needs an update', 'Review versions', { kind: 'admin', path: '/admin/setup' }],
  ['a newer AIRK', { ...away('unverified', 'The installed AIRK 1.10.0 is damaged, and it is newer than this extension.'), setup: { ...SET_UP, offer: 'update_extension' } }, 'Update the extension', 'Review versions', { kind: 'admin', path: '/admin/setup' }],
  ['no installation and no installer', { ...away('not_installed', ''), setup: { ...SET_UP, offer: 'install', bundle: 'absent', unavailable: 'This development build has no AIRK setup.' } }, 'AIRK is not installed', 'Help', { kind: 'admin', path: '/admin/help' }],
  ['a changed program and no installer', { ...away('unverified', 'The installed AIRK could not be verified.'), setup: { ...SET_UP, offer: 'repair', bundle: 'absent', unavailable: 'This window works on another computer.' } }, 'AIRK is damaged', 'Help', { kind: 'admin', path: '/admin/help' }],
  ['no installation and an extension that is not read yet', { ...away('not_installed', ''), setup: { ...SET_UP, offer: 'install', bundle: 'unknown' } }, 'AIRK is not installed', null],
  ['a changed program and an extension that is not read yet', { ...away('unverified', 'The installed AIRK could not be verified.'), setup: { ...SET_UP, offer: 'repair', bundle: 'unknown' } }, 'AIRK is damaged', null],
  ['a refusal', away('refused', 'AIRK refused the connection.'), 'AIRK does not answer', 'Check again', { kind: 'check' }],
  ['a workspace without trust', away('gated', '', { gate: 'workspace_untrusted' }), 'Trust this workspace', 'Manage workspace trust', { kind: 'trust' }],
  ['native execution that is off', away('gated', '', { gate: 'native_execution_disabled' }), 'Native execution is off', 'Turn on native execution', { kind: 'enable-native' }],
]) {
  test(`${name}: the side bar names the one step and calls nothing`, options, async t => {
    const { f, browser, did } = await open(t, 'folders', { view });
    await f.user.see(`document.querySelector('.service-step h2').innerText === ${JSON.stringify(title)}`);
    assert.deepEqual(await browser.evaluate(`[...document.querySelectorAll('.service-step button')].map(node => node.innerText)`), label ? [label] : []);
    if (label) { await f.user.press(control(label)); assert.deepEqual(await did(action.kind), action); }
    assert.deepEqual(f.calls, []);
    assert.deepEqual(await overflow(browser), []);
  });
}

test('a page that is asked for while the tab still loads is shown', options, async t => {
  const { f } = await open(t, 'admin', { early: [{ type: 'go', path: '/admin/manage/groups' }] });
  await f.says('Saved groups');
});

test('a late folder list of the service before never replaces the current one', options, async t => {
  const old = held(), indexes = { catalog_page: { request: { kind: 'indexes' } } };
  let first = true;
  const { f } = await open(t, 'folders', { exchange: (operation, body) => first && operation === 'catalog.page' && body.catalog_page.request.kind === 'indexes' ? (first = false, old.reply) : undefined });
  await f.says('Reading your folders');
  await f.until(() => !first);
  f.change({ service: { ...RUNNING, instance: NEXT } });
  await f.user.see(row('Exporter'));
  const earlier = administration();
  earlier.folders[0].name = 'Withdrawn';
  old.release(earlier.answer('catalog.page', indexes, earlier));
  // Another read after the release shows that the page had the time to take the late one.
  const before = f.sent('catalog.page').length;
  f.page.post({ type: 'changed' });
  await f.until(() => f.sent('catalog.page').length >= before + 2);
  await f.user.see(row('Specs'));
  assert.doesNotMatch(await f.text(), /Withdrawn/);
});

test('the header of Admin is worked with the keyboard, and each page takes the focus', options, async t => {
  const { f, browser, did } = await open(t, 'admin');
  await f.says('The index matches the saved files');
  await f.user.key('Tab');
  assert.equal(await f.focused(), 'Skip to the page');
  for (const name of ['AIRK', 'Folders', 'Groups', 'Diagnostics']) { await f.user.key('Tab'); assert.equal(await f.focused(), name); }
  await f.user.key('Enter');
  await f.says('Service and diagnostics');
  assert.equal(await browser.evaluate(`document.querySelector('main').contains(document.activeElement)`), true);
  assert.equal(await f.user.see(`document.querySelector('.bar nav [aria-current]').innerText`), 'Diagnostics');
  await f.user.press(control('More actions'));
  await f.user.see(`document.activeElement.innerText === 'Help'`);
  await f.user.key('ArrowUp');
  assert.equal(await f.focused(), 'Show AIRK log');
  await f.user.key('Home'); await f.user.key('ArrowDown'); await f.user.key('ArrowDown');
  assert.equal(await f.focused(), 'Show AIRK log');
  await f.user.key('Escape');
  assert.equal(await f.focused(), 'More actions');
  await f.user.key('Enter');
  await f.user.see(`document.activeElement.innerText === 'Help'`);
  await f.user.key('ArrowDown'); await f.user.key('ArrowDown');
  await f.user.key('Enter');
  await did('setup-log');
  await f.user.press(control('More actions'));
  await f.user.press(control('Help'));
  await f.says('Searches the installed manual only.');
});

test('Open Workbench on a folder goes to the side bar with that folder', options, async t => {
  const { f, did } = await open(t, 'admin');
  await f.says('The index matches the saved files');
  await f.user.press(control('Open Workbench'));
  assert.deepEqual((await did('workbench')).opening.base, { kind: 'named', name: 'folder:Exporter' });
  await f.says('Indexed folders');
});

for (const [path, words] of [['folders', 'The index matches the saved files'], ['folders#add', 'Approve a folder'], ['groups', 'Editing the group leaves'], ['diagnostics', 'The index matches the saved files'], ['agents', 'Agent setup']]) {
  test(`Admin ${path} fits a narrow group and twice the zoom`, options, async t => {
    const { f, browser } = await open(t, 'admin', { path: `/admin/manage/${path}` });
    await f.says(words);
    // The card of a group in the shared page is wider than 240 pixels. T12b owns it.
    for (const [width, height] of [[842, 640], [420, 640], [360, 320], ...path === 'groups' ? [] : [[240, 320]]]) {
      await browser.call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: width < 420 ? 2 : 1, mobile: false });
      assert.deepEqual(await overflow(browser), [], `at ${width}`);
    }
  });
}

test('a high contrast theme draws borders and marks the current page and the focus', options, async t => {
  const { f, browser } = await open(t, 'admin', { theme: 'contrast' });
  await f.says('The index matches the saved files');
  const style = (selector, name) => browser.evaluate(`getComputedStyle(document.querySelector(${JSON.stringify(selector)})).getPropertyValue(${JSON.stringify(name)})`);
  assert.equal(await browser.evaluate(`document.documentElement.dataset.contrast`), '');
  assert.equal(await style('body', 'background-color'), 'rgb(0, 0, 0)');
  assert.equal(await style('.pill', 'border-top-color'), 'rgb(111, 195, 223)');
  const mark = selector => browser.evaluate(`(() => { const own = getComputedStyle(document.querySelector(${JSON.stringify(selector)})); return [own.borderBottomColor, own.boxShadow, own.textDecorationLine].join(); })()`);
  assert.notEqual(await mark('.bar nav a[aria-current]'), await mark('.bar nav a:not([aria-current])'));
  await f.user.key('Tab'); await f.user.key('Tab'); await f.user.key('Tab');
  assert.deepEqual(await browser.evaluate(`[getComputedStyle(document.activeElement).outlineStyle, getComputedStyle(document.activeElement).outlineColor]`), ['solid', 'rgb(243, 133, 24)']);
});

test('the appearance menu tells the window, and the choice of another view arrives here', options, async t => {
  const { f, browser, did } = await open(t, 'admin', { theme: 'light' });
  await f.user.press(control('Appearance: Follow editor'));
  await f.user.key('ArrowDown'); await f.user.key('ArrowDown');
  await f.user.key('Enter');
  assert.deepEqual(await did('appearance'), { kind: 'appearance', value: 'dark' });
  assert.equal(await f.focused(), 'Appearance: Dark');
  await f.user.see(`document.documentElement.dataset.theme === 'dark'`);
  f.change({ appearance: 'editor' });
  await f.user.see(`document.documentElement.dataset.theme === 'light'`);
  await f.user.see(control('Appearance: Follow editor'));
  assert.deepEqual(await browser.evaluate(`[localStorage.length, sessionStorage.length]`), [0, 0]);
});

test('Admin keeps its page while the service is away, says so, and reads again', options, async t => {
  const { f, did } = await open(t, 'admin');
  await f.says('The index matches the saved files');
  f.change(away('stopped', 'The AIRK service is stopped.'));
  await f.says('AIRK does not answer. What you see may be out of date.');
  await f.says('Exporter');
  await f.user.press(control('Start service'));
  assert.deepEqual(await did('start'), { kind: 'start' });
  const before = f.sent('catalog.page').length;
  f.change({ service: { ...RUNNING, instance: NEXT } });
  await f.until(() => f.sent('catalog.page').length > before);
  await f.user.see(`!document.body.innerText.includes('AIRK does not answer')`);
});

test('a folder that is typed in Admin is still there after the service started again', options, async t => {
  const { f, browser } = await open(t, 'admin', { path: '/admin/manage/folders#add' }), typed = () => browser.evaluate(`document.querySelector('.form input').value`);
  await f.says('Approve a folder');
  await f.user.type(`document.querySelector('.form input')`, 'C:\\work\\ledger');
  f.change(away('stopped', 'The AIRK service is stopped.'));
  await f.says('AIRK does not answer. What you see may be out of date.');
  const before = f.sent('catalog.page').length;
  f.change({ service: { ...RUNNING, instance: NEXT } });
  await f.until(() => f.sent('catalog.page').length > before);
  await f.user.see(`!document.body.innerText.includes('AIRK does not answer')`);
  assert.equal(await typed(), 'C:\\work\\ledger');
});

test('a change in Admin goes through the operation of the browser', options, async t => {
  const { f } = await open(t, 'admin');
  await f.says('The index matches the saved files');
  await f.user.press(`document.querySelector('[role=switch]')`);
  await f.until(() => f.sent('indexes.watch').length === 1);
  assert.equal(f.sent('indexes.watch')[0].configure_watch.enabled, false);
  await f.user.see(`document.querySelector('[role=switch]').getAttribute('aria-checked') === 'false'`);
});

test('both Management menus remain reachable in a short scaled editor tab', options, async t => {
  const { f } = await open(t, 'admin', { size: { width: 330, height: 140 }, scale: 1.5 });
  for (const label of ['Appearance: Follow editor', 'More actions']) {
    await f.user.press(control(label));
    await f.user.see(`(() => {
      const menu = document.querySelector('.appearance .menu');
      const { top, left, bottom, right } = menu.getBoundingClientRect();
      return top >= 0 && left >= 0 && bottom <= innerHeight && right <= innerWidth;
    })()`, { patience: 1000 });
    await f.user.key('Escape');
    await f.user.see(`!document.querySelector('.appearance .menu') && document.activeElement === (${control(label)})`);
  }
});

test('C2 and C3: the Folders view admits policy status, distinguishes zero-rule Unblock from listed Trim, and polls a paused claim-gap exclusion until settled', options, async t => {
  const state = administration();
  const [unblockFolder, trimFolder, gapFolder] = state.folders;
  let gapReads = 0;
  let gapSettled = false;
  const blockedStatus = {
    status: 'tools_call',
    result: {
      isError: false,
      structuredContent: {
        schema: 'airk.index.status/3',
        index_state: 'unavailable',
        files: null,
        index_error: { code: 'source_policy_unavailable' },
        source_policy: { removal_pending: true, control_dependencies: ['source_policy'] },
        freshness: { describes: 'folder', state: 'unknown', reason: 'evidence_unavailable', checked_unix_ms: Date.now() },
      },
    },
  };
  const { f, browser } = await open(t, 'folders', {
    state,
    exchange: (operation, body) => {
      if (operation === 'indexes.status') {
        if (body.index_id === unblockFolder.id || body.index_id === trimFolder.id) return blockedStatus;
        if (body.index_id === gapFolder.id) {
          gapReads += 1;
          if (gapReads >= 2) gapSettled = true;
          if (!gapSettled) return blockedStatus;
          return {
            status: 'tools_call',
            result: {
              isError: false,
              structuredContent: {
                schema: 'airk.index.status/3',
                index_state: 'available',
                files: 42,
                freshness: { describes: 'folder', state: 'current', reason: 'paused', last_reconciled_unix_ms: Date.now(), checked_unix_ms: Date.now() },
              },
            },
          };
        }
      }
      if (operation === 'indexes.progress') {
        const project = body.progress?.project;
        if (project === unblockFolder.binding || project === trimFolder.binding) {
          return { observation: null, pending_job: null, queued_jobs: [], project_paused: false };
        }
        if (project === gapFolder.binding) {
          return { observation: null, pending_job: null, queued_jobs: [], project_paused: true };
        }
      }
      if (operation === 'catalog.policy_status') {
        const indexId = body.catalog_policy_status?.index_id;
        if (indexId === unblockFolder.id) {
          return {
            index_id: unblockFolder.id,
            snapshot: { policy: { denies: [] }, application: null },
            job: { id: 'pol-unblock', kind: 'configure', state: 'failed', work: 'applying_exclusion', can_stop: false, retry: 'none' },
          };
        }
        if (indexId === trimFolder.id) {
          return {
            index_id: trimFolder.id,
            snapshot: { policy: { denies: [{ rule_id: 'r1', path: 'secret' }] }, application: null },
            job: { id: 'pol-trim', kind: 'configure', state: 'failed', work: 'applying_exclusion', can_stop: false, retry: 'none' },
          };
        }
        if (indexId === gapFolder.id) {
          return {
            index_id: gapFolder.id,
            snapshot: { policy: { denies: [{ rule_id: 'r2', path: 'drafts' }] }, application: null },
            job: { id: 'pol-gap', kind: 'configure', state: 'running', work: 'applying_exclusion', can_stop: false, retry: 'automatic' },
          };
        }
      }
      return undefined;
    },
  });

  // Both failed exclusions are labeled Failed (not Unknown), and the paused claim-gap folder starts at Updating.
  await f.user.see(`(${row(unblockFolder.name)}).innerText.includes('Failed')`);
  await f.user.see(`(${row(trimFolder.name)}).innerText.includes('Failed')`);
  await f.user.see(`(${row(gapFolder.name)}).innerText.includes('Updating')`);

  const unblockTitle = await browser.evaluate(`(${row(unblockFolder.name)}).getAttribute('title')`);
  const trimTitle = await browser.evaluate(`(${row(trimFolder.name)}).getAttribute('title')`);
  assert.match(unblockTitle, /Refresh the folder to try again/, `zero-rule Unblock tooltip must say Refresh: ${unblockTitle}`);
  assert.doesNotMatch(unblockTitle, /remove the exclusion/i, `zero-rule Unblock tooltip must NOT offer removal: ${unblockTitle}`);
  assert.match(trimTitle, /Refresh the folder to try again/, `listed Trim tooltip must say Refresh: ${trimTitle}`);
  assert.match(trimTitle, /remove the exclusion/i, `listed Trim tooltip must offer removal: ${trimTitle}`);
  assert.ok(f.sent('catalog.policy_status').length >= 3, 'Folders view bridge must admit catalog.policy_status');

  // C3: Without any user action, VS Code Folders view polls again (~3s) and transitions the paused claim-gap folder to Paused.
  await f.user.see(`(${row(gapFolder.name)}).innerText.includes('Paused')`, { patience: 8000 });
  assert.ok(gapReads >= 2, `expected automatic follow-up poll in VS Code Folders view, got ${gapReads}`);
});

test('#11 showing the Admin tab again reloads the catalog and surfaces Needs review', options, async t => {
  const state = administration();
  const { f } = await open(t, 'admin', { path: '/admin/manage/groups', state });
  await f.says('Payments');
  assert.doesNotMatch(await f.text(), /Needs review/);
  state.groups[0].review = [{ id: state.groups[0].rules[0].id, review: 'location_missing' }];
  state.revision++;
  const before = f.sent('catalog.page').length;
  f.page.post({ type: 'shown' });
  await f.until(() => f.sent('catalog.page').length > before);
  await f.says('Needs review');
});

for (const moment of ['between looks', 'during a look']) {
  test(`Admin in the editor can refresh again after a restart ${moment}`, options, async t => {
    const state = administration(payments()), first = '1'.repeat(64), second = '2'.repeat(64);
    const old = held(), next = held();
    let enqueued = 0;
    const reply = (id, status) => ({ status: 'job', job: { id, project: state.folders[0].binding, kind: 'index', state: status } });
    const { f, browser } = await open(t, 'admin', { state, path: '/admin/manage/folders', exchange(operation, body) {
      if (operation === 'jobs.enqueue') return reply(++enqueued === 1 ? first : second, 'pending');
      if (operation === 'jobs.get') return (body.job.id === first ? old : next).reply;
    } });
    t.after(() => { old.release(); next.release(); });
    await f.says('214 files');
    await f.user.press(control('Refresh now'));
    await f.until(() => f.sent('jobs.get').length === 1);
    if (moment === 'between looks') {
      old.release(reply(first, 'running'));
      await f.user.see('true');
      await f.user.see('true');
    }
    state.folders[0].files++;
    state.revision++;
    f.change(away('stopped', 'The AIRK service is stopped.'));
    f.change({ service: { ...RUNNING, instance: NEXT } });
    await f.says('215 files');
    assert.equal(await browser.evaluate(`(${control('Refresh now')})?.disabled`), false,
      'the preceding session still holds Refresh now busy');
    old.release(reply(first, 'succeeded'));
    await f.user.see('true');
    assert.doesNotMatch(await f.text(), /Refresh finished/);
    await f.user.press(control('Refresh now'));
    await f.until(() => f.sent('jobs.get').length === 2);
    assert.deepEqual(f.sent('jobs.get'), [{ job: { id: first } }, { job: { id: second } }]);
    next.release(reply(second, 'succeeded'));
    await f.says('Refresh finished.');
  });
}
