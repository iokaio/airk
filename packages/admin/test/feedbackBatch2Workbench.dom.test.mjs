// SPDX-License-Identifier: Apache-2.0
// Reproduction and regression tests for 1.10.3 F4 batch 2 Workbench issue (#9).
// Every fixture reply and expected string is written by hand.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { cite, ids, output, revisions, status } from './evidenceFixture.mjs';
import { workbenchPage } from './workbenchPageTest.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };

test('#9 Map change gives honest missing-evidence advice and reports file line limits', options, async t => {
  const feesCite = cite('exporter', 'fees.rs', { Lines: { start: 1, end: 3 } });
  const sym = { kind: 'symbol', at: feesCite.at, location: feesCite.location, name: 'trail_pass_fee' };
  const page = await workbenchPage(t, {
    folders: ['exporter'],
    groups: [],
    exchange(operation, body) {
      if (operation !== 'evidence.read' || body.operation?.op !== 'map') return undefined;
      const target = body.operation.input.subject.target;
      if (target === 'trail_pass_fee') {
        return output(body, {
          schema: 'airk.agent.related/2',
          targets: [sym],
          relationships: [{
            role: 'edit_site', support: 'definition', basis: 'observed', subject: sym, relation: 'declares',
            target: { state: 'resolved', subject: sym }, condition: null, rule: { id: 'map.definition', version: 1 },
            citations: [feesCite], target_citations: [feesCite], missing: [],
          }],
          total: { kind: 'exact', count: 1 },
          filtered: { hidden: 0, roles: [] },
          verification: [{ at: feesCite.at, check: 'matched' }],
          missing: [
            { gap: 'no_supporting_evidence', evidence: 'test', check: 'test_assertion' },
            { gap: 'no_supporting_evidence', evidence: 'requirement', check: 'requirement_review' },
          ],
        }, { continuation: undefined });
      }
      if (target === 'fees.rs:999') {
        return output(body, {
          schema: 'airk.agent.related/2',
          targets: [],
          relationships: [],
          total: { kind: 'unknown' },
          filtered: { hidden: 0, roles: [] },
          verification: [],
          missing: [{
            gap: 'no_supporting_evidence',
            evidence: 'line_out_of_range',
            check: 'choose_valid_line',
            line_limit: { path: 'fees.rs', total_lines: 4 },
          }],
        }, { continuation: undefined });
      }
      if (target === 'fees.rs:999-with-rows') {
        return output(body, {
          schema: 'airk.agent.related/2',
          targets: [sym],
          relationships: [{
            role: 'edit_site', support: 'definition', basis: 'observed', subject: sym, relation: 'declares',
            target: { state: 'resolved', subject: sym }, condition: null, rule: { id: 'map.definition', version: 1 },
            citations: [feesCite], target_citations: [feesCite], missing: [],
          }],
          total: { kind: 'exact', count: 1 },
          filtered: { hidden: 0, roles: [] },
          verification: [{ at: feesCite.at, check: 'matched' }],
          missing: [{
            gap: 'no_supporting_evidence',
            evidence: 'line_out_of_range',
            check: 'choose_valid_line',
            line_limit: { path: 'fees.rs', total_lines: 4 },
          }],
        }, { continuation: undefined });
      }
      return undefined;
    },
  });
  await page.settled();

  // 1. Map a symbol with no test and no requirement.
  await page.map('trail_pass_fee');
  const symbolText = await page.read();
  assert.ok(symbolText.includes('No test was found. Consider adding a test before you change this code.'), `unexpected test advice: ${symbolText}`);
  assert.ok(symbolText.includes('No requirement was found. Find the document that governs this code, or confirm there is none.'), `unexpected requirement advice: ${symbolText}`);
  assert.doesNotMatch(symbolText, /Read what the test asserts|Review the requirement/);

  // 2. Map a line past the end of fees.rs when nothing is listed:
  //    main message in the middle replaces "No relationship is listed",
  //    is not repeated at the bottom, and the live announcement matches.
  await page.map('fees.rs:999');
  const mainMessage = await page.browser.evaluate(`document.querySelector('.ev-message')?.innerText.replace(/\\s+/g, ' ').trim() ?? ''`);
  const bottomNotes = await page.browser.evaluate(`[...document.querySelectorAll('.ev-open-question')].map(el => el.innerText.trim())`);
  const announcement = await page.browser.evaluate(`document.querySelector('[role="status"][aria-live="polite"]')?.textContent?.trim() ?? ''`);
  const lineText = await page.read();
  assert.equal(mainMessage, 'The indexed copy of fees.rs has only 4 lines Choose a line from 1 to 4, or refresh the index if the file changed.');
  assert.deepEqual(bottomNotes, []);
  assert.equal(announcement, 'The indexed copy of fees.rs has only 4 lines. Choose a line from 1 to 4, or refresh the index if the file changed.');
  assert.doesNotMatch(lineText, /No relationship is listed|AIRK does not know how many there are|No definition was found/);

  // 3. When there are results alongside a line_out_of_range note, the note
  //    stays at the bottom.
  await page.map('fees.rs:999-with-rows');
  const notesWithRows = await page.browser.evaluate(`[...document.querySelectorAll('.ev-open-question')].map(el => el.innerText.trim())`);
  assert.deepEqual(notesWithRows, ['The indexed copy of fees.rs has only 4 lines. Choose a line from 1 to 4, or refresh the index if the file changed.']);
});

