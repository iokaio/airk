// SPDX-License-Identifier: Apache-2.0
// Local setup in the Admin tab, in Chromium: what each state says, the one
// action it offers and what the window is asked to do.
import assert from 'node:assert/strict';
import { after, test } from 'node:test';
import { browserHarness, browserSkip } from '../../../ui/test/browserHarness.mjs';
import { control, editorPage, INTERNAL, overflow, SET_UP } from './editorPage.mjs';

const options = { skip: browserSkip }, TAB = { width: 842, height: 720 };
const HOME = 'C:\\Users\\Public\\airk', LOCATIONS = { program: `${HOME}\\program`, data: `${HOME}\\data`, state: `${HOME}\\state`, cache: `${HOME}\\cache`, logs: `${HOME}\\logs` };
const pair = (version, shortcut = { name: 'rk', path: `${HOME}\\bin\\rk.exe` }) => ({ version, program: LOCATIONS.program, service: `${LOCATIONS.program}\\service\\airksvc.exe`, cli: `${LOCATIONS.program}\\bin\\airk.exe`, shortcut });
const review = (action, more = {}, changed = false, id = 'r1') => ({ kind: 'reviewed', id, changed, review: { state: 'reviewed', action, packageVersion: '1.9.201', locations: LOCATIONS, installed: null, damage: null, blockers: [], needsAcknowledgement: false, summary: 'Places the service and the CLI.', ...more } });
const BUNDLED = { version: '1.9.201', signed: true };
const setup = (kind, offer, step = { kind: 'idle' }, more = {}) => ({ service: { kind, sentence: 'A sentence.', starting: false },
  setup: { ...SET_UP, installed: undefined, bundled: BUNDLED, sentence: 'A sentence.', offer, step, ...more } });
const connected = more => ({ setup: { ...SET_UP, bundled: BUNDLED, ...more } });
let shared;
after(async () => { await (await shared)?.close(); });
async function open(t, view, more = {}) {
  const browser = await (shared ??= browserHarness()), f = await editorPage(browser, 'admin', { size: TAB, path: '/admin/setup', view, ...more });
  t.after(async () => { try { assert.deepEqual(await f.errors(), []); assert.doesNotMatch(await f.text(), INTERNAL); } finally { await f.close(); } });
  const did = kind => f.actions.filter(action => action.kind === kind);
  return { f, browser, did, times: (kind, count) => f.until(() => did(kind).length >= count),
    title: words => f.user.see(`document.querySelector('main h1')?.innerText === ${JSON.stringify(words)}`),
    offered: () => browser.evaluate(`[...document.querySelectorAll('main button')].filter(node => node.checkVisibility()).map(node => node.innerText.trim() + (node.disabled || node.getAttribute('aria-disabled') === 'true' ? ' (off)' : ''))`) };
}

test('AIRK 1.9 needs the standalone installer and a new check, without an upgrade review', options, async t => {
  const { f, browser, title, times, did } = await open(t, setup('incompatible', 'standalone', undefined, {
    installed: { version: '1.9.14' }, bundled: { version: '1.10.1', signed: true }, sentence: 'AIRK 1.9 is installed.',
  }));
  await title('Install AIRK 1.10 separately');
  await f.says('Setup leaves your 1.9 indexes and settings in place.');
  await f.says('Add your folders again');
  assert.deepEqual(await browser.evaluate("[...document.querySelectorAll('main a')].map(a => [a.textContent, a.href])"),
    [['Download AIRK 1.10', 'https://airk.ioka.io/#downloads']]);
  await f.user.press(control('Check again'));
  await times('check', 1);
  assert.deepEqual(did('setup-review'), []);
});

