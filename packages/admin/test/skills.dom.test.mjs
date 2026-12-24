// SPDX-License-Identifier: Apache-2.0
// The AIRK skills in Admin as a person uses them: the choice, the review, the
// change, what is left alone, and an answer that never arrives. The expected
// requests are written by hand from the contract of the four operations.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { named } from '../../../scripts/ui-review/admin-steps.mjs';
import { payments } from './shellFixture.mjs';
import { held, shellPage } from './shellPageTest.mjs';
import { edited, everything, foreign, installed, older, REQUEST, skillsAnswer } from './skillsFixture.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };
const SHARED = 'C:\\Users\\Public\\.agents\\skills', AGENTS = '/admin/manage/agents';
const NAMES = ['airk-navigate', 'airk-map-change', 'airk-requirements', 'airk-plan', 'airk-review', 'airk-troubleshoot', 'airk-test', 'airk-decide', 'airk-issue', 'airk-pr', 'airk-handoff'];
const mixed = () => ({ 'airk-navigate': older, 'airk-map-change': installed, 'airk-review': edited, 'airk-pr': foreign });
const open = (t, rows = {}, more = {}, ask) => shellPage(t, { path: AGENTS, state: { ...payments(), skills: { [SHARED]: rows }, ...more }, ask });
const codex = more => ({ client: 'codex', shared: false, ...more });
/** Neither of the texts that a page about skills may never show. */
const honest = words => assert.doesNotMatch(words, /Codex (?:found|loaded|has loaded|sees|is running)|discovered|connected|ready to use/i);

test('all skills are reviewed with their exact folder, installed once and shown with what AIRK cannot know', options, async t => {
  const page = await open(t);
  await page.see('11 skills for Codex');
  await page.see(SHARED);
  assert.deepEqual(page.sent('skills.list')[0], codex());
  await page.press('Install all 11');
  await page.see('Install 11');
  assert.equal(await page.focused(), 'Review skill installation');
  const review = await page.read();
  for (const words of [SHARED, 'This folder does not exist yet.', 'Also read by VS Code, Copilot CLI, Grok CLI, Antigravity CLI. Other programs may read it too.', 'Codex always uses this shared folder.', 'AIRK 1.10.0', '11 selected', 'Nothing is downloaded.', 'MCP access and your project files stay unchanged.']) assert.ok(review.includes(words), words);
  assert.deepEqual(page.sent('skills.preview'), [codex({ action: 'install', selection: { kind: 'all' } })]);
  assert.deepEqual(page.sent('skills.apply'), []);
  await page.press('Install 11');
  await page.see('11 skills installed');
  assert.equal(await page.focused(), '11 skills installed');
  assert.deepEqual(page.sent('skills.apply'), [codex({ action: 'install', selection: { kind: 'all' }, request_id: REQUEST, confirm: null })]);
  const end = await page.read();
  for (const words of [SHARED, 'Try Review in Codex', 'check /skills', 'Package files\n11 verified', 'Client discovery\nCheck in Codex', 'Retrieval with Review\nNot yet tested']) assert.ok(end.includes(words), words);
  honest(end);
  await page.press('Copy', 'Try Review in Codex');
  await page.user.see('window.copied.length === 1');
  assert.deepEqual(await page.copied(), ['$airk-review Review my change for missed consumers. Leave my files alone.']);
  await page.press('View files');
  await page.press('Review');
  await page.see('Follow these steps.');
  assert.deepEqual(page.sent('skills.compare'), [codex({ name: 'airk-review' })]);
  await page.press('Hide files');
  await page.gone('Follow these steps.');
  await page.press('Done');
  await page.see('11 of 11 are in your personal folder.');
  await page.gone('Install all 11');
});

