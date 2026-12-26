// SPDX-License-Identifier: Apache-2.0
// The smaller journeys of the browser Workbench: from one end of a relationship
// to the other, the keyboard in "Where to search", the scroll place, a location
// that cannot be placed, and an Office file that changed or is gone.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { button, field, result } from '../../../scripts/ui-review/workbench-steps.mjs';
import { answers, at, cite, claims, ids, map, matches, output, paymentsGroup, payoutsGroup, refusal, relationships, status } from './evidenceFixture.mjs';
import { workbenchPage } from './workbenchPageTest.mjs';

const options = { skip: browserSkip, timeout: 60_000 };
const named = name => ({ kind: 'named', name });
const payments = async (t, more) => { const page = await workbenchPage(t, more); await page.choose('Payments'); await page.settled(); return page; };
const title = page => page.browser.evaluate(`document.querySelector('#ev-preview-title')?.innerText`);
/** Goes with Tab until this control has the focus. */
async function tabTo(page, label, most = 40) {
  for (let press = 0; press < most && await page.focused() !== label; press++) await page.user.key('Tab');
  assert.equal(await page.focused(), label);
}

test('the other end of a relationship opens from the keyboard, and back again', options, async t => {
  for (const size of ['wide', 'narrow']) {
    const page = await payments(t, { size });
    await page.map('settlement_date');
    await page.open('Edit site');
    await tabTo(page, 'Compare with Payments.xlsx · Payouts!D18');
    await page.user.key('Enter');
    await page.user.see(`document.querySelector('.ev-sheet')`);
    assert.deepEqual([await title(page), await page.focused()], ['Payments.xlsx', 'Payments.xlsx']);
    await tabTo(page, 'Referenced by src/csv.rs:87–89');
    await page.user.key('Enter');
    await page.user.see(`document.querySelector('.ev-code')`);
    assert.deepEqual([await title(page), await page.focused()], ['csv.rs', 'src/csv.rs']);
  }
});

const [dependency] = claims.filter(claim => claim.section === 'dependencies');
const dependencyFirst = body => output(body, { claims: [dependency, ...claims.filter(claim => claim !== dependency)] });
test('the overview opens both ends of its first relationship and maps the exact place', options, async t => {
  // The service gives the dependency first here. The view takes the first one that it gets.
  const page = await payments(t, { exchange: answers('overview', dependencyFirst) });
  await page.press('Inspect both ends');
  await page.user.see(`document.querySelector('.ev-code')`);
  assert.equal(await title(page), 'csv.rs');
  await page.press('Compare with tests/payout.rs:31');
  await page.user.see(`document.querySelector('#ev-preview-title')?.innerText === 'payout.rs' && document.querySelector('.ev-code')`);
  await page.press('Close the preview');
  assert.equal(await page.focused(), 'Inspect both ends');
  await page.press('Map change of src/csv.rs:87 in Exporter');
  await page.settled();
  await page.user.see(result('Edit site'));
  const { base, operation } = page.reads('map').at(-1);
  assert.deepEqual([base, operation.input.subject], [named('group:Payments'), { kind: 'target', target: 'src/csv.rs:87' }]);
});

test('Where to search works from the keyboard, and Escape gives the focus back', options, async t => {
  const page = await workbenchPage(t);
  await page.choose('Work');
  await page.settled();
  await page.browser.evaluate(`document.querySelector('.ev-where-button').focus()`);
  await page.user.key('Enter');
  await page.user.see(`document.querySelector('.ev-where [data-place]')`);
  // Nine locations exist and four are loaded, so the page does not say that all are.
  await page.see('Open a folder to load the locations below it.');
  await page.browser.evaluate(`document.querySelector('.ev-where [data-place]').focus()`);
  await page.user.key(' ');
  await page.user.see(`document.querySelector('.ev-selected').innerText.includes('apps')`);
  await page.user.key('ArrowDown');
  await page.user.key(' ');
  await page.user.see(`document.querySelector('.ev-selected').innerText.includes('archive')`);
  await page.close();
  assert.equal(await page.browser.evaluate(`document.activeElement.classList.contains('ev-where-button')`), true);
  assert.equal(page.reads('overview').at(-1).locations.include, undefined);
});