// The state, its title, its label, every button, and what the main button asks of the window.
const DETAILS = 'View setup details', finished = { kind: 'done', result: { state: 'complete', action: 'install', packageVersion: '1.9.201', locations: LOCATIONS, installed: pair('1.9.201'), summary: 'AIRK 1.9.201 is installed with new, empty storage.\nAdd your folders again in AIRK Management after Setup.' } }, NONE = 'This development build has no AIRK setup.', UNREAD = { bundle: 'unknown', bundled: undefined };
for (const [name, view, title, pill, buttons, press, action] of [
  ['a compatible pair is used as it is', connected(), 'Use your existing installation', 'Compatible', [DETAILS, 'Open Admin'], null],
  ['a compatible older pair offers the newer files', connected({ bundled: { version: '1.9.202', signed: true }, update: true }), 'Use your existing installation', 'Compatible', [DETAILS, 'Review upgrade', 'Open Admin'], 'Review upgrade', { kind: 'setup-review' }],
  ['a repair names the file', setup('unverified', 'repair', review('repair', { installed: pair('1.9.201'), damage: 'airk.exe' })), 'Repair AIRK', 'Action needed', [DETAILS, 'Not now', 'Repair'], 'Repair', { kind: 'setup-approve', review: 'r1', action: 'repair', acknowledged: false }],
  ['an upgrade replaces both programs', setup('incompatible', 'upgrade', review('upgrade', { installed: pair('1.9.200') })), 'Update the service and CLI', 'Update available', [DETAILS, 'Not now', 'Upgrade'], 'Upgrade', { kind: 'setup-approve', review: 'r1', action: 'upgrade', acknowledged: false }],
  ['an interrupted setup continues', setup('not_installed', 'install', review('resume')), 'Resume an interrupted install', 'Action needed', [DETAILS, 'Not now', 'Continue setup'], 'Continue setup', { kind: 'setup-approve', review: 'r1', action: 'resume', acknowledged: false }],
  ['a stopped service is started', setup('stopped', 'start', undefined, { installed: { version: '1.9.201', program: LOCATIONS.program } }), 'Start the local service', 'Stopped', [DETAILS, 'Not now', 'Start service'], 'Start service', { kind: 'start' }],
  ['a newer AIRK is never replaced', setup('incompatible', 'update_extension', undefined, { installed: { version: '1.10.0', program: LOCATIONS.program } }), 'Update the extension', 'Incompatible', [DETAILS, 'Not now', 'Update extension'], 'Update extension', { kind: 'update-extension' }],
  ['a newer AIRK that is damaged is not replaced either', setup('unverified', 'update_extension', undefined, { installed: { version: '1.10.0' } }), 'Update the extension', 'Incompatible', [DETAILS, 'Not now', 'Update extension'], 'Update extension', { kind: 'update-extension' }],
  ['a package that is older than the installed AIRK', setup('incompatible', 'upgrade', { kind: 'failed', message: 'This package contains 1.9.201, which is older than the installed version.', next: 'update-extension' }), 'Update the service and CLI', 'Incompatible', [DETAILS, 'Not now', 'Update extension'], 'Update extension', { kind: 'update-extension' }],
  ['a result that is not known can only be checked', setup('not_installed', 'install', { kind: 'failed', message: 'The result of AIRK setup is not known.', folder: `${HOME}-installer`, next: 'check' }), 'Install AIRK on this computer', 'No installation found', [DETAILS, 'Check again'], 'Check again', { kind: 'check' }],
  ['a setup that did not start is reviewed again', setup('not_installed', 'install', { kind: 'failed', message: 'Another AIRK setup is running.' }), 'Install AIRK on this computer', 'No installation found', [DETAILS, 'Not now', 'Check again'], 'Check again', { kind: 'setup-review' }],
  ['a blocker stops the approval', setup('incompatible', 'upgrade', review('upgrade', { installed: pair('1.9.200'), blockers: ['Close the program that uses airk.exe.'] })), 'Update the service and CLI', 'Update available', [DETAILS, 'Not now', 'Check again'], 'Check again', { kind: 'setup-review' }],
  ['a blocker also stops placing the files again', connected({ step: review('reuse', { installed: pair('1.9.201'), blockers: ['Close the program that uses airk.exe.'] }) }), 'Use your existing installation', 'Compatible', [DETAILS, 'Check again'], 'Check again', { kind: 'setup-review' }],
  ['a reviewed update of a pair that works can wait', connected({ update: true, step: review('upgrade', { installed: pair('1.9.200') }) }), 'Update the service and CLI', 'Update available', [DETAILS, 'Not now', 'Upgrade'], 'Not now', { kind: 'setup-later' }],
  ['a healthy installation can get its files again', connected({ step: review('reuse', { installed: pair('1.9.201') }) }), 'Use your existing installation', 'Compatible', [DETAILS, 'Place files again', 'Open Admin'], 'Place files again', { kind: 'setup-approve', review: 'r1', action: 'repair', acknowledged: false }],
  ['a package without an installer promises none', setup('not_installed', 'install', undefined, { bundle: 'absent', bundled: undefined, unavailable: NONE }), 'AIRK is not installed', 'No installation found', [DETAILS, 'Help', 'Not now', 'Check again'], 'Check again', { kind: 'check' }],
  ['a damaged installation without an installer promises no repair', setup('unverified', 'repair', undefined, { bundle: 'absent', bundled: undefined, unavailable: NONE }), 'AIRK is damaged', 'Action needed', [DETAILS, 'Help', 'Not now', 'Check again'], 'Check again', { kind: 'check' }],
  ['an extension that is not read yet promises no installation', setup('not_installed', 'install', undefined, UNREAD), 'AIRK is not installed', 'Checking', [DETAILS, 'Not now'], null],
  ['an extension that is not read yet promises no repair', setup('unverified', 'repair', undefined, UNREAD), 'AIRK is damaged', 'Checking', [DETAILS, 'Not now'], null],
  ['an extension that is not read yet promises no upgrade', setup('incompatible', 'upgrade', undefined, UNREAD), 'AIRK needs an update', 'Checking', [DETAILS, 'Not now'], null],
  ['a finished setup opens Admin', connected({ step: finished }), 'AIRK is ready', 'Ready', [DETAILS, 'Open Admin'], null],
  ['a finished setup whose service stopped offers the start', setup('stopped', 'start', finished), 'Start the local service', 'Stopped', [DETAILS, 'Start service'], 'Start service', { kind: 'start' }],
  ['a finished setup whose programs changed offers the repair', setup('unverified', 'repair', finished), 'Repair AIRK', 'Action needed', [DETAILS, 'Review repair'], 'Review repair', { kind: 'setup-review' }],
]) {
  test(`setup: ${name}`, options, async t => {
    const { f, browser, title: titled, offered, times, did } = await open(t, view);
    await titled(title);
    assert.equal(await f.focused(), title, 'the page takes the focus');
    assert.equal(await browser.evaluate(`document.querySelector('main .pill').innerText`), pill);
    assert.deepEqual(await offered(), buttons);
    assert.deepEqual(await overflow(browser), []);
    assert.deepEqual(f.actions.filter(item => item.kind !== 'setup-open' && item.kind !== 'setup-review'), [], 'nothing is approved by itself');
    if (press) {
      f.actions.length = 0;
      await f.user.press(control(press));
      await times(action.kind, 1);
      assert.deepEqual(did(action.kind), [action]);
    }
    if (view.setup.step === finished) {
      await f.says('Setup finished: AIRK 1.9.201 is installed.');
      await f.says('Add your folders again in AIRK Management after Setup.');
      await f.says(`The command shortcut rk is ${HOME}\\bin\\rk.exe.`);
      await f.says('Open a new terminal and run rk version or airk version.');
    }
    if (view.setup.unavailable) { await f.says(NONE); await f.user.press(control('Help')); await f.says('Searches the installed manual only.'); }
  });
}