test('a choice is kept while a guide is open, and only the chosen skills are reviewed', options, async t => {
  const page = await open(t);
  await page.press('Choose skills');
  await page.see('5 of 11 selected');
  assert.equal(await page.focused(), 'Choose AIRK skills');
  await page.press('All 11');
  await page.see('11 of 11 selected');
  await page.press('Recommended · 5');
  await page.see('5 of 11 selected');
  await page.press('Custom');
  for (const title of ['Navigate', 'Map change', 'Requirements', 'Plan', 'Review']) await page.press(title);
  await page.see('0 of 11 selected');
  await page.user.see(`document.querySelector('#skills-review').disabled`);
  await page.press('Handoff');
  await page.press('Navigate');
  await page.see('2 of 11 selected');
  await page.press('Guide to Handoff');
  await page.user.see(`location.pathname === '/admin/help/airk-handoff'`);
  await page.see('Copy guide');
  await page.browser.evaluate('history.back()');
  await page.see('2 of 11 selected');
  await page.read();
  await page.press('Review 2 skills');
  await page.see('Install 2');
  assert.deepEqual(page.sent('skills.preview'), [codex({ action: 'install', selection: { kind: 'names', names: ['airk-navigate', 'airk-handoff'] } })]);
  await page.press('Edit selection');
  await page.see('2 of 11 selected');
  await page.press('Review 2 skills');
  await page.press('Cancel');
  await page.see('2 of 11 selected');
  await page.press('Review 2 skills');
  await page.press('Install 2');
  await page.see('2 skills installed');
  await page.press('AIRK skills', 'Location');
  // The finished choice is gone, and the page shows what the folder holds.
  await page.see('5 of 11 selected');
  await page.user.see(`[...document.querySelectorAll('.pill')].filter(node => node.innerText === 'Installed').length === 2`);
  await page.press('Cancel');
  await page.see('2 of 11 are in your personal folder.');
});

test('what a person changed or wrote is left alone, and its files can be compared', options, async t => {
  const page = await open(t, mixed());
  await page.press('Choose skills');
  await page.see('Changed after AIRK installed it (SKILL.md changed, notes.md extra).');
  await page.see('A folder that AIRK did not install (SKILL.md changed).');
  await page.press('Agent setup', 'Location');
  await page.press('Install all 11');
  await page.see('Install 7');
  const review = await page.read();
  for (const words of ['Requirements, Plan, Troubleshoot, Test, Decide, Issue, Handoff', 'Already current\n\nMap change', 'Left alone', 'Navigate: from the earlier AIRK 1.9.9. An update replaces it.', 'Review: changed after AIRK installed it (SKILL.md changed, notes.md extra).', 'PR: a folder that AIRK did not install (SKILL.md changed).']) assert.ok(review.includes(words), words);
  await page.press('Compare files for Review');
  await page.see('My own line.');
  await page.see('My notes.');
  await page.see('Only here');
  await page.user.see(named('Hide files for Review') + '?.getAttribute("aria-expanded") === "true"');
  await page.press('Hide files for Review');
  await page.gone('My own line.');
  await page.user.see(named('Compare files for Review') + '?.getAttribute("aria-expanded") === "false"');
  await page.press('View package files');
  await page.press('Requirements');
  await page.see('# airk-requirements');
  await page.press('Hide files');
  await page.gone('# airk-requirements');
  // The choice behind "Install all" opens as it was asked.
  await page.press('Edit selection');
  await page.see('11 of 11 selected');
  await page.press('Review 11 skills');
  await page.press('Install 7');
  // The service calls a result with skills that it left alone incomplete.
  await page.see('Not every skill has the requested state');
  const end = await page.read();
  assert.ok(end.includes('7 installed, 1 unchanged, 3 left alone'), end);
  assert.ok(end.includes('left alone: changed after AIRK installed it'), end);
  assert.deepEqual(page.state.skills[SHARED]['airk-review'], edited);
});

