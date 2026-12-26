// SPDX-License-Identifier: Apache-2.0
// Reproduction and regression tests for 1.10.3 F4 batch 1 Workbench issues (#13, #7, #8).
// Every fixture reply and expected string is written by hand.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { field } from '../../../scripts/ui-review/workbench-steps.mjs';
import { answers, at, cite, output, status } from './evidenceFixture.mjs';
import { workbenchPage } from './workbenchPageTest.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };

test('#13 Map change, Preview and Overview distinguish files that share a bare name', options, async t => {
  const lines = (start, end) => ({ Lines: { start, end } });
  const aCite = cite('exporter', 'a/price.py', lines(1, 2));
  const bCite = cite('exporter', 'b/price.py', lines(1, 2));
  const symA = { kind: 'symbol', at: aCite.at, location: aCite.location, name: 'get_price' };
  const symB = { kind: 'symbol', at: bCite.at, location: bCite.location, name: 'get_price' };
  const mapRows = [
    { role: 'edit_site', support: 'definition', basis: 'observed', subject: symA, relation: 'declares', target: { state: 'resolved', subject: symA },
      condition: null, rule: { id: 'map.definition', version: 1 }, citations: [aCite], target_citations: [bCite], missing: [] },
    { role: 'edit_site', support: 'definition', basis: 'observed', subject: symB, relation: 'declares', target: { state: 'resolved', subject: symB },
      condition: null, rule: { id: 'map.definition', version: 1 }, citations: [bCite], target_citations: [aCite], missing: [] },
  ];
  const overviewClaims = [
    { section: 'components', subject: { kind: 'component', at: at('exporter', ''), name: 'A' }, statement: { kind: 'property', property: 'entry_point', value: 'get_price' }, basis: 'observed', rule: { id: 'profile.components', version: 1 }, citations: [aCite] },
    { section: 'components', subject: { kind: 'component', at: at('exporter', ''), name: 'B' }, statement: { kind: 'property', property: 'entry_point', value: 'get_price' }, basis: 'observed', rule: { id: 'profile.components', version: 1 }, citations: [bCite] },
    { section: 'dependencies', subject: { kind: 'component', at: at('exporter', ''), name: 'A' }, statement: { kind: 'relation', relation: 'calls', target: { state: 'resolved', subject: symB } }, basis: 'observed', rule: { id: 'profile.dependencies', version: 1 }, citations: [aCite, bCite] },
  ];
  const exchange = (operation, body) => {
    if (operation !== 'evidence.read') return undefined;
    const { op } = body.operation;
    if (op === 'map') {
      return output(body, {
        schema: 'airk.change-map/1', targets: [symA, symB], relationships: mapRows, total: { kind: 'exact', count: 2 },
        filtered: { hidden: 0, roles: [] }, verification: [{ at: aCite.at, check: 'matched' }, { at: bCite.at, check: 'mismatch' }],
        missing: [{ gap: 'ambiguous', evidence: 'unique_definition', check: 'qualify_target' }],
      }, { continuation: undefined });
    }
    if (op === 'overview') {
      return output(body, {
        schema: 'airk.profile/1', member_total: { kind: 'exact', count: 1 }, claims: overviewClaims,
        sections: [
          { section: 'components', shown: 2, total: { kind: 'exact', count: 2 } },
          { section: 'dependencies', shown: 1, total: { kind: 'exact', count: 1 } },
        ],
        verification: [{ at: aCite.at, check: 'matched' }, { at: bCite.at, check: 'matched' }],
      }, { continuation: undefined });
    }
    if (op === 'read') {
      const path = body.operation.input.path;
      const cited = path === 'a/price.py' ? aCite : bCite;
      return {
        status: 'evidence_read',
        reply: {
          status: status(['exporter']),
          context: body.context,
          result: {
            op: 'read',
            output: {
              kind: 'code', at: cited.at, path, language: 'python', lines: { start: 1, end: 2 }, total_lines: 2, truncated: false,
              text: 'def get_price():\n    return 1', verification: 'matched', citation: cited,
            },
          },
        },
      };
    }
    return undefined;
  };
  const page = await workbenchPage(t, { folders: ['exporter'], groups: [], exchange });
  await page.settled();
  // Overview Start here and Map button must show the path, not only bare price.py.
  const startPaths = await page.browser.evaluate(`[...document.querySelectorAll('.ev-start li .ev-mono')].map(node => node.innerText.trim())`);
  assert.deepEqual(startPaths, ['a/price.py:1–2', 'b/price.py:1–2']);
  const mapButtonText = await page.browser.evaluate(`document.querySelector('[data-focus="map-place"]')?.innerText.trim()`);
  assert.equal(mapButtonText, 'Map a/price.py:1');

  await page.map('get_price');
  const rows = await page.rows();
  assert.equal(rows.length, 2);
  assert.ok(rows[0].includes('a/price.py:1–2'), `row 0 should show a/price.py:1–2, got: ${rows[0]}`);
  assert.ok(rows[1].includes('b/price.py:1–2'), `row 1 should show b/price.py:1–2, got: ${rows[1]}`);
  // Row warning for other end's verification must also show the path.
  assert.ok(rows[0].includes('b/price.py:1–2: Source changed since indexing'), `row 0 other-end warning should include path, got: ${rows[0]}`);
  // Screen-reader checkbox labels must distinguish the two files.
  const checkLabels = await page.browser.evaluate(`[...document.querySelectorAll('.ev-row-check .ev-sr')].map(node => node.textContent.trim())`);
  assert.deepEqual(checkLabels, ['Include a/price.py:1–2 in the citations', 'Include b/price.py:1–2 in the citations']);
  // Preview title accessible name and "Compare with" link must include the path.
  await page.user.see(`document.querySelector('.ev-preview .ev-links')`);
  const previewTitleLabel = await page.browser.evaluate(`document.querySelector('#ev-preview-title')?.getAttribute('aria-label')`);
  assert.equal(previewTitleLabel, 'a/price.py');
  const compareLinks = await page.browser.evaluate(`[...document.querySelectorAll('.ev-preview .ev-links button')].map(node => node.innerText.trim())`);
  assert.ok(compareLinks.some(text => text.includes('b/price.py:1–2')), `compare link should show b/price.py:1–2, got: ${compareLinks.join(', ')}`);
  await page.read();
});