test('one narrow column gives the scroll place and the row back after a preview and after Help', options, async t => {
  const page = await payments(t, { size: 'narrow' });
  await page.find('settlement date');
  await page.more();
  await page.see('All results listed');
  await page.user.press(result('Payout review.pptx'));
  await page.user.see(`document.querySelector('.ev-slide')`);
  const before = await page.browser.evaluate(`document.querySelector('[data-scroll]').scrollTop`);
  await page.press('Back to results');
  await page.user.see(`document.querySelector('.ev-results')?.checkVisibility()`);
  const scroll = await page.browser.evaluate(`document.querySelector('.ev-results').scrollTop`);
  assert.ok(scroll > 0, `the list stays at its place, before ${before}`);
  assert.match(await page.focused(), /^Payout review\.pptx/);
  await page.press('Help');
  await page.user.see(`document.querySelector('#path')`);
  await page.browser.evaluate('history.back()');
  await page.user.see(`document.querySelectorAll('.ev-row-open').length === 6`);
  await page.user.see(`Math.abs(document.querySelector('.ev-results').scrollTop - ${scroll}) <= 2`);
});

test('an exclusion that AIRK cannot place blocks Apply until the user places or removes it', options, async t => {
  const opening = { base: named('group:Payments'), locations: { exclude: [{ path: 'docs' }] }, search: { query: 'settlement date', match: 'terms', kind: null, filters: {}, order: 'best', limit: 4, detail: false } };
  for (const step of ['place', 'remove']) {
    const page = await workbenchPage(t, { opening });
    await page.see('More than one folder holds this path');
    assert.equal(await page.browser.evaluate(`document.querySelectorAll('.ev-row').length`), 0);
    await page.where();
    await page.see('AIRK could not place these locations.');
    assert.equal(await page.browser.evaluate(`${button('Apply')}.disabled`), true);
    if (step === 'place') await page.user.pick(field('Folder that holds docs'), 'Exporter');
    else await page.press('Remove docs');
    await page.user.see(`!document.querySelector('.ev-unresolved')`);
    await page.apply();
    await page.user.see(`document.querySelectorAll('.ev-row-open').length === 4`);
    assert.deepEqual(page.reads('search').at(-1).locations.exclude ?? [], step === 'place' ? [{ path: 'docs', folder: 'Exporter' }] : []);
  }
});

test('a changed document says so and offers a refresh; a lost one offers its location', options, async t => {
  const lost = { 'export.docx': 'stale', 'Payout review.pptx': 'source_missing' };
  const page = await payments(t, { exchange: answers('read', ({ operation }) => lost[operation.input.path] && refusal(lost[operation.input.path])) });
  await page.find('settlement date');
  await page.more();
  await page.see('All results listed');
  await page.open('export.docx');
  await page.see('Saved file changed');
  const shown = () => page.browser.evaluate(`document.querySelector('.ev-preview').innerText.replace(/\\s+/g, ' ')`);
  assert.match(await shown(), /Stale.*Saved file changed.*This earlier text is for reference only.*Archive copies preserve the approved settlement date/);
  assert.ok(await page.browser.evaluate(`!!(${button('Refresh index')})`));
  await page.open('Payout review.pptx');
  await page.see('Original unavailable');
  assert.match(await shown(), /Unavailable.*Original unavailable.*moved or deleted/);
  assert.equal(await page.browser.evaluate(`!!(${button('Open original')})`), false);
  await page.press('Copy location');
  await page.user.see('window.copied.length === 1');
  assert.match((await page.copied())[0], /Payout review\.pptx.*slide 4/);
  await page.read();
});

test('two guarded relationships of one place are two rows, and an unchecked far end is named', options, async t => {
  const [site] = relationships, guarded = condition => ({ ...site, condition });
  const rows = [guarded('legacy is set'), guarded('legacy is not set')];
  const page = await payments(t, { exchange: answers('map', body => output(body, { relationships: rows, total: { kind: 'exact', count: 2 },
    verification: [{ at: rows[0].citations[0].at, check: 'matched' }, { at: rows[0].target_citations[0].at, check: 'mismatch' }] }, { continuation: undefined })) });
  await page.map('settlement_date');
  const listed = await page.rows();
  assert.equal(listed.length, 2);
  assert.match(listed[0], /legacy is set/);
  assert.match(listed[1], /legacy is not set/);
  for (const row of listed) assert.match(row, /Payments\.xlsx · Payouts!D18: Source changed/);
  await page.press('Preview 2 citations');
  const text = await page.user.see(`document.querySelector('.ev dialog[open] pre')?.innerText`);
  for (const part of ['legacy is set', 'legacy is not set', 'Payouts!D18']) assert.ok(text.includes(part), part);
});