test('an update and a removal cover only what AIRK installed, and a removal asks for the name of the client', options, async t => {
  const page = await open(t, mixed());
  await page.see('1 skill is from an earlier AIRK.');
  await page.press('Review update');
  await page.press('Update 1');
  await page.see('1 skill updated');
  await page.press('Check for updates');
  await page.see('Nothing to change.');
  await page.press('Back');
  await page.gone('from an earlier AIRK');
  await page.press('Review removal');
  await page.see('Type codex to confirm');
  await page.see('AIRK removes only copies that it installed and nobody changed.');
  await page.user.see(`${named('Remove 2')}.disabled`);
  await page.type('Type codex to confirm', 'Codex');
  await page.user.see(`${named('Remove 2')}.disabled`);
  await page.type('Type codex to confirm', 'codex');
  await page.press('Remove 2');
  await page.see('2 skills removed');
  await page.see('A session in Codex that is already open can still use them.');
  honest(await page.read());
  assert.deepEqual(page.sent('skills.apply').at(-1), codex({ action: 'remove', selection: { kind: 'all' }, request_id: REQUEST, confirm: 'codex' }));
  assert.deepEqual(Object.keys(page.state.skills[SHARED]), ['airk-review', 'airk-pr']);
  await page.press('Done');
  await page.gone('Review removal');
});

test('the chooser offers the update and the removal of the chosen skills, also of one that this release no longer has', options, async t => {
  const page = await open(t, { ...mixed(), 'airk-old': { state: 'unsupported', managed: true, reason: 'not_in_release', installed_release: '1.9.9' } });
  await page.press('Choose skills');
  await page.press('Review update of 1');
  await page.see('Update 1');
  assert.deepEqual(page.sent('skills.preview').at(-1), codex({ action: 'update', selection: { kind: 'names', names: ['airk-navigate'] } }));
  await page.press('Cancel');
  await page.see('Not in this release');
  await page.press('airk-old');
  // It is no skill that can be installed.
  await page.see('5 of 11 selected');
  await page.press('Review removal of 3');
  await page.type('Type codex to confirm', 'codex');
  await page.press('Remove 3');
  await page.see('3 skills removed');
  assert.deepEqual(page.sent('skills.preview').at(-1).selection, { kind: 'names', names: ['airk-navigate', 'airk-map-change', 'airk-old'] });
});

test('each client has its own folder, a shared folder is a choice, and an unknown client gets the steps by hand', options, async t => {
  const page = await open(t);
  await page.see('11 skills for Codex');
  await page.gone('Skills folder');
  await page.choose('Client', 'claude');
  await page.see('C:\\Users\\Public\\.claude\\skills');
  await page.gone('Skills folder');
  await page.choose('Client', 'grok');
  await page.see('C:\\Users\\Public\\.grok\\skills');
  await page.choose('Skills folder', 'shared');
  await page.see(SHARED);
  assert.deepEqual(page.sent('skills.list').at(-1), { client: 'grok', shared: true });
  await page.press('Copy CLI command');
  await page.press('Manual setup');
  await page.see('airk skills guide grok --shared');
  await page.press('Manual setup');
  await page.gone('airk skills guide grok --shared');
  await page.user.see('window.copied.length === 1');
  assert.deepEqual(await page.copied(), ['airk skills install grok --all --shared']);
  await page.press('Install all 11');
  await page.press('Install 11');
  await page.see('/airk-review Review my change');
  assert.deepEqual([page.sent('skills.apply')[0].client, page.sent('skills.apply')[0].shared], ['grok', true]);
  // The choice of the client stays while another page is open.
  await page.tab('Folders');
  await page.see('The index matches the saved files');
  await page.tab('Agent setup');
  await page.see('11 skills for Grok CLI');
  await page.choose('Client', 'other');
  await page.see('airk skills guide other');
  await page.see('it changes nothing there');
  assert.ok(page.sent('skills.list').every(asked => asked.client !== 'other'));
  honest(await page.read());
});