test('#13 Where to search remove control tells two paths with the same leaf apart', options, async t => {
  const row = path => ({ at: at('exporter', path === '.' ? '' : path), path, kind: path === '.' ? 'root' : 'directory', level: path === '.' ? 0 : 1, children: false, coverage: 'complete' });
  const page = await workbenchPage(t, {
    folders: ['exporter'],
    groups: [],
    exchange(operation) {
      if (operation !== 'evidence.locations') return undefined;
      const { index_freshness: _f, folders: _fl, ...read } = status(['exporter']);
      return { status: 'location_tree', reply: { status: read, rows: [row('.'), row('a/notes'), row('b/notes')], total: { kind: 'exact', count: 3 } } };
    },
  });
  await page.settled();
  await page.where();
  await page.user.see(`document.querySelectorAll('.ev-where [data-place]').length >= 2`);
  await page.browser.evaluate(`[...document.querySelectorAll('.ev-where [data-place]')].forEach(node => node.click())`);
  await page.user.see(`document.querySelectorAll('.ev-selected button[aria-label^="Remove "]').length === 2`);
  const removeLabels = await page.browser.evaluate(`[...document.querySelectorAll('.ev-selected button[aria-label^="Remove "]')].map(node => node.getAttribute('aria-label'))`);
  assert.deepEqual(removeLabels, ['Remove a/notes', 'Remove b/notes']);
});

