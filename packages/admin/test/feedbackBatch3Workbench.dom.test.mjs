// SPDX-License-Identifier: Apache-2.0
// Reproduction and regression tests for 1.10.3 F4 batch 3 Workbench issues (#5, #4).
// Every fixture reply and expected string is written by hand.
import assert from 'node:assert/strict';
import test from 'node:test';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { cite, ids, output } from './evidenceFixture.mjs';
import { workbenchPage } from './workbenchPageTest.mjs';

const options = { skip: browserSkip, timeout: 90_000, concurrency: false };

test('#5 and #4 Overview lists loose test files and Copy briefing includes starting file, languages and test files', options, async t => {
  const folder = { kind: 'folder', at: { index_id: ids.exporter, source_root_id: ids.root, path: '' }, name: 'Exporter' };
  const mainCite = cite('exporter', 'src/main.py', { Lines: { start: 1, end: 12 } });
  const appCite = cite('exporter', 'src/app.js', { Lines: { start: 1, end: 8 } });
  const testMainCite = cite('exporter', 'tests/test_main.py', { Lines: { start: 1, end: 10 } });
  const testPriceCite = cite('exporter', 'test_price.py', { Lines: { start: 1, end: 6 } });
  const entryClaim = {
    section: 'components', subject: folder, basis: 'inferred',
    statement: { kind: 'property', property: 'entry_point', value: 'src/main.py' },
    rule: { id: 'entry-names', version: 1 }, citations: [mainCite],
  };
  const pyClaim = {
    section: 'stack', subject: folder, basis: 'observed',
    statement: { kind: 'property', property: 'language', value: 'python' },
    rule: { id: 'stack-languages', version: 1 }, citations: [mainCite],
  };
  const jsClaim = {
    section: 'stack', subject: folder, basis: 'observed',
    statement: { kind: 'property', property: 'language', value: 'javascript' },
    rule: { id: 'stack-languages', version: 1 }, citations: [appCite],
  };
  const testMainClaim = {
    section: 'tests', subject: folder, basis: 'inferred',
    statement: { kind: 'property', property: 'test_file', value: 'tests/test_main.py' },
    rule: { id: 'test-files', version: 1 }, citations: [testMainCite],
  };
  const testPriceClaim = {
    section: 'tests', subject: folder, basis: 'inferred',
    statement: { kind: 'property', property: 'test_file', value: 'test_price.py' },
    rule: { id: 'test-files', version: 1 }, citations: [testPriceCite],
  };
  const sections = [
    { section: 'locations', shown: 0, total: { kind: 'exact', count: 0 } },
    { section: 'stack', shown: 2, total: { kind: 'exact', count: 2 } },
    { section: 'components', shown: 1, total: { kind: 'exact', count: 1 } },
    { section: 'interfaces', shown: 0, total: { kind: 'unknown' } },
    { section: 'dependencies', shown: 0, total: { kind: 'exact', count: 0 } },
    { section: 'deployment', shown: 0, total: { kind: 'unknown' } },
    { section: 'tests', shown: 2, total: { kind: 'exact', count: 2 } },
    { section: 'guidance', shown: 0, total: { kind: 'exact', count: 0 } },
    { section: 'requirements', shown: 0, total: { kind: 'exact', count: 0 } },
  ];
  const verification = [mainCite, appCite, testMainCite, testPriceCite].map(({ at }) => ({ at, check: 'matched' }));

  const page = await workbenchPage(t, {
    folders: ['exporter'],
    groups: [],
    exchange(operation, body) {
      if (operation !== 'evidence.read' || body.operation?.op !== 'overview') return undefined;
      const brief = Boolean(body.operation.input.brief);
      const claims = brief
        ? [entryClaim, jsClaim, pyClaim, testMainClaim, testPriceClaim]
        : [jsClaim, pyClaim, entryClaim, testMainClaim, testPriceClaim];
      return output(body, {
        schema: 'airk.profile/1',
        member_total: { kind: 'exact', count: 1 },
        claims,
        sections,
        verification,
      }, { continuation: undefined });
    },
  });
  await page.settled();

  // 1. Overview shows "2 test files" + "No tests ran" on the Tests card,
  //    and lists both the entry point and loose test files in Start here.
  const overviewText = await page.read();
  assert.ok(overviewText.includes('2 test files'), `expected Tests card to show 2 test files: ${overviewText}`);
  assert.ok(overviewText.includes('No tests ran'), `expected No tests ran subtitle: ${overviewText}`);
  assert.ok(overviewText.includes('Test file · tests/test_main.py'), `expected Start here test file: ${overviewText}`);
  assert.doesNotMatch(overviewText, /Test command/);

  // Open the Tests section and verify inferred Test file claims.
  await page.browser.evaluate(`
    for (const details of document.querySelectorAll('.ev-section')) {
      if (details.querySelector('h3')?.textContent === 'Tests') details.open = true;
    }
  `);
  const testsText = await page.read();
  assert.ok(testsText.includes('Test file: tests/test_main.py'), testsText);
  assert.ok(testsText.includes('Test file: test_price.py'), testsText);
  assert.ok(testsText.includes('Inferred'), testsText);

  // 2. Copy briefing opens the briefing preview containing entry point,
  //    languages and test files in displayed order within 4,096 bytes.
  await page.press('Copy briefing');
  const briefing = await page.user.see(`document.querySelector('.ev dialog[open] pre')?.innerText`);
  assert.ok(new TextEncoder().encode(briefing).length <= 4_096, 'briefing must stay within 4,096 bytes');
  assert.match(
    briefing,
    /\*\*Components\*\*[\s\S]*Entry point: src\/main\.py\. Inferred\. `src\/main\.py:1–12`[\s\S]*\*\*Stack\*\*[\s\S]*Language: javascript\. Observed\. `src\/app\.js:1–8`[\s\S]*Language: python\. Observed\. `src\/main\.py:1–12`[\s\S]*\*\*Tests\*\*[\s\S]*Test file: tests\/test\\_main\.py\. Inferred\. `tests\/test_main\.py:1–10`[\s\S]*No tests ran\./,
    `unexpected briefing preview:\n${briefing}`,
  );
  await page.press('Copy Markdown');
  await page.see('Copied the briefing to the clipboard');
  assert.deepEqual((await page.copied()).map(copy => copy.trim()), [briefing.trim()]);
});