test('the review waits until the extension knows its installer', options, async t => {
  const { f, title, offered, did, times } = await open(t, setup('not_installed', 'install', undefined, UNREAD));
  await title('AIRK is not installed');
  await f.says('Looking for AIRK setup in this extension.');
  await times('setup-open', 1);
  assert.deepEqual([did('setup-review'), await offered()], [[], [DETAILS, 'Not now']]);
  f.change(setup('not_installed', 'install'));
  await times('setup-review', 1);
  await title('Install AIRK on this computer');
});

test('the table shows what is installed now, and the receipt keeps its own version and folder', options, async t => {
  const now = { version: '1.9.202', program: 'D:\\airk\\program' }, { f, browser } = await open(t, connected({ installed: now, step: finished }));
  await f.says('Setup finished: AIRK 1.9.201 is installed.');
  const shown = () => browser.evaluate(`[...document.querySelectorAll('main tbody tr')].map(row => row.cells[1].innerText)`), folder = () => browser.evaluate(`document.querySelector('main .part .path').innerText`);
  assert.deepEqual([await shown(), await folder()], [['1.9.202', '1.9.202'], 'D:\\airk\\program']);
  assert.equal(await browser.evaluate(`[...document.querySelectorAll('main .path')].some(node => node.innerText === ${JSON.stringify(LOCATIONS.program)})`), true, 'the receipt names its own folder');
  f.change(setup('not_installed', 'install', finished));
  await f.user.see(`document.querySelector('main tbody tr').cells[1].innerText === 'Not installed'`);
  await f.says('Setup finished: AIRK 1.9.201 is installed.');
});