test('a lost answer is looked up in the folder and never sent again', options, async t => {
  let lost = 0;
  const page = await open(t, {}, {}, (operation, body, state) => {
    if (operation !== 'skills.apply') return undefined;
    // The first change arrives and its answer does not. The second one never arrives.
    if (lost++ === 0) skillsAnswer(operation, body, state);
    return { drop: true };
  });
  await page.press('Install all 11');
  await page.press('Install 11');
  await page.press('Check what happened');
  await page.see('11 managed skills found');
  await page.see('The answer of AIRK was lost. These are the results of checking the folder again.');
  assert.equal(page.sent('skills.apply').length, 1);
  await page.press('Review removal');
  await page.type('Type codex to confirm', 'codex');
  await page.press('Remove 11');
  await page.press('Check what happened');
  await page.see('Not every skill has the requested state');
  await page.see('Each skill');
  await page.gone('skills removed');
  await page.press('Done');
  await page.press('Review removal');
  await page.see('Remove 11');
  assert.equal(page.sent('skills.apply').length, 2);
  assert.equal(page.sent('skills.preview').length, 3);
  await page.read();
});

test('a change that still runs after a lost answer is followed until the folder has it', options, async t => {
  const page = await open(t, {}, {}, operation => operation === 'skills.apply' ? { drop: true } : undefined);
  await page.press('Install all 11');
  await page.press('Install 11');
  await page.see('Check what happened');
  page.state.skillsMore = { running: true, left_behind: ['C:\\Users\\Public\\.agents\\.airk-skills-7f'] };
  await page.press('Check what happened');
  await page.see('AIRK is still at work: installing 11 skills for Codex.');
  await page.see('Another AIRK program is changing skills now.');
  await page.see('The other program can be using it. List the skills again when it has finished.');
  await page.gone('Look into it before you delete it');
  page.state.skillsMore = { left_behind: ['C:\\Users\\Public\\.agents\\.airk-skills-7f'] };
  page.state.skills[SHARED] = everything();
  await page.see('AIRK did not finish: installing 11 skills for Codex.');
  assert.equal(page.sent('skills.apply').length, 1);
  await page.tab('Folders');
  await page.tab('Agent setup');
  await page.see('It can hold copies of skills that AIRK moved there. Look into it before you delete it.');
  await page.read();
});

test('a change whose page was left ends in Admin with what it did and what it did not', options, async t => {
  const gate = held(), page = await open(t, {}, { skillsFail: 'airk-plan' }, (operation, body, state) => operation === 'skills.apply' ? gate.ask().then(() => skillsAnswer(operation, body, state)) : undefined);
  await page.press('Install all 11');
  await page.press('Install 11');
  await gate.arrived;
  await page.tab('Folders');
  await page.see('AIRK has not answered yet: installing 11 skills for Codex.');
  gate.release();
  await page.see('AIRK did not finish: installing 11 skills for Codex. 3 installed, 1 failed, 7 not attempted.');
  await page.see('Agent setup shows the state of each skill.');
  assert.equal(page.sent('skills.apply').length, 1);
  await page.read();
});

test('a stop in the middle names each skill, and the next review offers only the rest', options, async t => {
  const page = await open(t, {}, { skillsFail: 'airk-plan' });
  await page.press('Install all 11');
  await page.press('Install 11');
  await page.see('Not every skill has the requested state');
  const end = await page.read();
  for (const words of ['3 installed, 1 failed, 7 not attempted', 'failed. Another program has a file of this skill open.', 'Package files\nLook at them first']) assert.ok(end.includes(words), words);
  assert.ok(!end.includes('verified'));
  page.state.skillsFail = null;
  await page.press('Done');
  await page.press('Install all 11');
  await page.press('Install 8');
  await page.see('8 skills installed');
});