test('a saved group shows what it leaves out, and a refresh of a part names the whole folder', options, async t => {
  const page = await workbenchPage(t, { groups: [paymentsGroup, payoutsGroup] });
  await page.choose('Payouts');
  await page.find('PAY-1047');
  assert.deepEqual((await page.rows()).map(row => row.split(' ')[0]), ['payouts.rs', 'Requirements.xlsx']);
  const text = await page.read();
  for (const part of ['Payouts · Saved group', '1 repository and 1 folder searched', 'Excluded specs/Payments/Drafts']) assert.ok(text.includes(part), part);
  assert.deepEqual([page.reads('search').at(-1).base, page.reads('search').at(-1).locations], [named('group:Payouts'), {}]);
  await page.press('Review refresh');
  await page.see('A refresh updates the whole folder.');
  assert.match(await page.read(), /Work D:\\work/);
  assert.equal(page.requests.filter(call => call.operation === 'jobs.enqueue').length, 0);
  await page.press('Refresh the whole folder');
  await page.user.see(`!document.querySelector('.ev dialog[open]')`);
  await page.press('Edit group');
  assert.match(await page.user.see(`document.querySelector('#path')?.innerText`), /^\/admin\/manage\/groups/);
  assert.equal(page.requests.filter(call => call.operation === 'jobs.enqueue').length, 1);
});

test('a new user gets eight results, which lists every match', options, async t => {
  const page = await payments(t, { perPage: null });
  await page.find('settlement date');
  await page.see('All results listed');
  assert.deepEqual([(await page.rows()).length, page.reads('search')[0].operation.input.limit], [6, 8]);
});

test('the command names its shell, and a request that a shell cannot write has none', options, async t => {
  const page = await payments(t);
  await page.find("the payer's date");
  await page.settled();
  await page.press('Copy CLI command');
  const command = () => page.browser.evaluate(`document.querySelector('.ev dialog[open] pre')?.innerText ?? null`);
  await page.press('PowerShell 7.3 or later');
  assert.match(await command(), /'the payer''s date'/);
  await page.press('Bash or zsh');
  await page.user.see(`document.querySelector('.ev dialog[open] pre')?.innerText.includes("'the payer'\\\\''s date'")`);
  await page.close();
  assert.equal(await page.focused(), 'Copy CLI command');
});

test('a location after the first 500 is reached and chosen with the keyboard alone', options, async t => {
  const names = Array.from({ length: 640 }, (_, index) => `part-${String(index + 1).padStart(3, '0')}`);
  const page = await workbenchPage(t, { exchange: (operation, body) => {
    if (operation !== 'evidence.locations') return undefined;
    const { index_freshness: _state, folders: _folders, ...read } = status(['work']), start = body.continuation ? Number(body.continuation) : 0, end = start + body.input.limit;
    const rows = ['', ...names].map(path => ({ at: at('work', path), path: path || '.', kind: path ? 'directory' : 'root', level: path ? 1 : 0, children: false, coverage: 'complete' }));
    return { status: 'location_tree', reply: { status: read, rows: rows.slice(start, end), total: { kind: 'exact', count: rows.length }, ...(end < rows.length ? { continuation: String(end) } : {}) } };
  } });
  await page.choose('Work');
  await page.settled();
  await page.where();
  await page.user.type(field('Filter the loaded locations'), 'part-');
  await page.press('More locations');
  await page.see('All 641 locations loaded.');
  assert.equal(await page.browser.evaluate(`document.querySelectorAll('.ev-where [data-place]').length`), 500);
  await page.browser.evaluate(`${button('Show more of the 640 loaded locations')}.focus()`);
  await page.user.key('Enter');
  await page.user.see(`document.querySelectorAll('.ev-where [data-place]').length === 640`);
  // The control is gone, so the first of the new locations has the focus. The arrow keys go on from there.
  assert.match(await page.browser.evaluate(`document.activeElement.closest('.ev-place').innerText`), /part-501/);
  await page.user.key('ArrowDown');
  await page.user.key(' ');
  await page.user.see(`document.querySelector('.ev-selected').innerText.includes('part-502')`);
  await page.apply();
  await page.settled();
  assert.deepEqual(page.reads('overview').at(-1).locations.include, [{ at: { path: 'part-502', folder: 'Work' }, mode: 'subtree' }]);
});

test('an end without a check says so, and "both ends" needs two files', options, async t => {
  const [site] = relationships, [source] = dependency.citations;
  const second = { ...source, location: { Lines: { start: 81, end: 81 } } };
  const page = await payments(t, { exchange: (operation, body) => operation !== 'evidence.read' ? undefined
    : body.operation.op === 'map' ? output(body, { relationships: [site], total: { kind: 'exact', count: 1 }, verification: [{ at: site.citations[0].at, check: 'matched' }] })
      : body.operation.op === 'overview' ? output(body, { claims: [{ ...dependency, citations: [source, second] }] }) : undefined });
  await page.see('Exporter produces Importer');
  assert.deepEqual(await page.browser.evaluate(`[!!${button('Inspect both ends')}, !!${button('Inspect the source')}]`), [false, true]);
  await page.map('settlement_date');
  const [row] = await page.rows();
  assert.match(row, /Payments\.xlsx · Payouts!D18: Source not checked/);
  await page.see('1 of 2 sources verified');
  await page.press('Preview 1 citation');
  assert.match(await page.user.see(`document.querySelector('.ev dialog[open] pre')?.innerText`), /Payouts!D18.*not checked/i);
});