test('the page asks for one review when the user came for setup, and never when VS Code restored the tab', options, async t => {
  const asked = await open(t, setup('not_installed', 'install'));
  await asked.times('setup-review', 1);
  await asked.title('Install AIRK on this computer');
  asked.f.change(setup('not_installed', 'install', { kind: 'reviewing' }));
  await asked.f.says('Reading');
  asked.f.change(setup('not_installed', 'install', { kind: 'failed', message: 'Setup could not start.' }));
  await asked.f.says('Setup could not start.');
  assert.equal(asked.did('setup-review').length, 1);
  await asked.f.close();
  const restored = await open(t, setup('not_installed', 'install'), { path: '', kept: { path: '/admin/setup', view: { name: 'list' } } });
  await restored.title('Install AIRK on this computer');
  assert.deepEqual(await restored.offered(), [DETAILS, 'Not now', 'Review setup']);
  assert.deepEqual(restored.did('setup-review'), []);
  await restored.f.user.press(control('Review setup'));
  await restored.times('setup-review', 1);
});

test('the first install asks for the command shortcut, in each of its three forms', options, async t => {
  const { f, did, title, offered, times } = await open(t, setup('not_installed', 'install', review('install')));
  await title('Install AIRK on this computer');
  assert.deepEqual(await offered(), [DETAILS, 'Not now', 'Choose shortcut']);
  await f.user.press(control(DETAILS));
  for (const folder of Object.values(LOCATIONS)) await f.says(folder);
  await f.says('Publisher verified. Folders and agent settings stay unchanged.');
  await f.user.press(control('Choose shortcut'));
  await title('Choose a command shortcut');
  assert.equal(await f.focused(), 'Choose a command shortcut');
  const choose = value => f.user.press(`document.querySelector('input[name=shortcut][value=${value}]')`), name = `document.querySelector('fieldset input[type=text]')`;
  await f.says('run rk version or airk version.');
  await choose('named');
  for (const wrong of ['1ab', 'a b']) {
    await f.user.type(name, wrong);
    assert.equal((await offered()).at(-1), 'Install (off)', wrong);
  }
  await f.user.type(name, 'ax');
  await f.says('run ax version or airk version.');
  await f.user.press(control('Install'));
  await times('setup-approve', 1);
  await choose('none');
  await f.says('open a new terminal and run airk version.');
  await f.user.press(control('Install'));
  await times('setup-approve', 2);
  await choose('automatic');
  await f.user.press(control('Install'));
  await times('setup-approve', 3);
  const approved = shortcut => ({ kind: 'setup-approve', review: 'r1', action: 'install', acknowledged: false, shortcut });
  assert.deepEqual(did('setup-approve'), [approved({ kind: 'named', name: 'ax' }), approved({ kind: 'none' }), approved({ kind: 'automatic' })]);
  await f.user.press(control('Cancel'));
  await title('Install AIRK on this computer');
});

test('a replacement needs the acknowledgement of the review that is on the page', options, async t => {
  const replace = (version, id) => setup('incompatible', 'upgrade', review('replace', { installed: pair(version, null), needsAcknowledgement: true, summary: `Setup removes AIRK ${version} and its indexes.` }, false, id));
  const { f, title, offered, times, did } = await open(t, replace('1.9.12'));
  await title('Replace the installed AIRK');
  await f.says('Setup removes AIRK 1.9.12 and its indexes.');
  assert.deepEqual(await offered(), [DETAILS, 'Not now', 'Replace (off)']);
  await f.user.press(`document.querySelector('main input[type=checkbox]')`);
  await f.user.press(control('Replace'));
  await times('setup-approve', 1);
  assert.deepEqual(did('setup-approve'), [{ kind: 'setup-approve', review: 'r1', action: 'replace', acknowledged: true }]);
  f.change(setup('incompatible', 'upgrade', { kind: 'working', action: 'replace' }));
  await f.says('Setup is running. It continues when you close this window.');
  assert.equal((await offered()).includes('Not now'), false);
  // The computer changed, so the installer answers with another review.
  const next = replace('1.9.13', 'r2');
  next.setup.step = { ...next.setup.step, changed: true };
  f.change(next);
  await f.says('The computer changed after the last review, so nothing was done.');
  await f.says('Setup removes AIRK 1.9.13 and its indexes.');
  assert.deepEqual(await offered(), [DETAILS, 'Not now', 'Replace (off)']);
  // A review that says the same is another review too.
  await f.user.press(`document.querySelector('main input[type=checkbox]')`);
  await f.user.see(control('Replace'));
  f.change(replace('1.9.13', 'r3'));
  await f.user.see(`document.querySelector('main input[type=checkbox]').checked === false`);
  assert.deepEqual(await offered(), [DETAILS, 'Not now', 'Replace (off)']);
});

