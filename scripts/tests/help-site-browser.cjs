// SPDX-License-Identifier: Apache-2.0
// Executes the actual generated search script in a minimal DOM observer.
const assert = require('node:assert/strict');
assert.equal(process.versions.node, '24.15.0', 'Use the pinned site-test Node toolchain');
const fs = require('node:fs');
const vm = require('node:vm');
const source = fs.readFileSync(process.argv[2], 'utf8');
const fixture = process.argv[3] && JSON.parse(fs.readFileSync(process.argv[3], 'utf8'));
const rows = fixture
  ? fixture.rows.map(({ href, search }) => ({ href, dataset: { search }, hidden: false }))
  : ['install first use verify service', 'index_status_unavailable readiness recovery', 'portable cli without vscode']
    .map(search => ({ dataset: { search }, hidden: false }));
const list = { append(...selected) {
  for (const row of selected) rows.splice(rows.indexOf(row), 1);
  rows.push(...selected);
} };
let listener;
let focused = 0;
const input = { value: '', addEventListener(name, callback) {
  assert.equal(name, 'input');
  listener = callback;
} };
const count = { textContent: '' };
const announcement = { textContent: '' };
const heading = { textContent: 'Install AIRK', focus(options) {
  assert.equal(options.preventScroll, true);
  focused++;
} };
const selectors = { '#help-search': input, '#search-count': count, 'article h1': heading,
  '#help-announcement': announcement, '.topics': list };
const document = { querySelector: name => selectors[name], querySelectorAll(name) {
  assert.equal(name, '[data-search]');
  return rows;
} };
const search = question => { input.value = question; listener(); };

vm.runInNewContext(source, { document, TextEncoder });
assert.equal(focused, 1);
assert.equal(heading.tabIndex, -1);
assert.equal(announcement.textContent, 'Opened Install AIRK');

if (!fixture) {
  search('readiness index_status_unavailable');
  assert.deepEqual(rows.map(row => row.hidden), [true, false, true]);
  assert.equal(count.textContent, '1 of 3 topics');
  search('  PORTABLE CLI  ');
  assert.deepEqual(rows.map(row => row.hidden), [true, true, false]);
  search('');
  assert.deepEqual(rows.map(row => row.hidden), [false, false, false]);
} else {
  const href = id => `/help/topics/${id}.html`;
  const visible = () => rows.filter(row => !row.hidden).map(row => row.href);
  const assertUnrelatedHidden = () => {
    for (const id of ['about-ioka', 'uninstall-airk', 'privacy']) {
      const row = rows.find(row => row.href === href(id));
      assert.ok(row && row.hidden, `${id} stays hidden for ${input.value}`);
    }
  };

  assert.equal(visible().length, fixture.rows.length, 'the initial page lists all articles for browsing');
  search(fixture.question);
  const guide = rows.find(row => row.href === fixture.href);
  assert.ok(guide && !guide.hidden, 'frozen query finds the exact published guide');
  assertUnrelatedHidden();
  assert.deepEqual(visible(), [fixture.href, href('groups'), href('indexing')]);
  assert.equal(count.textContent, `3 of ${fixture.rows.length} topics`);

  search('exclude files from indexing');
  assertUnrelatedHidden();
  assert.deepEqual(visible(), ['index-exclude', 'search-hide-files', 'ignore-files'].map(href));

  search(fixture.question + ' unmatchedword');
  assert.equal(guide.hidden, false, 'an unmatched word does not discard a matching guide');
  search('my with');
  assert.deepEqual(visible(), [], 'common words alone do not match a guide');
  search('');
  assert.deepEqual(visible(), fixture.rows.map(row => row.href), 'clearing restores the original browse order');
  assert.ok(rows.every(row => row.hidden === false), 'clearing reveals every topic');
  assert.equal(count.textContent, `${fixture.rows.length} of ${fixture.rows.length} topics`);
  console.log('frozen guide search passed');
}
console.log('full-content search and article focus passed');