test('#7 No matches shows whole-word tip only for plain terms and exact, in page text and live announcement', options, async t => {
  let hidEvery = false;
  const page = await workbenchPage(t, {
    exchange(operation, body) {
      if (operation === 'evidence.read' && body.operation?.op === 'search') {
        return output(body, { results: [], total: { kind: 'exact', count: 0 }, filtered: { hid_every_match: hidEvery } }, { continuation: undefined });
      }
      if (operation === 'airk.search-expression/1' && body.op === 'parse') {
        return { reply: { fields: { query: body.expr, match: 'terms', kind: null, filters: {} } } };
      }
      return undefined;
    },
  });
  const live = () => page.browser.evaluate(`document.querySelector('.ev [aria-live="polite"]')?.textContent.trim()`);
  await page.choose('Payments');
  await page.find('orch');
  await page.see('No matches');
  const termsText = await page.read();
  assert.ok(termsText.includes('Search matches whole words. Try the full word.'), `expected whole-word tip in terms mode, got: ${termsText}`);
  assert.equal(await live(), 'No matches. Search matches whole words. Try the full word.');

  // Switch Match to "Exactly this text" — whole-word tip still applies in page and live announcement.
  await page.press('Filter');
  await page.user.choose(field('Match'), 'exact');
  await page.press('Apply filters');
  await page.settled();
  await page.see('No matches');
  const exactText = await page.read();
  assert.ok(exactText.includes('Search matches whole words. Try the full word.'), `expected whole-word tip in exact mode, got: ${exactText}`);
  assert.equal(await live(), 'No matches. Search matches whole words. Try the full word.');

  // Switch Match to "This phrase" — phrase matches substrings, so tip must NOT appear.
  await page.press('Filter');
  await page.user.choose(field('Match'), 'phrase');
  await page.press('Apply filters');
  await page.settled();
  await page.see('No matches');
  assert.doesNotMatch(await page.read(), /whole words/i);
  assert.equal(await live(), 'No matches.');

  // Filter-empty state must NOT show whole-word tip.
  hidEvery = true;
  await page.press('Filter');
  await page.user.choose(field('Match'), 'terms');
  await page.press('Apply filters');
  await page.settled();
  await page.see('No matches with these filters');
  assert.doesNotMatch(await page.read(), /whole words/i);
  assert.equal(await live(), 'No matches with these filters. Matches exist outside them.');
  hidEvery = false;

  // Switch Look in to "File names" with "These words" — file-name search matches substrings, so tip must NOT appear.
  await page.press('Filter');
  await page.user.choose(field('Look in'), 'file');
  await page.press('Apply filters');
  await page.settled();
  await page.see('No matches');
  assert.doesNotMatch(await page.read(), /whole words/i);
  assert.equal(await live(), 'No matches.');

  // Expression mode returning exact zero must NOT show whole-word tip.
  await page.user.choose(field('Input'), 'expression');
  await page.user.press(field('What to find'));
  await page.browser.call('Input.insertText', { text: 'orch' });
  await page.user.key('Enter');
  await page.settled();
  await page.see('No matches');
  assert.doesNotMatch(await page.read(), /whole words/i);
  assert.equal(await live(), 'No matches.');
});

test('#8 Footer never overlaps a long expression error message at narrow or short panel sizes', options, async t => {
  const longExpr = 'w'.repeat(600);
  const page = await workbenchPage(t, {
    size: 'narrow',
    exchange(operation, body) {
      if (operation !== 'airk.search-expression/1') return undefined;
      if (body.op === 'parse' && body.expr.length > 512) {
        return {
          reply: {
            error: {
              code: 'expression_too_long',
              message: 'Search expression is too long (at most 512 bytes).',
              start: 0,
              end: body.expr.length,
            },
          },
        };
      }
      return undefined;
    },
  });
  // Exact dimensions from Issue #8 screenshot (426x570).
  await page.browser.call('Emulation.setDeviceMetricsOverride', { width: 426, height: 570, deviceScaleFactor: 1, mobile: false });
  await page.choose('Payments');
  await page.tab('Find');
  await page.user.choose(field('Input'), 'expression');
  await page.user.press(field('What to find'));
  await page.browser.call('Input.insertText', { text: longExpr });
  await page.user.key('Enter');
  await page.see('Search expression is too long');
  await page.see('Nothing was searched. Correct the expression and search again.');

  const checkNoOverlap = async (label) => {
    const rects = await page.browser.evaluate(`(() => {
      const ev = document.querySelector('.ev');
      const msg = document.querySelector('.ev-expression-error');
      const foot = document.querySelector('.ev-foot');
      const m = msg.getBoundingClientRect();
      const f = foot.getBoundingClientRect();
      const c = ev.getBoundingClientRect();
      return { msgBottom: m.bottom, footTop: f.top, msgRight: m.right, evRight: c.right };
    })()`);
    assert.ok(rects.msgBottom <= rects.footTop + 0.5, `${label}: message bottom (${rects.msgBottom}) overlaps footer top (${rects.footTop})`);
    assert.ok(rects.msgRight <= rects.evRight + 1, `${label}: message right (${rects.msgRight}) overflows panel right (${rects.evRight})`);
  };

  await checkNoOverlap('426x570 before scroll');
  await page.browser.evaluate(`document.querySelector('.ev').scrollTop = document.querySelector('.ev').scrollHeight`);
  await checkNoOverlap('426x570 after scroll');

  // Also check an even tighter panel (320x360) and wide short panel (1080x420).
  for (const [label, width, height] of [['320x360', 320, 360], ['1080x420', 1080, 420]]) {
    await page.browser.call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
    await page.browser.evaluate(`new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))`);
    await checkNoOverlap(`${label} before scroll`);
    await page.browser.evaluate(`document.querySelector('.ev').scrollTop = document.querySelector('.ev').scrollHeight`);
    await checkNoOverlap(`${label} after scroll`);
  }
  await page.read();
});