test('a target that several folders hold asks which one, and the folder that is chosen is searched', options, async t => {
  const ambiguous = { targets: [], relationships: [], total: { kind: 'unknown' }, missing: [{ gap: 'ambiguous', evidence: 'unique_definition', check: 'qualify_target' }], rules: [], verification: [] };
  const page = await payments(t, { exchange: (operation, body) => operation !== 'evidence.read' ? undefined : body.operation.op === 'overview' ? dependencyFirst(body)
    : body.operation.op === 'map' && !body.locations.include ? output(body, map(ambiguous), { continuation: undefined }) : undefined });
  await page.press('Map change of src/csv.rs:87 in Exporter');
  await page.see('Which location do you mean?');
  await page.see('The overview named the one in Exporter.');
  await page.read();
  await page.press('Exporter');
  await page.user.see(result('Edit site'));
  const { base, locations, operation } = page.reads('map').at(-1);
  assert.deepEqual([base, locations, operation.input.subject], [named('group:Payments'), { include: [{ at: { path: '.', folder: 'Exporter' }, mode: 'subtree' }] }, { kind: 'target', target: 'src/csv.rs:87' }]);
});

test('a target that only another folder still holds is not shown as the answer of the first', options, async t => {
  // Exporter no longer has the file. The same path in Specs is the only one left, so the service maps it without a doubt.
  const moved = { ...relationships[0].subject, at: at('specs', 'src/csv.rs') };
  const page = await payments(t, { exchange: (operation, body) => operation !== 'evidence.read' ? undefined : body.operation.op === 'overview' ? dependencyFirst(body)
    : body.operation.op === 'map' ? output(body, { targets: [moved] }) : undefined });
  await page.press('Map change of src/csv.rs:87 in Exporter');
  await page.see('Which location do you mean?');
  await page.see('The overview named src/csv.rs:87 in Exporter, but AIRK found it in Specs. That answer is not shown here.');
  assert.deepEqual([await page.rows(), await page.browser.evaluate(`!!document.querySelector('.ev-preview')`)], [[], false]);
  assert.doesNotMatch(await page.read(), /More than one place/);
  await page.press('Specs');
  await page.user.see(result('Requirement'));
  assert.deepEqual(page.reads('map').at(-1).locations, { include: [{ at: { path: '.', folder: 'Specs' }, mode: 'subtree' }] });
});

test('a lookup that a limit ended says so, and does not claim several places', options, async t => {
  const cut = { targets: [], relationships: [], total: { kind: 'unknown' }, missing: [{ gap: 'budget', evidence: 'unique_definition', check: 'qualify_target' }], rules: [], verification: [] };
  const page = await payments(t, { exchange: answers('map', body => output(body, map(cut), { continuation: undefined })) });
  await page.map('settlement_date');
  await page.see('The lookup is incomplete');
  assert.doesNotMatch(await page.read(), /More than one|Which location do you mean/);
  await page.press('Importer');
  await page.settled();
  assert.deepEqual(page.reads('map').at(-1).locations.include.map(arm => arm.at.folder), ['Importer']);
});

test('an exclusion alone is chosen and applied by keyboard', options, async t => {
  const page = await workbenchPage(t);
  await page.choose('Work');
  await page.settled();
  await page.where();
  await page.press('Open apps');
  const pressed = () => page.browser.evaluate(`${button('Entire selection')}.getAttribute('aria-pressed')`);
  await page.see('payments-ui');
  await page.browser.evaluate(`${field('How to use payments-api')}.focus()`);
  // The list passes "This repository" and "Entire subtree" on the way.
  const passed = [];
  for (let press = 0; press < 3; press++) {
    await page.user.key('ArrowDown');
    passed.push([await page.browser.evaluate('document.activeElement.value'), await pressed()]);
  }
  assert.deepEqual(passed, [['repository', 'false'], ['subtree', 'false'], ['exclude', 'true']]);
  await tabTo(page, 'Apply');
  await page.user.key('Enter');
  await page.settled();
  await page.user.see(`!document.querySelector('.ev-where')`);
  assert.deepEqual(page.reads('overview').at(-1).locations, { exclude: [{ folder: 'Work', path: 'apps/payments-api' }] });
});