test('another review closes the choice of a shortcut that belonged to the earlier one', options, async t => {
  const { f, title, times, did } = await open(t, setup('not_installed', 'install', review('install')));
  await f.user.press(control('Choose shortcut'));
  await title('Choose a command shortcut');
  f.change(setup('not_installed', 'install', review('install', {}, false, 'r2')));
  await title('Install AIRK on this computer');
  await f.user.press(control('Choose shortcut'));
  await f.user.press(control('Install'));
  await times('setup-approve', 1);
  assert.deepEqual(did('setup-approve'), [{ kind: 'setup-approve', review: 'r2', action: 'install', acknowledged: false, shortcut: { kind: 'automatic' } }]);
});

test('at twice the zoom in high contrast the keyboard alone chooses a shortcut and submits it', options, async t => {
  // A group of 480 pixels at 200 % gives the page 240 pixels, each drawn with two.
  const { f, browser, title, times, did } = await open(t, setup('not_installed', 'install', review('install')), { size: { width: 240, height: 360 }, scale: 2, theme: 'contrast' });
  await title('Install AIRK on this computer');
  const seen = async () => assert.deepEqual(await browser.evaluate(`(() => { const node = document.activeElement, style = getComputedStyle(node), { left, right, top, bottom } = node.getBoundingClientRect();
    return [left >= -1 && right <= innerWidth + 1, top >= -1 && bottom <= innerHeight + 1, style.outlineStyle !== 'none' && parseFloat(style.outlineWidth) >= 1]; })()`), [true, true, true], await f.focused());
  const reach = async name => { for (let press = 0; press < 20 && await f.focused() !== name; press++) { await f.user.key('Tab'); } assert.equal(await f.focused(), name); await seen(); };
  await reach('Choose shortcut');
  await f.user.key('Enter');
  await title('Choose a command shortcut');
  assert.equal(await f.focused(), 'Choose a command shortcut');
  for (let press = 0; press < 20 && !await browser.evaluate(`document.activeElement.name === 'shortcut'`); press++) await f.user.key('Tab');
  await f.user.key('ArrowDown');
  await f.user.see(`document.activeElement.value === 'named' && document.activeElement.checked`);
  await seen();
  await f.user.key('Tab');
  for (const letter of 'ax') await f.user.key(letter);
  await seen();
  assert.deepEqual(await overflow(browser), []);
  await f.user.key('Enter');
  await times('setup-approve', 1);
  assert.deepEqual(did('setup-approve')[0].shortcut, { kind: 'named', name: 'ax' });
});

test('Not now, the guide and the log go to the window', options, async t => {
  const { f, times } = await open(t, setup('not_installed', 'install', review('install')));
  await f.user.press(control(DETAILS));
  for (const [label, kind] of [['Installation guide', 'setup-guide'], ['Show AIRK log', 'setup-log'], ['Not now', 'setup-later']]) { await f.user.press(control(label)); await times(kind, 1); }
});

test('setup fits a narrow group and twice the zoom, with long paths', options, async t => {
  const { f, browser } = await open(t, setup('not_installed', 'install', review('install', { summary: 'C:\\' + 'long-folder-name\\'.repeat(12) })), { size: { width: 420, height: 640 } });
  await f.user.press(control(DETAILS));
  const fits = async where => {
    for (const width of [420, 360, 300]) {
      await browser.call('Emulation.setDeviceMetricsOverride', { width, height: 480, deviceScaleFactor: width === 360 ? 2 : 1, mobile: false });
      assert.deepEqual(await overflow(browser), [], `${where} at ${width}`);
    }
  };
  await fits('the review');
  await f.user.press(control('Choose shortcut'));
  await f.user.press(`document.querySelector('input[name=shortcut][value=named]')`);
  await fits('the shortcut');
});