test('a refusal is shown in the words of the service, and nothing is claimed', options, async t => {
  const said = 'Another account can write to this folder.', refusal = (code, message) => ({ httpStatus: 409, error: { code, class: 'refused', retryable: false, native: { code, message, retryable: false } } });
  const retry = held();
  const page = await open(t, {}, { broken: true }, (operation, body, state) => !operation.startsWith('skills.') ? undefined : state.broken ? refusal('skill_folder_unsafe', said)
    : operation === 'skills.apply' && state.changed ? refusal('review_changed', 'The skills changed after this review. This change was not made.')
    : operation === 'skills.preview' && state.retrying ? retry.ask().then(() => skillsAnswer(operation, body, state)) : undefined);
  await page.see(said);
  await page.see('The state of your skills is not known.');
  page.state.broken = false;
  await page.press('Try again', 'AIRK skills');
  await page.see('Use one guide at a time or keep a collection for future tasks.');
  await page.press('Install all 11');
  page.state.changed = true;
  await page.press('Install 11');
  await page.see('This change was not made.');
  await page.gone('skills installed');
  page.state.changed = false;
  await page.press('Review again');
  await page.press('Install 11');
  await page.see('11 skills installed');
  page.state.broken = true;
  await page.press('Check for updates');
  await page.see(said);
  assert.equal(await page.focused(), 'Review skill update');
  page.state.broken = false;
  page.state.retrying = true;
  await page.user.key('Tab');
  assert.equal(await page.focused(), 'Try again');
  await page.user.key('Enter');
  await retry.arrived;
  try {
    await page.see('Comparing your personal folder with this release');
    assert.equal(await page.focused(), 'Review skill update');
  } finally { retry.release(); }
  await page.see('Nothing to change.');
  assert.equal(await page.focused(), 'Review skill update');
  await page.user.key('Tab');
  assert.equal(await page.focused(), 'View package files');
  await page.press('Back');
  await page.see('11 skills for Codex');
  await page.read();
});

test('the list and review omit other copies and unchecked folders', options, async t => {
  const copy = 'C:\\Users\\Public\\.codex\\skills\\airk-plan', page = await open(t, {}, { skillsMore: { copies: { 'airk-plan': [{ path: copy, wins: 'unknown' }] }, destination: { chosen_by: 'COPILOT_HOME', not_checked: ['C:\\elsewhere\\skills'] } } });
  const check = async () => {
    const text = await page.read();
    assert.ok(text.includes(SHARED));
    assert.ok(!text.includes(copy) && !text.includes('C:\\elsewhere\\skills'));
    assert.doesNotMatch(text, /is also in|which copy it uses|did not look there|second copy/i);
  };
  await page.see(SHARED);
  await check();
  await page.press('Install all 11');
  await page.see('COPILOT_HOME names this folder.');
  await check();
});

test('a name and a text with hidden characters are shown with them, and no text of a file becomes markup', options, async t => {
  const page = await open(t, { 'airk-review': edited }, {}, operation => operation !== 'skills.compare' ? undefined : { release: '1.10.0', destination: { client: 'codex', shared: true, path: SHARED, chosen_by: 'default', exists: true, readers: ['codex'], not_checked: [] },
    skill: { name: 'airk-review', recommended: true, other_copies: [], ...edited }, files: [{ path: 'SK\u202eILL.md', omitted: false, release_text: 'Ours', local_text: '<img src=x onerror="window.taken = true">\u200e', state: 'changed' }, { path: 'big.md', omitted: true, state: 'changed' }, { path: 'data.bin', omitted: false, state: 'extra' }] });
  await page.press('Install all 11');
  await page.press('Compare files for Review');
  await page.see('SK<U+202E>ILL.md');
  await page.see('<img src=x onerror="window.taken = true"><U+200E>');
  await page.see('There is too much text to show it here.');
  await page.see('This file is not text.');
  assert.equal(await page.browser.evaluate('window.taken ?? null'), null);
});