test('no choice above the results is cut off, however narrow the page is', options, async t => {
  const page = await payments(t, { size: 'narrow' });
  await page.map('settlement_date');
  for (const width of [240, 300, 360, 719, 721, 1080]) {
    await page.browser.call('Emulation.setDeviceMetricsOverride', { width, height: 640, deviceScaleFactor: 1, mobile: false });
    await page.user.see(`document.querySelector('.ev').dataset.layout === ${JSON.stringify(width < 720 ? 'narrow' : 'wide')}`);
    for (const [index, change] of [[0, 'target'], [1, 'documents_first']]) {
      // The width that the chosen words need, from a copy of the same select that nothing limits.
      const cut = await page.browser.evaluate(`(() => {
        const select = document.querySelectorAll('.ev-controls select')[${index}], own = select.value;
        select.value = ${JSON.stringify(change)};
        const free = select.cloneNode(true);
        free.style.cssText = 'position:absolute;width:max-content;max-width:none;min-width:0';
        select.after(free);
        const need = free.getBoundingClientRect().width, has = select.getBoundingClientRect(), page = document.querySelector('.ev').getBoundingClientRect();
        free.remove();
        select.value = own;
        return has.width + 0.5 < need || has.right > page.right ? [need, has.width, has.right] : null; })()`);
      assert.equal(cut, null, `${width} px, choice ${index + 1}`);
    }
    assert.equal(await page.browser.evaluate(`document.querySelector('.ev-query').getBoundingClientRect().bottom <= document.querySelector('.ev-controls').getBoundingClientRect().top`), true, `${width} px: the choices lie below the question`);
    assert.equal(await page.browser.evaluate(`document.querySelector('.ev').scrollWidth <= document.querySelector('.ev').clientWidth`), true, `${width} px has no sideways scroll`);
  }
});

test('a folder that is left out as a whole is still named, although the reply no longer has it', options, async t => {
  const page = await payments(t);
  await page.find('settlement date');
  await page.where();
  // Every location is on screen here, so no folder waits to be opened.
  await page.see('All 7 locations loaded.');
  await page.place('Specs', 'exclude');
  await page.apply();
  await page.settled();
  await page.see('Excluded Specs');
  assert.deepEqual(page.reads('search').at(-1).locations, { exclude: [{ folder: 'Specs', path: '.' }] });
  assert.ok((await page.rows()).every(row => !row.includes('Specs')));
  await page.press('Details');
  await page.user.see(`[...document.querySelectorAll('.ev dialog dt')].find(node => node.innerText === 'Excluded')?.nextElementSibling.innerText === 'Specs: whole folder'`);
});

test('a group with the name of a folder is told apart from it on the first visit', options, async t => {
  const page = await workbenchPage(t, { groups: [paymentsGroup, { ...paymentsGroup, id: ids.payouts, name: 'Specs', rules: paymentsGroup.rules.filter(rule => rule.at.index_id === ids.specs) }] });
  await page.user.see(button('Payments'));
  await page.user.see(button('Specs · Indexed folder'));
  await page.press('Specs · Saved group');
  await page.settled();
  assert.deepEqual(page.reads('overview').at(-1).base, named('group:Specs'));
});

test('a document that is cited by lines looks like a document in the list and in the preview', options, async t => {
  const guide = { ...matches[0], ...(({ at, revision, content_hash }) => ({ at, path: at.path, revision, content_hash }))(cite('exporter', 'docs/csv-v1.md', { Lines: { start: 3, end: 3 } })), category: 'documents', hit: 'text', text: 'CSV v1 has three columns: id, date, amount.', citation: cite('exporter', 'docs/csv-v1.md', { Lines: { start: 3, end: 3 } }), definition: undefined };
  const page = await payments(t, { exchange: answers('search', body => output(body, { results: [matches[0], guide], total: { kind: 'exact', count: 2 } })) });
  await page.find('columns');
  const look = selector => page.browser.evaluate(`document.querySelector('${selector} svg').innerHTML`);
  await page.open('csv-v1.md');
  await page.user.see(`document.querySelector('.ev-code .ev-cited')?.innerText.includes('CSV v1 has three columns')`);
  const guideLook = await look('.ev-preview-title');
  assert.equal(guideLook, await look('.ev-row-current'));
  await page.open('csv.rs');
  assert.equal(await look('.ev-preview-title'), await look('.ev-row-current'));
  assert.notEqual(await look('.ev-preview-title'), guideLook);
});