test('A9 Map change and Preview distinguish files with the same relative path in two roots of one folder', options, async t => {
  const OTHER_ROOT = 'src_' + '77'.repeat(16);
  const primaryCite = cite('exporter', 'src/price.py', { Lines: { start: 12, end: 12 } });
  const otherCite = {
    at: { index_id: ids.exporter, source_root_id: OTHER_ROOT, path: 'src/price.py' },
    revision: revisions.exporter,
    content_hash: 'bb'.repeat(32),
    location: { Lines: { start: 12, end: 12 } },
  };
  const symPrimary = { kind: 'symbol', at: primaryCite.at, location: primaryCite.location, name: 'fee_rate' };
  const symOther = { kind: 'symbol', at: otherCite.at, location: otherCite.location, name: 'fee_rate' };
  const readPaths = [];
  const page = await workbenchPage(t, {
    folders: ['exporter'],
    groups: [],
    exchange(operation, body) {
      if (operation === 'catalog.page' && body.catalog_page.request.kind === 'sources') {
        return {
          status: 'catalog_page',
          page: {
            namespace: '07'.repeat(16),
            revision: 41,
            continuation: null,
            items: [
              { kind: 'source', value: { id: primaryCite.at.source_root_id, index_id: ids.exporter, canonical_path: 'D:\\work\\exporter', owner: true, enabled: true, aliases: [] } },
              { kind: 'source', value: { id: OTHER_ROOT, index_id: ids.exporter, canonical_path: 'D:\\work\\other', owner: false, enabled: true, aliases: ['other'] } },
            ],
          },
          capabilities: {},
        };
      }
      if (operation === 'evidence.read' && body.operation?.op === 'map') {
        return output(body, {
          schema: 'airk.agent.related/2',
          targets: [symPrimary, symOther],
          relationships: [
            {
              role: 'edit_site', support: 'definition', basis: 'observed', subject: symPrimary, relation: 'declares',
              target: { state: 'resolved', subject: symPrimary }, condition: null, rule: { id: 'map.definition', version: 1 },
              citations: [primaryCite], target_citations: [otherCite], missing: [],
            },
            {
              role: 'edit_site', support: 'definition', basis: 'observed', subject: symOther, relation: 'declares',
              target: { state: 'resolved', subject: symOther }, condition: null, rule: { id: 'map.definition', version: 1 },
              citations: [otherCite], target_citations: [primaryCite], missing: [],
            },
          ],
          total: { kind: 'exact', count: 2 },
          filtered: { hidden: 0, roles: [] },
          verification: [{ at: primaryCite.at, check: 'matched' }, { at: otherCite.at, check: 'matched' }],
          missing: [{ gap: 'ambiguous', evidence: 'unique_definition', check: 'qualify_target' }],
        }, { continuation: undefined });
      }
      if (operation === 'evidence.read' && body.operation?.op === 'read') {
        const requested = body.operation.input.path;
        readPaths.push(requested);
        const isOther = requested.startsWith('@other/');
        const chosen = isOther ? otherCite : primaryCite;
        return {
          status: 'evidence_read',
          reply: {
            status: status(['exporter']),
            context: body.context,
            result: {
              op: 'read',
              output: {
                kind: 'code', at: chosen.at, path: requested, language: 'python',
                lines: { start: 11, end: 13 }, total_lines: 20, truncated: false,
                text: isOther ? '# other root\ndef fee_rate():\n    return 2' : '# primary root\ndef fee_rate():\n    return 1',
                verification: 'matched', citation: chosen,
              },
            },
          },
        };
      }
      return undefined;
    },
  });
  await page.settled();
  await page.map('fee_rate');
  const rows = await page.rows();
  assert.equal(rows.length, 2);
  assert.ok(rows[0].includes('src/price.py:12') && !rows[0].includes('@other/src/price.py:12'), `row 0: ${rows[0]}`);
  assert.ok(rows[1].includes('@other/src/price.py:12'), `row 1 should show @other/src/price.py:12, got: ${rows[1]}`);
  const checkLabels = await page.browser.evaluate(`[...document.querySelectorAll('.ev-row-check .ev-sr')].map(n => n.textContent.trim())`);
  assert.deepEqual(checkLabels, ['Include src/price.py:12 in the citations', 'Include @other/src/price.py:12 in the citations']);
  await page.user.see(`document.querySelector('.ev-preview .ev-links')`);
  const compareLinks = await page.browser.evaluate(`[...document.querySelectorAll('.ev-preview .ev-links button')].map(n => n.innerText.trim())`);
  assert.ok(compareLinks.some(text => text.includes('Compare with @other/src/price.py:12')), `compare links: ${compareLinks.join(', ')}`);

  // Opening the second row keeps the additional root in preview title aria-label and read request.
  await page.browser.evaluate(`document.querySelectorAll('.ev-row-open')[1].click()`);
  await page.user.see(`document.querySelector('#ev-preview-title')?.getAttribute('aria-label') === '@other/src/price.py'`);
  assert.ok(readPaths.includes('@other/src/price.py'), `read paths: ${readPaths.join(', ')}`);
  await page.read();
});