test('every guide of the release is in Help, without a sign-in or a service', options, async t => {
  const page = await shellPage(t, { path: '/admin/help/skills', state: payments(), stopped: true });
  await page.see('Look for missed consequences');
  assert.deepEqual(await page.browser.evaluate(`[...document.querySelectorAll('.help-main section a')].map(node => node.pathname.split('/').pop()).filter(name => name.startsWith('airk-')).sort()`), [...NAMES].sort());
  await page.user.press(`document.querySelector('.help-main a[href$="/airk-review"]')`);
  await page.see('Use without installing');
  assert.equal(await page.browser.evaluate(`document.querySelector('nav[aria-label="Help sections"] [aria-current]').innerText`), 'Skills');
  await page.see('Observed: the source shows it.');
  await page.press('Copy guide');
  await page.user.see('window.copied.length === 1');
  await page.press('Copy');
  await page.user.see('window.copied.length === 2');
  const [guide, prompt] = await page.copied();
  assert.match(guide, /^# Review a change\n/);
  assert.equal(prompt, 'Run `airk skills show airk-review --guide` and follow that guide. Review my change for missed consumers. Leave my files alone.');
  await page.press('View all skills');
  await page.see('Look for missed consequences');
  assert.deepEqual(page.requests, []);
});

for (const [name, prior, lost, expected] of [
  ['an unmanaged match', Object.fromEntries(Object.entries(everything()).filter(([name]) => name !== 'airk-review')), { ...everything(), 'airk-review': { ...installed, managed: false } }, 'the same files, not installed by AIRK'],
  ['a kept skill', { 'airk-review': edited }, { ...everything(), 'airk-review': edited }, 'left alone: changed after AIRK installed it'],
]) {
  test('lost skills reply reports ' + name, options, async t => {
    const page = await open(t, prior, {}, operation => operation === 'skills.apply' ? { drop: true } : undefined);
    await page.press('Install all 11');
    await page.press(name === 'a kept skill' ? 'Install 10' : 'Install 1');
    await page.see('Check what happened');
    page.state.skills[SHARED] = lost;
    await page.press('Check what happened');
    await page.see('Not every skill has the requested state');
    await page.see(expected);
    await page.see('Look at them first');
    await page.gone('10 verified');
    await page.gone('skills installed');
    assert.equal(page.sent('skills.apply').length, 1);
  });
}

test('an earlier staging folder keeps a lost reply from verifying the package', options, async t => {
  const leftover = 'C:\\Users\\Public\\.agents\\.airk-skills-7f';
  const page = await open(t, {}, {}, (operation, body, state) => {
    if (operation !== 'skills.apply') return undefined;
    skillsAnswer(operation, body, state);
    state.skillsMore = { left_behind: [leftover] };
    return { drop: true };
  });
  await page.press('Install all 11');
  await page.press('Install 11');
  await page.press('Check what happened');
  await page.see('Not every skill has the requested state');
  await page.see(leftover);
  await page.see('Look at them first');
  await page.gone('11 verified');
  assert.equal(page.sent('skills.apply').length, 1);
});

test('left skills reply reports durability doubts and refreshes the visible inventory', options, async t => {
  const gate = held(), leftover = 'C:\\Users\\Public\\.agents\\.airk-skills-7f';
  const page = await open(t, {}, {}, (operation, body, state) => operation === 'skills.apply' ? gate.ask().then(() => {
    const result = skillsAnswer(operation, body, state);
    result.checks.files = 'needs_review';
    result.left_behind = [leftover];
    result.results[0].error = { code: 'skill_not_durable', message: 'The disk did not confirm the change.', retryable: false };
    return result;
  }) : undefined);
  await page.press('Install all 11');
  await page.press('Install 11');
  await gate.arrived;
  await page.tab('Folders');
  await page.tab('Agent setup');
  await page.see('Use one guide at a time');
  gate.release();
  await page.see('AIRK did not finish: installing 11 skills for Codex.');
  await page.see('The disk did not confirm the change.');
  await page.see(leftover);
  await page.see('11 of 11 are in your personal folder.');
  await page.gone('AIRK finished:');
});


test('a post-write error offers a check and never resends the apply', options, async t => {
  const page = await open(t, {}, {}, (operation, body, state) => {
    if (operation !== 'skills.apply') return undefined;
    skillsAnswer(operation, body, state);
    return { httpStatus: 503, error: { code: 'service_request_outcome_unknown', class: 'unavailable', retryable: false } };
  });
  await page.press('Install all 11');
  await page.press('Install 11');
  await page.press('Check what happened');
  await page.see('11 managed skills found');
  assert.equal(page.sent('skills.apply').length, 1);
});
